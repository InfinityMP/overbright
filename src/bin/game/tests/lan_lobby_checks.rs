//! #754: the LAN lobby's failure cases through the screens a player uses, in-process over loopback (the discovery and
//! room ports are the tests' own, never 27020/27021): a wrong or malformed code, a full room, a host that is gone (its
//! row stale, then not listed), and a joiner that retries after a refusal. What still waits (the race itself) is
//! named by `TODO(#754 follow-up)` and listed in `docs/developing/online-test-network.md`.
use super::lan_create::{dir, in_lobby, key, page, quiet_port, until};
use super::online_e2e::SERIAL;
use crate::menus::lan_lobby::TEST_DISCOVERY;
use crate::menus::lan_online::LanPage;
use crate::online_session::TEST_PORT;
use crate::*;
use ob_net_proto::RaceMode;

fn lobby_rows(game: &Game) -> usize {
    match &game.mode {
        Mode::Menu(Menu::LanLobby(l)) => l.rows.len(),
        Mode::Menu(Menu::LanOnline(o)) => o.lobby.as_deref().map_or(0, |l| l.rows.len()),
        _ => panic!("not the lobby"),
    }
}

fn refresh(game: &mut Game) {
    // Up leaves the list, Left to the first button, Right twice to Refresh.
    for _ in 0..2 {
        key(game, Key::Up);
    }
    for _ in 0..4 {
        key(game, Key::Left);
    }
    key(game, Key::Right);
    key(game, Key::Right);
    key(game, Key::Accept);
    until(game, "the search", |g| g.online_play.lan_search.is_none());
}

/// A hosted lobby game (Create Game's screens, `players` at most): the host game, its room code and discovery port.
fn host(tag: &str, players: u8) -> (Game, String, u16) {
    let mut game = in_lobby(&dir(tag), "Ann");
    TEST_DISCOVERY.with(|c| c.set(Some(0)));
    super::lan_create::create(&mut game, None, screens::QrMode::Sprint, false, players);
    until(&mut game, "the lobby game", |g| g.online_play.net.as_ref().is_some_and(|n| n.lobby().is_some()));
    let net = game.online_play.net.as_ref().unwrap();
    let port = net.server().and_then(|h| h.discovery_port()).expect("the host answers the local network");
    let code = net.room_code().expect("a room code");
    TEST_DISCOVERY.with(|c| c.set(Some(port)));
    let t = std::time::Instant::now();
    until(&mut game, "the server's tick", |_| t.elapsed() > std::time::Duration::from_millis(300));
    (game, code, port)
}

/// From the lobby: Join code, `code` typed, Join; the first-use notice confirmed when it shows. The page after.
fn join_by_code(game: &mut Game, code: &str) {
    for _ in 0..3 {
        key(game, Key::Up);
    }
    for _ in 0..4 {
        key(game, Key::Left);
    }
    for _ in 0..3 {
        key(game, Key::Right);
    }
    key(game, Key::Accept);
    assert_eq!(page(game), Some(LanPage::Code), "the Join code box");
    game.key_down(KeyCode::KeyA, Some(code), false);
    key(game, Key::Accept);
    key(game, Key::Accept);
    if page(game) == Some(LanPage::Notice) {
        key(game, Key::Accept);
    }
}

/// What a join came to: Some(true) in the room with another player, Some(false) refused (no session), None still going.
fn outcome(game: &Game) -> Option<bool> {
    match game.online_play.net.as_ref() {
        None => Some(false),
        Some(n) if matches!(n.link, crate::online_net::Link::Closed(_)) => Some(false),
        Some(n) if n.player_count() >= 2 => Some(true),
        Some(_) => None,
    }
}

fn settle_join(game: &mut Game) -> bool {
    let mut seen = None;
    until(game, "the join's outcome", |g| {
        seen = outcome(g);
        seen.is_some() || page(g) != Some(LanPage::InGame) && g.online_play.net.is_none()
    });
    seen == Some(true)
}

fn notice_of(game: &Game) -> String {
    match &game.mode {
        Mode::Menu(Menu::LanOnline(o)) => o.notice.clone().unwrap_or_default(),
        Mode::Menu(Menu::LanLobby(l)) => l.notice.clone().unwrap_or_default(),
        _ => String::new(),
    }
}

fn end(games: &mut [&mut Game]) {
    for g in games.iter_mut() {
        g.online_session_leave();
    }
    TEST_PORT.with(|c| c.set(None));
    TEST_DISCOVERY.with(|c| c.set(None));
}

/// A wrong code (malformed, then the room's own code with its secret changed) joins nothing and says so; the right code
/// then joins from the same screen.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_wrong_code_joins_nothing_and_the_right_one_then_does() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    TEST_PORT.with(|c| c.set(Some(0)));
    let (mut host, code, port) = host("wrong-host", 4);
    let mut guest = in_lobby(&dir("wrong-guest"), "Bob");
    TEST_DISCOVERY.with(|c| c.set(Some(port)));
    refresh(&mut guest);
    assert_eq!(lobby_rows(&guest), 1);
    // Not a code at all.
    join_by_code(&mut guest, "not a code");
    assert!(!settle_join(&mut guest), "garbage joined");
    assert!(guest.online_play.net.is_none());
    // The room's code with its last characters changed: a code of the right shape for the wrong secret.
    let mut bad = code.clone();
    let last = bad.pop().unwrap();
    bad.push(if last == 'A' { 'B' } else { 'A' });
    if matches!(&guest.mode, Mode::Menu(Menu::LanOnline(_))) {
        key(&mut guest, Key::Back);
    }
    join_by_code(&mut guest, &bad);
    assert!(!settle_join(&mut guest), "a wrong secret joined: {}", notice_of(&guest));
    assert_eq!(host.online_play.net.as_ref().unwrap().player_count(), 1, "the host's room is untouched");
    // The right code.
    if matches!(&guest.mode, Mode::Menu(Menu::LanOnline(_))) {
        key(&mut guest, Key::Back);
    }
    join_by_code(&mut guest, &code);
    until(&mut host, "the guest in the room", |g| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2));
    end(&mut [&mut guest, &mut host]);
}

/// A room of two takes the second and refuses the third with words; the list's count says full.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_full_room_refuses_the_next_joiner_with_words() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    TEST_PORT.with(|c| c.set(Some(0)));
    let (mut host, code, port) = host("full-host", 2);
    let mut bob = in_lobby(&dir("full-bob"), "Bob");
    let mut cat = in_lobby(&dir("full-cat"), "Cat");
    TEST_DISCOVERY.with(|c| c.set(Some(port)));
    join_by_code(&mut bob, &code);
    until(&mut host, "the second player", |g| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2));
    let t = std::time::Instant::now();
    until(&mut host, "the server's tick", |_| t.elapsed() > std::time::Duration::from_millis(300));
    refresh(&mut cat);
    assert_eq!(lobby_rows(&cat), 1, "a full game is still listed");
    join_by_code(&mut cat, &code);
    let joined = settle_join(&mut cat);
    assert!(!joined, "a third player joined a room of two");
    match cat.online_play.net.as_ref().map(|n| n.link.clone()) {
        Some(crate::online_net::Link::Closed(why)) => assert!(why.contains("full"), "the words: {why}"),
        other => panic!("the refusal's words are not kept: {other:?} / {}", notice_of(&cat)),
    }
    assert_eq!(host.online_play.net.as_ref().unwrap().player_count(), 2);
    end(&mut [&mut bob, &mut cat, &mut host]);
}

/// The host quits: its row is gone on Refresh, and a join with its (now dead) code ends without a session.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_host_that_is_gone_is_not_listed_and_cannot_be_joined() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    TEST_PORT.with(|c| c.set(Some(0)));
    let (mut host, code, port) = host("gone-host", 4);
    let mut guest = in_lobby(&dir("gone-guest"), "Bob");
    TEST_DISCOVERY.with(|c| c.set(Some(port)));
    refresh(&mut guest);
    assert_eq!(lobby_rows(&guest), 1);
    host.online_session_leave();
    drop(host);
    refresh(&mut guest);
    assert_eq!(lobby_rows(&guest), 0, "a game whose host has quit is not listed");
    join_by_code(&mut guest, &code);
    assert!(!settle_join(&mut guest), "joined a host that is gone");
    end(&mut [&mut guest]);
    let _ = RaceMode::Sprint;
}

// TODO(#754 follow-up): Start Race from the Game Room, a race, back to the room and a second race — the end-to-end case in
// `scripts/checks/online_two_hosts.sh` (lan-lobby) skips these steps explicitly until the Game Room exists.
// The unit-level halves already on master: online_lobby_race.rs (start at 30/60/120/200 fps, leave, cancel, end on the
// results screen) and lobby_results.rs (the results lists and Continue back to the lobby).
