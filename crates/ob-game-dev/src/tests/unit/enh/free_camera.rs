//! `enh::free_camera`'s unit tests (were `crates/ob-game/src/enh/free_camera.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use ob_game::enh::free_camera::*;
use ob_render::render::Camera;

#[test]
fn flying_is_frame_rate_independent() {
    // One second of W at 30, 60, 120 and 200 steps lands in one place.
    let start = Camera::new(Vec3::new(10.0, 20.0, 5.0), 0.7, -0.2);
    let mut ends = Vec::new();
    for rate in [30, 60, 120, 200] {
        let mut cam = start;
        for _ in 0..rate {
            fly(&mut cam, Vec3::new(1.0, 0.5, -0.25), Vec2::new(0.0, 0.0), 1.0 / rate as f32, 12.0);
        }
        ends.push(cam.position);
    }
    for e in &ends {
        assert!(e.distance(ends[0]) < 1e-3, "{e} vs {}", ends[0]);
    }
    // Forward along the ground: the height changes only by R/F.
    let mut cam = start;
    fly(&mut cam, Vec3::X, Vec2::ZERO, 1.0, 12.0);
    assert!((cam.position.z - start.position.z).abs() < 1e-5);
    assert!((cam.position.distance(start.position) - 12.0).abs() < 1e-3);
}

#[test]
fn the_wheel_and_z_x_stay_in_range() {
    assert!((wheel_speed(20.0, 1.0) - 25.0).abs() < 1e-4);
    assert!((wheel_speed(20.0, -1.0) - 16.0).abs() < 1e-4);
    assert_eq!(wheel_speed(20.0, 100.0), SPEED_RANGE.1);
    assert_eq!(wheel_speed(20.0, -100.0), SPEED_RANGE.0);
    let fov = 60f32.to_radians();
    assert!((step_fov(fov, 1.0, 0.5).to_degrees() - 75.0).abs() < 1e-3);
    assert!((step_fov(fov, -1.0, 100.0).to_degrees() - FOV_RANGE.0).abs() < 1e-3);
    assert!((step_fov(fov, 1.0, 100.0).to_degrees() - FOV_RANGE.1).abs() < 1e-3);
}

#[test]
fn the_heading_follows_the_view() {
    // Yaw 0 looks down +y: the game's heading is 90°.
    let cam = Camera::new(Vec3::ZERO, 0.0, -0.3);
    assert!((heading(&cam) - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    let cam = Camera::new(Vec3::ZERO, std::f32::consts::FRAC_PI_2, 0.0);
    assert!(heading(&cam).abs() < 1e-5);
}
