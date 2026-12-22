//! The tyre skid marks (`ob_sim::skidmarks`) are laid on the world's
//! update, never on the drawn frame: a hard stop and a pull away driven
//! at 30, 60, 120 and 200 frames a second leave the same strips, point
//! for point (docs/original/uncapped-fps.md).
use super::*;
use crate::dev::ticks::GameTicksExt;
use ob_core::frame_clock::UNITS;

/// The first stage's first circuit from a new career, its keys by the
/// display clock (each change on a 0.1 s mark, a frame edge at every
/// rate): the gas to 9 s, the brake to 12 s, then the gas and a right
/// turn to 13.2 s. Returns the marks' digest and their strip count.
fn hard_stop_at(rate: i64) -> (u64, usize) {
    let mut game = super::rivals_ahead::career_at(1, 0);
    let e = game
        .game_data
        .career
        .stage_events(&game.game_data.root, 1)
        .iter()
        .find(|e| e.kind == career::EventKind::Circuit)
        .map(|e| e.index)
        .expect("a circuit in stage 1");
    game.start_race(e, false, false).unwrap();
    let frame = UNITS / rate;
    let mut t = 0;
    while t < UNITS * 132 / 10 {
        game.platform.keys.clear();
        if t < UNITS * 9 {
            game.platform.keys.insert(KeyCode::KeyW);
        } else if t < UNITS * 12 {
            game.platform.keys.insert(KeyCode::KeyS);
        } else {
            game.platform.keys.insert(KeyCode::KeyW);
            game.platform.keys.insert(KeyCode::KeyD);
        }
        game.advance_units_each(frame, |_, _| Ok(())).unwrap();
        t += frame;
    }
    let s = &game.sim.view.as_ref().expect("the race's view").skids;
    (s.digest(), s.len())
}

#[test]
fn skid_marks_are_the_same_at_any_frame_rate() {
    let base = hard_stop_at(60);
    assert!(base.1 > 0, "the hard stop laid no strips");
    for rate in [30, 120, 200] {
        assert_eq!(hard_stop_at(rate), base, "{rate} fps");
    }
}
