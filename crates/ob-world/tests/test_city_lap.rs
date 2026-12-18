//! The test city (issue #92, slice 2): an AI driver finishes laps of the generated city on the world alone, with no game
//! file anywhere (`NFSU2_ROOT` is not used). The roads, route and markers are the generated `TRACKS/ROUTESL4RA/` files read
//! by the engine's own loaders (`load_route`, `AiRoutes::load`); the car is the generated one (`TESTCAR`, loaded by the car loader); the AI's tuning
//! is the generator's own numbers (`ob_testcity::ai`). One world in this process (the collision stamps are process-wide), so
//! this binary has this one test.

use glam::{Vec2, Vec3};
use ob_assets::world::World as Region;
use ob_core::race_mode::RaceMode;
use ob_sim::chase::VIEW_ORDER;
use ob_sim::drive::Controls;
use ob_testcity::routes;
use ob_world::ai::autopilot::Autopilot;
use ob_world::race::{AiData, Race};
use ob_world::session::{Session, TickInput, WorldMode};
use ob_world::{World, WorldSetup};

fn track() -> ob_map::frontend::career::Track {
    ob_map::frontend::career::Track {
        number: routes::TRACK,
        order: 0,
        hidden: false,
        icon: 0,
        drift_kind: 0,
        reversible: false,
        name: String::new(),
        path: String::new(),
        region: ob_testcity::REGION.into(),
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

/// The generated car (`ob_testcity::car`): loaded by the car loader from the generated folder, with the 2.8 g of lateral
/// grip the engine's route manager works the corner speeds out for (the #705 check car's 1.4 g slides wide at them).
fn car(root: &std::path::Path) -> ob_assets::car::Car {
    ob_assets::car::Car::load(root, ob_testcity::car::NAME).expect("the generated car loads")
}

/// The distance of `p` from the circuit's centreline, m.
fn off_line(line: &[routes::Point], p: Vec2) -> f32 {
    let n = line.len();
    (0..n)
        .map(|i| {
            let (a, b) = (Vec2::from(line[i].at), Vec2::from(line[(i + 1) % n].at));
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
            p.distance(a + ab * t)
        })
        .fold(f32::MAX, f32::min)
}

/// The ticks the two laps take and the finish time's bits.
const FINISH: (u32, u32) = (4781, 1117386873);

#[test]
fn an_ai_driver_finishes_two_laps_of_the_generated_city() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("testcity-lap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    ob_testcity::write_folder(&root).unwrap();

    let track = track();
    let route = ob_map::frontend::career::load_route(&root, &track, false).expect("the route loads");
    // The loaders found the loop, the eight grid slots, the lines and the road through the checkpoints.
    assert!(route.loops);
    assert_eq!(route.checkpoints.len(), 5);
    assert_eq!(route.grid.len(), routes::GRID_SLOTS);
    assert!(route.start_line.is_some() && route.finish_line.is_some());
    assert!(route.splits.iter().all(Option::is_some));
    assert!(
        (route.road.length - routes::length()).abs() < 40.0,
        "road {} circuit {}",
        route.road.length,
        routes::length()
    );
    let (at, heading) = route.grid[0];
    assert!(heading.abs() < 0.01, "the pole slot faces +x: {heading}");

    let mut w = World::new(
        WorldSetup {
            region: ob_testcity::REGION.into(),
            world: Region::parse(&root, ob_testcity::REGION).expect("the city parses"),
            car: car(&root),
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
    assert!(z.abs() < 0.05, "the grid stands on the floor: {z}");
    w.drive.place(Vec3::new(at.x, at.y, z), heading);
    w.drive.car.set_race(RaceMode::FreeRoam);
    w.drive.state.start_race(RaceMode::FreeRoam);
    w.drive.state.held = true;

    let laps = 2;
    let mut race = Race::new(route, laps, RaceMode::FreeRoam, true, None, None, false);
    race.order = vec![0];
    race.racers.me.place_on_road(&race.route, at.truncate());
    race.reference = race.lap_reference();
    race.racers.ai_routes = ob_sim::ai::route::AiRoutes::load(&root, &track, false)
        .ok()
        .map(|r| ob_sim::ai::route::AiRoutes { race_coords: true, ..r });
    let routes_loaded = race.racers.ai_routes.as_ref().expect("the AI route file loads");
    assert_eq!(routes_loaded.file.records.len(), 1);
    assert!(routes_loaded.file.records[0].is_race());
    assert_eq!(routes_loaded.file.junctions.len(), 1);
    assert_eq!(routes_loaded.resets.len(), 1, "the reset zone of the Paths file");
    let mut a = Autopilot::new(&w.drive, routes_loaded, false);
    assert!(a.route.is_some(), "the driver found its road node");
    a.racing = true;
    race.autopilot = Some(a);

    // The AI's shared numbers, as the generator writes them.
    let data = ob_testcity::ai::data_file();
    let ai = AiData {
        tuning: ob_sim::ai::route::AiTuning::parse(&data).expect("the tuning"),
        presets: Default::default(),
        bounds: ob_sim::opponents::Bounds::parse(&data).expect("the bounds"),
        curves: ob_sim::ai::route::ClassCurves::parse(&data),
    };
    // The racing lines' speeds, as the race load works them out from the route and the class curves.
    ob_world::setup::racing_speeds(&mut race, Some(&ai), &track);
    let triggers = ob_assets::frontend::career::triggers::RouteTriggers::default();

    let line = routes::centreline();
    let mut drive = Some(w.drive.into_inner());
    let (mut scene, mut crowd, mut rng) = (None, None, ob_core::game_rng::GameRng::seeded(7));
    let dt = 1.0 / 60.0;
    let (mut worst, mut top, mut ticks) = (0.0f32, 0.0f32, 0u32);
    let max_ticks = 60 * 240;
    while race.racers.me.finished.is_none() && ticks < max_ticks {
        let mut s =
            Session { drive: &mut drive, race: Some(&mut race), scene: &mut scene, crowd: &mut crowd, rng: &mut rng };
        s.step(&TickInput {
            dt,
            world: WorldMode::Race,
            // The player's own input is ignored once the autopilot drives; nothing is pressed.
            controls: Controls::default(),
            lap_info: false,
            camera: 0,
            fov_offset: 0.0,
            free_purge: false,
            ai: Some(&ai),
            route_triggers: &triggers,
            roam: None,
        });
        ticks += 1;
        let st = &drive.as_ref().unwrap().state;
        if race.timing.clock > 1.0 {
            worst = worst.max(off_line(&line, st.position.truncate()));
        }
        top = top.max(st.velocity.length());
        if std::env::var("TESTCITY_TRACE").is_ok() && ticks % 30 == 0 {
            println!(
                "t {:.1} pos {:.1} {:.1} v {:.1} off {:.1}",
                race.timing.clock,
                st.position.x,
                st.position.y,
                st.velocity.length(),
                off_line(&line, st.position.truncate())
            );
        }
    }
    let finished = race.racers.me.finished;
    if std::env::var("TESTCITY_PRINT").is_ok() {
        println!(
            "TESTCITY lap: ticks {ticks} finished {finished:?} worst off-line {worst} top {top} laps {:?}",
            race.racers.me.laps
        );
    }
    assert!(
        finished.is_some(),
        "the driver did not finish {laps} laps in {ticks} ticks (worst off-line {worst}, top {top})"
    );
    let t = finished.unwrap();
    // 2 laps of 1.2 km: neither a crawl nor a teleport.
    assert!(t > 40.0 && t < 200.0, "finish time {t}");
    // The run is deterministic: the finish time's bits, as the simulation gives them on every system. Bless a new value
    // only for a deliberate change (TESTCITY_PRINT=1 prints it).
    assert_eq!((ticks, t.to_bits()), FINISH, "ticks and finish time bits {:#x}", t.to_bits());
    assert!(top > 15.0, "top speed {top}");
    // It drove the road: never more than the road's half width plus the car's from the centreline.
    assert!(worst < routes::HALF_WIDTH + 1.0, "worst off-line {worst}");
    let _ = std::fs::remove_dir_all(&root);
}
