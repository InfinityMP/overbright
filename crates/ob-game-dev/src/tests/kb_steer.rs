use crate::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// A free-roam car at 25 m/s, the Keyboard Steering `level` set.
fn driving(level: u8) -> Game {
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("KB_STEER_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.settings.enh.pad.kb_steer = level;
    game.explore(None).unwrap();
    for _ in 0..3 {
        let d = game.sim.drive.as_mut().unwrap();
        d.state.velocity = d.state.orientation * Vec3::X * 25.0;
        game.advance(1.0 / 60.0).unwrap();
    }
    game
}

/// The ramp value after each world tick of holding Right for `ticks`, then
/// letting go for `release` ticks, driven by frames at `hz` (one tick per
/// call); and the car's heading (its forward vector's angle) at the end.
fn run(level: u8, hz: f32, ticks: u64, release: u64) -> (Vec<f32>, f32) {
    let mut game = driving(level);
    game.hold_next(KeyCode::ArrowRight, true);
    let mut frames = crate::dev::ticks::Frames::new(hz);
    let mut ramp = Vec::new();
    for i in 0..ticks + release {
        if i == ticks {
            game.hold_next(KeyCode::ArrowRight, false);
        }
        frames.tick_with(&mut game, &mut |_, _| Ok(())).unwrap();
        ramp.push(game.sim.drive.as_ref().unwrap().steer_ramp.value);
    }
    let d = game.sim.drive.as_ref().unwrap();
    let fwd = d.state.orientation * Vec3::X;
    (ramp, fwd.y.atan2(fwd.x))
}

/// Original: a held key is exactly full lock at once and the ramp stays
/// out of it (the controls are as the driving input makes them).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn original_steers_full_lock_at_once() {
    testkit::game();
    let mut game = driving(0);
    game.platform.keys.insert(KeyCode::ArrowRight);
    assert_eq!(game.controls().steer, 1.0);
    let c = game.kb_steer_controls(game.controls(), 1.0 / 60.0);
    assert_eq!(c.steer.to_bits(), 1.0f32.to_bits());
    assert_eq!(game.sim.drive.as_ref().unwrap().steer_ramp.value, 0.0);
    game.platform.keys.clear();
    game.platform.keys.insert(KeyCode::ArrowLeft);
    let c = game.kb_steer_controls(game.controls(), 1.0 / 60.0);
    assert_eq!(c.steer.to_bits(), (-1.0f32).to_bits());
}

/// Smooth and Smoother: the ramp's values and the car's heading after a
/// held key are the same at 30, 60, 144 and 200 frames per second; a level
/// reaches full lock within its time; the level changes the heading.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_ramp_and_heading_are_the_same_at_every_frame_rate() {
    testkit::game();
    let mut headings = Vec::new();
    for (level, to_full) in [(1u8, 7.2f32), (2, 15.0)] {
        let (ramp0, heading0) = run(level, 60.0, 60, 20);
        let first = ramp0.iter().position(|&v| v == 1.0).expect("full lock");
        assert!(first as f32 + 1.0 >= to_full && first as f32 <= to_full, "level {level}: full lock after {} ticks, its time is {to_full}", first + 1);
        assert!(ramp0[60..].windows(2).all(|w| w[1] <= w[0]) && ramp0.last() == Some(&0.0), "released: back to 0");
        for hz in [30.0, 144.0, 200.0] {
            let (ramp, heading) = run(level, hz, 60, 20);
            assert_eq!(ramp, ramp0, "level {level}, {hz} fps: the ramp");
            assert_eq!(heading.to_bits(), heading0.to_bits(), "level {level}, {hz} fps: the heading");
        }
        headings.push(heading0);
    }
    let original = run(0, 60.0, 60, 20).1;
    assert!(original != headings[0] && headings[0] != headings[1], "{original} {headings:?}");
}

/// A tap shorter than the ramp's time gives partial lock, at any rate.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_tap_gives_partial_lock() {
    testkit::game();
    for hz in [30.0, 60.0, 144.0] {
        let (ramp, _) = run(2, hz, 3, 30);
        let peak = ramp.iter().fold(0.0f32, |m, v| m.max(*v));
        assert!(peak > 0.1 && peak < 0.5, "{hz} fps: peak {peak}");
        assert_eq!(*ramp.last().unwrap(), 0.0);
    }
}
