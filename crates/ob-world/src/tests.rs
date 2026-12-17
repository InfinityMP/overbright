//! A car driven through `World` with no window, graphics, audio or game pad (the crate has none of them to open).
use crate::testkit;
use crate::{TickInputs, World, WorldSetup};
use glam::{Vec2, Vec3};
use ob_assets::car::Car;
use ob_assets::world::World as Region;
use ob_sim::chase::VIEW_ORDER;
use ob_sim::drive::Controls;

/// A free-roam spot in Bayview with open road ahead along this heading (the stability-control run of the original
/// starts there).
const START: Vec2 = Vec2::new(462.416, -46.1571);
const HEADING: f32 = 3.0;

pub(crate) fn world(seed: u32) -> World {
    let root = testkit::game_root();
    let region = Region::load(&root, "L4RA").unwrap();
    let car = Car::load(&root, "240SX").unwrap();
    let z = region.road_height_below(START.extend(30.0)).unwrap();
    let mut w = World::new(
        WorldSetup {
            region: "L4RA".into(),
            world: region,
            car,
            at: START.extend(z),
            heading: HEADING,
            camera_kind: VIEW_ORDER[0],
            fov_offset: 0.0,
            clock: None,
            lens: None,
        },
        seed,
    );
    w.drive.place_reset(START.extend(z), HEADING);
    w
}

/// Full throttle for `seconds` of 1/60 s ticks; the car's state bits at the end.
fn run(w: &mut World, seconds: f32) -> [u32; 7] {
    let input = TickInputs { controls: Controls { throttle: 1.0, ..Default::default() }, dt: 1.0 / 60.0 };
    for _ in 0..(seconds * 60.0) as u32 {
        w.step(&input);
    }
    let s = &w.drive.state;
    let (p, v) = (s.position, s.velocity);
    [p.x, p.y, p.z, v.x, v.y, v.z, s.orientation.w].map(f32::to_bits)
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_car_drives_with_no_window() {
    testkit::game();
    let mut w = world(7);
    let start = w.drive.state.position;
    run(&mut w, 5.0);
    let s = &w.drive.state;
    assert!((s.position - start).truncate().length() > 30.0, "the car moved on: {:?} -> {:?}", start, s.position);
    assert!(s.velocity.length() > 12.0, "the car is fast after 5 s of throttle: {}", s.velocity.length());
    assert!(s.position.z.is_finite() && (s.position.z - start.z).abs() < 20.0, "the car stays on the road");
    assert!(w.drive.world_clock.tick > 0, "the world clock ran");
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_same_run_gives_the_same_bits() {
    testkit::game();
    let (mut a, mut b) = (world(7), world(7));
    assert_eq!(run(&mut a, 3.0), run(&mut b, 3.0));
    assert_eq!(a.drive.roam.place_index, b.drive.roam.place_index);
    let v: Vec3 = a.drive.state.velocity;
    assert!(v.is_finite());
}

/// The Test Run races (dyno `TEST_RUNS`): a track on region L4RG with no opponents, one per race kind.
const TEST_RUNS: [(u16, ob_core::race_mode::RaceMode, u32); 4] = [
    (4705, ob_core::race_mode::RaceMode::FreeRoam, 10),
    (4709, ob_core::race_mode::RaceMode::Drag, 1),
    (4708, ob_core::race_mode::RaceMode::Drift, 10),
    (4708, ob_core::race_mode::RaceMode::StreetX, 10),
];

/// A career track record with only what a route's load reads: the number and the region (the 40xx tracks are the
/// city's, L4RA; the rest here are L4RG's).
pub(crate) fn test_track(number: u16) -> ob_map::frontend::career::Track {
    ob_map::frontend::career::Track {
        number,
        order: 0,
        hidden: false,
        icon: 0,
        drift_kind: 0,
        reversible: false,
        name: String::new(),
        path: String::new(),
        region: if number / 100 == 40 { "L4RA" } else { "L4RG" }.into(),
        flags: 0,
        length: 0,
        default_record: [0.0; 2],
        map_left: 0.0,
        map_top: 0.0,
        map_size: 0.0,
        map_zoom: 0.0,
        map_window: [0.0; 3],
        map_window_fixed: false,
        traffic: [0; 8],
        traffic_with: [0.0; 4],
        start_kind: 0,
        start_gap: [None; 2],
        drag_fill: [0.0; 2],
    }
}

/// One Test Run raced through `session::Session` with no window: the countdown, the green light and `secs` of
/// throttle. The race clock and the car's state bits at the end.
fn race_run(number: u16, mode: ob_core::race_mode::RaceMode, laps: u32, secs: f32) -> (f32, [u32; 7]) {
    use crate::session::{Session, TickInput, WorldMode};
    use crate::Race;
    let root = testkit::game_root();
    let track = test_track(number);
    let route = ob_map::frontend::career::load_route(&root, &track, false).unwrap();
    let (at, heading) = route.grid.first().copied().expect("the route has a grid");
    let laps = if route.loops { laps } else { 1 };
    let mut w = World::new(
        WorldSetup {
            region: "L4RG".into(),
            world: Region::load(&root, "L4RG").unwrap(),
            car: Car::load(&root, "240SX").unwrap(),
            at,
            heading,
            camera_kind: VIEW_ORDER[0],
            fov_offset: 0.0,
            clock: None,
            lens: None,
        },
        7,
    );
    let z = w.drive.world.grid_height(at);
    w.drive.place(Vec3::new(at.x, at.y, z), heading);
    w.drive.car.set_race(mode);
    w.drive.state.start_race(mode);
    w.drive.state.held = true;
    let mut race = Race::new(route, laps, mode, true, None, None, false);
    race.order = vec![0];
    race.test = Some((number, mode));
    race.racers.me.place_on_road(&race.route, at.truncate());
    race.reference = race.lap_reference();
    // The player's car follows the route itself (the autopilot past the line, driving from the grid as the map
    // editor's simulation does), so a track with corners is run past its first one.
    race.racers.ai_routes = ob_sim::ai::route::AiRoutes::load(&root, &track, false)
        .ok()
        .map(|r| ob_sim::ai::route::AiRoutes { race_coords: true, ..r });
    if let Some(routes) = race.racers.ai_routes.as_ref() {
        let mut a = crate::Autopilot::new(&w.drive, routes, mode.drift());
        a.racing = true;
        race.autopilot = Some(a);
    }
    let ai = crate::setup_tests::ai_data();
    let triggers = ob_assets::frontend::career::triggers::RouteTriggers::load(&root);
    let mut drive = Some(w.drive.into_inner());
    let (mut scene, mut crowd, mut rng) = (None, None, ob_core::game_rng::GameRng::seeded(7));
    let dt = 1.0 / 60.0;
    let ticks = ((crate::race::COUNTDOWN + secs) * 60.0) as u32;
    for _ in 0..ticks {
        let mut s = Session { drive: &mut drive, race: Some(&mut race), scene: &mut scene, crowd: &mut crowd, rng: &mut rng };
        let input = TickInput {
            dt,
            world: WorldMode::Race,
            controls: Controls { throttle: 1.0, ..Default::default() },
            lap_info: false,
            camera: 0,
            fov_offset: 0.0,
            free_purge: false,
            ai: Some(&ai),
            route_triggers: &triggers,
            roam: None,
        };
        s.step(&input);
    }
    let s = &drive.unwrap().state;
    let (p, v) = (s.position, s.velocity);
    (race.timing.clock, [p.x, p.y, p.z, v.x, v.y, v.z, s.orientation.w].map(f32::to_bits))
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_race_kind_runs_with_no_window() {
    testkit::game();
    for (number, mode, laps) in TEST_RUNS {
        let (clock, bits) = race_run(number, mode, laps, 6.0);
        assert!(clock > 4.0, "{mode:?}: the countdown ran out and the race clock started: {clock}");
        let v = Vec3::new(f32::from_bits(bits[3]), f32::from_bits(bits[4]), f32::from_bits(bits[5]));
        // Every kind's car drives off and is still going after the route's first corners.
        assert!(v.length() > 2.0, "{mode:?}: the car left the grid: {v:?}");
        // The same run gives the same bits.
        assert_eq!(race_run(number, mode, laps, 6.0), (clock, bits), "{mode:?}");
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_free_roam_snapshot_restores_into_a_new_world_and_runs_on_identically() {
    use crate::setup_tests::world_hash;
    testkit::game();
    let step = |w: &mut World, n: u32, controls: Controls| -> Vec<u64> {
        let input = TickInputs { controls, dt: 1.0 / 60.0 };
        (0..n)
            .map(|_| {
                w.step(&input);
                world_hash(w)
            })
            .collect()
    };
    let drive = Controls { throttle: 1.0, steer: 0.1, ..Default::default() };
    let mut a = world(7);
    step(&mut a, 400, drive);
    let snap = a.snapshot().expect("a snapshot of free roam");
    let straight = step(&mut a, 400, drive);
    // A new world in the same process, driven another way first.
    let mut b = world(7);
    step(&mut b, 150, Controls { brake: 1.0, steer: -0.7, ..Default::default() });
    assert_ne!(world_hash(&b), world_hash(&a));
    b.restore(&snap).unwrap();
    assert_eq!(step(&mut b, 400, drive), straight, "the restored run is the uninterrupted one");
    a.restore(&snap).unwrap();
    assert_eq!(step(&mut a, 400, drive), straight, "restored in place");
}

/// The world driven in drawn frames of `fps` for `seconds` under `rules`: the (world tick, hash) after every frame,
/// and the verdict. Throttle held.
fn frames_run(rules: &crate::SessionRules, fps: u64, seconds: u64) -> (Vec<(u32, u64)>, crate::Verdict) {
    use crate::setup_tests::world_hash;
    let mut w = world(7);
    let mut clock = ob_core::frame_clock::TickClock::default();
    let input = crate::world_loop::LoopInput { held: 1 << ob_sim::pad::act::THROTTLE, ..Default::default() };
    let mut verdict = crate::Verdict::default();
    let mut out = Vec::new();
    for _ in 0..fps * seconds {
        w.advance_frame_under(&mut clock, 1_000_000_000 / fps, &input, rules, &mut verdict);
        out.push((w.drive.world_clock.tick, world_hash(&w)));
    }
    (out, verdict)
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_verified_run_at_15_fps_reaches_the_hash_of_200_fps_at_the_same_tick() {
    testkit::game();
    let on = crate::SessionRules::VERIFIED;
    let (slow, vs) = frames_run(&on, 15, 8);
    let (fast, vf) = frames_run(&on, 200, 8);
    assert!(vs.is_verifiable() && vf.is_verifiable());
    let &(tick, hash) = slow.last().unwrap();
    assert!(tick > 0);
    let at = fast.iter().find(|(t, _)| *t == tick).expect("200 fps passes the same world tick");
    assert_eq!(at.1, hash, "same tick, same state");
    // Every slow frame's state is one the fast run passed through.
    for (t, h) in &slow {
        assert_eq!(fast.iter().find(|(ft, _)| ft == t).map(|x| x.1), Some(*h), "tick {t}");
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn offline_frames_are_unchanged_by_the_rules_being_off() {
    testkit::game();
    // `advance_frame` (the offline call) and the same under the OFF rules are the same run at every rate.
    for fps in [15u64, 30, 60, 200] {
        let mut a = world(7);
        let mut clock = ob_core::frame_clock::TickClock::default();
        let input = crate::world_loop::LoopInput { held: 1 << ob_sim::pad::act::THROTTLE, ..Default::default() };
        let mut hashes = Vec::new();
        for _ in 0..fps * 3 {
            a.advance_frame(&mut clock, 1_000_000_000 / fps, &input);
            hashes.push((a.drive.world_clock.tick, crate::setup_tests::world_hash(&a)));
        }
        let (b, v) = frames_run(&crate::SessionRules::OFF, fps, 3);
        assert_eq!(hashes, b, "{fps} fps");
        assert!(v.is_verifiable());
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_game_forced_past_the_catch_up_cap_is_not_verifiable() {
    testkit::game();
    // A frame of 2 s: 120 ticks wanted, the cap lets 60.
    let slow = |rules: &crate::SessionRules| {
        let mut w = world(7);
        let mut clock = ob_core::frame_clock::TickClock::default();
        let input = crate::world_loop::LoopInput { held: 1 << ob_sim::pad::act::THROTTLE, ..Default::default() };
        let mut verdict = crate::Verdict::default();
        for _ in 0..3 {
            w.advance_frame_under(&mut clock, 2_000_000_000, &input, rules, &mut verdict);
        }
        verdict
    };
    let (v, w) = (slow(&crate::SessionRules::VERIFIED), slow(&crate::SessionRules::OFF));
    assert!(!v.is_verifiable() && v.dropped_units > 0);
    assert!(w.is_verifiable());
}
