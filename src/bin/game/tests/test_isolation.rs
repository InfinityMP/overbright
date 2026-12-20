//! Test isolation for the game's unit tests (docs/developing/test-determinism.md;
//! test-only, `cfg(test)`).
//!
//! libtest runs every test on a thread of its own, all in one process, so
//! whatever lives process-wide is shared between tests that run at the same
//! time:
//!
//! * the data folder (`XDG_DATA_HOME`: options.txt, the profiles on disk)
//!   and the current profile (`profiles::CURRENT`) — [`Game::new`] read
//!   both, so a race test started in another test's profile, its car and
//!   options (the flaky `wrong_way_street_x` / `rivals_keep_the_race_route`
//!   of 2026-11-04). Each test thread now gets a sandbox of its own
//!   (`profiles::sandbox`): an empty data folder and no current profile.
//! * the Enhancements page's values (`qol`'s settings store, put in force by
//!   `Settings::apply_enhancements`, which every `Game::new` runs) and the
//!   other display globals. A test that changes them takes [`exclusive`]:
//!   it waits for every running game test to end and holds the others off
//!   until it ends; the native defaults are put back then. Every other game
//!   test holds [`shared`] (taken by `Game::new`), so no test ever sees
//!   another's values.
//!
//! * the machine's memory: every game test builds a `Game` (its world,
//!   cars, renderers' data), about 0.4 GB each and up to 1.1 GB at a time
//!   for the largest. libtest runs as many tests at once as the machine has
//!   cores, so a many-core machine with little memory ran out of it. A game
//!   test takes a memory slot ([`slot`]) before anything else; the number
//!   of slots comes from the memory available when the first test starts
//!   (docs/developing/testing.md "Memory").
//!
//! The guards live in a thread-local slot and are released when the test's
//! thread ends (also after a panic).
//!
//! * the GPU driver's run-to-run noise: RADV's delta colour compression on
//!   the multisampled scene draws one or two edge pixels of an identical
//!   frame differently about once in a thousand draws (an alpha-tested palm
//!   edge in `streak_ticks`), which the light trails then carry into later
//!   frames. The test binary starts with `RADV_DEBUG=nodcc` ([`NODCC`]), as
//!   the checks and parity gates do; a `RADV_DEBUG` already set is kept
//!   (`RADV_DEBUG=` keeps DCC on).

use std::cell::RefCell;
use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

static SETTINGS: RwLock<()> = RwLock::new(());

/// Whether [`NODCC`] set `RADV_DEBUG` (the caller had not).
#[cfg(target_os = "linux")]
static NODCC_SET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `RADV_DEBUG=nodcc` for the whole test binary unless the caller set
/// `RADV_DEBUG`: run from the ELF's init array, before `main` and before
/// any thread or Vulkan instance exists (the only safe point to change the
/// environment). Only Mesa's RADV reads the variable.
#[cfg(target_os = "linux")]
#[used]
#[unsafe(link_section = ".init_array")]
pub(crate) static NODCC: extern "C" fn() = {
    extern "C" fn nodcc() {
        if std::env::var_os("RADV_DEBUG").is_none() {
            // SAFETY: the process has a single thread before `main`.
            unsafe { std::env::set_var("RADV_DEBUG", "nodcc") };
            NODCC_SET.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    nodcc
};

enum Held {
    Shared(#[allow(dead_code)] RwLockReadGuard<'static, ()>),
    Exclusive(#[allow(dead_code)] RwLockWriteGuard<'static, ()>),
}

struct Slot(Option<Held>, Option<MemorySlot>);

impl Drop for Slot {
    fn drop(&mut self) {
        if matches!(self.0, Some(Held::Exclusive(_))) {
            reset_globals();
        }
    }
}

thread_local! {
    static HELD: RefCell<Slot> = const { RefCell::new(Slot(None, None)) };
}

/// The native defaults of the globals a test may change, put back as an
/// exclusive test ends.
fn reset_globals() {
    ob_menus::frontend::options::Settings::default().apply_enhancements();
    ob_render::render::blur_dof::set_photo_mode(false);
    ob_render::render::probes::set_burst_serial(false);
    ob_render::render::probes::set_read_back_lag(false);
    ob_render::render::probes::set_read_back_busy(0);
    ob_settings::qol::set_output_size((0, 0));
    ob_menus::frontend::career::UNLOCK_ALL.store(false, std::sync::atomic::Ordering::Relaxed);
    // The headless modes' waiting surface builds (the first-use tests set
    // it): left on, a later test's loads (the outrun variety's) waited for
    // a tick count instead of the load.
    ob_assets::surface_maps::set_blocking(false);
    // A test's rain scene (`--shot explore_rain`'s clock): also put back
    // when the test failed before it did so itself.
    crate::dev::hooks::SHOT_RAIN_CLOCK.store(0, std::sync::atomic::Ordering::Relaxed);
    // A test run's mod (its record overlays and engine tables), also when the test failed before it took it
    // away itself.
    if ob_assets::mod_packs::test_mod().is_some() {
        ob_assets::mod_packs::set_test_mod(None);
        ob_assets::car::reload_overlays();
        ob_assets::mod_packs::remount_tables();
    }
}

/// The calling test's sandbox (its own data folder and current profile)
/// and its shared hold on the process-wide settings; done by `Game::new`,
/// once per test thread.
pub(crate) fn enter() {
    // NFSU2_TEST_SHARED_STATE=1: the old shared state (no sandbox, no
    // hold), to reproduce the flakes this fixes.
    if std::env::var_os("NFSU2_TEST_SHARED_STATE").is_some() {
        return;
    }
    let parent = std::env::temp_dir().join(format!("nfsu2-unittest-{}", std::process::id()));
    ob_menus::frontend::profiles::sandbox::enter(&parent);
    shared();
}

/// The memory one game test may take at once (its `Game`, with room to
/// spare: the measured largest is 1.1 GB, the usual 0.3-0.5 GB).
const SLOT_MB: u64 = 1024;
/// Left free for the rest of the machine (and the test binary's own data).
const RESERVE_MB: u64 = 2048;

/// The number of game tests that may run at once: `OB_TEST_GAME_SLOTS`, else
/// the memory available now ([`RESERVE_MB`] kept free) in [`SLOT_MB`] steps,
/// at least 1; unlimited where the memory cannot be read.
fn slots_for(avail_mb: Option<u64>, env: Option<&str>) -> usize {
    if let Some(n) = env.and_then(|v| v.trim().parse::<usize>().ok()) {
        return n.max(1);
    }
    match avail_mb {
        Some(mb) => (mb.saturating_sub(RESERVE_MB) / SLOT_MB).max(1) as usize,
        None => usize::MAX,
    }
}

/// MemAvailable (Linux), in MB.
fn available_mb() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find(|l| l.starts_with("MemAvailable:"))?;
    Some(line.split_whitespace().nth(1)?.parse::<u64>().ok()? / 1024)
}

/// The free memory slots ([`slot`]), sized at the first use.
static SLOTS: std::sync::Mutex<Option<usize>> = std::sync::Mutex::new(None);
static SLOT_FREED: std::sync::Condvar = std::sync::Condvar::new();

/// A held memory slot, given back when dropped (the test's thread ends).
struct MemorySlot;

impl Drop for MemorySlot {
    fn drop(&mut self) {
        let mut free = SLOTS.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = free.as_mut() {
            *n = n.saturating_add(1);
        }
        SLOT_FREED.notify_one();
    }
}

/// This test's memory slot for the rest of it: waits while as many game
/// tests run as the memory allows (a no-op when the thread holds one).
/// Always taken before the settings' hold, so a test waiting for a slot
/// holds nothing another test waits for.
pub(crate) fn slot() {
    HELD.with_borrow_mut(|h| {
        if h.1.is_some() {
            return;
        }
        let mut free = SLOTS.lock().unwrap_or_else(PoisonError::into_inner);
        if free.is_none() {
            let n = slots_for(available_mb(), std::env::var("OB_TEST_GAME_SLOTS").ok().as_deref());
            if n != usize::MAX {
                eprintln!("game tests: at most {n} at once (memory available; OB_TEST_GAME_SLOTS overrides)");
            }
            *free = Some(n);
        }
        while free.is_some_and(|n| n == 0) {
            free = SLOT_FREED.wait(free).unwrap_or_else(PoisonError::into_inner);
        }
        if let Some(n) = free.as_mut() {
            *n = n.saturating_sub(1);
        }
        h.1 = Some(MemorySlot);
    });
}

/// A shared hold on the process-wide settings for the rest of the test (a
/// no-op when the thread holds one already, shared or exclusive).
pub(crate) fn shared() {
    slot();
    HELD.with_borrow_mut(|h| {
        if h.0.is_none() {
            h.0 = Some(Held::Shared(SETTINGS.read().unwrap_or_else(PoisonError::into_inner)));
        }
    });
}

/// The process-wide settings for this test alone, for the rest of it: call
/// before changing the Enhancements (`apply_enhancements`), photo mode or
/// other display globals. Waits until no other game test runs; the
/// defaults are put back when the test ends.
pub(crate) fn exclusive() {
    // Waiting for every shared hold while holding an online slot deadlocks: the slots' other holders run games whose
    // shared holds wait behind this one (the 2026-12-18 hang). Take exclusive() first and no slot.
    assert_eq!(
        super::online_e2e::online_slots_held(),
        0,
        "test_isolation::exclusive() while holding an online slot (online_e2e::SERIAL) deadlocks: take exclusive() and no slot"
    );
    slot();
    HELD.with_borrow_mut(|h| {
        if matches!(h.0, Some(Held::Exclusive(_))) {
            return;
        }
        // Give up this thread's own shared hold first (it would wait on
        // itself), then wait for the others.
        h.0 = None;
        h.0 = Some(Held::Exclusive(SETTINGS.write().unwrap_or_else(PoisonError::into_inner)));
    });
}

/// For a test that mounts packs (they are process-wide): this test alone, then the packs' lock, which it returns. The
/// only place in the game's tests that takes `mod_packs::test_lock`, so the order is always the same: a test that held
/// the packs' lock and then waited in `Game::new`, beside one in [`exclusive`] that waited for the packs' lock, stopped
/// the whole run.
pub(crate) fn exclusive_with_packs() -> ob_assets::mod_packs::TestLock {
    exclusive();
    ob_assets::mod_packs::test_lock()
}

/// Whether the calling thread holds the settings exclusively.
pub(crate) fn is_exclusive() -> bool {
    HELD.with_borrow(|h| matches!(h.0, Some(Held::Exclusive(_))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every game test file that puts Enhancements values in force also takes [`exclusive`] (a test that changes the
    /// process's values in force while others run changes theirs). `online_career.rs` sets only Durable Saves, which
    /// are read per thread (`qol::durable_saves`), and needs no exclusive hold.
    #[test]
    fn a_test_that_applies_enhancements_takes_the_settings_alone() {
        const PER_THREAD_ONLY: &[&str] = &["tests/online_career.rs"];
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src/bin/game/tests"));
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
            let _slot = super::super::online_e2e::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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
                    && !e.ends_with("tests/test_isolation.rs")
                    && std::fs::read_to_string(&e).unwrap().contains("test_lock()")
                {
                    out.push(e.display().to_string());
                }
            }
        }
        let mut found = Vec::new();
        walk(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src/bin/game")), &mut found);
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
        if super::NODCC_SET.load(std::sync::atomic::Ordering::Relaxed) {
            assert_eq!(v, "nodcc");
        }
    }
}
