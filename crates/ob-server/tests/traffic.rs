//! Shared traffic (#864) on the Hub with a fake clock and four games in a world instance: groups by distance with a
//! margin, one owner per group, the owner's cars passed on by distance within each player's allowance, a car a member
//! takes and gives back, the owner leaving (another takes over with the cars the server knows), a late joiner, merging
//! and splitting groups, the Local mode, and a player without the feature left alone.

use ob_net_proto::*;
use ob_server::{Hub, Out, ServerConfig};

const MS: u64 = 1000;

fn cfg() -> ServerConfig {
    ServerConfig { world: true, max_players: 4096, pose_hz: 120, ..ServerConfig::default() }
}

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0x00FF00 }
}

struct T {
    hub: Hub,
    now: u64,
    log: Vec<Out>,
    seq: u16,
}

impl T {
    fn new(cfg: ServerConfig) -> Self {
        Self { hub: Hub::new(cfg), now: 0, log: Vec::new(), seq: 0 }
    }
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += MS;
        self.hub.control(c, m, self.now);
        self.log.extend(self.hub.drain());
    }
    fn enter(&mut self, c: u64, name: &str, take: u32) -> u32 {
        self.hub.connect(c, self.now);
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        self.ctl(c, ClientMsg::JoinWorld { profile: profile(name), resume: None, instance: Some(1), features: take });
        self.take(c)
            .iter()
            .find_map(|m| if let ServerMsg::Joined { player, .. } = m { Some(*player) } else { None })
            .expect("joined")
    }
    fn at(&mut self, c: u64, x: f32, y: f32) {
        self.seq = self.seq.wrapping_add(1);
        let pose = Pose {
            seq: self.seq,
            activity: Activity::FreeRoam,
            position: [x, y, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
            ..Default::default()
        };
        self.now += MS;
        self.hub.datagram(c, DatagramUp::Pose(pose), self.now);
        self.log.extend(self.hub.drain());
    }
    /// Lets the regrouping run.
    fn wait(&mut self, ms: u64) {
        let end = self.now + ms * MS;
        while self.now < end {
            self.now += 50 * MS;
            self.hub.tick(self.now);
            self.log.extend(self.hub.drain());
        }
    }
    fn up(&mut self, c: u64, b: TrafficBatch) {
        self.now += MS;
        self.hub.datagram(c, DatagramUp::Traffic(b), self.now);
        self.log.extend(self.hub.drain());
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
    fn cars_down(&mut self, c: u64) -> Vec<TrafficBatch> {
        let mut mine = Vec::new();
        self.log.retain(|o| match o {
            Out::Datagram(to, DatagramDown::Traffic(b)) if *to == c => {
                mine.push(b.clone());
                false
            }
            _ => true,
        });
        mine
    }
    /// Takes this connection's messages that `pick` keeps, leaving the others.
    fn pick<R>(&mut self, c: u64, pick: impl Fn(&ServerMsg) -> Option<R>) -> Vec<R> {
        let mut mine = Vec::new();
        self.log.retain(|o| match o {
            Out::Control(to, m) if *to == c => match pick(m) {
                Some(r) => {
                    mine.push(r);
                    false
                }
                None => true,
            },
            _ => true,
        });
        mine
    }
    fn role(&mut self, c: u64) -> Option<TrafficRole> {
        self.pick(c, |m| if let ServerMsg::Traffic(r) = m { Some(r.clone()) } else { None }).pop()
    }
    fn handed(&mut self, c: u64) -> Vec<SharedCar> {
        self.pick(c, |m| if let ServerMsg::TrafficCars { cars, .. } = m { Some(cars.clone()) } else { None })
            .into_iter()
            .flatten()
            .collect()
    }
}

fn car(id: u32, x: f32, y: f32) -> SharedCar {
    SharedCar {
        id,
        model: 3,
        flags: 0,
        position: [x, y, 0.0],
        orientation: [0.0, 0.0, 0.0, 1.0],
        velocity: [10.0, 0.0, 0.0],
    }
}

fn all_valid(log: &[Out]) {
    for o in log {
        match o {
            Out::Control(_, m) => {
                m.validate().unwrap_or_else(|e| panic!("{m:?}: {e}"));
                assert!(ob_net_proto::codec::encode_control(m).unwrap().len() - 2 <= MAX_CONTROL);
            }
            Out::Datagram(_, d) => {
                d.validate().unwrap_or_else(|e| panic!("{d:?}: {e}"));
                assert!(ob_net_proto::codec::encode_datagram(d).unwrap().len() <= MAX_DATAGRAM);
            }
            Out::Close(_) => {}
        }
    }
}

const TAKE: u32 = features::WORLD | features::TRAFFIC;

/// Four games: two near each other share, one far is alone, one without the feature is never grouped; the owner is the
/// lowest number; the owner's cars reach the near member by distance (none past `far_m`).
#[test]
fn near_players_share_one_owner_and_far_ones_run_their_own() {
    let mut t = T::new(cfg());
    let a = t.enter(1, "Ann", TAKE);
    let b = t.enter(2, "Bo", TAKE);
    let _c = t.enter(3, "Cy", TAKE);
    let _d = t.enter(4, "Di", features::WORLD);
    t.at(1, 0.0, 0.0);
    t.at(2, 300.0, 0.0);
    t.at(3, 5000.0, 0.0);
    t.at(4, 10.0, 0.0);
    t.wait(300);
    let ra = t.role(1).expect("A told its role");
    let rb = t.role(2).expect("B told its role");
    assert_eq!(ra.group, rb.group);
    assert!(ra.group != 0 && ra.owner == a && ra.members == vec![a, b], "{ra:?}");
    assert_eq!(t.role(3).expect("C told").group, 0, "C is alone");
    assert!(t.role(4).is_none(), "D took no traffic: never told");
    // A's cars: near B (every send), farther (every 250 ms), too far (never).
    let g = ra.group;
    let batch = |s: u32| TrafficBatch {
        group: g,
        epoch: ra.epoch,
        sent_us: s,
        cars: vec![car(a << 16 | 1, 290.0, 0.0), car(a << 16 | 2, 0.0, 0.0), car(a << 16 | 3, 900.0, 0.0)],
    };
    let mut got: Vec<Vec<u32>> = Vec::new();
    for k in 0..10u32 {
        t.up(1, batch(k * 100_000));
        let down: Vec<u32> = t.cars_down(2).iter().flat_map(|b| b.cars.iter().map(|c| c.id & 0xFFFF)).collect();
        got.push(down);
        t.now += 99 * MS;
    }
    let near = got.iter().filter(|v| v.contains(&1)).count();
    let far = got.iter().filter(|v| v.contains(&2)).count();
    assert_eq!(near, 10, "the near car every send: {got:?}");
    assert!((3..=5).contains(&far), "the farther car about every 250 ms: {got:?}");
    assert!(got.iter().all(|v| !v.contains(&3)), "past far_m never");
    assert!(t.cars_down(1).is_empty() && t.cars_down(3).is_empty(), "only the other members get the cars");
    // B is not the owner: its batches of cars it does not hold go nowhere.
    t.up(2, TrafficBatch { group: g, epoch: ra.epoch, sent_us: 0, cars: vec![car(b << 16 | 1, 0.0, 0.0)] });
    assert!(t.cars_down(1).is_empty(), "a member cannot send cars it does not hold");
    all_valid(&t.log);
}

/// The allowance: with many near cars a player gets at most its budget a second, nearest first.
#[test]
fn a_player_gets_no_more_than_its_allowance_nearest_first() {
    let mut c = cfg();
    c.traffic_limits.budget_per_s = 50.0;
    c.traffic_limits.budget_burst = 10.0;
    let mut t = T::new(c);
    let a = t.enter(1, "Ann", TAKE);
    t.enter(2, "Bo", TAKE);
    t.at(1, 0.0, 0.0);
    t.at(2, 0.0, 0.0);
    t.wait(300);
    let r = t.role(1).unwrap();
    let mut total = 0;
    let start = t.now;
    for k in 0..20u32 {
        for part in 0..4u32 {
            let cars = (0..9).map(|i| car(a << 16 | (part * 9 + i + 1), (part * 9 + i) as f32 * 3.0, 0.0)).collect();
            t.up(1, TrafficBatch { group: r.group, epoch: r.epoch, sent_us: k, cars });
        }
        let down = t.cars_down(2);
        if k == 0 {
            let ids: Vec<u32> = down.iter().flat_map(|b| b.cars.iter().map(|c| c.id & 0xFFFF)).collect();
            assert_eq!(ids.len(), 10, "the burst");
            assert!(ids.iter().all(|&i| i <= 10), "nearest first: {ids:?}");
        }
        total += down.iter().map(|b| b.cars.len()).sum::<usize>();
        t.now += 100 * MS;
    }
    let secs = (t.now - start) as f64 / 1e6;
    assert!(total as f64 <= 10.0 + 50.0 * secs + 1.0, "{total} cars in {secs} s");
    assert!(total >= 80, "the allowance is used: {total}");
    all_valid(&t.log);
}

/// A member takes a car it hit: the group is told who holds it, only the holder's sends of it pass on (the owner's
/// do not), and its give-back reaches the owner.
#[test]
fn a_taken_car_is_the_holders_until_it_gives_it_back() {
    let mut t = T::new(cfg());
    let a = t.enter(1, "Ann", TAKE);
    let b = t.enter(2, "Bo", TAKE);
    t.at(1, 0.0, 0.0);
    t.at(2, 50.0, 0.0);
    t.wait(300);
    let r = t.role(1).unwrap();
    t.take(2);
    let id = a << 16 | 7;
    t.up(1, TrafficBatch { group: r.group, epoch: r.epoch, sent_us: 1, cars: vec![car(id, 40.0, 0.0)] });
    assert_eq!(t.cars_down(2).len(), 1);
    t.ctl(2, ClientMsg::TrafficTake { epoch: r.epoch, car: id });
    let ra = t.role(1).expect("the owner is told");
    assert_eq!(ra.held, vec![TrafficHold { car: id, player: b }]);
    assert_eq!(t.role(2).unwrap().held, ra.held);
    // The owner's sends of it pass on no more; the holder's go to the owner.
    t.now += 200 * MS;
    t.up(1, TrafficBatch { group: r.group, epoch: ra.epoch, sent_us: 2, cars: vec![car(id, 41.0, 0.0)] });
    assert!(t.cars_down(2).is_empty());
    t.up(2, TrafficBatch { group: r.group, epoch: ra.epoch, sent_us: 3, cars: vec![car(id, 45.0, 0.0)] });
    assert_eq!(t.cars_down(1).iter().map(|b| b.cars[0].position[0]).collect::<Vec<_>>(), vec![45.0]);
    // A second take of it, by the owner or anybody, changes nothing.
    t.ctl(1, ClientMsg::TrafficTake { epoch: ra.epoch, car: id });
    assert!(t.role(1).is_none());
    t.ctl(2, ClientMsg::TrafficGive { epoch: ra.epoch, cars: vec![car(id, 46.0, 0.0)] });
    assert_eq!(t.handed(1).iter().map(|c| c.id).collect::<Vec<_>>(), vec![id]);
    assert!(t.role(2).unwrap().held.is_empty());
    all_valid(&t.log);
}

/// The owner leaves: the next member owns the group and gets the cars the server last saw, so nothing pops; a late
/// joiner near the group is told its role and gets cars at once.
#[test]
fn the_owner_leaving_hands_its_cars_on_and_a_late_joiner_gets_them() {
    let mut t = T::new(cfg());
    let a = t.enter(1, "Ann", TAKE);
    let b = t.enter(2, "Bo", TAKE);
    let c = t.enter(3, "Cy", TAKE);
    for (k, x) in [(1, 0.0), (2, 100.0), (3, 200.0)] {
        t.at(k, x, 0.0);
    }
    t.wait(300);
    let r = t.role(1).unwrap();
    assert_eq!(r.owner, a);
    let cars: Vec<SharedCar> = (1..=5).map(|i| car(a << 16 | i, 50.0 * i as f32, 10.0)).collect();
    t.up(1, TrafficBatch { group: r.group, epoch: r.epoch, sent_us: 1, cars: cars.clone() });
    t.take(2);
    t.ctl(1, ClientMsg::Leave);
    let rb = t.role(2).expect("B told");
    assert_eq!((rb.group, rb.owner, rb.members.clone()), (r.group, b, vec![b, c]), "B owns the same group");
    let mut handed: Vec<u32> = t.handed(2).iter().map(|c| c.id).collect();
    handed.sort_unstable();
    assert_eq!(handed, cars.iter().map(|c| c.id).collect::<Vec<_>>(), "B gets A's cars");
    // A late joiner near them.
    let d = t.enter(4, "Di", TAKE);
    t.at(4, 150.0, 0.0);
    t.wait(300);
    let rd = t.role(4).expect("D told");
    assert_eq!((rd.group, rd.owner), (r.group, b));
    assert!(rd.members.contains(&d));
    t.up(2, TrafficBatch { group: r.group, epoch: rd.epoch, sent_us: 2, cars: cars[..2].to_vec() });
    assert_eq!(t.cars_down(4).iter().map(|b| b.cars.len()).sum::<usize>(), 2, "D gets the cars near it at once");
    all_valid(&t.log);
}

/// Two groups that come near merge (the bigger keeps its number and owner, and gets the other's cars); one that drives
/// off past `keep_m` splits again, and the margin keeps a pair between `join_m` and `keep_m` together.
#[test]
fn groups_merge_and_split_with_a_margin() {
    let mut t = T::new(cfg());
    let a = t.enter(1, "Ann", TAKE);
    let b = t.enter(2, "Bo", TAKE);
    let c = t.enter(3, "Cy", TAKE);
    let d = t.enter(4, "Di", TAKE);
    t.at(1, 0.0, 0.0);
    t.at(2, 100.0, 0.0);
    t.at(3, 2000.0, 0.0);
    t.at(4, 2100.0, 0.0);
    t.at(1, 0.0, 0.0);
    t.wait(300);
    let (r1, r2) = (t.role(1).unwrap(), t.role(3).unwrap());
    assert!(r1.group != r2.group && r1.owner == a && r2.owner == c);
    // C and D drive over (C's car with them): one group of four under A, which gets C's cars.
    t.at(3, 300.0, 0.0);
    t.at(4, 350.0, 0.0);
    t.up(3, TrafficBatch { group: r2.group, epoch: r2.epoch, sent_us: 1, cars: vec![car(c << 16 | 1, 320.0, 0.0)] });
    t.wait(300);
    let r = t.role(1).unwrap();
    assert_eq!((r.group, r.owner, r.members.clone()), (r1.group, a, vec![a, b, c, d]));
    assert_eq!(t.handed(1).iter().map(|c| c.id).collect::<Vec<_>>(), vec![c << 16 | 1]);
    t.take(3);
    // D drives to 650 m from B (within keep_m of it): still in; then to 1300 m from everybody: out, alone.
    t.at(4, 650.0, 0.0);
    t.wait(300);
    assert!(t.role(4).is_none_or(|x| x.group == r.group));
    t.at(4, 1400.0, 0.0);
    t.wait(300);
    assert_eq!(t.role(4).unwrap().group, 0, "D alone again");
    all_valid(&t.log);
}

/// The Local mode: everybody alone, as offline; Ghost: groups as Shared, the mode told.
#[test]
fn local_mode_keeps_everybody_alone_and_ghost_is_told() {
    let mut c = cfg();
    c.traffic = TrafficMode::Local;
    let mut t = T::new(c);
    t.enter(1, "Ann", TAKE);
    t.enter(2, "Bo", TAKE);
    t.at(1, 0.0, 0.0);
    t.at(2, 1.0, 0.0);
    t.wait(300);
    let r = t.role(1).unwrap();
    assert_eq!((r.mode, r.group), (TrafficMode::Local, 0));
    let mut c = cfg();
    c.traffic = TrafficMode::Ghost;
    let mut t = T::new(c);
    t.enter(1, "Ann", TAKE);
    t.enter(2, "Bo", TAKE);
    t.at(1, 0.0, 0.0);
    t.at(2, 1.0, 0.0);
    t.wait(300);
    let r = t.role(2).unwrap();
    assert_eq!(r.mode, TrafficMode::Ghost);
    assert_ne!(r.group, 0);
}
