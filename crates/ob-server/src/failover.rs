//! The session survives the host leaving, in free roam (#719) and in a race (#720).
//!
//! The host's server prepared this while everybody was connected (#718, `handover.rs`): a successor, a server key it
//! made in advance whose fingerprint every player holds, the room's roster, and with a meeting server the token of the
//! host's registration. When the host is gone (its server went quiet for about two seconds, or it said it was
//! stopping) every player runs [`run`] on a thread of its own:
//!
//! - **The successor** starts the server inside its game with the key everybody holds, the room code, and the roster
//!   (so players come back as the same player under the same name); with a meeting server it takes the host's room part
//!   over with the token. It then joins its own server first and becomes the room's host.
//! - **Everybody else** reconnects pinned to the successor's fingerprint: a player that joined with a short or room code
//!   proves the room secret again, one that joined with a long code (or any other) presents the resume token it holds.
//!   On a local network the successor's address is dialled directly; with a meeting server the room is looked up and
//!   reached direct, punched or relayed as at the first join. Attempts are repeated, with growing patience, until the
//!   successor is there or the time is up.
//!
//! What a malicious player could do, and what stops it, is in `docs/developing/ob-server.md` ("The session survives the
//! host").

use crate::{Server, ServerHandle};
use ob_net::{Client, ClientEvent, ClientOptions, HandoverState, JoinCode, JoinRequest, Meet, RoomCode, RoomId, Secret};
use ob_net_proto::*;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

/// How long [`run`] tries before giving up (counted from the call; the game calls it two seconds after the host's last
/// sign of life).
pub const DEADLINE: Duration = Duration::from_secs(12);

/// What a player needs to carry on without the host.
pub struct Request {
    /// What the old connection was told about the handover ([`Client::handover_state`]).
    pub state: HandoverState,
    /// This player's slot on the old server ([`Client::resume`]).
    pub me: Resume,
    pub profile: Profile,
    pub room: String,
    /// The room secret this player holds ([`Client::room_secret`]).
    pub secret: Option<Secret>,
    /// The meeting server it joined through ([`Client::meet`]).
    pub meet: Option<Meet>,
    pub build: String,
    /// The server to start when this player is the successor: where it listens, its rules, its limits. Its identity,
    /// code, meeting server, relay, takeover and seed are set here.
    pub server: Server,
    /// Tests: a seeded lossy link for the clients made here.
    pub link: Option<ob_net::LinkProfile>,
    pub deadline: Duration,
    /// Take shared traffic on the new connection (`ClientOptions::traffic`, #864), as the game did on the old one.
    pub traffic: bool,
}

/// How this player carries on.
pub enum Outcome {
    /// This player is the successor: its server is running and its own connection to it is up.
    Hosting { server: ServerHandle, client: Client, events: Vec<ClientEvent> },
    /// The successor's server is running elsewhere and this player is back in the room.
    Joined { client: Client, events: Vec<ClientEvent> },
}

/// Why there is no session to carry on.
#[derive(Debug, PartialEq, Eq)]
pub enum FailoverError {
    /// The host named no successor (nobody could be reached, or the handover was not ready).
    NoSuccessor,
    /// This player is the successor but did not get the room's roster.
    NoRoster,
    /// The server did not start.
    Server(String),
    /// Nobody answered as the successor in time; the text says the last thing that happened.
    TimedOut(String),
}

impl std::fmt::Display for FailoverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FailoverError::NoSuccessor => f.write_str("the host left and no other player could take the game over"),
            FailoverError::NoRoster => f.write_str("the host left before this game knew who was in the room"),
            FailoverError::Server(e) => write!(f, "the new host's server did not start: {e}"),
            FailoverError::TimedOut(e) => write!(f, "nobody took the game over in time ({e})"),
        }
    }
}

impl std::error::Error for FailoverError {}

/// Whether this player is the room's successor: its own key is the one that was announced to everybody.
pub fn is_successor(state: &HandoverState, me: u32) -> bool {
    match (&state.successor, &state.identity) {
        (Some(info), Some(id)) => info.player == me && info.fingerprint == id.fingerprint(),
        _ => false,
    }
}

/// Carries on without the host. Blocks (run it on a thread of its own).
pub fn run(req: Request) -> Result<Outcome, FailoverError> {
    let started = Instant::now();
    let Some(info) = req.state.successor.clone() else { return Err(FailoverError::NoSuccessor) };
    if is_successor(&req.state, req.me.player) {
        start_successor(req, started)
    } else {
        reconnect(req, info, started)
    }
}

/// Waits for `client` to join (its events are kept for the game) or fail.
enum Attempt {
    Joined(Vec<ClientEvent>),
    Failed(String),
}

fn await_join(client: &Client, patience: Duration, deadline: Instant) -> Attempt {
    let end = (Instant::now() + patience).min(deadline);
    let mut kept = Vec::new();
    loop {
        // The whole batch is kept: what follows the join in it (the room) is the game's too.
        let mut outcome = None;
        for e in client.poll_events() {
            if outcome.is_none() {
                match &e {
                    ClientEvent::Msg(ServerMsg::Joined { .. }) => outcome = Some(None),
                    ClientEvent::Closed(why) => outcome = Some(Some(why.clone())),
                    ClientEvent::Msg(ServerMsg::Refused(r)) => outcome = Some(Some(format!("refused: {r:?}"))),
                    _ => {}
                }
            }
            kept.push(e);
        }
        match outcome {
            Some(None) => return Attempt::Joined(kept),
            Some(Some(why)) => return Attempt::Failed(why),
            None => {}
        }
        if Instant::now() >= end {
            return Attempt::Failed("no answer".into());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn start_successor(req: Request, started: Instant) -> Result<Outcome, FailoverError> {
    let Request { state, me, profile, room, build, mut server, link, deadline, traffic, .. } = req;
    let identity = state.identity.clone().ok_or(FailoverError::NoSuccessor)?;
    let roster = state.roster.clone().ok_or(FailoverError::NoRoster)?;
    // The room code the players hold; without it (a host that could not say) the room gets a new one and only players
    // that hold a resume token come back.
    let code = roster
        .code
        .map(|(room_bits, secret)| RoomCode { room: RoomId::from_bits(room_bits), secret: Secret::from_bits(secret) })
        .unwrap_or_else(RoomCode::generate);
    server.identity = Some(identity);
    server.code = Some(code);
    // Players that never held the secret (a long code) come back with their token alone; nobody new joins without it.
    server.accept_long_codes = false;
    server.config.prepare_handover = true;
    if let Some(m) = req.meet {
        server.rendezvous = vec![m.rendezvous];
        server.relay = m.relay.then_some(m.rendezvous);
        server.takeover = state.token.map(|(r, t)| (RoomId::from_bits(r), t));
    }
    server.seed = Some((roster, me.player));
    // A race in progress (#720): this server's clock goes on from the host's, as this player last measured it, so the go
    // time and the finish reports the racers are about to make keep their meaning; the host's own car did not finish.
    server.race_seed = state.race.clone();
    server.clock_base_us = state.host_clock_us.saturating_add(started.elapsed().as_micros() as u64);
    let handle = server.start().map_err(|e| FailoverError::Server(e.to_string()))?;
    let own = JoinCode::with_secret(
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), handle.local_addr().port()),
        handle.room_code().secret,
    );
    let opts = ClientOptions {
        build,
        link,
        connect_timeout: Duration::from_secs(5),
        // The host itself is never the successor of its own room.
        reach: Some(Reach::unreachable()),
        traffic,
        ..ClientOptions::default()
    };
    let join = JoinRequest { room, profile, resume: Some(me) };
    let end = started + deadline;
    let mut last = String::new();
    while Instant::now() < end {
        let client = Client::connect(&own, join.clone(), opts.clone()).map_err(|e| FailoverError::Server(e.to_string()))?;
        match await_join(&client, Duration::from_secs(3), end) {
            Attempt::Joined(events) => return Ok(Outcome::Hosting { server: handle, client, events }),
            Attempt::Failed(why) => last = why,
        }
    }
    handle.stop();
    Err(FailoverError::TimedOut(last))
}

fn reconnect(req: Request, info: SuccessorInfo, started: Instant) -> Result<Outcome, FailoverError> {
    let end = started + req.deadline;
    let join = JoinRequest { room: req.room.clone(), profile: req.profile.clone(), resume: Some(req.me) };
    let base = ClientOptions {
        build: req.build.clone(),
        link: req.link,
        connect_timeout: Duration::from_secs(8),
        pin: Some(info.fingerprint),
        traffic: req.traffic,
        ..ClientOptions::default()
    };
    // Direct addresses the successor named (a local network, a mapped port), then the meeting server's way. The code a
    // direct try uses: the secret when this player has it (it is proven again), else the pinned fingerprint.
    let direct = |addr: SocketAddr| match req.secret {
        Some(s) => JoinCode::with_secret(addr, s),
        None => JoinCode::new(addr, info.fingerprint),
    };
    // Patience grows: a meeting server that still names the old host (its registration is not yet gone) or a successor
    // that is not listening yet costs a short try, not the whole time.
    let patience = [2.0, 2.0, 3.0, 4.0, 6.0].map(Duration::from_secs_f32);
    let mut last = String::from("no attempt");
    let mut round = 0usize;
    while Instant::now() < end {
        let p = patience[round.min(patience.len() - 1)];
        round += 1;
        let mut tries: Vec<(JoinCode, ClientOptions)> = Vec::new();
        for &a in &info.addrs {
            tries.push((direct(a), base.clone()));
        }
        if let (Some(m), Some(s)) = (req.meet, req.secret) {
            let unused = JoinCode::with_secret(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0), s);
            tries.push((unused, ClientOptions { meet: Some(m), ..base.clone() }));
        }
        if tries.is_empty() {
            return Err(FailoverError::NoSuccessor);
        }
        for (code, opts) in tries {
            if Instant::now() >= end {
                break;
            }
            let client = match Client::connect(&code, join.clone(), opts) {
                Ok(c) => c,
                Err(e) => {
                    last = e.to_string();
                    continue;
                }
            };
            match await_join(&client, p, end) {
                Attempt::Joined(events) => return Ok(Outcome::Joined { client, events }),
                Attempt::Failed(why) => {
                    // That a host answered that was not the successor is what the player should be told, whatever
                    // the later tries found.
                    if !last.contains("not the successor") || why.contains("not the successor") {
                        last = why;
                    }
                    client.close();
                }
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Err(FailoverError::TimedOut(last))
}
