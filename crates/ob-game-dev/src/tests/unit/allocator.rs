//! `allocator`'s unit tests (were `crates/ob-game/src/allocator.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use ob_game::allocator::Mode;
use ob_game::allocator::*;

#[test]
fn the_machine_picks_the_mode() {
    assert_eq!(pick(None, 61 * 1024, 43 * 1024), Mode::Fast);
    assert_eq!(pick(None, 16 * 1024, 9 * 1024), Mode::Fast);
    assert_eq!(pick(None, 7800, 5000), Mode::System, "an 8 GB laptop");
    assert_eq!(pick(None, 32 * 1024, 2000), Mode::System, "little available");
    assert_eq!(pick(None, 16 * 1024, 0), Mode::Fast, "available unknown (macOS)");
    assert_eq!(pick(None, 0, 0), Mode::Fast, "nothing known");
    assert_eq!(pick(Some(b"system"), 61 * 1024, 43 * 1024), Mode::System);
    assert_eq!(pick(Some(b"fast"), 4096, 1000), Mode::Fast);
    assert_eq!(pick(Some(b"lean"), 61 * 1024, 43 * 1024), Mode::Lean);
    assert_eq!(pick(Some(b"bogus"), 4096, 1000), Mode::System);
    assert_eq!(pick(Some(b"auto"), 61 * 1024, 43 * 1024), Mode::Fast);
}

#[test]
fn the_process_memory_is_read() {
    let m = process_memory();
    if cfg!(any(target_os = "linux", windows)) {
        let m = m.expect("the process's memory");
        assert!(m.resident > 1024 * 1024 && m.peak_resident >= m.resident && m.private > 0, "{m:?}");
        assert!(m.describe().starts_with("resident "), "{}", m.describe());
    }
}

#[test]
fn this_machine_is_read() {
    let (total, available) = memory_mb();
    if cfg!(any(target_os = "linux", windows)) {
        assert!(total > 512 && available > 0 && available <= total, "{total} {available}");
    }
}
