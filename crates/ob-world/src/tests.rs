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

fn world(seed: u32) -> World {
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
