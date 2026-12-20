//! Trust and moderation (#760) on the Hub with a fake clock: range checks, teleports, speeds held to the car table and
//! reset rates in the shared world; floods; the car table and the name filter on every way in; the operator's bans and
//! kicks by key (from the config and from the ban file while the server runs); the world's key wait.

use ob_net::player_key::{PlayerKey, fingerprint_of, prove_room_key};
use ob_net_proto::*;
use ob_server::{CarRules, CarTable, Hub, Moderation, Out, ServerConfig, parse_name_filter};

const MS: u64 = 1000;
const S: u64 = 1_000_000;

fn binding(c: u64) -> [u8; 32] {
    let mut b = [0u8; 32];
    b[..8].copy_from_slice(&c.to_le_bytes());
    b[31] = 0x76;
    b
}

fn world_cfg() -> ServerConfig {
    ServerConfig { world: true, max_players: 512, ..ServerConfig::default() }
}

fn profile(n: &str, car: u16) -> Profile {
    Profile { name: n.into(), car, color: 0x00FF00 }
}

fn pose(seq: u16, x: f32) -> Pose {
    Pose { seq, position: [x, 0.0, 0.0], orientation: [0.0, 0.0, 0.0, 1.0], ..Pose::default() }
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
    fn pump(&mut self) {
        self.log.extend(self.hub.drain());
    }
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += MS;
        self.hub.control(c, m, self.now);
        self.pump();
    }
    fn greet(&mut self, c: u64) {
        self.hub.connect(c, self.now);
        self.hub.bind(c, binding(c));
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        self.take(c);
    }
    fn enter_as(&mut self, c: u64, p: Profile) {
        self.greet(c);
        self.ctl(c, ClientMsg::JoinWorld { profile: p, resume: None, instance: None, features: features::WORLD });
    }
    fn enter(&mut self, c: u64, name: &str, key: &PlayerKey) {
        self.enter_as(c, profile(name, 1));
        self.ctl(c, ClientMsg::ChatKey(prove_room_key(key, &binding(c))));
    }
    fn pose_at(&mut self, c: u64, p: Pose, at: u64) {
        self.now = self.now.max(at);
        self.hub.datagram(c, DatagramUp::Pose(p), self.now);
        self.pump();
    }
    fn tick(&mut self, at: u64) {
        self.now = self.now.max(at);
        self.hub.tick(self.now);
        self.pump();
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
    /// Poses relayed to `c` since the last call.
    fn poses_to(&mut self, c: u64) -> Vec<(u32, Pose)> {
        let mut v = Vec::new();
        self.log.retain(|o| match o {
            Out::Datagram(to, DatagramDown::Pose { player, pose }) if *to == c => {
                v.push((*player, *pose));
                false
            }
            _ => true,
        });
        v
    }
    fn closed(&self, c: u64) -> bool {
        self.log.iter().any(|o| *o == Out::Close(c))
    }
}

fn key() -> PlayerKey {
    PlayerKey::generate().unwrap()
}

fn kicked(msgs: &[ServerMsg]) -> Option<KickReason> {
    msgs.iter().find_map(|m| if let ServerMsg::Kicked(k) = m { Some(k.clone()) } else { None })
}

/// Two players in the world: 1 sends, 2 watches.
fn pair(cfg: ServerConfig) -> T {
    let mut t = T::new(cfg);
    t.enter(1, "Ann", &key());
    t.enter(2, "Bob", &key());
    t.take(1);
    t.take(2);
    t
}

/// Out-of-range controls and an orientation that is no rotation are flagged and never reach the others; an honest pose
/// right after goes through.
#[test]
fn out_of_range_poses_are_not_relayed() {
    let mut t = pair(world_cfg());
    let mut at = t.now;
    for bad in [
        Pose { steer: 3.0, ..pose(1, 0.0) },
        Pose { throttle: -1.0, ..pose(2, 0.0) },
        Pose { brake: 1.9, ..pose(3, 0.0) },
        Pose { orientation: [0.0; 4], ..pose(4, 0.0) },
    ] {
        at += 100 * MS;
        t.pose_at(1, bad, at);
        assert!(t.poses_to(2).is_empty(), "{bad:?} was relayed");
    }
    t.pose_at(1, pose(5, 1.0), at + 100 * MS);
    assert_eq!(t.poses_to(2).len(), 1);
}

/// A teleport (farther than the speed limit allows in the time since) is flagged and not relayed; the next pose from the
/// new place goes through. Three flags at least a cooldown apart take the player out of the world, and its name is
/// refused for the bar's time.
#[test]
fn teleports_are_flagged_and_repeated_flags_remove_and_bar() {
    let mut t = pair(world_cfg());
    let mut at = t.now + 100 * MS;
    t.pose_at(1, pose(1, 0.0), at);
    assert_eq!(t.poses_to(2).len(), 1);
    let mut x = 0.0;
    for i in 0..3u16 {
        at += 1_100 * MS;
        x += 5_000.0;
        t.pose_at(1, pose(10 + i * 2, x), at);
        assert!(t.poses_to(2).is_empty(), "the jump {i} was relayed");
        if i < 2 {
            at += 33 * MS;
            t.pose_at(1, pose(11 + i * 2, x + 1.0), at);
            assert_eq!(t.poses_to(2).len(), 1, "the pose after jump {i}");
        }
    }
    assert!(t.take(1).contains(&ServerMsg::Removed(RemovedReason::Flagged)));
    assert!(t.hub.world_of(1).is_none());
    // Bob sees Ann leave.
    assert!(t.take(2).iter().any(|m| matches!(m, ServerMsg::World(u) if u.left == [1])));
    // The same connection (back to greeted) and a new one are refused under that name for the bar's time.
    t.ctl(
        1,
        ClientMsg::JoinWorld { profile: profile("ANN", 1), resume: None, instance: None, features: features::WORLD },
    );
    assert_eq!(t.take(1), [ServerMsg::Refused(RefuseReason::Removed)]);
    t.enter_as(3, profile("Ann", 1));
    assert_eq!(t.take(3), [ServerMsg::Refused(RefuseReason::Removed)]);
    // After it, the name is free again.
    t.tick(at + 601 * S);
    t.enter_as(4, profile("Ann", 1));
    assert!(t.take(4).iter().any(|m| matches!(m, ServerMsg::Joined { .. })));
}

/// A stream of bad poses counts one flag per cooldown, not one per pose: a burst of glitches is not an instant removal.
#[test]
fn a_burst_of_bad_poses_counts_one_flag_per_cooldown() {
    let mut t = pair(world_cfg());
    let mut at = t.now;
    for i in 0..25u16 {
        at += 40 * MS;
        t.pose_at(1, Pose { steer: 5.0, ..pose(i, 0.0) }, at);
    }
    assert!(t.hub.world_of(1).is_some(), "one second of bad poses is one flag");
    assert!(t.poses_to(2).is_empty());
}

/// With the car table, a speed above the player's car's own limit is flagged (the server-wide limit would take it);
/// without one, the server-wide limit holds. The car is the server's number, never what a client says it can do.
#[test]
fn speeds_are_held_to_the_car_table() {
    let table = CarTable([(1, CarRules { max_speed_mps: 60.0 }), (2, CarRules { max_speed_mps: 120.0 })].into());
    let fast = |seq| Pose { velocity: [70.0, 0.0, 0.0], speed: 70.0, ..pose(seq, 0.0) };
    let mut t = pair(ServerConfig { cars: Some(table.clone()), ..world_cfg() });
    t.pose_at(1, fast(1), t.now + 100 * MS);
    assert!(t.poses_to(2).is_empty(), "70 m/s in a 60 m/s car");
    // The faster car: the same pose is fine.
    t.ctl(1, ClientMsg::SetProfile(profile("Ann", 2)));
    t.pose_at(1, fast(2), t.now + 100 * MS);
    assert_eq!(t.poses_to(2).len(), 1);
    // No table: only the server-wide 150 m/s.
    let mut t = pair(world_cfg());
    t.pose_at(1, fast(1), t.now + 100 * MS);
    assert_eq!(t.poses_to(2).len(), 1);
    t.pose_at(1, Pose { speed: 200.0, ..pose(2, 0.0) }, t.now + 100 * MS);
    assert!(t.poses_to(2).is_empty());
}

/// Resets (new epochs, which excuse a jump) are free up to the burst, then flagged until they come back.
#[test]
fn resets_are_rate_limited_in_the_world() {
    // Every reset lands far from the watcher: interest management (#770) would thin such poses out, so here every
    // sender counts as near and each relayed pose shows.
    let interest = ob_server::InterestLimits { near_m: f32::MAX, ..Default::default() };
    let mut t = pair(ServerConfig { interest, ..world_cfg() });
    let mut at = t.now + 100 * MS;
    t.pose_at(1, pose(0, 0.0), at);
    t.poses_to(2);
    for i in 1..=10u8 {
        at += 100 * MS;
        t.pose_at(1, Pose { epoch: i, ..pose(u16::from(i), 1000.0 * f32::from(i)) }, at);
        assert_eq!(t.poses_to(2).len(), 1, "reset {i}");
    }
    at += 100 * MS;
    t.pose_at(1, Pose { epoch: 11, ..pose(11, 20_000.0) }, at);
    assert!(t.poses_to(2).is_empty(), "the 11th reset in a second");
    // A minute later the allowance is back.
    at += 60 * S;
    t.pose_at(1, Pose { epoch: 12, ..pose(12, 30_000.0) }, at);
    assert_eq!(t.poses_to(2).len(), 1);
}

/// Rates: a pose flood is a kick within a second; a control-message flood is a kick; neither reaches the others in
/// more than the allowed rate.
#[test]
fn floods_are_kicked() {
    let mut t = pair(world_cfg());
    let at = t.now + 100 * MS;
    for i in 0..400u16 {
        t.pose_at(1, pose(i, 0.0), at + u64::from(i) * 2 * MS);
    }
    assert_eq!(kicked(&t.take(1)), Some(KickReason::RateLimit));
    assert!(t.poses_to(2).len() <= 30, "a flood relayed past the rate");

    let mut t = pair(world_cfg());
    for _ in 0..200 {
        t.hub.control(1, ClientMsg::WorldList, t.now);
        t.pump();
    }
    assert_eq!(kicked(&t.take(1)), Some(KickReason::RateLimit));
    assert!(t.closed(1));
}

/// The car table and the name filter on every way in: the world, a room, a game room, and a profile change.
#[test]
fn the_car_table_and_the_name_filter_on_every_way_in() {
    let cfg = ServerConfig {
        cars: Some(CarTable([(1, CarRules { max_speed_mps: 80.0 })].into())),
        name_filter: parse_name_filter("rude\n"),
        game_rooms: true,
        hub: true,
        ..world_cfg()
    };
    let mut t = T::new(cfg);
    t.enter_as(1, profile("Ann", 99));
    assert_eq!(t.take(1), [ServerMsg::Refused(RefuseReason::BadCar)]);
    t.enter_as(2, profile("R.u.D.e Boy", 1));
    assert_eq!(t.take(2), [ServerMsg::Refused(RefuseReason::BadName)]);
    t.greet(3);
    t.ctl(3, ClientMsg::Join { room: "r".into(), profile: profile("Cid", 7), resume: None, features: 0 });
    assert_eq!(t.take(3), [ServerMsg::Refused(RefuseReason::BadCar)]);
    t.greet(4);
    let setup = LobbySetup {
        name: "Jo's game".into(),
        race: RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 3, options: 0 },
        max_players: 4,
        access: Access::Open,
    };
    t.ctl(4, ClientMsg::CreateGame { profile: profile("rudeness", 1), setup, features: features::GAME_ROOMS });
    assert!(t.take(4).contains(&ServerMsg::Refused(RefuseReason::BadName)));
    // The Server Lobby (#772) refuses the same, and the connection stays.
    t.greet(6);
    t.ctl(6, ClientMsg::EnterHub { profile: profile("Rude", 1), features: features::HUB });
    assert_eq!(t.take(6), [ServerMsg::HubRefused(RefuseReason::BadName)]);
    t.ctl(6, ClientMsg::EnterHub { profile: profile("Eve", 99), features: features::HUB });
    assert_eq!(t.take(6), [ServerMsg::HubRefused(RefuseReason::BadCar)]);
    // Inside: a change to a bad car or name is refused and nothing changes.
    t.enter_as(5, profile("Dan", 1));
    t.take(5);
    t.ctl(5, ClientMsg::SetProfile(profile("Dan", 50)));
    assert_eq!(t.take(5), [ServerMsg::Error(ErrorCode::BadCar)]);
    t.ctl(5, ClientMsg::SetProfile(profile("RUDE", 1)));
    assert_eq!(t.take(5), [ServerMsg::Error(ErrorCode::BadName)]);
}

/// A key banned in the config is taken off the server as soon as it proves itself, in the world and in a room; a key
/// proof that does not sign this connection is a strike, not a way around the ban.
#[test]
fn a_banned_key_is_removed_where_it_proves_itself() {
    let bad = key();
    let cfg = ServerConfig { bans: vec![fingerprint_of(&bad.public()).to_uppercase()], ..world_cfg() };
    let mut t = T::new(cfg);
    t.enter(1, "Ann", &bad);
    assert_eq!(kicked(&t.take(1)), Some(KickReason::Banned));
    assert!(t.closed(1));
    // A room with chat: the key comes with the chat key.
    t.greet(2);
    t.ctl(2, ClientMsg::Join { room: "r".into(), profile: profile("Bob", 1), resume: None, features: features::CHAT });
    t.ctl(2, ClientMsg::ChatKey(prove_room_key(&bad, &binding(2))));
    assert_eq!(kicked(&t.take(2)), Some(KickReason::Banned));
    // A proof made for another connection does not count (and is a strike).
    t.enter_as(3, profile("Cid", 1));
    t.take(3);
    t.ctl(3, ClientMsg::ChatKey(prove_room_key(&bad, &binding(99))));
    assert_eq!(kicked(&t.take(3)), None);
    assert!(t.hub.world_of(3).is_some());
}

/// The ban file while the server runs: a new ban removes the key now; a kick line removes it once and bars it for
/// ten minutes (also under a new connection), is not acted on again while the line stays, and the key is welcome
/// after the bar. Removing a ban lets the key in again.
#[test]
fn the_ban_file_bans_and_kicks_at_runtime() {
    let (ka, kb) = (key(), key());
    let (fa, fb) = (fingerprint_of(&ka.public()), fingerprint_of(&kb.public()));
    let mut t = pair(world_cfg());
    // Players 1 and 2 have keys of their own; put two known keys in instead.
    t.enter(3, "Cid", &ka);
    t.enter(4, "Dan", &kb);
    t.take(3);
    t.take(4);

    let m = Moderation::parse(&format!("{fa} spam\n")).unwrap();
    t.hub.set_moderation(&m, t.now);
    t.pump();
    assert_eq!(kicked(&t.take(3)), Some(KickReason::Banned));
    assert_eq!(kicked(&t.take(4)), None);
    assert_eq!(t.hub.banned_count(), 1);

    let m = Moderation::parse(&format!("{fa}\nkick {fb} rude\n")).unwrap();
    t.hub.set_moderation(&m, t.now);
    t.pump();
    assert_eq!(kicked(&t.take(4)), Some(KickReason::Barred { secs: 600 }));
    // Back at once under the same key: barred, with the time left.
    t.enter(5, "Dan", &kb);
    assert!(matches!(kicked(&t.take(5)), Some(KickReason::Barred { secs }) if (590..=600).contains(&secs)));
    // The file read again with the kick line still in it acts on nothing new.
    t.tick(t.now + 601 * S);
    t.hub.set_moderation(&m, t.now);
    t.enter(6, "Dan", &kb);
    t.tick(t.now + S);
    assert_eq!(kicked(&t.take(6)), None);
    assert!(!t.closed(6));
    // The ban taken out of the file: the key is welcome.
    t.hub.set_moderation(&Moderation::default(), t.now);
    t.enter(7, "Cid", &ka);
    assert_eq!(kicked(&t.take(7)), None);
}

/// The world asks for a key: a player that proves none within the wait is removed; one that does stays; with the wait
/// at 0 nobody is asked. Rooms never ask.
#[test]
fn the_world_needs_a_key_in_time() {
    let mut t = T::new(world_cfg());
    t.enter_as(1, profile("Ann", 1));
    t.enter(2, "Bob", &key());
    t.greet(3);
    t.ctl(3, ClientMsg::Join { room: "r".into(), profile: profile("Cid", 1), resume: None, features: 0 });
    t.take(1);
    t.take(2);
    t.take(3);
    t.tick(t.now + 9 * S);
    assert_eq!(kicked(&t.take(1)), None);
    t.tick(t.now + 2 * S);
    assert_eq!(kicked(&t.take(1)), Some(KickReason::NoKey));
    assert_eq!(kicked(&t.take(2)), None);
    assert_eq!(kicked(&t.take(3)), None);

    let mut t = T::new(ServerConfig { world_key_wait_us: 0, ..world_cfg() });
    t.enter_as(1, profile("Ann", 1));
    t.tick(t.now + 60 * S);
    assert_eq!(kicked(&t.take(1)), None);
}

/// A second key on one connection is ignored: a barred player cannot swap its key for a fresh one on the same
/// connection, and a key once proven stays the connection's.
#[test]
fn one_key_per_connection() {
    let (good, bad) = (key(), key());
    let mut t = T::new(world_cfg());
    t.enter(1, "Ann", &good);
    t.take(1);
    t.hub.set_moderation(&Moderation::parse(&fingerprint_of(&good.public())).unwrap(), t.now);
    t.pump();
    assert_eq!(kicked(&t.take(1)), Some(KickReason::Banned));
    // Another connection proves a clean key first, then tries the banned one: the second proof changes nothing.
    t.enter(2, "Bob", &bad);
    t.ctl(2, ClientMsg::ChatKey(prove_room_key(&good, &binding(2))));
    assert_eq!(kicked(&t.take(2)), None);
}

/// Everything the server sends on these paths passes the protocol's validators.
#[test]
fn every_message_is_valid() {
    let mut t = pair(world_cfg());
    t.hub.set_moderation(&Moderation::default(), t.now);
    t.pose_at(1, Pose { steer: 9.0, ..pose(1, 0.0) }, t.now + 100 * MS);
    t.tick(t.now + 20 * S);
    for o in &t.log {
        if let Out::Control(_, m) = o {
            m.validate().unwrap_or_else(|e| panic!("{m:?}: {e}"));
        }
    }
}
