//! `audio::mix`'s unit tests (were `crates/ob-game/src/audio/mix.rs`'s `mod failed_mix_tests`; docs/developing/game-crate-split.md, step 4).
/// A missing mix map is read once across the frames, and
/// again once the race kind changes.
#[test]
fn a_missing_mix_map_is_read_once_until_the_race_kind_changes() {
    let mut failed = ob_core::failed_load::FailedLoads::new(1);
    let root = std::path::Path::new("/nonexistent/ob-failed-mix-map");
    for _ in 0..120 {
        assert!(ob_game::audio::mix::load_mix(&mut failed, root, 0).is_none());
    }
    assert_eq!(failed.attempts(), 1, "one read across 120 frames");
    for _ in 0..120 {
        assert!(ob_game::audio::mix::load_mix(&mut failed, root, 2).is_none());
    }
    assert_eq!(failed.attempts(), 2, "the drag's map read once");
    assert!(ob_game::audio::mix::load_mix(&mut failed, root, 0).is_none());
    assert_eq!(failed.attempts(), 3, "back to kind 0: read again once");
}
