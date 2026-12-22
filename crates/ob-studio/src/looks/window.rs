//! Looks in Studio's window (docs/modding/studio-looks.md, "In Studio's window"): "Open in paint program" does what
//! `looks open` and `looks watch` do on the command line, from the window.
//!
//! - [`Bench::open`] writes the texture's work file with [`Workbench::start`] (the same path as `looks open`, so a
//!   work file that exists is kept and "Repaint from blank" is refused over one), then hands it to the system's
//!   default image program through an [`Opener`] ([`SystemOpener`]; a test brings its own).
//! - A watcher thread then runs the same loop as `looks watch` ([`Workbench::tick`]): each save, once it
//!   settled, is one step of the mod's history, and the window reads [`WatchState`] to say "watching", what was last
//!   taken in, and what went wrong. The mod is open in the window, so a step goes to it through the mod's inbox.
//!
//! Nothing here writes into the game's folder; the work files stay in the mod's `work/looks`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use super::work::{Imported, Workbench};
use super::{Looks, Origin, TextureId, Textures};
use crate::history::{History, disk};

/// How often the watcher looks at the work files (the command line's `looks watch` rate).
pub const POLL: Duration = Duration::from_millis(50);

/// The author the window's watcher puts on its steps.
pub const AUTHOR: &str = "overbright-studio (Looks)";

/// What opens a work file in a program.
pub trait Opener: Send + Sync {
    /// Open `path` with the program the system has for pictures.
    fn open(&self, path: &Path) -> Result<(), String>;
}

/// The system's default image program: `xdg-open` (Linux), `open` (macOS), `start` (Windows).
pub struct SystemOpener;

impl Opener for SystemOpener {
    fn open(&self, path: &Path) -> Result<(), String> {
        use std::process::{Command, Stdio};
        #[cfg(target_os = "windows")]
        let mut c = {
            let mut c = Command::new("cmd");
            c.args(["/C", "start", ""]).arg(path);
            c
        };
        #[cfg(target_os = "macos")]
        let mut c = {
            let mut c = Command::new("open");
            c.arg(path);
            c
        };
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let mut c = {
            let mut c = Command::new("xdg-open");
            c.arg(path);
            c
        };
        let mut child = c
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("no program could be started for {}: {e}", path.display()))?;
        // Reaped in the background; the program itself is not waited on.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

/// What "Open in paint program" made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub id: TextureId,
    pub name: String,
    pub work_file: PathBuf,
    pub origin: Origin,
}

/// The last save the watcher took in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Take {
    pub id: TextureId,
    /// Its name (the id when it has none).
    pub name: String,
    /// For people: `made step 4`, `unchanged`, `sent to Studio`.
    pub words: String,
}

/// What the watcher has done so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchState {
    /// The watcher runs.
    pub running: bool,
    /// How many saves were taken in.
    pub takes: usize,
    pub last: Option<Take>,
    /// What went wrong last (a save that does not read, the history): cleared by the next take-in.
    pub error: Option<String>,
}

struct Shared {
    stop: AtomicBool,
    state: Mutex<WatchState>,
    /// The names of the textures opened here, for the messages.
    names: Mutex<std::collections::HashMap<TextureId, String>>,
}

impl Shared {
    /// A texture as its messages name it (its id when it has no name).
    fn name(&self, id: TextureId) -> String {
        self.names.lock().ok().and_then(|n| n.get(&id).cloned()).unwrap_or_else(|| id.to_string())
    }
}

/// The mod's work files, opened from the window and watched.
pub struct Bench {
    dir: PathBuf,
    edir: PathBuf,
    bench: Arc<Mutex<Workbench>>,
    shared: Arc<Shared>,
    handle: Option<JoinHandle<()>>,
}

impl Bench {
    /// The work files of the mod in `dir` (its editor folder `edir`); nothing is watched until a texture is opened.
    pub fn new(dir: &Path, edir: &Path) -> Bench {
        Bench {
            dir: dir.to_path_buf(),
            edir: edir.to_path_buf(),
            bench: Arc::new(Mutex::new(Workbench::open(dir, edir))),
            shared: Arc::new(Shared { stop: AtomicBool::new(false), state: Mutex::new(WatchState::default()), names: Mutex::default() }),
            handle: None,
        }
    }

    /// The mod's folder this bench is for.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The work file of `id`, when one is open: its path.
    pub fn work_file(&self, id: TextureId) -> Option<PathBuf> {
        let w = self.bench.lock().ok()?;
        w.file(id).map(|f| w.path(f))
    }

    /// Open `id` in the paint program: write its work file (as `looks open` does; `blank` is "Repaint from
    /// blank"), hand it to `opener`, and watch the work files.
    pub fn open(
        &mut self,
        looks: &Looks,
        id: TextureId,
        textures: &dyn Textures,
        blank: bool,
        opener: &dyn Opener,
    ) -> Result<Opened, String> {
        let (f, path) = {
            let mut w = self.bench.lock().map_err(|_| "the work files are busy".to_string())?;
            let f = w.start(looks, id, textures, blank)?;
            let path = w.path(&f);
            (f, path)
        };
        if !f.name.is_empty()
            && let Ok(mut n) = self.shared.names.lock()
        {
            n.insert(id, f.name.clone());
        }
        opener.open(&path)?;
        self.watch();
        Ok(Opened { id, name: f.name, work_file: path, origin: f.origin })
    }

    /// Start watching (a watcher already running keeps going).
    pub fn watch(&mut self) {
        if self.handle.as_ref().is_some_and(|h| !h.is_finished()) {
            return;
        }
        self.shared.stop.store(false, Ordering::SeqCst);
        if let Ok(mut s) = self.shared.state.lock() {
            s.running = true;
        }
        let (dir, edir) = (self.dir.clone(), self.edir.clone());
        let (bench, shared) = (self.bench.clone(), self.shared.clone());
        self.handle = Some(std::thread::spawn(move || {
            let note = |e: String| {
                if let Ok(mut s) = shared.state.lock() {
                    s.error = Some(e);
                }
            };
            let mut h = match History::open(&dir, &edir, &crate::mod_docs(&dir), AUTHOR, Arc::new(disk::Real)) {
                Ok(h) => h,
                Err(e) => {
                    note(format!("{}: {e}", dir.display()));
                    if let Ok(mut s) = shared.state.lock() {
                        s.running = false;
                    }
                    return;
                }
            };
            let mut text = h.doc(super::FILE).map(str::to_string);
            while !shared.stop.load(Ordering::SeqCst) {
                let r = match bench.lock() {
                    Ok(mut w) => w.tick(&mut h, AUTHOR, &mut text, &mut |id, r| {
                        let Ok(mut s) = shared.state.lock() else { return };
                        match r {
                            Ok(i) => {
                                s.takes += 1;
                                s.error = None;
                                s.last = Some(Take { id, name: shared.name(id), words: words(&i) });
                            }
                            Err(e) => s.error = Some(format!("{}: {e}", shared.name(id))),
                        }
                    }),
                    Err(_) => break,
                };
                if let Err(e) = r {
                    note(e);
                }
                std::thread::sleep(POLL);
            }
            if let Ok(mut s) = shared.state.lock() {
                s.running = false;
            }
        }));
    }

    /// What the watcher has done.
    pub fn state(&self) -> WatchState {
        self.shared.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Stop watching (the work files stay).
    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A take-in's words, as the window shows it.
pub fn words(i: &Imported) -> String {
    match i {
        Imported::Step(seq) => format!("made step {seq}"),
        Imported::Unchanged => "unchanged".into(),
        Imported::Sent(_) => "sent to the window".into(),
    }
}
