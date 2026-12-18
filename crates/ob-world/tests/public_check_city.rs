//! The public determinism check on the generated test city (issues #92 and #705): the AI drives the generated car one lap
//! of the generated circuit to the finish, with no game file, no window, no GPU and no maintainer-only file, and the
//! state hash after every drawn frame at 60 a second (one tick each) is pinned. The same hashes must come out on every
//! system the simulation runs on. One world in this process (the collision stamps are process-wide): this binary has this
//! one test.
//!
//! `PUBLIC_CHECK_CITY_DIR=<dir>` uses the folder `cargo run -p ob-testcity --example gen -- <dir>` wrote (else the test
//! writes the same folder itself); `PUBLIC_CHECK_CITY_OUT=<file>` writes every frame's hashes there (the check script
//! compares the Linux and the Windows run); `PUBLIC_CHECK_PRINT=1` prints the digest to pin after a deliberate change
//! of the simulation; `PUBLIC_CHECK_CITY_EXPECT=<hex>` is the digest to compare with instead of the pinned one (the proof
//! that the check fails on a changed digest).

mod common;

use ob_core::frame_clock::TickClock;
use ob_world::public_check::{digest, state_hash};
use ob_world::world_loop::LoopInput;

/// The digest of every frame's two hashes (the car's state and the whole world's root hash), made on Linux x86-64; the
/// same on every system.
const DIGEST: u64 = 0xb513f44c575064af;
/// The frames to the player's finish of one lap (pinned by the digest too; this bound only stops a car that never finishes).
const MAX_FRAMES: u64 = 60 * 240;

#[test]
fn the_ai_laps_the_generated_city_with_the_same_hash_every_tick_everywhere() {
    let root = match std::env::var_os("PUBLIC_CHECK_CITY_DIR") {
        Some(d) => std::path::PathBuf::from(d),
        None => common::folder("public-check"),
    };
    assert!(root.join("OVERBRIGHT_TESTSET.txt").is_file(), "{} is not a generated test city", root.display());
    let mut w = common::lap_world(&root, false, 1);
    let mut clock = TickClock::default();
    let ns = 1_000_000_000 / 60;
    let input = LoopInput::default();
    let mut lines = Vec::new();
    let mut words = Vec::new();
    let mut top_speed = 0.0f32;
    let mut finished = None;
    for frame in 0..MAX_FRAMES {
        w.advance_frame(&mut clock, ns, &input);
        let (state, root_hash) = (state_hash(&w), w.root_hash());
        words.extend([state, root_hash]);
        lines.push(format!("{frame}\t{}\t{state:016x}\t{root_hash:016x}\n", w.drive.world_clock.tick));
        top_speed = top_speed.max(w.drive.state.velocity.length());
        if let Some(t) = w.race.as_ref().and_then(|r| r.racers.me.finished) {
            finished = Some(t);
            break;
        }
    }
    let d = digest(&words);
    if let Ok(path) = std::env::var("PUBLIC_CHECK_CITY_OUT") {
        std::fs::write(path, lines.concat() + &format!("digest\t{d:016x}\n")).unwrap();
    }
    if std::env::var("PUBLIC_CHECK_PRINT").is_ok() {
        println!("PUBLIC_CHECK_CITY digest {d:016x} frames {} finish {finished:?} top {top_speed}", lines.len());
    }
    // The scenario really raced: it finished the lap, fast, neither a crawl nor a teleport.
    let t = finished.expect("the AI finished one lap of the generated circuit");
    assert!(t > 15.0 && t < 120.0, "finish time {t}");
    assert!(top_speed > 20.0, "top speed {top_speed}");
    assert!(
        DIGEST != 0 || std::env::var("PUBLIC_CHECK_CITY_EXPECT").is_ok(),
        "the pinned DIGEST is still the placeholder 0: pin {d:016x} (PUBLIC_CHECK_PRINT=1 prints it)"
    );
    let want = match std::env::var("PUBLIC_CHECK_CITY_EXPECT") {
        Ok(h) => u64::from_str_radix(h.trim_start_matches("0x"), 16).expect("PUBLIC_CHECK_CITY_EXPECT is hex"),
        Err(_) => DIGEST,
    };
    assert_eq!(d, want, "digest {d:016x}");
}
