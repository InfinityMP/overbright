//! `enh::mark`'s unit tests (were `crates/ob-game/src/enh/mark.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use ob_game::enh::mark::*;

#[test]
fn only_the_offered_keys_mark() {
    assert_eq!(key_index(KeyCode::F9), 1);
    assert_eq!(key_index(KeyCode::F12), 4);
    assert_eq!(key_index(KeyCode::F3), 0);
    assert_eq!(ob_settings::extras::MARK_KEYS[usize::from(key_index(KeyCode::F10))], "F10");
}
