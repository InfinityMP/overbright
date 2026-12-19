//! Relay and limits for lobby rooms on a server (#763) on the Hub with a fake clock. Every message of a game room goes
//! through the server: the lobby's room states and chat to everybody in it, each racer's poses to every other racer.
//! The operator's limits each have a test here: rooms per address and in all, players per room, bandwidth per player,
//! the idle timeout and the message size. A race through the server comes out the same at 30, 60, 120 and 200 frames
//! per second, and no message of a game room carries game data.

use ob_net_proto::limits::{CHAT_CHARS, MAX_REACH_ADDRS, NAME_CHARS, TEXT_CHARS};
use ob_net_proto::*;
use ob_server::{
    Hub, MIN_MESSAGE_CAP, MIN_PLAYER_BYTES_PER_SEC, Out, ServerConfig, TrackRules, TrackTable, Traffic, mode_bit,
};
use std::collections::HashMap;
use std::net::IpAddr;

const MS: u64 = 1000;
const S: u64 = 1_000_000;

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0xFF0000 }
}

fn tracks() -> TrackTable {
    TrackTable(
        [(4021, TrackRules { length_m: 3000, reversible: true, modes: mode_bit(RaceMode::Circuit) })]
            .into_iter()
            .collect(),
    )
}

fn cfg() -> ServerConfig {
    ServerConfig {
        game_rooms: true,
        tracks: Some(tracks()),
        max_rooms: 64,
        max_players: 256,
        ..ServerConfig::default()
    }
}

fn setup(max_players: u8) -> LobbySetup {
    LobbySetup {
        name: "Relay test".into(),
        race: RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 2, options: 0 },
        max_players,
        access: Access::Code,
    }
}

/// A pose as a game sends it: every field filled (an f32 is always four bytes on the wire; the counters are large, so
/// their variable-length numbers are at their longest).
fn pose(seq: u16, sent_us: u32, x: f32) -> Pose {
    Pose {
        seq,
        sent_us,
        epoch: 1,
        activity: Activity::Racing,
        position: [x, -12.5, 3071.25],
        velocity: [90.0, 0.5, -0.25],
        orientation: [0.1, 0.7, 0.1, 0.7],
        spin: [0.01, 0.2, 0.01],
        steer: -0.3,
        throttle: 1.0,
        brake: 0.0,
        rpm: 7123.0,
        speed: 90.0,
        gear: 4,
        ..Pose::default()
    }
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
        self.log.extend(self.hub.drain());
    }
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += MS;
        self.hub.control(c, m, self.now);
        self.log.extend(self.hub.drain());
    }
    fn greet(&mut self, c: u64, ip: &str) {
        self.hub.connect(c, self.now);
        self.hub.peer(c, ip.parse::<IpAddr>().unwrap());
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        self.take(c);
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
    fn closed(&self, c: u64) -> bool {
        self.log.iter().any(|o| *o == Out::Close(c))
    }
    /// Connection `c` from `ip` creates a code game; its code.
    fn create(&mut self, c: u64, ip: &str, name: &str, max: u8) -> u64 {
        self.greet(c, ip);
        self.ctl(
            c,
            ClientMsg::CreateGame { profile: profile(name), setup: setup(max), features: features::THIS_BUILD },
        );
        let got = self.take(c);
        got.iter()
            .find_map(|m| if let ServerMsg::GameCreated { code, .. } = m { Some(*code) } else { None })
            .unwrap_or_else(|| panic!("no game made: {got:?}"))
    }
    fn join_code(&mut self, c: u64, ip: &str, code: u64, name: &str) -> Vec<ServerMsg> {
        self.greet(c, ip);
        self.ctl(
            c,
            ClientMsg::JoinGame {
                target: GameTarget::Code { code },
                profile: profile(name),
                features: features::THIS_BUILD,
            },
        );
        self.take(c)
    }
    fn legacy_join(&mut self, c: u64, ip: &str, room: &str, name: &str) -> Vec<ServerMsg> {
        self.greet(c, ip);
        self.ctl(
            c,
            ClientMsg::Join { room: room.into(), profile: profile(name), resume: None, features: features::THIS_BUILD },
        );
        self.take(c)
    }
    fn traffic(&self, c: u64) -> Traffic {
        self.hub.traffic(c).expect("a connection the server holds")
    }
}

fn joined(m: &[ServerMsg]) -> bool {
    m.iter().any(|m| matches!(m, ServerMsg::Joined { .. }))
}

/// A game room of `n` players from different addresses (connections 1..=n; 1 is the host).
fn room_of(t: &mut T, n: u64) {
    let code = t.create(1, "198.51.100.1", "p1", n as u8);
    for c in 2..=n {
        let got = t.join_code(c, &format!("203.0.113.{c}"), code, &format!("p{c}"));
        assert!(joined(&got), "{got:?}");
    }
    t.log.clear();
}

// ---- rooms per address and in all ------------------------------------------------------------------------------------

#[test]
fn rooms_per_address_count_games_and_named_rooms_together_and_a_closed_room_frees_its_place() {
    let mut t = T::new(cfg());
    let per = t.hub.config().game_limits.per_addr;
    assert_eq!(per, 2);
    // One game and one named room from one address: its two rooms.
    t.create(1, "198.51.100.1", "a", 4);
    assert!(joined(&t.legacy_join(2, "198.51.100.1", "named", "b")));
    // A third room from it is refused, as a game and as a named room.
    t.greet(3, "198.51.100.1");
    t.ctl(3, ClientMsg::CreateGame { profile: profile("c"), setup: setup(4), features: !0 });
    assert_eq!(t.take(3), vec![ServerMsg::GameRefused(GameRefusal::TooManyGames)]);
    let got = t.legacy_join(4, "198.51.100.1", "another", "d");
    assert!(matches!(got.as_slice(), [ServerMsg::Refused(RefuseReason::Other(_))]), "{got:?}");
    assert!(t.closed(4));
    // Joining a room that is open is no new room: the same address still gets in.
    assert!(joined(&t.legacy_join(5, "198.51.100.1", "named", "e")));
    // IPv6 counts by its /64: another address in the same /64 is the same source.
    let mut t6 = T::new(cfg());
    t6.create(1, "2001:db8:1:2::1", "a", 4);
    t6.create(2, "2001:db8:1:2::2", "b", 4);
    t6.greet(3, "2001:db8:1:2:ffff::3");
    t6.ctl(3, ClientMsg::CreateGame { profile: profile("c"), setup: setup(4), features: !0 });
    assert_eq!(t6.take(3), vec![ServerMsg::GameRefused(GameRefusal::TooManyGames)]);
    // Another address is not held by it.
    t.create(6, "198.51.100.2", "f", 4);
    // The named room closes when its last player leaves: the address may open one again.
    t.ctl(2, ClientMsg::Leave);
    t.ctl(5, ClientMsg::Leave);
    assert!(joined(&t.legacy_join(7, "198.51.100.1", "again", "g")));
    // The operator's number.
    let mut t =
        T::new(ServerConfig { game_limits: ob_server::GameLimits { per_addr: 1, ..Default::default() }, ..cfg() });
    t.create(1, "198.51.100.1", "a", 4);
    let got = t.legacy_join(2, "198.51.100.1", "named", "b");
    assert!(!joined(&got), "{got:?}");
}

#[test]
fn a_server_without_game_rooms_keeps_its_rooms_as_before() {
    // A game that hosts (no game rooms): rooms are not counted per address, only the server's room cap holds.
    let mut t = T::new(ServerConfig { max_rooms: 3, ..ServerConfig::default() });
    for (c, room) in [(1, "a"), (2, "b"), (3, "c")] {
        assert!(joined(&t.legacy_join(c, "198.51.100.1", room, &format!("p{c}"))));
    }
    assert_eq!(t.legacy_join(4, "198.51.100.1", "d", "p4"), vec![ServerMsg::Refused(RefuseReason::ServerFull)]);
}

#[test]
fn rooms_in_all_are_capped_for_games_and_named_rooms() {
    let mut t = T::new(ServerConfig { max_rooms: 3, ..cfg() });
    t.create(1, "10.0.0.1", "a", 4);
    t.create(2, "10.0.0.2", "b", 4);
    assert!(joined(&t.legacy_join(3, "10.0.0.3", "named", "c")));
    t.greet(4, "10.0.0.4");
    t.ctl(4, ClientMsg::CreateGame { profile: profile("d"), setup: setup(4), features: !0 });
    assert_eq!(t.take(4), vec![ServerMsg::GameRefused(GameRefusal::TooManyGames)]);
    assert_eq!(t.legacy_join(5, "10.0.0.5", "other", "e"), vec![ServerMsg::Refused(RefuseReason::ServerFull)]);
    assert_eq!(t.hub.room_count(), 3);
}

// ---- players per room -------------------------------------------------------------------------------------------------

#[test]
fn players_per_room_hold_by_the_servers_capacity_and_by_the_games_own_size() {
    // The game's size: four.
    let mut t = T::new(cfg());
    let code = t.create(1, "10.0.0.1", "p1", 4);
    for c in 2..=4u64 {
        assert!(joined(&t.join_code(c, &format!("10.0.1.{c}"), code, &format!("p{c}"))));
    }
    assert_eq!(t.join_code(5, "10.0.1.5", code, "p5"), vec![ServerMsg::Refused(RefuseReason::RoomFull)]);
    // The server's capacity below the game's size: the operator's number wins.
    let mut t = T::new(ServerConfig { room_capacity: 3, ..cfg() });
    let code = t.create(1, "10.0.0.1", "p1", 8);
    for c in 2..=3u64 {
        assert!(joined(&t.join_code(c, &format!("10.0.1.{c}"), code, &format!("p{c}"))));
    }
    assert_eq!(t.join_code(4, "10.0.1.4", code, "p4"), vec![ServerMsg::Refused(RefuseReason::RoomFull)]);
    // And never past eight (a race grid's slots), however large the operator's number.
    let mut t = T::new(ServerConfig { room_capacity: 64, ..cfg() });
    let code = t.create(1, "10.0.0.1", "p1", 8);
    for c in 2..=8u64 {
        assert!(joined(&t.join_code(c, &format!("10.0.1.{c}"), code, &format!("p{c}"))));
    }
    assert_eq!(t.join_code(9, "10.0.1.9", code, "p9"), vec![ServerMsg::Refused(RefuseReason::RoomFull)]);
}

// ---- the relay itself ----------------------------------------------------------------------------------------------

#[test]
fn lobby_messages_and_poses_reach_every_player_through_the_server() {
    let mut t = T::new(cfg());
    room_of(&mut t, 4);
    // A lobby message: everybody gets the room state.
    t.ctl(3, ClientMsg::SetReady(true));
    for c in 1..=4 {
        let got = t.take(c);
        assert!(
            got.iter()
                .any(|m| matches!(m, ServerMsg::Room(r) if r.players.iter().any(|p| p.state == LobbyState::Ready))),
            "player {c}: {got:?}"
        );
    }
    // (Chat lines go the same way once the sender proved its key: tests/chat.rs.)
    // A pose of player 4 reaches the three others, and nobody else.
    t.log.clear();
    t.now += MS;
    t.hub.datagram(4, DatagramUp::Pose(pose(1, 10, 5.0)), t.now);
    let to: Vec<u64> = t
        .hub
        .drain()
        .into_iter()
        .filter_map(|o| if let Out::Datagram(c, DatagramDown::Pose { .. }) = o { Some(c) } else { None })
        .collect();
    assert_eq!(to.len(), 3);
    assert!(!to.contains(&4));
}

// ---- bandwidth per player -------------------------------------------------------------------------------------------

/// The client's pose pacing (`ob_net::Client::send_pose`): at most one pose every 0.95 / pose_hz seconds, whatever the
/// frame rate.
fn paced(frame_us: u64, pose_hz: u8, dur: u64) -> Vec<u64> {
    let gap = 950_000 / u64::from(pose_hz);
    let mut out = Vec::new();
    let mut last: Option<u64> = None;
    let mut ts = 0;
    while ts < dur {
        if last.is_none_or(|l| ts - l >= gap) {
            out.push(ts);
            last = Some(ts);
        }
        ts += frame_us;
    }
    out
}

/// A race in a game room of `n` players: created, joined by code, readied, started; the go time. `cfg` is the
/// server's.
fn race_room(cfg: ServerConfig, n: u64) -> (T, u64) {
    let mut t = T::new(cfg);
    room_of(&mut t, n);
    for c in 2..=n {
        t.ctl(c, ClientMsg::SetReady(true));
    }
    t.ctl(1, ClientMsg::Start);
    t.advance(6 * S);
    for c in 1..=n {
        t.ctl(c, ClientMsg::RaceReady);
    }
    let go = t
        .take(1)
        .iter()
        .find_map(|m| if let ServerMsg::Race(RaceEvent::Countdown { go_at_us }) = m { Some(*go_at_us) } else { None })
        .expect("countdown");
    (t, go)
}

/// What a race through the server gave: the results and, per receiver, each sender's poses in arrival order.
struct Run {
    results: Vec<ResultEntry>,
    got: HashMap<(u64, u32), Vec<u16>>,
    sent: HashMap<u64, usize>,
    traffic: Vec<Traffic>,
}

/// `n` racers drive for `dur` at `frame_us` per frame, each pacing its poses as the client does, pinging twice a
/// second, and chatting and toggling its lobby activity now and then; then they report their times.
fn race_through(cfg: ServerConfig, n: u64, frame_us: u64, dur: u64) -> Run {
    let (mut t, go) = race_room(cfg, n);
    let hz = t.hub.config().pose_hz;
    let mut events: Vec<(u64, u64, DatagramUp)> = Vec::new();
    let mut sent = HashMap::new();
    for c in 1..=n {
        // Each game's frames start at its own phase.
        let phase = c * 1_700 % frame_us;
        let times = paced(frame_us, hz, dur);
        sent.insert(c, times.len());
        for (i, ts) in times.into_iter().enumerate() {
            // 90 m/s: in 40 s more than half of the two 3000 m laps, so the server's progress check believes the finish.
            let x = 90.0 * (ts as f32 / 1e6) + 10.0 * c as f32;
            events.push((go + phase + ts, c, DatagramUp::Pose(pose(i as u16, (ts / 1000) as u32, x))));
        }
        for k in 0..dur / 500_000 {
            events.push((
                go + phase + k * 500_000 + 250,
                c,
                DatagramUp::ClockPing { id: k as u16, client_us: k * 500_000 },
            ));
        }
    }
    events.sort_by_key(|e| (e.0, e.1));
    let mut got: HashMap<(u64, u32), Vec<u16>> = HashMap::new();
    let mut next_ctl = go + 3 * S;
    for (at, c, d) in events {
        t.now = t.now.max(at);
        t.hub.tick(t.now);
        t.hub.datagram(c, d, t.now);
        if t.now >= next_ctl {
            // A chat line now and then, from a player in turn (refused without a chat key; its bytes count all the same).
            let who = (next_ctl / S) % n + 1;
            t.hub.control(who, ClientMsg::Chat { text: "nice line".into() }, t.now);
            next_ctl += 3 * S;
        }
        for o in t.hub.drain() {
            if let Out::Datagram(to, DatagramDown::Pose { player, pose }) = o {
                got.entry((to, player)).or_default().push(pose.seq);
            } else {
                t.log.push(o);
            }
        }
    }
    t.log.clear();
    for c in 1..=n {
        t.ctl(c, ClientMsg::FinishReport(RaceValue::Time((dur / 1000) as u32 - 1000 + c as u32 * 250)));
    }
    t.advance(MS);
    let results = t
        .take(1)
        .iter()
        .find_map(|m| {
            if let ServerMsg::Race(RaceEvent::Results { entries, .. }) = m { Some(entries.clone()) } else { None }
        })
        .expect("results");
    let traffic = (1..=n).map(|c| t.traffic(c)).collect();
    Run { results, got, sent, traffic }
}

/// The race at 30, 60, 120 and 200 fps through the server: every pose of every racer reaches every other racer in the
/// order it was sent, nothing is dropped for the bandwidth allowance (also at the lowest allowance the operator may
/// set), and the results are the same.
#[test]
fn a_race_through_the_server_is_the_same_at_30_60_120_and_200_fps() {
    let mut first: Option<Vec<ResultEntry>> = None;
    for allowance in [None, Some(MIN_PLAYER_BYTES_PER_SEC)] {
        for frame_us in [33_333u64, 16_667, 8_333, 5_000] {
            let mut c = cfg();
            if let Some(b) = allowance {
                c.player_bytes_per_sec = b;
                c.player_burst_bytes = b * 2;
            }
            let run = race_through(c, 8, frame_us, 40 * S);
            let what = format!("{frame_us} us a frame, allowance {allowance:?}");
            for (k, tr) in run.traffic.iter().enumerate() {
                assert_eq!((tr.bytes_dropped, tr.oversize), (0, 0), "{what}: player {}: {tr:?}", k + 1);
            }
            for to in 1..=8u64 {
                for from in 1..=8u64 {
                    if to == from {
                        continue;
                    }
                    let seqs = run.got.get(&(to, from as u32)).cloned().unwrap_or_default();
                    assert_eq!(seqs.len(), run.sent[&from], "{what}: {from} to {to}");
                    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{what}: in order");
                }
            }
            // About 30 poses a second at every frame rate (200 fps paces to 28.6).
            let per_s = run.sent[&1] as f64 / 40.0;
            assert!((28.0..=30.5).contains(&per_s), "{what}: {per_s} poses a second");
            let res: Vec<(u32, FinishStatus)> = run.results.iter().map(|e| (e.player, e.status)).collect();
            assert!(run.results.iter().all(|e| e.status == FinishStatus::Finished && !e.flagged), "{what}: {res:?}");
            match &first {
                None => first = Some(run.results),
                Some(f) => assert_eq!(&run.results, f, "{what}: the results differ"),
            }
        }
    }
}

/// An honest game's traffic: at its peak (poses at the server's rate, two pings a second, chat and lobby messages at
/// their own allowances) under three quarters of the lowest allowance an operator may set, and a third of the default.
#[test]
fn an_honest_game_stays_well_under_the_lowest_allowance() {
    let run = race_through(cfg(), 8, 5_000, 40 * S);
    for tr in &run.traffic {
        // The race's own 40 s (the lobby before it sent next to nothing).
        let per_s = tr.bytes_in as f64 / 40.0;
        assert!(per_s < f64::from(MIN_PLAYER_BYTES_PER_SEC) * 0.75, "{per_s} B/s ({tr:?})");
        assert!(per_s * 3.0 < f64::from(ServerConfig::default().player_bytes_per_sec), "{per_s} B/s ({tr:?})");
    }
}

/// The longest message of each kind a client can send, with text at its character limit (two-byte characters; the
/// hello's build text takes any, so four-byte ones).
fn longest_client_messages() -> Vec<ClientMsg> {
    let text = |n: usize| "é".repeat(n);
    let addr: std::net::SocketAddr = "[2001:db8:ffff:ffff:ffff:ffff:ffff:ffff]:65535".parse().unwrap();
    let prof = Profile { name: text(NAME_CHARS), car: u16::MAX as _, color: u32::MAX };
    let lobby = LobbySetup {
        name: text(limits::GAME_NAME_CHARS),
        race: RaceSetup {
            mode: RaceMode::Circuit,
            track: u32::MAX,
            laps: limits::LOBBY_MAX_LAPS,
            options: u32::MAX as _,
        },
        max_players: 8,
        access: Access::Code,
    };
    vec![
        ClientMsg::Hello { version: u16::MAX, build: "𝄞".repeat(TEXT_CHARS) },
        ClientMsg::Join {
            room: text(limits::ROOM_CHARS),
            profile: prof.clone(),
            resume: Some(Resume { player: u32::MAX, token: [0xFF; 16] }),
            features: u32::MAX,
        },
        ClientMsg::Chat { text: text(CHAT_CHARS) },
        ClientMsg::Reach(Reach { kind: ReachKind::Public, addrs: vec![addr; MAX_REACH_ADDRS] }),
        ClientMsg::CreateGame { profile: prof.clone(), setup: lobby.clone(), features: u32::MAX },
        ClientMsg::StageSetup(lobby),
        ClientMsg::LetRejoin { name: text(NAME_CHARS) },
        ClientMsg::ChatKey(KeyProof { key: [0xFF; 32], sig_r: [0xFF; 32], sig_s: [0xFF; 32] }),
    ]
}

#[test]
fn the_longest_message_a_game_sends_fits_the_lowest_size_cap() {
    for m in longest_client_messages() {
        let len = codec::encode_control(&m).unwrap().len() - 2;
        assert!(len * 2 <= MIN_MESSAGE_CAP, "{len} bytes: {m:?}");
    }
    let d = codec::encode_datagram(&DatagramUp::Pose(pose(u16::MAX, u32::MAX, 1.0))).unwrap();
    assert!(d.len() * 4 <= MAX_DATAGRAM, "a pose is {} bytes", d.len());
}

/// A client sending everything the per-message limits let through (the longest chat lines just under the control
/// rate, poses and pings at their caps) on a server with the lowest allowance: its excess is dropped, then it is closed
/// for the rate; the honest racers in its room keep getting each other's poses.
#[test]
fn a_player_over_its_bandwidth_is_dropped_then_closed_and_the_others_keep_racing() {
    let low = MIN_PLAYER_BYTES_PER_SEC;
    let (mut t, go) = race_room(ServerConfig { player_bytes_per_sec: low, player_burst_bytes: 2 * low, ..cfg() }, 3);
    t.now = go;
    t.log.clear();
    let big = ClientMsg::Chat { text: "é".repeat(CHAT_CHARS) };
    // Measured on the encoded message: what the flooder gets past the message limits a second.
    let big_len = codec::encode_control(&big).unwrap().len() - 2;
    let pose_len = codec::encode_datagram(&DatagramUp::Pose(pose(1, 1, 1.0))).unwrap().len();
    let flood_per_s = 14 * big_len + 37 * pose_len + 10 * 12;
    let honest = |i: u64| DatagramUp::Pose(pose(i as u16, i as u32, i as f32));
    let mut relayed_honest = 0usize;
    let mut kicked_at = None;
    // 1 ms steps for 60 s: the flooder sends whenever its message limits let it; players 1 and 2 race honestly.
    for ms in 0..60_000u64 {
        t.now = go + ms * MS;
        if ms % 33 == 0 {
            let i = ms / 33;
            t.hub.datagram(1, honest(i), t.now);
            t.hub.datagram(2, honest(i), t.now);
        }
        if kicked_at.is_none() {
            if ms % 70 == 0 {
                t.hub.control(3, big.clone(), t.now);
            }
            if ms % 27 == 0 {
                t.hub.datagram(3, DatagramUp::Pose(pose(ms as u16, ms as u32, 1.0)), t.now);
            }
            if ms % 100 == 0 {
                t.hub.datagram(3, DatagramUp::ClockPing { id: ms as u16, client_us: ms }, t.now);
            }
        }
        if ms % 50 == 0 {
            t.hub.tick(t.now);
        }
        for o in t.hub.drain() {
            match o {
                Out::Datagram(to @ (1 | 2), DatagramDown::Pose { player: p @ (1 | 2), .. }) if u64::from(p) != to => {
                    relayed_honest += 1
                }
                Out::Close(3) if kicked_at.is_none() => kicked_at = Some(ms),
                o => t.log.push(o),
            }
        }
    }
    assert!(flood_per_s as u32 > low * 3 / 2, "the flood ({flood_per_s} B/s) must be well past the allowance");
    let kicked_at = kicked_at.expect("the flooder is closed");
    assert!(t.take(3).contains(&ServerMsg::Kicked(KickReason::RateLimit)));
    // The burst (8 KiB) and the allowance first, then 60 dropped messages: within a minute.
    assert!(kicked_at > 1_000 && kicked_at < 60_000, "closed after {kicked_at} ms");
    // The honest racers lost nothing: each got every pose of the other (60 s at one per 33 ms, both ways).
    assert_eq!(relayed_honest, 2 * (60_000usize).div_ceil(33));
    assert_eq!(t.traffic(1).bytes_dropped, 0);
    assert_eq!(t.traffic(2).bytes_dropped, 0);
}

#[test]
fn the_allowance_is_the_operators_number() {
    // 9000 B/s with a burst of 9000, and a pose rate that lets 300 poses a second through (about 24 kB/s): the
    // allowance is what holds them.
    let cfg = ServerConfig {
        player_bytes_per_sec: 9000,
        player_burst_bytes: 9000,
        max_overflow: 100_000,
        pose_hz: 255,
        ..cfg()
    };
    let mut t = T::new(cfg);
    room_of(&mut t, 2);
    let start = t.now;
    let p = DatagramUp::Pose(pose(1, 1, 1.0));
    let len = codec::encode_datagram(&p).unwrap().len() as f64;
    let mut relayed = 0usize;
    // 10 s of a pose every 3.3 ms.
    for k in 0..3000u64 {
        t.hub.datagram(2, p.clone(), start + k * 3_333);
        relayed += t.hub.drain().iter().filter(|o| matches!(o, Out::Datagram(1, DatagramDown::Pose { .. }))).count();
    }
    let passed = relayed as f64 * len;
    // The burst plus 10 s at 9000 B/s, and not much less.
    assert!(passed <= 9000.0 + 10.0 * 9000.0 + len, "{passed} bytes passed");
    assert!(passed >= 10.0 * 9000.0 - len, "{passed} bytes passed");
    assert!(t.traffic(2).bytes_dropped > 0);
}

// ---- message size -----------------------------------------------------------------------------------------------------

#[test]
fn a_message_over_the_operators_size_cap_is_a_strike_and_enough_close_the_connection() {
    let mut t = T::new(ServerConfig { max_message: MIN_MESSAGE_CAP, ..cfg() });
    room_of(&mut t, 2);
    // Under the cap: taken. Over it (a frame the protocol's own 4096 would take): refused, a strike.
    t.now += MS;
    t.hub.control_sized(2, ClientMsg::SetReady(true), MIN_MESSAGE_CAP, t.now);
    assert_eq!(t.traffic(2).oversize, 0);
    for k in 1..=7u32 {
        t.now += MS;
        t.hub.control_sized(2, ClientMsg::SetReady(false), MIN_MESSAGE_CAP + 1, t.now);
        assert_eq!(t.traffic(2).oversize, k);
    }
    t.log.extend(t.hub.drain());
    assert!(!t.closed(2), "seven strikes: still in");
    t.now += MS;
    t.hub.control_sized(2, ClientMsg::SetReady(false), 4096, t.now);
    t.log.extend(t.hub.drain());
    assert!(t.closed(2), "the eighth strike closes it");
    assert!(t.take(2).contains(&ServerMsg::Kicked(KickReason::Malformed)));
    // A datagram longer than the protocol's cap is never taken, whatever the operator's number.
    let mut t = T::new(cfg());
    room_of(&mut t, 2);
    t.now += MS;
    t.hub.datagram_sized(2, DatagramUp::Pose(pose(1, 1, 1.0)), MAX_DATAGRAM + 1, t.now);
    assert!(!t.hub.drain().iter().any(|o| matches!(o, Out::Datagram(_, DatagramDown::Pose { .. }))));
    assert_eq!(t.traffic(2).oversize, 1);
}

// ---- idle timeout -----------------------------------------------------------------------------------------------------

#[test]
fn a_silent_player_is_closed_after_the_idle_timeout_and_a_pinging_one_stays() {
    let mut t = T::new(ServerConfig { idle_timeout_us: 60 * S, ..cfg() });
    room_of(&mut t, 3);
    // Player 2 pings twice a second like every game; player 3 is silent; player 1 only sends a lobby message now and
    // then (every 50 s).
    for half in 1..=200u64 {
        t.now += 500 * MS;
        t.hub.datagram(2, DatagramUp::ClockPing { id: half as u16, client_us: half }, t.now);
        if half % 100 == 0 {
            t.hub.control(1, ClientMsg::SetActivity(Activity::FreeRoam), t.now);
        }
        t.hub.tick(t.now);
        t.log.extend(t.hub.drain());
        if half == 120 {
            assert!(!t.closed(3), "not before 60 s");
        }
        if half == 122 {
            assert!(t.closed(3), "60 s without a word");
        }
    }
    assert!(t.take(3).contains(&ServerMsg::Kicked(KickReason::Timeout)));
    assert!(!t.closed(2) && !t.closed(1));
    assert_eq!(t.hub.player_count(), 2);
    // The silent player's slot is held for its resume like any dropped one.
    // A game that hosts (the default) keeps its players however quiet.
    let mut t = T::new(cfg());
    assert_eq!(t.hub.config().idle_timeout_us, 0);
    room_of(&mut t, 2);
    t.advance(3600 * S);
    assert!(!t.closed(2));
}

// ---- no game data --------------------------------------------------------------------------------------------------

/// 32-byte windows of `file`, taken every `step` bytes.
fn windows(file: &[u8], step: usize) -> Vec<Vec<u8>> {
    (0..file.len().saturating_sub(32)).step_by(step).map(|i| file[i..i + 32].to_vec()).collect()
}

/// The no-game-data check for game rooms: a whole game room on a server prepared from the operator's copy (created,
/// joined by code, chat, the lobby, a race with poses at 60 fps, the results), every byte the server sends, held
/// against windows of the game's own files. Needs `NFSU2_ROOT`.
#[test]
fn no_message_of_a_game_room_carries_game_data() {
    let Some(root) = std::env::var_os("NFSU2_ROOT").map(std::path::PathBuf::from) else {
        eprintln!("skipped: needs NFSU2_ROOT (the operator's own copy of the game)");
        return;
    };
    let data = ob_server::operator::read_copy(&root).expect("the copy reads");
    let table = ob_server::operator::track_table(&data);
    let mut samples = Vec::new();
    for rel in ["GLOBAL/GLOBALB.BUN", "GLOBAL/GlobalB.lzc", "TRACKS/L4RA.BUN"] {
        let bytes = std::fs::read(ob_core::game_fs::path(&root, rel)).expect("a game file");
        samples.extend(windows(&bytes, 4096));
    }
    assert!(samples.len() > 1000);
    let circuit = mode_bit(RaceMode::Circuit);
    let (&number, _) = table.0.iter().find(|(_, r)| r.length_m >= 1000 && r.modes & circuit != 0).expect("a track");
    // The game room's own race on that track: the test track number is swapped for it.
    let mut c = ServerConfig { tracks: Some(table), ..cfg() };
    c.game_rooms = true;
    let mut t = T::new(c);
    t.greet(1, "10.0.0.1");
    let lobby = LobbySetup { race: RaceSetup { track: number, ..setup(3).race }, ..setup(3) };
    t.ctl(1, ClientMsg::CreateGame { profile: profile("ann"), setup: lobby, features: features::THIS_BUILD });
    let code = t
        .log
        .iter()
        .find_map(|o| if let Out::Control(1, ServerMsg::GameCreated { code, .. }) = o { Some(*code) } else { None })
        .expect("a game");
    for (c, n) in [(2, "bob"), (3, "cat")] {
        t.greet(c, &format!("10.0.0.{c}"));
        t.ctl(
            c,
            ClientMsg::JoinGame {
                target: GameTarget::Code { code },
                profile: profile(n),
                features: features::THIS_BUILD,
            },
        );
        t.ctl(c, ClientMsg::SetReady(true));
    }
    t.ctl(2, ClientMsg::Chat { text: "good luck".into() });
    t.ctl(1, ClientMsg::ListGames { from: 0 });
    t.ctl(1, ClientMsg::Start);
    t.advance(6 * S);
    for c in 1..=3 {
        t.ctl(c, ClientMsg::RaceReady);
    }
    let go = t
        .log
        .iter()
        .find_map(|o| {
            if let Out::Control(1, ServerMsg::Race(RaceEvent::Countdown { go_at_us })) = o {
                Some(*go_at_us)
            } else {
                None
            }
        })
        .expect("countdown");
    for f in 0..60 * 60u64 {
        t.now = go + f * 16_667;
        for c in 1..=3u64 {
            if f % 2 == c % 2 {
                t.hub.datagram(c, DatagramUp::Pose(pose(f as u16, f as u32, f as f32)), t.now);
            }
        }
        t.hub.tick(t.now);
        t.log.extend(t.hub.drain());
    }
    t.advance(300 * S);
    for c in 1..=3u64 {
        t.ctl(c, ClientMsg::FinishReport(RaceValue::Time(290_000 + c as u32 * 1000)));
    }
    t.advance(20 * S);
    let mut wire: Vec<u8> = Vec::new();
    for o in &t.log {
        match o {
            Out::Control(_, m) => wire.extend(codec::encode_control(m).unwrap()),
            Out::Datagram(_, d) => wire.extend(codec::encode_datagram(d).unwrap()),
            Out::Close(_) => {}
        }
    }
    assert!(
        t.log.iter().any(|o| matches!(o, Out::Control(_, ServerMsg::Race(RaceEvent::Results { .. })))),
        "the race ran"
    );
    assert!(wire.len() > 100_000, "{} bytes of messages", wire.len());
    for s in &samples {
        assert!(!wire.windows(32).any(|w| w == s.as_slice()), "a message carries 32 bytes of a game file");
    }
}
