//! #764: internet lobbies in the LAN tab. With a lobby server set up (and only then) the list also shows the server's
//! games, Create Game offers "Play On: Server", Join Game joins a listed game and Join code takes the server's own ten
//! character code; a server that cannot be reached or refuses is told in words and nothing is made elsewhere instead;
//! with no lobby server (the default) the tab, its rows and its sockets are #747's. The server is a real `ob-server`
//! with game rooms on, in this process, on loopback.
use super::Wait;
use super::lan_create::{create_with, dir, key, page, quiet_port, until};
use super::online_e2e::SERIAL;
use ob_online::lan::TEST_DISCOVERY;
use crate::menus::lan_online::LanPage;
use crate::*;
use ob_launcher::launcher::online::{OnlinePrefs, identity_file};
use ob_menus::frontend::options::RowId;
use ob_menus::frontend::screens::LanLobby;
use ob_net_proto::game_code::GameCode;
use ob_net_proto::Access;
use std::time::{Duration, Instant};

/// A lobby server with game rooms on loopback, with every track `game` has; its join code (address and certificate).
fn server(game: &Game) -> (ob_server::ServerHandle, String) {
    server_as(game, false)
}

/// [`server`]; with `real_hello` it closes a connection that joins no room after the product's own time (5 s). Its
/// connections keep the tests' patience: a stopped test process must not lose the host's room.
fn server_as(game: &Game, real_hello: bool) -> (ob_server::ServerHandle, String) {
    let mut s = ob_server::Server::new("127.0.0.1:0".parse().unwrap());
    s.discovery = None;
    // Every game here is one address: the server's per-address cap (8) is for real players' separate addresses.
    s.max_per_ip = 64;
    s.limits = ob_net::Limits { handshake_burst: 400, handshakes_per_minute: 600, ..Default::default() };
    s.config = ob_server::ServerConfig {
        game_rooms: true,
        tracks: Some(game.online_track_table()),
        max_rooms: 8,
        // One address makes every game here: the limits are for real players' separate addresses.
        game_limits: ob_server::GameLimits { per_addr: 8, create_burst: 32, creates_per_minute: 32, ..Default::default() },
        ..ob_server::ServerConfig::default()
    };
    s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
    if real_hello {
        s.config.hello_timeout_us = ob_server::ServerConfig::default().hello_timeout_us;
    }
    let h = s.start().expect("the server starts");
    let text = ob_net::JoinCode::new(h.local_addr(), h.fingerprint()).to_text();
    (h, text)
}

/// A game with Online on, going by `name`, naming `lobby_server` (empty: none) as its lobby server; the LAN tab opened
/// and its searches done.
fn in_lobby(d: &std::path::Path, name: &str, lobby_server: &str) -> Game {
    let mut game = Game::new().unwrap();
    let p = OnlinePrefs { on: true, name: name.into(), address: "127.0.0.1".into(), ..Default::default() };
    let mut settings = p.settings(&identity_file(d));
    settings.lobby_server = lobby_server.into();
    game.online_play.settings = Some(settings);
    TEST_DISCOVERY.with(|c| c.set(Some(quiet_port())));
    game.act(Action::Lan, MenuKind::Main).unwrap();
    searched(&mut game);
    game
}

fn searched(game: &mut Game) {
    until(game, "the searches", |g| g.online_play.lan_search.is_none() && g.online_play.browse.is_none());
}

fn lobby(game: &Game) -> &LanLobby {
    match &game.mode {
        Mode::Menu(Menu::LanLobby(l)) => l,
        Mode::Menu(Menu::LanOnline(o)) => o.lobby.as_deref().expect("a dialog over the lobby"),
        _ => panic!("not the lobby"),
    }
}

fn game_focus(g: &Game) -> String {
    format!("{:?}", lobby(g).panel.focus)
}

/// What a stuck screen shows, for a failing test's message.
fn what_is_up(g: &Game) -> String {
    let link = g.online_play.net.as_ref().map(|n| format!("{:?}", n.link));
    match &g.mode {
        Mode::Menu(Menu::Dialog(d, _)) => format!("dialog {:?}; link {link:?}", d.text),
        Mode::Menu(Menu::LanOnline(o)) => format!("lan dialog page {:?}; link {link:?}", o.page),
        Mode::Menu(Menu::QrOptions(_)) => format!("options; link {link:?}"),
        _ => format!("other screen; link {link:?}"),
    }
}

fn in_room(game: &Game) -> bool {
    matches!(game.mode, Mode::Menu(Menu::LanRoom(_)))
}

fn settle(g: &mut Game, ms: u64) {
    let t = Instant::now();
    until(g, "a moment", |_| t.elapsed() >= Duration::from_millis(ms));
}

/// The first-use notice (when it shows) confirmed.
fn continue_notice(game: &mut Game) {
    if page(game) == Some(LanPage::Notice) {
        key(game, Key::Accept);
    }
}

/// Create Game on the server from the lobby; ends in the room.
fn create_on_server(game: &mut Game, name: &str, by_code: bool) {
    create_with(game, Some(name), screens::QrMode::Circuit, by_code, true, 4);
    let mut end = Wait::secs(10);
    while !in_room(game) {
        assert!(!end.out(), "no room: {}", what_is_up(game));
        game.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    until(game, "the room's state", |g| g.online_play.net.as_ref().is_some_and(|n| n.room.is_some()));
}

/// The lobby after the room's own Back (the session ends).
fn leave_room(game: &mut Game) {
    key(game, Key::Back);
    key(game, Key::Left);
    key(game, Key::Accept);
    game.step_for(1.0 / 60.0).unwrap();
}

/// No lobby server (the default with Online on): no look-up starts, Create Game has no "Play On" row, and the list is
/// the network's only; with Online off the tab opens no socket at all.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn without_a_lobby_server_the_tab_is_the_networks_only() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("none");
    let before = ob_net::network_attempts_here();
    let mut off = Game::new().unwrap();
    off.act(Action::Lan, MenuKind::Main).unwrap();
    assert!(off.online_play.browse.is_none());
    assert_eq!(ob_net::network_attempts_here(), before, "online off: no socket");
    let mut game = in_lobby(&d, "Ann", "");
    assert!(game.online_play.browse.is_none() && game.online_play.server_failed.is_none());
    assert!(!game.lan_server_offered());
    key(&mut game, Key::Accept);
    continue_notice(&mut game);
    key(&mut game, Key::Accept);
    // Race Mode Select (Circuit first), Track Select, Race Mode Options: the rows of #748, no "Play On".
    key(&mut game, Key::Accept);
    until(&mut game, "Track Select", |g| matches!(g.mode, Mode::Menu(Menu::QuickRace(_))));
    key(&mut game, Key::Accept);
    let Mode::Menu(Menu::QrOptions(o)) = &game.mode else { panic!("Race Mode Options") };
    let r = game.settings.qr[ob_menus::frontend::quick_race::race_type(o.mode)];
    let rows: Vec<RowId> = o.rows(&game.game_data.career, &r, true).iter().map(|r| r.id).collect();
    assert_eq!(rows.first(), Some(&RowId::LobbyAccess));
    assert!(!rows.contains(&RowId::LobbyWhere));
    assert!(game.online_play.net.is_none());
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&d);
}

/// A game created on the server is listed in another game's lobby, joined from the list, left, and the room closes
/// with its last player; a game made with a join code shows its lock, never its code, and is joined with the code
/// shown in the host's room; a wrong code is told, and a typo is caught before anything is sent.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_game_is_created_on_the_server_listed_and_joined_from_the_list_and_by_code() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dh, dg) = (dir("srv-host"), dir("srv-guest"));
    let probe = Game::new().unwrap();
    let (_server, code) = server(&probe);
    drop(probe);
    let mut host = in_lobby(&dh, "Ann", &code);
    assert!(host.lan_server_offered());
    assert!(lobby(&host).rows.is_empty() && lobby(&host).notice.is_none(), "an empty server: an empty list");
    create_on_server(&mut host, "Ann's game", false);
    {
        let n = host.online_play.net.as_ref().unwrap();
        assert!(n.on_server && n.is_host() && n.server().is_none(), "the server hosts it, not this game");
        assert_eq!(n.lobby().map(|l| l.setup.name.as_str()), Some("Ann's game"));
        assert_eq!(n.lobby().map(|l| l.setup.access), Some(Access::Open));
    }

    // Another game's lobby lists it (from the server) and joins it from the list.
    let mut guest = in_lobby(&dg, "Bob", &code);
    let rows = lobby(&guest).rows.clone();
    assert_eq!(rows.len(), 1, "{:?}", lobby(&guest).notice);
    assert!(rows[0].game.is_some() && rows[0].addr.is_none() && !rows[0].locked);
    assert_eq!((rows[0].name.as_str(), rows[0].racers, rows[0].max_players), ("Ann's game", 1, 4));
    assert!(rows[0].ping_ms.is_some() && !rows[0].course.is_empty());
    key(&mut guest, Key::Down);
    key(&mut guest, Key::Accept);
    continue_notice(&mut guest);
    until(&mut guest, "the room", in_room);
    until(&mut guest, "the room's state", |g| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2));
    until(&mut host, "the guest in the room", |g| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2));
    assert!(!guest.online_play.net.as_ref().unwrap().is_host());

    // Both leave: the server's game ends, and the list is empty again.
    leave_room(&mut guest);
    leave_room(&mut host);
    assert!(host.online_play.net.is_none() && guest.online_play.net.is_none());
    settle(&mut guest, 300);
    key(&mut guest, Key::Right);
    key(&mut guest, Key::Right);
    key(&mut guest, Key::Accept); // Refresh
    searched(&mut guest);
    assert!(lobby(&guest).rows.is_empty(), "a game ends with its room");

    // A game with a join code: listed locked, joined with the code the host's room shows.
    create_on_server(&mut host, "Code game", true);
    let shown = host.lan_room_view().join_code.expect("the host's room shows the server's code");
    assert!(GameCode::parse(&shown).is_ok(), "{shown}");
    settle(&mut guest, 2200); // the server asks one list a connection every 2 s; its tick publishes the new game
    key(&mut guest, Key::Accept); // Refresh again
    searched(&mut guest);
    assert_eq!(lobby(&guest).rows.len(), 1, "{:?} {:?}", lobby(&guest).notice, game_focus(&guest));
    assert!(lobby(&guest).rows[0].locked, "its lock, not its code");
    // A typo is caught before anything goes to the server.
    let typo = { let mut t: Vec<char> = shown.chars().collect(); t.swap(0, 1); if t[0] == t[1] { t.swap(1, 2); } t.into_iter().collect::<String>() };
    let tries_before = ob_net::network_attempts_here();
    key(&mut guest, Key::Up);
    key(&mut guest, Key::Up);
    for _ in 0..3 { key(&mut guest, Key::Right); }
    key(&mut guest, Key::Accept); // Join code
    assert_eq!(page(&guest), Some(LanPage::Code));
    guest.key_down(KeyCode::KeyA, Some(&typo), false);
    key(&mut guest, Key::Accept); // Join
    assert_eq!(page(&guest), Some(LanPage::Code), "still on the box");
    match &guest.mode {
        Mode::Menu(Menu::LanOnline(o)) => assert!(o.notice.as_deref().is_some_and(|n| n.contains("typo")), "{:?}", o.notice),
        _ => unreachable!(),
    }
    assert_eq!(ob_net::network_attempts_here(), tries_before, "nothing was sent for a typo");
    // A code nobody has: the server's words over the lobby, no room.
    let nobody = GameCode::new(0x1234_5678).unwrap().text();
    key(&mut guest, Key::Up); // back into the box
    for _ in 0..40 { guest.key_down(KeyCode::Backspace, None, false); }
    guest.key_down(KeyCode::KeyA, Some(&nobody), false);
    key(&mut guest, Key::Accept); // Join
    until(&mut guest, "the refusal", |g| matches!(g.mode, Mode::Menu(Menu::Dialog(..))));
    match &guest.mode {
        Mode::Menu(Menu::Dialog(d, _)) => assert!(d.text.contains("not on the server"), "{}", d.text),
        _ => unreachable!(),
    }
    assert!(guest.online_play.net.is_none(), "the session was given back");
    key(&mut guest, Key::Accept); // OK: the lobby
    assert!(matches!(guest.mode, Mode::Menu(Menu::LanLobby(_))));
    // The right code joins.
    for _ in 0..3 { key(&mut guest, Key::Right); }
    key(&mut guest, Key::Accept);
    guest.key_down(KeyCode::KeyA, Some(&shown.to_lowercase().replace('-', "")), false);
    key(&mut guest, Key::Accept); // Join
    until(&mut guest, "the room", in_room);
    until(&mut host, "the guest", |g| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2));

    // The host's Start counts down on both games on the same server countdown, released on a tick.
    guest.online_lobby_ready(true);
    until(&mut host, "the guest ready", |g| g.lan_room_view().can_start);
    host.online_lobby_start();
    until(&mut guest, "the countdown", |g| g.online_lobby_countdown().is_some());
    until(&mut host, "the countdown", |g| g.online_lobby_countdown().is_some());
    assert_eq!(
        host.online_lobby_countdown().map(|c| c.number),
        guest.online_lobby_countdown().map(|c| c.number),
        "one countdown, the server's"
    );
    guest.online_session_leave();
    host.online_session_leave();
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&dh);
    let _ = std::fs::remove_dir_all(&dg);
}

/// A lobby server that does not answer: the list says so (the network's games stay), and Create Game on it ends in a
/// dialog that says no game was made on this network instead; the session is given back and no server of this game's
/// ever starts.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_unreachable_server_is_told_and_nothing_is_made_elsewhere() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("srv-down");
    let dead = ob_net::JoinCode::new(format!("127.0.0.1:{}", quiet_port()).parse().unwrap(), [3; ob_net::FINGERPRINT_LEN]).to_text();
    let mut game = Game::new().unwrap();
    let p = OnlinePrefs { on: true, name: "Ann".into(), address: "127.0.0.1".into(), ..Default::default() };
    let mut settings = p.settings(&identity_file(&d));
    settings.lobby_server = dead;
    game.online_play.settings = Some(settings);
    TEST_DISCOVERY.with(|c| c.set(Some(quiet_port())));
    game.act(Action::Lan, MenuKind::Main).unwrap();
    let mut end = Wait::secs(45);
    while game.online_play.browse.is_some() || game.online_play.lan_search.is_some() {
        assert!(!end.out(), "the look-up never ended");
        game.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(lobby(&game).notice.as_deref().is_some_and(|n| n.contains("could not be listed")), "{:?}", lobby(&game).notice);
    create_with_no_wait(&mut game);
    let mut end = Wait::secs(45);
    while !matches!(game.mode, Mode::Menu(Menu::Dialog(..))) {
        assert!(!end.out(), "no failure dialog: {}", what_is_up(&game));
        game.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    match &game.mode {
        Mode::Menu(Menu::Dialog(d, _)) => {
            assert!(d.text.contains("could not be reached") && d.text.contains("on this network instead"), "{}", d.text)
        }
        _ => unreachable!(),
    }
    assert!(game.online_play.net.is_none() && game.online_session_view().is_none(), "the claim was given back");
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&d);
}

/// Create Game on the server, up to the final Continue (the room never opens).
fn create_with_no_wait(game: &mut Game) {
    create_with(game, None, screens::QrMode::Circuit, false, true, 4);
}

/// The server closes a connection that said hello and never joined a room after its hello timeout (about 5 s). The
/// lobby's look-up therefore never sits on a connection: each Refresh opens its own, asks, takes the list and closes it.
/// A lobby kept open for over 30 s, refreshed every few seconds, lists the server's game every time, with no notice,
/// while the host's own room connection (joined) lives on through it all.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_lobby_browsing_for_over_thirty_seconds_keeps_listing() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dh, dg) = (dir("srv-long-host"), dir("srv-long-guest"));
    let probe = Game::new().unwrap();
    // The server's own hello timeout is what the test looks at.
    let (_server, code) = server_as(&probe, true);
    drop(probe);
    let mut host = in_lobby(&dh, "Ann", &code);
    create_on_server(&mut host, "Long game", false);
    let mut guest = in_lobby(&dg, "Bob", &code);
    assert_eq!(lobby(&guest).rows.len(), 1, "{:?}", lobby(&guest).notice);
    key(&mut guest, Key::Right);
    key(&mut guest, Key::Right); // the focus on Refresh
    // A fixed number of looks, not "as many as fit in 35 s": each look waits at least 7 s of the server's own real
    // clock (its hello timeout cannot be simulated), so six looks always span 42 s however slow the machine is. Counting
    // looks inside a wall-clock window made a loaded machine fit fewer than five.
    const LOOKS: usize = 6;
    let start = Instant::now();
    let mut looks = 0;
    while looks < LOOKS {
        settle(&mut guest, 7000);
        settle(&mut host, 0);
        key(&mut guest, Key::Accept); // Refresh
        searched(&mut guest);
        assert_eq!(lobby(&guest).rows.len(), 1, "look {looks} at {:?}: {:?}", start.elapsed(), lobby(&guest).notice);
        assert!(lobby(&guest).notice.is_none() && guest.online_play.browse.is_none(), "the look-up's connection is closed");
        looks += 1;
    }
    assert!(start.elapsed() >= Duration::from_secs(35), "the browse outlived the server's hello timeout many times over");
    assert!(host.online_play.net.as_ref().is_some_and(|n| matches!(n.link, ob_online::net::Link::Online)), "the room lived on");
    host.online_session_leave();
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&dh);
    let _ = std::fs::remove_dir_all(&dg);
}
