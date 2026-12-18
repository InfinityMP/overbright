//! Shared set-up of the test city's world tests (issue #92): the generated folder, its track record, the generated
//! car and the AI's numbers, all from `ob_testcity`; no game file is read.
#![allow(dead_code)]

use glam::Vec3;
use ob_assets::world::World as Region;
use ob_core::race_mode::RaceMode;
use ob_sim::chase::VIEW_ORDER;
use ob_testcity::routes;
use ob_world::race::{AiData, Race};
use ob_world::{RaceEnv, World, WorldSetup};

/// The city written into a scratch folder of this process (under the target directory).
pub fn folder(tag: &str) -> std::path::PathBuf {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("testcity-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    ob_testcity::write_folder(&root).unwrap();
    root
}

/// The circuit's track record; `traffic` is the pool size at every level.
pub fn track(traffic: i8) -> ob_map::frontend::career::Track {
    ob_map::frontend::career::Track {
        number: routes::TRACK,
        order: 0,
        hidden: false,
        icon: 0,
        drift_kind: 0,
        reversible: true,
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
        traffic: [traffic; 8],
        traffic_with: [0.5; 4],
        start_kind: 0,
        start_gap: [None; 2],
        drag_fill: [0.0; 2],
    }
}

/// The AI's shared numbers as the generator writes them.
pub fn ai_data() -> AiData {
    let data = ob_testcity::ai::data_file();
    AiData {
        tuning: ob_sim::ai::route::AiTuning::parse(&data).expect("the tuning"),
        presets: Default::default(),
        bounds: ob_sim::opponents::Bounds::parse(&data).expect("the bounds"),
        curves: ob_sim::ai::route::ClassCurves::parse(&data),
    }
}

/// The car types the generated `GLOBALB.BUN` lists.
pub fn car_types(root: &std::path::Path) -> Vec<ob_assets::car::CarType> {
    ob_assets::car::parse_car_types(&std::fs::read(root.join("GLOBAL/GLOBALB.BUN")).unwrap()).unwrap()
}

/// A world on the city with the generated car at `at` facing `heading`.
pub fn world_at(root: &std::path::Path, at: Vec3, heading: f32) -> World {
    let mut w = World::new(
        WorldSetup {
            region: ob_testcity::REGION.into(),
            world: Region::parse(root, ob_testcity::REGION).expect("the city parses"),
            car: ob_assets::car::Car::load(root, ob_testcity::car::NAME).expect("the generated car loads"),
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
    assert!(z.abs() < 0.05, "the car stands on the floor: {z}");
    w.drive.place(Vec3::new(at.x, at.y, z), heading);
    w
}

/// An AI-driven race of `laps` laps in the given direction, ready to step (the countdown still to run).
pub fn lap_world(root: &std::path::Path, backward: bool, laps: u32) -> World {
    let track = track(0);
    let route = ob_map::frontend::career::load_route(root, &track, backward).expect("the route loads");
    let (at, heading) = route.grid[0];
    let mut w = world_at(root, at, heading);
    w.drive.car.set_race(RaceMode::FreeRoam);
    w.drive.state.start_race(RaceMode::FreeRoam);
    w.drive.state.held = true;
    let mut race = Race::new(route, laps, RaceMode::FreeRoam, true, None, None, false);
    race.reversed = backward;
    race.order = vec![0];
    race.racers.me.place_on_road(&race.route, at.truncate());
    race.reference = race.lap_reference();
    race.racers.ai_routes = ob_sim::ai::route::AiRoutes::load(root, &track, backward)
        .ok()
        .map(|r| ob_sim::ai::route::AiRoutes { race_coords: true, ..r });
    let routes = race.racers.ai_routes.as_ref().expect("the AI route file loads");
    let mut a = ob_world::ai::autopilot::Autopilot::new(&w.drive, routes, false);
    assert!(a.route.is_some(), "the driver found its road node");
    a.racing = true;
    race.autopilot = Some(a);
    let ai = ai_data();
    ob_world::setup::racing_speeds(&mut race, Some(&ai), &track);
    let env = RaceEnv { ai: Some(ai), route_triggers: Default::default() };
    w.start_race(race, env);
    w
}
