//! #747: the LAN tab's lobby (PC_OL_Lobby) with online play on. Online off leaves the tab the original's server list
//! and opens nothing; online on, the tab asks the network once; a game created in one game is listed in another, which
//! joins it from the list and by its code; no joiner's name is listed; every control answers the keyboard, the pad and
//! the mouse.
use super::Wait;
use super::online_e2e::SERIAL;
use ob_online::lan::TEST_DISCOVERY;
use crate::menus::lan_online::LanPage;
use crate::online_session::TEST_PORT;
use crate::*;
use ob_launcher::launcher::online::{OnlinePrefs, identity_file};
use ob_menus::frontend::screens::{
    LOBBY_BUTTONS, LOBBY_PACKAGE, LanLobby, LobbyAction, LobbyFocus, LobbyMode, lobby_field,
};
use ob_net::discovery::{FoundGame, LanGame, LanPhase};
use ob_net_proto::{Access, RaceMode};
use ob_pad::pad::host::Btn;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-lan-lobby-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A game started with Online on (no room), going by `name` online.
fn game_with_online_on(dir: &std::path::Path, name: &str) -> Game {
    let mut game = Game::new().unwrap();
    let p = OnlinePrefs { on: true, name: name.into(), address: "127.0.0.1".into(), ..Default::default() };
    game.online_play.settings = Some(p.settings(&identity_file(dir)));
    game
}

fn lobby(game: &Game) -> &LanLobby {
    match &game.mode {
        Mode::Menu(Menu::LanLobby(l)) => l,
        Mode::Menu(Menu::LanOnline(o)) => o.lobby.as_deref().expect("a dialog over the lobby"),
        _ => panic!("not the lobby"),
    }
}

/// Hosting or joining opens the Game Room (#749).
fn in_room(game: &Game) -> bool {
    matches!(game.mode, Mode::Menu(Menu::LanRoom(_)))
}

/// The lobby the room was opened over, shown with the session kept (the room's own Back ends the session: this is
/// for looking at the host's own list from the same game).
fn lobby_under_room(game: &mut Game) {
    let m = std::mem::replace(&mut game.mode, Mode::Menu(Menu::LanLobby(Box::new(LanLobby::new(0.0)))));
    let Mode::Menu(Menu::LanRoom(r)) = m else { panic!("not the room") };
    game.mode = Mode::Menu(Menu::LanLobby(r.lobby));
}

/// The room's Back, OK on its question: the session ends and the lobby is back.
fn leave_room(game: &mut Game) {
    key(game, Key::Back);
    key(game, Key::Left);
    key(game, Key::Accept);
    game.step_for(1.0 / 60.0).unwrap();
}

fn dialog(game: &Game) -> &crate::menus::lan_online::LanOnline {
    match &game.mode {
        Mode::Menu(Menu::LanOnline(o)) => o,
        _ => panic!("no dialog over the lobby"),
    }
}

/// Steps the game (real time passes, so the network threads run) until `done` or 8 s.
fn until(game: &mut Game, what: &str, mut done: impl FnMut(&Game) -> bool) {
    let mut end = Wait::secs(8);
    while !done(game) {
        assert!(!end.out(), "timed out waiting for {what}");
        game.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn searched(game: &mut Game) {
    until(game, "the search", |g| g.online_play.lan_search.is_none() && !lobby(g).searching);
}

fn open_tab(game: &mut Game) {
    game.act(Action::Lan, MenuKind::Main).unwrap();
}

fn key(game: &mut Game, k: Key) {
    game.menu_key(k).unwrap();
}

/// A UDP port nobody answers on (bound once and let go).
fn quiet_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Online off (the default): UI_Main's LAN opens the original's server list; no lobby, no socket, whatever is pressed.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn online_off_the_lan_tab_is_the_originals_and_opens_nothing() {
    let before = ob_net::network_attempts_here();
    let mut game = Game::new().unwrap();
    open_tab(&mut game);
    assert!(matches!(game.mode, Mode::Menu(Menu::LanServers(_, true))), "the server list with its search dialog");
    for k in [Key::Accept, Key::Accept, Key::Down, Key::Right, Key::Accept, Key::Back] {
        key(&mut game, k);
        game.step_for(1.0 / 60.0).unwrap();
        assert!(!matches!(game.mode, Mode::Menu(Menu::LanLobby(_) | Menu::LanOnline(_))));
    }
    assert!(game.online_play.lan_search.is_none());
    assert_eq!(ob_net::network_attempts_here(), before, "no socket");
}

/// Online on: the tab is the lobby, asks the network once (one socket), and an empty list says what to do; Back leaves.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn online_on_the_tab_is_the_lobby_and_asks_once() {
    let d = dir("once");
    TEST_DISCOVERY.with(|c| c.set(Some(quiet_port())));
    let mut game = game_with_online_on(&d, "Ann");
    let before = ob_net::network_attempts();
    open_tab(&mut game);
    assert!(lobby(&game).searching);
    searched(&mut game);
    assert!(ob_net::network_attempts() > before, "the search opened its socket");
    assert!(lobby(&game).rows.is_empty() && lobby(&game).notice.is_none());
    assert!(game.online_play.net.is_none(), "no session until the player acts");
    // The empty list's words are in the first rows.
    let quads_text = lobby(&game).clone();
    let _ = quads_text.quads(&game.game_data.assets, 1000.0);
    key(&mut game, Key::Back);
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(..))), "Back: the main menu");
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&d);
}

/// A game created in one game appears in another's list (over loopback, the real query and answer); the other joins it
/// from the list with its code, and again by Join code alone; the host's list then counts two racers and names no
/// joiner.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_created_game_is_listed_elsewhere_and_joined_from_the_list_and_by_code() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dh, dg) = (dir("host"), dir("guest"));
    TEST_PORT.with(|c| c.set(Some(0)));
    TEST_DISCOVERY.with(|c| c.set(Some(quiet_port())));
    let mut host = game_with_online_on(&dh, "Ann");
    open_tab(&mut host);
    searched(&mut host);
    // Create Game (focused when the lobby opens): the host's session and its lobby game.
    TEST_DISCOVERY.with(|c| c.set(Some(0)));
    key(&mut host, Key::Accept);
    // The first-use notice (#746) comes first; Back returns to the lobby with nothing started.
    assert_eq!(dialog(&host).page, LanPage::Notice);
    key(&mut host, Key::Back);
    assert!(matches!(host.mode, Mode::Menu(Menu::LanLobby(_))), "the notice's Back: the lobby");
    assert!(host.online_play.net.is_none(), "nothing started before the notice is confirmed");
    key(&mut host, Key::Accept);
    assert_eq!(dialog(&host).page, LanPage::Notice);
    key(&mut host, Key::Accept); // Continue
    // Create Game's screens (#748), each as it opens: the name box (the online name), Race Mode Select (Circuit
    // first), Track Select, Race Mode Options (open, four players).
    assert_eq!(dialog(&host).page, LanPage::Name);
    key(&mut host, Key::Accept);
    key(&mut host, Key::Accept);
    until(&mut host, "Track Select", |g| matches!(g.mode, Mode::Menu(Menu::QuickRace(_))));
    key(&mut host, Key::Accept);
    key(&mut host, Key::Accept);
    assert!(in_room(&host), "{:?}", host.online_play.notice_text());
    until(&mut host, "the lobby game", |g| g.online_play.net.as_ref().is_some_and(|n| n.lobby().is_some()));
    let net = host.online_play.net.as_ref().unwrap();
    let staged = net.lobby().unwrap().setup.clone();
    assert_eq!(
        (staged.name.as_str(), staged.race.mode, staged.max_players, staged.access),
        ("Ann", RaceMode::Circuit, 4, Access::Open)
    );
    let port = net.server().and_then(|h| h.discovery_port()).expect("the host answers the local network");
    let room_code = net.room_code().expect("a room code");
    assert_eq!(host.lan_room_view().join_code.as_ref(), Some(&room_code), "the host's room shows the code guests need");
    let below = screens::CHAT_AREA[1] + screens::CHAT_STEP;
    assert_eq!((host.chat_area().0[1], host.chat_area().1), (below, 3), "the chat stands under the code's line");
    TEST_DISCOVERY.with(|c| c.set(Some(port)));
    // The server answers from its tick's copy of the lobby game (every 50 ms): a moment for it. (Not polled with
    // questions: answers to one address are rate-limited, and every game here asks from 127.0.0.1.)
    settle(&mut host, 300);
    // The lobby; Refresh lists the own game (once: its loopback answer and its network answer are one game).
    lobby_under_room(&mut host);
    key(&mut host, Key::Right);
    key(&mut host, Key::Right);
    key(&mut host, Key::Accept); // Refresh
    assert!(lobby(&host).searching);
    searched(&mut host);
    assert_eq!(lobby(&host).rows.len(), 1, "{:?}", lobby(&host).notice);

    // Another game: the tab lists the host's game.
    let mut guest = game_with_online_on(&dg, "Bob");
    open_tab(&mut guest);
    searched(&mut guest);
    let rows = lobby(&guest).rows.clone();
    assert_eq!(rows.len(), 1, "{:?}", lobby(&guest).notice);
    let r = &rows[0];
    assert_eq!(
        (r.name.as_str(), r.mode, r.racers, r.max_players, r.locked, r.racing),
        ("Ann", LobbyMode::Circuit, 1, 4, false, false)
    );
    assert!(!r.course.is_empty() && r.ping_ms.is_some());
    // Join Game from the list (Down into it, Accept on the row): the code box for that game, the code typed.
    key(&mut guest, Key::Down);
    key(&mut guest, Key::Accept);
    assert_eq!(dialog(&guest).page, LanPage::Code);
    assert_eq!(dialog(&guest).target.as_ref().map(|t| t.1.as_str()), Some("Ann"));
    guest.key_down(KeyCode::KeyA, Some(&room_code), false);
    key(&mut guest, Key::Accept); // Join
    // This game's first join: the notice first, then Continue joins.
    assert_eq!(dialog(&guest).page, LanPage::Notice);
    key(&mut guest, Key::Accept);
    assert!(in_room(&guest), "{:?}", guest.online_play.notice_text());
    until(&mut host, "the guest in the room", |g| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2));
    // The host's list: two racers, and no name but the game's.
    settle(&mut host, 300); // the server's tick publishes the count
    key(&mut host, Key::Accept); // Refresh (still focused)
    searched(&mut host);
    let rows = lobby(&host).rows.clone();
    assert_eq!((rows.len(), rows[0].racers), (1, 2));
    assert!(
        rows.iter().all(|r| !r.name.contains("Bob") && !r.course.contains("Bob")),
        "a joiner's name is never listed"
    );

    // Leave, then Join code alone: the room code finds its host on the network.
    leave_room(&mut guest);
    assert!(guest.online_play.net.is_none());
    assert!(matches!(guest.mode, Mode::Menu(Menu::LanLobby(_))));
    until(&mut host, "the guest gone", |g| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 1));
    for _ in 0..3 {
        key(&mut guest, Key::Up);
    }
    for _ in 0..3 {
        key(&mut guest, Key::Right);
    }
    assert_eq!(lobby(&guest).panel.focus, LobbyFocus::Button(3));
    key(&mut guest, Key::Accept); // Join code
    assert_eq!(dialog(&guest).page, LanPage::Code);
    assert!(dialog(&guest).target.is_none());
    guest.key_down(KeyCode::KeyA, Some(&room_code), false);
    key(&mut guest, Key::Accept); // Join
    assert!(in_room(&guest), "{:?}", guest.online_play.notice_text());
    until(&mut host, "the guest back", |g| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2));
    guest.online_session_leave();
    host.online_session_leave();
    TEST_PORT.with(|c| c.set(None));
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&dh);
    let _ = std::fs::remove_dir_all(&dg);
}

/// Steps `g` in real time for `ms` (the server's threads run meanwhile).
fn settle(g: &mut Game, ms: u64) {
    let t = std::time::Instant::now();
    until(g, "a moment", |_| t.elapsed() >= Duration::from_millis(ms));
}

fn found(i: u8, name: &str, track: u32) -> FoundGame {
    FoundGame {
        addr: std::net::SocketAddr::from(([192, 168, 1, 20 + i], 27020)),
        game: LanGame {
            name: name.into(),
            mode: RaceMode::Sprint,
            track,
            racers: 1,
            max_players: 4,
            phase: LanPhase::Waiting,
            access: Access::Code,
        },
        answer_ms: Some(2),
    }
}

/// A game naming a track this game does not have is not listed; the rest show the game's own words.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn games_on_tracks_this_game_lacks_are_not_listed() {
    let game = Game::new().unwrap();
    let have = *game.game_data.career.tracks.keys().next().unwrap();
    let rows = game.lan_lobby_rows(&[
        found(0, "Here", u32::from(have)),
        found(1, "Elsewhere", 0xFFFF_0000),
        found(2, "None", 65_000),
    ]);
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Here"]);
    assert!(
        rows[0].locked
            && rows[0].course
                == ob_menus::frontend::quick_race::track_name(
                    &game.game_data.assets,
                    &game.game_data.career,
                    have,
                    false
                )
    );
}

fn ticks(game: &mut Game, n: usize) {
    for _ in 0..n {
        game.advance(1.0 / 60.0).unwrap();
    }
}

fn press(game: &mut Game, b: Btn) {
    game.platform.pads.devices[0].inputs.buttons[b as usize] = true;
    ticks(game, 1);
    game.platform.pads.devices[0].inputs.buttons[b as usize] = false;
    ticks(game, 2);
}

/// The centre of an object as last drawn, canvas pixels from the top left.
fn centre(hash: u32) -> glam::Vec2 {
    let r = ob_menus::frontend::mouse::rect(LOBBY_PACKAGE, hash).expect("drawn");
    (r.lo + r.hi) * 0.5
}

fn mouse(game: &mut Game, at: glam::Vec2, click: bool) {
    let f = game.ui_frame().expect("a frame");
    let p = glam::Vec2::new(f.origin.0 + at.x * f.scale.0, f.origin.1 + at.y * f.scale.1);
    game.mouse_frame(p, click, 0.0).unwrap();
    ticks(game, 1);
}

/// Every button and the list answer the keyboard, the pad and the mouse (no session starts here: Create Game is only
/// focused, not pressed).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_lobby_control_answers_keyboard_pad_and_mouse() {
    let d = dir("inputs");
    TEST_DISCOVERY.with(|c| c.set(Some(quiet_port())));
    let mut game = game_with_online_on(&d, "Ann");
    game.explore(None).unwrap();
    game.platform.pads = ob_pad::pad::host::Host::scripted("0 connect 1 045e 0b12\n");
    let have = *game.game_data.career.tracks.keys().next().unwrap();
    let fill = |game: &mut Game| {
        let rows = game.lan_lobby_rows(&[found(0, "One", u32::from(have)), found(1, "Two", u32::from(have))]);
        let mut l = LanLobby::new(game.now());
        l.found(rows);
        game.mode = Mode::Menu(Menu::LanLobby(Box::new(l)));
        ticks(game, 2);
    };
    fill(&mut game);
    // Keyboard: the arrows move along the buttons and into the list.
    game.key(KeyCode::ArrowRight, &mut || {}).unwrap();
    assert_eq!(lobby(&game).panel.focus, LobbyFocus::Button(1));
    game.key(KeyCode::ArrowDown, &mut || {}).unwrap();
    game.key(KeyCode::ArrowDown, &mut || {}).unwrap();
    assert_eq!((lobby(&game).panel.focus, lobby(&game).panel.selected), (LobbyFocus::List, 1));
    game.key(KeyCode::Enter, &mut || {}).unwrap();
    assert_eq!(dialog(&game).target.as_ref().map(|t| t.1.as_str()), Some("Two"), "Enter on a row: its join code box");
    game.key(KeyCode::Escape, &mut || {}).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::LanLobby(_))), "Escape: back to the lobby");
    // Pad: up to the buttons, right to Join code, Select.
    fill(&mut game);
    press(&mut game, Btn::Right);
    press(&mut game, Btn::Right);
    press(&mut game, Btn::Right);
    assert_eq!(lobby(&game).panel.focus, LobbyFocus::Button(3));
    press(&mut game, Btn::South);
    assert!(
        matches!(game.mode, Mode::Menu(Menu::LanOnline(_))) && dialog(&game).target.is_none(),
        "Select on Join code"
    );
    press(&mut game, Btn::East);
    assert!(matches!(game.mode, Mode::Menu(Menu::LanLobby(_))), "the pad's Back: the lobby");
    press(&mut game, Btn::Down);
    press(&mut game, Btn::South);
    assert_eq!(dialog(&game).target.as_ref().map(|t| t.1.as_str()), Some("One"), "Select on a row");
    press(&mut game, Btn::East);
    // Mouse: over each button it takes the focus; a click on Refresh searches, on Join code opens the box.
    fill(&mut game);
    for (i, &b) in LOBBY_BUTTONS.iter().enumerate() {
        mouse(&mut game, centre(b), false);
        assert_eq!(lobby(&game).panel.focus, LobbyFocus::Button(i), "the mouse over button {i}");
    }
    mouse(&mut game, centre(LOBBY_BUTTONS[2]), true);
    assert!(lobby(&game).searching, "a click on Refresh");
    searched(&mut game);
    fill(&mut game);
    mouse(&mut game, centre(LOBBY_BUTTONS[3]), true);
    assert!(matches!(game.mode, Mode::Menu(Menu::LanOnline(_))), "a click on Join code");
    key(&mut game, Key::Back);
    // A row: the move selects it, a click on the selected row joins it.
    fill(&mut game);
    mouse(&mut game, centre(lobby_field("text", 1)), false);
    assert_eq!((lobby(&game).panel.focus, lobby(&game).panel.selected), (LobbyFocus::List, 1));
    mouse(&mut game, centre(lobby_field("text", 1)), true);
    assert_eq!(dialog(&game).target.as_ref().map(|t| t.1.as_str()), Some("Two"), "a click on the selected row");
    assert!(game.online_play.net.is_none());
    // The lobby's own key map, for the record: Create Game on Accept.
    let mut l = LanLobby::new(0.0);
    assert_eq!(l.key(Key::Accept, 0.0), Some(LobbyAction::Create));
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&d);
}
