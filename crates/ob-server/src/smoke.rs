//! The test server's smoke case (#783): what a tester does in the first minute, scripted. Two games join one room on
//! the server (connect), the host stages a game and the guest marks itself ready (lobby), they type to each other
//! (chat), the host starts the race, both load, drive the countdown, report a finish and see the same results (race),
//! and both leave. The challenge step waits for the challenge protocol (#778) and is printed as a skip, never a pass.
//!
//! Run by `ob-rv-probe smoke JOIN_CODE [BUILD]` after every deploy (scripts/checks/online_two_hosts.sh case
//! `test-server`, and by hand: docs/testing-the-online-test-server.md) and by this crate's tests against a server on
//! loopback. A game that the server's build pin refuses fails the first step with the server's own words.
use ob_net::{Client, ClientEvent, ClientOptions, JoinCode, JoinRequest};
use ob_net_proto::*;
use std::time::{Duration, Instant};

/// How a step went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ok(String),
    Skip(String),
    Fail(String),
}

/// One printed line: `SMOKE <step> <ok|SKIP|FAIL> <detail>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub name: &'static str,
    pub outcome: Outcome,
}

impl Step {
    pub fn line(&self) -> String {
        match &self.outcome {
            Outcome::Ok(d) => format!("SMOKE {} ok {d}", self.name),
            Outcome::Skip(d) => format!("SMOKE {} SKIP {d}", self.name),
            Outcome::Fail(d) => format!("SMOKE {} FAIL {d}", self.name),
        }
    }
}

/// True when every step passed or was skipped on purpose and the run got to its last step.
pub fn passed(steps: &[Step]) -> bool {
    steps.last().is_some_and(|s| s.name == "leave") && steps.iter().all(|s| !matches!(s.outcome, Outcome::Fail(_)))
}

struct Bot {
    name: &'static str,
    c: Client,
    id: Option<u32>,
    room: Option<RoomState>,
    chat: Vec<(u32, String)>,
    events: Vec<RaceEvent>,
    refused: Option<String>,
    closed: Option<String>,
}

impl Bot {
    fn join(code: &JoinCode, room: &str, name: &'static str, build: &str) -> Result<Bot, String> {
        let opts = ClientOptions { build: build.into(), chat: true, ..ClientOptions::default() };
        let req = JoinRequest { room: room.into(), profile: Profile { name: name.into(), car: 2, color: 0x336699 }, resume: None };
        let c = Client::connect(code, req, opts).map_err(|e| format!("{name} could not start: {e}"))?;
        Ok(Bot { name, c, id: None, room: None, chat: vec![], events: vec![], refused: None, closed: None })
    }

    fn poll(&mut self) {
        for e in self.c.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Joined { player, .. }) => self.id = Some(player),
                ClientEvent::Msg(ServerMsg::Room(r)) => self.room = Some(r),
                ClientEvent::Msg(ServerMsg::Chat { player, text }) => self.chat.push((player, text)),
                ClientEvent::Msg(ServerMsg::Race(r)) => self.events.push(r),
                ClientEvent::Msg(ServerMsg::Refused(why)) => self.refused = Some(refusal(&why)),
                ClientEvent::Msg(ServerMsg::Kicked(k)) => self.closed = Some(format!("{k:?}")),
                ClientEvent::Closed(why) => self.closed = Some(why),
                _ => {}
            }
        }
    }
}

fn refusal(why: &RefuseReason) -> String {
    match why {
        RefuseReason::Other(t) => t.clone(),
        RefuseReason::VersionMismatch { server } => format!("the server speaks online version {server}"),
        other => format!("{other:?}"),
    }
}

/// Polls both bots until `done` or the time is up; `Err` carries what a bot saw instead (a refusal, a close).
fn until(bots: &mut [&mut Bot; 2], secs: u64, what: &str, done: impl Fn(&[&mut Bot; 2]) -> bool) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        for b in bots.iter_mut() {
            b.poll();
            if let Some(w) = &b.refused {
                return Err(format!("{} was refused: {w}", b.name));
            }
            if let Some(w) = &b.closed {
                return Err(format!("{} lost the connection: {w}", b.name));
            }
        }
        if done(bots) {
            return Ok(());
        }
        if Instant::now() > end {
            return Err(format!("timed out after {secs} s waiting for {what}"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Runs the smoke case against the server `code` names; `build` is the build string the two games say. It stops at the
/// first failed step (the later ones would only repeat it).
pub fn run(code: &JoinCode, build: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut push = |name: &'static str, outcome: Outcome| {
        let fail = matches!(outcome, Outcome::Fail(_));
        steps.push(Step { name, outcome });
        !fail
    };
    // A room of its own, so a tester's room on the same server is never touched.
    let mut tag = [0u8; 3];
    let _ = getrandom::fill(&mut tag);
    let room = format!("smoke{:02x}{:02x}{:02x}", tag[0], tag[1], tag[2]);
    let t0 = Instant::now();

    let (mut a, mut b) = match (Bot::join(code, &room, "SmokeA", build), Bot::join(code, &room, "SmokeB", build)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            push("connect", Outcome::Fail(e));
            return steps;
        }
    };
    let both = |bots: &[&mut Bot; 2]| bots.iter().all(|b| b.id.is_some()) && bots.iter().all(|b| b.room.as_ref().is_some_and(|r| r.players.len() == 2));
    let r = until(&mut [&mut a, &mut b], 20, "both games to be in the room", both);
    if !push("connect", r.map(|_| format!("two games joined room {room} in {} ms", t0.elapsed().as_millis())).map_or_else(Outcome::Fail, Outcome::Ok)) {
        return steps;
    }
    // The first player in a room is its host.
    let (host, guest) = if a.room.as_ref().is_some_and(|r| Some(r.host) == a.id) { (&mut a, &mut b) } else { (&mut b, &mut a) };

    // Lobby: the host stages a game, the guest marks itself ready, both see the lobby with the guest ready.
    let setup = LobbySetup {
        name: "Smoke test".into(),
        race: RaceSetup { mode: RaceMode::Sprint, track: 4001, laps: 1, options: 0 },
        max_players: 4,
        access: Access::Open,
    };
    host.c.send(ClientMsg::StageSetup(setup.clone()));
    let r = until(&mut [host, guest], 10, "the staged game in the lobby", |bs| bs.iter().all(|b| b.room.as_ref().and_then(|r| r.lobby.as_ref()).is_some_and(|l| l.setup == setup)));
    let ok = push("lobby", r.map(|_| "the staged game \"Smoke test\" shows to both".to_string()).map_or_else(Outcome::Fail, Outcome::Ok));
    if !ok {
        return steps;
    }
    guest.c.send(ClientMsg::SetReady(true));
    let gid = guest.id.unwrap_or(0);
    let r = until(&mut [host, guest], 10, "the guest's ready mark", |bs| {
        bs.iter().all(|b| b.room.as_ref().is_some_and(|r| r.players.iter().any(|p| p.id == gid && p.state == LobbyState::Ready)))
    });
    if !push("lobby-ready", r.map(|_| "the ready mark shows to both".to_string()).map_or_else(Outcome::Fail, Outcome::Ok)) {
        return steps;
    }

    // Chat, both ways. A server without typed chat is a failure of the checklist: the test server runs with it.
    if !host.c.chat_on() || !guest.c.chat_on() {
        push("chat", Outcome::Fail("the server does not offer typed chat (it needs chat on, without no-chat)".into()));
        return steps;
    }
    host.c.chat("smoke hello from the host");
    guest.c.chat("smoke hello from the guest");
    let (hid, gid) = (host.id.unwrap_or(0), gid);
    let r = until(&mut [host, guest], 10, "both chat lines", |bs| {
        bs.iter().all(|b| b.chat.iter().any(|(p, t)| *p == hid && t == "smoke hello from the host") && b.chat.iter().any(|(p, t)| *p == gid && t == "smoke hello from the guest"))
    });
    if !push("chat", r.map(|_| "each line reached both players, from the right sender".to_string()).map_or_else(Outcome::Fail, Outcome::Ok)) {
        return steps;
    }

    // Race: start, load, countdown, a finish each, the same results for both.
    host.c.send(ClientMsg::Start);
    let r = until(&mut [host, guest], 60, "the race to load", |bs| bs.iter().all(|b| b.events.iter().any(|e| matches!(e, RaceEvent::Load { .. }))));
    let mut racers = None;
    if r.is_ok() {
        racers = host.events.iter().find_map(|e| if let RaceEvent::Load { racers, .. } = e { Some(racers.len()) } else { None });
        host.c.race_ready();
        guest.c.race_ready();
    }
    let r = r.and_then(|_| until(&mut [host, guest], 20, "the countdown", |bs| bs.iter().all(|b| b.events.iter().any(|e| matches!(e, RaceEvent::Countdown { .. })))));
    let go_at = host.events.iter().find_map(|e| if let RaceEvent::Countdown { go_at_us } = e { Some(*go_at_us) } else { None });
    let r = r.and_then(|_| {
        // Both report a finish a little after the server's go time (the server's shortest believed time is 1 s).
        let go = go_at.unwrap_or(0);
        let end = Instant::now() + Duration::from_secs(60);
        while host.c.server_time_us() < go + 3_600_000 {
            host.poll();
            guest.poll();
            if Instant::now() > end {
                return Err("the go time never came".to_string());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        host.c.finish(RaceValue::Time(3_000));
        guest.c.finish(RaceValue::Time(3_400));
        until(&mut [host, guest], 20, "the results", |bs| bs.iter().all(|b| b.events.iter().any(|e| matches!(e, RaceEvent::Results { .. }))))
    });
    let r = r.and_then(|_| {
        let res = |b: &Bot| b.events.iter().rev().find_map(|e| if let RaceEvent::Results { entries, .. } = e { Some(entries.clone()) } else { None });
        let (rh, rg) = (res(host).unwrap_or_default(), res(guest).unwrap_or_default());
        let finished = rh.iter().filter(|e| e.status == FinishStatus::Finished).count();
        if rh != rg {
            Err("the two games were given different results".to_string())
        } else if finished != 2 || rh.first().map(|e| e.player) != Some(hid) {
            Err(format!("the results are not the two finishes in order: {rh:?}"))
        } else {
            Ok(format!("{} racers loaded, the same results for both: host first, guest second", racers.unwrap_or(0)))
        }
    });
    if !push("race", r.map_or_else(Outcome::Fail, Outcome::Ok)) {
        return steps;
    }

    // Challenge: the protocol is #778, not merged. Said out loud, never a silent pass.
    push("challenge", Outcome::Skip("not run: the player challenge protocol (#778) is not in this build".into()));

    // Leave: both close politely; the server's room is gone with them (nothing to check from here but the close).
    host.c.close();
    guest.c.close();
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end && (host.closed.is_none() || guest.closed.is_none()) {
        host.poll();
        guest.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    let left = host.closed.is_some() && guest.closed.is_some();
    push("leave", if left { Outcome::Ok("both games closed their connections".into()) } else { Outcome::Fail("a connection did not close in 10 s".into()) });
    steps
}
