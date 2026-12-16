//! The Hub's rules with a fake clock: no sockets, no threads.

use ob_net_proto::*;
use ob_server::{Hub, Out, ServerConfig, TrackRules, TrackTable};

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
        self.ctl(c, ClientMsg::Join { room: room.into(), profile: profile(name), resume: None });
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
    t.ctl(8, ClientMsg::Join { room: "x".into(), profile: profile("zed"), resume: None });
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
    t.take(c)
        .into_iter()
        .find_map(|m| if let ServerMsg::Race(RaceEvent::Results { entries, .. }) = m { Some(entries) } else { None })
        .expect("results")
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
    assert!(room.players.iter().find(|p| p.id == 1).unwrap().in_race);
    assert!(!room.players.iter().find(|p| p.id == 2).unwrap().in_race);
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
        },
    );
    let id = joined_id(&t.take(5));
    assert_ne!(id, 2);
    t.hub.disconnect(5, t.now);
    // The right token gets id 2 back.
    t.hub.connect(6, t.now);
    t.ctl(6, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    t.ctl(6, ClientMsg::Join { room: "r".into(), profile: profile("bob"), resume: Some(bob) });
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

const MODES: [RaceMode; 6] =
    [RaceMode::Sprint, RaceMode::Circuit, RaceMode::Url, RaceMode::StreetX, RaceMode::Drag, RaceMode::Drift];

fn setup_for(mode: RaceMode) -> RaceSetup {
    RaceSetup { mode, track: 4021, laps: if mode.lapped() { 2 } else { 1 }, options: 0 }
}

/// 3000 m laps: the shortest lap believed is 12.5 s.
fn tracks() -> TrackTable {
    TrackTable(
        [
            (4021, TrackRules { length_m: 3000, reversible: true }),
            (4022, TrackRules { length_m: 900, reversible: false }),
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
        t.advance(go - t.now + 60 * S);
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
    assert!(pick(&mut t, RaceSetup { laps: 3, ..setup_for(RaceMode::Drift) }));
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
