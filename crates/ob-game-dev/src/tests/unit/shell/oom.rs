//! `shell::oom`'s unit tests (were `crates/ob-game/src/shell/oom.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
#[test]
fn the_line_names_the_memory_and_the_screen() {
    let m = crate::allocator::ProcessMemory { resident: 3000 << 20, peak_resident: 3500 << 20, private: 2900 << 20 };
    let line = ob_game::shell::oom::summary(4194304, Some(m), (16_000, 120), Some("menu Parts".into()), None);
    assert_eq!(
        line,
        "out of memory: an allocation of 4194304 bytes failed; the game: resident 3000 MB (peak 3500 MB), \
         private 2900 MB; the machine: 16000 MB, 120 MB available; screen: menu Parts; last load: none yet"
    );
    assert!(
        ob_game::shell::oom::summary(1, None, (0, 0), None, None).contains("the game: unknown; the machine: unknown")
    );
}
