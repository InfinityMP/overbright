//! `input::pairs`'s unit tests (were `crates/ob-game/src/input/pairs.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use KeyCode::{AltLeft, AltRight, ControlLeft, ControlRight, ShiftLeft, ShiftRight};

const PRESS: Edge = Edge::Press { repeat: false };
const REPEAT: Edge = Edge::Press { repeat: true };

/// Away from Windows every event passes as it is and the raw ones are
/// left out (the window's would come twice).
#[test]
fn other_systems_pass_every_event_unchanged() {
    let mut p = Pairs::new(false);
    for code in [ShiftLeft, ShiftRight, ControlRight, AltLeft, KeyCode::KeyA] {
        for e in [PRESS, REPEAT, Edge::Release, REPEAT] {
            assert_eq!(p.raw(code, e != Edge::Release), None);
            assert_eq!(p.window(code, e), Some(e));
        }
    }
}

/// Brake (Right Shift) held, gear down (Left Shift) pressed, in both
/// release orders, with the window messages Windows sends (the second
/// press a repeat, no release of the first key let go) before or after
/// the raw ones: each key's press and release come once, and nothing
/// stays down.
#[test]
fn both_shifts_press_and_release_once_each() {
    for first_up in [ShiftRight, ShiftLeft] {
        let second_up = if first_up == ShiftRight { ShiftLeft } else { ShiftRight };
        for raw_first in [true, false] {
            let mut p = Pairs::new(true);
            p.raw(KeyCode::Enter, true);
            let mut got = Vec::new();
            for (code, pressed, window) in [
                (ShiftRight, true, Some(PRESS)),
                (ShiftRight, true, Some(REPEAT)),
                (ShiftLeft, true, Some(REPEAT)),
                (ShiftLeft, true, Some(REPEAT)),
                (first_up, false, None),
                (second_up, false, Some(Edge::Release)),
            ] {
                if raw_first {
                    got.extend(p.raw(code, pressed).map(|e| (code, e)));
                }
                if let Some(e) = window {
                    assert_eq!(p.window(code, e), None, "the raw events speak");
                }
                if !raw_first {
                    got.extend(p.raw(code, pressed).map(|e| (code, e)));
                }
            }
            got.retain(|g| g.1 != REPEAT);
            let want = [(ShiftRight, PRESS), (ShiftLeft, PRESS), (first_up, Edge::Release), (second_up, Edge::Release)];
            assert_eq!(got, want);
            assert_eq!(p.down, [false; 6]);
        }
    }
}

/// The second key of a pair comes as a repeat in the window's messages:
/// its press (Ctrl, Alt, and Shift without raw input); a real repeat
/// stays one, as does the repeat of a key down since before the focus.
#[test]
fn a_repeat_next_to_its_held_partner_is_a_press() {
    for (a, b) in [(ControlLeft, ControlRight), (AltRight, AltLeft), (ShiftLeft, ShiftRight)] {
        let mut p = Pairs::new(true);
        assert_eq!(p.window(a, PRESS), Some(PRESS));
        assert_eq!(p.window(a, REPEAT), Some(REPEAT));
        assert_eq!(p.window(b, REPEAT), Some(PRESS));
        assert_eq!(p.window(b, REPEAT), Some(REPEAT));
        assert_eq!(p.window(b, Edge::Release), Some(Edge::Release));
        assert_eq!(p.window(b, REPEAT), Some(PRESS));
        p.clear();
        assert_eq!(p.window(b, REPEAT), Some(REPEAT), "its partner is not down");
        p.clear();
        p.already_down(a);
        p.already_down(b);
        assert_eq!(p.window(b, REPEAT), Some(REPEAT));
    }
    let mut p = Pairs::new(true);
    p.already_down(ShiftLeft);
    assert_eq!(p.raw(ShiftLeft, true), Some(REPEAT));
    assert_eq!(p.raw(ShiftLeft, false), Some(Edge::Release));
    assert_eq!(p.raw(ShiftLeft, false), None);
}

/// Raw input that stops coming: after one unanswered tap the window's
/// messages count again, until the next raw event.
#[test]
fn the_window_speaks_again_without_raw_input() {
    let mut p = Pairs::new(true);
    assert_eq!(p.raw(ShiftLeft, true), Some(PRESS));
    assert_eq!(p.window(ShiftLeft, PRESS), None);
    assert_eq!(p.raw(ShiftLeft, false), Some(Edge::Release));
    assert_eq!(p.window(ShiftLeft, Edge::Release), None);
    for e in [PRESS, Edge::Release] {
        p.window(ShiftLeft, e);
    }
    assert_eq!(p.window(ShiftLeft, PRESS), Some(PRESS));
    assert_eq!(p.window(ShiftLeft, REPEAT), Some(REPEAT));
    assert_eq!(p.window(ShiftLeft, Edge::Release), Some(Edge::Release));
    assert_eq!(p.raw(ShiftLeft, true), Some(PRESS));
    assert_eq!(p.window(ShiftLeft, PRESS), None);
}
