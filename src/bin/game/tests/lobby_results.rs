//! #752: the end of a race from the LAN lobby. The room's results come through the real protocol (an in-process server
//! and three bot games on loopback: a winner, a racer whose race ended without a finish and a player busy in a career
//! race that sits the race out); the original's Event Results is filled from them, and Continue leaves the room for the
//! LAN tab, the same at 30, 60, 120 and 200 fps. The race itself (#751) is not needed: the bots report their ends.

use super::online_e2e::{Bot, SERIAL, car_at};
use crate::menus::lobby_results::{SatOutLine, result_rows};
use crate::online_net::{Link, NetEvent, ResultLine};
use crate::*;
use ob_menus::frontend::screens::{OnlineResults, OnlineTime};
use ob_net_proto::{Activity, FinishStatus, RaceSetup, RaceValue};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

/// The room's results as the host's game gets them: the lines and the players that sat the race out.
fn room_results() -> (Vec<ResultLine>, Vec<SatOutLine>, Option<u32>) {
    let mut s = ob_server::Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config.countdown_us = 300_000;
    s.config.load_timeout_us = 3_000_000;
    let server = s.start().expect("server starts");
    let code = server.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let mut ann = Bot::join("Ann", &code, 0);
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end && ann.net.link != Link::Online {
        ann.pump(Some(&car_at(5.0)));
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(ann.net.is_host(), "Ann hosts");
    let mut bo = Bot::join("Bo", &code, 1);
    let mut cid = Bot::join("Cid", &code, 2);
    let mut picked = false;
    let mut ready = [false; 2];
    let mut ended = false;
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        ann.pump(Some(&car_at(5.0)));
        bo.pump(Some(&car_at(9.0)));
        // Cid is in a career race all along (#767): the server leaves it out of the load.
        cid.net.set_activity(Activity::CareerRace);
        cid.pump(None);
        // The pick once the room lists Cid in its career race.
        let cid_busy = ann.net.room.as_ref().is_some_and(|r| {
            r.players.len() == 3
                && r.players.iter().any(|p| p.profile.name == "Cid" && p.activity == Activity::CareerRace)
        });
        if !picked && cid_busy {
            ann.net.pick_race(RaceSetup::sprint(0));
            picked = true;
        }
        for (i, b) in [&mut ann, &mut bo].into_iter().enumerate() {
            if !ready[i] && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. })) {
                b.net.race_ready();
                ready[i] = true;
            }
        }
        let go = ann.events.iter().find_map(|e| if let NetEvent::Go { go_at_us } = e { Some(*go_at_us) } else { None });
        if let Some(go) = go
            && !ended
            && ann.net.server_time_us() >= go + 2_000_000
        {
            ann.net.finish_value(RaceValue::Time(1_900));
            bo.net.did_not_finish();
            ended = true;
        }
        if ann.events.iter().any(|e| matches!(e, NetEvent::Results { .. })) {
            break;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    let lines = ann
        .events
        .iter()
        .find_map(|e| if let NetEvent::Results { lines, .. } = e { Some(lines.clone()) } else { None })
        .unwrap_or_else(|| {
            panic!("the room's results reached the host (picked {picked}, ended {ended}): {:?}", ann.events)
        });
    let sat_out = ann
        .events
        .iter()
        .filter_map(|e| match e {
            NetEvent::SatOut { name, car, activity } => {
                Some(SatOutLine { name: name.clone(), car: *car, activity: *activity })
            }
            _ => None,
        })
        .collect();
    (lines, sat_out, ann.net.me)
}

fn car_names(c: u16) -> Option<String> {
    ["350Z", "COROLLA", "240SX"].get(usize::from(c)).map(|s| s.to_string())
}

/// The protocol's results (RaceEvent::Results and SatOut, version 4) as Event Results rows.
#[test]
fn the_room_results_fill_event_results() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (lines, sat_out, me) = room_results();
    let (rows, player) = result_rows(&lines, &sat_out, me, car_names);
    let view: Vec<_> = rows.iter().map(|r| (r.place, r.name.as_str(), r.car.as_str(), r.time.clone())).collect();
    assert_eq!(
        view,
        [
            (Some(1), "Ann", "350Z", OnlineTime::Time(1_900)),
            (Some(2), "Bo", "COROLLA", OnlineTime::NoTime),
            (None, "Cid", "240SX", OnlineTime::SatOut("In a career race".into())),
        ]
    );
    assert_eq!(player, Some(0), "the host's own row is highlighted");
    assert!(lines.iter().any(|l| l.status == FinishStatus::DidNotFinish));
}

/// A recorded results message, as the host's game decoded it.
fn recorded() -> (Vec<ResultLine>, Vec<SatOutLine>) {
    let line = |player: u32, place: u8, status: FinishStatus, ms: Option<u32>| ResultLine {
        player,
        name: ["Night Rider", "Apex", "Ghost"][player as usize].into(),
        car: Some(player as u16),
        place,
        status,
        value: ms.map(RaceValue::Time),
        time_ms: ms,
        flagged: false,
    };
    (
        vec![
            line(0, 1, FinishStatus::Finished, Some(61_240)),
            line(1, 2, FinishStatus::Finished, Some(63_870)),
            line(2, 3, FinishStatus::Left, None),
        ],
        vec![SatOutLine { name: "Mia".into(), car: Some(0), activity: Activity::Shop }],
    )
}

/// Event Results stays until Continue, whatever the frame rate; Continue leaves for what UI_Main's LAN opens (the LAN
/// tab's lobby), never back to a game room, and the screen is the room's race for the busy rule until then.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn continue_returns_to_the_lan_tab_at_30_60_120_and_200_fps() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut game = Game::new().unwrap();
    game.drop_drive();
    // What UI_Main's LAN opens in this build (the lobby of #747 once online play is on and it is in).
    game.mode = game.icon_menu(MenuKind::Main);
    game.act(Action::Lan, MenuKind::Main).unwrap();
    let Mode::Menu(lan) = &game.mode else { panic!("the LAN tab is a menu") };
    let lan = std::mem::discriminant(lan);
    let (lines, sat_out) = recorded();
    for hz in [30u32, 60, 120, 200] {
        game.mode = game.icon_menu(MenuKind::Main);
        let now = game.now();
        game.lobby_results_open(&lines, &sat_out, now);
        let Mode::Menu(Menu::LobbyResults(r)) = &game.mode else { panic!("{hz} fps: Event Results is up") };
        assert_eq!(r.rows.len(), 4, "{hz} fps: three racers and the player that sat out");
        assert!(!r.host && r.help_mask() == ob_menus::frontend::screens::online_results::RESULTS_MASK);
        for _ in 0..hz {
            game.step_for(1.0 / hz as f32).unwrap();
        }
        assert!(matches!(game.mode, Mode::Menu(Menu::LobbyResults(_))), "{hz} fps: the screen waits for Continue");
        assert_eq!(game.online_doing(), crate::online_race::Doing::OnlineRace, "{hz} fps: still the room's race");
        // No Back on the results (UI_PostRaceResults has none), and Restart is the host's only.
        game.menu_key(Key::Back).unwrap();
        game.menu_key(Key::Button1).unwrap();
        assert!(matches!(game.mode, Mode::Menu(Menu::LobbyResults(_))), "{hz} fps: Back and Button1 do nothing");
        game.menu_key(Key::Accept).unwrap();
        let Mode::Menu(m) = &game.mode else { panic!("{hz} fps: a menu after Continue") };
        assert_eq!(std::mem::discriminant(m), lan, "{hz} fps: Continue opens the LAN tab");
        assert!(game.online_play.net.is_none(), "{hz} fps: out of the room");
    }
}

/// The host's help bar gets Restart only once Restart is wired (#751); a client's never.
#[test]
fn restart_waits_for_the_race_start() {
    let r = |host| OnlineResults {
        rows: Vec::new(),
        player: None,
        host,
        restart: crate::menus::lobby_results::RESTART_WIRED,
        opened: 0.0,
    };
    assert_eq!(r(false).help_mask() & ob_menus::frontend::screens::online_results::RESTART_BIT, 0);
    assert_eq!(
        r(true).help_mask() & ob_menus::frontend::screens::online_results::RESTART_BIT != 0,
        crate::menus::lobby_results::RESTART_WIRED
    );
}

/// With online play on, a host's Continue ends its room and lands on #747's lobby (PC_OL_Lobby), which asks the
/// network again; never the game room.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn continue_lands_on_the_lan_lobby_with_online_on() {
    use crate::menus::lan_lobby::TEST_DISCOVERY;
    use crate::online_session::TEST_PORT;
    use ob_launcher::launcher::online::{OnlinePrefs, identity_file};
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("ob-lobby-results-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let quiet = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    TEST_PORT.with(|c| c.set(Some(0)));
    TEST_DISCOVERY.with(|c| c.set(Some(quiet)));
    let mut game = Game::new().unwrap();
    let p = OnlinePrefs { on: true, name: "Ann".into(), address: "127.0.0.1".into(), ..Default::default() };
    game.online_play.settings = Some(p.settings(&identity_file(&dir)));
    game.online_session_start(ob_net::session::Room::Host).expect("hosts");
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end && !game.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online && n.is_host())
    {
        game.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(game.online_play.net.as_ref().is_some_and(|n| n.is_host()), "the game hosts its room");
    let (lines, sat_out) = recorded();
    let now = game.now();
    game.lobby_results_open(&lines, &sat_out, now);
    let Mode::Menu(Menu::LobbyResults(r)) = &game.mode else { panic!("Event Results is up") };
    assert!(r.host, "the host's results");
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::LanLobby(_))), "Continue: the LAN lobby");
    assert!(game.online_play.net.is_none(), "out of the room");
    assert!(game.online_play.lan_search.is_some(), "the lobby asks the network again");
    TEST_PORT.with(|c| c.set(None));
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A race of a lobby made on a server (the Online Main Menu holds the server): Continue ends at its Server Lobby, not the
/// LAN lobby (#775).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn continue_after_a_server_lobby_race_lands_on_the_server_lobby() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut game = Game::new().unwrap();
    let link = crate::menus::online_main::ServerLink { addr: "203.0.113.5:27040".parse().unwrap(), cert: [0; 32], key: None };
    let state = crate::menus::online_main::OnlineMainState {
        server: "203.0.113.5:27040".into(),
        players: None,
        profile: "ANN".into(),
        connected: true,
        link: Some(link),
    };
    game.mode = game.online_main_enter(state);
    let (lines, sat_out) = recorded();
    let now = game.now();
    game.lobby_results_open(&lines, &sat_out, now);
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::ServerLobby(_))), "Continue: the Server Lobby");
}
