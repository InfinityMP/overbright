//! #769: the Online Main Menu shell. Online off (the default) leaves the Online tab the original's (UI_OLISPConnect,
//! then EA Login) and opens no socket; online on, the tab ends on UI_OLMAIN with only the items that work, a status
//! line, a Logoff question and a way back to the Servers screen when the connection is lost.
use crate::menus::online_main::OnlineMainState;
use crate::*;
use ob_launcher::launcher::online::{OnlinePrefs, identity_file};

fn game_with_online_on(tag: &str) -> Game {
    let d = std::env::temp_dir().join(format!("ob-online-main-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut game = Game::new().unwrap();
    let p = OnlinePrefs { on: true, name: "Ann".into(), address: "127.0.0.1".into(), ..Default::default() };
    game.online_play.settings = Some(p.settings(&identity_file(&d)));
    game
}

fn on_online_main(g: &Game) -> bool {
    matches!(g.mode, Mode::Menu(Menu::Icons(_, MenuKind::OnlineMain)))
}

fn open_online_tab(g: &mut Game) {
    g.act(Action::Online, MenuKind::Main).unwrap();
    assert!(matches!(g.mode, Mode::Menu(Menu::IspConnect(_))), "Online starts with Initializing network");
    g.mode = Mode::Menu(Menu::IspConnect(g.now() - ISP_TRY_MS));
    g.menu_tick();
}

fn enter(g: &mut Game, server: &str, players: Option<u16>) {
    g.mode = g.online_main_enter(OnlineMainState { server: server.into(), players, profile: "ANN".into(), connected: true, link: None });
}

/// Online off: the same screens as master (EA Login after the network screen), no shell state, no socket.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn online_off_the_online_tab_is_the_originals() {
    let before = ob_net::network_attempts_here();
    let mut game = Game::new().unwrap();
    assert!(!game.online_on());
    open_online_tab(&mut game);
    assert!(matches!(game.mode, Mode::Menu(Menu::EaLogin(_, None))), "EA Login follows, as in the original");
    assert!(game.fe.online_main.is_none());
    assert_eq!(ob_net::network_attempts_here(), before, "no socket");
    // The help bar's Logoff on EA Login stays the original's (no question of ours).
    assert!(!on_online_main(&game));
}

/// Online on: the Online tab shows "Initializing network ..." first, then the Servers screen (#766), never EA Login.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn online_on_the_tab_goes_to_the_servers_screen() {
    let mut game = game_with_online_on("tab");
    open_online_tab(&mut game);
    assert!(matches!(game.mode, Mode::Menu(Menu::Servers(_))), "the Servers screen");
    assert!(game.fe.online_main.is_none(), "no shell before a server is entered");
}

/// The shell: only the items that work, Logoff in place of Quit Game, no socket of its own.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_shell_holds_only_items_that_work() {
    let mut game = game_with_online_on("shell");
    let before = ob_net::network_attempts_here();
    enter(&mut game, "203.0.113.5:27040", None);
    assert!(on_online_main(&game));
    let Mode::Menu(Menu::Icons(m, MenuKind::OnlineMain)) = &game.mode else { unreachable!() };
    assert_eq!(m.package, "UI_OLMAIN");
    assert_eq!(m.options.len(), 2);
    assert_eq!(m.options[0].action, Action::ServerLobby, "the Server Lobby's entry (#773)");
    assert_eq!(m.options[1].action, Action::Options, "only items that work");
    let (mask, _) = game.help_screen().expect("the help bar is up");
    assert_eq!(mask & 3, 2, "Logoff, not Quit Game");
    assert_ne!(mask & 0x400, 0, "Back");
    assert_eq!(ob_net::network_attempts_here(), before, "the shell opens no socket");
    assert_eq!(game.online_main_status().as_deref(), Some("203.0.113.5:27040"));
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_status_line_names_the_server_and_its_players() {
    let mut game = game_with_online_on("status");
    enter(&mut game, "Test Track", Some(7));
    assert_eq!(game.online_main_status().as_deref(), Some("Test Track - 7 players online"));
    game.online_main_note_players(12);
    assert_eq!(game.online_main_status().as_deref(), Some("Test Track - 12 players online"));
    enter(&mut game, "Test Track", None);
    assert_eq!(game.online_main_status().as_deref(), Some("Test Track"));
    // The status line is drawn on the screen.
    assert!(!ob_menus::frontend::screens::online_main_status_quads(&game.game_data.assets, "Test Track").is_empty());
    let plain = game.menu_quads(game.now()).len();
    enter(&mut game, "A much longer server name here", Some(100));
    let none_chosen = game.menu_quads(game.now()).len();
    assert!(plain != none_chosen, "the status line is drawn: {plain} vs {none_chosen}");
}

/// Back asks the Logoff question with No focused; No stays, Yes leaves for the main menu and drops the state.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn back_asks_the_logoff_question() {
    let mut game = game_with_online_on("logoff");
    enter(&mut game, "S", Some(1));
    game.menu_key(Key::Back).unwrap();
    assert!(matches!(&game.mode, Mode::Menu(Menu::Dialog(d, _)) if d.selected == 1), "No focused");
    game.menu_key(Key::Accept).unwrap();
    assert!(on_online_main(&game) && game.fe.online_main.is_some(), "No stays");
    game.menu_key(Key::Back).unwrap();
    game.menu_key(Key::Left).unwrap();
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::Main))));
    game.menu_tick();
    assert!(game.fe.online_main.is_none());
}

/// Options opens UI_OptionsMain and its Back returns here, not to the main menu.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn options_return_to_the_online_main_menu() {
    let mut game = game_with_online_on("options");
    enter(&mut game, "S", None);
    // The Server Lobby's item is first (#773); Options is the last. Accept plays the strip's FORWARD first; the
    // option's action runs on its end.
    game.menu_key(Key::Right).unwrap();
    game.menu_key(Key::Accept).unwrap();
    game.icon_forward_finish();
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::Options))), "UI_OptionsMain");
    game.menu_key(Key::Back).unwrap();
    assert!(on_online_main(&game), "back on the Online Main Menu");
    assert!(game.fe.online_main.is_some());
}

/// A lost connection leaves the screen for the Servers screen's place with a message that names the server.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_lost_connection_returns_with_a_message() {
    let mut game = game_with_online_on("lost");
    enter(&mut game, "Test Track", Some(3));
    game.menu_tick();
    assert!(on_online_main(&game), "nothing happens while the connection holds");
    game.online_main_connection_lost();
    game.menu_tick();
    let Mode::Menu(Menu::Dialog(d, _)) = &game.mode else { panic!("the notice") };
    assert!(d.text.contains("Test Track") && d.text.contains("lost"), "{:?}", d.text);
    assert_eq!(d.buttons.len(), 1);
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::Servers(_))), "OK returns to the Servers screen");
    game.menu_tick();
    assert!(game.fe.online_main.is_none(), "the screen's state is gone");
}
