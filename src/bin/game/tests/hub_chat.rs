//! #774: the Server Lobby's chat, invitations and friends. A real `ob-server` with the lobby and game rooms on, in this
//! process, on loopback: the lobby's chat reaches the others and each player hides lines for itself; Invite makes a
//! lobby with the player invited, the invited player gets the Accept / Decline dialog, the row's "Invited you" marker
//! and a room on Accept (the decline reaches the inviter's box); Join friend joins the friend's lobby, and each failure
//! (the player left, the lobby is full, the lobby is locked, the invitation ran out) is a dialog in its own words.
use super::lan_create::{create_from_name, create_with, dir, key};
use super::online_e2e::SERIAL;
use super::server_lobby::{entered, game_in_hub, in_room};
use crate::*;
use ob_menus::frontend::online_text as tx;
use ob_menus::frontend::screens::{ChatKind, HubIntent, HubState, LobbyPage, PanelFocus, ServerLobby};

fn server(game: &Game, push_us: u64) -> (ob_server::ServerHandle, String) {
    let mut s = ob_server::Server::new("127.0.0.1:0".parse().unwrap());
    s.discovery = None;
    s.max_per_ip = 64;
    s.limits = ob_net::Limits { handshake_burst: 400, handshakes_per_minute: 600, ..Default::default() };
    s.config = ob_server::ServerConfig {
        game_rooms: true,
        hub: true,
        tracks: Some(game.online_track_table()),
        max_rooms: 8,
        game_limits: ob_server::GameLimits { per_addr: 8, create_burst: 32, creates_per_minute: 32, ..Default::default() },
        hub_limits: ob_server::HubLimits { push_us, ..Default::default() },
        ..ob_server::ServerConfig::default()
    };
    let h = s.start().expect("the server starts");
    let text = ob_net::JoinCode::new(h.local_addr(), h.fingerprint()).to_text();
    (h, text)
}

thread_local! {
    /// The frame rate this case runs at (the game is stepped by 1 / FPS seconds).
    static FPS: std::cell::Cell<f32> = const { std::cell::Cell::new(60.0) };
}

/// The rates the cases run at (the world updates on its own cadence whatever they are).
const RATES: [f32; 4] = [30.0, 60.0, 120.0, 200.0];

pub(super) fn until(game: &mut Game, what: &str, mut done: impl FnMut(&Game) -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let dt = 1.0 / FPS.with(|f| f.get());
    while !done(game) {
        assert!(std::time::Instant::now() < end, "timed out waiting for {what} at {} fps", FPS.with(|f| f.get()));
        game.step_for(dt).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

pub(super) fn screen(g: &Game) -> &ServerLobby {
    match &g.mode {
        Mode::Menu(Menu::ServerLobby(l)) => l,
        _ => panic!("not the Server Lobby"),
    }
}

fn dialog(g: &Game) -> Option<String> {
    match &g.mode {
        Mode::Menu(Menu::Dialog(d, _)) => Some(d.text.clone()),
        _ => None,
    }
}

fn on_screen(g: &Game) -> bool {
    matches!(g.mode, Mode::Menu(Menu::ServerLobby(_)))
}

/// The lines of the chat box as (kind, who, text).
pub(super) fn lines(g: &Game) -> Vec<(ChatKind, String, String)> {
    g.online_play.chat.chat.lines.iter().map(|l| (l.kind, l.who.clone(), l.text.clone())).collect()
}

fn says(g: &Game, text: &str) -> bool {
    lines(g).iter().any(|l| l.2 == text)
}

/// The players page with the row of `name` selected and the focus on button `button`.
pub(super) fn pick_player(g: &mut Game, name: &str, button: usize) {
    let now = g.now();
    let Mode::Menu(Menu::ServerLobby(l)) = &mut g.mode else { panic!("not the hub") };
    l.set_page(LobbyPage::Players, now);
    l.panel.selected = l.players.iter().position(|p| p.name == name).unwrap_or_else(|| panic!("{name} is not listed: {:?}", l.players));
    l.panel.focus = PanelFocus::Button(button);
}

/// What `g` says into the chat box: Tab, the text, Enter.
pub(super) fn say(g: &mut Game, text: &str) {
    if !g.lan_room_chat_focused() {
        g.key_down(KeyCode::Tab, None, false);
    }
    assert!(g.lan_room_chat_focused(), "Tab gives the box the focus");
    g.key_down(KeyCode::KeyA, Some(text), false);
    key(g, Key::Accept);
}

fn leave_room(game: &mut Game) {
    key(game, Key::Back);
    key(game, Key::Left);
    key(game, Key::Accept);
    game.step_for(1.0 / 60.0).unwrap();
}

/// A game that made a lobby named `lobby` on the server (`code`: access by join code), in its room.
fn host_lobby(d: &std::path::Path, name: &str, lobby: &str, server: &str, by_code: bool, players: u8) -> Game {
    let mut game = game_in_hub(d, name, server);
    entered(&mut game);
    create_with(&mut game, Some(lobby), screens::QrMode::Circuit, by_code, false, players);
    until(&mut game, "the host's room", in_room);
    game
}

fn the_lobby_has_a_chat_and_each_player_hides_lines_for_itself_case() {
    let (da, db) = (dir("hc-a"), dir("hc-b"));
    let probe = Game::new().unwrap();
    let (_server, code) = server(&probe, 1_000_000);
    drop(probe);
    let mut a = game_in_hub(&da, "Ann", &code);
    let mut b = game_in_hub(&db, "Bob", &code);
    entered(&mut a);
    entered(&mut b);
    until(&mut a, "chat on", |g| g.lan_room_chat_on());
    until(&mut b, "both players", |g| screen(g).players.len() == 2);
    until(&mut a, "both players", |g| screen(g).players.len() == 2);
    // Ann says a line: Bob sees it as hers, she sees it as her own.
    say(&mut a, "anyone up for a sprint?");
    until(&mut b, "the line", |g| says(g, "anyone up for a sprint?"));
    assert!(lines(&b).contains(&(ChatKind::Say, "Ann".into(), "anyone up for a sprint?".into())));
    until(&mut a, "her own line", |g| says(g, "anyone up for a sprint?"));
    assert!(lines(&a).iter().any(|l| l.0 == ChatKind::Mine));
    // Bob answers; typing a control character or ^ never reaches the box.
    say(&mut b, "yes^ ready");
    until(&mut a, "the answer", |g| says(g, "yes ready") || says(g, "yes^ ready"));
    assert!(lines(&a).iter().all(|l| !l.2.contains('^')));
    // The lobby has no host: Hide on Ann's row is Bob's own mute. Her next line does not reach his box.
    pick_player(&mut b, "Ann", 0);
    b.online_play.chat.chat.focused = false;
    b.menu_key(Key::Down).unwrap();
    assert_eq!(screen(&b).panel.focus, PanelFocus::List);
    b.menu_key(Key::Button3).unwrap();
    until(&mut b, "the hidden row", |g| screen(g).players.iter().any(|p| p.name == "Ann" && p.muted));
    std::thread::sleep(std::time::Duration::from_millis(1200));
    say(&mut a, "second line");
    until(&mut a, "her second line", |g| says(g, "second line"));
    for _ in 0..40 {
        b.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!says(&b, "second line"), "a hidden player's lines are not shown");
    // Showing the player again.
    b.menu_key(Key::Button3).unwrap();
    until(&mut b, "the row shown again", |g| screen(g).players.iter().any(|p| p.name == "Ann" && !p.muted));
    // A too fast sender is told so in its own box.
    for i in 0..8 {
        say(&mut a, &format!("flood {i}"));
    }
    until(&mut a, "the allowance's note", |g| lines(g).iter().any(|l| l.0 == ChatKind::Note));
    let _ = std::fs::remove_dir_all(&da);
    let _ = std::fs::remove_dir_all(&db);
}

fn invite_player_makes_a_lobby_the_invited_player_accepts_or_declines_case() {
    let (da, db) = (dir("hi-a"), dir("hi-b"));
    let probe = Game::new().unwrap();
    let (_server, code) = server(&probe, 1_000_000);
    drop(probe);
    let mut a = game_in_hub(&da, "Ann", &code);
    let mut b = game_in_hub(&db, "Bob", &code);
    entered(&mut a);
    entered(&mut b);
    until(&mut b, "both players", |g| screen(g).players.len() == 2);
    until(&mut a, "both players", |g| screen(g).players.len() == 2);

    // Bob picks Ann and presses Invite: the question, then Create lobby's screens; the invitation goes out with the room.
    pick_player(&mut b, "Ann", 2);
    key(&mut b, Key::Accept);
    let q = dialog(&b).expect("the question");
    assert_eq!(q, tx::fill("invite.ask", &[("name", "Ann")]));
    key(&mut b, Key::Accept);
    until(&mut b, "Create lobby's name box", |g| matches!(&g.mode, Mode::Menu(Menu::LanOnline(_))));
    create_from_name(&mut b, Some("Bob's lobby"), screens::QrMode::Circuit, false, false, 4);
    until(&mut b, "Bob's room", in_room);

    // Ann is asked: the dialog says who and which lobby; the row says "Invited you".
    until(&mut a, "the invitation", |g| dialog(g).is_some());
    assert_eq!(dialog(&a).unwrap(), tx::fill("invite.received", &[("name", "Bob"), ("game", "Bob's lobby")]));
    let me = a.online_play.hub.as_ref().unwrap();
    let _ = me;
    // Back (Decline): Bob's box says so, Ann stays in the lobby.
    key(&mut a, Key::Back);
    until(&mut a, "the lobby again", on_screen);
    assert_eq!(a.online_play.hub.as_ref().map(|h| h.version > 0), Some(true));
    until(&mut b, "the room's note of the invitation", |g| lines(g).iter().any(|l| l.0 == ChatKind::Note && l.2 == "Ann was invited"));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !lines(&b).iter().any(|l| l.0 == ChatKind::Note && l.2 == "Ann declined your invitation") {
        assert!(std::time::Instant::now() < end, "no decline note: Bob's box {:?}, Ann's mode dialog {:?}", lines(&b), dialog(&a));
        b.step_for(1.0 / 60.0).unwrap();
        a.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    // Declined invitations cool down for the same pair: invite again later is the server's rule (tests/presence.rs).
    // A new one: Ann makes her own lobby and invites Bob, who left his room and is in the hub again.
    leave_room(&mut b);
    until(&mut b, "Bob in the lobby", |g| on_screen(g) && screen(g).state == HubState::In);
    until(&mut b, "Ann listed", |g| screen(g).players.iter().any(|p| p.name == "Ann"));
    // Ann's list is from before Bob left his room: it is pushed again within a second.
    // (Bob's new connection has a new id: wait for Ann's list to carry that one, not his old entry.)
    let bob_id = b.online_play.hub.as_ref().and_then(|h| h.me).expect("Bob is entered");
    until(&mut a, "Bob back in the lobby", |g| {
        let bobs: Vec<_> = screen(g).players.iter().filter(|p| p.name == "Bob").collect();
        bobs.len() == 1 && bobs[0].id == bob_id && bobs[0].at == ob_menus::frontend::screens::HubWhere::InHub
    });
    pick_player(&mut a, "Bob", 2);
    key(&mut a, Key::Accept);
    key(&mut a, Key::Accept);
    until(&mut a, "Create lobby's name box", |g| matches!(&g.mode, Mode::Menu(Menu::LanOnline(_))));
    create_from_name(&mut a, Some("Ann's lobby"), screens::QrMode::Circuit, false, false, 4);
    until(&mut a, "Ann's room", in_room);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while dialog(&b).is_none() {
        assert!(std::time::Instant::now() < end, "Bob got no invitation: Ann's box {:?}, Bob's mode on screen {}", lines(&a), on_screen(&b));
        a.step_for(1.0 / 60.0).unwrap();
        b.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // The marker of the invitation while it is open: Ann's row for Bob, when the dialog is not yet answered.
    let rows = b.hub_players();
    assert!(rows.iter().any(|p| p.name == "Ann" && p.invited_me), "the row says Ann invited this player: {rows:?}");
    // The dialog opens on Decline; Left moves to Accept, which puts Bob in Ann's room.
    assert!(matches!(&b.mode, Mode::Menu(Menu::Dialog(d, _)) if d.selected == 1), "a key meant for the list never accepts");
    key(&mut b, Key::Left);
    key(&mut b, Key::Accept);
    until(&mut b, "Bob in the room", in_room);
    until(&mut a, "two in the room", |g| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2));
    let _ = std::fs::remove_dir_all(&da);
    let _ = std::fs::remove_dir_all(&db);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_invitation_that_ran_out_and_a_player_who_left_say_so() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("hi-gone");
    let probe = Game::new().unwrap();
    let (_server, code) = server(&probe, 1_000_000);
    drop(probe);
    let mut a = game_in_hub(&d, "Ann", &code);
    entered(&mut a);
    // Accepting an invitation that is not open (any more): a one-button dialog in the invitation's words.
    a.hub_intent(HubIntent::Accept(4242));
    assert_eq!(dialog(&a).as_deref(), Some(tx::get("invite.gone")));
    key(&mut a, Key::Accept);
    until(&mut a, "the lobby back", on_screen);
    // A player that is not in the list any more: Join friend and Invite say they left.
    let hub = screen(&a).clone();
    a.hub_join_friend(hub, Some(9999), 0.0);
    assert_eq!(dialog(&a).unwrap(), tx::fill("friend.gone", &[("name", "That player")]));
    key(&mut a, Key::Accept);
    until(&mut a, "the lobby back", on_screen);
    // No lobby chosen: the Join button is Quick match (#776), which starts a game (no notice, no dialog).
    if let Mode::Menu(Menu::ServerLobby(l)) = &mut a.mode {
        l.page = LobbyPage::Lobbies;
        l.panel.focus = PanelFocus::Button(1);
    }
    key(&mut a, Key::Accept);
    assert!(matches!(&a.mode, Mode::Menu(Menu::LanOnline(_))) && dialog(&a).is_none());
    let _ = std::fs::remove_dir_all(&d);
}

fn join_friends_lobby_and_its_failures_case() {
    let (da, db, dc) = (dir("hf-a"), dir("hf-b"), dir("hf-c"));
    let probe = Game::new().unwrap();
    // The lists are pushed once a day: the lists a player sees are the ones it entered with.
    let (_server, code) = server(&probe, 86_400_000_000);
    drop(probe);
    // Ann's lobby takes two players.
    let mut a = host_lobby(&da, "Ann", "Ann's lobby", &code, false, 2);
    let mut b = game_in_hub(&db, "Bob", &code);
    entered(&mut b);
    pick_player(&mut b, "Ann", 1);
    key(&mut b, Key::Accept);
    if matches!(&b.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == crate::menus::lan_online::LanPage::Notice) {
        key(&mut b, Key::Accept);
    }
    until(&mut b, "Bob in Ann's room", in_room);
    until(&mut a, "two players", |g| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2));
    // Cleo: the lobby is full now (her list is from before Bob joined).
    let mut c = game_in_hub(&dc, "Cleo", &code);
    entered(&mut c);
    pick_player(&mut c, "Ann", 1);
    key(&mut c, Key::Accept);
    if matches!(&c.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == crate::menus::lan_online::LanPage::Notice) {
        key(&mut c, Key::Accept);
    }
    until(&mut c, "the full lobby's dialog", |g| dialog(g).is_some());
    assert_eq!(dialog(&c).unwrap(), tx::fill("friend.full", &[("name", "Ann")]));
    key(&mut c, Key::Accept);
    until(&mut c, "the lobby back", |g| on_screen(g));
    until(&mut c, "Cleo entered with Ann in her lobby", |g| {
        on_screen(g) && screen(g).state == HubState::In && screen(g).players.iter().any(|p| p.name == "Ann" && p.game.is_some())
    });
    // Ann leaves her room: the lobby closes. Cleo's list is stale (pushed once a day): the server says the lobby is gone.
    leave_room(&mut a);
    leave_room(&mut b);
    for _ in 0..30 {
        c.step_for(1.0 / 60.0).unwrap();
    }
    pick_player(&mut c, "Ann", 1);
    key(&mut c, Key::Accept);
    until(&mut c, "the closed lobby's dialog", |g| dialog(g).is_some());
    assert!(dialog(&c).unwrap().contains("Ann") && dialog(&c).unwrap().contains("closed"), "{:?}", dialog(&c));
    for d in [&da, &db, &dc] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_locked_friend_lobby_says_to_ask_for_an_invitation() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (da, db) = (dir("hl-a"), dir("hl-b"));
    let probe = Game::new().unwrap();
    let (_server, code) = server(&probe, 1_000_000);
    drop(probe);
    let _a = host_lobby(&da, "Ann", "Ann's code lobby", &code, true, 4);
    let mut b = game_in_hub(&db, "Bob", &code);
    entered(&mut b);
    until(&mut b, "Ann in a game", |g| screen(g).players.iter().any(|p| p.name == "Ann" && p.game.is_some()));
    pick_player(&mut b, "Ann", 1);
    key(&mut b, Key::Accept);
    if matches!(&b.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == crate::menus::lan_online::LanPage::Notice) {
        key(&mut b, Key::Accept);
    }
    until(&mut b, "the locked lobby's dialog", |g| dialog(g).is_some());
    assert_eq!(dialog(&b).unwrap(), tx::fill("friend.locked", &[("name", "Ann")]));
    let _ = std::fs::remove_dir_all(&da);
    let _ = std::fs::remove_dir_all(&db);
}

/// Online off: the hub's chat and invitations are not reachable; nothing opens a socket.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn without_online_the_chat_is_off_and_no_socket_opens() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let before = ob_net::network_attempts_here();
    let mut game = Game::new().unwrap();
    assert!(!game.lan_room_chat_on());
    assert!(game.lan_room_chat_quads(0.0).is_empty());
    let now = game.now();
    game.mode = game.server_lobby_open(now);
    assert!(!game.lan_room_chat_on());
    assert!(!game.lan_room_chat_key(Key::Button1), "no chat key does anything without chat");
    assert_eq!(ob_net::network_attempts_here(), before);
}

/// the lobby has a chat and each player hides lines for itself, at 30, 60, 120 and 200 fps.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_lobby_has_a_chat_and_each_player_hides_lines_for_itself() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for fps in RATES {
        FPS.with(|f| f.set(fps));
        the_lobby_has_a_chat_and_each_player_hides_lines_for_itself_case();
    }
}

/// invite player makes a lobby the invited player accepts or declines, at 30, 60, 120 and 200 fps.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn invite_player_makes_a_lobby_the_invited_player_accepts_or_declines() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for fps in RATES {
        FPS.with(|f| f.set(fps));
        invite_player_makes_a_lobby_the_invited_player_accepts_or_declines_case();
    }
}

/// join friends lobby and its failures, at 30, 60, 120 and 200 fps.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn join_friends_lobby_and_its_failures() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for fps in RATES {
        FPS.with(|f| f.set(fps));
        join_friends_lobby_and_its_failures_case();
    }
}
