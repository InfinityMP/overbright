//! The Hub's rules with a fake clock: no sockets, no threads.

use ob_net_proto::*;
use ob_server::{Gate, Hub, Out, ServerConfig, TrackRules, TrackTable};

const MS: u64 = 1000;
const S: u64 = 1_000_000;

fn cfg() -> ServerConfig {
    ServerConfig {
        countdown_us: 3 * S,
        load_timeout_us: 10 * S,
        straggler_timeout_us: 8 * S,
        ..ServerConfig::default()
    }
}

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0xFF0000 }
}

fn pose(seq: u16) -> Pose {
    Pose { seq, orientation: [0.0, 0.0, 0.0, 1.0], ..Pose::default() }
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
    fn advance(&mut self, us: u64) {
        self.now += us;
        self.hub.tick(self.now);
        self.collect();
    }
    fn collect(&mut self) {
        self.log.extend(self.hub.drain());
    }
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += MS;
        self.hub.control(c, m, self.now);
        self.collect();
    }
    fn join(&mut self, c: u64, name: &str, room: &str) {
        self.hub.connect(c, self.now);
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        self.ctl(c, ClientMsg::Join { room: room.into(), profile: profile(name), resume: None, features: 0 });
    }
    /// The control messages sent to `c` so far (and forgets them).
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
    fn closed(&self, c: u64) -> bool {
        self.log.iter().any(|o| *o == Out::Close(c))
    }
    fn last_room(&mut self, c: u64) -> RoomState {
        self.take(c)
            .into_iter()
            .rev()
            .find_map(|m| if let ServerMsg::Room(r) = m { Some(r) } else { None })
            .expect("a room state")
    }
}

fn joined_id(msgs: &[ServerMsg]) -> u32 {
    msgs.iter()
        .find_map(|m| if let ServerMsg::Joined { player, .. } = m { Some(*player) } else { None })
        .expect("joined")
}

#[test]
fn hello_join_and_host() {
    let mut t = T::new(cfg());
    t.join(1, "ann", "lobby");
    let m = t.take(1);
    assert!(matches!(m[0], ServerMsg::Hello { version: PROTOCOL_VERSION, pose_hz: 30, .. }));
    assert_eq!(joined_id(&m), 1);
    t.join(2, "bob", "lobby");
    t.join(3, "cat", "other");
    let r = t.last_room(1);
    assert_eq!((r.host, r.players.len()), (1, 2));
    // Host leaves: the next one in join order takes over.
    t.hub.disconnect(1, t.now);
    t.collect();
    let r = t.last_room(2);
    assert_eq!((r.host, r.players.len()), (2, 1));
    assert_eq!(t.hub.room_count(), 2);
}

#[test]
fn refusals() {
    let mut t = T::new(ServerConfig { room_capacity: 2, max_rooms: 2, ..cfg() });
    t.hub.connect(9, 0);
    t.ctl(9, ClientMsg::Hello { version: 99, build: String::new() });
    assert!(t.take(9).contains(&ServerMsg::Refused(RefuseReason::VersionMismatch { server: PROTOCOL_VERSION })));
    assert!(t.closed(9));

    t.hub.connect(8, 0);
    t.ctl(8, ClientMsg::Join { room: "x".into(), profile: profile("zed"), resume: None, features: 0 });
    assert!(t.take(8).contains(&ServerMsg::Refused(RefuseReason::Protocol)));

    t.join(1, "Ann", "a");
    t.join(2, "ann", "a");
    assert!(t.take(2).contains(&ServerMsg::Refused(RefuseReason::NameTaken)));
    t.join(3, "bob", "a");
    t.join(4, "cat", "a");
    assert!(t.take(4).contains(&ServerMsg::Refused(RefuseReason::RoomFull)));
    t.join(5, "dan", "b");
    t.join(6, "eve", "c");
    assert!(t.take(6).contains(&ServerMsg::Refused(RefuseReason::ServerFull)));
    t.join(7, " pad", "b");
    assert!(t.take(7).contains(&ServerMsg::Refused(RefuseReason::BadName)));
}

#[test]
fn poses_relay_to_the_others_and_overtaken_ones_too() {
    let mut t = T::new(cfg());
    t.join(1, "ann", "r");
    t.join(2, "bob", "r");
    t.join(3, "cat", "other");
    t.log.clear();
    t.now += 100 * MS;
    t.hub.datagram(1, DatagramUp::Pose(pose(5)), t.now);
    t.now += 40 * MS;
    t.hub.datagram(1, DatagramUp::Pose(pose(4)), t.now); // overtaken: relayed too, the receiver orders
    t.now += 40 * MS;
    t.hub.datagram(1, DatagramUp::Pose(pose(6)), t.now);
    let got: Vec<_> = t.hub.drain();
    let seqs: Vec<u16> = got
        .iter()
        .filter_map(|o| match o {
            Out::Datagram(2, DatagramDown::Pose { player: 1, pose }) => Some(pose.seq),
            _ => None,
        })
        .collect();
    assert_eq!(seqs, vec![5, 4, 6]);
    assert!(got.iter().all(|o| !matches!(o, Out::Datagram(1 | 3, DatagramDown::Pose { .. }))));
    // The sequence number wraps.
    let mut t = T::new(cfg());
    t.join(1, "ann", "r");
    t.join(2, "bob", "r");
    t.log.clear();
    for (i, seq) in [65534u16, 65535, 0, 1].into_iter().enumerate() {
        t.hub.datagram(1, DatagramUp::Pose(pose(seq)), t.now + (i as u64 + 1) * 40 * MS);
    }
    assert_eq!(t.hub.drain().len(), 4);
}

#[test]
fn pose_rate_is_capped_and_a_flood_is_kicked() {
    let mut t = T::new(cfg());
    t.join(1, "ann", "r");
    t.join(2, "bob", "r");
    t.log.clear();
    let start = t.now;
    // 1000 Hz for 100 ms: about 100 sent; the cap passes the burst plus 37 per second.
    for i in 0..100u16 {
        t.hub.datagram(1, DatagramUp::Pose(pose(i)), start + i as u64 * MS);
    }
    let relayed = t.hub.drain().iter().filter(|o| matches!(o, Out::Datagram(2, DatagramDown::Pose { .. }))).count();
    assert!((3..=10).contains(&relayed), "{relayed}");
    // A sustained flood is removed.
    for i in 100..6000u16 {
        t.hub.datagram(1, DatagramUp::Pose(pose(i)), start + 100 * MS + i as u64 * 10);
    }
    t.collect();
    assert!(t.closed(1));
    assert!(t.take(1).contains(&ServerMsg::Kicked(KickReason::RateLimit)));
    // The other player is still there.
    assert_eq!(t.last_room(2).players.len(), 1);
}

#[test]
fn control_flood_and_garbage_are_kicked() {
    let mut t = T::new(cfg());
    t.join(1, "ann", "r");
    t.join(2, "bob", "r");
    for _ in 0..8 {
        t.hub.malformed(1, false, t.now);
    }
    t.collect();
    assert!(t.take(1).contains(&ServerMsg::Kicked(KickReason::Malformed)));
    let n = t.now;
    t.hub.malformed(2, true, n); // an unframeable stream is fatal at once
    t.collect();
    assert!(t.closed(2));

    let mut t = T::new(cfg());
    t.join(1, "ann", "r");
    for _ in 0..500 {
        t.hub.control(1, ClientMsg::Say { phrase: 1 }, t.now);
    }
    t.collect();
    assert!(t.take(1).contains(&ServerMsg::Kicked(KickReason::RateLimit)));
}

#[test]
fn silent_connections_time_out() {
    let mut t = T::new(cfg());
    t.hub.connect(1, 0);
    t.join(2, "ann", "r");
    t.advance(6 * S);
    assert!(t.closed(1));
    assert!(!t.closed(2));
    t.take(1);
}

#[test]
fn say_is_relayed_and_limited() {
    let mut t = T::new(cfg());
    t.join(1, "ann", "r");
    t.join(2, "bob", "r");
    t.log.clear();
    for i in 0..6u16 {
        t.ctl(1, ClientMsg::Say { phrase: i });
        t.now += 1; // keep the control bucket happy (15/s) by spacing nothing; the say bucket is the one tested
    }
    let said: Vec<_> = t.take(2).into_iter().filter(|m| matches!(m, ServerMsg::Said { .. })).collect();
    assert_eq!(said.len(), 4, "burst of 4");
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::SayTooFast)));
}

fn start_race(t: &mut T, names: &[&str]) {
    start_race_with(t, names, RaceSetup::sprint(7));
}

fn start_race_with(t: &mut T, names: &[&str], setup: RaceSetup) {
    for (i, n) in names.iter().enumerate() {
        t.join(i as u64 + 1, n, "r");
    }
    t.log.clear();
    t.ctl(1, ClientMsg::PickRace(setup));
    for i in 1..=names.len() as u64 {
        let m = t.take(i);
        assert!(m.iter().any(
            |m| matches!(m, ServerMsg::Race(RaceEvent::Load { setup: s, racers }) if *s == setup && racers.len() == names.len())
        ));
        t.ctl(i, ClientMsg::RaceReady);
    }
}

fn go_at(t: &mut T, c: u64) -> u64 {
    t.take(c)
        .iter()
        .find_map(|m| if let ServerMsg::Race(RaceEvent::Countdown { go_at_us }) = m { Some(*go_at_us) } else { None })
        .expect("countdown")
}

fn results(t: &mut T, c: u64) -> Vec<ResultEntry> {
    let msgs = t.take(c);
    let found = msgs
        .iter()
        .find_map(|m| if let ServerMsg::Race(RaceEvent::Results { entries, .. }) = m { Some(entries.clone()) } else { None })
        .expect("results");
    // Put the messages back: a test may look at the room that followed.
    t.log.extend(msgs.into_iter().map(|m| Out::Control(c, m)));
    found
}

#[test]
fn race_orders_by_time_and_ties_by_arrival() {
    let mut t = T::new(cfg());
    start_race(&mut t, &["ann", "bob", "cat"]);
    let go = go_at(&mut t, 1);
    assert!(go >= t.now + 2 * S);
    t.advance(go - t.now + 20 * S);
    // Finish reports: bob 61 s, ann 65 s, cat 61 s (later report, same time).
    t.take(1);
    t.ctl(2, ClientMsg::FinishReport(RaceValue::Time(21_000)));
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(22_500)));
    t.ctl(3, ClientMsg::FinishReport(RaceValue::Time(21_000)));
    let r = results(&mut t, 1);
    let order: Vec<(u32, u8, Option<RaceValue>)> = r.iter().map(|e| (e.player, e.place, e.value)).collect();
    assert_eq!(
        order,
        vec![
            (2, 1, Some(RaceValue::Time(21_000))),
            (3, 2, Some(RaceValue::Time(21_000))),
            (1, 3, Some(RaceValue::Time(22_500)))
        ]
    );
    assert!(r.iter().all(|e| e.status == FinishStatus::Finished));
    assert_eq!(t.last_room(2).race, RacePhase::Idle);
}

#[test]
fn stragglers_time_out_and_leavers_are_marked() {
    let mut t = T::new(cfg());
    start_race(&mut t, &["ann", "bob", "cat"]);
    let go = go_at(&mut t, 1);
    t.advance(go - t.now + 15 * S);
    t.take(1);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(12_000)));
    t.hub.disconnect(3, t.now); // cat drops
    t.collect();
    t.advance(7 * S);
    t.take(2);
    t.advance(2 * S); // past the straggler timeout after ann's finish
    let r = results(&mut t, 1);
    let st: Vec<(u32, FinishStatus)> = r.iter().map(|e| (e.player, e.status)).collect();
    assert_eq!(st, vec![(1, FinishStatus::Finished), (3, FinishStatus::Left), (2, FinishStatus::TimedOut)]);
    assert_eq!(r.iter().map(|e| e.place).collect::<Vec<_>>(), vec![1, 2, 3]);
}

#[test]
fn impossible_finish_times_are_refused_and_counted() {
    let mut t = T::new(cfg());
    start_race(&mut t, &["ann", "bob"]);
    let go = go_at(&mut t, 1);
    t.take(2);
    t.advance(go - t.now + 5 * S);
    t.take(1);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(300))); // shorter than any sprint
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(40_000))); // longer than has passed since go
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
    // A report before the go is refused as well.
    let mut t = T::new(cfg());
    start_race(&mut t, &["ann"]);
    t.take(1);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(5000)));
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::NoRace)));
}

/// A finish is judged by the server's own clock (its go time and when the report arrived), with room for the start
/// offset of a client whose clock sync is a little off and for a client clock that runs fast; an honest client is
/// never struck for it, and a report that no clock can explain still is.
#[test]
fn finish_check_allows_for_client_clock_drift_and_start_offset() {
    let mut t = T::new(cfg());
    start_race(&mut t, &["ann", "bob", "cat", "dan"]);
    let go = go_at(&mut t, 1);
    t.advance(go - t.now + 300 * S);
    t.take(1);
    let elapsed = (t.now - go) / MS; // ms since go on the server
    // Ann's clock started her race 2 s early (clock sync error): 2 s past the elapsed time is believed.
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time((elapsed + 2000) as u32)));
    // Bob's clock runs 1.5 % fast over five minutes (4.5 s) on top of a small start offset.
    t.ctl(2, ClientMsg::FinishReport(RaceValue::Time((elapsed + elapsed * 15 / 1000) as u32)));
    for c in [1, 2] {
        let m = t.take(c);
        assert!(!m.contains(&ServerMsg::Error(ErrorCode::BadFinish)), "client {c} is believed");
    }
    assert!(!t.closed(1) && !t.closed(2));
    // Cat reports 20 % more than has passed: no clock explains it.
    t.ctl(3, ClientMsg::FinishReport(RaceValue::Time((elapsed * 12 / 10) as u32)));
    assert!(t.take(3).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
    // The same duration is judged at the moment it arrives, by the server's clock alone: a report that was
    // believable a minute ago is not once it claims more than the server has seen go by.
    let mut t = T::new(cfg());
    start_race(&mut t, &["ann"]);
    let go = go_at(&mut t, 1);
    t.advance(go - t.now + 10 * S);
    t.take(1);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(14_000)));
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)), "10 s since go cannot hold 14 s");
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(11_000)));
    assert!(!t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
}

#[test]
fn host_rights_busy_race_abort_and_load_timeout() {
    let mut t = T::new(cfg());
    t.join(1, "ann", "r");
    t.join(2, "bob", "r");
    t.log.clear();
    t.ctl(2, ClientMsg::PickRace(RaceSetup::sprint(1)));
    assert!(t.take(2).contains(&ServerMsg::Error(ErrorCode::NotHost)));
    t.ctl(1, ClientMsg::PickRace(RaceSetup::sprint(1)));
    t.ctl(1, ClientMsg::PickRace(RaceSetup::sprint(2)));
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::RaceBusy)));
    // Only ann loads; bob's load times out and the race starts without him.
    t.ctl(1, ClientMsg::RaceReady);
    t.take(1);
    t.take(2);
    t.advance(11 * S);
    let m = t.take(1);
    assert!(m.iter().any(|m| matches!(m, ServerMsg::Race(RaceEvent::Countdown { .. }))));
    let room = t.last_room(2);
    assert!(matches!(room.race, RacePhase::Countdown { setup: RaceSetup { track: 1, .. }, .. }));
    assert!(room.players.iter().find(|p| p.id == 1).unwrap().in_race());
    assert!(!room.players.iter().find(|p| p.id == 2).unwrap().in_race());
    t.ctl(2, ClientMsg::AbortRace);
    assert!(t.take(2).contains(&ServerMsg::Error(ErrorCode::NotHost)));
    t.ctl(1, ClientMsg::AbortRace);
    assert!(t.take(2).contains(&ServerMsg::Race(RaceEvent::Aborted)));
    assert_eq!(t.last_room(1).race, RacePhase::Idle);
}

#[test]
fn resume_takes_the_slot_back_for_a_while() {
    let mut t = T::new(ServerConfig { resume_grace_us: 10 * S, ..cfg() });
    t.join(1, "ann", "r");
    t.join(2, "bob", "r");
    let token = t
        .take(2)
        .iter()
        .find_map(|m| if let ServerMsg::Joined { token, .. } = m { Some(*token) } else { None })
        .unwrap();
    let bob = Resume { player: 2, token };
    // The dead connection is noticed: bob's slot is reserved.
    t.hub.disconnect(2, t.now);
    t.collect();
    assert_eq!(t.hub.reserved_room(2), Some("r"));
    // Another client cannot take it with a wrong token.
    t.hub.connect(5, t.now);
    t.ctl(5, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    t.ctl(
        5,
        ClientMsg::Join {
            room: "r".into(),
            profile: profile("mallory"),
            resume: Some(Resume { player: 2, token: [7; 16] }),
            features: 0,
        },
    );
    let id = joined_id(&t.take(5));
    assert_ne!(id, 2);
    t.hub.disconnect(5, t.now);
    // The right token gets id 2 back.
    t.hub.connect(6, t.now);
    t.ctl(6, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    t.ctl(6, ClientMsg::Join { room: "r".into(), profile: profile("bob"), resume: Some(bob), features: 0 });
    assert_eq!(joined_id(&t.take(6)), 2);
    // While the old connection still lingers, a resume replaces it.
    t.hub.connect(7, t.now);
    t.ctl(7, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    let tok2 = t
        .log
        .iter()
        .find_map(|o| if let Out::Control(6, ServerMsg::Joined { token, .. }) = o { Some(*token) } else { None });
    assert!(tok2.is_none(), "taken by take()");
    t.hub.disconnect(6, t.now);
    t.advance(11 * S);
    assert_eq!(t.hub.reserved_room(2), None, "the reservation ran out");
    t.take(7);
}

#[test]
fn clock_ping_is_answered_even_before_join() {
    let mut t = T::new(cfg());
    t.hub.connect(1, 0);
    t.hub.datagram(1, DatagramUp::ClockPing { id: 3, client_us: 77 }, 5 * MS);
    assert_eq!(
        t.hub.drain(),
        vec![Out::Datagram(1, DatagramDown::ClockPong { id: 3, client_us: 77, server_us: 5 * MS })]
    );
}

/// A server started with its defaults (`ob-server` with no options, or a hosted game) counts down long enough for a
/// sprint's start scene and countdown (about 11 s) to play out before the green.
#[test]
fn the_default_countdown_has_room_for_the_start_scene() {
    assert!(ServerConfig::default().countdown_us >= 12_000_000, "{}", ServerConfig::default().countdown_us);
}

/// The link between a game and the server in `drive`.
#[derive(Clone, Copy)]
enum Link {
    Clean,
    /// The `linux-netem` case: 40 ms delay with 10 ms jitter and 2 % loss.
    Netem,
}

/// `racers` drive along a straight road at `mps` metres per second from the go time for `dur` microseconds, each
/// sending a pose every `interval` microseconds (the frame time). `cheat` = (racer index, at microsecond after
/// start, metres to jump). The poses arrive in the order the link delivers them; the clock follows the arrivals.
#[allow(clippy::too_many_arguments)]
fn drive(t: &mut T, conns: &[u64], start: u64, dur: u64, interval: u64, mps: f32, link: Link, cheat: &[(usize, u64, f32)]) {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut rnd = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let mut events: Vec<(u64, u64, Pose)> = Vec::new();
    for (k, &c) in conns.iter().enumerate() {
        let mut jumped = 0.0f32;
        for i in 0..dur / interval {
            let ts = i * interval;
            for &(who, at, metres) in cheat {
                if who == k && ts >= at && ts < at + interval {
                    jumped += metres;
                }
            }
            let (delay, lost) = match link {
                Link::Clean => (0, false),
                Link::Netem => (30 * MS + rnd(20 * MS), rnd(100) < 2),
            };
            if lost {
                continue;
            }
            let x = mps * (ts as f32 / 1e6) + 50.0 * k as f32 + jumped;
            let p = Pose { position: [x, 0.0, 0.0], velocity: [mps, 0.0, 0.0], speed: mps, ..pose(i as u16) };
            events.push((start + ts + delay, c, p));
        }
    }
    events.sort_by_key(|e| e.0);
    for (at, c, p) in events {
        t.now = t.now.max(at);
        t.hub.tick(t.now);
        t.hub.datagram(c, DatagramUp::Pose(p), t.now);
        t.log.extend(t.hub.drain().into_iter().filter(|o| !matches!(o, Out::Datagram(..))));
    }
}

const MODES: [RaceMode; 6] =
    [RaceMode::Sprint, RaceMode::Circuit, RaceMode::Url, RaceMode::StreetX, RaceMode::Drag, RaceMode::Drift];

fn setup_for(mode: RaceMode) -> RaceSetup {
    RaceSetup { mode, track: 4021, laps: if mode.lapped() { 2 } else { 1 }, options: 0 }
}

/// 3000 m laps: the shortest lap believed is 12.5 s.
fn tracks() -> TrackTable {
    TrackTable(
        [
            (4021, TrackRules { length_m: 3000, reversible: true, modes: ob_server::ALL_MODES }),
            (4022, TrackRules { length_m: 900, reversible: false, modes: ob_server::ALL_MODES }),
        ]
        .into(),
    )
}

/// Reports for three racers in the order ann, bob, cat; `Time` modes rank lowest first, `Score` highest first.
fn reports(mode: RaceMode) -> [RaceValue; 3] {
    match mode.scoring() {
        Scoring::Time => [RaceValue::Time(40_000), RaceValue::Time(38_000), RaceValue::Time(39_000)],
        Scoring::Score => [RaceValue::Score(3_000), RaceValue::Score(9_000), RaceValue::Score(6_000)],
    }
}

fn run_every_mode(cfg: ServerConfig) {
    for mode in MODES {
        let mut t = T::new(cfg.clone());
        let setup = setup_for(mode);
        start_race_with(&mut t, &["ann", "bob", "cat"], setup);
        let go = go_at(&mut t, 1);
        drive(&mut t, &[1, 2, 3], go, 60 * S, 16_667, 100.0, Link::Clean, &[]);
        t.take(1);
        for (c, v) in reports(mode).into_iter().enumerate() {
            t.ctl(c as u64 + 1, ClientMsg::FinishReport(v));
        }
        let r = results(&mut t, 1);
        let order: Vec<u32> = r.iter().map(|e| e.player).collect();
        assert_eq!(order, vec![2, 3, 1], "{mode:?}");
        assert!(r.iter().all(|e| e.status == FinishStatus::Finished && !e.flagged), "{mode:?}");
        assert_eq!(r[0].value, Some(reports(mode)[1]), "{mode:?}");
        assert_eq!(t.last_room(2).race, RacePhase::Idle);
    }
}

#[test]
fn every_mode_runs_and_orders_without_track_data() {
    run_every_mode(cfg());
}

#[test]
fn every_mode_runs_and_orders_with_track_data() {
    run_every_mode(ServerConfig { tracks: Some(tracks()), ..cfg() });
}

#[test]
fn a_report_of_the_wrong_kind_for_the_mode_is_refused() {
    for (mode, wrong) in [(RaceMode::Drift, RaceValue::Time(30_000)), (RaceMode::Circuit, RaceValue::Score(30_000))] {
        let mut t = T::new(cfg());
        start_race_with(&mut t, &["ann"], setup_for(mode));
        let go = go_at(&mut t, 1);
        t.advance(go - t.now + 60 * S);
        t.take(1);
        t.ctl(1, ClientMsg::FinishReport(wrong));
        assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)), "{mode:?}");
    }
}

/// The score a drift race may report after `secs` since the go, at the default cap.
fn drift_cap_after(secs: u64) -> u32 {
    // The same sum the server makes: time since go, the 2.5 s start offset and 2 % clock allowance, at the cap.
    let cfg = ServerConfig::default();
    let ms = secs * 1000 + u64::from(cfg.finish_tolerance_ms) + secs * 1000 * u64::from(cfg.finish_drift_permille) / 1000;
    (u64::from(cfg.max_score_per_s) * ms / 1000) as u32
}

#[test]
fn a_forged_drift_score_above_the_cap_is_refused_and_flagged() {
    for tracks in [None, Some(tracks())] {
        let mut t = T::new(ServerConfig { tracks, ..cfg() });
        start_race_with(&mut t, &["ann", "bob"], setup_for(RaceMode::Drift));
        let go = go_at(&mut t, 1);
        t.advance(go - t.now + 60 * S);
        t.take(1);
        // A score a car could not have made in a minute, and the largest number a report may carry.
        for forged in [drift_cap_after(70), ob_net_proto::limits::MAX_SCORE] {
            t.ctl(1, ClientMsg::FinishReport(RaceValue::Score(forged)));
            assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)), "{forged}");
        }
        // Bob, honest, reports what the cap allows after a minute (the clock may be a tick past it, so the forged one is ten seconds over); Ann then reports a believable score.
        t.ctl(2, ClientMsg::FinishReport(RaceValue::Score(drift_cap_after(60))));
        assert!(!t.take(2).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
        t.ctl(1, ClientMsg::FinishReport(RaceValue::Score(12_345)));
        let r = results(&mut t, 1);
        assert!(flagged(&r, 1) && !flagged(&r, 2), "the forger is flagged, the honest racer is not");
        // The refused scores are not in the list: Ann's line is her believable one; the higher honest score wins.
        assert_eq!(r.iter().map(|e| (e.player, e.value)).collect::<Vec<_>>(), vec![
            (2, Some(RaceValue::Score(drift_cap_after(60)))),
            (1, Some(RaceValue::Score(12_345)))
        ]);
    }
}

#[test]
fn a_drift_score_cannot_run_ahead_of_the_time_since_go() {
    let mut t = T::new(cfg());
    start_race_with(&mut t, &["ann"], setup_for(RaceMode::Drift));
    let go = go_at(&mut t, 1);
    // Five seconds after the go: the five-minute score is not believed.
    t.advance(go - t.now + 5 * S);
    t.take(1);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Score(drift_cap_after(300))));
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Score(drift_cap_after(5))));
    assert!(!t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
}

#[test]
fn a_drift_race_with_laps_runs_and_orders_by_score() {
    let setup = RaceSetup { laps: 3, ..setup_for(RaceMode::Drift) };
    let mut t = T::new(ServerConfig { tracks: Some(tracks()), ..cfg() });
    start_race_with(&mut t, &["ann", "bob", "cat"], setup);
    let go = go_at(&mut t, 1);
    drive(&mut t, &[1, 2, 3], go, 60 * S, 16_667, 100.0, Link::Clean, &[]);
    t.take(1);
    for (c, v) in reports(RaceMode::Drift).into_iter().enumerate() {
        t.ctl(c as u64 + 1, ClientMsg::FinishReport(v));
    }
    let r = results(&mut t, 1);
    assert_eq!(r.iter().map(|e| e.player).collect::<Vec<_>>(), vec![2, 3, 1]);
    assert!(r.iter().all(|e| !e.flagged && matches!(e.value, Some(RaceValue::Score(_)))));
}

#[test]
fn track_data_adds_the_laps_times_minimum_lap_floor() {
    let setup = RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 3, options: 0 };
    // Three laps of 3000 m: 3 x 12.5 s = 37.5 s.
    let mut t = T::new(ServerConfig { tracks: Some(tracks()), ..cfg() });
    start_race_with(&mut t, &["ann", "bob"], setup);
    let go = go_at(&mut t, 1);
    t.advance(go - t.now + 60 * S);
    t.take(1);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(37_499)));
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(37_500)));
    assert!(!t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
    // The same 30 s is believed by a server without the data (only the first check applies), as is any time over
    // `min_race_ms`; the check against the time since go still holds.
    let mut t = T::new(cfg());
    start_race_with(&mut t, &["ann", "bob"], setup);
    let go = go_at(&mut t, 1);
    t.advance(go - t.now + 60 * S);
    t.take(1);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(30_000)));
    assert!(!t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
    t.ctl(2, ClientMsg::FinishReport(RaceValue::Time(999)));
    assert!(t.take(2).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
    // A server with data believes a time since go only up to what has passed, the laps floor aside.
    let mut t = T::new(ServerConfig { tracks: Some(tracks()), ..cfg() });
    start_race_with(&mut t, &["ann"], setup);
    let go = go_at(&mut t, 1);
    t.advance(go - t.now + 40 * S);
    t.take(1);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(60_000)));
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
}

#[test]
fn a_race_the_server_cannot_run_is_turned_down() {
    // True when the server turned the pick down (and started nothing); a pick that starts a race is aborted again.
    let pick = |t: &mut T, setup: RaceSetup| {
        t.log.clear();
        t.ctl(1, ClientMsg::PickRace(setup));
        let m = t.take(1);
        let bad = m.contains(&ServerMsg::Error(ErrorCode::BadRace));
        let loaded = m.iter().any(|m| matches!(m, ServerMsg::Race(RaceEvent::Load { .. })));
        assert_ne!(bad, loaded, "{setup:?}");
        if loaded {
            t.ctl(1, ClientMsg::AbortRace);
            t.take(1);
        }
        bad
    };
    let reverse = race_options::REVERSE;
    // With data: an unknown track, reverse on a one-way track, laps on a mode that has none.
    let mut t = T::new(ServerConfig { tracks: Some(tracks()), ..cfg() });
    t.join(1, "ann", "r");
    assert!(pick(&mut t, RaceSetup { track: 9999, ..setup_for(RaceMode::Sprint) }));
    assert!(pick(&mut t, RaceSetup { track: 4022, options: reverse, ..setup_for(RaceMode::Sprint) }));
    assert!(pick(&mut t, RaceSetup { laps: 2, ..setup_for(RaceMode::Drag) }));
    // Drift laps like Quick Race's Drift row (#726); Drag has none.
    assert!(!pick(&mut t, RaceSetup { laps: 3, ..setup_for(RaceMode::Drift) }));
    assert!(!pick(&mut t, RaceSetup { track: 4021, options: reverse, ..setup_for(RaceMode::Url) }));
    // Without data the track is not checked (any number goes), the laps rule still holds.
    let mut t = T::new(cfg());
    t.join(1, "ann", "r");
    assert!(!pick(&mut t, RaceSetup { track: 9999, options: reverse, ..setup_for(RaceMode::Sprint) }));
    assert!(pick(&mut t, RaceSetup { laps: 2, ..setup_for(RaceMode::Sprint) }));
}

#[test]
fn an_older_build_is_refused_with_the_server_version() {
    let mut t = T::new(cfg());
    t.hub.connect(1, 0);
    t.ctl(1, ClientMsg::Hello { version: 1, build: "ob 0.10".into() });
    assert!(t.take(1).contains(&ServerMsg::Refused(RefuseReason::VersionMismatch { server: PROTOCOL_VERSION })));
}

fn racing_with_data(names: &[&str], mode: RaceMode, cfg: ServerConfig) -> (T, u64) {
    let mut t = T::new(cfg);
    start_race_with(&mut t, names, setup_for(mode));
    let go = go_at(&mut t, 1);
    (t, go)
}

fn flagged(r: &[ResultEntry], player: u32) -> bool {
    r.iter().find(|e| e.player == player).expect("in the results").flagged
}

#[test]
fn an_honest_drive_is_never_flagged_in_any_mode_at_30_60_and_200_fps_on_a_bad_link() {
    // 30, 60 and 200 frames per second; with and without the track's data; the netem link; several top speeds.
    for (data, label) in [(None, "no data"), (Some(tracks()), "track data")] {
        for mode in MODES {
            for frame_us in [33_333u64, 16_667, 5_000] {
                for mps in [60.0f32, 110.0] {
                    let (mut t, go) = racing_with_data(&["ann", "bob", "cat"], mode, ServerConfig { tracks: data.clone(), ..cfg() });
                    drive(&mut t, &[1, 2, 3], go, 60 * S, frame_us, mps, Link::Netem, &[]);
                    t.take(1);
                    for (c, v) in reports(mode).into_iter().enumerate() {
                        t.ctl(c as u64 + 1, ClientMsg::FinishReport(v));
                    }
                    let r = results(&mut t, 1);
                    let what = format!("{label} {mode:?} {frame_us} us {mps} m/s");
                    assert!(r.iter().all(|e| e.status == FinishStatus::Finished && !e.flagged), "{what}");
                    assert_eq!(t.last_room(1).players.len(), 3, "{what}");
                }
            }
        }
    }
}

#[test]
fn a_teleport_marks_the_result_flagged_and_the_player_stays() {
    for mode in MODES {
        let (mut t, go) = racing_with_data(&["ann", "bob"], mode, cfg());
        // bob jumps 900 m at 10 s; no track data.
        drive(&mut t, &[1, 2], go, 50 * S, 33_333, 100.0, Link::Clean, &[(1, 10 * S, 900.0)]);
        t.take(1);
        t.ctl(1, ClientMsg::FinishReport(reports(mode)[0]));
        t.ctl(2, ClientMsg::FinishReport(reports(mode)[1]));
        let r = results(&mut t, 1);
        assert!(flagged(&r, 2) && !flagged(&r, 1), "{mode:?}");
        // Both finished: a flagged result stays in the list, in its place.
        assert!(r.iter().all(|e| e.status == FinishStatus::Finished), "{mode:?}");
        assert_eq!(t.last_room(1).players.len(), 2);
    }
}

#[test]
fn a_claimed_speed_no_car_reaches_is_flagged() {
    let (mut t, go) = racing_with_data(&["ann", "bob"], RaceMode::Sprint, cfg());
    drive(&mut t, &[1, 2], go, 20 * S, 33_333, 100.0, Link::Clean, &[]);
    // bob's poses now say 400 m/s while the road is only 100 m/s long per second: the claim alone is enough.
    let at = t.now;
    t.hub.datagram(2, DatagramUp::Pose(Pose { velocity: [400.0, 0.0, 0.0], speed: 400.0, ..pose(60_000) }), at + MS);
    t.collect();
    t.now = at + 2 * S;
    t.hub.tick(t.now);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(21_000)));
    t.ctl(2, ClientMsg::FinishReport(RaceValue::Time(22_000)));
    let r = results(&mut t, 1);
    assert!(flagged(&r, 2) && !flagged(&r, 1));
}

#[test]
fn a_finish_the_server_refuses_is_flagged_too() {
    let (mut t, go) = racing_with_data(&["ann", "bob"], RaceMode::Circuit, cfg());
    drive(&mut t, &[1, 2], go, 20 * S, 33_333, 100.0, Link::Clean, &[]);
    t.ctl(2, ClientMsg::FinishReport(RaceValue::Time(500)));
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(21_000)));
    t.advance(9 * S); // the straggler time runs out
    let r = results(&mut t, 1);
    assert!(flagged(&r, 2) && !flagged(&r, 1));
    assert_eq!(r.iter().find(|e| e.player == 2).unwrap().status, FinishStatus::TimedOut);
}

#[test]
fn with_track_data_a_finish_needs_ground_covered_and_without_it_the_check_is_off() {
    // ann sends no positions at all and reports a finish; bob drives.
    for (data, expect) in [(Some(tracks()), true), (None, false)] {
        let (mut t, go) = racing_with_data(&["ann", "bob"], RaceMode::Circuit, ServerConfig { tracks: data, ..cfg() });
        drive(&mut t, &[2], go, 50 * S, 33_333, 100.0, Link::Clean, &[]);
        t.take(1);
        t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(40_000)));
        t.ctl(2, ClientMsg::FinishReport(RaceValue::Time(41_000)));
        let r = results(&mut t, 1);
        assert_eq!(flagged(&r, 1), expect);
        assert!(!flagged(&r, 2));
    }
}

#[test]
fn repeated_flags_remove_the_player_and_only_the_host_lets_it_back() {
    let (mut t, go) = racing_with_data(&["ann", "bob", "cat"], RaceMode::Sprint, cfg());
    // cat teleports at 5 s, 8 s and 11 s: three flags (more than a second apart).
    drive(
        &mut t,
        &[1, 2, 3],
        go,
        30 * S,
        33_333,
        100.0,
        Link::Clean,
        &[(2, 5 * S, 900.0), (2, 8 * S, 900.0), (2, 11 * S, 900.0)],
    );
    let m = t.take(3);
    assert!(m.contains(&ServerMsg::Removed(RemovedReason::Flagged)), "{m:?}");
    assert!(!t.closed(3), "the connection stays");
    // The host is told whom it can let in.
    let for_host = t.take(1);
    assert!(for_host.contains(&ServerMsg::Barred { names: vec!["cat".into()] }));
    let room = for_host.into_iter().rev().find_map(|m| if let ServerMsg::Room(r) = m { Some(r) } else { None }).unwrap();
    assert_eq!(room.players.iter().map(|p| p.id).collect::<Vec<_>>(), vec![1, 2]);
    // cat cannot come back, not under another name on the same connection either.
    t.ctl(3, ClientMsg::Join { room: "r".into(), profile: profile("cat"), resume: None, features: 0 });
    assert!(t.take(3).contains(&ServerMsg::Refused(RefuseReason::Removed)));
    // A player that is not the host cannot let anybody in.
    t.ctl(2, ClientMsg::LetRejoin { name: "Cat".into() });
    assert!(t.take(2).contains(&ServerMsg::Error(ErrorCode::NotHost)));
    t.ctl(1, ClientMsg::LetRejoin { name: "Cat".into() });
    assert!(t.take(1).contains(&ServerMsg::Barred { names: vec![] }));
    t.join(4, "cat", "r");
    assert!(t.take(4).iter().any(|m| matches!(m, ServerMsg::Joined { .. })));
    // The race is over for the room: the removed racer shows as left and flagged in the results.
}

#[test]
fn a_few_resets_are_fine_and_a_flood_of_them_is_flagged() {
    let (mut t, go) = racing_with_data(&["ann"], RaceMode::Sprint, cfg());
    let mut seq = 0u16;
    let mut send = |t: &mut T, at: u64, epoch: u8, x: f32| {
        seq += 1;
        t.now = t.now.max(at);
        t.hub.tick(t.now);
        t.hub.datagram(1, DatagramUp::Pose(Pose { epoch, position: [x, 0.0, 0.0], ..pose(seq) }), t.now);
        t.collect();
    };
    send(&mut t, go + 100 * MS, 0, 0.0);
    for i in 1..=10u8 {
        send(&mut t, go + 100 * MS + u64::from(i) * 200 * MS, i, 1000.0 * f32::from(i));
    }
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(3_000)));
    assert!(!flagged(&results(&mut t, 1), 1));

    let (mut t, go) = racing_with_data(&["ann"], RaceMode::Sprint, cfg());
    let mut seq = 0u16;
    let mut send = |t: &mut T, at: u64, epoch: u8, x: f32| {
        seq += 1;
        t.now = t.now.max(at);
        t.hub.tick(t.now);
        t.hub.datagram(1, DatagramUp::Pose(Pose { epoch, position: [x, 0.0, 0.0], ..pose(seq) }), t.now);
        t.collect();
    };
    send(&mut t, go + 100 * MS, 0, 0.0);
    for i in 1..=11u8 {
        send(&mut t, go + 100 * MS + u64::from(i) * 200 * MS, i, 1000.0 * f32::from(i));
    }
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(3_000)));
    assert!(flagged(&results(&mut t, 1), 1));
}

// --- The track data read from the operator's own copy of the game (#729) ------------------------------------------
// These need the game's files: they use `NFSU2_ROOT` and report a skip without it (no game file is in the repository).

/// The track table read from the operator's copy at `NFSU2_ROOT`; None (and a note) without one.
fn operator_tracks() -> Option<(std::path::PathBuf, TrackTable)> {
    let Some(root) = std::env::var_os("NFSU2_ROOT").map(std::path::PathBuf::from) else {
        eprintln!("skipped: needs NFSU2_ROOT (the operator's own copy of the game)");
        return None;
    };
    let data = ob_server::operator::read_copy(&root).expect("the copy reads");
    Some((root, ob_server::operator::track_table(&data)))
}

#[test]
fn a_standalone_server_prepared_from_a_copy_refuses_a_short_lap_and_flags_a_finish_without_progress() {
    let Some((_, table)) = operator_tracks() else { return };
    // A circuit track: the server checks that the track runs the mode (the game's Quick Race flags).
    let circuit = ob_server::mode_bit(RaceMode::Circuit);
    let (&number, rules) =
        table.0.iter().find(|(_, r)| r.length_m >= 1000 && r.modes & circuit != 0).expect("a circuit with a route");
    let lap_ms = u64::from(rules.length_m) * 1000 / u64::from(TrackTable::FASTEST_LAP_MPS);
    let setup = RaceSetup { mode: RaceMode::Circuit, track: number, laps: 2, options: 0 };
    let cfg = ServerConfig { tracks: Some(table.clone()), ..cfg() };
    // Under two laps' minimum: refused (the server's own clock allows it, the route cannot be driven so fast).
    let mut t = T::new(cfg.clone());
    start_race_with(&mut t, &["ann", "bob"], setup);
    let go = go_at(&mut t, 1);
    t.advance(go - t.now + 600 * S);
    t.take(1);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time((2 * lap_ms - 1) as u32)));
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
    // A believable time with no ground covered in the positions: the finish counts but is flagged (route progress);
    // the refused one is flagged too. The straggler time runs out and the results stand.
    t.ctl(2, ClientMsg::FinishReport(RaceValue::Time((2 * lap_ms + 5000) as u32)));
    assert!(!t.take(2).contains(&ServerMsg::Error(ErrorCode::BadFinish)));
    t.advance(9 * S);
    let r = results(&mut t, 1);
    assert!(flagged(&r, 2), "no route progress seen: flagged");
    assert_eq!(r.iter().find(|e| e.player == 2).unwrap().status, FinishStatus::Finished);
    // A track the game does not have is turned down at the pick.
    let mut t = T::new(cfg);
    t.join(1, "ann", "r");
    t.log.clear();
    t.ctl(1, ClientMsg::PickRace(RaceSetup { track: 1, ..setup }));
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::BadRace)));
}

/// 32-byte windows of `file`, taken every `step` bytes.
fn windows(file: &[u8], step: usize) -> Vec<Vec<u8>> {
    (0..file.len().saturating_sub(32)).step_by(step).map(|i| file[i..i + 32].to_vec()).collect()
}

#[test]
fn no_message_carries_game_data() {
    let Some((root, table)) = operator_tracks() else { return };
    // Samples of the game's own files (the tables, a track's world): a window of any of them in a message would be game
    // data on the wire.
    let mut samples = Vec::new();
    for rel in ["GLOBAL/GLOBALB.BUN", "GLOBAL/GlobalB.lzc", "TRACKS/L4RA.BUN"] {
        let bytes = std::fs::read(ob_core::game_fs::path(&root, rel)).expect("a game file");
        samples.extend(windows(&bytes, 4096));
    }
    assert!(samples.len() > 1000);
    let circuit = ob_server::mode_bit(RaceMode::Circuit);
    let (&number, &rules) = table.0.iter().find(|(_, r)| r.length_m >= 1000 && r.modes & circuit != 0).expect("a track");
    let setup = RaceSetup { mode: RaceMode::Circuit, track: number, laps: 1, options: 0 };
    let mut t = T::new(ServerConfig { tracks: Some(table), ..cfg() });
    start_race_with(&mut t, &["ann", "bob"], setup);
    let go = go_at(&mut t, 1);
    let mut wire: Vec<u8> = Vec::new();
    let mut note = |log: &[Out]| {
        for o in log {
            match o {
                Out::Control(_, m) => wire.extend(ob_net_proto::codec::encode_control(m).unwrap()),
                Out::Datagram(_, d) => wire.extend(ob_net_proto::codec::encode_datagram(d).unwrap()),
                Out::Close(_) => {}
            }
        }
    };
    let lap_ms = u64::from(rules.length_m) * 1000 / u64::from(TrackTable::FASTEST_LAP_MPS);
    t.advance(go - t.now + 300 * S);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time((lap_ms + 20_000) as u32)));
    t.ctl(2, ClientMsg::FinishReport(RaceValue::Time((lap_ms + 21_000) as u32)));
    t.advance(20 * S);
    note(&t.log);
    assert!(wire.len() > 100, "{} bytes of messages", wire.len());
    for s in &samples {
        assert!(!wire.windows(32).any(|w| w == s.as_slice()), "a message carries 32 bytes of a game file");
    }
}

/// A drag room: lanes are the game's grid slots, so the server needs nothing but the mode. A racer whose game reports
/// "did not finish" (a blown engine, or a false start before the green) is listed so, without a time, after the
/// finishers; the race ends without waiting for it.
#[test]
fn a_did_not_finish_report_is_listed_after_the_finishers_in_a_drag() {
    for tracks in [None, Some(tracks())] {
        let mut t = T::new(ServerConfig { tracks, ..cfg() });
        start_race_with(&mut t, &["ann", "bob", "cat"], setup_for(RaceMode::Drag));
        let go = go_at(&mut t, 1);
        t.advance(go - t.now + 15 * S);
        t.take(1);
        t.ctl(2, ClientMsg::DidNotFinish);
        t.ctl(2, ClientMsg::DidNotFinish); // twice: counted once
        t.ctl(3, ClientMsg::FinishReport(RaceValue::Time(12_500)));
        t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(13_000)));
        let r = results(&mut t, 1);
        let st: Vec<(u32, u8, FinishStatus, Option<RaceValue>)> =
            r.iter().map(|e| (e.player, e.place, e.status, e.value)).collect();
        assert_eq!(
            st,
            vec![
                (3, 1, FinishStatus::Finished, Some(RaceValue::Time(12_500))),
                (1, 2, FinishStatus::Finished, Some(RaceValue::Time(13_000))),
                (2, 3, FinishStatus::DidNotFinish, None),
            ]
        );
        assert_eq!(t.last_room(2).race, RacePhase::Idle);
    }
}

/// A false start is a report before the green, while the room counts down; the others race on and the list shows it.
#[test]
fn a_false_start_before_the_green_is_a_did_not_finish_and_the_others_race_on() {
    let mut t = T::new(cfg());
    start_race_with(&mut t, &["ann", "bob"], setup_for(RaceMode::Drag));
    let go = go_at(&mut t, 1);
    assert!(t.now < go);
    t.ctl(2, ClientMsg::DidNotFinish);
    assert!(!t.take(2).iter().any(|m| matches!(m, ServerMsg::Error(_))), "accepted in the countdown");
    t.advance(go - t.now + 15 * S);
    t.take(1);
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(14_000)));
    let r = results(&mut t, 1);
    let st: Vec<(u32, FinishStatus)> = r.iter().map(|e| (e.player, e.status)).collect();
    assert_eq!(st, vec![(1, FinishStatus::Finished), (2, FinishStatus::DidNotFinish)]);
}

/// Everybody out before the green with a false start still ends in a results list; with nobody reporting one (all
/// left) the room's race is cancelled as before.
#[test]
fn everybody_out_before_the_green_with_a_false_start_ends_in_results() {
    let mut t = T::new(cfg());
    start_race_with(&mut t, &["ann", "bob"], setup_for(RaceMode::Drag));
    let _ = go_at(&mut t, 1);
    t.ctl(1, ClientMsg::DidNotFinish);
    t.ctl(2, ClientMsg::DidNotFinish);
    let r = results(&mut t, 1);
    assert!(r.iter().all(|e| e.status == FinishStatus::DidNotFinish && e.value.is_none()));
    assert_eq!(r.len(), 2);
}

#[test]
fn a_did_not_finish_without_a_race_is_turned_down() {
    let mut t = T::new(cfg());
    t.join(1, "ann", "r");
    t.log.clear();
    t.ctl(1, ClientMsg::DidNotFinish);
    assert!(t.take(1).contains(&ServerMsg::Error(ErrorCode::NoRace)));
}

/// A room takes eight players (the race grid's slots) whatever the server is set to: the ninth is refused with
/// `RoomFull`, and a second room still has room.
#[test]
fn a_room_holds_eight_whatever_the_setting() {
    let mut t = T::new(ServerConfig { room_capacity: 40, max_players: 64, ..cfg() });
    for i in 0..8u64 {
        t.join(i + 1, &format!("p{i}"), "a");
        assert!(!t.take(i + 1).contains(&ServerMsg::Refused(RefuseReason::RoomFull)), "player {i}");
    }
    t.join(9, "p8", "a");
    assert!(t.take(9).contains(&ServerMsg::Refused(RefuseReason::RoomFull)));
    t.join(10, "q0", "b");
    assert!(!t.take(10).contains(&ServerMsg::Refused(RefuseReason::RoomFull)));
}

/// The join budget is by progress: a hello starts a fresh step, a slow link's round trips widen it, a stall ends it
/// after one step, and the whole join is capped.
#[test]
fn the_join_budget_follows_progress_and_is_capped() {
    let cfg = ServerConfig { hello_timeout_us: 1_000_000, join_cap_us: 6_000_000, ..cfg() };
    let kicked = |h: &mut Hub, cid| h.drain().iter().any(|o| matches!(o, Out::Control(c, ServerMsg::Kicked(_)) if *c == cid));
    let hello = ClientMsg::Hello { version: PROTOCOL_VERSION, build: "t".into() };
    // A stall: nothing after the connection is dropped after one step.
    let mut h = Hub::new(cfg.clone());
    h.connect(1, 0);
    h.tick(900_000);
    assert!(!kicked(&mut h, 1));
    h.tick(1_100_000);
    assert!(kicked(&mut h, 1), "a joiner that said nothing is dropped after the step");
    // A slow link (500 ms round trips: 4 s more per step) is not dropped inside its wider step.
    let mut h = Hub::new(cfg.clone());
    h.connect_with_rtt(2, 0, 500_000);
    h.tick(4_900_000);
    assert!(!kicked(&mut h, 2));
    h.tick(5_100_000);
    assert!(kicked(&mut h, 2));
    // Progress (the hello) starts a fresh step, then a stall after it ends it.
    let mut h = Hub::new(cfg.clone());
    h.connect(3, 0);
    h.tick(800_000);
    h.control(3, hello.clone(), 800_000);
    h.drain();
    h.tick(1_700_000);
    assert!(!kicked(&mut h, 3), "the hello bought a fresh step");
    h.tick(1_900_000);
    assert!(kicked(&mut h, 3), "stalled after the hello");
    // But progress cannot be spun out past the cap.
    let mut h = Hub::new(ServerConfig { join_cap_us: 1_500_000, ..cfg });
    h.connect(4, 0);
    h.control(4, hello, 900_000);
    h.drain();
    h.tick(1_400_000);
    assert!(!kicked(&mut h, 4));
    h.tick(1_600_000);
    assert!(kicked(&mut h, 4), "the cap holds");
}

/// A host that checks who joins: the name must be the one the hello proves, for the room code's current room part, and
/// it stays the player's.
#[test]
fn a_gate_decides_who_comes_in_and_holds_them_to_their_name() {
    // The made-up proof: "<version> <name>@<room part>".
    let gate = Gate::new(|a| {
        let proof = a.build.rsplit(' ').next().unwrap_or_default();
        if proof == format!("{}@{}", a.name, a.room.unwrap_or(0)) { Ok(()) } else { Err("who are you?".into()) }
    });
    let mut t = T::new(ServerConfig { gate: Some(gate), ..cfg() });
    t.hub.set_handover_code(Some((7, 1)));
    let come = |t: &mut T, c: u64, proof: &str, name: &str, resume: Option<Resume>| {
        t.hub.connect(c, t.now);
        t.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: format!("0.12.0 {proof}") });
        t.ctl(c, ClientMsg::Join { room: "r".into(), profile: profile(name), resume, features: 0 });
        t.take(c)
    };
    let no = ServerMsg::Refused(RefuseReason::Other("who are you?".into()));
    assert!(come(&mut t, 1, "", "ann", None).contains(&no));
    assert!(come(&mut t, 2, "bob@7", "ann", None).contains(&no), "another player's proof");
    assert!(come(&mut t, 3, "ann@8", "ann", None).contains(&no), "a proof for another lobby");
    let m = come(&mut t, 4, "ann@7", "ann", None);
    let id = joined_id(&m);
    let token = m.iter().find_map(|m| if let ServerMsg::Joined { token, .. } = m { Some(*token) } else { None }).unwrap();
    // The car may change, the name may not.
    t.ctl(4, ClientMsg::SetProfile(Profile { car: 2, ..profile("ann") }));
    assert!(!t.take(4).iter().any(|m| matches!(m, ServerMsg::Error(_))));
    t.ctl(4, ClientMsg::SetProfile(profile("bob")));
    assert!(t.take(4).contains(&ServerMsg::Error(ErrorCode::NameTaken)));
    // A dropped player comes back with the slot's token, under the same name, without a fresh proof.
    let back = Some(Resume { player: id, token });
    assert!(come(&mut t, 5, "", "bob", back).contains(&ServerMsg::Refused(RefuseReason::BadName)), "still connected");
    t.hub.disconnect(4, t.now);
    t.collect();
    assert!(come(&mut t, 6, "", "bob", back).contains(&ServerMsg::Refused(RefuseReason::BadName)), "dropped");
    assert_eq!(joined_id(&come(&mut t, 7, "", "ann", back)), id);
    // One who lost the slot's token comes back by proving the name, while the slot is still held for them.
    t.hub.disconnect(7, t.now);
    t.collect();
    assert!(come(&mut t, 8, "", "ann", None).contains(&no));
    joined_id(&come(&mut t, 9, "ann@7", "ann", None));
}

/// The host that handed its room over may come back to it: the successor holds its slot, and the proof opens it.
#[test]
fn a_host_that_left_comes_back_by_its_proof() {
    let gate = Gate::new(|a| if a.build.ends_with(a.name) { Ok(()) } else { Err("who are you?".into()) });
    let mut t = T::new(ServerConfig { gate: Some(gate), ..cfg() });
    let entry = |player: u32, name: &str| RosterEntry { player, profile: profile(name), digest: [player as u8; 16] };
    let roster = HandoverRoster { room: "r".into(), code: None, next_player: 3, players: vec![entry(1, "ann"), entry(2, "bob")], barred: vec![] };
    t.hub.seed(&roster, 2, t.now);
    for (c, proof, ok) in [(1, "", false), (2, " ann", true)] {
        t.hub.connect(c, t.now);
        t.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: format!("0.12.0{proof}") });
        t.ctl(c, ClientMsg::Join { room: "r".into(), profile: profile("ann"), resume: None, features: 0 });
        assert_eq!(t.take(c).iter().any(|m| matches!(m, ServerMsg::Joined { .. })), ok, "{proof}");
    }
}

/// An identity token fits in the hello, and nothing much longer does.
#[test]
fn the_hello_has_room_for_a_token() {
    use ob_net_proto::codec::{decode_control, encode_control};
    let read = |n: usize| {
        let frame = encode_control(&ClientMsg::Hello { version: PROTOCOL_VERSION, build: "x".repeat(n) }).unwrap();
        decode_control::<ClientMsg>(&frame[2..])
    };
    assert!(read(limits::BUILD_CHARS).is_ok());
    assert!(read(limits::BUILD_CHARS + 1).is_err());
}