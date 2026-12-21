//! Studio's link to a test run (`--studio-link <folder>`, `tools::map::link`).
//! Between two frames (the test loop's `about_to_wait`, never inside a
//! tick, so gameplay is the same at any frame rate) the game looks at
//! Studio's command file about ten times a second and does a new command:
//! read the mod again and start the run over with it, or just start over.
//! It writes its own state file about twice a second, so Studio can show
//! that the game is connected. Without the flag no `Link` exists and the
//! test loop does nothing more than before.
use crate::*;
use ob_map::tools::map::link;
use ob_map::tools::map::link::{Aim, GameState, Op};

pub const POLL: std::time::Duration = std::time::Duration::from_millis(100);
const BEAT: std::time::Duration = std::time::Duration::from_millis(500);

pub struct Link {
    dir: std::path::PathBuf,
    seen: u64,
    polled: std::time::Instant,
    beat: std::time::Instant,
    ok: bool,
    note: String,
    /// Turns of the loop so far (the state file says them).
    turns: u64,
    /// The mod as the world was last made with it (an edit is applied in
    /// place against it).
    known: Option<ob_map::tools::map::format::MapMod>,
    /// The mod's record and table files as the run has them (an edit is taken in when they differ).
    records: Vec<(String, Vec<u8>)>,
    /// What the last command did, one line (the state file says it).
    done: String,
    /// `--map-mem-cap`: the resident memory (bytes) at which the run stops itself, and when it looked last.
    pub cap: Option<(u64, std::time::Instant)>,
}

/// The process's resident memory in bytes (Linux; None elsewhere).
pub fn resident_bytes() -> Option<u64> {
    let t = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb = t.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.split_whitespace().next()?.parse::<u64>().ok()?;
    Some(kb * 1024)
}

/// The one mod this run applies, as the game has it now.
fn current_mod() -> Option<(String, ob_map::tools::map::format::MapMod)> {
    ob_assets::tools::map::active().first().cloned()
}

/// Files under `dir`, counted (the textures a run looks into).
fn files_under(dir: &std::path::Path) -> usize {
    let Ok(rd) = ob_core::dir_order::read_dir(dir) else { return 0 };
    rd.flatten().map(|e| if e.path().is_dir() { files_under(&e.path()) } else { 1 }).sum()
}

/// What this run loaded (the opt-in probe, `Op::Loaded`).
fn loaded() -> link::Loaded {
    use ob_map::tools::map::format::PropEdit;
    let mut l = link::Loaded::default();
    if let Some((folder, m)) = current_mod() {
        l.folder = folder;
        l.races = m.races.len();
        l.collision = m.collision.len();
        for e in &m.props {
            match e {
                PropEdit::Move { .. } => l.moved += 1,
                PropEdit::Delete { .. } => l.deleted += 1,
                PropEdit::Add { .. } => l.added += 1,
            }
        }
    }
    if let Some(o) = ob_assets::tools::map::only() {
        l.file = o.path(&ob_map::tools::map::store::maps_dir()).display().to_string();
    }
    for car in [false, true] {
        for d in ob_assets::tools::map::texture_roots(car) {
            l.textures.push((d.display().to_string(), files_under(&d)));
        }
    }
    l
}

impl Link {
    /// Write what the run loaded (`loaded.txt`) for Studio.
    fn answer_loaded(&mut self) -> Result<(), String> {
        link::write_loaded(&self.dir, &loaded()).map_err(|e| format!("what was loaded could not be written: {e}"))
    }

    pub fn new(dir: std::path::PathBuf) -> Link {
        log::info!("map test: Studio link {}", dir.display());
        let mut l = Link { dir, seen: 0, polled: std::time::Instant::now(), beat: std::time::Instant::now(), ok: true, note: String::new(), turns: 0, known: current_mod().map(|m| m.1), records: crate::flow::live_apply::record_files(), done: String::new(), cap: None };
        l.write();
        l
    }

    /// Stop the run when its memory passes `mb` MiB (`--map-mem-cap`).
    pub fn with_cap(mut self, mb: Option<u64>) -> Link {
        self.cap = mb.map(|m| (m << 20, std::time::Instant::now()));
        self
    }

    /// Whether the run is over its memory cap (looked at about once a second); says so over the link when it is.
    fn over_cap(&mut self) -> bool {
        let Some((cap, at)) = self.cap.as_mut() else { return false };
        if at.elapsed() < std::time::Duration::from_secs(1) {
            return false;
        }
        *at = std::time::Instant::now();
        let cap = *cap;
        let Some(used) = resident_bytes().filter(|&u| u > cap) else { return false };
        let note = format!("the game stopped: it used {} MiB, over the cap of {} MiB", used >> 20, cap >> 20);
        log::error!("Studio link: {note}");
        (self.ok, self.note) = (false, note);
        self.write();
        true
    }

    fn write(&mut self) {
        self.beat = std::time::Instant::now();
        let s = GameState { pid: std::process::id(), seq: self.seen, beat_ms: link::now_ms(), ok: self.ok, note: self.note.clone(), turns: self.turns };
        if let Err(e) = link::write_state(&self.dir, &s) {
            log::warn!("Studio link: state not written: {e}");
        }
    }

    /// One look between two frames. True: Studio asked the run to end.
    pub(crate) fn poll(&mut self, game: &mut Game, test: &mut super::cli::MapTest, watch: &mut super::cli::EndWatch) -> bool {
        self.turns += 1;
        if self.over_cap() {
            return true;
        }
        // Dev harness: `NFSU2_LINK_PANIC=<turns>` panics on purpose at that turn of the loop (the check that Studio's
        // test window shows why a linked game stopped, docs/modding/studio.md "When the game stops").
        #[cfg(feature = "dev-harness")]
        if std::env::var("NFSU2_LINK_PANIC").ok().and_then(|v| v.parse::<u64>().ok()).is_some_and(|n| self.turns >= n) {
            log::warn!("Studio link: a panic on purpose (NFSU2_LINK_PANIC)");
            panic!("link test: a panic on purpose");
        }
        let Some(c) = self.next() else { return false };
        match c.op {
            Op::Probe | Op::Stop => {
                // Answered at once, nothing started over.
                self.finish(Ok(()), c.seq);
                return c.op == Op::Stop;
            }
            Op::Loaded => {
                let r = self.answer_loaded();
                self.finish(r, c.seq);
                return false;
            }
            Op::Apply | Op::Restart => {}
        }
        let r = apply(game, test, &c, &mut self.known, &mut self.records, &mut self.done);
        let restarted = r == Ok(true);
        self.finish(r.map(|_| ()), c.seq);
        // The run began again: the end watch starts over with it.
        if restarted {
            *watch = super::cli::EndWatch::new(test);
        }
        false
    }

    /// One look of a headless run (a simulation): probe and stop only, as
    /// there is no window to start over. True: end the run.
    pub fn poll_headless(&mut self) -> bool {
        self.turns += 1;
        if self.over_cap() {
            return true;
        }
        let Some(c) = self.next() else { return false };
        let r = match c.op {
            Op::Probe | Op::Stop => Ok(()),
            Op::Loaded => self.answer_loaded(),
            Op::Apply | Op::Restart => Err("a simulation is not started over; start another".to_string()),
        };
        self.finish(r, c.seq);
        c.op == Op::Stop
    }

    /// The new command, when it is time to look and there is one; else the
    /// beat when it is due.
    fn next(&mut self) -> Option<link::Command> {
        if self.polled.elapsed() < POLL {
            return None;
        }
        self.polled = std::time::Instant::now();
        let c = link::read_command(&self.dir).filter(|c| c.seq > self.seen);
        if c.is_none() && self.beat.elapsed() >= BEAT {
            self.write();
        }
        c
    }

    fn finish(&mut self, r: Result<(), String>, seq: u64) {
        self.seen = seq;
        match r {
            Ok(()) => (self.ok, self.note) = (true, std::mem::take(&mut self.done)),
            Err(e) => {
                log::warn!("Studio link: command {seq} not done: {e}");
                (self.ok, self.note) = (false, e);
            }
        }
        self.write();
    }
}

/// Do `c` (an apply or restart): the aim it names (else the run's own), the mod read again for
/// `Apply` (free roam then goes on from where the car is), the run started
/// over. The run's aim changes only when it started.
pub fn apply(
    game: &mut Game,
    test: &mut super::cli::MapTest,
    c: &link::Command,
    known: &mut Option<ob_map::tools::map::format::MapMod>,
    records: &mut Vec<(String, Vec<u8>)>,
    done: &mut String,
) -> Result<bool, String> {
    // An edit alone (no new aim, no new car or clock) goes into the running
    // world; what cannot goes the way of a restart, and says why.
    let mut why = None;
    if c.op == Op::Apply && c.aim.is_none() && c.focus.is_none() {
        if let Some(o) = ob_assets::tools::map::only() {
            ob_map::tools::map::store::read_file(&o.path(&ob_map::tools::map::store::maps_dir()))
                .map_err(|e| format!("the mod: {e:#}"))?;
        }
        ob_assets::tools::map::reload_active();
        // Cars, parts, presets and engine tables go in first: a car the run is started over with (below) is then
        // made from the new values as well.
        let values = game.apply_records_live(records)?;
        match (known.as_ref(), current_mod()) {
            (Some(old), Some((folder, new))) => match game.apply_map_live(old, &new, &folder, test.race.as_deref()) {
                Ok(what) => {
                    *known = Some(new);
                    *done = if values && what == "nothing changed in the world" { "applied live" } else { what }.to_string();
                    return Ok(false);
                }
                Err(e) => why = Some(e),
            },
            _ => why = Some("no mod known to the run".into()),
        }
    }
    if c.op == Op::Apply && why.is_none() {
        why = match (&c.focus, &c.aim) {
            (Some(_), _) => Some("the car or clock changed".to_string()),
            (None, Some(_)) => Some("a new start was asked".to_string()),
            _ => None,
        };
    }
    let mut t = test.clone();
    if let Some(f) = &c.focus {
        if !f.valid() {
            return Err("the car or clock is not one the game takes".into());
        }
        (t.car, t.clock) = (f.car.clone(), f.clock);
    }
    match &c.aim {
        Some(Aim::Race(id)) => {
            if !ob_map::tools::map::format::valid_id(id) {
                return Err(format!("`{id}` is not a race id"));
            }
            (t.race, t.at) = (Some(id.clone()), None);
        }
        Some(Aim::At(x, y, z, h)) => {
            let ok = |v: f32| v.is_finite() && v.abs() <= ob_map::tools::map::format::MAX_COORD;
            if !(ok(*x) && ok(*y) && ok(*z) && h.is_finite()) {
                return Err("the spot is out of range".into());
            }
            (t.race, t.at) = (None, Some((Vec3::new(*x, *y, *z), *h)));
        }
        None if c.op == Op::Apply && t.race.is_none() => {
            if let Some((at, heading)) = game.here() {
                t.at = Some((at, heading.to_degrees()));
            }
        }
        None => {}
    }
    if c.op == Op::Apply {
        // A file that cannot be read would load as no mod at all: refused.
        if let Some(o) = ob_assets::tools::map::only() {
            ob_map::tools::map::store::read_file(&o.path(&ob_map::tools::map::store::maps_dir()))
                .map_err(|e| format!("the mod: {e:#}"))?;
        }
        ob_assets::tools::map::reload_active();
    }
    // A recording ends where the run is started over (its file stays as far as it got).
    game.end_recording("restart");
    game.ghost_restart();
    game.restart_map_test(&t).map_err(|e| format!("{e:#}"))?;
    game.start_telemetry(&t).map_err(|e| format!("{e:#}"))?;
    *test = t;
    *known = current_mod().map(|m| m.1);
    *done = why.map_or_else(|| "reloaded".to_string(), |w| format!("reloaded: {w}"));
    Ok(true)
}
