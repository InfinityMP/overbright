//! The shared world room (#759) on the Hub with a fake clock: no host, the operator's capacity, instances that new
//! players overflow into, the instance and its count in every update, the roster in batches, a picked instance, the
//! lobby's list, requests a world has no use for, resume, and an older build refused with words.

use ob_net_proto::*;
use ob_server::{Hub, Out, ServerConfig};

const MS: u64 = 1000;

fn cfg(capacity: usize, instances: usize) -> ServerConfig {
    ServerConfig { world: true, world_capacity: capacity, world_instances: instances, max_players: 4096, ..ServerConfig::default() }
}

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0x00FF00 }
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
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += MS;
        self.hub.control(c, m, self.now);
        self.log.extend(self.hub.drain());
    }
    fn greet(&mut self, c: u64) {
        self.hub.connect(c, self.now);
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    }
    fn enter(&mut self, c: u64, name: &str, instance: Option<u16>) {
        self.greet(c);
        self.ctl(c, ClientMsg::JoinWorld { profile: profile(name), resume: None, instance, features: features::WORLD });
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
}

fn updates(msgs: &[ServerMsg]) -> Vec<WorldUpdate> {
    msgs.iter().filter_map(|m| if let ServerMsg::World(u) = m { Some(u.clone()) } else { None }).collect()
}

fn joined(msgs: &[ServerMsg]) -> Option<u32> {
    msgs.iter().find_map(|m| if let ServerMsg::Joined { player, .. } = m { Some(*player) } else { None })
}

/// Every message the Hub sends passes the protocol's own validators (what a receiving game checks).
fn all_valid(log: &[Out]) {
    for o in log {
        if let Out::Control(_, m) = o {
            m.validate().unwrap_or_else(|e| panic!("{m:?}: {e}"));
            let f = ob_net_proto::codec::encode_control(m).expect("encodes");
            assert!(f.len() - 2 <= MAX_CONTROL);
        }
    }
}

/// The server offers the world bit only when it runs a world; a game's own server (the default) runs none and refuses
/// a world join with its own reason, and the lobby's list says so.
#[test]
fn a_world_only_where_the_operator_runs_one() {
    let mut t = T::new(ServerConfig::default());
    t.greet(1);
    let hello = t.take(1);
    assert!(matches!(hello[0], ServerMsg::Hello { features, .. } if features & features::WORLD == 0));
    t.ctl(1, ClientMsg::WorldList);
    assert_eq!(t.take(1), [ServerMsg::Error(ErrorCode::NoWorld)]);
    t.ctl(1, ClientMsg::JoinWorld { profile: profile("Ann"), resume: None, instance: None, features: features::WORLD });
    assert_eq!(t.take(1), [ServerMsg::Refused(RefuseReason::NoWorld)]);

    let mut t = T::new(cfg(64, 4));
    t.greet(1);
    assert!(matches!(t.take(1)[0], ServerMsg::Hello { features, .. } if features & features::WORLD != 0));
}

/// No host: the first player is nobody's host, nobody gets a room state, and a world outlives every single player
/// (the first one leaving changes nothing for the others).
#[test]
fn the_world_has_no_host_and_outlives_its_first_player() {
    let mut t = T::new(cfg(64, 4));
    t.enter(1, "Ann", None);
    t.enter(2, "Bo", None);
    t.enter(3, "Cy", None);
    assert!(t.log.iter().all(|o| !matches!(o, Out::Control(_, ServerMsg::Room(_)))), "a world sends no room state");
    // Ann, the first, leaves: the others get her gone and stay; no new host, no handover.
    t.log.clear();
    t.hub.disconnect(1, t.now);
    t.log.extend(t.hub.drain());
    for c in [2, 3] {
        let u = updates(&t.take(c));
        assert_eq!(u.len(), 1);
        assert_eq!((u[0].instance, u[0].count, u[0].left.clone()), (1, 2, vec![1]));
    }
    assert_eq!(t.hub.world_counts(), [(1, 2)]);
    // A host's request is refused in a world: no lobby, no race, no mute.
    for m in [
        ClientMsg::PickRace(RaceSetup::sprint(7)),
        ClientMsg::StageSetup(LobbySetup { name: "g".into(), race: RaceSetup::sprint(7), max_players: 4, access: Access::Open }),
        ClientMsg::Start,
        ClientMsg::SetReady(true),
        ClientMsg::ChatMute { player: 3, muted: true },
        ClientMsg::LetRejoin { name: "Ann".into() },
        ClientMsg::Kick { player: 3 },
    ] {
        t.ctl(2, m.clone());
        assert_eq!(t.take(2), [ServerMsg::Error(ErrorCode::InWorld)], "{m:?}");
    }
    // A Kick in the world (no host) takes nobody out: the target hears nothing and both stay.
    assert!(t.take(3).iter().all(|m| !matches!(m, ServerMsg::Removed(_) | ServerMsg::Kicked(_))));
    assert_eq!(t.hub.world_counts(), [(1, 2)]);
    // Typed chat in the world (#761) needs the CHAT feature in the join: this one took none.
    t.ctl(2, ClientMsg::Chat { text: "hi".into() });
    assert_eq!(t.take(2), [ServerMsg::ChatRefused(ChatRefusal::Off)]);
    // Quick chat reaches the instance.
    t.ctl(2, ClientMsg::Say { phrase: 3 });
    assert_eq!(t.take(3), [ServerMsg::Said { player: 2, phrase: 3 }]);
    all_valid(&t.log);
}

/// The capacity is the operator's: with 3 a fourth player goes into instance 2, a fifth too; the updates carry the
/// instance and its count; the list shows both. When instance 1 has room again, the next joiner fills it first.
#[test]
fn a_full_instance_sends_new_players_to_the_next() {
    let mut t = T::new(cfg(3, 3));
    for (c, n) in [(1, "A"), (2, "B"), (3, "C"), (4, "D"), (5, "E")] {
        t.enter(c, n, None);
    }
    assert_eq!(t.hub.world_counts(), [(1, 3), (2, 2)]);
    let mine = updates(&t.take(4));
    assert_eq!((mine[0].instance, mine[0].count, mine[0].capacity), (2, 1, 3), "D opened instance 2");
    // E's first update names E first, then D; D heard of E.
    let e = updates(&t.take(5));
    assert_eq!(e[0].players.iter().map(|p| p.id).collect::<Vec<_>>(), [5, 4]);
    // The poses of instance 1 never reach instance 2.
    t.log.clear();
    let pose = Pose { orientation: [0.0, 0.0, 0.0, 1.0], ..Pose::default() };
    t.hub.datagram(1, DatagramUp::Pose(pose), t.now);
    t.log.extend(t.hub.drain());
    let to: Vec<u64> = t.log.iter().filter_map(|o| if let Out::Datagram(c, _) = o { Some(*c) } else { None }).collect();
    assert_eq!(to, [2, 3]);
    // The lobby's list (asked before joining) shows both instances with their counts.
    t.greet(9);
    t.take(9);
    t.ctl(9, ClientMsg::WorldList);
    assert_eq!(
        t.take(9),
        [ServerMsg::Worlds {
            capacity: 3,
            instances: vec![WorldInstance { instance: 1, players: 3 }, WorldInstance { instance: 2, players: 2 }]
        }]
    );
    // B leaves instance 1; the next joiner fills it before instance 2.
    t.hub.disconnect(2, t.now);
    t.enter(6, "F", None);
    assert_eq!(t.hub.world_of(6), Some(1));
    // Instances 1 to 3 full: the server is full for world joiners, with its usual refusal.
    for (c, n) in [(7, "G"), (8, "H"), (10, "I"), (11, "J")] {
        t.enter(c, n, None);
    }
    assert_eq!(t.hub.world_counts(), [(1, 3), (2, 3), (3, 3)]);
    t.log.clear();
    t.enter(12, "K", None);
    assert_eq!(t.take(12).last(), Some(&ServerMsg::Refused(RefuseReason::ServerFull)));
    all_valid(&t.log);
}

/// A picked instance (a friend's): taken when it has room, refused when it is full or past the server's instances;
/// a name taken in one instance sends the joiner to another instead of refusing it.
#[test]
fn a_picked_instance_and_names() {
    let mut t = T::new(cfg(2, 2));
    t.enter(1, "Ann", None);
    t.enter(2, "Bo", Some(2));
    assert_eq!(t.hub.world_of(2), Some(2));
    t.enter(3, "Cy", Some(2));
    assert_eq!(t.hub.world_of(3), Some(2));
    t.log.clear();
    t.enter(4, "Di", Some(2));
    assert_eq!(t.take(4).last(), Some(&ServerMsg::Refused(RefuseReason::RoomFull)));
    t.enter(5, "Ed", Some(3));
    assert_eq!(t.take(5).last(), Some(&ServerMsg::Refused(RefuseReason::RoomFull)));
    // "ann" is taken in instance 1 and instance 2 is full: refused for the name.
    t.enter(6, "ann", None);
    assert_eq!(t.take(6).last(), Some(&ServerMsg::Refused(RefuseReason::NameTaken)));
    // Bo leaves instance 2: "ann" goes there.
    t.hub.disconnect(2, t.now);
    t.enter(7, "ann", None);
    assert!(t.hub.world_counts().contains(&(2, 2)));
    // A changed name that another player of the instance has is refused; the instance hears a good one.
    t.log.clear();
    t.ctl(3, ClientMsg::SetProfile(profile("ANN")));
    assert_eq!(t.take(3), [ServerMsg::Error(ErrorCode::NameTaken)]);
    t.ctl(3, ClientMsg::SetProfile(profile("Cyd")));
    let u = updates(&t.take(7));
    assert_eq!(u[0].players[0].profile.name, "Cyd");
}

/// A big instance: the joiner gets everybody in updates of at most WORLD_BATCH, itself first, every one valid and
/// within the control cap; the instance's capacity is the operator's (no fixed cap in the project).
#[test]
fn a_joiner_gets_a_big_instance_in_batches() {
    let n = 100;
    let mut t = T::new(cfg(300, 1));
    for c in 1..=n {
        t.enter(c, &format!("Player {c}"), None);
    }
    let mine = updates(&t.take(n));
    assert_eq!(mine.len(), (n as usize).div_ceil(limits::WORLD_BATCH));
    assert_eq!(mine[0].players[0].id, n as u32, "itself first");
    let ids: std::collections::BTreeSet<u32> = mine.iter().flat_map(|u| u.players.iter().map(|p| p.id)).collect();
    assert_eq!(ids.len(), n as usize);
    assert!(mine.iter().all(|u| u.count == n as u16 && u.capacity == 300 && u.players.len() <= limits::WORLD_BATCH));
    all_valid(&t.log);
}

/// What a player is doing goes to the whole instance as an update of that player, under the lobby allowance.
#[test]
fn activity_changes_reach_the_instance() {
    let mut t = T::new(cfg(64, 1));
    t.enter(1, "Ann", None);
    t.enter(2, "Bo", None);
    t.log.clear();
    t.ctl(1, ClientMsg::SetActivity(Activity::Shop));
    let u = updates(&t.take(2));
    assert_eq!(u.len(), 1);
    assert_eq!((u[0].players[0].id, u[0].players[0].activity), (1, Activity::Shop));
    // Flipping faster than the allowance: the value is kept and goes out once the allowance refills.
    for i in 0..20 {
        let a = if i % 2 == 0 { Activity::Menus } else { Activity::FreeRoam };
        t.ctl(1, ClientMsg::SetActivity(a));
    }
    let burst = updates(&t.take(2)).len();
    assert!(burst <= 8, "{burst} updates for 20 flips");
    t.now += 4_000_000;
    t.hub.tick(t.now);
    t.log.extend(t.hub.drain());
    let last = updates(&t.take(2)).pop().expect("the held change went out");
    assert_eq!(last.players[0].activity, Activity::FreeRoam);
}

/// A dropped player takes its place back in the same instance with its resume token.
#[test]
fn resume_returns_to_the_same_instance() {
    let mut t = T::new(cfg(2, 3));
    t.enter(1, "Ann", None);
    t.enter(2, "Bo", None);
    t.enter(3, "Cy", None);
    let (cy, tok) = t
        .take(3)
        .iter()
        .find_map(|m| if let ServerMsg::Joined { player, token } = m { Some((*player, *token)) } else { None })
        .unwrap();
    assert_eq!(t.hub.world_of(cy), Some(2));
    t.enter(4, "Di", None);
    t.hub.disconnect(3, t.now);
    // Instance 1 has room again too (Bo left); Cy still goes back to its own.
    t.hub.disconnect(2, t.now);
    t.greet(5);
    t.ctl(5, ClientMsg::JoinWorld { profile: profile("Cy"), resume: Some(Resume { player: cy, token: tok }), instance: None, features: 0 });
    assert_eq!(joined(&t.take(5)), Some(cy), "the same player number");
    assert_eq!(t.hub.world_of(cy), Some(2), "back in its instance");
}

/// A version 4 build (0.13) is refused at the hello with the version refusal every version keeps, and its own words
/// (the version 4 text) say it is the older side; a room join still works beside the world.
#[test]
fn an_older_build_is_refused_with_words() {
    let mut t = T::new(cfg(64, 2));
    t.hub.connect(1, t.now);
    t.ctl(1, ClientMsg::Hello { version: 4, build: "ob 0.13.0".into() });
    let m = t.take(1);
    assert_eq!(m, [ServerMsg::Refused(RefuseReason::VersionMismatch { server: PROTOCOL_VERSION })]);
    // The refusal's bytes are the ones version 4 knows (variant 2, reason 0, the version): 0.13 decodes them.
    assert_eq!(ob_net_proto::codec::encode_control(&m[0]).unwrap(), [3, 0, 2, 0, PROTOCOL_VERSION as u8]);
    assert!(t.log.iter().any(|o| *o == Out::Close(1)));
    // A version 4 game reads the refusal with its own version_words(theirs = 5): "This game is older than the server
    // (online version 4 here, 5 there): update Overbright to play with it." (busy.rs checks the words of both sides.)
    // And this build against a version 4 server: the server is the older side.
    let want = format!("The server is older than this game (online version 4 there, {PROTOCOL_VERSION} here)");
    assert!(version_words("the server", 4).starts_with(&want));
    // Rooms still work on a world server.
    t.greet(2);
    t.ctl(2, ClientMsg::Join { room: "r".into(), profile: profile("Ann"), resume: None, features: 0 });
    assert!(t.take(2).iter().any(|m| matches!(m, ServerMsg::Room(_))));
    t.enter(3, "Ann", None);
    // Player 2 (connection 1 was refused and took no number): in the world, not in the room.
    assert_eq!(t.hub.world_of(2), Some(1), "a room's name is not a world's");
    assert_eq!(t.hub.world_of(1), None, "the room player is in no world");
}

/// World instances have their own cap: they never use up the rooms a server may hold (`max_rooms`).
#[test]
fn world_instances_leave_the_room_cap_alone() {
    let mut t = T::new(ServerConfig { max_rooms: 1, ..cfg(1, 3) });
    for (c, n) in [(1, "A"), (2, "B"), (3, "C")] {
        t.enter(c, n, None);
    }
    assert_eq!(t.hub.world_counts(), [(1, 1), (2, 1), (3, 1)]);
    t.greet(4);
    t.ctl(4, ClientMsg::Join { room: "r".into(), profile: profile("D"), resume: None, features: 0 });
    assert!(t.take(4).iter().any(|m| matches!(m, ServerMsg::Room(_))), "the one room still opens");
}

/// A client room name can never reach a world instance (worlds are keyed by a character no room name may hold).
#[test]
fn a_room_join_cannot_reach_a_world() {
    let mut t = T::new(cfg(64, 2));
    t.enter(1, "Ann", None);
    t.greet(2);
    t.ctl(2, ClientMsg::Join { room: "world 1".into(), profile: profile("Bo"), resume: None, features: 0 });
    let r = t.take(2).into_iter().find_map(|m| if let ServerMsg::Room(r) = m { Some(r) } else { None }).unwrap();
    assert_eq!(r.players.len(), 1, "a room of its own");
    assert_eq!(t.hub.world_counts(), [(1, 1)]);
    // The decoder refuses a control character in a room name, so the world's key cannot be sent.
    let bad = ClientMsg::Join { room: "\u{1}world 1".into(), profile: profile("Bo"), resume: None, features: 0 };
    let frame = ob_net_proto::codec::encode_control(&bad).unwrap();
    assert!(ob_net_proto::codec::decode_control::<ClientMsg>(&frame[2..]).is_err());
}

/// The relay limits of #763 hold in the world as in a game room: every message of a world player goes through the
/// same size cap and bandwidth allowance before the world sees it, a world player nothing is heard from is closed by
/// the idle timeout, and world instances are not rooms an address holds (rooms per address, the room cap).
#[test]
fn the_relay_limits_hold_for_world_players_and_world_instances_are_not_held_rooms() {
    use ob_server::MIN_PLAYER_BYTES_PER_SEC;
    let low = MIN_PLAYER_BYTES_PER_SEC;
    let cfg = ServerConfig {
        player_bytes_per_sec: low,
        player_burst_bytes: 2 * low,
        idle_timeout_us: 10_000_000,
        game_rooms: true,
        max_rooms: 1,
        // The key proof has its own tests (tests/trust.rs); these players prove none.
        world_key_wait_us: 0,
        ..cfg(16, 2)
    };
    let mut t = T::new(cfg);
    t.enter(1, "Ann", None);
    t.enter(2, "Bob", None);
    t.enter(3, "Cy", None);
    t.log.clear();
    let pose = |i: u64| {
        DatagramUp::Pose(Pose {
            seq: i as u16,
            sent_us: i as u32,
            // 20 m/s: a speed the pose checks believe.
            position: [i as f32 * 0.02, 0.0, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
            ..Pose::default()
        })
    };
    let big = ClientMsg::Chat { text: "é".repeat(limits::CHAT_CHARS) };
    let start = t.now;
    let (mut flood_closed, mut quiet_closed, mut honest_got) = (None, None, [0usize; 2]);
    // 30 s in 1 ms steps: Ann drives honestly (a pose every 33 ms and pings), Bob floods past his allowance, Cy is silent.
    for ms in 0..30_000u64 {
        t.now = start + ms * MS;
        if ms % 33 == 0 {
            t.hub.datagram(1, pose(ms), t.now);
        }
        if ms % 500 == 0 {
            t.hub.datagram(1, DatagramUp::ClockPing { id: ms as u16, client_us: ms }, t.now);
        }
        if flood_closed.is_none() {
            if ms % 27 == 0 {
                t.hub.datagram(2, pose(ms), t.now);
            }
            if ms % 70 == 0 {
                t.hub.control(2, big.clone(), t.now);
            }
            if ms % 100 == 0 {
                t.hub.datagram(2, DatagramUp::ClockPing { id: ms as u16, client_us: ms }, t.now);
            }
        }
        if ms % 50 == 0 {
            t.hub.tick(t.now);
        }
        for o in t.hub.drain() {
            match o {
                Out::Close(2) if flood_closed.is_none() => flood_closed = Some(ms),
                Out::Close(3) if quiet_closed.is_none() => quiet_closed = Some(ms),
                Out::Datagram(c @ (2 | 3), DatagramDown::Pose { player: 1, .. }) => honest_got[c as usize - 2] += 1,
                o => t.log.push(o),
            }
        }
    }
    assert!(t.take(2).contains(&ServerMsg::Kicked(KickReason::RateLimit)), "the flooder in the world is closed for its rate");
    assert!(flood_closed.is_some_and(|ms| ms > 1_000), "closed after its burst: {flood_closed:?}");
    assert!(t.take(3).contains(&ServerMsg::Kicked(KickReason::Timeout)), "the silent world player is closed");
    assert!(quiet_closed.is_some_and(|ms| (10_000..12_000).contains(&ms)), "after the idle timeout: {quiet_closed:?}");
    assert_eq!(t.hub.traffic(1).expect("Ann stays").bytes_dropped, 0, "the honest driver lost nothing");
    // Ann's poses reached the others (interest management, #770): Bob, near her, every one until he was closed;
    // silent Cy, whose place is not known (no pose), as the farthest: about one a second until the idle timeout.
    let bob_in = flood_closed.unwrap_or(0) / 33;
    assert!(honest_got[0] + 2 >= bob_in as usize, "Bob had Ann's poses: {} of {bob_in}", honest_got[0]);
    assert!((9..=13).contains(&honest_got[1]), "Cy had Ann's poses about once a second: {}", honest_got[1]);
    // A world instance is no room an address holds: with a room cap of one, a game can still be made beside it.
    t.greet(9);
    t.ctl(9, ClientMsg::CreateGame {
        profile: profile("Dee"),
        setup: LobbySetup { name: "g".into(), race: RaceSetup::sprint(7), max_players: 4, access: Access::Open },
        features: !0,
    });
    assert!(t.take(9).iter().any(|m| matches!(m, ServerMsg::GameCreated { .. })), "the world's instance is not counted");
}

/// At the measured size (#793): two instances of 256 take 512 players, the 257th player opens instance 2, the 513th is
/// told the server is full; a pose in instance 2 never reaches instance 1; a seat freed in instance 1 is filled first.
#[test]
fn full_256_player_instances_send_new_players_on() {
    let mut t = T::new(cfg(256, 2));
    for c in 1..=512u64 {
        t.enter(c, &format!("p{c}"), None);
        if c == 257 {
            assert_eq!(t.hub.world_of(c as u32), Some(2), "the 257th player opens instance 2");
            let mine = updates(&t.take(257));
            assert_eq!((mine[0].instance, mine[0].count, mine[0].capacity), (2, 1, 256));
        }
        t.log.clear();
    }
    assert_eq!(t.hub.world_counts(), [(1, 256), (2, 256)]);
    t.enter(513, "late", None);
    assert_eq!(t.take(513).last(), Some(&ServerMsg::Refused(RefuseReason::ServerFull)));
    t.log.clear();
    let pose = Pose { orientation: [0.0, 0.0, 0.0, 1.0], ..Pose::default() };
    t.hub.datagram(300, DatagramUp::Pose(pose), t.now);
    t.log.extend(t.hub.drain());
    assert!(
        t.log.iter().all(|o| !matches!(o, Out::Datagram(c, _) if *c <= 256)),
        "instance 2's poses stay in instance 2"
    );
    t.hub.disconnect(17, t.now);
    t.enter(514, "next", None);
    let id = joined(&t.take(514)).expect("joined");
    assert_eq!(t.hub.world_of(id), Some(1), "the seat freed in instance 1 is filled first");
}

/// The server's player cap counts world players too (#793): an operator who did not give `--max-players` gets room
/// for every world seat on top of the rooms' default, so instances fill; one who gave a smaller cap keeps it and is
/// told the last instances cannot fill.
#[test]
fn the_player_cap_fits_the_world() {
    let mut c = ServerConfig { world: true, world_capacity: 256, world_instances: 4, ..ServerConfig::default() };
    assert_eq!(c.world_seats(), 1024);
    assert_eq!(c.fit_world_players(false), None);
    assert_eq!(c.max_players, 64 + 1024);
    let mut given = ServerConfig { max_players: 300, ..c.clone() };
    let warn = given.fit_world_players(true).expect("a cap below the world's seats is reported");
    assert!(warn.contains("300") && warn.contains("1024"), "{warn}");
    assert_eq!(given.max_players, 300, "the operator's cap is kept");
    c.max_players = 2000;
    assert_eq!(c.fit_world_players(true), None);
    // No world: nothing changes.
    let mut rooms = ServerConfig::default();
    assert_eq!(rooms.fit_world_players(false), None);
    assert_eq!(rooms.max_players, ServerConfig::default().max_players);
    // The default world (4 instances of 64) with the default cap: a full instance 1 sends player 65 to instance 2.
    let mut d = ServerConfig { world: true, ..ServerConfig::default() };
    d.fit_world_players(false);
    let mut t = T::new(d);
    for c in 1..=65u64 {
        t.enter(c, &format!("p{c}"), None);
        t.log.clear();
    }
    assert_eq!(t.hub.world_counts(), [(1, 64), (2, 1)]);
}
