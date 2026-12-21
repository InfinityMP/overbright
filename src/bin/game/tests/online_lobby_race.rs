//! The race from the lobby (#751): a room set up by code (the Game Room's screens come with #749/#750), the host on the
//! lobby's screen in the front end with no world loaded, a guest bot. The host stages the race, the guest marks itself
//! ready, the host's Start (`Game::online_lobby_start`, what the Game Room's Start calls) runs the server's countdown,
//! the race loads through Quick Race's loader, is held with the Waiting panel and starts on the go time on the same
//! tick as a race picked from free roam, at 30, 60, 120 and 200 fps. Leaving the race to the front end tells the room;
//! the race's end goes back to the lobby's screen.

use super::online_e2e::{Bot, SERIAL, check_starts, lobby_start, play_until, start_runs};
use crate::online_net::{Link, NetEvent, OnlineConfig, Role};
use crate::online_race::Stage;
use crate::*;
use ob_net::JoinCode;
use ob_net_proto::{FinishStatus, RaceMode, RaceSetup, RaceValue};
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

/// Both start paths give the same start: the race picked from free roam and the race the lobby's Start loads from the
/// front end are released on the tick the go time falls on, green at the go time and with the same race clock after it,
/// at every display rate; the lobby's countdown is released on the first tick at or after its end.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_lobby_race_starts_as_the_free_roam_race_at_30_60_120_and_200_fps() {
    // No slot held here: each run takes its own (`start_runs`).
    let mode = screens::QrMode::Circuit;
    let runs = start_runs(mode, &[(60, 0, false), (30, 0, true), (60, 0, true), (120, 0, true), (200, 0, true)]);
    check_starts(mode, &runs);
    for r in &runs[1..] {
        let late = r.countdown_late_us.expect("the lobby's countdown was released");
        // On the first tick at or after the end (the tick stands for up to 1/60 s; 2 ms for the clock sync).
        assert!((-2_000..=16_667 + 2_000).contains(&late), "{} fps: countdown released {late} us after its end", r.fps);
    }
}

/// A host on the lobby's screen with a guest bot, both in the room.
fn lobby_host(tag: &str) -> (Game, Bot, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("ob-online-lobby-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The lobby query's port of this test's own (no broadcast on the real one).
    let quiet = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    crate::menus::lan_lobby::TEST_DISCOVERY.with(|c| c.set(Some(quiet)));
    let mut game = Game::new().unwrap();
    // Online play on (the launcher's switch), so the LAN tab is #747's lobby.
    let p = ob_launcher::launcher::online::OnlinePrefs {
        on: true,
        name: "Host".into(),
        address: "127.0.0.1".into(),
        ..Default::default()
    };
    game.online_play.settings = Some(p.settings(&ob_launcher::launcher::online::identity_file(&dir)));
    game.drop_drive();
    game.quick.car = Some("350Z".into());
    let now = game.now();
    game.mode = game.lan_online_open(now);
    let cfg = OnlineConfig {
        name: "Host".into(),
        role: Role::Host {
            identity: dir.join("id"),
            advertise: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            port: 0,
            portmap: None,
            status_file: None,
        },
        rendezvous: None,
        relay: true,
        connection_file: None,
        pass: None,
    };
    game.online_net_begin(cfg);
    let code = JoinCode::parse(game.online_play.net.as_ref().expect("online").code.as_deref().unwrap()).unwrap();
    for _ in 0..1000 {
        game.step_for(1.0 / 60.0).unwrap();
        if game.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut bot = Bot::join("Guest", &code, 2);
    assert!(
        play_until(&mut game, &mut bot, 30.0, |g, _| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2)),
        "both are in the room"
    );
    (game, bot, dir)
}

fn sprint(game: &mut Game) -> RaceSetup {
    setup_of(game, screens::QrMode::Sprint)
}

/// The first track Quick Race lists for `mode`, one lap.
fn setup_of(game: &mut Game, mode: screens::QrMode) -> RaceSetup {
    let track = game.quick_track_select(mode, 0.0).unwrap().tracks[0].number;
    RaceSetup { mode: crate::online_race::race_mode(mode).unwrap(), track: u32::from(track), laps: 1, options: 0 }
}

/// The host's own line of the results the bot received.
fn host_status(bot: &Bot) -> Option<FinishStatus> {
    bot.events.iter().rev().find_map(|e| match e {
        NetEvent::Results { lines, .. } => lines.iter().find(|l| l.name == "Host").map(|l| l.status),
        _ => None,
    })
}

/// A lobby race up to its held grid, by the lobby's own steps.
fn lobby_race_loaded(game: &mut Game, bot: &mut Bot) {
    let setup = sprint(game);
    lobby_race_loaded_as(game, bot, setup);
}

fn lobby_race_loaded_as(game: &mut Game, bot: &mut Bot, setup: RaceSetup) {
    lobby_start(game, bot, setup, &mut |g, b, secs, done| play_until(g, b, secs, |g, b| done(g, b)));
    assert!(game.online_play.from_lobby);
    // The Waiting panel is drawn over the held grid (a lobby race only).
    let mut quads = Vec::new();
    game.online_waiting_quads(&mut quads);
    assert!(!quads.is_empty(), "the Waiting panel shows while the race is held");
}

/// The Quit to Main Menu from the race's pause: the race paused under its pause menu, then the quit's own end
/// (`after_quit`) and the main menu, as the pause's dialog does.
fn quit_to_main_from_the_race(game: &mut Game) {
    let Mode::Race(race) = std::mem::replace(&mut game.mode, Mode::Explore) else { panic!("in the race") };
    game.sim.paused_race = Some(race);
    game.mode = game.icon_menu(MenuKind::RacePause);
    game.step_for(1.0 / 60.0).unwrap();
    assert!(game.online_play.stage != Stage::None, "the race's own pause keeps the race");
    game.after_quit().unwrap();
    game.mode = game.icon_menu(MenuKind::Main);
}

/// Before #751 a Quit to Main Menu from the race (the front end, no drive) left the stage running and the room was
/// never told. Now the game sees the leave on its next tick and reports "did not finish".
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn quitting_the_running_race_to_the_front_end_tells_the_room() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir) = lobby_host("quit");
    lobby_race_loaded(&mut game, &mut bot);
    bot.net.race_ready();
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| g.online_play.stage == Stage::Running), "released");
    quit_to_main_from_the_race(&mut game);
    assert!(game.online_left_race(), "the front end with no race is out of the race");
    game.step_for(1.0 / 60.0).unwrap();
    assert_eq!(game.online_play.stage, Stage::None);
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::Main))), "the player stays where it went");
    // The main menu is not the lobby's screen: busy, the next race is not loaded there.
    assert!(!game.online_lobby_screen() && !game.online_free_roam());
    bot.net.did_not_finish();
    assert!(play_until(&mut game, &mut bot, 20.0, |_, b| host_status(b).is_some()), "the results came");
    assert_eq!(host_status(&bot), Some(FinishStatus::DidNotFinish));
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A leave while the race still loads (before the go time is known, when the server takes no report yet) is said when
/// the go time comes.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_leave_while_loading_is_told_when_the_go_time_comes() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir) = lobby_host("quit-loading");
    lobby_race_loaded(&mut game, &mut bot);
    quit_to_main_from_the_race(&mut game);
    game.step_for(1.0 / 60.0).unwrap();
    assert_eq!(game.online_play.stage, Stage::None);
    assert!(game.online_play.left_unsaid);
    bot.net.race_ready();
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| !g.online_play.left_unsaid), "the go time came");
    bot.net.did_not_finish();
    assert!(play_until(&mut game, &mut bot, 20.0, |_, b| host_status(b).is_some()), "the results came");
    assert_eq!(host_status(&bot), Some(FinishStatus::DidNotFinish));
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The race's end (#752's screens): the player waits on its race for the others ("Waiting for final race results..."),
/// the room's results open the original's Event Results with both racers, and Continue leaves the room for the LAN
/// lobby (#747), as in the original.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_lobby_race_ends_on_event_results_and_continue_lands_on_the_lan_lobby() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir) = lobby_host("end");
    lobby_race_loaded(&mut game, &mut bot);
    bot.net.race_ready();
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| g.online_play.stage == Stage::Running), "released");
    // The race ends without a finish (a believable time needs the whole route driven; the server refuses a shorter
    // one or one from the future): the same end hook as a finish.
    game.online_report_did_not_finish();
    assert!(matches!(game.mode, Mode::Race(_)), "waits on its race for the results");
    assert!(game.online_lobby_waits_for_results());
    play_until(&mut game, &mut bot, 0.5, |_, _| false);
    assert!(matches!(game.mode, Mode::Race(_)), "still waiting: the guest races on");
    bot.net.did_not_finish();
    assert!(
        play_until(&mut game, &mut bot, 20.0, |g, _| matches!(g.mode, Mode::Menu(Menu::LobbyResults(_)))),
        "the room's results open Event Results"
    );
    {
        let Mode::Menu(Menu::LobbyResults(r)) = &game.mode else { unreachable!() };
        let names: Vec<&str> = r.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(names.contains(&"Host") && names.contains(&"Guest"), "{names:?}");
        assert!(r.player.is_some(), "the host's own row");
        assert!(r.host);
    }
    assert!(game.sim.drive.is_none() && game.online_play.stage == Stage::None && !game.online_play.from_lobby);
    assert_eq!(host_status(&bot), Some(FinishStatus::DidNotFinish));
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::LanLobby(_))), "Continue: the LAN lobby");
    assert!(game.online_play.net.is_none(), "out of the room");
    crate::menus::lan_lobby::TEST_DISCOVERY.with(|c| c.set(None));
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A race cancelled while it is held ends at the LAN Lobby, as the original's cancel and quit do (#750): the session
/// is left and the reason stays on the list; the old LAN screen does not come back.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_cancelled_lobby_race_goes_back_to_the_lobby() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir) = lobby_host("abort");
    lobby_race_loaded(&mut game, &mut bot);
    game.online_event(NetEvent::Aborted);
    assert_eq!(game.online_play.stage, Stage::None);
    let Mode::Menu(Menu::LanLobby(l)) = &game.mode else { panic!("the LAN Lobby, not {}", game.input_tag()) };
    assert_eq!(l.notice.as_deref(), Some("The race was cancelled"), "the reason on the list");
    assert!(game.online_play.net.is_none() && !game.online_play.from_lobby, "the session is left");
    assert!(game.sim.drive.is_none());
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Without the lobby's entry the same screen is busy, as every front-end screen: the Start loads nobody there.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn outside_the_lobby_the_front_end_stays_busy() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir) = lobby_host("busy");
    assert!(!game.online_lobby_screen() && !game.online_free_roam());
    game.online_lobby_enter();
    assert!(game.online_lobby_screen() && game.online_free_roam());
    game.online_lobby_exit();
    assert!(!game.online_lobby_screen());
    play_until(&mut game, &mut bot, 0.5, |_, _| false);
    assert_eq!(game.online_play.stage, Stage::None);
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Drag and Drift (#753) start from the lobby as the free-roam race does, at 30, 60, 120 and 200 fps: the staging and
/// start lights fall on the go time's tick, the race clock after it is the same at every rate.
fn the_lobby_start_of(mode: screens::QrMode) {
    let runs = start_runs(mode, &[(60, 0, false), (30, 0, true), (60, 0, true), (120, 0, true), (200, 0, true)]);
    check_starts(mode, &runs);
    for r in &runs[1..] {
        let late = r.countdown_late_us.expect("the lobby's countdown was released");
        assert!((-2_000..=16_667 + 2_000).contains(&late), "{} fps: countdown released {late} us after its end", r.fps);
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_lobby_drag_starts_as_the_free_roam_drag_at_30_60_120_and_200_fps() {
    the_lobby_start_of(screens::QrMode::Drag);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_lobby_drift_starts_as_the_free_roam_drift_at_30_60_120_and_200_fps() {
    the_lobby_start_of(screens::QrMode::Drift);
}

/// A lobby Drift: the host finishes with the score its own scoring worked out, the guest with a higher one; Event
/// Results lists them in score order (highest first) with the Score column and the "not checked" mark's source (the
/// results the room sent), and Continue goes to the LAN lobby.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_lobby_drift_race_ends_on_event_results_in_score_order() {
    use ob_menus::frontend::screens::OnlineTime;
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir) = lobby_host("drift");
    let setup = setup_of(&mut game, screens::QrMode::Drift);
    lobby_race_loaded_as(&mut game, &mut bot, setup);
    bot.net.race_ready();
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| g.online_play.stage == Stage::Running), "released");
    let Stage::Running = game.online_play.stage else { unreachable!() };
    // The server itself is running the race (the test steps the game faster than real time, so the game's own clock
    // is ahead of the server's), and a second past the green, so the ceiling allows a believable score.
    assert!(
        play_until(&mut game, &mut bot, 60.0, |g, _| g
            .online_play
            .net
            .as_ref()
            .and_then(|n| n.room.as_ref())
            .is_some_and(|r| matches!(r.race, ob_net_proto::RacePhase::Running { .. }))),
        "the room's race is running"
    );
    play_until(&mut game, &mut bot, 1.5, |_, _| false);
    {
        let Mode::Race(r) = &mut game.mode else { panic!("racing") };
        r.scoring.style.as_mut().expect("a style manager").total = 4321.0;
    }
    let t = if let Mode::Race(r) = &game.mode { r.timing.clock.max(1.0) } else { 1.0 };
    assert!(game.online_race_finished(t).is_some());
    assert_eq!(game.online_play.reported_score, Some(4321), "the game's own score is what it reports");
    assert!(
        matches!(game.mode, Mode::Race(_)),
        "a lobby race waits on the room's results, never the offline post-race screens"
    );
    assert!(game.online_lobby_waits_for_results());
    bot.net.finish_value(RaceValue::Score(10_000));
    assert!(
        play_until(&mut game, &mut bot, 20.0, |g, _| matches!(g.mode, Mode::Menu(Menu::LobbyResults(_)))),
        "the room's results open Event Results: mode {}, notice {:?}",
        game.input_tag(),
        game.online_play.notice_text()
    );
    {
        let Mode::Menu(Menu::LobbyResults(r)) = &game.mode else { unreachable!() };
        let rows: Vec<_> = r.rows.iter().map(|r| (r.place, r.name.as_str(), r.time.clone())).collect();
        assert_eq!(
            rows,
            vec![(Some(1), "Guest", OnlineTime::Score(10_000)), (Some(2), "Host", OnlineTime::Score(4321))],
            "highest score first"
        );
        assert_eq!(r.player, Some(1), "the host's own row");
    }
    assert_eq!(host_status(&bot), Some(FinishStatus::Finished));
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::LanLobby(_))), "Continue: the LAN lobby");
    assert!(game.online_play.net.is_none(), "out of the room");
    crate::menus::lan_lobby::TEST_DISCOVERY.with(|c| c.set(None));
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A lobby Drag: the host's engine blows after the green (the original's racer status 8), the guest finishes; Event
/// Results lists the guest first with its time and the host with no time, and Continue goes to the LAN lobby.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_lobby_drag_race_lists_a_blown_engine_as_did_not_finish_on_event_results() {
    use ob_menus::frontend::screens::OnlineTime;
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir) = lobby_host("drag");
    let setup = setup_of(&mut game, screens::QrMode::Drag);
    lobby_race_loaded_as(&mut game, &mut bot, setup);
    bot.net.race_ready();
    assert!(play_until(&mut game, &mut bot, 20.0, |g, _| matches!(g.online_play.stage, Stage::Armed { .. })));
    let Stage::Armed { go_at_us, .. } = game.online_play.stage else { unreachable!() };
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| g.online_play.stage == Stage::Running));
    let clock = |g: &Game| if let Mode::Race(r) = &g.mode { r.timing.clock } else { f32::NAN };
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| clock(g) >= 0.5), "the green has passed");
    let t = clock(&game);
    {
        let Mode::Race(r) = &mut game.mode else { unreachable!() };
        r.racers.me.dropped = Some(8);
        r.racers.me.finished = Some(t);
    }
    assert!(game.online_race_finished(t).is_some(), "the blown engine ends the race for the game");
    assert!(matches!(game.mode, Mode::Race(_)), "a lobby race waits on the results");
    // The guest finishes once a believable time has passed.
    let min_ms = game.online_track_table().min_race_ms(&setup).expect("the track is known");
    let bot_ms = min_ms.max(2_000) + 500;
    assert!(play_until(&mut game, &mut bot, 90.0, |g, _| g.online_play.net.as_ref().unwrap().server_time_us()
        >= go_at_us + u64::from(bot_ms) * 1000 + 1_500_000));
    bot.net.finish(bot_ms);
    assert!(
        play_until(&mut game, &mut bot, 30.0, |g, _| matches!(g.mode, Mode::Menu(Menu::LobbyResults(_)))),
        "the room's results open Event Results"
    );
    {
        let Mode::Menu(Menu::LobbyResults(r)) = &game.mode else { unreachable!() };
        let rows: Vec<_> = r.rows.iter().map(|r| (r.place, r.name.as_str(), r.time.clone())).collect();
        assert_eq!(
            rows,
            vec![(Some(1), "Guest", OnlineTime::Time(bot_ms)), (Some(2), "Host", OnlineTime::NoTime)],
            "the finisher first, the blown engine with no time"
        );
    }
    assert_eq!(host_status(&bot), Some(FinishStatus::DidNotFinish));
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::LanLobby(_))), "Continue: the LAN lobby");
    crate::menus::lan_lobby::TEST_DISCOVERY.with(|c| c.set(None));
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}
