//! The public determinism check's car scenario (issue #705): a synthetic car on a generated flat world, no game files.
//! One world in this process (the collision stamps are process-wide), so this binary has this one test.
//!
//! `PUBLIC_CHECK_OUT=<file>` writes every tick's hash there (the check script compares the Linux and the Windows run);
//! `PUBLIC_CHECK_PRINT=1` prints the digest to pin after a deliberate change of the simulation.

use ob_world::public_check::{TICKS, digest, run};

/// The digest of the 1200 tick hashes, made on Linux x86-64; the same on every system.
const DIGEST: u64 = 0xe14e560b2390c574;

#[test]
fn the_synthetic_car_gives_the_same_hash_every_tick_everywhere() {
    let r = run();
    let hashes = r.hashes;
    assert_eq!(hashes.len(), TICKS as usize);
    let d = digest(&hashes);
    if let Ok(path) = std::env::var("PUBLIC_CHECK_OUT") {
        let text: String = hashes.iter().enumerate().map(|(t, h)| format!("{t}\t{h:016x}\n")).collect();
        std::fs::write(path, text + &format!("digest\t{d:016x}\n")).unwrap();
    }
    if std::env::var("PUBLIC_CHECK_PRINT").is_ok() {
        println!("PUBLIC_CHECK digest {d:016x}");
    }
    // The scenario really drove: fast, far, and on the floor (a car that fell through or flew off would still hash).
    assert!(r.top_speed > 20.0, "top speed {}", r.top_speed);
    assert!(r.end.truncate().length() > 100.0, "end {:?}", r.end);
    assert!(r.highest < 2.0 && r.end.z > -0.5 && r.end.z < 2.0, "height {} end {:?}", r.highest, r.end);
    if std::env::var("PUBLIC_CHECK_PRINT").is_ok() {
        println!("PUBLIC_CHECK top {} end {:?} highest {}", r.top_speed, r.end, r.highest);
    }
    assert_eq!(d, DIGEST, "digest {d:016x}");
}
