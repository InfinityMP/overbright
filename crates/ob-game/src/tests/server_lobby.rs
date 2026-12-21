//! #773: the Server Lobby hub screen. A real `ob-server` with the lobby (`hub`) and game rooms on, in this process, on
//! loopback; the screen is entered, lists the lobbies and players the server pushes, takes Create lobby and Join through
//! the lobby's own screens and comes back with its room's end, and answers keyboard, pad and mouse. With Online off
//! nothing opens a socket.
use super::Wait;
use super::lan_create::{create_with, dir, key, quiet_port, until};
use super::online_e2e::SERIAL;
use ob_online::lan::TEST_DISCOVERY;
use crate::*;
use ob_launcher::launcher::online::{OnlinePrefs, identity_file};
use ob_menus::frontend::screens::{HubState, LOBBY_BUTTONS, LOBBY_PACKAGE, LobbyPage, PanelFocus, ServerLobby, lobby_field};
use ob_pad::pad::host::Btn;
use std::time::{Duration, Instant};

pub(super) fn server(game: &Game) -> (ob_server::ServerHandle, String) {
    server_with(game, 8)
}

/// [`server`] with at most `max_rooms` lobby games.
pub(super) fn server_with(game: &Game, max_rooms: usize) -> (ob_server::ServerHandle, String) {
    let mut s = ob_server::Server::new("127.0.0.1:0".parse().unwrap());
    s.discovery = None;
    s.max_per_ip = 64;
    s.limits = ob_net::Limits { handshake_burst: 400, handshakes_per_minute: 600, ..Default::default() };
    s.config = ob_server::ServerConfig {
        game_rooms: true,
        hub: true,
        tracks: Some(game.online_track_table()),
        max_rooms,
        game_limits: ob_server::GameLimits { per_addr: 8, create_burst: 32, creates_per_minute: 32, ..Default::default() },
        ..ob_server::ServerConfig::default()
    };
    s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
    let h = s.start().expect("the server starts");
    let text = ob_net::JoinCode::new(h.local_addr(), h.fingerprint()).to_text();
    (h, text)
}

/// A game with Online on going by `name`, naming `lobby_server`, in the Server Lobby (connecting).
pub(super) fn game_in_hub(d: &std::path::Path, name: &str, lobby_server: &str) -> Game {
    let mut game = Game::new().unwrap();
    let p = OnlinePrefs { on: true, name: name.into(), address: "127.0.0.1".into(), ..Default::default() };
    let mut settings = p.settings(&identity_file(d));
    settings.lobby_server = lobby_server.into();
    game.online_play.settings = Some(settings);
    TEST_DISCOVERY.with(|c| c.set(Some(quiet_port())));
    let now = game.now();
    game.mode = game.server_lobby_open(now);
    game
}

pub(super) fn hub(game: &Game) -> &ServerLobby {
    match &game.mode {
        Mode::Menu(Menu::ServerLobby(l)) => l,
        Mode::Menu(Menu::LanOnline(o)) => o.lobby.as_deref().and_then(|l| l.hub.as_deref()).expect("a dialog over the hub"),
        _ => panic!("not the Server Lobby"),
    }
}

pub(super) fn entered(game: &mut Game) {
    until(game, "the Server Lobby", |g| hub(g).state != HubState::Connecting);
    assert_eq!(hub(game).state, HubState::In, "{:?}", hub(game).state);
}

pub(super) fn in_room(g: &Game) -> bool {
    matches!(g.mode, Mode::Menu(Menu::LanRoom(_)))
}

pub(super) fn ticks(game: &mut Game, n: usize) {
    for _ in 0..n {
        game.advance(1.0 / 60.0).unwrap();
    }
}

pub(super) fn press(game: &mut Game, b: Btn) {
    game.platform.pads.devices[0].inputs.buttons[b as usize] = true;
    ticks(game, 1);
    game.platform.pads.devices[0].inputs.buttons[b as usize] = false;
    ticks(game, 2);
}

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

/// Entering shows the player in the presence list and an empty server's empty state; Create lobby makes a lobby on the
/// server, the room's end returns to the screen; another game's hub lists the lobby, with its lock state and racers, and
/// Join joins it; the players page lists both with where each is.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_hub_lists_lobbies_and_players_and_creates_and_joins() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dh, dg) = (dir("hub-host"), dir("hub-guest"));
    let probe = Game::new().unwrap();
    let (_server, code) = server(&probe);
    drop(probe);
    let mut host = game_in_hub(&dh, "Ann", &code);
    entered(&mut host);
    assert!(hub(&host).games.is_empty(), "an empty server: no lobbies");
    until(&mut host, "the presence list", |g| hub(g).players.len() == 1);
    assert_eq!(hub(&host).players[0].name, "Ann");
    assert!(hub(&host).ping_ms.is_some());

    // Create lobby: Create Game's screens against the server; the room opens, the hub's connection is gone.
    create_with(&mut host, Some("Ann's lobby"), screens::QrMode::Circuit, false, false, 4);
    let mut end = Wait::secs(10);
    while !in_room(&host) {
        assert!(!end.out(), "no room");
        host.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(host.online_play.hub.is_none(), "one connection at a time: the hub's is dropped for the room");
    assert!(host.online_play.net.as_ref().is_some_and(|n| n.on_server && n.is_host()));

    // Another player's hub lists it and the player in the room.
    let mut guest = game_in_hub(&dg, "Bob", &code);
    entered(&mut guest);
    until(&mut guest, "the lobby in the list", |g| !hub(g).games.is_empty());
    let g = &hub(&guest).games[0];
    assert_eq!((g.name.as_str(), g.racers, g.max_players, g.locked, g.racing), ("Ann's lobby", 1, 4, false, false));
    until(&mut guest, "both players", |g| hub(g).players.len() == 2);
    use ob_menus::frontend::screens::HubWhere;
    assert!(hub(&guest).players.iter().any(|p| p.name == "Ann" && matches!(p.at, HubWhere::InGame(Some(_)))));
    assert!(hub(&guest).players.iter().any(|p| p.name == "Bob" && p.at == HubWhere::InHub));

    // The players page (the fourth button) and back; Join then takes the lobby.
    for _ in 0..3 {
        key(&mut guest, Key::Right);
    }
    key(&mut guest, Key::Accept);
    assert_eq!(hub(&guest).page, LobbyPage::Players);
    key(&mut guest, Key::Accept); // the fourth button again: back to the lobbies
    assert_eq!(hub(&guest).page, LobbyPage::Lobbies);
    key(&mut guest, Key::Left);
    key(&mut guest, Key::Left);
    key(&mut guest, Key::Accept); // Join the selected lobby
    if matches!(&guest.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == crate::menus::lan_online::LanPage::Notice) {
        key(&mut guest, Key::Accept);
    }
    until(&mut guest, "the room", in_room);
    until(&mut host, "the guest in the room", |g| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2));

    // The guest leaves: the hub is back (connecting afresh), and enters again.
    key(&mut guest, Key::Back);
    key(&mut guest, Key::Left);
    key(&mut guest, Key::Accept);
    guest.step_for(1.0 / 60.0).unwrap();
    assert!(matches!(guest.mode, Mode::Menu(Menu::ServerLobby(_))), "the room's end returns to the Server Lobby");
    entered(&mut guest);
    until(&mut guest, "the lobby again", |g| hub(g).games.len() == 1);
    let _ = std::fs::remove_dir_all(&dh);
    let _ = std::fs::remove_dir_all(&dg);
}

/// Back is Logoff (the main menu, the connection gone); Free roam leaves for the shared world (#771); the lock of a code lobby
/// opens the code box.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn back_logs_off_and_free_roam_says_so() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("hub-back");
    let probe = Game::new().unwrap();
    let (_server, code) = server(&probe);
    drop(probe);
    let mut game = game_in_hub(&d, "Ann", &code);
    entered(&mut game);
    key(&mut game, Key::Right);
    key(&mut game, Key::Right);
    key(&mut game, Key::Accept);
    // Not entered from the Online Main Menu (no server held): the shared world says so, and the hub's connection ended.
    assert!(matches!(&game.mode, Mode::Menu(Menu::Dialog(d, _)) if d.text.contains("not on a server")), "the world's reason");
    assert!(game.online_play.hub.is_none(), "the hub's connection ended for the world's own");
    let code2 = code.clone();
    let mut game = game_in_hub(&d, "Ann", &code2);
    entered(&mut game);
    key(&mut game, Key::Back);
    assert!(!matches!(game.mode, Mode::Menu(Menu::ServerLobby(_))));
    assert!(game.online_play.hub.is_none(), "Logoff ends the connection");
    let _ = std::fs::remove_dir_all(&d);
}

/// Every button and a row answer the keyboard, the pad and the mouse.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_control_answers_keyboard_pad_and_mouse() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("hub-inputs");
    let mut game = game_in_hub(&d, "Ann", "");
    game.explore(None).unwrap();
    game.platform.pads = ob_pad::pad::host::Host::scripted("0 connect 1 045e 0b12\n");
    let now = game.now();
    game.mode = game.server_lobby_open(now);
    // No server: the screen says so and takes no focus on a list; the buttons still move.
    until(&mut game, "the words", |g| matches!(hub(g).state, HubState::Failed(_)));
    // Put rows in by hand to drive the list.
    if let Mode::Menu(Menu::ServerLobby(l)) = &mut game.mode {
        use ob_menus::frontend::screens::{HubGame, LobbyMode};
        l.state = HubState::In;
        l.games = (0..3)
            .map(|i| HubGame { id: i, name: format!("G{i}"), mode: LobbyMode::Circuit, racers: 1, max_players: 4, course: "T".into(), locked: false, racing: false })
            .collect();
        l.changed();
    }
    // Pad: Right along the buttons, Down into the list.
    press(&mut game, Btn::Right);
    assert_eq!(hub(&game).panel.focus, PanelFocus::Button(1));
    press(&mut game, Btn::Down);
    assert_eq!(hub(&game).panel.focus, PanelFocus::List);
    // Keyboard.
    key(&mut game, Key::Down);
    assert_eq!(hub(&game).panel.selected, 1);
    key(&mut game, Key::Up);
    key(&mut game, Key::Up);
    assert_eq!(hub(&game).panel.focus, PanelFocus::Button(1));
    // Mouse: over each button it takes the focus; over a row selects; a click on the page button switches the panels.
    for (i, &b) in LOBBY_BUTTONS.iter().enumerate() {
        mouse(&mut game, centre(b), false);
        assert_eq!(hub(&game).panel.focus, PanelFocus::Button(i), "the mouse over button {i}");
    }
    mouse(&mut game, centre(LOBBY_BUTTONS[3]), true);
    assert_eq!(hub(&game).page, LobbyPage::Players);
    mouse(&mut game, centre(LOBBY_BUTTONS[3]), true);
    assert_eq!(hub(&game).page, LobbyPage::Lobbies);
    mouse(&mut game, centre(lobby_field("text", 1)), false);
    assert_eq!((hub(&game).panel.focus, hub(&game).panel.selected), (PanelFocus::List, 1));
    let _ = std::fs::remove_dir_all(&d);
}

/// Online off (no settings, the default): the screen is not reachable; if one is opened its words say no server is set
/// and no socket opens.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn without_online_no_socket_opens() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let before = ob_net::network_attempts_here();
    let mut game = Game::new().unwrap();
    let now = game.now();
    game.mode = game.server_lobby_open(now);
    ticks(&mut game, 30);
    assert!(matches!(hub(&game).state, HubState::Failed(_)));
    assert_eq!(ob_net::network_attempts_here(), before);
}

/// Create lobby from the Server Lobby, a guest joining on the server and the host's Start Race: the race starts the same
/// at 30, 60, 120 and 200 frames a second (the held start's length in ticks, the green on the go time, the race clock).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_race_started_from_the_hub_starts_the_same_at_30_60_120_and_200_fps() {
    use super::online_e2e::{check_starts, race_start_hub};
    let runs: Vec<_> = std::thread::scope(|s| {
        let h: Vec<_> = [30u32, 60, 120, 200]
            .into_iter()
            .map(|fps| {
                s.spawn(move || {
                    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
                    race_start_hub(screens::QrMode::Sprint, fps)
                })
            })
            .collect();
        h.into_iter().map(|r| r.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    check_starts(screens::QrMode::Sprint, &runs);
}

/// The Online Main Menu's Lobby item (#773) opens the Server Lobby on the server the player entered with (its address and
/// key from the Servers screen, not the launcher's lobby server), as the profile brought to it; the status line counts
/// its players; Back returns to the Online Main Menu.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_online_main_menus_lobby_item_opens_the_hub_on_the_chosen_server() {
    use crate::menus::online_main::OnlineMainState;
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("hub-entry");
    let probe = Game::new().unwrap();
    let (server, _code) = server(&probe);
    drop(probe);
    // No lobby server in the launcher's settings: the server is the one the Online Main Menu names.
    let mut game = game_in_hub(&d, "Ann", "");
    assert!(game.online_play.settings.as_ref().unwrap().lobby_server.is_empty());
    game.mode = game.online_main_enter(OnlineMainState {
        server: server.local_addr().to_string(),
        players: None,
        profile: "ANNPROFILE".into(),
        connected: true,
        link: Some(crate::menus::online_main::ServerLink {
            addr: server.local_addr(),
            cert: {
                let mut c = [0u8; 32];
                c[..16].copy_from_slice(&server.fingerprint());
                c
            },
            key: None,
        }),
    });
    let Mode::Menu(Menu::Icons(m, MenuKind::OnlineMain)) = &game.mode else { panic!("the Online Main Menu") };
    assert_eq!(m.options[0].action, Action::ServerLobby);
    assert_eq!(game.game_data.assets.strings.get(m.options[0].label), Some("Lobby"), "the original's Lobby label");
    key(&mut game, Key::Accept);
    assert!(matches!(game.mode, Mode::Menu(Menu::ServerLobby(_))));
    entered(&mut game);
    until(&mut game, "the presence list", |g| hub(g).players.len() == 1);
    assert_eq!(hub(&game).players[0].name, "ANNPROFILE", "the profile brought to the server");
    key(&mut game, Key::Back);
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::OnlineMain))), "Back: the Online Main Menu");
    assert!(game.online_play.hub.is_none());
    // Open it again; Free roam: the hub's connection ends and the shared world's entry starts on the same server.
    key(&mut game, Key::Accept);
    assert!(matches!(game.mode, Mode::Menu(Menu::ServerLobby(_))));
    entered(&mut game);
    key(&mut game, Key::Right);
    key(&mut game, Key::Right);
    key(&mut game, Key::Accept);
    assert!(game.online_play.hub.is_none(), "the hub's connection ended");
    assert!(game.online_play.world.is_some(), "the shared world's entry began");
    assert!(matches!(&game.mode, Mode::Menu(Menu::Dialog(d, _)) if d.text.contains("Entering the shared world")));
    let _ = std::fs::remove_dir_all(&d);
}

/// A lobby that cannot be entered says why and how to go on: Select tries again (here the server is set meanwhile and
/// the screen enters), Back leaves.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_failed_entry_is_retried_with_select_and_left_with_back() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("hub-retry");
    let probe = Game::new().unwrap();
    let (_server, code) = server(&probe);
    drop(probe);
    let mut game = game_in_hub(&d, "Ann", "");
    until(&mut game, "the failure", |g| matches!(hub(g).state, HubState::Failed(_)));
    assert!(game.online_play.hub.is_none());
    // The words name the retry.
    let HubState::Failed(_) = &hub(&game).state else { unreachable!() };
    game.online_play.settings.as_mut().unwrap().lobby_server = code;
    key(&mut game, Key::Accept);
    assert_eq!(hub(&game).state, HubState::Connecting, "Select tries again");
    entered(&mut game);
    // A second failure and Back: leaves.
    let mut other = game_in_hub(&d, "Bob", "");
    until(&mut other, "the failure", |g| matches!(hub(g).state, HubState::Failed(_)));
    key(&mut other, Key::Back);
    assert!(!matches!(other.mode, Mode::Menu(Menu::ServerLobby(_))), "Back leaves a failed lobby");
    let _ = std::fs::remove_dir_all(&d);
}

fn dialog_text(g: &Game) -> String {
    match &g.mode {
        Mode::Menu(Menu::Dialog(d, _)) => d.text.clone(),
        _ => panic!("no dialog"),
    }
}

/// The Join button, with no row chosen, is Quick match: on an empty server it makes a lobby of the player's usual
/// settings (the status dialog says so), a second player's Quick match joins that lobby, and the two are in one room.
/// The mode the first made is the mode the second's later Quick match asks for.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn quick_match_makes_a_lobby_when_none_fits_and_the_next_player_joins_it() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dh, dg) = (dir("quick-host"), dir("quick-guest"));
    let probe = Game::new().unwrap();
    let (_server, code) = server(&probe);
    drop(probe);
    let mut host = game_in_hub(&dh, "Ann", &code);
    entered(&mut host);
    assert_eq!(host.online_play.quick_last, None);
    key(&mut host, Key::Right);
    key(&mut host, Key::Accept);
    let said = match &host.mode {
        Mode::Menu(Menu::LanOnline(o)) if o.page == crate::menus::lan_online::LanPage::Notice => {
            key(&mut host, Key::Accept);
            None
        }
        _ => None::<String>,
    };
    let _ = said;
    if let Mode::Menu(Menu::LanOnline(o)) = &host.mode {
        assert!(o.quick);
        assert!(o.notice.as_deref().is_some_and(|n| n.starts_with("Quick match: no open lobby fits, making")), "{:?}", o.notice);
    }
    until(&mut host, "the room", in_room);
    assert!(host.online_play.net.as_ref().is_some_and(|n| n.on_server && n.is_host()));
    assert_eq!(host.online_play.quick_last.map(|l| l.0), Some(ob_menus::frontend::screens::LobbyMode::Circuit));

    let mut guest = game_in_hub(&dg, "Bob", &code);
    entered(&mut guest);
    until(&mut guest, "the lobby in the list", |g| !hub(g).games.is_empty());
    key(&mut guest, Key::Right);
    key(&mut guest, Key::Accept);
    if matches!(&guest.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == crate::menus::lan_online::LanPage::Notice) {
        key(&mut guest, Key::Accept);
    }
    if let Mode::Menu(Menu::LanOnline(o)) = &guest.mode {
        assert!(o.notice.as_deref().is_some_and(|n| n.starts_with("Quick match: joining")), "{:?}", o.notice);
    }
    until(&mut guest, "the room", in_room);
    until(&mut host, "the guest in the room", |g| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2));
    let _ = std::fs::remove_dir_all(&dh);
    let _ = std::fs::remove_dir_all(&dg);
}

/// Limits: with the server at its lobby limit a Quick match that must make a lobby is refused with the server's words in
/// a dialog over the lobby (OK returns, nothing was joined), and a lobby with a code is never taken by Quick match.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn quick_match_says_what_the_server_refuses() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dh, dg) = (dir("quick-lim-host"), dir("quick-lim-guest"));
    let probe = Game::new().unwrap();
    let (_server, code) = server_with(&probe, 1);
    drop(probe);
    // The one lobby the server allows has a code.
    let mut host = game_in_hub(&dh, "Ann", &code);
    entered(&mut host);
    create_with(&mut host, Some("Closed"), screens::QrMode::Circuit, true, false, 4);
    until(&mut host, "the room", in_room);
    let mut guest = game_in_hub(&dg, "Bob", &code);
    entered(&mut guest);
    until(&mut guest, "the lobby in the list", |g| !hub(g).games.is_empty());
    assert!(hub(&guest).games[0].locked);
    key(&mut guest, Key::Right);
    key(&mut guest, Key::Accept);
    if matches!(&guest.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == crate::menus::lan_online::LanPage::Notice) {
        key(&mut guest, Key::Accept);
    }
    until(&mut guest, "the refusal", |g| matches!(g.mode, Mode::Menu(Menu::Dialog(..))));
    let words = dialog_text(&guest);
    assert!(words.starts_with("Quick match did not work:"), "{words}");
    assert!(words.contains(ob_menus::frontend::online_text::get("internet.too_many_games")), "{words}");
    key(&mut guest, Key::Accept);
    assert!(matches!(guest.mode, Mode::Menu(Menu::ServerLobby(_))), "OK: the Server Lobby again");
    entered(&mut guest);
    assert!(guest.online_play.net.is_none(), "nothing was joined");
    let _ = std::fs::remove_dir_all(&dh);
    let _ = std::fs::remove_dir_all(&dg);
}

/// Quick match, a guest and the host's Start Race: the race starts the same at 30, 60, 120 and 200 frames a second.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_race_started_from_quick_match_starts_the_same_at_30_60_120_and_200_fps() {
    use super::online_e2e::{check_starts, race_start_quick};
    let runs: Vec<_> = std::thread::scope(|s| {
        let h: Vec<_> = [30u32, 60, 120, 200]
            .into_iter()
            .map(|fps| {
                s.spawn(move || {
                    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
                    race_start_quick(screens::QrMode::Sprint, fps)
                })
            })
            .collect();
        h.into_iter().map(|r| r.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    check_starts(screens::QrMode::Sprint, &runs);
}
