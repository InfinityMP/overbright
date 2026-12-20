//! #777: Quick match on the LAN tab (the Server Lobby's rules, #776) and chat in the LAN Game Room (#757, #761).
use crate::menus::lan_lobby::TEST_DISCOVERY;
use crate::menus::lan_online::LanPage;
use crate::online_net::ChatIn;
use crate::online_session::TEST_PORT;
use crate::*;
use ob_launcher::launcher::online::{OnlinePrefs, identity_file};
use ob_menus::frontend::screens::{ChatKind, GameRoom, LanLobby, LobbyMode};
use ob_net::discovery::{FoundGame, LanGame, LanPhase};
use ob_net_proto::{Access, RaceMode};
use std::path::PathBuf;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-lan-quick-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn game_with_online_on(dir: &std::path::Path, name: &str, filter: bool) -> Game {
    let mut game = Game::new().unwrap();
    let p = OnlinePrefs { on: true, name: name.into(), address: "127.0.0.1".into(), chat_filter: filter, ..Default::default() };
    game.online_play.settings = Some(p.settings(&identity_file(dir)));
    game
}

fn found(i: u8, name: &str, track: u32, racers: u8, access: Access, phase: LanPhase) -> FoundGame {
    FoundGame {
        addr: std::net::SocketAddr::from(([192, 168, 1, 20 + i], 27020)),
        game: LanGame { name: name.into(), mode: RaceMode::Circuit, track, racers, max_players: 4, phase, access },
        answer_ms: Some(2),
    }
}

/// The lobby with `games` found (the search is over) and the focus on the Join Game button (Quick match).
fn lobby_with(game: &mut Game, games: &[FoundGame]) {
    let rows = game.lan_lobby_rows(games);
    let mut l = LanLobby::new(game.now());
    l.found(rows);
    l.searching = false;
    game.mode = Mode::Menu(Menu::LanLobby(Box::new(l)));
    game.menu_key(Key::Right).unwrap();
}

/// No game on the network: Quick match makes one with the usual settings (the player's name, a Circuit, four players,
/// open on this network) and hosts it the way Create Game does (the first-use notice first).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn quick_match_with_no_game_makes_one_with_the_usual_settings() {
    let d = dir("create");
    TEST_PORT.with(|c| c.set(Some(0)));
    TEST_DISCOVERY.with(|c| c.set(Some(0)));
    let mut game = game_with_online_on(&d, "Ann", false);
    lobby_with(&mut game, &[]);
    game.menu_key(Key::Accept).unwrap();
    let Mode::Menu(Menu::LanOnline(o)) = &game.mode else { panic!("not hosting") };
    assert!(o.create && o.lobby.is_some());
    let s = o.setup.as_ref().expect("the game's settings");
    assert_eq!((s.name.as_str(), s.race.mode, s.max_players, s.access), ("Ann", RaceMode::Circuit, 4, Access::Open));
    assert_eq!(game.online_play.quick_last.map(|l| l.0), Some(LobbyMode::Circuit));
    assert!(matches!(game.mode, Mode::Menu(Menu::LanOnline(_)) | Mode::Menu(Menu::LanRoom(_))));
    game.online_session_leave();
    TEST_PORT.with(|c| c.set(None));
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&d);
}

/// Several games: the fullest that fits (not locked, not started, not full) is taken, the lowest in the list among equals;
/// a game on this network asks for its join code first, named in the box.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn quick_match_takes_the_fullest_open_game_and_asks_for_its_code() {
    let d = dir("pick");
    let mut game = game_with_online_on(&d, "Ann", false);
    let t = u32::from(*game.game_data.career.tracks.keys().next().unwrap());
    let games = [
        found(0, "Locked", t, 3, Access::Code, LanPhase::Waiting),
        found(1, "Started", t, 3, ob_net_proto::Access::Open, LanPhase::Racing),
        found(2, "Full", t, 4, Access::Open, LanPhase::Waiting),
        found(3, "Two", t, 2, Access::Open, LanPhase::Waiting),
        found(4, "Three", t, 3, Access::Open, LanPhase::Waiting),
        found(5, "Also three", t, 3, Access::Open, LanPhase::Waiting),
    ];
    lobby_with(&mut game, &games);
    game.menu_key(Key::Accept).unwrap();
    let Mode::Menu(Menu::LanOnline(o)) = &game.mode else { panic!("no code box") };
    assert_eq!(o.page, LanPage::Code);
    assert_eq!(o.target.as_ref().map(|t| t.1.as_str()), Some("Three"));
    assert!(game.online_play.net.is_none(), "nothing started before the code is given");
    // Only games that do not fit: a new one is made.
    lobby_with(&mut game, &games[..3]);
    game.menu_key(Key::Accept).unwrap();
    let Mode::Menu(Menu::LanOnline(o)) = &game.mode else { panic!("not hosting") };
    assert!(o.create && o.setup.is_some());
    game.online_session_leave();
    let _ = std::fs::remove_dir_all(&d);
}

/// Quick match waits for the search to end, and a row chosen in the list is joined, not quick-matched.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn quick_match_waits_for_the_search_and_a_chosen_row_wins() {
    let d = dir("wait");
    let mut game = game_with_online_on(&d, "Ann", false);
    let t = u32::from(*game.game_data.career.tracks.keys().next().unwrap());
    let games = [found(0, "One", t, 1, Access::Open, LanPhase::Waiting), found(1, "Two", t, 3, Access::Open, LanPhase::Waiting)];
    lobby_with(&mut game, &games);
    if let Mode::Menu(Menu::LanLobby(l)) = &mut game.mode {
        l.searching = true;
    }
    game.menu_key(Key::Accept).unwrap();
    let Mode::Menu(Menu::LanLobby(l)) = &game.mode else { panic!("left the lobby") };
    assert!(l.notice.is_some(), "the search is still running: said, nothing started");
    if let Mode::Menu(Menu::LanLobby(l)) = &mut game.mode {
        l.searching = false;
    }
    game.menu_key(Key::Down).unwrap();
    game.menu_key(Key::Up).unwrap();
    game.menu_key(Key::Accept).unwrap();
    let Mode::Menu(Menu::LanOnline(o)) = &game.mode else { panic!("no code box") };
    assert_eq!(o.target.as_ref().map(|t| t.1.as_str()), Some("One"), "the chosen row, not the fullest");
    let _ = std::fs::remove_dir_all(&d);
}

/// Chat in the LAN Game Room: a line is shown, with the word filter (#761) on it is drawn with `*`, a muted player's
/// lines stay out, and the room's chat strip is drawn.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn chat_in_the_lan_room_shows_filters_and_hides() {
    let d = dir("chat");
    std::fs::write(ob_net::chat_filter::list_path(&identity_file(&d)), "bad\n").unwrap();
    let mut game = game_with_online_on(&d, "Ann", true);
    game.online_play.chat.shot = true;
    game.mode = Mode::Menu(Menu::LanRoom(Box::new(GameRoom::new(Box::new(LanLobby::new(0.0)), 0.0))));
    assert_ne!(game.lan_room_chat_mode(), ob_menus::frontend::screens::ChatMode::Off, "the room has chat");
    game.lan_room_chat_apply(
        vec![
            ChatIn::Line { player: 2, name: "Bob".into(), text: "hi, bad luck".into() },
            ChatIn::Line { player: 1, name: "Ann".into(), text: "thanks".into() },
        ],
        Some(1),
    );
    let lines: Vec<_> = game.online_play.chat.chat.lines.iter().map(|l| (l.kind, l.who.clone(), l.text.clone())).collect();
    assert_eq!(
        lines,
        [(ChatKind::Say, "Bob".to_string(), "hi, *** luck".to_string()), (ChatKind::Mine, "Ann".to_string(), "thanks".to_string())]
    );
    game.online_play.chat.hidden.insert(2);
    game.lan_room_chat_apply(vec![ChatIn::Line { player: 2, name: "Bob".into(), text: "again".into() }], Some(1));
    assert_eq!(game.online_play.chat.chat.lines.len(), 2, "a hidden player's line is not shown");
    let _ = std::fs::remove_dir_all(&d);
}
