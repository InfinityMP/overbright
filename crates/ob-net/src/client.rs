//! The client side: what the game calls. A [`Client`] runs its connection on a thread of its own and talks to the
//! game through plain calls and a polled event queue, so the game loop never waits for the network.

use crate::clock::ClockSync;
use crate::stats::NetStats;
use crate::{JoinCode, LinkProfile, NetError};
use ob_net_proto::codec::{decode_control, decode_datagram, encode_control, encode_datagram};
use ob_net_proto::*;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use tokio::sync::mpsc as tmpsc;

/// What to say when joining.
#[derive(Clone, Debug)]
pub struct JoinRequest {
    pub room: String,
    pub profile: Profile,
    /// From an earlier [`ServerMsg::Joined`], to take the old slot back.
    pub resume: Option<Resume>,
}

/// What to say when entering a server's shared world (protocol version 5, #759) instead of a room.
#[derive(Clone, Debug)]
pub struct WorldJoin {
    pub profile: Profile,
    /// From an earlier [`ServerMsg::Joined`], to take the old place back (in the same instance when it has room).
    pub resume: Option<Resume>,
    /// The instance to enter (a friend's, from [`ServerMsg::Worlds`] or [`ServerMsg::World`]); `None`: the server's
    /// pick.
    pub instance: Option<u16>,
}

/// A room or the shared world.
#[derive(Clone, Debug)]
enum Joining {
    Room(JoinRequest),
    World(WorldJoin),
}

impl Joining {
    fn profile(&self) -> &Profile {
        match self {
            Joining::Room(j) => &j.profile,
            Joining::World(w) => &w.profile,
        }
    }

    fn msg(&self, features: u32) -> ClientMsg {
        match self {
            Joining::Room(j) => {
                ClientMsg::Join { room: j.room.clone(), profile: j.profile.clone(), resume: j.resume, features }
            }
            Joining::World(w) => {
                ClientMsg::JoinWorld { profile: w.profile.clone(), resume: w.resume, instance: w.instance, features }
            }
        }
    }
}

/// Connection options.
#[derive(Clone, Debug)]
pub struct ClientOptions {
    /// Free text for the server's log (the game's version).
    pub build: String,
    /// Tests: after the hello went out, the connection's thread does nothing for this long (a game whose frame or
    /// machine is slow), so what the server sends meanwhile is read late, in one go. Default zero.
    #[doc(hidden)]
    pub stall_after_hello: Duration,
    /// Tests: the seeded lossy link this client sends through.
    pub link: Option<LinkProfile>,
    /// How long each wait of the connection may take (the QUIC handshake, each message of the code's proof). A slow link
    /// that keeps progressing gets this long (default [`crate::CONNECT_TIMEOUT`], the server's whole-join cap); a host
    /// that does not answer at all is given up on sooner, when QUIC's idle timeout ([`crate::IDLE_TIMEOUT`]) ends.
    pub connect_timeout: Duration,
    /// Connect through a relay (`ob-server --relay`) instead of straight to the host: the code's address is not used.
    pub relay: Option<crate::RelayVia>,
    /// Find the host of a room code through a meeting server: direct, then punched, then relayed
    /// ([`crate::connect_room`]); the code's address is not used.
    pub meet: Option<Meet>,
    /// How the others could reach this player as a successor (#718), sent once joined. `None`: a join through a
    /// meeting server reports [`Reach::rendezvous`] (the meeting server and its relay are how the others would find
    /// it), any other join reports nothing until the game calls [`Client::report_reach`].
    pub reach: Option<Reach>,
    /// Only accept a host whose certificate has this fingerprint (#719: the successor everybody holds the fingerprint
    /// of). Checked before anything is sent; a short or room code's secret proves the host too, but a secret is
    /// known to every player in the room, so a player could pose as the successor with it: the pin is what stops that.
    pub pin: Option<[u8; crate::FINGERPRINT_LEN]>,
    /// Take typed chat ([`features::CHAT`]) when the server offers it. Off by default: a game asks for it.
    pub chat: bool,
    /// Take shared traffic ([`features::TRAFFIC`], #864) when the server offers it. Off by default: a game that runs
    /// free roam's traffic asks for it (a client without a world would be grouped and run no cars for the others).
    pub traffic: bool,
    /// Take player challenges ([`features::CHALLENGES`], version 6, #778) when the server offers them. Off by default:
    /// a game asks for them when it shows the challenge popup.
    pub challenges: bool,
    /// The key to chat under (its proof for this connection is sent after the join). `None`: a key made for this
    /// client alone, in memory, so mutes and bans by key last only as long as the client.
    pub chat_key: Option<Arc<crate::player_key::PlayerKey>>,
    /// Game rooms on a server (version 5, #764): instead of joining a room by name, ask the server for its lobby games
    /// as soon as it has said hello. `None` (the default): the room join of every other path.
    pub games: Option<GameAsk>,
}

/// What a client of a server's game rooms asks first (version 5, #762/#764): sent in the place of the room join, once the
/// server's hello is in, with the features this client takes. The player's own name, car and colour are
/// [`JoinRequest::profile`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameAsk {
    /// The server's open games from number `from` on ([`ClientMsg::ListGames`]); the connection stays outside any
    /// room, so more can be asked with [`Client::send`].
    List { from: u32 },
    /// Make a lobby game with this setup and be its host ([`ClientMsg::CreateGame`]).
    Create { setup: LobbySetup },
    /// Join a lobby game by its number in the list or its join code ([`ClientMsg::JoinGame`]).
    Join { target: GameTarget },
    /// Enter the server's Server Lobby ([`ClientMsg::EnterHub`], #772): presence, the pushed lobby list and invites;
    /// the connection stays outside any room, so a game can still be made or joined on it with [`Client::send`].
    Hub,
    /// Accept an invite ([`ClientMsg::AnswerInvite`], #774): only on the Server Lobby's connection, where the server
    /// joins the game the invite names as it does for [`ClientMsg::JoinGame`].
    Accept { invite: u32 },
}

/// A room code joined through a meeting server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meet {
    pub rendezvous: std::net::SocketAddr,
    pub code: crate::RoomCode,
    /// Fall back to the relay on the meeting server's port.
    pub relay: bool,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self { build: String::new(), stall_after_hello: Duration::ZERO, link: None, connect_timeout: crate::CONNECT_TIMEOUT, relay: None, meet: None, reach: None, pin: None, chat: false, traffic: false, challenges: false, chat_key: None, games: None }
    }
}

/// What the connection reports, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum ClientEvent {
    /// The QUIC connection is up and the host is proven: the certificate matched the pin (long code), or both ends
    /// proved the secret over this connection (short or room code).
    Connected,
    /// A control message from the server (hello, joined, room state, race events, errors, refusal, kick).
    Msg(ServerMsg),
    /// Another player's pose. `local_us` is when it arrived, on [`Client::local_us`]'s clock. Every pose is passed
    /// on, also one that overtook a newer one on the way: the receiver orders them by `seq` and `sent_us`.
    Pose { player: u32, pose: Pose, local_us: u64 },
    /// Shared traffic cars from the group's game that runs them (version 5, #864), as the server picked them for this
    /// player.
    Traffic { batch: TrafficBatch, local_us: u64 },
    /// The connection ended (the text is for the player; no secrets). The last event.
    Closed(String),
}

enum Cmd {
    Control(ClientMsg),
    Pose(Pose),
    Traffic(TrafficBatch),
    Close,
    Abandon,
}

pub(crate) struct Shared {
    origin: Instant,
    clock: Mutex<ClockSync>,
    stats: Mutex<NetStats>,
    pose_hz: AtomicU8,
    next_seq: AtomicU64,
    /// The latest server time handed out: the estimate never goes back (see [`Client::server_time_us`]).
    last_server_us: AtomicU64,
    /// The host's address and the fingerprint of its certificate, once the connection proved it (the secret's
    /// exchange for a short code, the pin for a long one).
    host: Mutex<Option<(std::net::SocketAddr, [u8; crate::FINGERPRINT_LEN])>>,
    /// How the connection reached the host, once it is up.
    path: Mutex<Option<crate::PathKind>>,
    /// The handover this client has been told of (#718).
    handover: Mutex<HandoverView>,
    /// When the server was last heard from (anything: a message, a pose, a clock answer), microseconds since `origin`.
    rx_us: AtomicU64,
    /// The slot this client holds on the server, from [`ServerMsg::Joined`].
    joined: Mutex<Option<Resume>>,
    /// The room's secret as this client holds it (a short or room code), for proving itself again to a successor.
    secret: Option<crate::Secret>,
    /// The meeting server this client found the host through.
    meet: Option<Meet>,
    /// The features the server's hello offered.
    server_features: AtomicU32,
    /// The features both the server and this client's join have (set when the join is sent).
    features: AtomicU32,
}

/// What the server told this client about the host's handover.
#[derive(Default)]
struct HandoverView {
    /// The successor and its key's fingerprint, as announced; the fingerprint is held before the host leaves.
    successor: Option<SuccessorInfo>,
    /// The server key this client made when it was asked to be the successor; kept for the life of the client.
    identity: Option<crate::ServerIdentity>,
    /// The meeting server's room part and handover token, given to the successor alone.
    token: Option<(u32, [u8; 16])>,
    /// Who is in the room, for the successor ([`ServerMsg::Roster`]).
    roster: Option<HandoverRoster>,
    /// The race the room runs, for the successor ([`ServerMsg::RaceCarry`]).
    race: Option<RaceCarry>,
    /// Every player holds the fingerprint.
    ready: bool,
}

/// Everything a client was told about the host's handover (#718, used by #719).
#[derive(Clone, Default)]
pub struct HandoverState {
    /// The successor and the fingerprint of the key it made in advance.
    pub successor: Option<SuccessorInfo>,
    /// Set when this client is the successor: the server key it made.
    pub identity: Option<crate::ServerIdentity>,
    /// Set when this client is the successor and the host registered with a meeting server.
    pub token: Option<(u32, [u8; 16])>,
    /// Set when this client is the successor: the room as the host last told it.
    pub roster: Option<HandoverRoster>,
    /// Set when this client is the successor and a race runs: the race as the host last told it (#720).
    pub race: Option<RaceCarry>,
    /// The host's clock as this client estimates it at the moment of the call (microseconds), for moving the race's
    /// times onto the successor's own clock.
    pub host_clock_us: u64,
    /// Every player held the successor's fingerprint when the host was last heard from.
    pub ready: bool,
}

/// A connection to a server.
pub struct Client {
    cmd: tmpsc::UnboundedSender<Cmd>,
    events: Mutex<mpsc::Receiver<ClientEvent>>,
    shared: Arc<Shared>,
    last_pose: Mutex<Option<Instant>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Client {
    /// Starts connecting to the server in `code` and, once it says hello, joins as `join` says. Returns at once;
    /// progress arrives as [`ClientEvent`]s.
    pub fn connect(code: &JoinCode, join: JoinRequest, opts: ClientOptions) -> Result<Client, NetError> {
        Self::start(code, Joining::Room(join), opts)
    }

    /// [`Client::connect`] for the server's shared world (#759): once the server says hello, enters a world instance as
    /// `join` says. The server must offer [`features::WORLD`]; one that does not refuses the join
    /// ([`RefuseReason::NoWorld`]).
    pub fn connect_world(code: &JoinCode, join: WorldJoin, opts: ClientOptions) -> Result<Client, NetError> {
        Self::start(code, Joining::World(join), opts)
    }

    fn start(code: &JoinCode, join: Joining, opts: ClientOptions) -> Result<Client, NetError> {
        crate::note_attempt();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let shared = Arc::new(Shared {
            origin: Instant::now(),
            clock: Mutex::new(ClockSync::new()),
            stats: Mutex::new(NetStats::default()),
            pose_hz: AtomicU8::new(30),
            next_seq: AtomicU64::new(0),
            last_server_us: AtomicU64::new(0),
            host: Mutex::new(None),
            path: Mutex::new(None),
            handover: Mutex::new(HandoverView::default()),
            rx_us: AtomicU64::new(0),
            joined: Mutex::new(None),
            secret: match (code.auth, opts.meet) {
                (_, Some(m)) => Some(m.code.secret),
                (crate::Auth::Secret(s), None) => Some(s),
                (crate::Auth::Fingerprint(_), None) => None,
            },
            meet: opts.meet,
            server_features: AtomicU32::new(0),
            features: AtomicU32::new(0),
        });
        let (cmd, cmd_rx) = tmpsc::unbounded_channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let code = *code;
        let sh = shared.clone();
        let thread = std::thread::Builder::new().name("ob-net-client".into()).spawn(move || {
            let tx = ev_tx.clone();
            let r = rt.block_on(run(code, join, opts, sh, cmd_rx, ev_tx));
            if let Err(e) = r {
                let _ = tx.send(ClientEvent::Closed(e));
            }
        })?;
        Ok(Client { cmd, events: Mutex::new(ev_rx), shared, last_pose: Mutex::new(None), thread: Some(thread) })
    }

    /// Everything that happened since the last call, oldest first.
    pub fn poll_events(&self) -> Vec<ClientEvent> {
        let rx = self.events.lock().unwrap_or_else(|e| e.into_inner());
        rx.try_iter().collect()
    }

    /// Sends this player's pose, unless the server's rate cap says it is too soon (then `false`; the game just tries
    /// again with its next state). `seq` and `sent_us` are set here.
    pub fn send_pose(&self, mut pose: Pose) -> bool {
        let hz = self.shared.pose_hz.load(Ordering::Relaxed).max(1) as f64;
        let gap = Duration::from_secs_f64(0.95 / hz);
        {
            let mut last = self.last_pose.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            if last.is_some_and(|t| now.duration_since(t) < gap) {
                self.shared.stats.lock().unwrap_or_else(|e| e.into_inner()).poses_held_back += 1;
                return false;
            }
            *last = Some(now);
        }
        pose.seq = self.shared.next_seq.fetch_add(1, Ordering::Relaxed) as u16;
        pose.sent_us = self.server_time_us() as u32;
        self.cmd.send(Cmd::Pose(pose)).is_ok()
    }

    /// Sends shared traffic cars this game runs for its group (#864), at most `limits::TRAFFIC_BATCH` a call (more are
    /// cut off). Unreliable, as poses: the next send replaces a lost one.
    pub fn send_traffic(&self, mut batch: TrafficBatch) -> bool {
        batch.cars.truncate(ob_net_proto::limits::TRAFFIC_BATCH);
        self.cmd.send(Cmd::Traffic(batch)).is_ok()
    }

    /// Sends a control message (`Say`, `PickRace`, `RaceReady`, `FinishReport`, `AbortRace`, `SetProfile`, `Leave`).
    pub fn send(&self, msg: ClientMsg) {
        let _ = self.cmd.send(Cmd::Control(msg));
    }

    pub fn say(&self, phrase: u16) {
        self.send(ClientMsg::Say { phrase });
    }

    /// The features the server's hello offered (0 until it said hello).
    pub fn server_features(&self) -> u32 {
        self.shared.server_features.load(Ordering::Relaxed)
    }

    /// The features both this client and the server have: what may be used (0 until the join was sent).
    pub fn features(&self) -> u32 {
        self.shared.features.load(Ordering::Relaxed)
    }

    /// Typed chat is on: the server offers it and this client took it ([`ClientOptions::chat`]).
    pub fn chat_on(&self) -> bool {
        self.features() & features::CHAT != 0
    }

    /// Sends what the player typed as a chat line, cleaned first ([`chat_clean`]: only characters the native font
    /// draws, one line, at most [`limits::CHAT_CHARS`]). `false`: chat is not on, or nothing was left to send. The
    /// server answers with the line ([`ServerMsg::Chat`]) or why not ([`ServerMsg::ChatRefused`]).
    pub fn chat(&self, typed: &str) -> bool {
        let text = chat_clean(typed);
        if !self.chat_on() || text.is_empty() {
            return false;
        }
        self.send(ClientMsg::Chat { text });
        true
    }

    /// The server's operator takes chat reports ([`features::REPORT`], #761): the server offers it and this client took
    /// it. A game shows Report only then.
    pub fn reports_on(&self) -> bool {
        self.features() & features::REPORT != 0
    }

    /// Reports `player`'s chat to the server's operator ([`ClientMsg::ChatReport`]): only after the player confirmed
    /// it. Never answered. `false`: reports are not on, nothing was sent.
    pub fn report(&self, player: u32) -> bool {
        if !self.reports_on() {
            return false;
        }
        self.send(ClientMsg::ChatReport { player });
        true
    }

    /// Host: mutes or unmutes another player's chat for the whole room. `false`: chat is not on.
    pub fn chat_mute(&self, player: u32, muted: bool) -> bool {
        if !self.chat_on() {
            return false;
        }
        self.send(ClientMsg::ChatMute { player, muted });
        true
    }

    /// Host: pick the race everybody loads.
    pub fn pick_race(&self, setup: RaceSetup) {
        self.send(ClientMsg::PickRace(setup));
    }

    /// Host: pick a race that is a career event of the host's own career (#787): the room loads `setup` as for
    /// [`Client::pick_race`] and every game hears the event's hash (`event`, never 0) right after the load.
    pub fn pick_career_race(&self, setup: RaceSetup, event: u32) {
        self.send(ClientMsg::PickCareerRace { setup, event });
    }

    /// This client has loaded the picked race.
    pub fn race_ready(&self) {
        self.send(ClientMsg::RaceReady);
    }

    /// This client finished: its time from the countdown's go, or its score.
    pub fn finish(&self, value: RaceValue) {
        self.send(ClientMsg::FinishReport(value));
    }

    /// Closes the connection politely (the last event is `Closed`).
    pub fn close(&self) {
        let _ = self.cmd.send(Cmd::Close);
    }

    /// Tests: drops the connection without telling the server (a crash or a pulled cable).
    #[doc(hidden)]
    pub fn abandon(&self) {
        let _ = self.cmd.send(Cmd::Abandon);
    }

    /// Microseconds since this client was made: the local clock events and [`Self::server_time_us`] refer to.
    pub fn local_us(&self) -> u64 {
        self.shared.origin.elapsed().as_micros() as u64
    }

    /// The server's clock now, microseconds (the clock `go_at_us` of a countdown is on). A guess from the hello
    /// first, then the best clock-sync sample. It never goes back: when a better sample moves the estimate back, it
    /// holds until the clock has caught up (poses are stamped with it, and their receivers order by it).
    pub fn server_time_us(&self) -> u64 {
        let l = self.local_us();
        let t = self.shared.clock.lock().unwrap_or_else(|e| e.into_inner()).server_time_us(l);
        self.shared.last_server_us.fetch_max(t, Ordering::Relaxed).max(t)
    }

    /// Local time (on [`Self::local_us`]'s clock) at which the server clock reads `server_us`.
    pub fn local_time_of(&self, server_us: u64) -> i64 {
        self.shared.clock.lock().unwrap_or_else(|e| e.into_inner()).local_time_us(server_us)
    }

    /// Clock-sync answers so far (the offset is a first guess while this is 0).
    pub fn clock_samples(&self) -> usize {
        self.shared.clock.lock().unwrap_or_else(|e| e.into_inner()).samples()
    }

    /// The fingerprint of the host's certificate, once the connection proved the host (after
    /// [`ClientEvent::Connected`]).
    pub fn host_fingerprint(&self) -> Option<[u8; crate::FINGERPRINT_LEN]> {
        lock(&self.shared.host).map(|(_, f)| f)
    }

    /// The code to come back with after a dropped connection, together with the resume token of
    /// [`ServerMsg::Joined`]: the same address, pinned to the certificate this connection proved. A host that renewed
    /// its room code meanwhile still takes it; a different host (another certificate) is refused.
    pub fn resume_code(&self) -> Option<JoinCode> {
        lock(&self.shared.host).map(|(a, f)| JoinCode::new(a, f))
    }

    /// How long the server has been silent: no message, pose or clock answer. A live server answers a clock ping every
    /// half second, so a few seconds means the host is gone or unreachable (#719).
    pub fn silent_for(&self) -> Duration {
        let now = self.local_us();
        Duration::from_micros(now.saturating_sub(self.shared.rx_us.load(Ordering::Relaxed)))
    }

    /// The slot this client holds on the server (`None` until joined): what it presents to take the slot back.
    pub fn resume(&self) -> Option<Resume> {
        *lock(&self.shared.joined)
    }

    /// The room's secret as this client holds it (`None`: it joined with a long code).
    pub fn room_secret(&self) -> Option<crate::Secret> {
        self.shared.secret
    }

    /// The meeting server this client found the host through, if any.
    pub fn meet(&self) -> Option<Meet> {
        self.shared.meet
    }

    /// What this client was told about the handover, in one piece.
    pub fn handover_state(&self) -> HandoverState {
        let h = lock(&self.shared.handover);
        HandoverState {
            successor: h.successor.clone(),
            identity: h.identity.clone(),
            token: h.token,
            roster: h.roster.clone(),
            race: h.race.clone(),
            host_clock_us: self.server_time_us(),
            ready: h.ready,
        }
    }

    /// Says how the others could reach this player if it had to host (#718); the server picks the successor from
    /// the players that can be reached. Sent again whenever it changes (a port got mapped).
    pub fn report_reach(&self, reach: Reach) {
        self.send(ClientMsg::Reach(reach));
    }

    /// The successor the host named, and the fingerprint of the server key it made in advance (`None`: none now).
    /// Every player holds this before the host leaves ([`Self::handover_ready`]).
    pub fn successor(&self) -> Option<SuccessorInfo> {
        lock(&self.shared.handover).successor.clone()
    }

    /// Whether the server said every player holds the successor's fingerprint.
    pub fn handover_ready(&self) -> bool {
        lock(&self.shared.handover).ready
    }

    /// The server key this client made when the server named it successor (`None` if it is not the successor). Its
    /// fingerprint is the one announced to everybody.
    pub fn successor_identity(&self) -> Option<crate::ServerIdentity> {
        lock(&self.shared.handover).identity.clone()
    }

    /// The room part and handover token of the host's meeting-server registration, given to the successor alone: with
    /// it [`crate::rendezvous::Mode::Takeover`] takes the room part over.
    pub fn handover_token(&self) -> Option<(u32, [u8; 16])> {
        lock(&self.shared.handover).token
    }

    /// How the connection reached the host (`None` until it is up).
    pub fn path(&self) -> Option<crate::PathKind> {
        *lock(&self.shared.path)
    }

    pub fn stats(&self) -> NetStats {
        *self.shared.stats.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::Close);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

async fn write_frame(send: &mut quinn::SendStream, msg: &ClientMsg) -> Result<(), String> {
    let f = encode_control(msg).map_err(|e| e.to_string())?;
    send.write_all(&f).await.map_err(|e| e.to_string())
}

async fn run(
    code: JoinCode,
    join: Joining,
    opts: ClientOptions,
    sh: Arc<Shared>,
    mut cmd_rx: tmpsc::UnboundedReceiver<Cmd>,
    ev: mpsc::Sender<ClientEvent>,
) -> Result<(), String> {
    // Connecting can take a while on a poor link: closing the client (the player cancels) ends it at once.
    let connecting = async {
        match opts.meet {
            Some(m) => crate::connect_room(m.code, m.rendezvous, m.relay, opts.link, opts.connect_timeout)
                .await
                .map_err(|e| e.to_string()),
            None => {
                let (e, c) = crate::connect_raw_via(&code, opts.relay, opts.link, opts.connect_timeout)
                    .await
                    .map_err(|e| e.to_string())?;
                let path = if opts.relay.is_some() { crate::PathKind::Relayed } else { crate::PathKind::Direct };
                Ok((e, c, code.addr, path))
            }
        }
    };
    let cancelled = async {
        loop {
            match cmd_rx.recv().await {
                Some(Cmd::Close | Cmd::Abandon) | None => break,
                Some(_) => {}
            }
        }
    };
    let (endpoint, conn, host_addr, path) = tokio::select! {
        r = connecting => r.map_err(|why| {
            if why.contains("timed out") {
                "could not reach the host: no answer. Check the code, that the host is online and that its UDP port is reachable".to_string()
            } else {
                why
            }
        })?,
        () = cancelled => return Ok(()),
    };
    let connected_at = Instant::now();
    *lock(&sh.path) = Some(path);
    if let Some(fp) = crate::pake::peer_fingerprint(&conn) {
        // A relayed host's address is a synthetic one of this socket: no long code can resume through it.
        if !crate::relay::is_synthetic(host_addr) {
            *lock(&sh.host) = Some((host_addr, fp));
        }
    }
    if let Some(pin) = opts.pin {
        if crate::pake::peer_fingerprint(&conn) != Some(pin) {
            conn.close(3u32.into(), b"not the successor");
            return Err("that host is not the successor the room announced".into());
        }
    }
    sh.rx_us.store(sh.origin.elapsed().as_micros() as u64, Ordering::Relaxed);
    let _ = ev.send(ClientEvent::Connected);
    let (mut send, mut recv) = conn.open_bi().await.map_err(|e| e.to_string())?;
    write_frame(&mut send, &ClientMsg::Hello { version: PROTOCOL_VERSION, build: opts.build.clone() }).await?;
    if !opts.stall_after_hello.is_zero() {
        std::thread::sleep(opts.stall_after_hello);
    }

    let mut frames = FrameReader::new();
    let mut buf = vec![0u8; 8192];
    let mut ping = tokio::time::interval(Duration::from_millis(250));
    let mut ping_id: u16 = 0;
    let mut slow_pings_from = Instant::now();
    let mut pose_dgrams = 0u64;
    let mut result: Result<(), String> = Ok(());
    let mut chat_key = opts.chat_key.clone();

    'main: loop {
        // Biased, the control stream before the datagrams: when the connection ended with a message (a refusal, a
        // kick notice) still unread, both branches are ready and the message must win over the "connection lost"
        // the datagram side reports, or the player never learns why.
        tokio::select! {
            biased;
            cmd = cmd_rx.recv() => match cmd {
                None | Some(Cmd::Close) => {
                    let _ = write_frame(&mut send, &ClientMsg::Leave).await;
                    conn.close(0u32.into(), b"bye");
                    let _ = ev.send(ClientEvent::Closed("disconnected".into()));
                    break 'main;
                }
                Some(Cmd::Abandon) => {
                    std::mem::forget(conn);
                    std::mem::forget(endpoint);
                    let _ = ev.send(ClientEvent::Closed("abandoned".into()));
                    return Ok(());
                }
                Some(Cmd::Control(m)) => {
                    if let Err(e) = write_frame(&mut send, &m).await {
                        result = Err(e);
                        break 'main;
                    }
                }
                Some(Cmd::Pose(p)) => {
                    // Compact when the server takes it (an older one does not offer the bit) and the pose fits.
                    let compact = sh.features.load(Ordering::Relaxed) & features::COMPACT_POSE != 0 && PackedPose::fits(&p);
                    let up = if compact { DatagramUp::PoseQ(PackedPose::pack(&p)) } else { DatagramUp::Pose(p) };
                    if let Ok(b) = encode_datagram(&up) {
                        if conn.send_datagram(b.into()).is_ok() {
                            lock(&sh.stats).poses_sent += 1;
                        }
                    }
                }
                Some(Cmd::Traffic(t)) => {
                    if let Ok(b) = encode_datagram(&DatagramUp::Traffic(t)) {
                        let _ = conn.send_datagram(b.into());
                    }
                }
            },
            r = recv.read(&mut buf) => match r {
                Ok(Some(n)) => {
                    sh.rx_us.store(sh.origin.elapsed().as_micros() as u64, Ordering::Relaxed);
                    frames.push(&buf[..n]);
                    loop {
                        match frames.next_frame() {
                            Ok(Some(p)) => match decode_control::<ServerMsg>(&p) {
                                Ok(m) => {
                                    match &m {
                                        ServerMsg::Hello { server_time_us, pose_hz, features: offered, .. } => {
                                            let l = sh.origin.elapsed().as_micros() as u64;
                                            lock(&sh.clock).note_hello(*server_time_us, l);
                                            sh.pose_hz.store((*pose_hz).clamp(1, 120), Ordering::Relaxed);
                                            // A feature is used only when both sides have its bit.
                                            let mut take = features::THIS_BUILD;
                                            if !opts.chat {
                                                // No chat, nothing to report (#761).
                                                take &= !(features::CHAT | features::REPORT);
                                            }
                                            if !opts.traffic {
                                                take &= !features::TRAFFIC;
                                            }
                                            if !opts.challenges {
                                                take &= !features::CHALLENGES;
                                            }
                                            sh.server_features.store(*offered, Ordering::Relaxed);
                                            sh.features.store(take & *offered, Ordering::Relaxed);
                                            let j = match &opts.games {
                                                None => join.msg(take),
                                                Some(GameAsk::List { from }) => ClientMsg::ListGames { from: *from },
                                                Some(GameAsk::Create { setup }) => ClientMsg::CreateGame {
                                                    profile: join.profile().clone(),
                                                    setup: setup.clone(),
                                                    features: take,
                                                },
                                                Some(GameAsk::Accept { invite }) => {
                                                    ClientMsg::AnswerInvite { invite: *invite, accept: true }
                                                }
                                                Some(GameAsk::Hub) => ClientMsg::EnterHub {
                                                    profile: join.profile().clone(),
                                                    features: take,
                                                },
                                                Some(GameAsk::Join { target }) => ClientMsg::JoinGame {
                                                    target: *target,
                                                    profile: join.profile().clone(),
                                                    features: take,
                                                },
                                            };
                                            if let Err(e) = write_frame(&mut send, &j).await {
                                                result = Err(e);
                                                break 'main;
                                            }
                                        }
                                        ServerMsg::Joined { player, token } => {
                                            *lock(&sh.joined) = Some(Resume { player: *player, token: *token });
                                            let reach = opts.reach.clone().or_else(|| opts.meet.map(|_| Reach::rendezvous()));
                                            if let Some(r) = reach {
                                                if let Err(e) = write_frame(&mut send, &ClientMsg::Reach(r)).await {
                                                    result = Err(e);
                                                    break 'main;
                                                }
                                            }
                                            // Chat: prove the key for this connection before the first line. The
                                            // shared world asks for the key whether or not there is chat (#760).
                                            let world = matches!(join, Joining::World(_));
                                            if world || sh.features.load(Ordering::Relaxed) & features::CHAT != 0 {
                                                if chat_key.is_none() {
                                                    chat_key = crate::player_key::PlayerKey::generate().ok().map(Arc::new);
                                                }
                                                let proof = chat_key.as_ref().zip(crate::player_key::room_binding(&conn));
                                                if let Some((k, b)) = proof {
                                                    let m = ClientMsg::ChatKey(crate::player_key::prove_room_key(k, &b));
                                                    if let Err(e) = write_frame(&mut send, &m).await {
                                                        result = Err(e);
                                                        break 'main;
                                                    }
                                                }
                                            }
                                        }
                                        ServerMsg::BeSuccessor => {
                                            // Make the server key now, so its fingerprint is known to all in advance.
                                            let fp = {
                                                let mut h = lock(&sh.handover);
                                                if h.identity.is_none() {
                                                    h.identity = crate::ServerIdentity::generate().ok();
                                                }
                                                h.identity.as_ref().map(|i| i.fingerprint())
                                            };
                                            if let Some(fingerprint) = fp {
                                                if let Err(e) = write_frame(&mut send, &ClientMsg::SuccessorKey { fingerprint }).await {
                                                    result = Err(e);
                                                    break 'main;
                                                }
                                            }
                                        }
                                        ServerMsg::HubEntered { .. } => {
                                            // The Server Lobby's chat (#774): the same key proof, on this connection, before the first line.
                                            if sh.features.load(Ordering::Relaxed) & features::CHAT != 0 {
                                                if chat_key.is_none() {
                                                    chat_key = crate::player_key::PlayerKey::generate().ok().map(Arc::new);
                                                }
                                                let proof = chat_key.as_ref().zip(crate::player_key::room_binding(&conn));
                                                if let Some((k, b)) = proof {
                                                    let m = ClientMsg::ChatKey(crate::player_key::prove_room_key(k, &b));
                                                    if let Err(e) = write_frame(&mut send, &m).await {
                                                        result = Err(e);
                                                        break 'main;
                                                    }
                                                }
                                            }
                                        }
                                        ServerMsg::Successor(info) => {
                                            {
                                                let mut h = lock(&sh.handover);
                                                // A key this client made that is no longer the announced one (the server
                                                // withdrew or replaced it) is not the successor's any more, nor its token.
                                                let mine = h.identity.as_ref().map(|i| i.fingerprint());
                                                if mine.is_some() && mine != info.as_ref().map(|i| i.fingerprint) {
                                                    h.identity = None;
                                                    h.token = None;
                                                }
                                                h.successor = info.clone();
                                                h.ready = false;
                                            }
                                            if let Some(i) = info {
                                                let a = ClientMsg::SuccessorAck { fingerprint: i.fingerprint };
                                                if let Err(e) = write_frame(&mut send, &a).await {
                                                    result = Err(e);
                                                    break 'main;
                                                }
                                            }
                                        }
                                        ServerMsg::HandoverToken { room, token } => lock(&sh.handover).token = Some((*room, *token)),
                                        ServerMsg::HandoverReady { .. } => lock(&sh.handover).ready = true,
                                        ServerMsg::Roster(r) => lock(&sh.handover).roster = Some(r.clone()),
                                        ServerMsg::RaceCarry(c) => lock(&sh.handover).race = c.clone(),
                                        ServerMsg::Refused(_) | ServerMsg::Kicked(_) => {}
                                        _ => {}
                                    }
                                    let _ = ev.send(ClientEvent::Msg(m));
                                }
                                Err(e) => {
                                    result = Err(format!("the server sent a bad message ({e})"));
                                    break 'main;
                                }
                            },
                            Ok(None) => break,
                            Err(_) => {
                                result = Err("the server sent a bad frame".into());
                                break 'main;
                            }
                        }
                    }
                }
                Ok(None) => { result = Err("the server closed the connection".into()); break 'main; }
                Err(e) => { result = Err(format!("connection lost: {e}")); break 'main; }
            },
            _ = ping.tick() => {
                let t0 = sh.origin.elapsed().as_micros() as u64;
                ping_id = ping_id.wrapping_add(1);
                if let Ok(b) = encode_datagram(&DatagramUp::ClockPing { id: ping_id, client_us: t0 }) {
                    let _ = conn.send_datagram(b.into());
                }
                // Four pings a second for the first two seconds and until eight answers are in (a lossy link loses
                // some, and the first ones queue behind the handshake), at most ten seconds; then two a second.
                let fast_for = slow_pings_from.elapsed();
                let answers = lock(&sh.clock).samples();
                if (fast_for > Duration::from_secs(2) && answers >= 8) || fast_for > Duration::from_secs(10) {
                    // Twice a second: a silent server is told from a quiet one within two seconds (#719).
                    ping = tokio::time::interval(Duration::from_millis(500));
                    ping.reset();
                    slow_pings_from = Instant::now() + Duration::from_secs(100_000);
                }
                let s = conn.stats();
                let mut st = lock(&sh.stats);
                let q = s.path.rtt.as_secs_f32() * 1000.0;
                st.rtt_ms = lock(&sh.clock).rtt_us().map(|r| r as f32 / 1000.0).unwrap_or(q);
                st.loss = if s.path.sent_packets > 0 { s.path.lost_packets as f32 / s.path.sent_packets as f32 } else { 0.0 };
                st.bytes_sent = s.udp_tx.bytes;
                st.bytes_received = s.udp_rx.bytes;
                st.connected_s = connected_at.elapsed().as_secs_f32();
            }
            d = conn.read_datagram() => match d {
                Ok(bytes) => {
                    sh.rx_us.store(sh.origin.elapsed().as_micros() as u64, Ordering::Relaxed);
                    lock(&sh.stats).bytes_received += bytes.len() as u64;
                    match decode_datagram::<DatagramDown>(&bytes) {
                        Ok(DatagramDown::PoseBatch(batch)) => {
                            let local_us = sh.origin.elapsed().as_micros() as u64;
                            for b in batch.0 {
                                if let Some(pose) = b.pose.unpack() {
                                    pose_dgrams += 1;
                                    lock(&sh.stats).poses_received = pose_dgrams;
                                    let _ = ev.send(ClientEvent::Pose { player: b.player, pose, local_us });
                                }
                            }
                        }
                        Ok(DatagramDown::Pose { player, pose }) => {
                            // The full pose: from a server without compact poses, or one that does not fit them. Every
                            // pose is passed on, also one that overtook a newer one: the game orders by time.
                            {
                                pose_dgrams += 1;
                                lock(&sh.stats).poses_received = pose_dgrams;
                                let local_us = sh.origin.elapsed().as_micros() as u64;
                                let _ = ev.send(ClientEvent::Pose { player, pose, local_us });
                            }
                        }
                        Ok(DatagramDown::Traffic(batch)) => {
                            let local_us = sh.origin.elapsed().as_micros() as u64;
                            let _ = ev.send(ClientEvent::Traffic { batch, local_us });
                        }
                        Ok(DatagramDown::ClockPong { client_us, server_us, .. }) => {
                            let t3 = sh.origin.elapsed().as_micros() as u64;
                            lock(&sh.clock).add_sample(client_us, server_us, t3);
                        }
                        Err(_) => {}
                    }
                }
                Err(e) => { result = Err(format!("connection lost: {e}")); break 'main; }
            },
        }
    }
    if let Err(e) = &result {
        let _ = ev.send(ClientEvent::Closed(e.clone()));
    }
    conn.close(0u32.into(), b"bye");
    let _ = tokio::time::timeout(Duration::from_millis(500), endpoint.wait_idle()).await;
    Ok(())
}
