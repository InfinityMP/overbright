//! The test city (issue #92, slice 4): the reverse direction. The route loader reads the backward markers and the
//! reversed checkpoints; the AI driver laps the circuit clockwise on the generated backward route file, with no game
//! file anywhere. The same two laps at 30, 60, 120 and 200 drawn frames a second give the same finish time and car.

mod common;

use ob_core::frame_clock::TickClock;
use ob_testcity::routes;
use ob_world::world_loop::LoopInput;

/// The finish time and the car's state bits after a run at `fps`.
fn run(root: &std::path::Path, fps: u64) -> (f32, [u32; 7], f32) {
    let mut w = common::lap_world(root, true, 2);
    let mut clock = TickClock::default();
    let ns = 1_000_000_000 / fps;
    let mut world_time = 0.0f32;
    let input = LoopInput::default();
    // 240 s of world time at most.
    for _ in 0..(240 * fps) {
        world_time += w.advance_frame(&mut clock, ns, &input);
        if std::env::var("TESTCITY_TRACE").is_ok() && (world_time * 10.0) as u32 % 50 == 0 {
            let p = w.drive.state.position;
            println!("t {world_time:.1} at {:.0} {:.0} v {:.1}", p.x, p.y, w.drive.state.velocity.length());
        }
        if w.outcome.is_some() {
            break;
        }
    }
    let race = w.race.as_ref().unwrap();
    let t = race.racers.me.finished.unwrap_or_else(|| {
        panic!(
            "no finish at {fps} fps: world time {world_time}, clock {}, laps {:?}, car {} {}, outcome {}",
            race.timing.clock,
            race.racers.me.laps,
            w.drive.state.position,
            w.drive.state.velocity.length(),
            w.outcome.is_some()
        )
    });
    let s = &w.drive.state;
    let (p, v) = (s.position, s.velocity);
    (t, [p.x, p.y, p.z, v.x, v.y, v.z, s.orientation.w].map(f32::to_bits), world_time)
}

#[test]
fn the_ai_laps_the_generated_city_backward_at_every_frame_rate() {
    let root = common::folder("reverse");
    let track = common::track(0);
    let fwd = ob_map::frontend::career::load_route(&root, &track, false).unwrap();
    let back = ob_map::frontend::career::load_route(&root, &track, true).unwrap();
    // Backward: the grid lies on the other side of the line, facing -x; the checkpoints run the other way round.
    assert_eq!(back.grid.len(), routes::GRID_SLOTS);
    assert!(back.backward && back.loops);
    let (at, heading) = back.grid[0];
    assert!((heading.abs() - std::f32::consts::PI).abs() < 0.01, "the backward pole slot faces -x: {heading}");
    assert!(at.x > fwd.grid[0].0.x, "the backward grid is past the line: {at} {:?}", fwd.grid[0].0);
    assert!(back.start_line.is_some() && back.finish_line.is_some());
    assert_eq!(back.checkpoints.first(), fwd.checkpoints.last());
    assert!(AiRoutesLoad::ok(&root, &track));

    let results: Vec<_> = [30u64, 60, 120, 200].into_iter().map(|fps| (fps, run(&root, fps))).collect();
    if std::env::var("TESTCITY_PRINT").is_ok() {
        for (fps, r) in &results {
            println!("TESTCITY reverse {fps} fps: finish bits {:#x} state {:x?} world time {}", r.0.to_bits(), r.1, r.2);
        }
    }
    let first = results[0].1.clone();
    // 2 laps of 1.2 km: neither a crawl nor a teleport.
    assert!(first.0 > 40.0 && first.0 < 200.0, "finish time {}", first.0);
    for (fps, r) in &results {
        assert_eq!((r.0.to_bits(), r.1), (first.0.to_bits(), first.1), "{fps} fps differs from 30 fps");
    }
    let _ = std::fs::remove_dir_all(&root);
}

struct AiRoutesLoad;
impl AiRoutesLoad {
    fn ok(root: &std::path::Path, track: &ob_map::frontend::career::Track) -> bool {
        ob_sim::ai::route::AiRoutes::load(root, track, true).is_ok_and(|r| r.backward && r.file.records.len() == 1)
    }
}
