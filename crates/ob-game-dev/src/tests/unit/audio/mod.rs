//! `audio`'s unit tests (were `crates/ob-game/src/audio/mod.rs`'s `mod tick_clock_tests`; docs/developing/game-crate-split.md, step 4).
mod mix;
use ob_game::audio::{tick_frames, tick_units};

/// The audio tick clock: a tick is its real-time length in
/// mixer frames, whatever its game dt in the native pattern (RACE 30,
/// 29, 31 /1800 s; SCENE 60, 60, 60, 60, 61 /1800 s), and the frames
/// sum exactly at any mix rate.
#[test]
fn ticks_render_their_real_time_in_whole_frames() {
    let race: Vec<f32> = [30u32, 29, 31].iter().map(|&t| t as f32 * (1.0 / 1800.0)).collect();
    let scene: Vec<f32> = [60u32, 60, 60, 60, 61].iter().map(|&t| t as f32 * (1.0 / 1800.0)).collect();
    let mut rem = 0;
    for &dt in &race {
        assert_eq!(tick_frames(tick_units(dt), 48000, &mut rem), 800);
        assert_eq!(tick_frames(tick_units(dt), 44100, &mut rem), 735);
    }
    for &dt in &scene {
        assert_eq!(tick_frames(tick_units(dt), 48000, &mut rem), 1600);
    }
    assert_eq!(tick_units(1.0 / 60.0), ob_core::frame_clock::RACE.period);
    assert_eq!(tick_units(0.0), 0);
    // 22.05 kHz: 367.5 a RACE tick, alternating 367 / 368, exact over two.
    let mut rem = 0;
    let n: Vec<usize> = (0..4).map(|_| tick_frames(tick_units(race[0]), 22050, &mut rem)).collect();
    assert_eq!(n, [367, 368, 367, 368]);
}
