use std::sync::Mutex;

use ob_formats::formats::native_save::NativeSave;

/// The current profile: its name and the payload it was loaded from or
/// last saved as (the bytes the clone does not model go back unchanged).
pub(super) static CURRENT: Mutex<Option<(String, NativeSave)>> = Mutex::new(None);

/// [`CURRENT`], or the calling thread's own in a [`sandbox`].
fn with_current<R>(f: impl FnOnce(&mut Option<(String, NativeSave)>) -> R) -> R {
    // `f` runs exactly once: in the sandbox's closure (which then returns
    // Some) or below, so both `take`s find it.
    let mut f = Some(f);
    if let Some(r) = sandbox::with_current(|c| (f.take().expect("taken once"))(c)) {
        return r;
    }
    // A thread that panicked while holding the lock leaves a payload that
    // is still a whole, fixed-size save (`update_current` edits it in
    // place): keep using it rather than panicking on every later access
    // of the profile.
    (f.take().expect("taken once"))(&mut CURRENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

pub fn current_name() -> Option<String> {
    with_current(|c| c.as_ref().map(|c| c.0.clone()))
}

pub fn current_save() -> Option<NativeSave> {
    with_current(|c| c.as_ref().map(|c| c.1.clone()))
}

pub fn set_current(name: &str, save: NativeSave) {
    with_current(|c| *c = Some((name.to_string(), save)));
    // Another profile: the added cars' slots kept for the one before are not its.
    with_added(|a| {
        if a.as_ref().is_some_and(|(n, _)| n != name) {
            *a = None;
        }
    });
}

pub fn clear_current() {
    with_current(|c| *c = None);
    with_added(|a| *a = None);
}

/// The career slots holding an added car (a mod pack's) of the profile `name`, as its last commit or load left them
/// (the save sidecar's `[[car]]` entries; the profile's own payload holds a car the original has in their place).
pub type AddedCars = Vec<ob_assets::mod_packs::sidecar::Car>;

/// The added cars' slots kept for the profile `name` (none for another profile).
pub fn current_added(name: &str) -> AddedCars {
    with_added(|a| a.as_ref().filter(|(n, _)| n == name).map(|(_, c)| c.clone()).unwrap_or_default())
}

/// Keep the added cars' slots of the profile `name` (with its commit, or read from its sidecar at a load).
pub fn set_current_added(name: &str, cars: AddedCars) {
    with_added(|a| *a = Some((name.to_string(), cars)));
}

/// The added cars' slots kept for the current profile: [`ADDED`], or the calling thread's own in a [`sandbox`].
static ADDED: Mutex<Option<(String, AddedCars)>> = Mutex::new(None);

fn with_added<R>(f: impl FnOnce(&mut Option<(String, AddedCars)>) -> R) -> R {
    let mut f = Some(f);
    if let Some(r) = sandbox::with_added(|c| (f.take().expect("taken once"))(c)) {
        return r;
    }
    (f.take().expect("taken once"))(&mut ADDED.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

/// What the current profile keeps in Overbright's sidecar beside the native save (add-on parts, docs/modding/
/// add-on-parts.md): the profile's name and the sidecar's entries text. It is in memory with the current payload,
/// so a commit and a save point see the same things, and empty with no mod pack.
pub(super) static SIDE: Mutex<Option<(String, String)>> = Mutex::new(None);

fn with_side<R>(f: impl FnOnce(&mut Option<(String, String)>) -> R) -> R {
    let mut f = Some(f);
    if let Some(r) = sandbox::with_side(|c| (f.take().expect("taken once"))(c)) {
        return r;
    }
    (f.take().expect("taken once"))(&mut SIDE.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

/// The sidecar entries text kept for profile `name` (empty when none, or when it is another profile's).
pub fn side_text(name: &str) -> String {
    with_side(|c| c.as_ref().filter(|c| c.0.eq_ignore_ascii_case(name)).map(|c| c.1.clone()).unwrap_or_default())
}

/// Keeps `text` as profile `name`'s sidecar entries.
pub fn set_side_text(name: &str, text: String) {
    with_side(|c| *c = (!text.is_empty()).then(|| (name.to_string(), text)));
}

/// Change the current payload in place (the options live in the profile).
pub fn update_current(f: impl FnOnce(&mut NativeSave)) {
    with_current(|c| {
        if let Some(c) = c.as_mut() {
            f(&mut c.1);
        }
    });
}

/// Test isolation (docs/developing/test-determinism.md; not native, never entered by
/// the game): a thread's own data folder and current profile. The unit
/// tests run each test on a thread of its own in one process, where the
/// process-wide `XDG_DATA_HOME` and [`CURRENT`] made one test's saves and
/// committed profile the next test's start (a `Game::new` took another
/// test's profile, car and options: the flaky race tests of 2026-11-04).
/// A test thread that enters a sandbox reads and writes only its own
/// folder and current profile; the folder is removed when the thread ends.
/// Outside a sandbox (the game, every thread it spawns) nothing changes.
#[cfg(any(test, feature = "dev-harness"))]
#[doc(hidden)]
pub mod sandbox {
    use super::{AddedCars, NativeSave};
    use std::cell::RefCell;
    use std::path::PathBuf;

    struct Sandbox {
        dir: PathBuf,
        current: Option<(String, NativeSave)>,
        side: Option<(String, String)>,
        added: Option<(String, AddedCars)>,
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    thread_local! {
        static SANDBOX: RefCell<Option<Sandbox>> = const { RefCell::new(None) };
    }

    /// Give the calling thread a fresh, empty data folder under `parent`
    /// and no current profile, once: later calls on the same thread keep
    /// the sandbox (a test that builds a second game sees its own saves).
    /// Returns the thread's data folder.
    pub fn enter(parent: &std::path::Path) -> PathBuf {
        SANDBOX.with_borrow_mut(|s| {
            if s.is_none() {
                static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let dir = parent.join(format!("thread-{}-{n}", std::process::id()));
                let _ = std::fs::remove_dir_all(&dir);
                let _ = std::fs::create_dir_all(&dir);
                ob_core::platform::dirs::set_thread_data_home(dir.clone());
                *s = Some(Sandbox { dir, current: None, side: None, added: None });
            }
            s.as_ref().unwrap().dir.clone()
        })
    }

    /// Whether the calling thread is in a sandbox.
    pub fn active() -> bool {
        SANDBOX.with_borrow(Option::is_some)
    }

    pub(super) fn with_current<R>(f: impl FnOnce(&mut Option<(String, NativeSave)>) -> R) -> Option<R> {
        SANDBOX.with_borrow_mut(|s| s.as_mut().map(|s| f(&mut s.current)))
    }

    pub(super) fn with_side<R>(f: impl FnOnce(&mut Option<(String, String)>) -> R) -> Option<R> {
        SANDBOX.with_borrow_mut(|s| s.as_mut().map(|s| f(&mut s.side)))
    }

    pub(super) fn with_added<R>(f: impl FnOnce(&mut Option<(String, AddedCars)>) -> R) -> Option<R> {
        SANDBOX.with_borrow_mut(|s| s.as_mut().map(|s| f(&mut s.added)))
    }
}

/// Without the developer harness no thread is ever in a sandbox.
#[cfg(not(any(test, feature = "dev-harness")))]
pub(super) mod sandbox {
    use super::{AddedCars, NativeSave};

    pub(super) fn with_current<R>(_f: impl FnOnce(&mut Option<(String, NativeSave)>) -> R) -> Option<R> {
        None
    }

    pub(super) fn with_side<R>(_f: impl FnOnce(&mut Option<(String, String)>) -> R) -> Option<R> {
        None
    }

    pub(super) fn with_added<R>(_f: impl FnOnce(&mut Option<(String, AddedCars)>) -> R) -> Option<R> {
        None
    }
}
