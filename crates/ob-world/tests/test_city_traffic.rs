//! The test city (issue #92, slice 4): free roam with traffic on the generated city and its barriers, with no game file
//! anywhere. The traffic is the free-roam loader's (`RoutesFreeRoam.bin`, `PathsFreeRoam.bin`), its models the generated
//! car (a traffic record in the generated car-type table), placed by the game's fill and run by `World::step`'s free
//! roam. The player drives the start straight at full throttle into the outer barrier. The same 30 s at 30, 60, 120
//! and 200 drawn frames a second leave the same bits. One world per frame rate runs in this process one after the other.

mod common;

use glam::Vec2;
use ob_core::frame_clock::TickClock;
use ob_core::game_rng::GameRng;
use ob_testcity::{routes, world};
use ob_world::world_loop::LoopInput;
use ob_world::traffic::Traffic;
use ob_world::{Roam, RoamEnv, World};

#[derive(Debug, PartialEq)]
struct Drove {
    me: [u32; 7],
    /// Each placed traffic car's position bits.
    traffic: Vec<[u32; 3]>,
    placed: usize,
}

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

fn roam_world(root: &std::path::Path) -> (World, usize) {
    let ai = common::ai_data();
    let track = common::track(8);
    let types = common::car_types(root);
    let (at, heading) = ob_map::frontend::career::load_route(root, &track, false).unwrap().grid[0];
    let mut w = common::world_at(root, at, heading);
    let mut traffic = Traffic::load(
        root,
        ob_testcity::REGION,
        ("RoutesFreeRoam.bin", "PathsFreeRoam.bin"),
        &types,
        Some(&track),
        Some(&ai.tuning),
        Some(&ai.bounds),
        at,
        ob_sim::ai::traffic::FREE_ROAM_LEVEL,
        false,
        0,
    )
    .expect("the free-roam traffic loads from the generated files");
    traffic.fill_step = 30.0;
    let mut rng = GameRng::seeded(7);
    let pool = traffic.pool_len();
    assert_eq!(pool, 8);
    let plan = ob_world::traffic::place::traffic_fill_plan(&traffic, pool, at.truncate(), &[], None, false, &mut rng);
    traffic.populate(root, &types, &mut rng).expect("the traffic's models load: the generated car");
    ob_world::traffic::place::traffic_fill_apply(&w.drive.world, &mut traffic, plan, false, None);
    let placed = traffic.cars.iter().filter(|c| c.lane.is_some()).count();
    let roam = Roam {
        traffic: Some(traffic),
        encounters: None,
        style: None,
        camera: None,
        env: RoamEnv {
            ai: Some(ai),
            route_triggers: Default::default(),
            tricks: Vec::new(),
            metric: false,
            challenge: false,
            outrun_road_gap: false,
            career: None,
            resets: Default::default(),
        },
    };
    let stamps = w.stamps;
    let w = World::from_roam(w.drive.into_inner(), roam, None, None, rng, stamps, Default::default());
    (w, placed)
}

/// The run's end state, and the car's largest x of the frames (a frame of two ticks does not see the first: not compared).
fn run(root: &std::path::Path, fps: u64, secs: u64) -> (Drove, f32) {
    let (mut w, placed) = roam_world(root);
    let mut clock = TickClock::default();
    let input = LoopInput { held: 1 << ob_sim::pad::act::THROTTLE, ..Default::default() };
    let line = routes::centreline();
    let mut max_x = f32::MIN;
    // Whole ticks: frames until `secs` of 60 Hz ticks have run (a frame of 1e9 / fps ns truncated would end a tick short
    // at some rates).
    let mut ticks = 0u64;
    while ticks < secs * 60 {
        ticks += (w.advance_frame(&mut clock, 1_000_000_000 / fps, &input) * 60.0).round() as u64;
        max_x = max_x.max(w.drive.state.position.x);
        // The traffic keeps to the road.
        for c in w.roam.as_ref().unwrap().traffic.as_ref().unwrap().cars.iter().filter(|c| c.lane.is_some()) {
            let off = off_line(&line, c.state.position.truncate());
            assert!(off < routes::HALF_WIDTH + 2.0, "a traffic car left the road: {off} at {}", c.state.position);
        }
    }
    let s = &w.drive.state;
    let (p, v) = (s.position, s.velocity);
    let end = Drove {
        me: [p.x, p.y, p.z, v.x, v.y, v.z, s.orientation.w].map(f32::to_bits),
        traffic: w
            .roam
            .as_ref()
            .unwrap()
            .traffic
            .as_ref()
            .unwrap()
            .cars
            .iter()
            .filter(|c| c.lane.is_some())
            .map(|c| [c.state.position.x, c.state.position.y, c.state.position.z].map(f32::to_bits))
            .collect(),
        placed,
    };
    (end, max_x)
}

#[test]
fn free_roam_with_traffic_on_the_generated_city_stops_at_the_barrier_at_every_frame_rate() {
    let root = common::folder("traffic");
    let results: Vec<_> = [30u64, 60, 120, 200].into_iter().map(|fps| (fps, run(&root, fps, 30))).collect();
    if std::env::var("TESTCITY_PRINT").is_ok() {
        for (fps, r) in &results {
            println!("TESTCITY roam {fps} fps: {:?} max x {}", r.0, r.1);
        }
    }
    let (first, max_x) = (&results[0].1.0, results[0].1.1);
    let max_x = results.iter().map(|r| r.1.1).fold(max_x, f32::max);
    assert!(first.placed >= 3, "the fill placed traffic on the generated lanes: {}", first.placed);
    assert!(!first.traffic.is_empty(), "traffic is still on the road");
    // The barrier held the car: its centre never reached the outer barrier's face (it is 0.6 m thick at 169.5 m), and it
    // did drive up to it.
    assert!(max_x < world::BARRIER_OUTER - world::BARRIER_HALF_THICKNESS, "through the barrier: {max_x}");
    assert!(max_x > 140.0, "the car did not reach the barrier: {max_x}");
    // It stands against the barrier: stopped.
    let v = f32::from_bits(first.me[3]).hypot(f32::from_bits(first.me[4]));
    assert!(v < 1.0, "the car rests on the barrier: {v} m/s");
    for (fps, r) in &results {
        assert_eq!(&r.0, first, "{fps} fps differs from 30 fps");
    }
    let _ = std::fs::remove_dir_all(&root);
}
