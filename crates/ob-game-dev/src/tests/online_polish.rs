//! Online play's small fixes: what the HUD's online lines and the online menus show and say.

use crate::online_race::HUD_PLACE;
use crate::*;
use ob_render::render::display::UiFrame;

/// The common screen shapes, from 4:3 to 32:9 and a portrait one.
const SIZES: [(u32, u32); 9] = [
    (640, 480),
    (1024, 768),
    (1280, 1024),
    (1280, 720),
    (1920, 1080),
    (1920, 1200),
    (2560, 1080),
    (3440, 1440),
    (5120, 1440),
];

/// Every online line stands whole on the screen at every common size, with HUD Layout Centered and Full Width: nothing of
/// it is outside the canvas its quads are cut to, and at 16:9 and narrower it stays where it was (14 canvas units in).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_online_lines_are_whole_at_every_size() {
    let mut game = Game::new().unwrap();
    game.mode = Mode::Explore;
    game.online_play.note_for_shot("The connection to Bayview Nights was lost. You drive on offline.");
    for size in SIZES {
        let mut quads = Vec::new();
        game.online_hud(size, &mut quads);
        assert!(quads.len() > 20, "{size:?}: the note is drawn");
        for full in [false, true] {
            let frame = UiFrame::with_hud(size, full);
            let left = frame.to_pixels(Vec2::new(14.0, 14.0), HUD_PLACE);
            if size.0 * 9 <= size.1 * 16 {
                assert!((left.x - 14.0 * frame.scale.0).abs() < 1.5, "{size:?}: {left:?}");
            }
            for q in &quads {
                let (x, y, w, h) = frame.scissor(q.place);
                let (a, b) = (frame.to_pixels(q.rect[0], q.place), frame.to_pixels(q.rect[1], q.place));
                assert!(a.x >= x as f32 && a.y >= y as f32, "{size:?} full {full}: {a:?} is cut");
                assert!(b.x <= (x + w) as f32 && b.y <= (y + h) as f32, "{size:?} full {full}: {b:?} is cut");
            }
        }
    }
}

/// A stand-in for a server's answer to the info question: `version` is what it says it speaks.
fn answering(version: u16) -> std::net::SocketAddr {
    use ob_net_proto::query::{Answer, ServerInfo, decode_question, encode_answer};
    let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = s.local_addr().unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
    std::thread::spawn(move || {
        let mut buf = [0u8; 2048];
        while let Ok((n, from)) = s.recv_from(&mut buf) {
            let Ok(q) = decode_question(&buf[..n]) else { continue };
            let info =
                ServerInfo { version, features: 0, players: 3, max_players: 320, name: Some("Night Track".into()) };
            let _ = s.send_to(&encode_answer(&Answer { nonce: q.nonce, info }).unwrap(), from);
        }
    });
    addr
}

/// Connect asks which online version the server speaks: another one stops there with the words Refresh gives, the same
/// one goes on, and a server that does not answer the question is let through.
#[test]
fn connect_names_another_version_at_once() {
    use crate::menus::online_server::ask_server;
    let ours = ob_net_proto::PROTOCOL_VERSION;
    let wait = std::time::Duration::from_secs(5);
    let old = ask_server(answering(ours - 1), wait).expect_err("an older server is named");
    assert!(old.contains("older than this game") && old.contains("127.0.0.1"), "{old}");
    let new = ask_server(answering(ours + 1), wait).expect_err("a newer server is named");
    assert!(new.contains("This game is older"), "{new}");
    assert_eq!(ask_server(answering(ours), wait), Ok(Some("Night Track".into())));
    let quiet = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    assert_eq!(ask_server(quiet.local_addr().unwrap(), std::time::Duration::from_millis(60)), Ok(None));
}

/// The live order drops a racer that left the room on the road, keeps one that left after its finish, and drops nobody
/// while the room's players are not known (the room being carried on after its host left).
#[test]
fn a_racer_that_left_is_not_counted_any_more() {
    let mut order = crate::online_race::RaceOrder::default();
    order.runs.insert(2, Default::default());
    order.runs.insert(3, ob_world::progress::Progress { finished: Some(61.5), ..Default::default() });
    let racers = [2, 3, 4];
    assert_eq!(order.still_counted(&racers, Some(&[1, 2, 3, 4])), [2, 3, 4]);
    assert_eq!(order.still_counted(&racers, Some(&[1, 4])), [3, 4], "2 left on the road, 3 had finished");
    assert_eq!(order.still_counted(&racers, None), [2, 3, 4]);
    // The room carried on after its host (2) left: everybody may return while the takeover runs; then the host is out at
    // once and the others when they have had the time.
    use crate::online_race::Takeover;
    let may = |ago: Option<u64>| {
        let t = Takeover::for_test(2, ago.map(std::time::Duration::from_secs));
        [t.may_return(2), t.may_return(4)]
    };
    assert_eq!([may(None), may(Some(0)), may(Some(60))], [[true, true], [false, true], [false, false]]);
}

/// The places beside free roam's start: enough for a full room, each on flat ground with no wall in it, off the roads and
/// apart from each other and from the start; players entering one after the other get different ones, and a place
/// somebody stands on is left out.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn players_enter_the_shared_world_beside_each_other() {
    use crate::online_spawn::{pick, places};
    let mut game = Game::new().unwrap();
    game.race_flow.quick_free_run = true;
    game.explore(None).unwrap();
    let d = game.sim.drive.as_ref().unwrap();
    let (at, heading) = (d.state.position, d.state.heading());
    let roads = game.sim.traffic.as_ref().map(|t| &t.routes);
    assert!(roads.is_some());
    let list = places(&d.world, roads, at, heading);
    println!(
        "start {at:?} {heading}: {} places: {:?}",
        list.len(),
        list.iter().map(|p| (*p - at).round()).collect::<Vec<_>>()
    );
    assert!(list.len() >= 7, "{} places", list.len());
    for (i, p) in list.iter().enumerate() {
        assert!(p.distance(at) > 3.0 && p.distance(at) < 40.0, "{p:?}");
        assert!(list[..i].iter().all(|q| q.distance(*p) > 3.0), "{p:?} is taken twice");
        let set = ob_sim::drive::CarState::placed(&d.car.car_type, &d.world, *p, heading);
        assert!((set.position.z - d.state.position.z).abs() < 1.6, "{p:?}: {:?}", set.position);
    }
    let taken: Vec<Vec3> = (1..=7).map(|id| pick(&list, id, &[]).unwrap()).collect();
    for (i, p) in taken.iter().enumerate() {
        assert!(taken[..i].iter().all(|q| q.distance(*p) > 3.0));
    }
    assert_ne!(pick(&list, 1, &[taken[0]]), Some(taken[0]));
    assert_eq!(pick(&list, 1, &list), None);
    // A car in this one is told from the ones beside it.
    use crate::online_spawn::stands_in;
    let ahead = Vec3::new(heading.cos(), heading.sin(), 0.0);
    assert!(stands_in(at, heading, at) && stands_in(at, heading, at + ahead * 4.0));
    assert!(!stands_in(at, heading, at + ahead * 6.0));
    assert!(list.iter().all(|p| !stands_in(at, heading, *p)));
}

/// Another player's tyres as worked out from its poses, against the tyres the same car really had: standing at idle and
/// driving off gently they are quiet, a full-throttle start and a slide smoke for about as long as they did, and the
/// smoke and the tyre sound come out of the game's own effects.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn another_players_tyres_smoke_when_they_did() {
    use ob_presence::{Feed, PoseSample};
    let mut game = Game::new().unwrap();
    game.race_flow.quick_free_run = true;
    game.settings.players[0].stability_off = true;
    game.explore(None).unwrap();
    let (tx, rx) = ob_presence::feed();
    game.online.attach(rx);
    let name = game.sim.drive.as_ref().unwrap().car.car_type.name.clone();
    game.online.models.insert(name.clone(), Some(Arc::new(Car::load(&game.game_data.root, &name).unwrap())));
    tx.send(Feed::Join { id: 5, name: "Bo".into() });
    tx.send(Feed::Car { id: 5, car: name });
    // (from, to, throttle, steer, handbrake, what it is)
    let parts = [
        (0.0, 2.0, 0.0, 0.0, 0.0, "standing"),
        (2.0, 6.0, 1.0, 0.0, 0.0, "full throttle"),
        (6.0, 9.0, 1.0, -1.0, 0.0, "full lock"),
        (9.0, 11.0, 0.3, 1.0, 1.0, "handbrake"),
        (11.0, 14.0, 0.0, 0.0, 0.0, "rolling out"),
    ];
    let slides = |s: &CarState| {
        (2..4).any(|i| s.wheels[i].on_ground && s.wheels[i].exported_slip.hypot(s.wheels[i].lateral_slip) > 5.0)
    };
    let mut heard = 0;
    for (from, to, throttle, steer, handbrake, what) in parts {
        let (mut did, mut shown, mut puffs) = (0.0f32, 0.0f32, 0);
        for tick in (from * 60.0) as u32..(to * 60.0) as u32 {
            let t = f64::from(tick) / 60.0;
            let d = game.sim.drive.as_mut().unwrap();
            let controls = Controls { throttle, steer, handbrake, ..Default::default() };
            d.step(controls, 1.0 / 60.0, &mut ob_core::game_rng::GameRng::default(), &mut Default::default());
            let s = &d.state;
            if slides(s) {
                did += 1.0 / 60.0;
            }
            let gear = s.drivetrain.as_ref().map_or(0, |t| t.gear as i8 - 1);
            if tick % 2 == 0 {
                let sample = PoseSample {
                    time_s: t,
                    position: s.position.to_array(),
                    rotation: s.orientation.to_array(),
                    velocity: s.velocity.to_array(),
                    steer: s.steer_degrees / 45.0,
                    throttle: s.last_gas,
                    rpm: s.shown_rpm,
                    speed: s.speed(),
                    gear,
                    ..Default::default()
                };
                tx.send(Feed::Pose { id: 5, sample });
            }
            let at = s.position;
            game.online.step_at(t, at, false);
            game.online.step_tyres(t, at, &game.sim.drive.as_ref().unwrap().world);
            let theirs = game.online.smoking().into_iter().flatten().next().map(|(_, s)| s.clone());
            if theirs.as_ref().is_some_and(slides) {
                shown += 1.0 / 60.0;
            }
            // Only the other car's tyres: the own car is put out of the effects' reach.
            let view = game.sim.view.as_mut().unwrap();
            view.effects.system.particles.clear();
            if let Some(s) = theirs.as_ref() {
                let d = game.sim.drive.as_ref().unwrap();
                let (settings, order) = (game.pacing.tick_settings, view.effects.order);
                let cars = [None, Some((&d.car, s))];
                view.effects.step_in_order(&d.world, at, &cars, &[], order, 1.0 / 60.0, &settings);
                puffs += view.effects.system.particles.len();
            }
            let voices = game.remote_voices();
            heard = heard.max(voices.len());
        }
        println!("{what}: slid {did:.2} s, shown {shown:.2} s, {puffs} puffs");
        assert!((did - shown).abs() < 0.8, "{what}: slid {did:.2} s, shown {shown:.2} s");
        if what == "standing" {
            assert!(shown == 0.0 && puffs == 0, "{what}: {puffs} puffs");
        }
        if did > 1.0 {
            assert!(puffs > 10, "{what}: {puffs} puffs");
        }
    }
    assert_eq!(heard, 1, "its engine and tyres have a voice");
}

/// In a race another player's engine is mixed as a rival's: standing where a rival stands, at its engine speed, both get
/// the same levels. (Without a place in the race's mix it played at full level however far away it was.)
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn another_players_engine_is_as_loud_as_a_rivals_in_a_race() {
    use ob_presence::{Feed, PoseSample};
    let mut game = Game::new().unwrap();
    game.audio = Some(game.new_audio(ob_audio::audio::mixer::Mixer::offline(48_000)));
    let events = game.game_data.career.stage_events(&game.game_data.root, 1);
    let e = events.iter().find(|e| e.kind == career::EventKind::Circuit).unwrap().index;
    game.start_race(e, false, false).unwrap();
    game.sim.scene = None;
    let (tx, rx) = ob_presence::feed();
    game.online.attach(rx);
    let Mode::Race(r) = &game.mode else { panic!("no race") };
    let name = r.racers.rivals[0].car.car_type.name.clone();
    game.online.models.insert(name.clone(), Some(Arc::new(Car::load(&game.game_data.root, &name).unwrap())));
    tx.send(Feed::Join { id: 5, name: "Bo".into() });
    tx.send(Feed::Car { id: 5, car: name });
    // On the run's own clock, not the wall's. (`online_frame` would show nobody: this race is not the room's.)
    for tick in 0..60 {
        let t = f64::from(tick) / 60.0;
        let Mode::Race(r) = &game.mode else { panic!("no race") };
        let s = &r.racers.rivals[0].state;
        let sample = PoseSample {
            time_s: t,
            position: s.position.to_array(),
            rotation: s.orientation.to_array(),
            rpm: s.shown_rpm(),
            ..Default::default()
        };
        tx.send(Feed::Pose { id: 5, sample });
        let at = game.sim.drive.as_ref().unwrap().state.position;
        game.online.step_at(t, at, false);
        game.step_for(1.0 / 60.0).unwrap();
    }
    assert_eq!(game.remote_voices().len(), 1);
    let Mode::Race(r) = &game.mode else { panic!("no race") };
    let n = r.racers.rivals.len();
    let levels = &game.audio.as_ref().unwrap().ai_levels;
    assert_eq!(levels.len(), n + 1, "the other player has a place of its own after the rivals");
    let (rival, other) = (levels[0].level(0, 0), levels[n].level(0, 0));
    println!("engine level: rival {rival}, other player {other}, full {}", 0x7FFF);
    assert!(rival > 0 && rival < 0x7FFF, "{rival}");
    assert!((rival - other).abs() * 50 <= rival, "rival {rival}, other player {other}");
}
