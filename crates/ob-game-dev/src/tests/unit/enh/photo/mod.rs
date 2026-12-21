//! `enh::photo`'s unit tests (were `crates/ob-game/src/enh/photo/mod.rs`'s `mod write_tests`; docs/developing/game-crate-split.md, step 4).
//!
//! A capture's write into a folder that cannot be made
//! or written is an error the joining side logs, never a panic.
use crate::*;
use ob_game::enh::photo::*;

#[test]
fn a_picture_goes_to_the_first_free_name_or_fails_cleanly() {
    let d = std::env::temp_dir().join(format!("nfsu2-photo-write-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let px = [10u8, 20, 30, 255].repeat(4);
    let a = write_picture(&d.join("Screenshots"), "20261105-120000", &px, (2, 2)).unwrap();
    let b = write_picture(&d.join("Screenshots"), "20261105-120000", &px, (2, 2)).unwrap();
    assert_ne!(a, b, "the second takes the next name");
    assert_eq!(image::open(&b).unwrap().to_rgba8().into_raw(), px);
    // A file where the folder goes.
    std::fs::write(d.join("blocked"), b"in the way").unwrap();
    let h = std::thread::spawn({
        let dir = d.join("blocked");
        let px = px.clone();
        move || write_picture(&dir, "20261105-120000", &px, (2, 2))
    });
    assert!(written(h).is_none());
    // Too few pixels for the size: the encoder's error, not a panic.
    assert!(write_picture(&d.join("Screenshots"), "x", &px, (64, 64)).is_err());
    // A writer thread that died.
    let dead =
        std::thread::spawn(|| -> Result<std::path::PathBuf> { panic!("a writer panic (expected by this test)") });
    assert!(written(dead).is_none());
    let _ = std::fs::remove_dir_all(&d);
}
