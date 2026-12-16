//! #702: foreign code that changes the floating-point control state makes the next tick's check fire
//! (`ob_core::float_env`, docs/developing/determinism.md); a thread that starts with the default ticks normally.
use super::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// What a graphics driver or an audio library does behind Rust's back: flush-to-zero on (MXCSR bit 15).
#[cfg(target_arch = "x86_64")]
fn foreign_flush_to_zero() {
    let mut v: u32 = 0;
    // SAFETY: stmxcsr / ldmxcsr on a local, setting one control bit.
    unsafe {
        std::arch::asm!("stmxcsr [{}]", in(reg) &mut v, options(nostack, preserves_flags));
        v |= 1 << 15;
        std::arch::asm!("ldmxcsr [{}]", in(reg) &v, options(nostack, preserves_flags));
    }
}

#[cfg(target_arch = "x86_64")]
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_foreign_change_of_the_float_state_fires_before_the_tick() {
    testkit::game();
    ob_core::float_env::enable_checks(true);
    let mut game = Game::new().unwrap();
    // The default: the tick runs.
    assert_eq!(ob_core::float_env::check(), Ok(()));
    game.advance(1.0 / 60.0).unwrap();
    // Foreign code changes it: the next tick's check fires and names the bit.
    foreign_flush_to_zero();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| game.advance(1.0 / 60.0)));
    let msg = match r {
        Ok(_) => String::new(),
        Err(e) => e.downcast_ref::<String>().cloned().unwrap_or_default(),
    };
    // This thread is the test's own: put the default back for whatever it runs next.
    ob_core::float_env::set_default();
    assert!(msg.contains("floating-point control state") && msg.contains("0x8000"), "the tick did not stop: {msg:?}");
    assert_eq!(ob_core::float_env::check(), Ok(()));
}
