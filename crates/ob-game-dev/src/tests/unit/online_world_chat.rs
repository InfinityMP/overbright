//! `online_world_chat`'s unit tests (were `crates/ob-game/src/online_world_chat.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use ob_game::online_world_chat::*;

#[test]
fn rows_wrap_at_spaces_and_cut_long_words() {
    assert_eq!(wrap("a b c", 3), ["a b", "c"]);
    assert_eq!(wrap(&"x".repeat(10), 4), ["xxxx", "xxxx", "xx"]);
    assert_eq!(wrap("", 4), [""]);
    let long = "w ".repeat(60);
    assert!(wrap(long.trim(), ROW_CHARS).iter().all(|r| r.chars().count() <= ROW_CHARS));
}
