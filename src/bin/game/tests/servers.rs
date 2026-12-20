//! #766: the Servers screen. Online off leaves the Online tab the original's and opens nothing; online on, the tab is the
//! player's own list: Add server checks and stores an address and never connects, Remove asks first, Refresh asks each
//! listed server once and nothing else does, and every control answers the keyboard, the pad and the mouse.
use super::online_e2e::SERIAL;
use crate::menus::lan_online::LanPage;
use crate::*;
use ob_launcher::launcher::online::{OnlinePrefs, identity_file};
use ob_menus::frontend::screens::{LOBBY_BUTTONS, LOBBY_PACKAGE, Mark, ServersFocus, lobby_field};
use ob_net_proto::query::{Answer, ServerInfo, decode_question, encode_answer};
use ob_pad::pad::host::Btn;
use std::path::PathBuf;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-servers-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A game started with Online on, going by "Ann", whose settings (and `online.txt`) live in `dir`.
fn game_with_online_on(dir: &std::path::Path, stored: &str) -> Game {
    let mut game = Game::new().unwrap();
    let p = OnlinePrefs { on: true, name: "Ann".into(), address: "127.0.0.1".into(), ..Default::default() };
    game.online_play.settings = Some(p.settings(&identity_file(dir)));
    if !stored.is_empty() {
        std::fs::write(dir.join(OnlinePrefs::FILE), stored).unwrap();
    }
    game
}

fn servers(game: &Game) -> &ob_menus::frontend::screens::Servers {
    match &game.mode {
        Mode::Menu(Menu::Servers(s)) => s,
        Mode::Menu(Menu::LanOnline(o)) => o.servers.as_deref().expect("over the list"),
        _ => panic!("not the Servers screen"),
    }
}

fn key(game: &mut Game, k: Key) {
    game.menu_key(k).unwrap();
}

/// Online: "Initializing network ..." first, then its next tick hands over to the Servers screen (#738's flow).
fn open_tab(game: &mut Game) {
    game.act(Action::Online, MenuKind::Main).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::IspConnect(_))), "Initializing network first");
    game.mode = Mode::Menu(Menu::IspConnect(game.now() - ISP_TRY_MS));
    game.menu_tick();
}

fn type_text(game: &mut Game, t: &str) {
    game.lan_online_type(false, Some(t));
}

fn stored(d: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(d.join(OnlinePrefs::FILE))
        .unwrap_or_default()
        .lines()
        .filter(|l| l.starts_with("server "))
        .map(str::to_string)
        .collect()
}

/// Online off (the default): Online is the original's connect screen, then the account login; no list, no socket.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn online_off_the_online_tab_is_the_originals_and_opens_nothing() {
    let before = ob_net::network_attempts_here();
    let mut game = Game::new().unwrap();
    game.act(Action::Online, MenuKind::Main).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::IspConnect(_))));
    for _ in 0..40 {
        game.step_for(1.0 / 60.0).unwrap();
    }
    assert!(matches!(game.mode, Mode::Menu(Menu::EaLogin(..))), "the account login follows as before");
    assert_eq!(ob_net::network_attempts_here(), before, "no socket");
}

/// The empty list says what to do; Add server checks what is typed; a good address is kept in the file in its one
/// form, beside the other choices; a bad, a repeated and a spelled-differently one are refused; nothing connects.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn add_checks_stores_and_never_connects() {
    let d = dir("add");
    let mut game = game_with_online_on(&d, "online on\nname Ann\nrelay off\n");
    let before = ob_net::network_attempts_here();
    open_tab(&mut game);
    assert!(servers(&game).rows.is_empty());
    assert_eq!(servers(&game).panel.focus, ServersFocus::Button(0));
    // Add server → the address box; a name is refused with words, the box stays as it was.
    key(&mut game, Key::Accept);
    assert!(matches!(&game.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == LanPage::Address));
    type_text(&mut game, "play.example:27040");
    key(&mut game, Key::Accept);
    assert!(matches!(game.mode, Mode::Menu(Menu::Dialog(..))), "a refusal dialog");
    key(&mut game, Key::Accept);
    assert!(matches!(&game.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == LanPage::Address && o.field.text == "play.example:27040"));
    for _ in 0.."play.example:27040".len() {
        game.lan_online_type(true, None);
    }
    type_text(&mut game, "203.0.113.5:27040");
    key(&mut game, Key::Accept);
    assert!(matches!(game.mode, Mode::Menu(Menu::Servers(_))), "back on the list");
    assert_eq!(servers(&game).rows.len(), 1);
    assert_eq!(servers(&game).rows[0].addr, "203.0.113.5:27040");
    assert_eq!(stored(&d), vec!["server 203.0.113.5:27040"]);
    let file = std::fs::read_to_string(d.join(OnlinePrefs::FILE)).unwrap();
    assert!(file.contains("name Ann") && file.contains("relay off") && file.contains("online on"), "{file}");
    // The same server spelled another way is refused.
    key(&mut game, Key::Left);
    key(&mut game, Key::Left);
    key(&mut game, Key::Left);
    key(&mut game, Key::Accept);
    type_text(&mut game, "[::ffff:203.0.113.5]:27040");
    key(&mut game, Key::Accept);
    assert!(matches!(game.mode, Mode::Menu(Menu::Dialog(..))));
    key(&mut game, Key::Accept);
    key(&mut game, Key::Back);
    assert_eq!(stored(&d).len(), 1);
    assert_eq!(ob_net::network_attempts_here(), before, "opening the list, adding and refusing opened no socket");
    let _ = std::fs::remove_dir_all(&d);
}

/// Remove asks first: Back keeps the server, the question's Remove takes it out of the list and the file.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn remove_asks_first() {
    let d = dir("remove");
    let mut game = game_with_online_on(&d, "online on\nname Ann\nserver 203.0.113.5:27040\nserver 10.0.0.2:1\n");
    let before = ob_net::network_attempts_here();
    open_tab(&mut game);
    assert_eq!(servers(&game).rows.len(), 2);
    assert_eq!(servers(&game).panel.focus, ServersFocus::Button(3), "a listed server: Connect is focused");
    key(&mut game, Key::Left);
    key(&mut game, Key::Left);
    key(&mut game, Key::Accept);
    assert!(matches!(&game.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == LanPage::Remove));
    key(&mut game, Key::Back);
    assert_eq!(stored(&d).len(), 2, "Back keeps it");
    key(&mut game, Key::Accept);
    key(&mut game, Key::Accept);
    assert_eq!(servers(&game).rows.len(), 1);
    assert_eq!(stored(&d), vec!["server 10.0.0.2:1"]);
    // Remove on an empty list picks nothing.
    let mut empty = game_with_online_on(&dir("remove2"), "");
    open_tab(&mut empty);
    key(&mut empty, Key::Right);
    key(&mut empty, Key::Accept);
    assert!(matches!(empty.mode, Mode::Menu(Menu::Dialog(..))));
    assert_eq!(ob_net::network_attempts_here(), before);
    let _ = std::fs::remove_dir_all(&d);
}

/// A server on loopback that answers the version question as `version` with `name`, `players` of `max`.
fn responder(version: u16, name: &str, players: u16, max: u16) -> (std::net::SocketAddr, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = s.local_addr().unwrap();
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (n, name) = (asked.clone(), name.to_string());
    std::thread::spawn(move || {
        let mut buf = [0u8; 512];
        while let Ok((len, from)) = s.recv_from(&mut buf) {
            if let Ok(q) = decode_question(&buf[..len]) {
                n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let info = ServerInfo { version, features: 0, players, max_players: max, name: Some(name.clone()) };
                if let Some(b) = encode_answer(&Answer { nonce: q.nonce, info }) {
                    let _ = s.send_to(&b, from);
                }
            }
        }
    });
    (addr, asked)
}

/// Refresh asks each listed server once: the rows show the name, players, answer time and the version mark; nothing
/// asked before the press.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn refresh_asks_each_server_once_and_fills_the_rows() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("refresh");
    let (a, asked_a) = responder(ob_net_proto::PROTOCOL_VERSION, "Bayview", 3, 16);
    let (b, asked_b) = responder(ob_net_proto::PROTOCOL_VERSION.wrapping_add(1), "Other", 1, 8);
    let quiet = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let c = quiet.local_addr().unwrap();
    let mut game = game_with_online_on(&d, &format!("online on\nname Ann\nserver {a}\nserver {b}\nserver {c}\n"));
    open_tab(&mut game);
    std::thread::sleep(std::time::Duration::from_millis(200));
    let load = std::sync::atomic::Ordering::SeqCst;
    assert_eq!((asked_a.load(load), asked_b.load(load)), (0, 0), "nothing asked before Refresh");
    key(&mut game, Key::Left);
    key(&mut game, Key::Accept);
    assert!(servers(&game).refreshing);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while servers(&game).refreshing {
        assert!(std::time::Instant::now() < end, "Refresh did not finish");
        game.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let rows = &servers(&game).rows;
    assert_eq!((rows[0].name.as_deref(), rows[0].players, &rows[0].mark), (Some("Bayview"), Some((3, 16)), &Mark::Fits));
    assert!(rows[0].ping_ms.is_some());
    assert!(matches!(&rows[1].mark, Mark::Other(_)));
    assert!(matches!(&rows[2].mark, Mark::NoAnswer(_)));
    assert_eq!(asked_a.load(load), 1, "one question per row");
    // Connect on the other-version row says which side needs the update, and contacts nothing more.
    let before = ob_net::network_attempts_here();
    key(&mut game, Key::Right);
    key(&mut game, Key::Right);
    key(&mut game, Key::Down);
    key(&mut game, Key::Down);
    key(&mut game, Key::Accept);
    assert!(matches!(game.mode, Mode::Menu(Menu::Dialog(..))));
    assert_eq!(ob_net::network_attempts_here(), before);
    drop(quiet);
    let _ = std::fs::remove_dir_all(&d);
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

/// Every button and the list answer the keyboard, the pad and the mouse; the address box takes a paste.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_control_answers_keyboard_pad_and_mouse() {
    let d = dir("inputs");
    let mut game = game_with_online_on(&d, "online on\nname Ann\nserver 203.0.113.5:27040\nserver 10.0.0.2:1\n");
    game.explore(None).unwrap();
    game.platform.pads = ob_pad::pad::host::Host::scripted("0 connect 1 045e 0b12\n");
    let reopen = |game: &mut Game| {
        game.mode = game.servers_open(game.now());
        ticks(game, 2);
    };
    reopen(&mut game);
    // Keyboard: arrows along the buttons and into the list, Enter on a row, Escape back.
    game.key(KeyCode::ArrowLeft, &mut || {}).unwrap();
    assert_eq!(servers(&game).panel.focus, ServersFocus::Button(2));
    game.key(KeyCode::ArrowDown, &mut || {}).unwrap();
    assert_eq!((servers(&game).panel.focus, servers(&game).panel.selected), (ServersFocus::List, 0));
    game.key(KeyCode::Enter, &mut || {}).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::OnlineServer(_))), "Enter on a row: the connect flow");
    game.key(KeyCode::Escape, &mut || {}).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::Servers(_))), "Back from the flow: the list");
    // Pad: left to Add server, Select opens the address box, Back returns.
    reopen(&mut game);
    for _ in 0..3 {
        press(&mut game, Btn::Left);
    }
    press(&mut game, Btn::South);
    assert!(matches!(&game.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == LanPage::Address), "Select on Add server");
    press(&mut game, Btn::East);
    assert!(matches!(game.mode, Mode::Menu(Menu::Servers(_))), "the pad's Back: the list");
    // Paste into the box.
    key(&mut game, Key::Accept);
    game.lan_online_paste("  203.0.113.77:27040\nsecond line");
    assert!(matches!(&game.mode, Mode::Menu(Menu::LanOnline(o)) if o.field.text == "203.0.113.77:27040"));
    key(&mut game, Key::Back);
    // Mouse: over each button it takes the focus; a click on Add server opens the box, on a row selects, again connects.
    reopen(&mut game);
    for (i, &b) in LOBBY_BUTTONS.iter().enumerate() {
        mouse(&mut game, centre(b), false);
        assert_eq!(servers(&game).panel.focus, ServersFocus::Button(i), "the mouse over button {i}");
    }
    mouse(&mut game, centre(LOBBY_BUTTONS[0]), true);
    assert!(matches!(&game.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == LanPage::Address), "a click on Add server");
    key(&mut game, Key::Back);
    reopen(&mut game);
    mouse(&mut game, centre(lobby_field("text", 1)), false);
    assert_eq!((servers(&game).panel.focus, servers(&game).panel.selected), (ServersFocus::List, 1));
    mouse(&mut game, centre(lobby_field("text", 1)), true);
    assert!(matches!(game.mode, Mode::Menu(Menu::OnlineServer(_))), "a click on the selected row");
    assert!(game.online_play.net.is_none());
    let _ = std::fs::remove_dir_all(&d);
}

/// Connect on a listed server hands its address and pin to #768's flow (the key question out, nothing signed in); the
/// flow's Back returns to the list with that server still selected; the server connected to last is preselected.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn connect_reaches_the_key_check_and_back_returns_to_the_list() {
    use crate::menus::online_server::ServerPage;
    let d = dir("connect");
    let cert = "ab".repeat(32);
    let quiet = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let a = quiet.local_addr().unwrap();
    let mut game = game_with_online_on(&d, &format!("online on\nname Ann\nserver 10.0.0.2:1\nserver {a} {cert}\n"));
    std::fs::write(ob_net::server_choice::Remembered::path_in(&d), format!("last {a}\n")).unwrap();
    open_tab(&mut game);
    assert_eq!(servers(&game).panel.selected, 1, "the server connected to last is preselected");
    key(&mut game, Key::Accept);
    let Mode::Menu(Menu::OnlineServer(s)) = &game.mode else { panic!("not the connect flow") };
    assert_eq!((s.server.addr, s.server.cert), (a, Some([0xab; 32])));
    assert!(matches!(s.page, ServerPage::Connecting), "the key question is out");
    key(&mut game, Key::Back);
    assert!(matches!(game.mode, Mode::Menu(Menu::Servers(_))), "Back: the list");
    assert_eq!(servers(&game).current().map(|r| r.addr.clone()), Some(a.to_string()));
    drop(quiet);
    let _ = std::fs::remove_dir_all(&d);
}
