//! #761: the shared world's chat strip over real QUIC on loopback (an in-process ob-server with its world and chat on,
//! a second player as a plain client), at 30, 60, 120 and 200 frames a second: the other player's line shows in the
//! strip, G opens the typing line and lets go of the car's keys, typed letters never reach the car, Enter sends the line
//! to the other player, and the player's own word filter draws its words as `*`.

use super::online_e2e::SERIAL;
use crate::menus::online_main::{OnlineMainState, ServerLink};
use ob_online::net::Link;
use crate::*;
use ob_launcher::launcher::online::{OnlinePrefs, identity_file};
use ob_net::{Client, ClientEvent, ClientOptions, WorldJoin};
use ob_net_proto::{Profile as NetProfile, ServerMsg};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

fn server() -> (ob_server::ServerHandle, ServerLink) {
    let mut s = ob_server::Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config.world = true;
    s.max_per_ip = 32;
    s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
    let h = s.start().expect("server starts");
    let addr = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST)).addr;
    let mut cert = [0u8; 32];
    cert[..ob_net::FINGERPRINT_LEN].copy_from_slice(&h.fingerprint());
    (h, ServerLink { addr, cert, key: None })
}

fn game_on_server(tag: &str, link: &ServerLink) -> (Game, std::path::PathBuf) {
    let d = std::env::temp_dir().join(format!("ob-world-chat-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut game = Game::new().unwrap();
    let p = OnlinePrefs { on: true, name: "Ann".into(), address: "127.0.0.1".into(), chat_filter: true, ..Default::default() };
    game.online_play.settings = Some(p.settings(&identity_file(&d)));
    std::fs::write(ob_net::chat_filter::list_path(&identity_file(&d)), "rude\n").unwrap();
    game.quick.car = Some("350Z".into());
    let state = OnlineMainState {
        server: link.addr.to_string(),
        players: None,
        profile: "ANN".into(),
        connected: true,
        link: Some(link.clone()),
    };
    game.mode = game.online_main_enter(state);
    (game, d)
}

/// A second player in the world with chat.
struct Other {
    c: Client,
    me: Option<u32>,
    heard: Vec<(u32, String)>,
    /// The last thing the connection said that is neither (for a failure's words).
    last: String,
}

impl Other {
    fn enter(link: &ServerLink) -> Other {
        Other::enter_as(link, "Bo")
    }

    fn enter_as(link: &ServerLink, name: &str) -> Other {
        let code = ob_net::JoinCode { addr: link.addr, auth: ob_net::Auth::Fingerprint(link.pin()) };
        let opts = ClientOptions { build: "test".into(), chat: true, ..ClientOptions::default() };
        let join = WorldJoin { profile: NetProfile { name: name.into(), car: 0, color: 1 }, resume: None, instance: None };
        Other { c: Client::connect_world(&code, join, opts).expect("client starts"), me: None, heard: Vec::new(), last: String::new() }
    }
    fn pump(&mut self) {
        for e in self.c.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Joined { player, .. }) => self.me = Some(player),
                ClientEvent::Msg(ServerMsg::Chat { player, text }) => self.heard.push((player, text)),
                e => self.last = format!("{e:?}").chars().take(200).collect(),
            }
        }
    }
}

fn frame(g: &mut Game, hz: u32) {
    g.step_for_each(1.0 / hz as f32, |_, _| Ok(())).unwrap();
    std::thread::sleep(Duration::from_millis(2));
}

/// Frames until at least one simulation tick has run (at 120 and 200 fps a frame may run none; queued keys are due on
/// the next tick).
fn tick(g: &mut Game, hz: u32) {
    let t = g.next_tick();
    while g.next_tick() == t {
        frame(g, hz);
    }
}

fn until(g: &mut Game, hz: u32, other: &mut Other, what: &str, done: impl Fn(&Game, &Other) -> bool) {
    let mut end = super::Wait::secs(20);
    while !end.out() && !done(g, other) {
        other.pump();
        frame(g, hz);
    }
    assert!(
        done(g, other),
        "{hz} fps: {what} ({:?}, strip {:?}, on {}, mode {:?}, lines {:?})",
        g.online_play.notice_text(),
        strip(g),
        g.world_chat_on(),
        std::mem::discriminant(&g.mode),
        g.online_play.chat.chat.lines.iter().map(|l| format!("{}: {}", l.who, l.text)).collect::<Vec<_>>()
    );
}

fn strip(g: &Game) -> Vec<String> {
    g.world_chat_rows().into_iter().map(|(t, _)| t).collect()
}

fn press(g: &mut Game, code: KeyCode, text: Option<&str>) {
    let t = g.next_tick();
    g.input_at(t, crate::input::InputEvent::KeyDown { code, text: text.map(str::to_string), repeat: false });
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_world_chat_strip_at_30_60_120_and_200_fps() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (h, link) = server();
    let mut other = Other::enter(&link);
    for hz in [30u32, 60, 120, 200] {
        let (mut g, dir) = game_on_server(&format!("{hz}"), &link);
        let free_run = screens::shared_world_options(false)[0];
        g.act(free_run.action, MenuKind::OnlineMain).unwrap();
        until(&mut g, hz, &mut other, "in free roam with chat", |g, _| {
            matches!(g.mode, Mode::Explore)
                && g.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online && n.player_count() == 2)
                && g.world_chat_on()
        });
        assert!(strip(&g).is_empty(), "{hz} fps: no strip before a line");
        assert_eq!(g.online_play.notice_text().as_deref(), Some("Press G to chat with the players here."));
        // Bo speaks: the strip shows it, the filter hides the list's word.
        let ann = g.online_play.net.as_ref().and_then(|n| n.me).unwrap();
        assert!(other.c.chat(&format!("hello Ann, you are rude {hz}")));
        until(&mut g, hz, &mut other, "Bo's line in the strip", |g, _| !strip(g).is_empty());
        assert_eq!(strip(&g), [format!("Bo: hello Ann, you are **** {hz}"), "Press G to chat with the players here.".into()]);
        // Another player comes and goes: the strip says so (Bo, there before, was not said to come). At the slowest and
        // the fastest rate only: the server takes a few connections in a row from one address, and this is all one.
        if matches!(hz, 30 | 200) {
            let mut cy = Other::enter_as(&link, "Cy");
            let mut end = super::Wait::secs(20);
            while !end.out() && !strip(&g).iter().any(|t| t == "Cy joined") {
                other.pump();
                cy.pump();
                frame(&mut g, hz);
            }
            assert!(strip(&g).iter().any(|t| t == "Cy joined"), "{hz} fps: Cy's coming: {:?}, Cy {:?} {}", strip(&g), cy.me, cy.last);
            drop(cy);
            until(&mut g, hz, &mut other, "Cy's going", |g, _| strip(g).iter().any(|t| t == "Cy left"));
            assert!(!strip(&g).iter().any(|t| t == "Bo joined"));
        }
        // The throttle held, then G: the typing line opens and the car's keys are let go.
        g.hold_next(KeyCode::ArrowUp, true);
        tick(&mut g, hz);
        assert!(g.held_actions() != 0, "{hz} fps: the throttle is held");
        press(&mut g, KeyCode::KeyG, Some("g"));
        tick(&mut g, hz);
        assert!(g.world_chat_typing(), "{hz} fps: G opened the typing line");
        assert_eq!(g.held_actions(), 0, "{hz} fps: nothing held for the car while typing");
        for (code, ch) in [(KeyCode::KeyW, "w"), (KeyCode::KeyA, "a"), (KeyCode::Space, " "), (KeyCode::KeyD, "d")] {
            press(&mut g, code, Some(ch));
            tick(&mut g, hz);
            assert_eq!(g.held_actions(), 0, "{hz} fps: '{ch}' is text, not a control");
        }
        assert_eq!(g.online_play.chat.chat.field.text, "wa d");
        assert!(matches!(g.mode, Mode::Explore), "{hz} fps: still driving, no menu opened");
        press(&mut g, KeyCode::Backspace, None);
        press(&mut g, KeyCode::Enter, None);
        tick(&mut g, hz);
        assert!(!g.world_chat_typing(), "{hz} fps: Enter sent and closed");
        until(&mut g, hz, &mut other, "Bo heard Ann", |_, o| o.heard.iter().any(|(p, t)| *p == ann && t == "wa"));
        // Under the name the world knows this player by (the profile's, as the others see it), not "Player N".
        let mine = format!("{}: wa", g.online_play.net.as_ref().map(|n| n.name_of(ann)).unwrap_or_default());
        assert!(!mine.starts_with("Player "), "{hz} fps: own name known ({mine})");
        until(&mut g, hz, &mut other, "Ann's own line in the strip", |g, _| strip(g).last().is_some_and(|l| *l == mine));
        // Esc closes the typing line without the pause menu; the text stays for later.
        press(&mut g, KeyCode::KeyG, Some("g"));
        press(&mut g, KeyCode::KeyX, Some("x"));
        press(&mut g, KeyCode::Escape, None);
        tick(&mut g, hz);
        assert!(!g.world_chat_typing() && matches!(g.mode, Mode::Explore), "{hz} fps: Esc only closed the line");
        assert_eq!(g.online_play.chat.chat.field.text, "x");
        g.online_play.chat.chat.field.text.clear();
        // Leave: the session and its chat end.
        g.mode = g.icon_menu(MenuKind::ExplorePause);
        g.act(Action::QuitToMainMenu, MenuKind::ExplorePause).unwrap();
        g.menu_key(Key::Left).unwrap();
        g.menu_key(Key::Accept).unwrap();
        for _ in 0..4 {
            tick(&mut g, hz);
        }
        assert!(g.online_play.net.is_none() && strip(&g).is_empty(), "{hz} fps: nothing of the chat stays");
        let _ = std::fs::remove_dir_all(&dir);
    }
    h.stop();
}

/// With online off the strip is unreachable: G is the game's (unbound by default, so nothing), no line, no socket.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn online_off_has_no_strip() {
    let mut g = Game::new().unwrap();
    g.mode = Mode::Explore;
    assert!(!g.world_chat_on());
    assert!(!g.world_chat_key(KeyCode::KeyG, Some("g"), false), "G is not taken");
    assert!(g.world_chat_rows().is_empty());
    assert!(g.online_play.net.is_none());
}
