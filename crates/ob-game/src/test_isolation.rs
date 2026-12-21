//! Test isolation for the game's unit tests (docs/developing/test-determinism.md;
//! test-only: this crate's `cfg(test)` and, through the `test-hooks` feature, the
//! game's tests in `ob-game-dev`, whose test binary turns it on at its start, [`unit_tests_start`]).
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

/// Whether [`nodcc`] set `RADV_DEBUG` (the caller had not).
#[cfg(target_os = "linux")]
pub static NODCC_SET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `RADV_DEBUG=nodcc` for the whole test binary unless the caller set
/// `RADV_DEBUG`: run from the ELF's init array, before `main` and before
/// any thread or Vulkan instance exists (the only safe point to change the
/// environment). Only Mesa's RADV reads the variable.
#[cfg(target_os = "linux")]
pub extern "C" fn nodcc() {
    if std::env::var_os("RADV_DEBUG").is_none() {
        // SAFETY: the process has a single thread before `main`.
        unsafe { std::env::set_var("RADV_DEBUG", "nodcc") };
        NODCC_SET.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// [`nodcc`] at this crate's own test binary's start.
#[cfg(all(test, target_os = "linux"))]
#[used]
#[unsafe(link_section = ".init_array")]
static NODCC: extern "C" fn() = nodcc;

/// The start of a test binary over this crate (`ob-game-dev`'s, from its init
/// array, before `main`): [`nodcc`], and from now on the process is the unit
/// tests ([`crate::dev_hooks::unit_tests`]: `Game::new` sandboxes each test
/// thread, the test-only paths are on).
#[cfg(feature = "test-hooks")]
pub fn unit_tests_start() {
    #[cfg(target_os = "linux")]
    nodcc();
    crate::dev_hooks::UNIT_TESTS.store(true, std::sync::atomic::Ordering::Relaxed);
}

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
    crate::dev_hooks::SHOT_RAIN_CLOCK.store(0, std::sync::atomic::Ordering::Relaxed);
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
pub fn enter() {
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
pub fn slots_for(avail_mb: Option<u64>, env: Option<&str>) -> usize {
    if let Some(n) = env.and_then(|v| v.trim().parse::<usize>().ok()) {
        return n.max(1);
    }
    match avail_mb {
        Some(mb) => (mb.saturating_sub(RESERVE_MB) / SLOT_MB).max(1) as usize,
        None => usize::MAX,
    }
}

/// MemAvailable (Linux), in MB.
pub fn available_mb() -> Option<u64> {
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
pub fn slot() {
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
pub fn shared() {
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
pub fn exclusive() {
    // Waiting for every shared hold while holding an online slot deadlocks: the slots' other holders run games whose
    // shared holds wait behind this one (the 2026-12-18 hang). Take exclusive() first and no slot.
    assert_eq!(
        online_slots_held(),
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
pub fn exclusive_with_packs() -> ob_assets::mod_packs::TestLock {
    exclusive();
    ob_assets::mod_packs::test_lock()
}

/// Whether the calling thread holds the settings exclusively.
pub fn is_exclusive() -> bool {
    HELD.with_borrow(|h| matches!(h.0, Some(Held::Exclusive(_))))
}

thread_local! {
    /// Online slots this thread holds (the game's online tests' `online_e2e::SERIAL`, ob-game-dev; [`online_slots_held`]).
    pub static ONLINE_SLOTS_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Online slots the calling thread holds: [`exclusive`] refuses to wait while it holds one.
pub fn online_slots_held() -> usize {
    ONLINE_SLOTS_HERE.with(std::cell::Cell::get)
}
