//! The lobby's rules (#743) on the Hub with a fake clock: staging, ready marks, the host's Start and its countdown,
//! and the fuzz cases a well-formed message can still carry (the malformed ones never get past the decoder:
//! `ob-net-proto`'s `tests/fuzz.rs`).

use ob_net_proto::*;
use ob_server::{Hub, Out, ServerConfig, TrackRules, TrackTable, mode_bit};

const MS: u64 = 1000;
const S: u64 = 1_000_000;

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0xFF0000 }
}

/// 4021: a circuit that runs both ways; 4001: a sprint; 4401: a drag.
fn tracks() -> TrackTable {
    TrackTable(
        [
            (
                4021,
                TrackRules {
                    length_m: 3000,
                    reversible: true,
                    modes: mode_bit(RaceMode::Circuit) | mode_bit(RaceMode::Url),
                },
            ),
            (4001, TrackRules { length_m: 5000, reversible: false, modes: mode_bit(RaceMode::Sprint) }),
            (4401, TrackRules { length_m: 400, reversible: false, modes: mode_bit(RaceMode::Drag) }),
        ]
        .into_iter()
        .collect(),
    )
}

fn cfg() -> ServerConfig {
    ServerConfig { tracks: Some(tracks()), countdown_us: 3 * S, load_timeout_us: 10 * S, ..ServerConfig::default() }
}

fn setup() -> LobbySetup {
    LobbySetup {
        name: "Jo's game".into(),
        race: RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 3, options: 0 },
        max_players: 4,
        access: Access::Open,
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
    fn join(&mut self, c: u64, name: &str) {
        self.hub.connect(c, self.now);
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        self.ctl(c, ClientMsg::Join { room: "r".into(), profile: profile(name), resume: None, features: !0 });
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
    fn errors(&mut self, c: u64) -> Vec<ErrorCode> {
        self.take(c).into_iter().filter_map(|m| if let ServerMsg::Error(e) = m { Some(e) } else { None }).collect()
    }
    fn room(&mut self, c: u64) -> RoomState {
        self.take(c)
            .into_iter()
            .rev()
            .find_map(|m| if let ServerMsg::Room(r) = m { Some(r) } else { None })
            .expect("a room state")
    }
    fn state_of(r: &RoomState, id: u32) -> LobbyState {
        r.players.iter().find(|p| p.id == id).unwrap().state
    }
    /// Host 1 (conn 1) and players 2.. (conns 2..), the lobby staged.
    fn lobby(n: u64) -> Self {
        let mut t = T::new(cfg());
        for c in 1..=n {
            t.join(c, &format!("p{c}"));
        }
        t.ctl(1, ClientMsg::StageSetup(setup()));
        for c in 1..=n {
            t.take(c);
        }
        t
    }
    fn every_room_state_decodes(&self) {
        for o in &self.log {
            if let Out::Control(_, m) = o {
                let f = codec::encode_control(m).unwrap();
                assert_eq!(
                    &codec::decode_control::<ServerMsg>(&f[2..]).unwrap(),
                    m,
                    "what the server sends a game decodes"
                );
            }
        }
    }
}

#[test]
fn the_hello_offers_this_builds_features_and_slots_are_unique() {
    let mut t = T::new(cfg());
    t.join(1, "ann");
    assert!(t.take(1).contains(&ServerMsg::Hello {
        version: PROTOCOL_VERSION,
        server_time_us: MS,
        pose_hz: 30,
        // Game rooms, the shared world and the Server Lobby (version 5) are offered only by a server that turns them on.
        features: features::THIS_BUILD & !features::GAME_ROOMS & !features::WORLD & !features::HUB & !features::REPORT
    }));
    t.join(2, "bob");
    t.join(3, "cy");
    t.ctl(2, ClientMsg::Leave);
    t.join(4, "dee");
    let r = t.room(4);
    let slots: Vec<(u32, u8)> = r.players.iter().map(|p| (p.id, p.slot)).collect();
    assert_eq!(slots, vec![(1, 0), (3, 2), (4, 1)], "the newcomer takes the free slot");
    assert!(r.players.iter().all(|p| p.state == LobbyState::NotReady));
    assert_eq!(r.lobby, None, "no lobby until the host stages one");
}

#[test]
fn a_full_round_not_ready_ready_loading_racing_results() {
    let mut t = T::lobby(2);
    t.ctl(2, ClientMsg::SetReady(true));
    let r = t.room(1);
    assert_eq!(T::state_of(&r, 2), LobbyState::Ready);
    assert_eq!(r.lobby.as_ref().unwrap().setup, setup());
    t.ctl(1, ClientMsg::Start);
    let r = t.room(2);
    let c = r.lobby.unwrap().countdown.expect("the countdown runs");
    assert_eq!((c.number, c.ticks), (1, 300));
    assert_eq!(c.release_us(), c.from_us + 5 * S, "300 ticks of 1/60 s");
    // One tick before the release: nothing loads; at the release: the staged race loads for both.
    t.advance(c.release_us() - t.now - 1);
    assert!(!t.take(2).iter().any(|m| matches!(m, ServerMsg::Race(_))));
    t.advance(1);
    let m = t.take(2);
    assert!(m.contains(&ServerMsg::Race(RaceEvent::Load { setup: setup().race, racers: vec![1, 2] })), "{m:?}");
    let r = m.iter().rev().find_map(|m| if let ServerMsg::Room(r) = m { Some(r.clone()) } else { None }).unwrap();
    assert_eq!(T::state_of(&r, 1), LobbyState::Loading);
    assert_eq!(r.lobby.unwrap().countdown, None);
    t.ctl(1, ClientMsg::RaceReady);
    t.ctl(2, ClientMsg::RaceReady);
    let r = t.room(1);
    assert!(r.players.iter().all(|p| p.state == LobbyState::Racing), "{r:?}");
    t.advance(4 * S);
    t.ctl(1, ClientMsg::DidNotFinish);
    assert_eq!(T::state_of(&t.room(2), 1), LobbyState::Results, "out of the race, waiting for the results");
    // Player 1 is out and marks itself ready for the next race while player 2 still drives: the mark stands.
    t.advance(S);
    t.ctl(1, ClientMsg::SetReady(true));
    t.ctl(2, ClientMsg::DidNotFinish);
    let r = t.room(2);
    assert_eq!((T::state_of(&r, 1), T::state_of(&r, 2)), (LobbyState::Ready, LobbyState::Results));
    // Back in the room: marks are its own again.
    t.ctl(2, ClientMsg::SetReady(false));
    let r = t.room(1);
    assert_eq!((T::state_of(&r, 1), T::state_of(&r, 2)), (LobbyState::Ready, LobbyState::NotReady));
    t.every_room_state_decodes();
}

#[test]
fn a_ready_flag_is_always_the_senders_own() {
    // SetReady names no slot: a player cannot mark another one ready, whatever it sends.
    let mut t = T::lobby(3);
    t.ctl(3, ClientMsg::SetReady(true));
    let r = t.room(1);
    assert_eq!(T::state_of(&r, 3), LobbyState::Ready);
    assert_eq!(T::state_of(&r, 2), LobbyState::NotReady, "player 2 was not touched");
    t.ctl(1, ClientMsg::Start);
    assert_eq!(t.errors(1), vec![ErrorCode::NotAllReady]);
    // A ready mark without a lobby game.
    let mut t = T::new(cfg());
    t.join(1, "ann");
    t.take(1);
    t.ctl(1, ClientMsg::SetReady(true));
    assert_eq!(t.errors(1), vec![ErrorCode::NoLobby]);
}

#[test]
fn start_and_staging_from_a_non_host_are_refused() {
    let mut t = T::lobby(2);
    t.ctl(2, ClientMsg::SetReady(true));
    t.take(1);
    t.ctl(2, ClientMsg::Start);
    assert_eq!(t.errors(2), vec![ErrorCode::NotHost]);
    t.ctl(2, ClientMsg::StageSetup(LobbySetup { name: "mine".into(), ..setup() }));
    assert_eq!(t.errors(2), vec![ErrorCode::NotHost]);
    assert!(!t.take(1).iter().any(|m| matches!(m, ServerMsg::Room(_))), "nothing changed for the host");
    t.advance(30 * S);
    assert!(!t.take(2).iter().any(|m| matches!(m, ServerMsg::Race(_))), "no race started");
}

#[test]
fn a_countdown_is_not_restarted_and_a_new_one_has_a_new_number() {
    let mut t = T::lobby(2);
    t.ctl(2, ClientMsg::SetReady(true));
    t.ctl(1, ClientMsg::Start);
    let first = t.room(1).lobby.unwrap().countdown.unwrap();
    t.advance(2 * S);
    t.take(2);
    // A second Start (a double press, or a host trying to hold the room) does not touch the running countdown.
    t.ctl(1, ClientMsg::Start);
    assert_eq!(t.errors(1), vec![ErrorCode::CountdownRunning]);
    assert!(!t.take(2).iter().any(|m| matches!(m, ServerMsg::Room(_))));
    // A player that is no longer ready stops it; the next Start is a new countdown with a new number.
    t.ctl(2, ClientMsg::SetReady(false));
    assert_eq!(t.room(1).lobby.unwrap().countdown, None);
    t.ctl(2, ClientMsg::SetReady(true));
    t.ctl(1, ClientMsg::Start);
    let second = t.room(2).lobby.unwrap().countdown.unwrap();
    assert_eq!(second.number, first.number + 1);
    assert!(second.from_us > first.from_us);
    // The first countdown's release time passes: nothing loads before the second one's.
    t.advance(first.release_us() - t.now + 1);
    assert!(!t.take(2).iter().any(|m| matches!(m, ServerMsg::Race(_))));
    t.advance(second.release_us() - t.now);
    assert!(t.take(2).iter().any(|m| matches!(m, ServerMsg::Race(RaceEvent::Load { .. }))));
}

/// The host's Kick (#750): the player is told and taken out of the room, the others see the room without it, and the
/// room refuses it (by its name, also on a new connection) until the host lets it in again. A guest's Kick is refused,
/// the host cannot kick itself, a player of another room or one not there is ignored.
#[test]
fn the_host_kicks_for_the_rooms_life() {
    let mut t = T::lobby(3);
    // A guest cannot kick.
    t.ctl(2, ClientMsg::Kick { player: 3 });
    assert_eq!(t.errors(2), vec![ErrorCode::NotHost]);
    assert!(!t.take(3).iter().any(|m| matches!(m, ServerMsg::Removed(_))));
    // The host cannot kick itself; a player that is not there is nothing.
    t.ctl(1, ClientMsg::Kick { player: 1 });
    t.ctl(1, ClientMsg::Kick { player: 99 });
    assert!(t.errors(1).is_empty());
    assert!(!t.take(2).iter().any(|m| matches!(m, ServerMsg::Room(_))), "nothing changed");
    // Player 3 marked ready and a countdown running: the kick takes it out; the countdown runs on for the others.
    t.ctl(2, ClientMsg::SetReady(true));
    t.ctl(3, ClientMsg::SetReady(true));
    t.ctl(1, ClientMsg::Start);
    t.take(1);
    t.take(2);
    t.take(3);
    t.ctl(1, ClientMsg::Kick { player: 3 });
    assert_eq!(t.take(3), vec![ServerMsg::Removed(RemovedReason::Kicked)], "told, and nothing else");
    let host = t.take(1);
    assert!(host.contains(&ServerMsg::Barred { names: vec!["p3".into()] }), "{host:?}");
    let r = t.room(2);
    assert_eq!(r.players.iter().map(|p| p.id).collect::<Vec<_>>(), vec![1, 2]);
    assert!(r.lobby.unwrap().countdown.is_some(), "the countdown runs on");
    // The kicked connection is out of the room: its lobby messages are not taken.
    t.ctl(3, ClientMsg::SetReady(false));
    assert_eq!(t.errors(3), vec![ErrorCode::NotInRoom]);
    // Coming back on the same connection or a new one, by the same name in any case: refused, for the room's life.
    t.ctl(3, ClientMsg::Join { room: "r".into(), profile: profile("p3"), resume: None, features: !0 });
    assert!(t.take(3).contains(&ServerMsg::Refused(RefuseReason::Removed)));
    t.join(9, "P3");
    assert!(t.take(9).contains(&ServerMsg::Refused(RefuseReason::Removed)));
    t.advance(60 * S);
    t.join(10, "p3");
    assert!(t.take(10).contains(&ServerMsg::Refused(RefuseReason::Removed)), "still, a minute and a race later");
    // The host lets it in again.
    t.ctl(1, ClientMsg::LetRejoin { name: "p3".into() });
    t.join(11, "p3");
    assert!(t.take(11).iter().any(|m| matches!(m, ServerMsg::Joined { .. })));
    t.every_room_state_decodes();
}

/// The host's list of kicked names stays within what the message takes (the oldest goes).
#[test]
fn the_kick_list_is_capped() {
    let mut t = T::new(ServerConfig { room_capacity: 8, lobby_burst: 1000, ..cfg() });
    t.join(1, "host");
    t.ctl(1, ClientMsg::StageSetup(LobbySetup { max_players: 8, ..setup() }));
    for i in 0..(limits::MAX_PLAYERS as u64 + 4) {
        let c = 100 + i;
        t.join(c, &format!("k{i}"));
        let id = t.take(c).iter().find_map(|m| if let ServerMsg::Joined { player, .. } = m { Some(*player) } else { None });
        t.ctl(1, ClientMsg::Kick { player: id.expect("joined") });
    }
    let last = t
        .take(1)
        .into_iter()
        .rev()
        .find_map(|m| if let ServerMsg::Barred { names } = m { Some(names) } else { None })
        .unwrap();
    assert_eq!(last.len(), limits::MAX_PLAYERS);
    assert_eq!(last.last().map(String::as_str), Some("k19"));
    t.every_room_state_decodes();
}

#[test]
fn a_changed_race_takes_the_ready_marks_back_and_a_changed_name_does_not() {
    let mut t = T::lobby(2);
    t.ctl(2, ClientMsg::SetReady(true));
    t.ctl(1, ClientMsg::Start);
    t.take(1);
    t.ctl(1, ClientMsg::StageSetup(LobbySetup { name: "renamed".into(), access: Access::Code, ..setup() }));
    let r = t.room(2);
    assert_eq!(T::state_of(&r, 2), LobbyState::Ready);
    assert!(r.lobby.unwrap().countdown.is_some(), "a new name keeps the countdown");
    t.ctl(1, ClientMsg::StageSetup(LobbySetup { race: RaceSetup { laps: 5, ..setup().race }, ..setup() }));
    let r = t.room(2);
    assert_eq!(T::state_of(&r, 2), LobbyState::NotReady, "a new race is a new question");
    assert_eq!(r.lobby.unwrap().countdown, None);
}

#[test]
fn the_staged_race_is_checked_against_the_servers_tracks() {
    let mut t = T::lobby(1);
    let stage = |t: &mut T, race: RaceSetup| {
        t.advance(S); // within the lobby messages' allowance
        t.ctl(1, ClientMsg::StageSetup(LobbySetup { race, ..setup() }));
        t.errors(1)
    };
    // A mode and a track that do not match.
    assert_eq!(
        stage(&mut t, RaceSetup { mode: RaceMode::Drag, track: 4021, laps: 1, options: 0 }),
        vec![ErrorCode::TrackNotForMode]
    );
    assert_eq!(stage(&mut t, RaceSetup::sprint(4401)), vec![ErrorCode::TrackNotForMode]);
    // A track id that is not installed.
    assert_eq!(stage(&mut t, RaceSetup::sprint(9999)), vec![ErrorCode::TrackNotInstalled]);
    assert_eq!(stage(&mut t, RaceSetup::sprint(u32::MAX)), vec![ErrorCode::TrackNotInstalled]);
    // Reverse on a one-way track.
    assert_eq!(
        stage(&mut t, RaceSetup { options: race_options::REVERSE, ..RaceSetup::sprint(4001) }),
        vec![ErrorCode::BadRace]
    );
    // The good ones.
    assert_eq!(stage(&mut t, RaceSetup::sprint(4001)), vec![]);
    assert_eq!(
        stage(&mut t, RaceSetup { mode: RaceMode::Url, track: 4021, laps: 10, options: race_options::REVERSE }),
        vec![]
    );
    t.advance(S);
    t.ctl(1, ClientMsg::SetReady(true));
    assert_eq!(t.room(1).lobby.unwrap().setup.race.mode, RaceMode::Url);
    // A game checks a staged race it receives with its own table the same way.
    assert_eq!(tracks().check(&RaceSetup::sprint(4002)), Err(ErrorCode::TrackNotInstalled));
}

#[test]
fn more_than_the_game_takes_is_refused() {
    let mut t = T::lobby(3);
    // The size cannot drop below the players in the room.
    t.ctl(1, ClientMsg::StageSetup(LobbySetup { max_players: 2, ..setup() }));
    assert_eq!(t.errors(1), vec![ErrorCode::TooManyPlayers]);
    t.ctl(1, ClientMsg::StageSetup(LobbySetup { max_players: 3, ..setup() }));
    t.join(4, "p4");
    assert!(t.take(4).contains(&ServerMsg::Refused(RefuseReason::RoomFull)), "a fourth in a game for three");
    // Never more than eight, whatever the server's own room size says.
    let mut t = T::new(ServerConfig { room_capacity: 64, ..cfg() });
    for c in 1..=8 {
        t.join(c, &format!("p{c}"));
    }
    t.ctl(1, ClientMsg::StageSetup(LobbySetup { max_players: 8, ..setup() }));
    t.join(9, "p9");
    assert!(t.take(9).contains(&ServerMsg::Refused(RefuseReason::RoomFull)));
    let r = t.room(1);
    assert_eq!(r.players.len(), 8);
    let mut slots: Vec<u8> = r.players.iter().map(|p| p.slot).collect();
    slots.sort();
    assert_eq!(slots, (0..8).collect::<Vec<u8>>());
    t.every_room_state_decodes();
}

#[test]
fn a_newcomer_during_the_countdown_waits_for_the_next_race() {
    let mut t = T::lobby(2);
    t.ctl(2, ClientMsg::SetReady(true));
    t.ctl(1, ClientMsg::Start);
    let c = t.room(1).lobby.unwrap().countdown.unwrap();
    t.join(3, "late");
    t.advance(c.release_us() - t.now);
    let m = t.take(3);
    assert!(m.contains(&ServerMsg::Race(RaceEvent::Load { setup: setup().race, racers: vec![1, 2] })));
    let r = m.iter().rev().find_map(|m| if let ServerMsg::Room(r) = m { Some(r.clone()) } else { None }).unwrap();
    assert_eq!(T::state_of(&r, 3), LobbyState::NotReady);
    // The host leaving stops a countdown (the new host did not press Start).
    let mut t = T::lobby(3);
    t.ctl(2, ClientMsg::SetReady(true));
    t.ctl(3, ClientMsg::SetReady(true));
    t.ctl(1, ClientMsg::Start);
    t.ctl(1, ClientMsg::Leave);
    let r = t.room(2);
    assert_eq!(r.host, 2);
    assert_eq!(r.lobby.unwrap().countdown, None);
}

#[test]
fn lobby_messages_are_rate_limited() {
    let mut t = T::lobby(2);
    let cfg = ServerConfig::default();
    for i in 0..cfg.lobby_burst * 3 {
        t.ctl(2, ClientMsg::SetReady(i % 2 == 0));
    }
    let rooms = t.take(1).iter().filter(|m| matches!(m, ServerMsg::Room(_))).count();
    assert!(rooms <= cfg.lobby_burst as usize + 1, "{rooms} room states for the host");
    assert!(t.errors(2).contains(&ErrorCode::TooFast));
    // The allowance comes back with time.
    t.advance(cfg.lobby_window_us);
    t.ctl(2, ClientMsg::SetReady(true));
    assert!(t.errors(2).is_empty());
}

/// Random lobby traffic from every player (staging, ready marks, starts, leaves and joins, races) never panics, and
/// every room state the server sends keeps the protocol's rules (it decodes) and the lobby's: unique slots, at most
/// the game's size, a countdown only while nobody is not ready.
#[test]
fn random_lobby_traffic_keeps_the_rules() {
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }
    let mut rng = Rng(0x5EED_0743);
    let mut t = T::new(ServerConfig { lobby_countdown_ticks: 30, ..cfg() });
    let mut next_conn = 1u64;
    let mut conns: Vec<u64> = Vec::new();
    let (mut loads, mut countdowns) = (0, 0);
    let races = [
        RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 2, options: 0 },
        RaceSetup::sprint(4001),
        RaceSetup { mode: RaceMode::Drag, track: 4401, laps: 1, options: 0 },
        RaceSetup::sprint(4021),
        RaceSetup::sprint(77),
    ];
    for _ in 0..20_000 {
        let r = rng.next();
        match r % 13 {
            0 if conns.len() < 10 => {
                t.join(next_conn, &format!("p{next_conn}"));
                conns.push(next_conn);
                next_conn += 1;
            }
            1 if !conns.is_empty() => {
                let c = conns.remove((r >> 8) as usize % conns.len());
                t.hub.disconnect(c, t.now);
            }
            _ if conns.is_empty() => {}
            k => {
                let c = conns[(r >> 8) as usize % conns.len()];
                let m = match k {
                    2 | 3 => ClientMsg::StageSetup(LobbySetup {
                        race: races[(r >> 16) as usize % races.len()],
                        max_players: 2 + (r >> 24) as u8 % 7,
                        ..setup()
                    }),
                    4..=6 => ClientMsg::SetReady(r >> 20 & 1 == 0),
                    7 => ClientMsg::Start,
                    8 => ClientMsg::RaceReady,
                    9 => ClientMsg::DidNotFinish,
                    10 => ClientMsg::Leave,
                    11 => ClientMsg::AbortRace,
                    _ => ClientMsg::Kick { player: (r >> 40) as u32 % 12 },
                };
                t.ctl(c, m);
            }
        }
        t.advance((r >> 32) % (300 * MS));
        for o in t.hub.drain().into_iter().chain(std::mem::take(&mut t.log)) {
            match o {
                Out::Control(_, ServerMsg::Race(RaceEvent::Load { racers, .. })) => {
                    assert!(racers.len() <= limits::MAX_ROOM_PLAYERS);
                    loads += 1;
                }
                Out::Control(_, ServerMsg::Room(room)) => {
                    // Decodes: slots unique and on the grid, at most 8 and at most the game's size, ranges kept.
                    room.validate().unwrap_or_else(|e| panic!("{e}: {room:?}"));
                    if room.lobby.as_ref().is_some_and(|l| l.countdown.is_some()) {
                        countdowns += 1;
                    }
                }
                _ => {}
            }
        }
    }
    assert!(loads > 10 && countdowns > 10, "the traffic reached races ({loads} loads, {countdowns} countdown states)");
}

/// The local network's lobby query (#744) is answered with the game's name, mode, track, racers and state only, and
/// follows the room: nothing without a lobby game, the countdown, the race, the players coming and going.
#[test]
fn the_lan_answer_names_only_the_game_and_follows_the_room() {
    use ob_net::discovery::{LanPhase, answer_games, games_question};
    let mut t = T::new(cfg());
    assert_eq!(t.hub.lan_game(), None, "no room, no answer");
    t.join(1, "p1");
    t.join(2, "p2");
    assert_eq!(t.hub.lan_game(), None, "a room without a lobby game is not announced");
    t.ctl(1, ClientMsg::StageSetup(setup()));
    let g = t.hub.lan_game().expect("announced");
    let seen = (g.name.as_str(), g.mode, g.track, g.racers, g.max_players);
    assert_eq!(seen, ("Jo's game", RaceMode::Circuit, 4021, 2, 4));
    assert_eq!((g.phase, g.access), (LanPhase::Waiting, Access::Open));
    // The answer carries no player's name (names stay in the room, for those who joined).
    let a = answer_games(&games_question([0; 4]), &g, 27020).unwrap();
    for n in ["p1", "p2"] {
        assert!(!a.windows(2).any(|w| w == n.as_bytes()), "{n} leaked");
    }
    t.join(3, "p3");
    assert_eq!(t.hub.lan_game().unwrap().racers, 3);
    t.ctl(2, ClientMsg::SetReady(true));
    t.ctl(3, ClientMsg::SetReady(true));
    t.ctl(1, ClientMsg::Start);
    assert_eq!(t.hub.lan_game().unwrap().phase, LanPhase::Countdown);
    t.advance(6 * S);
    assert_eq!(t.hub.lan_game().unwrap().phase, LanPhase::Racing);
    // A code game says so; the size follows the server's own cap.
    let mut t = T::new(ServerConfig { room_capacity: 3, ..cfg() });
    t.join(1, "p1");
    t.ctl(1, ClientMsg::StageSetup(LobbySetup { access: Access::Code, max_players: 3, ..setup() }));
    let g = t.hub.lan_game().unwrap();
    assert_eq!((g.access, g.max_players, g.racers), (Access::Code, 3, 1));
    t.hub.disconnect(1, t.now);
    assert_eq!(t.hub.lan_game(), None, "an empty room is not announced");
}
