use super::*;

/// The switch is process-wide: the tests that turn it hold this.
static SWITCH: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Foreign code: the change a library makes behind Rust's back (flush-to-zero, denormals-are-zero, a rounding mode).
#[cfg(target_arch = "x86_64")]
fn foreign_set(bits: u32) {
    let mut v: u32 = 0;
    // SAFETY: as `write`, but with the whole word including bits the module does not own.
    unsafe {
        std::arch::asm!("stmxcsr [{}]", in(reg) &mut v, options(nostack, preserves_flags));
        v |= bits;
        std::arch::asm!("ldmxcsr [{}]", in(reg) &v, options(nostack, preserves_flags));
    }
}

#[cfg(target_arch = "x86_64")]
const FTZ: u32 = 1 << 15;
#[cfg(target_arch = "x86_64")]
const DAZ: u32 = 1 << 6;
#[cfg(target_arch = "x86_64")]
const ROUND_UP: u32 = 2 << 13;

#[test]
fn a_thread_starts_with_the_default() {
    // Libtest's threads are Rust's: nothing has changed them.
    assert_eq!(check(), Ok(()));
    assert!(set_default().is_none());
}

#[cfg(target_arch = "x86_64")]
#[test]
fn foreign_code_changing_the_state_fires_the_check() {
    let _g = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    enable_checks(true);
    for (name, bits) in [("flush-to-zero", FTZ), ("denormals-are-zero", DAZ), ("round up", ROUND_UP)] {
        // Per-thread state: a thread of its own, so no other test sees it.
        let r = std::thread::spawn(move || {
            foreign_set(bits);
            let found = check().expect_err("the check must see the change");
            assert_ne!(found.found, DEFAULT);
            let panicked = std::panic::catch_unwind(assert_tick).is_err();
            let was = set_default();
            (panicked, was.is_some(), check())
        })
        .join()
        .unwrap();
        assert!(r.0, "{name}: assert_tick did not fire");
        assert!(r.1, "{name}: set_default did not report the change");
        assert_eq!(r.2, Ok(()), "{name}: set_default left the state changed");
    }
}

/// Opaque to the optimiser, so it cannot be moved across the register write.
#[cfg(target_arch = "x86_64")]
#[inline(never)]
fn mul(a: f32, b: f32) -> f32 {
    std::hint::black_box(a) * std::hint::black_box(b)
}

#[cfg(target_arch = "x86_64")]
#[test]
fn flush_to_zero_changes_a_result_which_is_why_it_matters() {
    let r = std::thread::spawn(|| {
        // 2e-38 is the smallest normals' neighbourhood; a quarter of it is a denormal result.
        let (c, d) = (std::hint::black_box(2.0e-38f32), std::hint::black_box(0.25f32));
        let kept = mul(c, d);
        foreign_set(FTZ);
        let flushed = mul(c, d);
        (kept, flushed)
    })
    .join()
    .unwrap();
    assert!(r.0 > 0.0, "5e-39 is representable as a denormal");
    assert_eq!(r.1, 0.0, "FTZ flushes it");
}

#[test]
fn checks_off_cost_nothing_and_do_not_fire() {
    let _g = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    enable_checks(false);
    assert!(!checks_enabled());
    assert_tick();
    enable_checks(true);
    assert!(checks_enabled());
}
