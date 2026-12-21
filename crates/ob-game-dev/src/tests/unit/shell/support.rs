//! `shell::support`'s unit tests (were `crates/ob-game/src/shell/support.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use ob_game::shell::support::*;

#[test]
fn only_the_first_press_of_ctrl_f8_is_the_hotkey() {
    assert!(is_hotkey(KeyCode::F8, true, false, true));
    assert!(!is_hotkey(KeyCode::F8, true, false, false), "F8 alone");
    assert!(!is_hotkey(KeyCode::F8, true, true, true), "a repeat");
    assert!(!is_hotkey(KeyCode::F8, false, false, true), "a release");
    assert!(!is_hotkey(KeyCode::F9, true, false, true));
}
