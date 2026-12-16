//! The floating-point control state a simulation tick runs under (#702, docs/developing/determinism.md).
//!
//! Rust does not change it and assumes the platform default: round to nearest, every exception masked, no
//! flush-to-zero and no denormals-are-zero (x86-64 `MXCSR` = 0x1F80, AArch64 `FPCR` = 0). Foreign code the process
//! loads (a graphics driver, an audio library, a plug-in) may leave it changed on a thread, and then the same
//! tick gives other bits on that PC. So:
//!
//! * [`set_default`] sets the default once, when a thread that runs simulation ticks starts;
//! * [`assert_tick`] checks at the start of every tick that it still is the default and panics when it is not (it
//!   names the control bits that differ). It runs in debug builds and, in a release build, when
//!   `NFSU2_FLOAT_ENV_CHECK=1` is set (the gates set it) or [`enable_checks`] was called;
//! * nothing writes the control registers during a tick, and none of this crate's other code does.
//!
//! The status flags (the exceptions raised so far) are not part of the state: they do not change a result.
//! Targets other than x86-64 and AArch64 have no reading here: every function is then a no-op ([`current`] is
//! `None`).

use std::sync::atomic::{AtomicU8, Ordering};

/// The control bits of the state: x86-64 `MXCSR` bits 6 (DAZ), 7..=12 (exception masks), 13..=14 (rounding) and 15
/// (FTZ); AArch64 `FPCR` bits 0..=8 (traps), 19..=24 (FZ, rounding, FZ16, ...) and the whole control field.
#[cfg(target_arch = "x86_64")]
const CONTROL_MASK: u32 = 0xFFC0;
#[cfg(target_arch = "aarch64")]
const CONTROL_MASK: u32 = 0x07FF_9F00 | 0x9F;
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const CONTROL_MASK: u32 = 0;

/// The default control bits (x86-64 `MXCSR` 0x1F80: all exceptions masked, nearest, FTZ and DAZ off; AArch64 `FPCR`
/// 0).
#[cfg(target_arch = "x86_64")]
pub const DEFAULT: u32 = 0x1F80;
#[cfg(not(target_arch = "x86_64"))]
pub const DEFAULT: u32 = 0;

/// The calling thread's control bits, `None` on a target this module has no reading for.
#[cfg(target_arch = "x86_64")]
pub fn current() -> Option<u32> {
    let mut v: u32 = 0;
    // SAFETY: stmxcsr stores the 32-bit register to the given address.
    unsafe { std::arch::asm!("stmxcsr [{}]", in(reg) &mut v, options(nostack, preserves_flags)) };
    Some(v & CONTROL_MASK)
}

/// See the x86-64 version.
#[cfg(target_arch = "aarch64")]
pub fn current() -> Option<u32> {
    let v: u64;
    // SAFETY: reading FPCR has no side effect.
    unsafe { std::arch::asm!("mrs {}, fpcr", out(reg) v, options(nomem, nostack, preserves_flags)) };
    Some(v as u32 & CONTROL_MASK)
}

/// See the x86-64 version.
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
pub fn current() -> Option<u32> {
    None
}

/// Writes the calling thread's control bits (the other bits are kept). Only [`set_default`] and the tests that
/// stand for foreign code call it.
#[cfg(target_arch = "x86_64")]
fn write(bits: u32) {
    let mut v: u32 = 0;
    // SAFETY: stmxcsr / ldmxcsr read and write the register through the given address; only reserved-free control
    // bits of a value the register held are changed.
    unsafe {
        std::arch::asm!("stmxcsr [{}]", in(reg) &mut v, options(nostack, preserves_flags));
        v = (v & !CONTROL_MASK) | (bits & CONTROL_MASK);
        std::arch::asm!("ldmxcsr [{}]", in(reg) &v, options(nostack, preserves_flags));
    }
}

#[cfg(target_arch = "aarch64")]
fn write(bits: u32) {
    // SAFETY: FPCR is read and written back with only its control bits changed.
    unsafe {
        let v: u64;
        std::arch::asm!("mrs {}, fpcr", out(reg) v, options(nomem, nostack, preserves_flags));
        let v = (v & !(CONTROL_MASK as u64)) | (bits & CONTROL_MASK) as u64;
        std::arch::asm!("msr fpcr, {}", in(reg) v, options(nomem, nostack, preserves_flags));
    }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
fn write(_bits: u32) {}

/// The control bits differ from the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mismatch {
    /// What the thread has.
    pub found: u32,
    /// What it should have ([`DEFAULT`]).
    pub wanted: u32,
}

impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the floating-point control state is {:#06x}, not the default {:#06x} (differing bits {:#06x}: something outside Rust changed it on this thread)",
            self.found,
            self.wanted,
            self.found ^ self.wanted
        )
    }
}

/// Whether the calling thread's control state is the default (Ok on a target without a reading).
pub fn check() -> Result<(), Mismatch> {
    match current() {
        Some(found) if found != DEFAULT => Err(Mismatch { found, wanted: DEFAULT }),
        _ => Ok(()),
    }
}

/// Sets the calling thread's control state to the default, once, when a thread that runs simulation ticks starts.
/// Returns what it replaced when that was not the default.
pub fn set_default() -> Option<Mismatch> {
    let was = check().err();
    if was.is_some() {
        write(DEFAULT);
    }
    was
}

// 0 = not read yet, 1 = off, 2 = on.
static CHECKS: AtomicU8 = AtomicU8::new(0);

/// Turns the per-tick check on or off (the variable `NFSU2_FLOAT_ENV_CHECK` and the debug-build default apply until
/// the first call).
pub fn enable_checks(on: bool) {
    CHECKS.store(if on { 2 } else { 1 }, Ordering::Relaxed);
}

/// Whether [`assert_tick`] checks: debug builds always, else `NFSU2_FLOAT_ENV_CHECK` set to something other than
/// `0`.
pub fn checks_enabled() -> bool {
    match CHECKS.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = cfg!(debug_assertions) || std::env::var_os("NFSU2_FLOAT_ENV_CHECK").is_some_and(|v| v != "0");
            CHECKS.store(if on { 2 } else { 1 }, Ordering::Relaxed);
            on
        }
    }
}

/// The check at the start of a tick: panics with the differing bits when the thread's control state is not the
/// default and the checks are on ([`checks_enabled`]). Off, it costs one relaxed load.
#[inline]
pub fn assert_tick() {
    if checks_enabled()
        && let Err(m) = check()
    {
        panic!("simulation tick: {m}");
    }
}

#[cfg(test)]
mod tests;
