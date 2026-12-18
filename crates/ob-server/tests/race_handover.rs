//! The race a room runs when its host leaves (#720), as the Hubs hold it, with a fake clock: the old host's hub tells the
//! successor, the successor's hub puts the race back, and what a lying successor cannot do. No sockets, no threads.
//! (The same over real QUIC: `failover_e2e.rs`.)

use ob_net_proto::*;
use ob_server::{Hub, Out, ServerConfig, TrackRules, TrackTable};
use std::collections::HashMap;

const S: u64 = 1_000_000;

fn cfg() -> ServerConfig {
    ServerConfig {
        prepare_handover: true,
        countdown_us: 2 * S,
        load_timeout_us: 10 * S,
        straggler_timeout_us: 20 * S,
        resume_grace_us: 30 * S,
        tracks: Some(TrackTable([(7, TrackRules { length_m: 1000, reversible: false, modes: ob_server::ALL_MODES })].into_iter().collect())),
        ..ServerConfig::default()
    }
}

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0xFF0000 }
}

struct T {
    hub: Hub,
    now: u64,
    inbox: HashMap<u64, Vec<ServerMsg>>,
}

impl T {
    fn new(cfg: ServerConfig, now: u64) -> Self {
        Self { hub: Hub::new(cfg), now, inbox: HashMap::new() }
    }
    fn collect(&mut self) {
        for o in self.hub.drain() {
            if let Out::Control(c, m) = o {
                self.inbox.entry(c).or_default().push(m);
            }
        }
    }
    fn advance(&mut self, us: u64) {
        self.now += us;
        self.hub.tick(self.now);
        self.collect();
    }
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += 1000;
        self.hub.control(c, m, self.now);
        self.collect();
    }
    fn pose(&mut self, c: u64, seq: u16, x: f32, speed: f32) {
        let p = Pose {
            position: [x, 0.5, 0.0],
            velocity: [speed, 0.0, 0.0],
            speed,
            orientation: [0.0, 0.0, 0.0, 1.0],
            seq,
            ..Pose::default()
        };
        self.hub.datagram(c, DatagramUp::Pose(p), self.now);
        self.collect();
    }
    fn join(&mut self, c: u64, name: &str, resume: Option<Resume>) {
        self.hub.connect(c, self.now);
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        self.ctl(c, ClientMsg::Join { room: "r".into(), profile: profile(name), resume, features: 0 });
    }
    fn take(&mut self, c: u64) -> Vec<ServerMsg> {
        self.inbox.remove(&c).unwrap_or_default()
    }
    fn me(&self, c: u64) -> Resume {
        self.inbox[&c]
            .iter()
            .find_map(|m| if let ServerMsg::Joined { player, token } = m { Some(Resume { player: *player, token: *token }) } else { None })
            .unwrap()
    }
    fn last<R>(&self, c: u64, f: impl Fn(&ServerMsg) -> Option<R>) -> Option<R> {
        self.inbox.get(&c)?.iter().rev().find_map(f)
    }
}

/// Connections 1 (host), 2 (the successor), 3 in room "r", the handover ready.
fn old_host() -> T {
    let mut t = T::new(cfg(), 1000 * S);
    for (c, n) in [(1u64, "host"), (2, "ann"), (3, "bob")] {
        t.join(c, n, None);
    }
    t.ctl(1, ClientMsg::Reach(Reach::unreachable()));
    t.ctl(2, ClientMsg::Reach(Reach::rendezvous()));
    t.ctl(3, ClientMsg::Reach(Reach::unreachable()));
    t.ctl(2, ClientMsg::SuccessorKey { fingerprint: [7; 16] });
    for c in [1, 3] {
        t.ctl(c, ClientMsg::SuccessorAck { fingerprint: [7; 16] });
    }
    t
}

fn carry_to(t: &T, c: u64) -> Vec<Option<RaceCarry>> {
    t.inbox.get(&c).map(|v| v.iter().filter_map(|m| if let ServerMsg::RaceCarry(x) = m { Some(x.clone()) } else { None }).collect()).unwrap_or_default()
}

/// A race through load and countdown to go; returns go time.
fn start_race(t: &mut T, setup: RaceSetup) -> u64 {
    t.ctl(1, ClientMsg::PickRace(setup));
    for c in 1..=3 {
        t.ctl(c, ClientMsg::RaceReady);
    }
    let go = t.now + 2 * S;
    t.advance(2 * S + 1000);
    go
}

#[test]
fn only_the_successor_is_told_the_race_and_when_it_ends_that_there_is_none() {
    let mut t = old_host();
    for c in 1..=3 {
        t.take(c);
    }
    t.ctl(1, ClientMsg::PickRace(RaceSetup::sprint(7)));
    t.advance(50_000);
    assert!(matches!(carry_to(&t, 2).last(), Some(Some(c)) if matches!(c.stage, CarryStage::Loading { .. }) && c.host == 1 && c.racers.len() == 3));
    assert!(carry_to(&t, 1).is_empty() && carry_to(&t, 3).is_empty(), "nobody else is told the race state");
    for c in 1..=3 {
        t.ctl(c, ClientMsg::RaceReady);
    }
    t.advance(2 * S + 1000);
    t.take(2);
    // Idle ticks send nothing new within the second; the progress goes about once a second.
    t.advance(100_000);
    t.advance(100_000);
    assert!(carry_to(&t, 2).is_empty(), "no news, no message");
    t.advance(900_000);
    assert_eq!(carry_to(&t, 2).len(), 1, "the checked progress goes once a second");
    // A finish goes at once.
    let mut after = t.take(2);
    after.clear();
    t.advance(40_000 * 1000 / 1000);
    t.advance(5 * S);
    t.take(2);
    t.ctl(3, ClientMsg::FinishReport(RaceValue::Time(7000)));
    t.advance(50_000);
    let last = carry_to(&t, 2).pop().unwrap().unwrap();
    assert!(last.racers.iter().any(|r| r.player == 3 && matches!(r.outcome, Some(CarryOutcome::Finished { .. }))));
    // The race ends when the others are out: results to the room, nothing to carry.
    t.ctl(2, ClientMsg::FinishReport(RaceValue::Time(7500)));
    t.ctl(1, ClientMsg::FinishReport(RaceValue::Time(8000)));
    t.advance(50_000);
    assert_eq!(carry_to(&t, 2).pop(), Some(None));
}

/// A new host's hub that took the race over: seeded from what the old host's hub said, the clock going on.
fn new_host(old: &mut T, absent: &[u64], tamper: impl Fn(&mut RaceCarry)) -> T {
    let roster = old.last(2, |m| if let ServerMsg::Roster(r) = m { Some(r.clone()) } else { None }).expect("roster");
    let mut carry = carry_to(old, 2).pop().expect("a carry").expect("a race");
    tamper(&mut carry);
    // The old host's clock goes on; three seconds pass before the first player is back.
    let mut n = T::new(cfg(), old.now + 3 * S);
    n.hub.seed(&roster, 2, n.now);
    n.hub.seed_race(carry);
    // Everybody but the host and `absent` comes back, the successor first.
    let toks: Vec<(u64, Resume)> = (1..=3u64).map(|c| (c, old.me(c))).collect();
    for (c, name) in [(2u64, "ann"), (3, "bob"), (1, "host")] {
        if c == 1 || absent.contains(&c) {
            continue;
        }
        n.join(100 + c, name, Some(toks.iter().find(|(x, _)| *x == c).unwrap().1));
    }
    n
}

fn drive(t: &mut T, c: u64, from_m: f32, to_m: f32, seconds: u64) {
    // 30 Hz, seq counted up by this connection.
    let steps = seconds * 30;
    for i in 0..steps {
        let x = from_m + (to_m - from_m) * (i as f32 / steps as f32);
        t.pose(c, i as u16, x, (to_m - from_m) / seconds as f32);
        t.now += S / 30;
    }
}

fn results(t: &T, c: u64) -> Option<Vec<ResultEntry>> {
    t.last(c, |m| if let ServerMsg::Race(RaceEvent::Results { entries, .. }) = m { Some(entries.clone()) } else { None })
}

/// Old hub: a sprint of track 7 (1000 m; a finish needs at least 500 m of driving as the positions showed it) in which
/// bob has driven `bob_m` and ann the same, `go` seconds in.
fn race_underway(bob_m: f32) -> (T, u64) {
    let mut t = old_host();
    let go = start_race(&mut t, RaceSetup::sprint(7));
    drive(&mut t, 3, 0.0, bob_m, 10);
    drive(&mut t, 2, 0.0, bob_m, 10);
    t.advance(1100_000);
    (t, go)
}

#[test]
fn the_checked_progress_goes_on_at_the_new_host() {
    // Bob drove 600 m before the host left; at the new host he drives 100 m more and finishes: his finish stands.
    let (mut old, go) = race_underway(600.0);
    let mut n = new_host(&mut old, &[], |_| {});
    n.advance(100_000);
    // The race is back, the same go time, the clock goes on.
    let st = n.last(103, |m| if let ServerMsg::Room(r) = m { Some(r.clone()) } else { None }).unwrap();
    assert_eq!(st.race, RacePhase::Running { setup: RaceSetup::sprint(7), go_at_us: go });
    drive(&mut n, 103, 600.0, 700.0, 4);
    let t = ((n.now - go) / 1000) as u32;
    n.ctl(103, ClientMsg::FinishReport(RaceValue::Time(t)));
    drive(&mut n, 102, 600.0, 700.0, 1);
    n.ctl(102, ClientMsg::FinishReport(RaceValue::Time(t + 300)));
    n.advance(100_000);
    let res = results(&n, 103).expect("results");
    assert_eq!(res.iter().map(|e| (e.player, e.status, e.flagged)).collect::<Vec<_>>(), vec![
        (3, FinishStatus::Finished, false),
        (2, FinishStatus::Finished, false),
        (1, FinishStatus::Left, false),
    ]);
}

#[test]
fn without_the_carried_progress_the_same_finish_would_be_doubted() {
    // The contrast that shows the carried progress matters: the successor tells the new hub bob had driven nothing.
    let (mut old, go) = race_underway(600.0);
    let mut n = new_host(&mut old, &[], |c| {
        for r in &mut c.racers {
            r.watch = None;
        }
    });
    drive(&mut n, 103, 600.0, 700.0, 4);
    let t = ((n.now - go) / 1000) as u32;
    n.ctl(103, ClientMsg::FinishReport(RaceValue::Time(t)));
    drive(&mut n, 102, 600.0, 700.0, 1);
    n.ctl(102, ClientMsg::FinishReport(RaceValue::Time(t + 300)));
    n.advance(100_000);
    let res = results(&n, 103).expect("results");
    assert!(res.iter().find(|e| e.player == 3).unwrap().flagged, "only 100 m driven where 500 are needed");
}

#[test]
fn the_first_poses_after_the_handover_are_not_a_teleport() {
    // Poses of the new connection are numbered from 0 again, and a few seconds passed; neither may count as a jump.
    let (mut old, _) = race_underway(600.0);
    let mut n = new_host(&mut old, &[], |_| {});
    // 3 s of outage at up to 150 m/s allow 450 m + slack; bob is 60 m further on.
    n.pose(103, 0, 660.0, 20.0);
    n.pose(103, 1, 661.0, 20.0);
    assert!(!n.inbox.get(&103).is_some_and(|v| v.iter().any(|m| matches!(m, ServerMsg::Removed(_)))));
    // A teleport from there is still one.
    n.now += 100_000;
    n.pose(103, 2, 5000.0, 20.0);
    n.advance(1100_000);
    let go = match n.last(103, |m| if let ServerMsg::Room(r) = m { Some(r.race) } else { None }) {
        Some(RacePhase::Running { go_at_us, .. }) => go_at_us,
        other => panic!("{other:?}"),
    };
    drive(&mut n, 103, 5000.0, 5100.0, 2);
    n.ctl(103, ClientMsg::FinishReport(RaceValue::Time(((n.now - go) / 1000) as u32)));
    drive(&mut n, 102, 660.0, 700.0, 1);
    n.ctl(102, ClientMsg::FinishReport(RaceValue::Time(((n.now - go) / 1000) as u32)));
    n.advance(100_000);
    let res = results(&n, 102).expect("results");
    assert!(res.iter().find(|e| e.player == 3).unwrap().flagged);
}

#[test]
fn the_host_that_left_did_not_finish_and_racers_that_never_come_back_time_out_of_the_wait() {
    let (mut old, go) = race_underway(600.0);
    // Bob never comes back.
    let mut n = new_host(&mut old, &[3], |_| {});
    drive(&mut n, 102, 600.0, 700.0, 2);
    n.ctl(102, ClientMsg::FinishReport(RaceValue::Time(((n.now - go) / 1000) as u32)));
    n.advance(S);
    assert!(results(&n, 102).is_none(), "bob may still be driving: he is waited for");
    n.advance(31 * S);
    let res = results(&n, 102).expect("results after the wait");
    assert_eq!(res.iter().map(|e| (e.player, e.status)).collect::<Vec<_>>(), vec![
        (2, FinishStatus::Finished),
        (1, FinishStatus::Left),
        (3, FinishStatus::Left),
    ]);
}

#[test]
fn a_finish_nobody_confirms_is_in_the_results_and_doubted_and_a_forged_one_is_replaced() {
    let (mut old, go) = race_underway(600.0);
    // The successor's game wrote a finish for bob (who is back and drove 8 s) and one for the host.
    let forged = move |c: &mut RaceCarry| {
        for r in &mut c.racers {
            if r.player != 2 {
                r.outcome = Some(CarryOutcome::Finished { value: RaceValue::Time(5000), at_us: go + 5 * S });
            }
        }
    };
    let mut n = new_host(&mut old, &[], forged);
    drive(&mut n, 103, 600.0, 700.0, 3);
    let t = ((n.now - go) / 1000) as u32;
    drive(&mut n, 102, 600.0, 700.0, 1);
    n.ctl(102, ClientMsg::FinishReport(RaceValue::Time(t + 400)));
    assert!(results(&n, 102).is_none(), "the results wait for bob to say what he drove");
    n.ctl(103, ClientMsg::FinishReport(RaceValue::Time(t)));
    n.advance(100_000);
    let res = results(&n, 102).expect("results once bob answered");
    let by = |p: u32| *res.iter().find(|e| e.player == p).unwrap();
    assert_eq!(by(3).value, Some(RaceValue::Time(t)), "bob's own time");
    assert!(by(3).flagged, "bob and the successor disagreed");
    assert!(by(1).flagged && by(1).value == Some(RaceValue::Time(5000)), "the host's carried finish stays, unconfirmed");
    assert!(!by(2).flagged);
    assert_eq!(res.iter().map(|e| e.place).collect::<Vec<_>>(), vec![1, 2, 3]);
}

#[test]
fn the_same_finish_reported_again_confirms_it() {
    let (mut old, go) = race_underway(600.0);
    // Bob finished at the old host before it left.
    old.advance(S);
    old.ctl(3, ClientMsg::FinishReport(RaceValue::Time(((old.now - go) / 1000) as u32)));
    old.advance(50_000);
    let told = carry_to(&old, 2).pop().unwrap().unwrap();
    let bob_time = told.racers.iter().find_map(|r| match (r.player, r.outcome) {
        (3, Some(CarryOutcome::Finished { value, .. })) => Some(value),
        _ => None,
    });
    let mut n = new_host(&mut old, &[], |_| {});
    // Bob's game reports its finish again after reconnecting, the same value.
    n.ctl(103, ClientMsg::FinishReport(bob_time.unwrap()));
    drive(&mut n, 102, 600.0, 700.0, 2);
    n.ctl(102, ClientMsg::FinishReport(RaceValue::Time(((n.now - go) / 1000) as u32)));
    n.advance(100_000);
    let res = results(&n, 102).expect("results");
    assert!(res.iter().all(|e| !e.flagged || e.player == 1), "confirmed: not doubted: {res:?}");
    assert_eq!(res[0].player, 3);
}

#[test]
fn flags_are_carried_so_a_flagged_racer_cannot_start_clean() {
    let (mut old, _) = race_underway(600.0);
    // Two flags at the old host (impossible speed), a second apart.
    old.pose(3, 5000, 610.0, 5000.0);
    old.advance(1100_000);
    old.pose(3, 5001, 611.0, 5000.0);
    old.advance(1100_000);
    let told = carry_to(&old, 2).pop().unwrap().unwrap();
    assert_eq!(told.racers.iter().find(|r| r.player == 3).unwrap().flags, 2);
    let mut n = new_host(&mut old, &[], |_| {});
    n.take(103);
    // One more is the third: out of the room.
    n.pose(103, 0, 620.0, 5000.0);
    assert!(n.inbox.get(&103).is_some_and(|v| v.iter().any(|m| matches!(m, ServerMsg::Removed(RemovedReason::Flagged)))));
}

#[test]
fn a_racer_the_successor_wrote_off_is_back_in_the_race_by_saying_it_is_still_in() {
    let (mut old, go) = race_underway(600.0);
    let mut n = new_host(&mut old, &[], move |c| {
        for r in &mut c.racers {
            if r.player == 3 {
                r.outcome = Some(CarryOutcome::Left { at_us: go + S });
            }
        }
    });
    let st = |n: &T| n.last(103, |m| if let ServerMsg::Room(r) = m { Some(r.clone()) } else { None }).unwrap();
    assert!(!st(&n).players.iter().find(|p| p.id == 3).unwrap().in_race());
    n.ctl(103, ClientMsg::RaceReady);
    assert!(st(&n).players.iter().find(|p| p.id == 3).is_some());
    drive(&mut n, 103, 600.0, 700.0, 3);
    n.ctl(103, ClientMsg::FinishReport(RaceValue::Time(((n.now - go) / 1000) as u32)));
    drive(&mut n, 102, 600.0, 700.0, 1);
    n.ctl(102, ClientMsg::FinishReport(RaceValue::Time(((n.now - go) / 1000) as u32 + 300)));
    n.advance(100_000);
    let res = results(&n, 102).expect("results");
    assert_eq!(res[0].player, 3);
    assert_eq!(res[0].status, FinishStatus::Finished);
}

#[test]
fn a_race_still_loading_or_counting_down_goes_on_too() {
    // Counting down when the host leaves: the go time is the one the room was told; the clock goes on.
    let mut t = old_host();
    t.ctl(1, ClientMsg::PickRace(RaceSetup::sprint(7)));
    for c in 1..=3 {
        t.ctl(c, ClientMsg::RaceReady);
    }
    t.advance(50_000);
    let told = carry_to(&t, 2).pop().unwrap().unwrap();
    let CarryStage::Countdown { go_at_us } = told.stage else { panic!("{:?}", told.stage) };
    let mut n = new_host(&mut t, &[], |_| {});
    n.advance(100_000);
    let st = n.last(103, |m| if let ServerMsg::Room(r) = m { Some(r.clone()) } else { None }).unwrap();
    // Three seconds passed: the go time (two seconds after ready) is past, and the race runs.
    assert_eq!(st.race, RacePhase::Running { setup: RaceSetup::sprint(7), go_at_us });
}

#[test]
fn a_player_removed_for_flags_stays_out_at_the_new_host() {
    let (mut old, _) = race_underway(600.0);
    // Bob collects three flags (impossible speed, a second apart) and is removed.
    for i in 0..3u16 {
        old.pose(3, 6000 + i, 610.0 + f32::from(i), 5000.0);
        old.advance(1100_000);
    }
    assert!(old.inbox[&3].iter().any(|m| matches!(m, ServerMsg::Removed(RemovedReason::Flagged))));
    let mut n = new_host(&mut old, &[3], |_| {});
    n.advance(100_000);
    // He tries to get back in at the new host, by name.
    n.join(200, "bob", None);
    assert!(
        n.inbox[&200].iter().any(|m| matches!(m, ServerMsg::Refused(RefuseReason::Removed))),
        "refused: {:?}",
        n.inbox[&200]
    );
    // The new host can let him back in, as the old one could.
    n.ctl(102, ClientMsg::LetRejoin { name: "bob".into() });
    n.join(201, "bob", None);
    assert!(n.inbox[&201].iter().any(|m| matches!(m, ServerMsg::Joined { .. })));
}
