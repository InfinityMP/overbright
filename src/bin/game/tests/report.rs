//! Report (#761) in the game: a real `ob-server` with the Server Lobby on and chat reports written to a file, in this
//! process, on loopback. Accept on another player's row asks first, in the original's dialog look, with the words that
//! say what is sent; Cancel and Back send nothing, Report sends exactly one report; the player's own row, and a server
//! that takes no reports, show no Report at all. The Game Room's options and the pause menu's strip are checked on their
//! views.
use super::hub_chat::{lines, pick_player, say, screen, until};
use super::lan_create::{dir, key};
use super::online_e2e::SERIAL;
use super::server_lobby::{entered, game_in_hub};
use crate::online_report::{ReportAsk, ReportVia, report_words};
use crate::*;
use ob_menus::frontend::online_text as tx;
use ob_menus::frontend::screens::{ChatKind, PanelFocus};

fn server(game: &Game, reports: Option<&std::path::Path>) -> (ob_server::ServerHandle, String) {
    let mut s = ob_server::Server::new("127.0.0.1:0".parse().unwrap());
    s.discovery = None;
    s.max_per_ip = 64;
    s.limits = ob_net::Limits { handshake_burst: 400, handshakes_per_minute: 600, ..Default::default() };
    s.config = ob_server::ServerConfig {
        game_rooms: true,
        hub: true,
        tracks: Some(game.online_track_table()),
        reports: ob_server::report::ReportConfig { log: reports.map(|p| p.to_path_buf()), url: None, lines: 5 },
        ..ob_server::ServerConfig::default()
    };
    let h = s.start().expect("the server starts");
    let text = ob_net::JoinCode::new(h.local_addr(), h.fingerprint()).to_text();
    (h, text)
}

fn dialog(g: &Game) -> Option<(String, Vec<String>, usize)> {
    match &g.mode {
        Mode::Menu(Menu::Dialog(d, _)) => Some((d.text.clone(), d.buttons.clone(), d.selected)),
        _ => None,
    }
}

fn written(log: &std::path::Path) -> usize {
    std::fs::read_to_string(log).map_or(0, |t| t.lines().count())
}

/// Steps both games for a while (the server's sink writes on its own thread).
fn settle(a: &mut Game, b: &mut Game) {
    for _ in 0..40 {
        a.step_for(1.0 / 60.0).unwrap();
        b.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// The players page, Bob's row selected and the list focused, chat not typing.
fn on_row(g: &mut Game, name: &str) {
    pick_player(g, name, 0);
    g.online_play.chat.chat.focused = false;
    g.menu_key(Key::Down).unwrap();
    assert_eq!(screen(g).panel.focus, PanelFocus::List);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn report_asks_first_cancel_sends_nothing_and_report_sends_exactly_one() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (da, db, dl) = (dir("rp-a"), dir("rp-b"), dir("rp-log"));
    let log = dl.join("reports.jsonl");
    let probe = Game::new().unwrap();
    let (server_handle, code) = server(&probe, Some(&log));
    drop(probe);
    let mut a = game_in_hub(&da, "Ann", &code);
    let mut b = game_in_hub(&db, "Bob", &code);
    entered(&mut a);
    entered(&mut b);
    until(&mut a, "chat on", |g| g.lan_room_chat_on());
    until(&mut b, "chat on", |g| g.lan_room_chat_on());
    until(&mut a, "both players", |g| screen(g).players.len() == 2);
    assert!(a.online_play.hub.as_ref().is_some_and(|h| h.reports_on()), "the server takes reports");
    say(&mut b, "rude words");
    until(&mut a, "Bob's line", |g| lines(g).iter().any(|l| l.2 == "rude words"));

    // The player's own row: nothing.
    on_row(&mut a, "Ann");
    key(&mut a, Key::Accept);
    assert!(dialog(&a).is_none() && a.online_play.report_ask.is_none(), "no Report on one's own row");

    // Bob's row: the question, in the original's dialog, Cancel focused; Back sends nothing.
    on_row(&mut a, "Bob");
    key(&mut a, Key::Accept);
    let (text, buttons, selected) = dialog(&a).expect("the Report question");
    assert_eq!(text, report_words("Bob"));
    assert!(text.contains("player key") && text.contains("last few chat lines") && text.contains("operator"), "{text}");
    assert_eq!(buttons, [tx::get("report.send"), tx::get("report.cancel")]);
    assert_eq!(selected, 1, "Cancel is focused");
    let Mode::Menu(Menu::Dialog(d, _)) = &a.mode else { unreachable!() };
    assert_eq!(d.package, screens::dialog_package(&a.game_data.assets, &text), "the original's dialog package");
    key(&mut a, Key::Back);
    assert!(matches!(a.mode, Mode::Menu(Menu::ServerLobby(_))), "back on the lobby");
    assert!(a.online_play.report_ask.is_none());
    // Cancel itself (Accept on the focused Cancel): nothing either.
    key(&mut a, Key::Accept);
    assert!(dialog(&a).is_some());
    key(&mut a, Key::Accept);
    assert!(matches!(a.mode, Mode::Menu(Menu::ServerLobby(_))));
    settle(&mut a, &mut b);
    assert_eq!(written(&log), 0, "Cancel and Back send nothing");
    assert!(!lines(&a).iter().any(|l| l.2 == tx::get("report.sent")));

    // Report: one report, the chat says so.
    key(&mut a, Key::Accept);
    key(&mut a, Key::Left);
    key(&mut a, Key::Accept);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while written(&log) == 0 {
        assert!(std::time::Instant::now() < end, "no report written");
        a.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    settle(&mut a, &mut b);
    assert_eq!(written(&log), 1, "exactly one report");
    let file = std::fs::read_to_string(&log).unwrap();
    assert!(file.contains("rude words") && !file.contains("Ann") && !file.contains("Bob"), "{file}");
    assert!(lines(&a).iter().any(|l| l.0 == ChatKind::Note && l.2 == tx::get("report.sent")));
    drop(server_handle);
    let _ = std::fs::remove_dir_all(&da);
    let _ = std::fs::remove_dir_all(&db);
    let _ = std::fs::remove_dir_all(&dl);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_server_without_reports_shows_no_report() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (da, db) = (dir("rn-a"), dir("rn-b"));
    let probe = Game::new().unwrap();
    let (server_handle, code) = server(&probe, None);
    drop(probe);
    let mut a = game_in_hub(&da, "Ann", &code);
    let mut b = game_in_hub(&db, "Bob", &code);
    entered(&mut a);
    entered(&mut b);
    until(&mut a, "both players", |g| screen(g).players.len() == 2);
    assert!(!a.online_play.hub.as_ref().unwrap().reports_on());
    on_row(&mut a, "Bob");
    key(&mut a, Key::Accept);
    assert!(dialog(&a).is_none() && a.online_play.report_ask.is_none(), "no Report where the server takes none");
    assert!(!a.report_offered(), "no session: the pause menu has no Report Player");
    drop(server_handle);
    let _ = std::fs::remove_dir_all(&da);
    let _ = std::fs::remove_dir_all(&db);
}

/// Another dialog answered while a Report question is remembered (the question was dropped by a closed session, say)
/// sends nothing: the answer must be the question's own.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn only_the_report_questions_own_answer_sends() {
    let mut g = Game::new().unwrap();
    g.online_play.report_ask = Some(ReportAsk { player: 3, via: ReportVia::Session, text: report_words("Bob") });
    g.online_report_answered("Leave the room?", 0);
    assert!(g.online_play.report_ask.is_none(), "forgotten");
    g.online_play.report_ask = Some(ReportAsk { player: 3, via: ReportVia::Session, text: report_words("Bob") });
    g.online_report_answered(&report_words("Bob"), 1);
    assert!(g.online_play.report_ask.is_none(), "Cancel forgets it");
    assert!(!g.online_play.chat.chat.lines.iter().any(|l| l.text == tx::get("report.sent")), "nothing was sent");
}

/// The Game Room's options of another player end with Report Player only when the server takes reports; the player's
/// own row never has it.
#[test]
fn the_rooms_options_offer_report_only_when_the_server_takes_reports() {
    use ob_menus::frontend::screens::{GameRoom, LanLobby, RoomAction, RoomFocus, RoomOption, RoomSlot, RoomView};
    let slot = |id: u32, me: bool| {
        Some(RoomSlot { id, name: format!("P{id}"), car: String::new(), ready: false, host: id == 1, me, muted: false })
    };
    for (host, report) in [(true, false), (true, true), (false, false), (false, true)] {
        let view = RoomView {
            host,
            slots: vec![slot(1, host), slot(2, !host)],
            max_players: 4,
            report,
            ..RoomView::default()
        };
        let other = if host { 1 } else { 0 };
        let mut r = GameRoom::new(Box::new(LanLobby::new(0.0)), 0.0);
        r.focus = RoomFocus::Row(other);
        assert_eq!(r.key(&view, Key::Accept, 0.0), None);
        let items = r.options.as_ref().unwrap().items.clone();
        assert_eq!(items.last() == Some(&RoomOption::Report), report, "host {host}, reports {report}: {items:?}");
        if report {
            for _ in 1..items.len() {
                r.key(&view, Key::Down, 0.0);
            }
            let id = view.slots[other].as_ref().unwrap().id;
            assert_eq!(r.key(&view, Key::Accept, 0.0), Some(RoomAction::Report(id)));
        }
        // The own row: the host's own options (no Report), a guest's car select.
        let mut r = GameRoom::new(Box::new(LanLobby::new(0.0)), 0.0);
        r.focus = RoomFocus::Row(1 - other);
        r.key(&view, Key::Accept, 0.0);
        assert!(r.options.as_ref().is_none_or(|o| !o.items.contains(&RoomOption::Report)));
    }
}
