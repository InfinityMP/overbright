//! Game rooms on a server (protocol version 5, #762) on the Hub with a fake clock: creating a game and its code, the
//! code resolved by the server, the list, code guessing (the per-address lockout and the server's miss allowance), a
//! flood of creations, and the code's end when the room closes. The malformed messages never get past the decoder
//! (`ob-net-proto`'s `tests/fuzz.rs`).

use ob_net_proto::game_code::GameCode;
use ob_net_proto::limits::{MAX_GAME_CODE, MAX_LISTED_GAMES};
use ob_net_proto::*;
use ob_server::{GameLimits, Hub, Out, ServerConfig, TrackRules, TrackTable, mode_bit};
use std::net::IpAddr;

const MS: u64 = 1000;
const S: u64 = 1_000_000;

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0xFF0000 }
}

fn cfg() -> ServerConfig {
    let tracks = TrackTable(
        [(4021, TrackRules { length_m: 3000, reversible: true, modes: mode_bit(RaceMode::Circuit) })]
            .into_iter()
            .collect(),
    );
    ServerConfig { game_rooms: true, tracks: Some(tracks), max_rooms: 64, max_players: 256, ..ServerConfig::default() }
}

fn setup(access: Access) -> LobbySetup {
    LobbySetup {
        name: "Jo's game".into(),
        race: RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 3, options: 0 },
        max_players: 4,
        access,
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
    /// A greeted connection from `ip`.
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
    fn refusals(&mut self, c: u64) -> Vec<GameRefusal> {
        self.take(c)
            .into_iter()
            .filter_map(|m| if let ServerMsg::GameRefused(r) = m { Some(r) } else { None })
            .collect()
    }
    /// Connection `c` from `ip` creates a game; its number and code.
    fn create(&mut self, c: u64, ip: &str, name: &str, access: Access) -> (u32, u64) {
        self.greet(c, ip);
        self.ctl(
            c,
            ClientMsg::CreateGame { profile: profile(name), setup: setup(access), features: features::THIS_BUILD },
        );
        let got = self.take(c);
        got.iter()
            .find_map(|m| if let ServerMsg::GameCreated { game, code } = m { Some((*game, *code)) } else { None })
            .unwrap_or_else(|| panic!("no game made: {got:?}"))
    }
    fn join_code(&mut self, c: u64, code: u64, name: &str) -> Vec<ServerMsg> {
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
    fn list(&mut self, c: u64, from: u32) -> (Vec<GameEntry>, bool) {
        self.ctl(c, ClientMsg::ListGames { from });
        let got = self.take(c);
        got.into_iter()
            .find_map(|m| if let ServerMsg::GameList { games, more } = m { Some((games, more)) } else { None })
            .expect("a game list")
    }
    fn every_message_decodes(&self) {
        for o in &self.log {
            if let Out::Control(_, m) = o {
                let f = codec::encode_control(m).unwrap();
                assert_eq!(&codec::decode_control::<ServerMsg>(&f[2..]).unwrap(), m, "what the server sends decodes");
            }
        }
    }
}

fn joined(msgs: &[ServerMsg]) -> bool {
    msgs.iter().any(|m| matches!(m, ServerMsg::Joined { .. }))
}

#[test]
fn a_host_creates_a_game_and_a_joiner_gets_in_with_its_code() {
    let mut t = T::new(cfg());
    t.greet(1, "198.51.100.1");
    t.ctl(
        1,
        ClientMsg::CreateGame { profile: profile("ann"), setup: setup(Access::Code), features: features::THIS_BUILD },
    );
    let got = t.take(1);
    t.every_message_decodes();
    assert!(joined(&got), "{got:?}");
    let room = got.iter().rev().find_map(|m| if let ServerMsg::Room(r) = m { Some(r.clone()) } else { None }).unwrap();
    assert_eq!(room.lobby.as_ref().map(|l| &l.setup), Some(&setup(Access::Code)), "the game is staged from the start");
    assert_eq!(room.host, room.players[0].id, "the creator is the host");
    let (game, code) = got
        .iter()
        .find_map(|m| if let ServerMsg::GameCreated { game, code } = m { Some((*game, *code)) } else { None })
        .unwrap();
    assert!(code <= MAX_GAME_CODE);
    assert_eq!(GameCode::parse(&GameCode::new(code).unwrap().text()).unwrap().bits(), code);
    // Only the host is told the code.
    t.greet(2, "203.0.113.7");
    let got = t.join_code(2, code, "bob");
    assert!(joined(&got), "{got:?}");
    assert!(!got.iter().any(|m| matches!(m, ServerMsg::GameCreated { .. })), "a joiner is not told the code");
    let room = got.iter().rev().find_map(|m| if let ServerMsg::Room(r) = m { Some(r.clone()) } else { None }).unwrap();
    assert_eq!(room.players.len(), 2);
    assert_eq!(t.hub.game_count(), 1);
    // A code game is listed with its lock, and its number does not let anybody in.
    t.greet(3, "203.0.113.8");
    let (games, more) = t.list(3, 0);
    assert!(!more);
    assert_eq!(games.len(), 1);
    assert_eq!((games[0].game, games[0].racers, games[0].phase), (game, 2, GamePhase::Waiting));
    assert_eq!(games[0].setup.access, Access::Code);
    t.ctl(3, ClientMsg::JoinGame { target: GameTarget::Listed { game }, profile: profile("cy"), features: !0 });
    assert_eq!(t.refusals(3), vec![GameRefusal::NeedsCode]);
}

#[test]
fn an_open_game_is_joined_from_the_list_and_the_room_name_does_not_go_around_the_code() {
    let mut t = T::new(cfg());
    let (game, _) = t.create(1, "198.51.100.1", "ann", Access::Open);
    t.greet(2, "203.0.113.7");
    t.ctl(2, ClientMsg::JoinGame { target: GameTarget::Listed { game }, profile: profile("bob"), features: !0 });
    assert!(joined(&t.take(2)));
    // A legacy join naming the game's room is refused, open or not.
    let (_, _) = t.create(3, "198.51.100.3", "cy", Access::Code);
    for room in ["game 1", "game 2"] {
        t.greet(9, "203.0.113.9");
        t.ctl(9, ClientMsg::Join { room: room.into(), profile: profile("eve"), resume: None, features: !0 });
        let got = t.take(9);
        assert!(!joined(&got), "{room}: {got:?}");
        assert!(t.closed(9));
        t.log.clear();
    }
    // An unknown number.
    t.greet(4, "203.0.113.4");
    t.ctl(4, ClientMsg::JoinGame { target: GameTarget::Listed { game: 77 }, profile: profile("dee"), features: !0 });
    assert_eq!(t.refusals(4), vec![GameRefusal::NoSuchGame]);
}

#[test]
fn a_dropped_player_takes_its_slot_back_in_a_game_room() {
    let mut t = T::new(cfg());
    let (_, code) = t.create(1, "198.51.100.1", "ann", Access::Code);
    t.greet(2, "203.0.113.7");
    let got = t.join_code(2, code, "bob");
    let (player, token) = got
        .iter()
        .find_map(|m| if let ServerMsg::Joined { player, token } = m { Some((*player, *token)) } else { None })
        .unwrap();
    t.hub.disconnect(2, t.now);
    t.greet(3, "203.0.113.7");
    let resume = Some(Resume { player, token });
    t.ctl(3, ClientMsg::Join { room: "game 1".into(), profile: profile("bob"), resume, features: !0 });
    assert!(joined(&t.take(3)), "the resume token is the slot's own proof");
}

#[test]
fn the_server_says_off_without_game_rooms_or_without_the_feature() {
    let mut t = T::new(ServerConfig { game_rooms: false, ..cfg() });
    t.greet(1, "198.51.100.1");
    t.ctl(1, ClientMsg::ListGames { from: 0 });
    t.ctl(1, ClientMsg::CreateGame { profile: profile("ann"), setup: setup(Access::Open), features: !0 });
    t.ctl(1, ClientMsg::JoinGame { target: GameTarget::Code { code: 5 }, profile: profile("ann"), features: !0 });
    assert_eq!(t.refusals(1), vec![GameRefusal::Off; 3]);
    assert_eq!(t.hub.offered_features() & features::GAME_ROOMS, 0, "the hello does not offer it");
    let mut t = T::new(cfg());
    assert_ne!(t.hub.offered_features() & features::GAME_ROOMS, 0);
    t.greet(1, "198.51.100.1");
    t.ctl(1, ClientMsg::CreateGame { profile: profile("ann"), setup: setup(Access::Open), features: features::CHAT });
    assert_eq!(t.refusals(1), vec![GameRefusal::Off], "a request that does not take the feature");
    // A pinned connection on a server without long codes makes and joins no game.
    t.hub.connect_resume_only(5, t.now, 0);
    t.ctl(5, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    t.take(5);
    t.ctl(5, ClientMsg::CreateGame { profile: profile("ann"), setup: setup(Access::Open), features: !0 });
    assert_eq!(t.refusals(5), vec![GameRefusal::Off]);
}

#[test]
fn a_setup_the_servers_track_data_refuses_makes_no_game() {
    let mut t = T::new(cfg());
    t.greet(1, "198.51.100.1");
    let mut s = setup(Access::Open);
    s.race.track = 9999;
    t.ctl(1, ClientMsg::CreateGame { profile: profile("ann"), setup: s, features: !0 });
    assert_eq!(t.refusals(1), vec![GameRefusal::Setup(ErrorCode::TrackNotInstalled)]);
    assert_eq!(t.hub.game_count(), 0);
    assert_eq!(t.hub.room_count(), 0);
}

#[test]
fn the_code_ends_when_the_room_closes() {
    let mut t = T::new(cfg());
    let (game, code) = t.create(1, "198.51.100.1", "ann", Access::Code);
    t.greet(2, "203.0.113.7");
    assert!(joined(&t.join_code(2, code, "bob")));
    // The host leaves: the game stays (bob hosts it now), and so does its code.
    t.ctl(1, ClientMsg::Leave);
    t.greet(3, "203.0.113.8");
    assert!(joined(&t.join_code(3, code, "cy")));
    t.ctl(2, ClientMsg::Leave);
    t.hub.disconnect(3, t.now);
    t.advance(S);
    assert_eq!(t.hub.room_count(), 0);
    assert_eq!(t.hub.game_count(), 0);
    // The last player left: the code resolves no more, the number is not listed and not joinable.
    t.greet(4, "203.0.113.9");
    assert_eq!(t.join_code(4, code, "dee").iter().filter(|m| matches!(m, ServerMsg::Joined { .. })).count(), 0);
    let (games, _) = t.list(4, 0);
    assert!(games.is_empty());
    t.ctl(4, ClientMsg::JoinGame { target: GameTarget::Listed { game }, profile: profile("dee"), features: !0 });
    assert_eq!(t.refusals(4), vec![GameRefusal::NoSuchGame]);
    // A new game gets a new number and a new code.
    let (game2, code2) = t.create(5, "198.51.100.1", "ann", Access::Code);
    assert_ne!(game2, game);
    assert_ne!(code2, code);
}

#[test]
fn wrong_codes_lock_the_address_out_even_for_the_right_code_and_the_lockout_ends() {
    let lim = GameLimits::default();
    let mut t = T::new(cfg());
    let (_, code) = t.create(1, "198.51.100.1", "ann", Access::Code);
    t.greet(2, "203.0.113.7");
    let wrong = |i: u64| (code + 1 + i) & MAX_GAME_CODE;
    for i in 0..u64::from(lim.misses_before_lockout) {
        let got = t.join_code(2, wrong(i), "eve");
        assert_eq!(got, vec![ServerMsg::GameRefused(GameRefusal::NoSuchGame)], "miss {i}");
    }
    // Locked out: the right code is not looked up either.
    let got = t.join_code(2, code, "eve");
    assert_eq!(got, vec![ServerMsg::GameRefused(GameRefusal::LockedOut { seconds: (lim.lockout_us / S) as u16 })]);
    assert!(!t.closed(2), "the connection stays");
    // Another connection from the same address is locked out too; an IPv6 address counts by its /64.
    t.greet(3, "203.0.113.7");
    assert!(matches!(t.join_code(3, code, "eve")[..], [ServerMsg::GameRefused(GameRefusal::LockedOut { .. })]));
    t.greet(4, "2001:db8:1:2::5");
    for i in 0..u64::from(lim.misses_before_lockout) {
        t.join_code(4, wrong(i), "v6");
    }
    t.greet(5, "2001:db8:1:2:ffff::9");
    assert!(matches!(t.join_code(5, code, "v6b")[..], [ServerMsg::GameRefused(GameRefusal::LockedOut { .. })]));
    // Another address is not locked.
    t.greet(6, "203.0.113.200");
    assert!(joined(&t.join_code(6, code, "fay")));
    // The lockout ends (a new connection from the address: a greeted one times out waiting meanwhile).
    t.advance(lim.lockout_us);
    t.greet(7, "203.0.113.7");
    assert!(joined(&t.join_code(7, code, "eve")));
    t.every_message_decodes();
}

#[test]
fn misses_spread_over_many_addresses_hit_the_servers_allowance() {
    let lim = GameLimits::default();
    let mut t = T::new(cfg());
    let (_, code) = t.create(1, "198.51.100.1", "ann", Access::Code);
    // Each address misses less than its lockout; together they use the server's allowance.
    let mut busy = 0;
    let mut misses = 0;
    for a in 0..200u64 {
        let c = 100 + a;
        t.greet(c, &format!("10.{}.{}.1", a / 250, a % 250));
        for i in 0..2 {
            match t.join_code(c, (code ^ (a * 7 + i + 1)) & MAX_GAME_CODE, "eve")[..] {
                [ServerMsg::GameRefused(GameRefusal::NoSuchGame)] => misses += 1,
                [ServerMsg::GameRefused(GameRefusal::Busy)] => busy += 1,
                ref o => panic!("{o:?}"),
            }
        }
    }
    // 400 tries in 0.4 s of server time: the burst and what refilled, the rest refused without a lookup.
    let allowed = f64::from(lim.misses_burst_all) + 0.5 * lim.misses_per_sec_all + 1.0;
    assert!(f64::from(misses) <= allowed, "{misses} misses got a lookup");
    assert!(busy > 300);
    // While it is empty a right code waits too; when it refills a right code gets in.
    t.greet(900, "192.0.2.1");
    assert_eq!(t.join_code(900, code, "bob"), vec![ServerMsg::GameRefused(GameRefusal::Busy)]);
    t.advance((2.0 / lim.misses_per_sec_all) as u64 * S);
    assert!(joined(&t.join_code(900, code, "bob")));
}

/// Code guessing, fuzzed: random codes from many addresses at the server's whole allowance for a simulated day never
/// find a game, and the number that got a lookup at all stays within the allowance.
#[test]
fn guessing_codes_for_a_day_finds_nothing() {
    let lim = GameLimits::default();
    let mut t = T::new(cfg());
    let mut codes = Vec::new();
    for g in 0..8u64 {
        codes.push(t.create(g + 1, &format!("198.51.100.{}", g + 1), &format!("h{g}"), Access::Code).1);
    }
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut looked_up = 0u64;
    let mut found = 0;
    // One try a second from a new address each time for 24 hours.
    let secs = 24 * 3600u64;
    for s in 0..secs {
        let c = 1000 + (s % 64);
        if s < 64 {
            t.greet(c, &format!("10.9.{}.{}", s / 250, s % 250 + 1));
        }
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let guess = seed & MAX_GAME_CODE;
        t.now += S - MS;
        match t.join_code(c, guess, "eve")[..] {
            [ServerMsg::GameRefused(GameRefusal::NoSuchGame)] => looked_up += 1,
            [ServerMsg::GameRefused(GameRefusal::Busy | GameRefusal::LockedOut { .. })] => {}
            ref o => {
                assert!(codes.contains(&guess), "{o:?}");
                found += 1;
            }
        }
    }
    assert_eq!(found, 0);
    let allowance = u64::from(lim.misses_burst_all) + (secs as f64 * lim.misses_per_sec_all) as u64 + 1;
    assert!(looked_up <= allowance, "{looked_up} lookups, allowance {allowance}");
    // The chance that this many lookups found one of 8 codes of 45 bits: under 1 in 10^7.
    assert!(looked_up as f64 * 8.0 / (MAX_GAME_CODE as f64 + 1.0) < 1e-7);
}

#[test]
fn a_flood_of_creations_is_capped_per_address_and_on_the_server() {
    let lim = GameLimits::default();
    let mut t = T::new(cfg());
    // One address: as many games as it may hold, then TooManyGames.
    let mut made = 0;
    for c in 1..=10u64 {
        t.greet(c, "198.51.100.1");
        t.ctl(
            c,
            ClientMsg::CreateGame { profile: profile(&format!("p{c}")), setup: setup(Access::Open), features: !0 },
        );
        let got = t.take(c);
        if got.iter().any(|m| matches!(m, ServerMsg::GameCreated { .. })) {
            made += 1;
        } else {
            assert_eq!(got, vec![ServerMsg::GameRefused(GameRefusal::TooManyGames)]);
        }
    }
    assert_eq!(made, lim.per_addr);
    // Leaving and making again from one address runs into its creation allowance.
    let mut too_fast = 0;
    for c in 1..=2u64 {
        t.ctl(c, ClientMsg::Leave);
    }
    for c in 1..=10u64 {
        t.ctl(
            c,
            ClientMsg::CreateGame { profile: profile(&format!("p{c}")), setup: setup(Access::Open), features: !0 },
        );
        let got = t.take(c);
        if got.contains(&ServerMsg::GameRefused(GameRefusal::TooFast)) {
            too_fast += 1;
        }
        if got.iter().any(|m| matches!(m, ServerMsg::GameCreated { .. })) {
            t.ctl(c, ClientMsg::Leave);
            t.take(c);
        }
    }
    assert!(too_fast > 0, "an address cannot make games in a loop");
    // Many addresses at once: the server's creation allowance, then its room cap.
    let mut t = T::new(ServerConfig { max_rooms: 1000, ..cfg() });
    let mut made = 0;
    let mut refused = 0;
    for a in 0..200u64 {
        let c = 10 + a;
        t.greet(c, &format!("10.1.{}.{}", a / 250, a % 250 + 1));
        t.ctl(c, ClientMsg::CreateGame { profile: profile("x"), setup: setup(Access::Open), features: !0 });
        let got = t.take(c);
        if got.iter().any(|m| matches!(m, ServerMsg::GameCreated { .. })) {
            made += 1;
        } else {
            assert_eq!(got, vec![ServerMsg::GameRefused(GameRefusal::TooFast)]);
            refused += 1;
        }
    }
    assert!(made <= lim.create_burst_all as usize + 1, "{made} games in 0.2 s");
    assert!(refused > 150);
    let mut t = T::new(ServerConfig { max_rooms: 3, ..cfg() });
    for a in 0..3u64 {
        t.create(a + 1, &format!("10.2.0.{}", a + 1), "x", Access::Open);
    }
    t.greet(9, "10.2.0.9");
    t.ctl(9, ClientMsg::CreateGame { profile: profile("x"), setup: setup(Access::Open), features: !0 });
    assert_eq!(t.refusals(9), vec![GameRefusal::TooManyGames], "the server's room cap");
    t.every_message_decodes();
}

#[test]
fn the_list_pages_shows_the_phase_and_is_rate_limited() {
    let lim = GameLimits::default();
    let mut t = T::new(ServerConfig { max_rooms: 100, ..cfg() });
    let n = MAX_LISTED_GAMES as u64 + 5;
    for a in 0..n {
        t.create(a + 1, &format!("10.3.0.{}", a + 1), "h", Access::Open);
        t.advance(S);
    }
    t.greet(500, "192.0.2.50");
    let (page, more) = t.list(500, 0);
    assert_eq!(page.len(), MAX_LISTED_GAMES);
    assert!(more);
    let next = page.last().unwrap().game + 1;
    let (rest, more) = t.list(500, next);
    assert_eq!(rest.len(), 5);
    assert!(!more);
    // The largest list fits a control message (names of two-byte characters at full length).
    let long = GameEntry {
        game: u32::MAX,
        setup: LobbySetup { name: "\u{e9}".repeat(limits::GAME_NAME_CHARS), ..setup(Access::Code) },
        racers: 8,
        phase: GamePhase::Racing,
    };
    let full = ServerMsg::GameList { games: vec![long; MAX_LISTED_GAMES], more: true };
    let bytes = codec::encode_control(&full).unwrap();
    assert!(bytes.len() - 2 <= MAX_CONTROL, "{} bytes", bytes.len());
    // Asking in a loop is refused past the allowance.
    let mut too_fast = 0;
    for _ in 0..lim.list_burst + 4 {
        t.ctl(500, ClientMsg::ListGames { from: 0 });
        if t.take(500).contains(&ServerMsg::GameRefused(GameRefusal::TooFast)) {
            too_fast += 1;
        }
    }
    assert!(too_fast >= 4);
    // The phase follows the game: the host's Start.
    let mut t = T::new(cfg());
    let (game, code) = t.create(1, "198.51.100.1", "ann", Access::Open);
    t.greet(2, "203.0.113.2");
    t.join_code(2, code, "bob");
    t.ctl(2, ClientMsg::SetReady(true));
    t.ctl(1, ClientMsg::Start);
    t.greet(3, "203.0.113.3");
    let (games, _) = t.list(3, 0);
    assert_eq!((games[0].game, games[0].phase, games[0].racers), (game, GamePhase::Countdown, 2));
}

#[test]
fn in_a_room_a_player_can_list_but_not_make_or_join_another_game() {
    let mut t = T::new(cfg());
    t.create(1, "198.51.100.1", "ann", Access::Open);
    let (games, _) = t.list(1, 0);
    assert_eq!(games.len(), 1);
    t.ctl(1, ClientMsg::CreateGame { profile: profile("ann"), setup: setup(Access::Open), features: !0 });
    assert!(t.take(1).contains(&ServerMsg::Refused(RefuseReason::Protocol)));
}

/// The host's Kick (#750) and chat mutes (#756, #757) hold in a game room as in any room: a kicked player does not
/// come back through the game's code or its list entry, and a muted player that leaves and comes back with the code
/// under the same key stays muted.
#[test]
fn kicks_and_mutes_hold_for_players_who_come_back_by_code_or_list() {
    use ob_net::player_key::{PlayerKey, prove_room_key};
    let binding = |c: u64| {
        let mut b = [0u8; 32];
        b[..8].copy_from_slice(&c.to_le_bytes());
        b[31] = 0xB2;
        b
    };
    let mut t = T::new(cfg());
    let (game, code) = t.create(1, "198.51.100.1", "ann", Access::Open);
    // Kick: bob joins by code and is kicked; neither the code nor the list number lets him in again.
    t.greet(2, "203.0.113.2");
    let got = t.join_code(2, code, "bob");
    let bob =
        got.iter().find_map(|m| if let ServerMsg::Joined { player, .. } = m { Some(*player) } else { None }).unwrap();
    t.ctl(1, ClientMsg::Kick { player: bob });
    assert!(t.take(2).contains(&ServerMsg::Removed(RemovedReason::Kicked)));
    let again = t.join_code(2, code, "bob");
    assert!(again.contains(&ServerMsg::Refused(RefuseReason::Removed)), "{again:?}");
    t.log.clear();
    t.greet(3, "203.0.113.3");
    t.ctl(3, ClientMsg::JoinGame { target: GameTarget::Listed { game }, profile: profile("Bob"), features: !0 });
    assert!(t.take(3).contains(&ServerMsg::Refused(RefuseReason::Removed)), "the name is barred whatever its case");
    // Mute: cy proves a key, the host mutes her; she leaves, comes back with the code under the same key, and is
    // still muted.
    let key = PlayerKey::generate().unwrap();
    t.greet(4, "203.0.113.4");
    t.hub.bind(4, binding(4));
    let got = t.join_code(4, code, "cy");
    let cy =
        got.iter().find_map(|m| if let ServerMsg::Joined { player, .. } = m { Some(*player) } else { None }).unwrap();
    t.ctl(4, ClientMsg::ChatKey(prove_room_key(&key, &binding(4))));
    t.ctl(1, ClientMsg::ChatMute { player: cy, muted: true });
    t.ctl(4, ClientMsg::Leave);
    t.take(4);
    t.ctl(4, ClientMsg::JoinGame { target: GameTarget::Code { code }, profile: profile("cy"), features: !0 });
    t.ctl(4, ClientMsg::ChatKey(prove_room_key(&key, &binding(4))));
    t.take(4);
    t.ctl(4, ClientMsg::Chat { text: "hello".into() });
    assert_eq!(t.take(4), vec![ServerMsg::ChatRefused(ChatRefusal::Muted)]);
    t.every_message_decodes();
}
