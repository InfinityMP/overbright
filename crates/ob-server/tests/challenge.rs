//! Player challenges (version 6, #778) on the Hub with a fake clock: the feature on both sides, the ask, its
//! refusals, decline, withdraw, expiry, a player leaving, the accepted race for the two of them only (in a host room
//! and in the shared world, two at once there), the result rule (it counts only when the server saw both cars race),
//! flagged and forged finishes, the same verdict at 30, 60, 120 and 200 frames per second, and an older build
//! refused with words.

use ob_net_proto::*;
use ob_server::{Hub, Out, ServerConfig, TrackRules, TrackTable};

const MS: u64 = 1000;
const S: u64 = 1_000_000;

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0x00FF00 }
}

fn circuit() -> ChallengeRace {
    ChallengeRace { mode: RaceMode::Circuit, track: 4021, laps: 2, direction: Direction::Forward }
}

fn sprint() -> ChallengeRace {
    ChallengeRace { mode: RaceMode::Sprint, track: 4021, laps: 1, direction: Direction::Forward }
}

struct T {
    hub: Hub,
    now: u64,
    log: Vec<Out>,
}

impl T {
    fn new(cfg: ServerConfig) -> Self {
        Self { hub: Hub::new(cfg), now: 0, log: Vec::new() }
    }
    fn at(&mut self, c: u64, m: ClientMsg, now: u64) {
        self.now = self.now.max(now);
        self.hub.control(c, m, self.now);
        self.log.extend(self.hub.drain());
    }
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        let now = self.now + MS;
        self.at(c, m, now);
    }
    fn tick(&mut self, now: u64) {
        self.now = self.now.max(now);
        self.hub.tick(self.now);
        self.log.extend(self.hub.drain());
    }
    fn greet(&mut self, c: u64) {
        self.hub.connect(c, self.now);
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    }
    /// Joins room "r" (the first is its host) and returns the player number.
    fn join(&mut self, c: u64, name: &str, features: u32) -> u32 {
        self.greet(c);
        self.ctl(c, ClientMsg::Join { room: "r".into(), profile: profile(name), resume: None, features });
        joined(&self.take(c)).expect("joined")
    }
    fn enter_world(&mut self, c: u64, name: &str) -> u32 {
        self.greet(c);
        let features = features::WORLD | features::CHALLENGES;
        self.ctl(c, ClientMsg::JoinWorld { profile: profile(name), resume: None, instance: None, features });
        joined(&self.take(c)).expect("joined")
    }
    fn take(&mut self, c: u64) -> Vec<ServerMsg> {
        let mut mine = Vec::new();
        self.log.retain(|o| match o {
            Out::Control(to, m) if *to == c => {
                mine.push(m.clone());
                false
            }
            _ => true,
        });
        mine
    }
    fn events(&mut self, c: u64) -> Vec<ChallengeEvent> {
        self.take(c).into_iter().filter_map(|m| if let ServerMsg::Challenge(e) = m { Some(e) } else { None }).collect()
    }
    fn pose(&mut self, c: u64, seq: u16, x: f32, vx: f32, now: u64) {
        self.now = self.now.max(now);
        let pose = Pose {
            seq,
            position: [x, 0.0, 0.0],
            velocity: [vx, 0.0, 0.0],
            speed: vx,
            orientation: [0.0, 0.0, 0.0, 1.0],
            activity: Activity::Racing,
            ..Pose::default()
        };
        self.hub.datagram(c, DatagramUp::Pose(pose), self.now);
        self.log.extend(self.hub.drain());
    }
}

fn joined(msgs: &[ServerMsg]) -> Option<u32> {
    msgs.iter().find_map(|m| if let ServerMsg::Joined { player, .. } = m { Some(*player) } else { None })
}

fn race_events(msgs: &[ServerMsg]) -> Vec<RaceEvent> {
    msgs.iter().filter_map(|m| if let ServerMsg::Race(e) = m { Some(e.clone()) } else { None }).collect()
}

fn refused(e: &[ChallengeEvent]) -> Option<ChallengeRefusal> {
    e.iter().find_map(|e| if let ChallengeEvent::Refused(r) = e { Some(*r) } else { None })
}

/// Every message the Hub sent passes the protocol's own validators and fits a frame.
fn all_valid(log: &[Out]) {
    for o in log {
        if let Out::Control(_, m) = o {
            m.validate().unwrap_or_else(|e| panic!("{m:?}: {e}"));
            assert!(codec::encode_control(m).expect("encodes").len() - 2 <= MAX_CONTROL);
        }
    }
}

const ALL: u32 = features::CHALLENGES | features::CHAT;

/// A challenge from `a` to `b`, sent and offered; returns its number.
fn ask(t: &mut T, ca: u64, cb: u64, a: u32, b: u32, race: ChallengeRace) -> u32 {
    t.ctl(ca, ClientMsg::Challenge { to: b, race });
    let sent = t.events(ca);
    let Some(ChallengeEvent::Sent { challenge, to, race: r }) = sent.first().copied() else { panic!("{sent:?}") };
    assert_eq!((to, r), (b, race));
    assert_eq!(t.events(cb), [ChallengeEvent::Offered { challenge, from: a, race }]);
    challenge
}

/// The server offers the bit unless its operator turns challenges off; a player whose join did not take it can
/// neither challenge nor be challenged.
#[test]
fn challenges_need_the_bit_on_both_sides() {
    let mut t = T::new(ServerConfig { challenges: false, ..ServerConfig::default() });
    t.greet(1);
    assert!(
        matches!(t.take(1)[0], ServerMsg::Hello { version: PROTOCOL_VERSION, features, .. } if features & features::CHALLENGES == 0)
    );
    t.ctl(1, ClientMsg::Join { room: "r".into(), profile: profile("Ann"), resume: None, features: ALL });
    t.take(1);
    let b = t.join(2, "Bo", ALL);
    t.ctl(1, ClientMsg::Challenge { to: b, race: circuit() });
    assert_eq!(refused(&t.events(1)), Some(ChallengeRefusal::Off));
    assert!(t.events(2).is_empty());

    let mut t = T::new(ServerConfig::default());
    t.greet(9);
    assert!(matches!(t.take(9)[0], ServerMsg::Hello { features, .. } if features & features::CHALLENGES != 0));
    let a = t.join(1, "Ann", ALL);
    let b = t.join(2, "Bo", features::CHAT);
    let c = t.join(3, "Cy", 0);
    t.ctl(1, ClientMsg::Challenge { to: b, race: circuit() });
    assert_eq!(refused(&t.events(1)), Some(ChallengeRefusal::Off), "the other one did not take it");
    t.ctl(3, ClientMsg::Challenge { to: a, race: circuit() });
    assert_eq!(refused(&t.events(3)), Some(ChallengeRefusal::Off), "the sender did not take it");
    assert!(t.events(1).is_empty() && t.events(2).is_empty());
    let _ = c;
    all_valid(&t.log);
}

/// Every refusal the ask has, and the ask's allowance.
#[test]
fn the_ask_is_refused_when_it_cannot_be_a_race() {
    let mut tracks = TrackTable::default();
    tracks.0.insert(4021, TrackRules { length_m: 2000, reversible: false, modes: 1 << RaceMode::Circuit as u8 });
    let mut t = T::new(ServerConfig { tracks: Some(tracks), ..ServerConfig::default() });
    let a = t.join(1, "Ann", ALL);
    let b = t.join(2, "Bo", ALL);
    let c = t.join(3, "Cy", ALL);
    let one = |t: &mut T, from: u64, to: u32, race: ChallengeRace| {
        t.ctl(from, ClientMsg::Challenge { to, race });
        refused(&t.events(from))
    };
    assert_eq!(one(&mut t, 1, a, circuit()), Some(ChallengeRefusal::Yourself));
    assert_eq!(one(&mut t, 1, 999, circuit()), Some(ChallengeRefusal::NoSuchPlayer));
    assert_eq!(
        one(&mut t, 1, b, ChallengeRace { track: 77, ..circuit() }),
        Some(ChallengeRefusal::Race(ErrorCode::TrackNotInstalled))
    );
    assert_eq!(
        one(&mut t, 1, b, ChallengeRace { mode: RaceMode::Drag, laps: 1, ..circuit() }),
        Some(ChallengeRefusal::Race(ErrorCode::TrackNotForMode))
    );
    assert_eq!(
        one(&mut t, 1, b, ChallengeRace { direction: Direction::Reverse, ..circuit() }),
        Some(ChallengeRefusal::Race(ErrorCode::BadRace))
    );
    // Busy: the other one is in a shop.
    t.ctl(2, ClientMsg::SetActivity(Activity::Shop));
    t.log.clear();
    t.tick(t.now + 5 * S); // the lobby allowance refills
    assert_eq!(one(&mut t, 1, b, circuit()), Some(ChallengeRefusal::Busy));
    t.ctl(2, ClientMsg::SetActivity(Activity::Paused));
    // One open challenge per player: Ann's to Bo is open, so Ann cannot ask again and Cy cannot ask Bo.
    t.tick(t.now + 5 * S);
    t.log.clear();
    let id = ask(&mut t, 1, 2, a, b, circuit());
    assert_eq!(one(&mut t, 1, c, circuit()), Some(ChallengeRefusal::Pending));
    assert_eq!(one(&mut t, 3, b, circuit()), Some(ChallengeRefusal::Busy));
    assert_eq!(one(&mut t, 2, c, circuit()), Some(ChallengeRefusal::Pending), "Bo has an offer open");
    // Nobody else heard anything.
    assert!(t.events(3).iter().all(|e| matches!(e, ChallengeEvent::Refused(_))));
    t.ctl(1, ClientMsg::ChallengeWithdraw { challenge: id });
    // The allowance: the lobby's burst (8 per 4 s); a flood is refused, not passed on.
    t.tick(t.now + 5 * S);
    t.log.clear();
    let mut too_fast = 0;
    for _ in 0..12 {
        t.ctl(3, ClientMsg::Challenge { to: c, race: circuit() });
        if refused(&t.events(3)) == Some(ChallengeRefusal::TooFast) {
            too_fast += 1;
        }
    }
    assert!(too_fast >= 4, "{too_fast}");
    all_valid(&t.log);
}

/// Decline, withdraw, expiry and a player leaving each end an open challenge for both; a late or foreign answer is
/// dropped.
#[test]
fn an_open_challenge_ends_every_way() {
    let mut t = T::new(ServerConfig::default());
    let a = t.join(1, "Ann", ALL);
    let b = t.join(2, "Bo", ALL);
    let c = t.join(3, "Cy", ALL);
    t.log.clear();

    let id = ask(&mut t, 1, 2, a, b, circuit());
    t.ctl(3, ClientMsg::ChallengeAnswer { challenge: id, accept: true }); // not Cy's
    t.ctl(1, ClientMsg::ChallengeAnswer { challenge: id, accept: true }); // nor the challenger's
    assert!(t.events(1).is_empty() && t.events(3).is_empty());
    t.ctl(2, ClientMsg::ChallengeAnswer { challenge: id, accept: false });
    let end = ChallengeEvent::Ended { challenge: id, why: ChallengeEnd::Declined };
    assert_eq!((t.events(1), t.events(2)), (vec![end], vec![end]));
    t.ctl(2, ClientMsg::ChallengeAnswer { challenge: id, accept: true }); // late
    assert!(t.events(1).is_empty() && t.events(2).is_empty() && t.hub.challenge_race_of(a).is_none());

    let id = ask(&mut t, 1, 2, a, b, circuit());
    t.ctl(2, ClientMsg::ChallengeWithdraw { challenge: id }); // only the challenger withdraws
    assert_eq!(t.hub.open_challenges(), 1);
    t.ctl(1, ClientMsg::ChallengeWithdraw { challenge: id });
    let end = ChallengeEvent::Ended { challenge: id, why: ChallengeEnd::Withdrawn };
    assert_eq!((t.events(1), t.events(2)), (vec![end], vec![end]));

    let id = ask(&mut t, 3, 2, c, b, circuit());
    let from = t.now;
    t.tick(from + 20 * S - 1);
    assert!(t.events(2).is_empty(), "not yet");
    t.tick(from + 20 * S);
    let end = ChallengeEvent::Ended { challenge: id, why: ChallengeEnd::Expired };
    assert_eq!((t.events(3), t.events(2)), (vec![end], vec![end]));

    t.tick(t.now + 5 * S);
    let id = ask(&mut t, 1, 2, a, b, circuit());
    t.hub.disconnect(2, t.now);
    t.log.extend(t.hub.drain());
    assert!(t.events(1).contains(&ChallengeEvent::Ended { challenge: id, why: ChallengeEnd::Left }));
    assert_eq!(t.hub.open_challenges(), 0);
    // Numbers count up from 1 and are never reused.
    assert_eq!(id, 4);
    all_valid(&t.log);
}

/// How one racer drives: metres per second, and whether its game sends poses at all.
#[derive(Clone, Copy)]
struct Drive {
    speed: f32,
    poses: bool,
    /// Where it stops (a finish report at this distance; `None`: it never finishes).
    finish_m: Option<f32>,
}

/// An accepted challenge race between `ca` (player `a`) and `cb` (`b`), each game at `fps`: the race is released
/// and driven on the 1/60 s simulation step, poses go out at the server's pose rate (what `ob-net`'s client does),
/// and the finish report carries the finish tick's time. Returns the results and the verdict, and what the two got.
fn run_race(
    t: &mut T,
    players: [(u64, u32, Drive); 2],
    race: ChallengeRace,
    fps: u32,
) -> (Vec<ResultEntry>, ChallengeVerdict) {
    let [(ca, a, _), (cb, b, _)] = players;
    let id = ask(t, ca, cb, a, b, race);
    t.ctl(cb, ClientMsg::ChallengeAnswer { challenge: id, accept: true });
    for c in [ca, cb] {
        let msgs = t.take(c);
        assert!(msgs.contains(&ServerMsg::Challenge(ChallengeEvent::Accepted { challenge: id })));
        let load = race_events(&msgs);
        assert_eq!(load, [RaceEvent::Load { setup: race.setup(), racers: vec![a, b] }]);
    }
    assert_eq!(t.hub.challenge_race_of(a), Some((id, [a, b])));
    t.ctl(ca, ClientMsg::RaceReady);
    t.ctl(cb, ClientMsg::RaceReady);
    let go_at = race_events(&t.take(ca))
        .into_iter()
        .find_map(|e| if let RaceEvent::Countdown { go_at_us } = e { Some(go_at_us) } else { None })
        .expect("countdown");
    t.take(cb);
    let pose_hz = u64::from(t.hub.config().pose_hz);
    let mut sent = [0u64; 2];
    let mut done = [false; 2];
    let mut frame = 0u64;
    // Frames of the game's own rate from the green on; the simulation steps 1/60 s, released by tick.
    loop {
        frame += 1;
        let now = go_at + frame * S / u64::from(fps);
        let ticks = (now - go_at) * 60 / S;
        for (i, &(c, _, d)) in players.iter().enumerate() {
            if done[i] {
                continue;
            }
            let x = d.speed * ticks as f32 / 60.0;
            if let Some(f) = d.finish_m {
                // The finish tick: the first whose distance reaches the line; its time in whole milliseconds.
                let finish_tick = (f64::from(f) * 60.0 / f64::from(d.speed)).ceil() as u64;
                if ticks >= finish_tick {
                    done[i] = true;
                    t.at(c, ClientMsg::FinishReport(RaceValue::Time((finish_tick * 1000 / 60) as u32)), now);
                    continue;
                }
            }
            // The client paces its poses to the server's rate, whatever its frame rate.
            let slot = (now - go_at) * pose_hz / S;
            if d.poses && slot >= sent[i] {
                sent[i] = slot + 1;
                t.pose(c, slot as u16, x, d.speed, now);
            }
        }
        t.tick(now);
        if t.hub.challenge_race_of(a).is_none() || now > go_at + 200 * S {
            break;
        }
    }
    assert!(t.hub.challenge_race_of(a).is_none(), "the race ended");
    let mut out = None;
    for c in [ca, cb] {
        let msgs = t.take(c);
        let results = race_events(&msgs)
            .into_iter()
            .find_map(|e| if let RaceEvent::Results { entries, .. } = e { Some(entries) } else { None })
            .expect("results");
        let verdict = msgs
            .iter()
            .find_map(|m| match m {
                ServerMsg::Challenge(ChallengeEvent::Result { challenge, verdict }) if *challenge == id => {
                    Some(*verdict)
                }
                _ => None,
            })
            .expect("verdict");
        if let Some(o) = &out {
            assert_eq!(o, &(results.clone(), verdict), "both get the same");
        }
        out = Some((results, verdict));
    }
    out.unwrap()
}

/// In a host room: the race goes to the two of them only, the others' room goes on, and with both cars seen racing
/// the result counts with the faster one as winner.
#[test]
fn an_accepted_challenge_races_the_two_and_counts_when_both_were_seen() {
    let mut t = T::new(ServerConfig::default());
    let a = t.join(1, "Ann", ALL);
    let b = t.join(2, "Bo", ALL);
    let _c = t.join(3, "Cy", ALL);
    t.log.clear();
    let fast = Drive { speed: 50.0, poses: true, finish_m: Some(2000.0) };
    let slow = Drive { speed: 45.0, poses: true, finish_m: Some(2000.0) };
    let (results, verdict) = run_race(&mut t, [(1, a, slow), (2, b, fast)], circuit(), 60);
    assert_eq!(verdict, ChallengeVerdict::Won { winner: b });
    assert_eq!((results[0].player, results[0].place, results[1].player), (b, 1, a));
    assert!(results.iter().all(|e| e.status == FinishStatus::Finished && !e.flagged));
    // Cy heard nothing of the race or the challenge (poses are relayed in the room as always).
    let cy = t.take(3);
    assert!(cy.iter().all(|m| !matches!(m, ServerMsg::Race(_) | ServerMsg::Challenge(_))), "{cy:?}");
    // The room's own race stays idle; the two can be challenged again.
    let id = ask(&mut t, 2, 1, b, a, sprint());
    assert!(id > 0);
    all_valid(&t.log);
}

/// The result rule: a race the server did not see both cars race does not count, whoever finished. A racer that
/// sends no poses, too few, or stands still is not seen; one that left at the start is not either.
#[test]
fn a_result_counts_only_when_the_server_saw_both_cars_race() {
    let honest = Drive { speed: 50.0, poses: true, finish_m: Some(2000.0) };
    for (why, other) in [
        ("no poses", Drive { speed: 60.0, poses: false, finish_m: Some(2000.0) }),
        ("standing still", Drive { speed: 0.0001, poses: true, finish_m: None }),
    ] {
        let mut t = T::new(ServerConfig { straggler_timeout_us: 5 * S, ..ServerConfig::default() });
        let a = t.join(1, "Ann", ALL);
        let b = t.join(2, "Bo", ALL);
        t.log.clear();
        let (_, verdict) = run_race(&mut t, [(1, a, honest), (2, b, other)], circuit(), 60);
        assert_eq!(verdict, ChallengeVerdict::NotCounted(NotCounted::NotSeen), "{why}");
    }
    // Both seen, nobody finished (both out of time): no winner.
    let mut t = T::new(ServerConfig { race_max_us: 30 * S, ..ServerConfig::default() });
    let a = t.join(1, "Ann", ALL);
    let b = t.join(2, "Bo", ALL);
    t.log.clear();
    let cruise = Drive { speed: 30.0, poses: true, finish_m: None };
    let (results, verdict) = run_race(&mut t, [(1, a, cruise), (2, b, cruise)], circuit(), 60);
    assert_eq!(verdict, ChallengeVerdict::NotCounted(NotCounted::NoFinish));
    assert!(results.iter().all(|e| e.status == FinishStatus::TimedOut));
}

/// A racer seen driving faster than any car is flagged: the result does not count. A forged finish (shorter than
/// the race can be) is refused, flagged and a strike.
#[test]
fn a_doubted_result_does_not_count() {
    // Enough flags allowed that the flagged racer stays in the room to the end.
    let mut t = T::new(ServerConfig { max_flags: 1000, ..ServerConfig::default() });
    let a = t.join(1, "Ann", ALL);
    let b = t.join(2, "Bo", ALL);
    t.log.clear();
    let honest = Drive { speed: 50.0, poses: true, finish_m: Some(2000.0) };
    let rocket = Drive { speed: 400.0, poses: true, finish_m: Some(8000.0) };
    let (_, verdict) = run_race(&mut t, [(1, a, honest), (2, b, rocket)], circuit(), 60);
    assert_eq!(verdict, ChallengeVerdict::NotCounted(NotCounted::Flagged));

    let mut t = T::new(ServerConfig::default());
    let a = t.join(1, "Ann", ALL);
    let b = t.join(2, "Bo", ALL);
    t.log.clear();
    let id = ask(&mut t, 1, 2, a, b, circuit());
    t.ctl(2, ClientMsg::ChallengeAnswer { challenge: id, accept: true });
    t.ctl(1, ClientMsg::RaceReady);
    t.ctl(2, ClientMsg::RaceReady);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(1)));
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::NoRace)), "before the green");
    t.tick(t.now + 15 * S);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(60_000)));
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)), "a minute after one second");
}

/// The same race at 30, 60, 120 and 200 frames per second: the start, the poses and the finish are released by the
/// 1/60 s step and the server's pose rate, so the results and the verdict are the same.
#[test]
fn the_verdict_is_the_same_at_any_frame_rate() {
    let fast = Drive { speed: 50.0, poses: true, finish_m: Some(1500.0) };
    let slow = Drive { speed: 47.0, poses: true, finish_m: Some(1500.0) };
    let mut seen = Vec::new();
    for fps in [30, 60, 120, 200] {
        let mut t = T::new(ServerConfig::default());
        let a = t.join(1, "Ann", ALL);
        let b = t.join(2, "Bo", ALL);
        t.log.clear();
        let out = run_race(&mut t, [(1, a, fast), (2, b, slow)], circuit(), fps);
        assert_eq!(out.1, ChallengeVerdict::Won { winner: a }, "{fps} fps");
        seen.push((fps, out));
    }
    for (fps, out) in &seen[1..] {
        assert_eq!(out, &seen[0].1, "{fps} fps against 30 fps");
    }
    // A drag (short, one lap) counts too, at every rate.
    for fps in [30, 60, 120, 200] {
        let mut t = T::new(ServerConfig::default());
        let a = t.join(1, "Ann", ALL);
        let b = t.join(2, "Bo", ALL);
        t.log.clear();
        let drag = ChallengeRace { mode: RaceMode::Drag, track: 7, laps: 1, direction: Direction::Forward };
        let d = |speed| Drive { speed, poses: true, finish_m: Some(400.0) };
        let (_, verdict) = run_race(&mut t, [(1, a, d(40.0)), (2, b, d(42.0))], drag, fps);
        assert_eq!(verdict, ChallengeVerdict::Won { winner: b }, "drag at {fps} fps");
    }
}

/// In the shared world: two challenges race at once beside the free roam, each pair hears only its own.
#[test]
fn challenges_in_the_shared_world_race_side_by_side() {
    let mut t = T::new(ServerConfig { world: true, world_key_wait_us: 0, ..ServerConfig::default() });
    let ids: Vec<u32> = (1..=5).map(|c| t.enter_world(c, &format!("P{c}"))).collect();
    t.log.clear();
    let x = ask(&mut t, 1, 2, ids[0], ids[1], circuit());
    let y = ask(&mut t, 3, 4, ids[2], ids[3], sprint());
    assert_ne!(x, y);
    t.ctl(2, ClientMsg::ChallengeAnswer { challenge: x, accept: true });
    t.ctl(4, ClientMsg::ChallengeAnswer { challenge: y, accept: true });
    assert_eq!(t.hub.challenge_race_of(ids[0]), Some((x, [ids[0], ids[1]])));
    assert_eq!(t.hub.challenge_race_of(ids[3]), Some((y, [ids[2], ids[3]])));
    for c in [1, 2] {
        assert_eq!(
            race_events(&t.take(c)),
            [RaceEvent::Load { setup: circuit().setup(), racers: vec![ids[0], ids[1]] }]
        );
    }
    for c in [3, 4] {
        assert_eq!(
            race_events(&t.take(c)),
            [RaceEvent::Load { setup: sprint().setup(), racers: vec![ids[2], ids[3]] }]
        );
    }
    assert!(t.take(5).iter().all(|m| !matches!(m, ServerMsg::Race(_) | ServerMsg::Challenge(_))));
    // A racer cannot be challenged, and a world player's race messages outside a challenge stay refused.
    t.ctl(5, ClientMsg::Challenge { to: ids[0], race: circuit() });
    assert_eq!(refused(&t.events(5)), Some(ChallengeRefusal::Busy));
    t.ctl(5, ClientMsg::RaceReady);
    assert_eq!(t.take(5), [ServerMsg::Error(ErrorCode::InWorld)]);
    // Nobody loads the second one: it ends without a race at the load time-out; the first one goes on.
    t.ctl(1, ClientMsg::RaceReady);
    t.ctl(2, ClientMsg::RaceReady);
    t.tick(t.now + 31 * S);
    for c in [3, 4] {
        let msgs = t.take(c);
        assert!(msgs.contains(&ServerMsg::Race(RaceEvent::Aborted)));
        assert!(
            msgs.contains(&ServerMsg::Challenge(ChallengeEvent::Ended { challenge: y, why: ChallengeEnd::NoRace }))
        );
    }
    assert!(t.hub.challenge_race_of(ids[0]).is_some());
    // A racer that leaves is out; the other one's finish then comes alone, and it does not count (not seen).
    t.hub.disconnect(1, t.now);
    t.log.extend(t.hub.drain());
    t.tick(t.now + 60 * S);
    t.ctl(2, ClientMsg::FinishReport(RaceValue::Time(30_000)));
    let msgs = t.take(2);
    assert!(
        msgs.contains(&ServerMsg::Challenge(ChallengeEvent::Result {
            challenge: x,
            verdict: ChallengeVerdict::NotCounted(NotCounted::NotSeen)
        })),
        "{msgs:?}"
    );
    all_valid(&t.log);
}

/// A build of version 5 (0.14) is refused at the hello with the words every version keeps; a malformed or oversized
/// challenge is a strike, and enough of them remove the client.
#[test]
fn older_builds_and_malformed_challenges_are_refused() {
    let mut t = T::new(ServerConfig::default());
    t.hub.connect(1, 0);
    t.ctl(1, ClientMsg::Hello { version: 5, build: "ob 0.14.0".into() });
    assert_eq!(t.take(1), [ServerMsg::Refused(RefuseReason::VersionMismatch { server: PROTOCOL_VERSION })]);
    // The refusal's bytes are the ones every version keeps, so the older build reads it and says which side is older.
    let refusal = codec::encode_control(&ServerMsg::Refused(RefuseReason::VersionMismatch { server: PROTOCOL_VERSION })).unwrap();
    assert_eq!(refusal, [3, 0, 2, 0, PROTOCOL_VERSION as u8], "a 3-byte frame");

    let mut t = T::new(ServerConfig::default());
    let a = t.join(1, "Ann", ALL);
    let _ = a;
    // A frame the decoder refused (challenge 0, laps out of range) reaches the Hub as a malformed message.
    for b in [vec![28u8, 0, 1], vec![27, 2, 1, 1, 11, 0], vec![27, 2, 4, 1, 2, 0]] {
        assert!(codec::decode_control::<ClientMsg>(&b).is_err(), "{b:?}");
    }
    for _ in 0..7 {
        t.hub.malformed(1, false, t.now);
    }
    assert!(t.hub.drain().is_empty());
    // An oversized challenge frame is the eighth strike.
    t.hub.control_sized(1, ClientMsg::ChallengeWithdraw { challenge: 1 }, MAX_CONTROL + 1, t.now);
    let out = t.hub.drain();
    assert!(out.contains(&Out::Control(1, ServerMsg::Kicked(KickReason::Malformed))), "{out:?}");
}
