//! Spike #741: the room's race loaded from the front end (the LAN tab's lobby) and not from free roam. The game hosts
//! from the main menu with no world loaded and a bot guest; the pick reaches the game there. Without the opt-in the
//! game sits the race out (today's rule); with it the race loads through Quick Race's own loader (no rivals, no
//! traffic), is held for the go time and starts, as from free roam.

use super::online_e2e::{Bot, SERIAL, play_until};
use crate::online_net::{Link, NetEvent, OnlineConfig, Role};
use crate::online_race::Stage;
use crate::*;
use ob_net::JoinCode;
use ob_net_proto::{RaceMode, RaceSetup};
use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

/// A real game on its main menu (no world loaded, the Quick Race car picked) hosting a room with a bot guest in it.
fn host_in_front_end(tag: &str) -> (Game, Bot, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("ob-online-fe-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut game = Game::new().unwrap();
    game.drop_drive();
    game.mode = game.icon_menu(MenuKind::Main);
    // The car the lobby's Game Room would pick (Quick Race's car select leaves it here).
    game.quick.car = Some("350Z".into());
    let cfg = OnlineConfig {
        name: "Host".into(),
        role: Role::Host { identity: dir.join("id"), advertise: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), port: 0, portmap: None, status_file: None },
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
    assert!(game.sim.drive.is_none() && matches!(game.mode, Mode::Menu(_)), "still in the front end");
    (game, bot, dir)
}

fn circuit(game: &mut Game) -> RaceSetup {
    let track = game.quick_track_select(screens::QrMode::Circuit, 0.0).unwrap().tracks[0].number;
    RaceSetup { mode: RaceMode::Circuit, track: u32::from(track), laps: 2, options: 0 }
}

/// Today's rule: a game in the front end is busy, so it sits the race out (the server counts it out after the load
/// time-out).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn without_the_opt_in_the_front_end_sits_the_race_out() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir) = host_in_front_end("off");
    let setup = circuit(&mut game);
    game.online_play.net.as_ref().unwrap().pick_race(setup);
    assert!(play_until(&mut game, &mut bot, 20.0, |_, b| b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))));
    play_until(&mut game, &mut bot, 1.0, |_, _| false);
    assert!(matches!(game.mode, Mode::Menu(_)), "not loaded");
    assert_eq!(game.online_play.stage, Stage::None);
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// With the opt-in the pick loads the race from the main menu through Quick Race's loader: alone on the grid (no
/// rivals, no traffic), held until the go time, then running; the finish is reported to the room.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_front_end_loads_the_rooms_race_and_starts_it_on_the_go_time() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir) = host_in_front_end("on");
    // The lobby's screen (the LAN tab's online screen stands for the Game Room until #749) and its entry.
    let now = game.now();
    game.mode = game.lan_online_open(now);
    game.online_lobby_enter();
    let setup = circuit(&mut game);
    // The room learns that this game can be loaded from the front end (#767: the server loads only those).
    assert!(
        play_until(&mut game, &mut bot, 10.0, |g, _| {
            let n = g.online_play.net.as_ref().unwrap();
            n.room.as_ref().is_some_and(|r| r.players.iter().any(|p| Some(p.id) == n.me && p.activity.loadable()))
        }),
        "the room knows the front end can be loaded"
    );
    game.online_play.net.as_ref().unwrap().pick_race(setup);
    let asked = Instant::now();
    assert!(
        play_until(&mut game, &mut bot, 40.0, |g, b| matches!(g.mode, Mode::Race(_))
            && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))),
        "loaded from the front end"
    );
    eprintln!("spike #741: pick to loaded race from the main menu: {:.2} s", asked.elapsed().as_secs_f64());
    assert!(matches!(game.online_play.stage, Stage::Ready { .. }), "ready and held: {:?}", game.online_play.stage);
    {
        let Mode::Race(r) = &game.mode else { unreachable!() };
        assert!(r.racers.rivals.is_empty(), "no rivals");
        let ty = ob_menus::frontend::quick_race::race_type(screens::QrMode::Circuit);
        assert_eq!((game.settings.qr[ty].opponents, game.settings.qr[ty].traffic), (0, 0), "no rivals, no traffic");
        assert_eq!(u32::from(game.settings.qr[ty].track), setup.track);
    }
    bot.net.race_ready();
    assert!(play_until(&mut game, &mut bot, 20.0, |g, _| matches!(g.online_play.stage, Stage::Armed { .. })));
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| g.online_play.stage == Stage::Running), "released");
    assert!(game.online_race_finished(61.0).is_some(), "the finish is reported");
    assert_eq!(game.online_play.reported_time_ms, Some(61_000));
    // What is missing for the lobby (#752): the finish goes on to free roam, not back to the Game Room.
    eprintln!("spike #741: after the finish the game is in {}", if matches!(game.mode, Mode::Explore) { "free roam" } else { "another mode" });
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}
