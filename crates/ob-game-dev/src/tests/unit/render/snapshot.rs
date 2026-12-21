//! `render::snapshot`'s unit tests (were `crates/ob-game/src/render/snapshot.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use ob_game::render::snapshot::*;
use ob_render::render::Camera;
use ob_sim::interpolate::CarPose;

fn pose(x: f32) -> CarPose {
    CarPose::of(&CarState::new(Vec3::new(x, 0.0, 0.0), 0.0))
}

fn ring(prev: &[(u64, f32)], cur: &[(u64, f32)]) -> Snapshots {
    let snap = |cars: &[(u64, f32)]| TickSnapshot {
        keys: cars.iter().map(|c| c.0).collect(),
        poses: cars.iter().map(|c| pose(c.1)).collect(),
        dt: 1.0 / 60.0,
        ..Default::default()
    };
    Snapshots {
        prev: snap(prev),
        cur: snap(cur),
        env: Default::default(),
        recent: Default::default(),
        blur: Default::default(),
    }
}

/// The frame's camera: a late write (photo mode's) wins;
/// else the blend; else the tick's.
#[test]
fn late_camera_writes_win() {
    let mut f = FramePoses::live(None, None);
    let live = Camera::new(Vec3::ONE, 0.2, 0.0);
    assert!(same_camera(&f.camera_for(&live, false), &live));
    f.camera = Some(Camera::new(Vec3::ZERO, 0.1, 0.0));
    assert!(same_camera(&f.camera_for(&live, false), &f.camera.unwrap()));
    assert!(same_camera(&f.camera_for(&live, true), &live));
}

/// The ring's slots swap at each capture: S_n becomes S_{n−1}.
#[test]
fn ring_keeps_the_last_two_ticks() {
    let r = ring(&[(1, 0.0)], &[(1, 1.0)]);
    assert_eq!(r.prev.poses[0].position.x, 0.0);
    assert_eq!(r.cur.poses[0].position.x, 1.0);
}

/// The frame's own particles, when there are any; else the live ones.
#[test]
fn drawn_particles_are_the_frames_own() {
    let mut f = FramePoses::live(None, None);
    let live = vec![ob_assets::particles::Particle {
        description: 0,
        palette: 0,
        key: 0,
        life: 0,
        angle: 0,
        speed: 0,
        carried: 0,
        position: Vec3::ZERO,
        direction: [0; 3],
        frame: 0,
        id: 0,
    }];
    assert!(std::ptr::eq(f.particles(&live), live.as_slice()));
    let mut moved = live.clone();
    moved[0].position = Vec3::X;
    f.particles = Some(moved);
    assert_eq!(f.particles(&live)[0].position, Vec3::X);
    assert_eq!(live[0].position, Vec3::ZERO);
}
