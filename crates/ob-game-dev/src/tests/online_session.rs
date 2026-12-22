//! #745: one online session, from the launcher's Play or the game's LAN tab. Each entry shows the other's session and
//! cannot start a second; online off opens nothing and the LAN tab is the original's; no socket opens before the player
//! acts in the tab.
use super::online_e2e::{SERIAL, play_until};
use crate::menus::lan_online::LanPage;
use ob_online::net::{Link, OnlineConfig};
use crate::online_session::{StartError, TEST_PORT};
use crate::*;
use ob_launcher::launcher::online::{OnlinePrefs, identity_file, session_file, start_env};
use ob_net::session::{Entry, Kind, Room, Settings};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-online-session-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The launcher's Online page with a host chosen, and the settings the game it starts reads back.
fn host_prefs() -> OnlinePrefs {
    OnlinePrefs {
        on: true,
        name: "Ann".into(),
        mode: ob_launcher::launcher::online::Mode::Host,
        address: "127.0.0.1".into(),
        ..Default::default()
    }
}

fn get(v: &[(String, String)]) -> impl Fn(&str) -> Option<String> + '_ {
    move |k| v.iter().find(|(n, _)| n == k).map(|(_, x)| x.clone())
}

fn menu_key(game: &mut Game, key: Key) {
    game.menu_key(key).unwrap();
}

fn on_the_lan_tab(game: &mut Game) {
    game.mode = Mode::Menu(Menu::LanServers(0.0, false));
}

fn lan(game: &Game) -> &crate::menus::lan_online::LanOnline {
    match &game.mode {
        Mode::Menu(Menu::LanOnline(l)) => l,
        _ => panic!("the LAN tab's online dialog is not up"),
    }
}

/// A game that was started with Online on (the launcher's variables, no room).
fn game_with_online_on(dir: &std::path::Path) -> Game {
    let mut game = Game::new().unwrap();
    let p = host_prefs();
    let settings: Settings = p.settings(&identity_file(dir));
    game.online_play.settings = Some(settings);
    // The first-use notice has its own test below; the other tests start sessions.
    game.online_play.notice_seen = true;
    game
}

/// Online off (the default): the LAN tab is the original's. Accept on the finished list does nothing, and nothing
/// opens, whatever is pressed.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn online_off_leaves_the_lan_tab_the_originals_and_opens_nothing() {
    let before = ob_net::network_attempts_here();
    let mut game = Game::new().unwrap();
    assert!(!game.online_on() && game.online_play.net.is_none() && game.online_play.settings.is_none());
    on_the_lan_tab(&mut game);
    for k in [Key::Accept, Key::Accept, Key::Down, Key::Accept, Key::Back] {
        menu_key(&mut game, k);
        for _ in 0..3 {
            game.step_for(1.0 / 60.0).unwrap();
        }
    }
    assert!(!matches!(game.mode, Mode::Menu(Menu::LanOnline(_))), "no online dialog");
    assert_eq!(ob_net::network_attempts_here(), before, "no socket was opened");
    assert!(game.online_play.net.is_none() && game.online_session_view().is_none());
    // The variables of an off launcher are empty: the game reads no settings.
    assert!(Settings::from_vars(|_| None).is_none());
}

/// Online on but nothing chosen: no socket opens when the tab opens, nor when its dialog does; only Host Game or Join
/// Game (the player's act) makes one.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn with_online_on_no_socket_opens_until_the_player_acts() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("quiet");
    let mut game = game_with_online_on(&d);
    let before = ob_net::network_attempts_here();
    on_the_lan_tab(&mut game);
    menu_key(&mut game, Key::Accept); // the finished list: Accept opens the dialog
    assert_eq!(lan(&game).page, LanPage::Choose);
    for _ in 0..30 {
        game.step_for(1.0 / 60.0).unwrap();
    }
    menu_key(&mut game, Key::Down); // Join Game
    menu_key(&mut game, Key::Back);
    assert_eq!(ob_net::network_attempts_here(), before, "the tab and its dialog open no socket");
    assert!(game.online_play.net.is_none() && session_file(&identity_file(&d)).current().is_none());
    let _ = std::fs::remove_dir_all(&d);
}

/// The game menu starts a session; the launcher shows it and cannot start a second (its Play gets no room); the game
/// cannot start another either; Leave frees it, and then the launcher's Play claims it and the game menu is refused.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn each_entry_shows_the_others_session_and_cannot_start_a_second() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("both");
    let id = identity_file(&d);
    TEST_PORT.with(|c| c.set(Some(0)));
    let mut game = game_with_online_on(&d);
    // The game menu hosts.
    on_the_lan_tab(&mut game);
    menu_key(&mut game, Key::Accept);
    assert_eq!(lan(&game).page, LanPage::Choose);
    menu_key(&mut game, Key::Accept); // Host Game
    assert_eq!(lan(&game).page, LanPage::InGame, "{:?}", lan(&game).notice);
    assert!(game.online_play.net.as_ref().is_some_and(|n| n.code.is_some()), "{:?} {:?}", lan(&game).notice, game.online_play.notice_text());
    // The launcher sees it ...
    let held = session_file(&id).current().expect("the launcher reads the game's session");
    assert_eq!((held.entry, held.kind, held.pending), (Entry::Game, Kind::Host, false));
    // ... and cannot start a second: its Play gets the game without a room, and the holder named.
    let (env, busy) = start_env(&host_prefs(), &id);
    assert!(busy.as_ref().is_some_and(|b| b.0.entry == Entry::Game));
    assert!(env.iter().all(|(k, _)| k != "OVERBRIGHT_ONLINE_HOST" && k != "OVERBRIGHT_ONLINE_JOIN"));
    assert!(busy.unwrap().to_string().contains("game menu"));
    // The game cannot start a second either, from the menu's own function.
    assert!(matches!(game.online_session_start(Room::Host), Err(StartError::Busy(_))));
    // Leave (the first button on the page).
    menu_key(&mut game, Key::Accept);
    assert!(game.online_play.net.is_none() && session_file(&id).current().is_none(), "left: nothing is held");
    assert_eq!(lan(&game).page, LanPage::Choose);
    // The launcher's Play now claims the session for its game; the game reads the room and adopts the claim.
    let (env, busy) = start_env(&host_prefs(), &id);
    assert!(busy.is_none());
    assert!(session_file(&id).current().is_some_and(|i| i.entry == Entry::Launcher && i.pending));
    // The menu shows it, and cannot start another.
    on_the_lan_tab(&mut game);
    menu_key(&mut game, Key::Accept);
    assert_eq!(lan(&game).page, LanPage::InGame, "the launcher's claim is shown");
    assert!(matches!(game.online_session_start(Room::Host), Err(StartError::Busy(_))));
    // The game it started: the same variables, the same function.
    let mut vars = env.clone();
    vars.push(("OVERBRIGHT_ONLINE_PORT".into(), "0".into()));
    let cfg = OnlineConfig::from_vars(get(&vars)).expect("a room").expect("usable");
    game.online_play.settings = Settings::from_vars(get(&vars));
    game.online_session_begin(Entry::Launcher, cfg).expect("the launcher's claim is adopted");
    let held = session_file(&id).current().unwrap();
    assert_eq!((held.entry, held.pending, held.pid), (Entry::Launcher, false, std::process::id()));
    assert!(game.online_play.net.as_ref().is_some_and(|n| n.code.is_some()));
    // Now the game menu is refused, and says who holds it.
    let Err(StartError::Busy(b)) = game.online_session_start(Room::Host) else { panic!("a second session was started") };
    assert!(b.to_string().contains("launcher"), "{b}");
    // The game ending lets go.
    game.online_session_leave();
    assert!(session_file(&id).current().is_none());
    TEST_PORT.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&d);
}

/// Join Game from the menu: the code box takes the typed code (keyboard), the session joins and the launcher shows it.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_lan_tab_joins_by_a_typed_code() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("join");
    let id = identity_file(&d);
    let mut s = ob_server::Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    // Any free port for the LAN discovery answers: a fixed 27021 would meet other test runs here.
    s.discovery = Some(0);
    s.config.countdown_us = 600_000;
    s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
    let server = s.start().expect("server");
    let code = server.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST)).to_text();
    let mut game = game_with_online_on(&d);
    on_the_lan_tab(&mut game);
    menu_key(&mut game, Key::Accept);
    menu_key(&mut game, Key::Down); // Join Game
    menu_key(&mut game, Key::Accept);
    assert_eq!(lan(&game).page, LanPage::Code);
    // A wrong code starts nothing and says so.
    game.key_down(KeyCode::KeyA, Some("nonsense"), false);
    menu_key(&mut game, Key::Accept); // Enter in the box joins
    assert!(game.online_play.net.is_none() && session_file(&id).current().is_none());
    assert_eq!(lan(&game).page, LanPage::Code);
    assert!(lan(&game).notice.is_some());
    // The reason is a sentence and the code typed stays in view under it.
    let said = game.lan_online_dialog(lan(&game), 0.0).text;
    let (why, code_line) = said.split_once('^').expect("two lines");
    assert!(why.starts_with(char::is_uppercase) && why.ends_with('.'), "{said}");
    assert!(code_line.to_lowercase().contains("nonsense"), "{said}");
    // Back to the box, erase, type the right one.
    menu_key(&mut game, Key::Up);
    for _ in 0..20 {
        game.key_down(KeyCode::Backspace, None, false);
    }
    assert!(lan(&game).field.text.is_empty());
    game.key_down(KeyCode::KeyA, Some(&code), false);
    assert_eq!(lan(&game).field.text, code, "the box takes the code as typed");
    menu_key(&mut game, Key::Accept); // Join
    assert_eq!(lan(&game).page, LanPage::InGame, "{:?}", lan(&game).notice);
    let held = session_file(&id).current().expect("shown to the launcher");
    assert_eq!((held.entry, held.kind), (Entry::Game, Kind::Join));
    let mut none = super::online_e2e::Bot::join("Bot", &server.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST)), 1);
    assert!(play_until(&mut game, &mut none, 30.0, |g, _| g.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online)));
    // Leaving frees the session.
    menu_key(&mut game, Key::Accept);
    assert!(session_file(&id).current().is_none());
    drop(none);
    server.stop();
    std::thread::sleep(Duration::from_millis(50));
    let _ = std::fs::remove_dir_all(&d);
}

/// The paste and the on-screen keys are the setting's: off, Ctrl+V and Tab do nothing in the code box (typing works);
/// on, they paste and show the keys, and Done leaves the box.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_code_box_follows_the_on_screen_keys_and_paste_setting() {
    use crate::input::TEST_CLIPBOARD;
    let d = dir("keys");
    let mut game = game_with_online_on(&d);
    on_the_lan_tab(&mut game);
    menu_key(&mut game, Key::Accept);
    menu_key(&mut game, Key::Down);
    menu_key(&mut game, Key::Accept);
    TEST_CLIPBOARD.with(|c| *c.borrow_mut() = Some(" k7q2-9xmb\n rt47-ab ".into()));
    // Off.
    game.platform.keys.insert(KeyCode::ControlLeft);
    game.key_down(KeyCode::KeyV, None, false);
    game.platform.keys.remove(&KeyCode::ControlLeft);
    game.key_down(KeyCode::Tab, None, false);
    assert!(lan(&game).field.text.is_empty() && lan(&game).field.keys.is_none(), "setting off: the original's rules");
    game.key_down(KeyCode::KeyK, Some("k7"), false);
    assert_eq!(lan(&game).field.text, "k7", "typing works");
    // On.
    game.settings.enh.pad.text_entry = true;
    game.platform.keys.insert(KeyCode::ControlLeft);
    game.key_down(KeyCode::KeyV, None, false);
    game.platform.keys.remove(&KeyCode::ControlLeft);
    assert_eq!(lan(&game).field.text, "k7k7q2-9xmbrt47-ab");
    game.key_down(KeyCode::Tab, None, false);
    assert!(lan(&game).field.keys.is_some());
    // Disallowed characters never reach the box.
    game.key_down(KeyCode::KeyA, Some("<>!"), false);
    assert_eq!(lan(&game).field.text, "k7k7q2-9xmbrt47-ab");
    menu_key(&mut game, Key::Back); // hides the keys
    assert!(lan(&game).field.keys.is_none());
    TEST_CLIPBOARD.with(|c| *c.borrow_mut() = None);
    let _ = std::fs::remove_dir_all(&d);
}

/// #746: the first host or join of a profile is held back by the privacy notice (the online guide's text, in the dialog
/// look); Back starts and stores nothing; Continue stores the mark for that profile and goes on; the profile sees it
/// once, another profile sees it again; with online off it is never due and nothing is stored.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_privacy_notice_shows_once_per_profile_before_the_first_host_or_join() {
    use ob_formats::formats::native_save as ns;
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let profile = |name: &str| {
        let mut s = ns::NativeSave { payload: vec![0; ns::PAYLOAD_LEN] };
        s.set_name(name);
        ob_menus::frontend::profiles::set_current(name, s);
    };
    let d = dir("notice");
    TEST_PORT.with(|c| c.set(Some(0)));
    // Online off: never due, nothing stored. (Game::new puts the test in its own data folder: the root is read after.)
    let mut off = Game::new().unwrap();
    let root = ob_assets::mod_packs::sidecar::root();
    profile("ANN");
    assert!(!off.lan_notice_due());
    on_the_lan_tab(&mut off);
    menu_key(&mut off, Key::Accept);
    assert!(!matches!(off.mode, Mode::Menu(Menu::LanOnline(_))));
    assert!(!ob_net::privacy::seen_in(&root, "ANN") && !ob_net::privacy::path_in(&root, "ANN").exists());
    // Online on: Host Game shows the notice first, with the guide's words, and starts nothing.
    let mut game = game_with_online_on(&d);
    game.online_play.notice_seen = false;
    profile("ANN");
    assert!(game.lan_notice_due());
    on_the_lan_tab(&mut game);
    menu_key(&mut game, Key::Accept);
    menu_key(&mut game, Key::Accept); // Host Game
    assert_eq!(lan(&game).page, LanPage::Notice);
    let text = game.lan_online_dialog(lan(&game), 0.0).text.clone();
    assert_eq!(text, ob_net::privacy::WHAT_OTHERS_CAN_SEE);
    assert!(game.online_play.net.is_none() && session_file(&identity_file(&d)).current().is_none(), "nothing started");
    // Back: nothing stored, the choice again.
    menu_key(&mut game, Key::Back);
    assert_eq!(lan(&game).page, LanPage::Choose);
    assert!(!ob_net::privacy::seen_in(&root, "ANN"), "Back stores nothing");
    // A join asks too, and Back returns to the code.
    menu_key(&mut game, Key::Down);
    menu_key(&mut game, Key::Accept);
    game.lan_online_paste("K7Q2-9XMB-RT47-AB");
    menu_key(&mut game, Key::Accept); // Join
    assert_eq!(lan(&game).page, LanPage::Notice);
    menu_key(&mut game, Key::Back);
    assert_eq!(lan(&game).page, LanPage::Code);
    assert_eq!(lan(&game).field.text, "K7Q2-9XMB-RT47-AB");
    // Host again, Continue: the mark is kept and the game is hosted.
    menu_key(&mut game, Key::Back);
    menu_key(&mut game, Key::Up);
    menu_key(&mut game, Key::Accept); // Host Game
    assert_eq!(lan(&game).page, LanPage::Notice);
    menu_key(&mut game, Key::Accept); // Continue
    assert_eq!(lan(&game).page, LanPage::InGame, "{:?}", lan(&game).notice);
    assert!(ob_net::privacy::seen_in(&root, "ANN") && !ob_net::privacy::seen_in(&root, "BOB"));
    menu_key(&mut game, Key::Accept); // Leave Game
    // The profile sees it once: the next Host Game starts at once ...
    game.online_play.notice_seen = false;
    assert!(!game.lan_notice_due());
    menu_key(&mut game, Key::Accept);
    assert_eq!(lan(&game).page, LanPage::InGame);
    menu_key(&mut game, Key::Accept);
    // ... another profile sees it again.
    profile("BOB");
    assert!(game.lan_notice_due());
    menu_key(&mut game, Key::Accept);
    assert_eq!(lan(&game).page, LanPage::Notice);
    let _ = std::fs::remove_dir_all(&d);
}
