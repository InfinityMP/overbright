//! The unit tests' isolation (crates/ob-game/src/test_isolation.rs, docs/developing/test-determinism.md): its own
//! tests, which read the game's test files (moved with them out of ob-game, docs/developing/game-crate-split.md step 3).
use ob_game::test_isolation::*;

/// Every game test file that puts Enhancements values in force also takes [`exclusive`] (a test that changes the
/// process's values in force while others run changes theirs). `online_career.rs` sets only Durable Saves, which
/// are read per thread (`qol::durable_saves`), and needs no exclusive hold.
#[test]
fn a_test_that_applies_enhancements_takes_the_settings_alone() {
    const PER_THREAD_ONLY: &[&str] = &["tests/online_career.rs"];
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests"));
    let mut found = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
        let Ok(text) = std::fs::read_to_string(&e) else { continue };
        let name = format!("tests/{}", e.file_name().unwrap().to_string_lossy());
        let applies = text.contains("apply_enhancements()") || text.contains(".enh.apply()");
        if applies && !text.contains("exclusive()") && !PER_THREAD_ONLY.contains(&name.as_str()) {
            found.push(name);
        }
    }
    assert!(found.is_empty(), "take test_isolation::exclusive() before applying Enhancements in {found:?}");
}

/// The two locks are never nested: asking for the settings alone while holding an online slot fails at once
/// (instead of waiting forever on the slots' other holders).
#[test]
fn exclusive_refuses_while_holding_an_online_slot() {
    let r = std::thread::spawn(|| {
        let _slot = super::online_e2e::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        exclusive();
    })
    .join();
    let msg = r.expect_err("exclusive() inside an online slot must fail");
    let msg = msg.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(msg.contains("online slot"), "{msg}");
}

/// No game test takes the packs' lock by itself ([`exclusive_with_packs`] says why).
#[test]
fn only_this_file_takes_the_packs_lock() {
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
            if e.is_dir() {
                walk(&e, out);
            } else if e.extension().is_some_and(|x| x == "rs")
                && !e.ends_with("src/test_isolation.rs")
                && !e.ends_with("tests/test_isolation.rs")
                && std::fs::read_to_string(&e).unwrap().contains("test_lock()")
            {
                out.push(e.display().to_string());
            }
        }
    }
    let mut found = Vec::new();
    walk(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")), &mut found);
    walk(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../ob-game/src")), &mut found);
    assert!(found.is_empty(), "use test_isolation::exclusive_with_packs() in {found:?}");
}

/// The slots: the override first, else the available memory less the
/// reserve in 1 GB steps, never fewer than one.
#[test]
fn memory_slots_follow_the_available_memory() {
    assert_eq!(slots_for(Some(34_000), None), 31);
    assert_eq!(slots_for(Some(12_000), None), 9);
    assert_eq!(slots_for(Some(1_500), None), 1);
    assert_eq!(slots_for(Some(34_000), Some("3")), 3);
    assert_eq!(slots_for(Some(34_000), Some("0")), 1);
    assert_eq!(slots_for(None, None), usize::MAX);
    assert!(available_mb().is_some_and(|mb| mb > 0));
}

/// The test binary runs with RADV's colour compression off unless the
/// caller set `RADV_DEBUG` itself.
#[test]
#[cfg(target_os = "linux")]
fn the_test_binary_turns_dcc_off() {
    let v = std::env::var("RADV_DEBUG").expect("RADV_DEBUG set before main");
    if ob_game::test_isolation::NODCC_SET.load(std::sync::atomic::Ordering::Relaxed) {
        assert_eq!(v, "nodcc");
    }
}
