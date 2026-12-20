//! Interest management in the shared world (#770) on the Hub with a fake clock: near players at the full rate, far
//! ones slower or not at all, a cap per receiver that keeps everybody drawn and favours the nearest, the 64-player
//! world's bandwidth per client, the 256-player world (#793), players that come and go, the same poses out for the
//! same events (also with the server's own tick at another cadence), and rooms left as they were (every pose).

use ob_net_proto::*;
use ob_server::{Hub, InterestLimits, Out, ServerConfig};
use std::collections::BTreeMap;

const MS: u64 = 1000;
/// The game sends its pose every second simulation tick: 30 a second.
const POSE_US: u64 = 33_333;

fn cfg(interest: InterestLimits) -> ServerConfig {
    ServerConfig { world: true, world_capacity: 256, world_instances: 4, max_players: 4096, interest, ..ServerConfig::default() }
}

/// A world on the Hub: player `i` is on connection `i + 1`.
struct W {
    hub: Hub,
    now: u64,
    ids: Vec<u32>,
    /// Poses received: (receiver index, sender id) → times, and bytes per receiver index.
    got: BTreeMap<(usize, u32), Vec<u64>>,
    bytes: Vec<u64>,
    /// Every datagram out, in order (the determinism digest).
    trace: Vec<(u64, u32, u64)>,
    tick_every: u64,
    last_tick: u64,
}

impl W {
    fn new(n: usize, lim: InterestLimits) -> Self {
        let mut w = W {
            hub: Hub::new(cfg(lim)),
            now: 0,
            ids: Vec::new(),
            got: BTreeMap::new(),
            bytes: vec![0; n],
            trace: Vec::new(),
            tick_every: 0,
            last_tick: 0,
        };
        for i in 0..n {
            w.enter(i);
        }
        w
    }
    fn enter(&mut self, i: usize) {
        let c = i as u64 + 1;
        self.now += MS;
        self.hub.connect(c, self.now);
        self.hub.control(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() }, self.now);
        let profile = Profile { name: format!("p{i}"), car: 1, color: 0 };
        self.hub.control(c, ClientMsg::JoinWorld { profile, resume: None, instance: None, features: features::WORLD }, self.now);
        let id = self
            .hub
            .drain()
            .into_iter()
            .find_map(|o| match o {
                Out::Control(to, ServerMsg::Joined { player, .. }) if to == c => Some(player),
                _ => None,
            })
            .expect("joined");
        if self.ids.len() <= i {
            self.ids.resize(i + 1, 0);
            self.bytes.resize(i + 1, 0);
        }
        self.ids[i] = id;
    }
    fn index_of_conn(c: u64) -> usize {
        c as usize - 1
    }
    /// Runs `secs` seconds: every player in `who` sends a pose every `POSE_US`, at its own phase, from `place(i, t)`.
    fn run(&mut self, secs: f64, who: &[usize], place: &dyn Fn(usize, f64) -> [f32; 3]) {
        let start = self.now;
        let ticks = (secs * 1e6 / POSE_US as f64) as u64;
        for k in 0..ticks {
            for &i in who {
                let at = start + k * POSE_US + (i as u64 * 500) % POSE_US;
                if self.tick_every > 0 {
                    while self.last_tick + self.tick_every <= at {
                        self.last_tick += self.tick_every;
                        self.hub.tick(self.last_tick);
                        self.hub.drain();
                    }
                }
                self.now = at;
                let t = (at - start) as f64 / 1e6;
                let pose = Pose {
                    seq: k as u16,
                    activity: Activity::FreeRoam,
                    position: place(i, t),
                    orientation: [0.0, 0.0, 0.0, 1.0],
                    rpm: 3000.0,
                    speed: 20.0,
                    gear: 3,
                    ..Pose::default()
                };
                self.hub.datagram(i as u64 + 1, DatagramUp::Pose(pose), at);
                for o in self.hub.drain() {
                    if let Out::Datagram(to, d) = o {
                        if let DatagramDown::Pose { player, .. } = &d {
                            let r = Self::index_of_conn(to);
                            self.got.entry((r, *player)).or_default().push(at);
                            self.bytes[r] += ob_net_proto::codec::encode_datagram(&d).expect("encodes").len() as u64;
                            self.trace.push((at, *player, to));
                        }
                    }
                }
            }
        }
        self.now = start + ticks * POSE_US;
    }
    /// Poses receiver `r` got from player index `s` in [from, to) µs.
    fn count(&self, r: usize, s: usize, from: u64, to: u64) -> usize {
        self.got.get(&(r, self.ids[s])).map_or(0, |v| v.iter().filter(|&&t| t >= from && t < to).count())
    }
    fn total(&self, r: usize, from: u64, to: u64) -> usize {
        self.got.iter().filter(|((x, _), _)| *x == r).map(|(_, v)| v.iter().filter(|&&t| t >= from && t < to).count()).sum()
    }
}

fn at(x: f32, y: f32) -> [f32; 3] {
    [x, y, 12.0]
}

#[test]
fn a_near_player_gets_every_pose() {
    let mut w = W::new(2, InterestLimits::default());
    let t0 = w.now;
    w.run(10.0, &[0, 1], &|i, _| at(i as f32 * 50.0, 0.0));
    let (from, to) = (t0 + 1_000_000, w.now);
    // 9 s at 30 a second, both ways.
    for (r, s) in [(0, 1), (1, 0)] {
        let n = w.count(r, s, from, to);
        assert!((268..=271).contains(&n), "{r} from {s}: {n}");
    }
}

#[test]
fn farther_players_come_slower_and_the_farthest_not_at_all_when_the_operator_says_so() {
    // The receiver at the centre; senders at 300 m (mid), 700 m (far) and 3 km (beyond).
    let place = |i: usize, _t: f64| match i {
        0 => at(0.0, 0.0),
        1 => at(300.0, 0.0),
        2 => at(0.0, -700.0),
        _ => at(2000.0, 2236.0),
    };
    let mut w = W::new(4, InterestLimits::default());
    let t0 = w.now;
    w.run(11.0, &[0, 1, 2, 3], &place);
    let (from, to) = (t0 + 1_000_000, t0 + 11_000_000);
    let (mid, far, beyond) = (w.count(0, 1, from, to), w.count(0, 2, from, to), w.count(0, 3, from, to));
    eprintln!("10 s: mid {mid}, far {far}, beyond {beyond}");
    assert!((99..=101).contains(&mid), "300 m: 10 a second, got {mid}");
    assert!((39..=41).contains(&far), "700 m: 4 a second, got {far}");
    assert!((9..=11).contains(&beyond), "3 km: 1 a second, got {beyond}");
    // Every 3 s window has a pose of the farthest one: a game keeps drawing it (it hides a car after 3 s of nothing).
    let v = &w.got[&(0, w.ids[3])];
    assert!(v.windows(2).all(|p| p[1] - p[0] <= 1_100_000), "gaps {v:?}");

    let off = InterestLimits { beyond_us: 0, ..InterestLimits::default() };
    let mut w = W::new(4, off);
    let t0 = w.now;
    w.run(6.0, &[0, 1, 2, 3], &place);
    assert_eq!(w.count(0, 3, t0 + 1_000_000, w.now), 0, "beyond the far tier: nothing");
    assert!(w.count(0, 2, t0 + 1_000_000, w.now) >= 19, "the far tier still comes");
}

#[test]
fn a_player_coming_closer_is_raised_to_the_full_rate() {
    // Player 1 drives from 2 km away straight at player 0 at 100 m/s and stops beside it.
    let mut w = W::new(2, InterestLimits::default());
    let t0 = w.now;
    w.run(22.0, &[0, 1], &|i, t| if i == 0 { at(0.0, 0.0) } else { at((2000.0 - 100.0 * t as f32).max(20.0), 0.0) });
    let s = |a: u64, b: u64| w.count(0, 1, t0 + a * 1_000_000, t0 + b * 1_000_000);
    let (first, last) = (s(1, 2), s(21, 22));
    assert!(first <= 2, "2 km away: about once a second, got {first}");
    assert!(last >= 29, "beside it: every pose, got {last}");
}

#[test]
fn the_cap_holds_in_a_crowd_keeps_everybody_drawn_and_favours_the_nearest() {
    // 64 players in a 70 m square: everybody is near everybody; uncapped that is 63 x 30 = 1890 poses a second each.
    let lim = InterestLimits::default();
    let cap = lim.max_per_s as usize;
    let mut w = W::new(64, lim);
    let all: Vec<usize> = (0..64).collect();
    let t0 = w.now;
    w.run(10.0, &all, &|i, _| at((i % 8) as f32 * 10.0, (i / 8) as f32 * 10.0));
    for r in 0..64 {
        // Every one-second window stays within the cap (the bucket's half-second burst only at the very start).
        for s in 1..10 {
            let n = w.total(r, t0 + s * 1_000_000, t0 + (s + 1) * 1_000_000);
            assert!(n <= cap, "player {r}, second {s}: {n} poses");
        }
        // Nobody vanishes: every other player came at least once in every 2 s (a game hides a car after 3 s).
        for o in (0..64).filter(|&o| o != r) {
            let v = &w.got[&(r, w.ids[o])];
            let v: Vec<u64> = v.iter().copied().filter(|&t| t >= t0 + 1_000_000).collect();
            assert!(v.windows(2).all(|p| p[1] - p[0] <= 2_000_000), "{r} from {o}: {v:?}");
        }
    }
    // Player 0 at a corner: its nearest neighbours (1 and 8, 10 m) come at the full rate, the far corner slowly.
    let s = |o: usize| w.count(0, o, t0 + 2_000_000, t0 + 10_000_000);
    assert!(s(1) >= 238 && s(8) >= 238, "nearest: {} and {}", s(1), s(8));
    assert!(s(63) <= 10, "far corner: {}", s(63));
}

/// Deterministic spread of a world: eight meeting points 1.2 km apart, eight players each driving lanes around them.
fn city(i: usize, t: f64) -> [f32; 3] {
    let (c, k) = (i % 8, i / 8);
    let (cx, cy) = ((c % 4) as f32 * 1200.0, (c / 4) as f32 * 1200.0);
    let d = ((t * 20.0) as f32 + k as f32 * 37.0) % 400.0;
    at(cx + k as f32 * 12.0, cy + d)
}

#[test]
fn a_64_player_world_stays_within_the_cap_per_client() {
    let lim = InterestLimits::default();
    let cap = f64::from(lim.max_per_s);
    let all: Vec<usize> = (0..64).collect();
    // The largest pose datagram (the server relays the sender's pose as it came; the encoding has varints).
    let pose_bytes = {
        let p = Pose { seq: u16::MAX, sent_us: u32::MAX, position: [1e6; 3], ..Pose::default() };
        ob_net_proto::codec::encode_datagram(&DatagramDown::Pose { player: u32::MAX, pose: p }).unwrap().len() as f64
    };
    let secs = 20.0;
    for (name, place, crowd) in [
        ("spread", &city as &dyn Fn(usize, f64) -> [f32; 3], false),
        ("crowd", &|i: usize, _t: f64| at((i % 8) as f32 * 5.0, (i / 8) as f32 * 5.0), true),
    ] {
        let mut w = W::new(64, lim.clone());
        let t0 = w.now;
        w.bytes.iter_mut().for_each(|b| *b = 0);
        w.run(secs, &all, place);
        let per: Vec<f64> = (0..64).map(|r| w.total(r, t0, w.now) as f64 / secs).collect();
        let bps: Vec<f64> = w.bytes.iter().map(|&b| b as f64 / secs).collect();
        let (pmax, pmean) = (per.iter().cloned().fold(0.0, f64::max), per.iter().sum::<f64>() / 64.0);
        let (bmax, bmean) = (bps.iter().cloned().fold(0.0, f64::max), bps.iter().sum::<f64>() / 64.0);
        eprintln!(
            "64 players, {name}: poses in per player {pmean:.1} a second (most {pmax:.1}; without interest management 1890), \
             pose datagrams {bmean:.0} B/s (most {bmax:.0}); cap {cap} poses, at most {:.0} B/s",
            cap * pose_bytes
        );
        // The cap, plus at most the bucket's half-second burst once over the run.
        let bound = cap + cap * 0.5 / secs;
        assert!(pmax <= bound, "{name}: {pmax} poses a second");
        assert!(bmax <= bound * pose_bytes, "{name}: {bmax} B/s");
        if crowd {
            assert!(pmean >= cap * 0.95, "a crowd uses the cap: {pmean}");
        } else {
            // A meeting point has 7 others in near reach; 56 more are 1.2 km and farther: about 7 x 30 + 56 x 1..4.
            assert!(pmean < cap, "spread: {pmean}");
        }
        // Every player still gets everybody (the world's far ones once a second or more).
        for r in 0..64 {
            assert_eq!(w.got.keys().filter(|(x, _)| *x == r).count(), 63, "player {r} heard of all 63 others");
        }
    }
}

/// The 256-player world (#793): in a crowd (everybody within 80 m) and spread over eight meeting points, every player
/// stays within the cap and its byte bound, hears every one of the 255 others, and never goes 3 s without a pose of
/// any of them (the game stops drawing a car after 3 s): one a second for 255 others would pass the default cap, so
/// the floor stretches instead of dropping the farthest.
#[test]
fn a_256_player_world_keeps_everybody_drawn_within_the_cap() {
    const N: usize = 256;
    let lim = InterestLimits::default();
    let cap = f64::from(lim.max_per_s);
    let all: Vec<usize> = (0..N).collect();
    let pose_bytes = {
        let p = Pose { seq: u16::MAX, sent_us: u32::MAX, position: [1e6; 3], ..Pose::default() };
        ob_net_proto::codec::encode_datagram(&DatagramDown::Pose { player: u32::MAX, pose: p }).unwrap().len() as f64
    };
    let secs = 12.0;
    fn spread(i: usize, t: f64) -> [f32; 3] {
        let (c, k) = (i % 8, i / 8);
        let (cx, cy) = ((c % 4) as f32 * 1200.0, (c / 4) as f32 * 1200.0);
        let d = ((t * 20.0) as f32 + k as f32 * 37.0) % 400.0;
        at(cx + k as f32 * 3.0, cy + d)
    }
    fn crowd(i: usize, _t: f64) -> [f32; 3] {
        at((i % 16) as f32 * 5.0, (i / 16) as f32 * 5.0)
    }
    for (name, place) in [("crowd", crowd as fn(usize, f64) -> [f32; 3]), ("spread", spread)] {
        let mut w = W::new(N, lim.clone());
        let t0 = w.now;
        w.bytes.iter_mut().for_each(|b| *b = 0);
        w.run(secs, &all, &place);
        let per: Vec<f64> = (0..N).map(|r| w.total(r, t0, w.now) as f64 / secs).collect();
        let bps: Vec<f64> = w.bytes.iter().map(|&b| b as f64 / secs).collect();
        let (pmax, pmean) = (per.iter().cloned().fold(0.0, f64::max), per.iter().sum::<f64>() / N as f64);
        let (bmax, bmean) = (bps.iter().cloned().fold(0.0, f64::max), bps.iter().sum::<f64>() / N as f64);
        // The longest wait of any receiver for any sender, from the first second on (the plans are made by then).
        let mut gap_max = 0u64;
        for times in w.got.values() {
            let mut last = t0 + 1_000_000;
            for &t in times {
                if t >= last {
                    gap_max = gap_max.max(t - last);
                    last = t;
                }
            }
            gap_max = gap_max.max(w.now - last);
        }
        eprintln!(
            "{N} players, {name}: poses in per player {pmean:.1} a second (most {pmax:.1}; without interest management \
             {}), pose datagrams {bmean:.0} B/s (most {bmax:.0}); longest wait for a sender {:.2} s",
            (N - 1) * 30,
            gap_max as f64 / 1e6
        );
        let bound = cap + cap * 0.5 / secs;
        assert!(pmax <= bound, "{name}: {pmax} poses a second");
        assert!(bmax <= bound * pose_bytes, "{name}: {bmax} B/s");
        for r in 0..N {
            assert_eq!(w.got.keys().filter(|(x, _)| *x == r).count(), N - 1, "{name}: player {r} heard of all others");
        }
        assert!(gap_max < 2_500_000, "{name}: a sender went {gap_max} µs without a pose at some receiver");
    }
}

#[test]
fn the_same_events_give_the_same_poses_whatever_the_server_tick() {
    let all: Vec<usize> = (0..32).collect();
    let mut digests = Vec::new();
    for tick in [0, 5_000, 16_667, 50_000] {
        let mut w = W::new(32, InterestLimits::default());
        w.tick_every = tick;
        w.last_tick = w.now;
        w.run(6.0, &all, &city);
        digests.push(w.trace);
    }
    assert!(!digests[0].is_empty());
    assert!(digests.windows(2).all(|d| d[0] == d[1]), "the poses out differ with the server's tick cadence");
}

#[test]
fn players_that_leave_get_nothing_and_a_new_one_is_planned_on_its_first_pose() {
    let mut w = W::new(3, InterestLimits::default());
    w.run(2.0, &[0, 1, 2], &|i, _| at(i as f32 * 20.0, 0.0));
    // Player 2 leaves.
    w.now += MS;
    w.hub.control(3, ClientMsg::Leave, w.now);
    w.hub.drain();
    let t1 = w.now;
    w.run(2.0, &[0, 1], &|i, _| at(i as f32 * 20.0, 0.0));
    assert_eq!(w.total(2, t1, w.now), 0, "no pose to a player that left");
    assert!(w.count(0, 1, t1, w.now) >= 58);
    // A newcomer gets the others from its first pose on (the plan is made again at once, no quarter-second wait).
    w.enter(3);
    let t2 = w.now;
    w.run(1.0, &[0, 1, 3], &|i, _| at(i as f32 * 20.0, 0.0));
    let first = w.got[&(3, w.ids[0])][0];
    assert!(first - t2 <= POSE_US * 2, "first pose after {} µs", first - t2);
}

#[test]
fn rooms_still_pass_every_pose_on_whatever_the_distance() {
    let mut hub = Hub::new(ServerConfig::default());
    for c in [1, 2] {
        hub.connect(c, 0);
        hub.control(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() }, MS);
        let profile = Profile { name: format!("r{c}"), car: 1, color: 0 };
        hub.control(c, ClientMsg::Join { room: "x".into(), profile, resume: None, features: 0 }, 2 * MS);
    }
    hub.drain();
    let mut got = 0;
    for k in 0..300u64 {
        let pose = Pose { position: [5000.0 * k as f32, 0.0, 0.0], orientation: [0.0, 0.0, 0.0, 1.0], ..Pose::default() };
        hub.datagram(1, DatagramUp::Pose(pose), 10 * MS + k * POSE_US);
        got += hub.drain().iter().filter(|o| matches!(o, Out::Datagram(2, DatagramDown::Pose { .. }))).count();
    }
    assert_eq!(got, 300);
}
