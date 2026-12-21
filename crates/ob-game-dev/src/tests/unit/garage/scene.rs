//! `garage::scene`'s unit tests (were `crates/ob-game/src/garage/scene.rs`'s `mod failed_garage_tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;

/// A missing FE car is built once across the frames, and
/// a changed key once; the next visit (`forget`) tries it again.
#[test]
fn a_missing_garage_car_is_loaded_once_per_key_and_visit() {
    let root = std::path::Path::new("/nonexistent/ob-failed-garage");
    let mut failed = ob_core::failed_load::FailedLoads::new(GARAGE_CARS_FAILED);
    let key = |n: &str| -> GarageCarKey { (n.to_string(), Default::default(), Default::default()) };
    for _ in 0..120 {
        if !failed.remembers(&key("NOCAR")) {
            assert!(load_garage_car(&mut failed, root, &[], key("NOCAR")).is_none());
        }
    }
    assert_eq!(failed.attempts(), 1, "one build across 120 frames");
    assert!(load_garage_car(&mut failed, root, &[], key("NOCAR2")).is_none());
    assert_eq!(failed.attempts(), 2, "a new key built once");
    assert!(load_garage_car(&mut failed, root, &[], key("NOCAR")).is_none());
    assert_eq!(failed.attempts(), 2, "the first still kept this visit");
    failed.forget();
    assert!(load_garage_car(&mut failed, root, &[], key("NOCAR")).is_none());
    assert_eq!(failed.attempts(), 3, "the next visit tries it again");
}

/// A missing platform is read once across the frames; a
/// new name, and the same name after the garage closed, again.
#[test]
fn a_missing_garage_platform_is_read_once_per_name_and_visit() {
    let root = std::path::Path::new("/nonexistent/ob-failed-garage");
    let start = garage_platform_failed(|f| f.attempts());
    for _ in 0..120 {
        assert!(garage_platform(root, "OB_NO_PLATFORM").is_none());
    }
    assert_eq!(garage_platform_failed(|f| f.attempts()) - start, 1, "one read across 120 frames");
    assert!(garage_platform(root, "OB_NO_PLATFORM_2").is_none());
    assert_eq!(garage_platform_failed(|f| f.attempts()) - start, 2, "a new name read once");
    garage_platform_failed(|f| f.forget());
    assert!(garage_platform(root, "OB_NO_PLATFORM_2").is_none());
    assert_eq!(garage_platform_failed(|f| f.attempts()) - start, 3, "the next visit reads it again");
}
