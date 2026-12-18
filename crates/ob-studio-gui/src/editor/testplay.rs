//! Test race and Drive here: the editor writes the mod as it is (saved or
//! not) to its run copy (`.editor/run/map.obmap`; `map.obmap` is only
//! written by Save), starts the game beside itself with only that copy
//! (`game --map-file <run copy> --map-race <id>` or `--map-at
//! x,y,z,heading`, `--map-result <file>`, and `--looks-live
//! <mod>/textures`: the mod's painted textures, shown and reloaded live in
//! that run, docs/modding/studio-looks.md), keeps editing while it runs,
//! and reads the run's result line when the game has ended. A race that
//! finished is marked tested by its content (`validate::Tested`,
//! `.editor/tested.txt`, never exported), so the mark holds after the same
//! race is saved and goes when it changes. One test at a time.
//!
//! The game stays open and is linked (`--studio-link <mod>/.editor/link`,
//! `tools::map::link`: two small files in the player's own data folder, no
//! network): edits to the mod (props, race points) go to the run copy and
//! the game starts the run over with them between two frames; Test race and
//! Drive here while it runs send the new aim; Restart race starts over. The
//! status bar says whether the game is connected. Moved or added props reach
//! the game by a reload of the region's world (the loading screen, a few
//! seconds: the placements are set up when the world is built, and a prop
//! moved in place is not yet taken by every part of the game), and the
//! status bar says so while it reloads. The game is probed every few
//! seconds (a command it must answer), at most `link::MAX_RUNS` runs are
//! open at once over every window, and the run starts with the focus
//! (`EditorState::run_focus`: car and world clock).

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use glam::Vec3;

use super::state::{EditorState, Level};
use crate::studio::words;
use ob_map::tools::map::link;
use ob_map::tools::map::link::{Aim, Op};
use ob_map::tools::map::format::{CustomRace, MapMod};
use ob_map::tools::map::store;

/// The result file's name in the mod's `.editor/` folder.
pub const RESULT_FILE: &str = ob_map::tools::map::store::TEST_RESULT;

/// What the game is asked to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Race the custom race with this id, from its grid.
    Race(String),
    /// Free roam from this spot (heading in degrees around +z from +x).
    At(Vec3, f32),
}

/// The game's executable beside the editor's (`game`, `game.exe`);
/// `OB_GAME_EXE` names another (tests).
pub fn game_exe() -> PathBuf {
    ob_core::platform::dirs::game_exe()
}

fn exe_id() -> egui::Id {
    egui::Id::unique("editor.testplay.exe")
}

/// The game this window starts: [`game_exe`], or the stand-in a test named ([`use_game`]).
fn exe(ctx: &egui::Context) -> PathBuf {
    ctx.data(|d| d.get_temp::<PathBuf>(exe_id())).unwrap_or_else(game_exe)
}

/// Start `exe` instead of the game in this window (tests: a stand-in that writes its arguments and a result).
#[cfg(test)]
pub(crate) fn use_game(ctx: &egui::Context, exe: PathBuf) {
    ctx.data_mut(|d| d.insert_temp(exe_id(), exe));
}

/// The game's command line for a test run of the mod file `file`, with the
/// mod's texture folder `looks` (`<mod>/textures`; watched in that run, so a
/// texture painted while it runs shows too).
pub fn args(file: &Path, target: &Target, result: &Path, looks: &Path, link: &Path, focus: &link::Focus) -> Vec<String> {
    run_args(file, target, result, looks, link, focus, None, None, None)
}

/// [`args`] for a run that is kept (Drive to record): the game also writes its run file to `record`, with the
/// drive channels and the state hash of every tick (`--record`, `--run-channels`, docs/modding/studio.md, "Runs");
/// and for a run raced against, `ghost` is the run file the game shows as a see-through car (`--ghost`);
/// `telemetry` is a local address the game sends each tick's channels to (`--telemetry`).
pub fn run_args(
    file: &Path,
    target: &Target,
    result: &Path,
    looks: &Path,
    link: &Path,
    focus: &link::Focus,
    record: Option<&Path>,
    ghost: Option<&Path>,
    telemetry: Option<std::net::SocketAddr>,
) -> Vec<String> {
    let mut a = vec!["--map-file".to_string(), file.display().to_string()];
    match target {
        Target::Race(id) => a.extend(["--map-race".to_string(), id.clone()]),
        Target::At(p, h) => a.extend(["--map-at".to_string(), format!("{},{},{},{}", p.x, p.y, p.z, h)]),
    }
    a.extend(["--map-result".to_string(), result.display().to_string()]);
    a.extend(["--looks-live".to_string(), looks.display().to_string()]);
    a.extend(["--studio-link".to_string(), link.display().to_string()]);
    a.extend(focus.args());
    if let Some(r) = record {
        a.extend(["--record".to_string(), r.display().to_string(), "--run-channels".to_string(), "drive,hash,inputs,ai".to_string()]);
    }
    if let Some(g) = ghost {
        a.extend(["--ghost".to_string(), g.display().to_string()]);
    }
    if let Some(t) = telemetry {
        a.extend(["--telemetry".to_string(), t.to_string()]);
    }
    a
}

/// Take over here's part of the game's command line: the run replayed up to `tick`, the player from there.
pub fn replay_args(run: &Path, tick: u64) -> Vec<String> {
    vec!["--replay".to_string(), run.display().to_string(), "--take-over".to_string(), tick.to_string()]
}

/// A test run's result as the game wrote it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// The race was finished (its results shown).
    pub finished: bool,
    pub place: Option<usize>,
    pub of: Option<usize>,
    /// Seconds.
    pub time: Option<f32>,
    pub laps: Option<u32>,
    /// A free-roam run ended normally.
    pub drove: bool,
}

impl Outcome {
    /// `finished=yes place=1 of=4 time=83.412 laps=2` (any order; unknown
    /// keys ignored, so a newer game's line still reads).
    pub fn parse(line: &str) -> Outcome {
        let mut o = Outcome::default();
        for (k, v) in line.split_whitespace().filter_map(|w| w.split_once('=')) {
            match k {
                "finished" => o.finished = v == "yes",
                "drove" => o.drove = v == "yes",
                "place" => o.place = v.parse().ok(),
                "of" => o.of = v.parse().ok(),
                "time" => o.time = v.parse().ok(),
                "laps" => o.laps = v.parse().ok(),
                _ => {}
            }
        }
        o
    }

    /// The status bar's words.
    pub fn words(&self, label: &str) -> String {
        match (self.finished, self.place, self.of, self.time) {
            (true, Some(p), Some(n), Some(t)) => {
                format!("Tested {label}: finished {p} of {n} in {}:{:06.3}", (t / 60.0) as u32, t % 60.0)
            }
            (true, ..) => format!("Tested {label}: finished"),
            _ if self.drove => format!("Back from driving ({label})"),
            _ => format!("Test of {label} left before the finish"),
        }
    }
}

/// How often the mod's value files are looked at while a test runs.
const VALUES_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

/// One file of the mod that holds car, part, preset or engine table values, or is one of its menu files: its name, size
/// and modification time.
type ValueFile = (String, u64, Option<std::time::SystemTime>);

/// The mod's `records/*.toml`, `tables/*.toml` and menu files (packages, fonts, the HUD layout) as they are on disk.
/// `editor_dir` is the mod's `.editor` folder.
/// The game reads the files itself when told; this only says whether it must be told.
fn values_signature(editor_dir: &Path) -> Vec<ValueFile> {
    let Some(root) = editor_dir.parent() else { return Vec::new() };
    let mut out = Vec::new();
    let mut subs: Vec<String> = ["records", "tables", "frontend/ui", "frontend/ui/packages", "frontend/ui/fonts"].map(String::from).to_vec();
    let languages = std::fs::read_dir(root.join("text")).into_iter().flatten().flatten();
    subs.extend(languages.map(|e| format!("text/{}/fonts", e.file_name().to_string_lossy())));
    let regions = std::fs::read_dir(root.join("world")).into_iter().flatten().flatten();
    subs.extend(regions.map(|e| format!("world/{}", e.file_name().to_string_lossy())));
    for sub in subs {
        let Ok(rd) = std::fs::read_dir(root.join(&sub)) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let read = name.ends_with(".toml") || (sub.ends_with("/fonts") && name.ends_with(".bin"));
            if let (true, Ok(m)) = (read, e.metadata()) {
                out.push((format!("{sub}/{name}"), m.len(), m.modified().ok()));
            }
        }
    }
    out.sort();
    out
}

/// A test run in progress.
#[derive(Debug)]
pub struct TestPlay {
    child: Child,
    target: Target,
    /// What the status bar calls it ("Casino sprint").
    pub label: String,
    result: PathBuf,
    /// The race as it was for this test (to mark it tested).
    race: Option<CustomRace>,
    /// The mod's `.editor/` folder (the tested marks).
    dir: PathBuf,
    /// The link folder (`--studio-link`).
    link: PathBuf,
    /// The run this test keeps (Drive to record): its name in the Runs list.
    recording: Option<String>,
    /// The last command number sent.
    seq: u64,
    /// The mod as the game was last given it.
    sent: MapMod,
    /// The mod's car, part, preset, engine table and menu files as the game was last given them ([`values_signature`]).
    values_sent: Vec<ValueFile>,
    /// The same as last looked at, and when (the files are looked at a few times a second, not every frame).
    values_seen: std::cell::RefCell<Option<(std::time::Instant, Vec<ValueFile>)>>,
    /// What the game said last (None: nothing yet).
    game: Option<link::GameState>,
    /// This run's place among the few ([`link::Slot`]).
    slot: link::Slot,
    /// The last command number that starts the run over (an apply or a
    /// restart); a probe's is not counted.
    work: u64,
    /// The last such command reloads the world (props changed).
    reloading: bool,
    /// The focus as the game was last given it.
    focus_sent: link::Focus,
    /// The probe sent and when (None: none waiting for its answer).
    probe: Option<(u64, std::time::Instant)>,
    /// When the next probe is due, and how often they go.
    probe_next: std::time::Instant,
    probe_every: std::time::Duration,
    /// The number of a "what did you load" question waiting for its answer.
    loaded: Option<u64>,
    /// When the game was started, and where its log files are (the crash notice reads the newest since the start).
    started: std::time::SystemTime,
    logs: PathBuf,
}

/// How long a probe may wait for its answer before the game counts as not
/// answering, and how often one is sent.
const PROBE_WAIT: std::time::Duration = std::time::Duration::from_secs(3);
const PROBE_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

/// The status bar's words for the link: whether the game is connected.
pub const GAME_CONNECTED: &str = "Game connected";
pub const GAME_NOT_CONNECTED: &str = "Game not connected";
pub const GAME_APPLYING: &str = "Game applying changes";
pub const GAME_RELOADING: &str = "Game reloading the world";
pub const GAME_NO_ANSWER: &str = "Game not answering";

/// How a test run ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Ended {
    /// The game wrote its result.
    Done(Outcome),
    /// The game ended without one (it failed to start the race, or
    /// crashed): its exit status.
    Failed(String),
    /// The game stopped with an error (a panic or a native crash: its exit status was not success): the notice with
    /// the message and the last log lines ([`super::crash_note`]).
    Crashed(super::crash_note::CrashNote),
}

/// Why a test cannot start (the status bar shows it).
pub fn blocked(s: &EditorState, target: &Target) -> Option<String> {
    if let Target::Race(id) = target {
        let Some(k) = s.session.map.races.iter().position(|r| &r.id == id) else {
            return Some(format!("No race {id} in this mod"));
        };
        if s.session.map.races[k].checkpoints.len() < 2 {
            return Some("A race needs 2 checkpoints or more".into());
        }
        if let Some(e) = s.session.issues.iter().find(|i| i.level == Level::Error && i.race.is_none_or(|r| r == k)) {
            return Some(format!("Cannot test: {}", e.text));
        }
    }
    None
}

impl TestPlay {
    /// Write the run copy (the game reads it at its first world load) and
    /// start the game with `exe`. The editor keeps its state, unsaved
    /// changes included; only the status changes.
    pub fn start(s: &mut EditorState, exe: &Path, target: Target) -> Result<TestPlay, String> {
        TestPlay::start_run(s, exe, target, false, None)
    }

    /// [`TestPlay::start`], with `record` the drive is kept as a run in the mod's runs folder
    /// (`.editor/runs/drive-<race>.obrun`, never over another run).
    pub fn start_run(s: &mut EditorState, exe: &Path, target: Target, record: bool, ghost: Option<&Path>) -> Result<TestPlay, String> {
        TestPlay::start_with(s, exe, target, record, ghost, None)
    }

    /// Take over here: the run `ask.path` replayed to its tick `ask.tick` by the game, the player driving from
    /// there (`--replay`, `--take-over`); the drive is recorded as a new run (`takeover-<run>`).
    pub fn start_take_over(s: &mut EditorState, exe: &Path, target: Target, ask: &TakeOverAsk) -> Result<TestPlay, String> {
        TestPlay::start_with(s, exe, target, true, None, Some(ask))
    }

    fn start_with(
        s: &mut EditorState,
        exe: &Path,
        target: Target,
        record: bool,
        ghost: Option<&Path>,
        take_over: Option<&TakeOverAsk>,
    ) -> Result<TestPlay, String> {
        if let Some(why) = blocked(s, &target) {
            return Err(why);
        }
        if !s.run_focus.valid() {
            return Err("The test car or clock is not one the game takes".into());
        }
        let slot = link::Slot::take(&s.maps)?;
        let file = write_run_copy(s)?;
        let dir = store::editor_dir(&s.maps, &s.session.folder);
        let result = dir.join(RESULT_FILE);
        let _ = std::fs::remove_file(&result);
        let link = link::dir(&s.maps, &s.session.folder);
        link::clear(&link);
        let race = match &target {
            Target::Race(id) => s.session.map.races.iter().find(|r| &r.id == id).cloned(),
            Target::At(..) => None,
        };
        let label = race.as_ref().map_or_else(|| "free roam".to_string(), |r| r.name.clone());
        let recording = if record {
            let base = match (&target, take_over) {
                (_, Some(t)) => format!("takeover-{}", t.name),
                (Target::Race(id), None) => format!("drive-{id}"),
                (Target::At(..), None) => "drive-free-roam".to_string(),
            };
            let dir = super::sim::library::dir(&s.maps, &s.session.folder);
            let name = super::sim::library::free_name(&dir, &base)?;
            Some((super::sim::library::path(&dir, &name), name))
        } else {
            None
        };
        let mut cmd = Command::new(exe);
        cmd.args(run_args(
            &file,
            &target,
            &result,
            &s.maps.join(&s.session.folder).join(store::TEXTURES),
            &link,
            &s.run_focus,
            recording.as_ref().map(|r| r.0.as_path()),
            ghost,
            s.run_telemetry,
        ))
        .args(take_over.map_or_else(Vec::new, |t| replay_args(&t.path, t.tick)))
        .args(link::mem_cap_args())
        .env("NFSU2_ROOT", &s.root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        ob_core::cache::pass_to_child(&mut cmd);
        // Profile test runs: the game writes its Chrome trace beside the run it keeps (the Performance view).
        if let (true, Some((_, name))) = (s.run_profile, recording.as_ref()) {
            cmd.env("NFSU2_TRACE", ob_studio::runs::library::trace_path(&super::sim::library::dir(&s.maps, &s.session.folder), name));
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("The game could not start ({}): {e}", exe.display()))?;
        let unsaved = match (s.session.dirty, s.left_out.len()) {
            (_, n) if n > 0 => format!(" (without {n} left-out prop{})", if n == 1 { "" } else { "s" }),
            (true, _) => " (testing unsaved changes)".to_string(),
            _ => String::new(),
        };
        s.status = match (&target, &recording) {
            (_, Some((_, n))) if take_over.is_some() => {
                format!("Taking over {} at tick {}, recorded as {n}…{unsaved}", take_over.map_or("", |t| t.name.as_str()), take_over.map_or(0, |t| t.tick))
            }
            (Target::Race(_), Some((_, n))) => format!("Recording {label} as {n}…{unsaved}"),
            (Target::At(..), Some((_, n))) => format!("Recording a drive from the camera's spot as {n}…{unsaved}"),
            (Target::Race(_), None) => format!("Testing {label}…{unsaved}"),
            (Target::At(..), None) => format!("Driving from the camera's spot…{unsaved}"),
        };
        let sent = s.session.map.clone();
        let values_sent = values_signature(&dir);
        Ok(TestPlay {
            child,
            target,
            label,
            result,
            race,
            dir,
            link,
            seq: 0,
            values_sent,
            values_seen: Default::default(),
            sent,
            game: None,
            slot,
            recording: recording.map(|r| r.1),
            work: 0,
            reloading: false,
            focus_sent: s.run_focus.clone(),
            probe: None,
            probe_next: std::time::Instant::now() + PROBE_EVERY,
            probe_every: PROBE_EVERY,
            loaded: None,
            started: std::time::SystemTime::now(),
            logs: ob_core::platform::dirs::logs(),
        })
    }

    /// The run's end once the game has ended (None while it runs).
    pub fn poll(&mut self) -> Option<Ended> {
        let status = match self.child.try_wait() {
            Ok(None) => return None,
            Ok(Some(st)) => st,
            Err(e) => return Some(Ended::Failed(e.to_string())),
        };
        // A game that stopped with an error says why; one that was closed leaves nothing to report. The process is
        // gone, so reading its log cannot wait on it.
        if !status.success() {
            return Some(Ended::Crashed(super::crash_note::collect(status.to_string(), &self.logs, self.started)));
        }
        Some(match std::fs::read_to_string(&self.result) {
            Ok(line) => Ended::Done(Outcome::parse(&line)),
            Err(_) => Ended::Failed(status.to_string()),
        })
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    /// The game's words now (read from its state file): connected, applying
    /// (a command it has not dealt with yet), or not connected (it has
    /// not said anything lately).
    pub fn link_words(&mut self) -> &'static str {
        self.slot.touch();
        self.game = link::read_state(&self.link).filter(|g| g.pid == self.child.id());
        if let (Some(g), Some((q, _))) = (&self.game, self.probe)
            && g.seq >= q
        {
            self.probe = None;
        }
        match &self.game {
            Some(g) if !g.alive(link::now_ms()) => GAME_NOT_CONNECTED,
            Some(g) if g.seq < self.work => {
                if self.reloading {
                    GAME_RELOADING
                } else {
                    GAME_APPLYING
                }
            }
            Some(_) if self.probe.is_some_and(|(_, at)| at.elapsed() > PROBE_WAIT) => GAME_NO_ANSWER,
            Some(_) => GAME_CONNECTED,
            None => GAME_NOT_CONNECTED,
        }
    }

    /// Send a probe when one is due: the game is there, has dealt with
    /// everything sent, and none waits for its answer. The command file
    /// holds one command, so a probe never goes over one the game has not
    /// read.
    pub fn probe_due(&mut self) -> Result<(), String> {
        let idle = self.game.as_ref().is_some_and(|g| g.seq >= self.seq && g.alive(link::now_ms()));
        if !idle || self.probe.is_some() || std::time::Instant::now() < self.probe_next {
            return Ok(());
        }
        self.seq += 1;
        self.probe = Some((self.seq, std::time::Instant::now()));
        self.probe_next = std::time::Instant::now() + self.probe_every;
        link::write_command(&self.link, &link::Command { seq: self.seq, op: Op::Probe, aim: None, focus: None })
            .map_err(|e| format!("The game was not probed: {e}"))
    }

    /// Whether the game has said it is there (a command may be sent).
    pub fn connected(&mut self) -> bool {
        self.link_words() != GAME_NOT_CONNECTED
    }

    /// Send the game a command: the mod as it is in the editor to the run
    /// copy first (for `Apply`), then the command.
    pub fn send(&mut self, s: &EditorState, op: Op, aim: Option<Aim>) -> Result<(), String> {
        if !s.run_focus.valid() {
            return Err("The test car or clock is not one the game takes".into());
        }
        let mut reloading = false;
        if op == Op::Apply {
            write_run_copy(s)?;
            // A reload still owed stays one (this command takes its place).
            let owed = self.reloading && self.game.as_ref().is_none_or(|g| g.seq < self.work);
            // Props, collision and the other races go into the running world; the run's own race, a new aim
            // and a new car or clock start the run over.
            if let Some(a) = &aim {
                self.target = match a {
                    Aim::Race(id) => Target::Race(id.clone()),
                    Aim::At(x, y, z, h) => Target::At(Vec3::new(*x, *y, *z), *h),
                };
            }
            let own = |m: &MapMod| match &self.target {
                Target::Race(id) => m.races.iter().find(|r| &r.id == id).cloned(),
                Target::At(..) => None,
            };
            reloading = owed || aim.is_some() || own(&s.session.map) != own(&self.sent) || self.focus_sent != s.run_focus;
            self.sent = s.session.map.clone();
            self.values_sent = values_signature(&self.dir);
            *self.values_seen.borrow_mut() = None;
        }
        let focus = (self.focus_sent != s.run_focus).then(|| s.run_focus.clone());
        self.seq += 1;
        link::write_command(&self.link, &link::Command { seq: self.seq, op, aim, focus: focus.clone() })
            .map_err(|e| format!("The game was not told: {e}"))?;
        // Written: what the game now owes (a probe over it is lost).
        (self.work, self.reloading, self.probe) = (self.seq, reloading, None);
        if focus.is_some() {
            self.focus_sent = s.run_focus.clone();
        }
        Ok(())
    }

    /// Ask the game what it loaded (the opt-in probe); its answer is read by [`TestPlay::take_loaded`].
    pub fn ask_loaded(&mut self) -> Result<(), String> {
        if !self.game.as_ref().is_some_and(|g| g.seq >= self.seq && g.alive(link::now_ms())) {
            return Err("The game is not ready; try again in a moment".into());
        }
        let _ = std::fs::remove_file(self.link.join(link::LOADED));
        self.seq += 1;
        self.loaded = Some(self.seq);
        link::write_command(&self.link, &link::Command { seq: self.seq, op: Op::Loaded, aim: None, focus: None })
            .map_err(|e| format!("The game was not asked: {e}"))
    }

    /// The game's answer to [`TestPlay::ask_loaded`], once it is there (once).
    pub fn take_loaded(&mut self) -> Option<link::Loaded> {
        let q = self.loaded?;
        let g = self.game.as_ref().filter(|g| g.seq >= q)?;
        self.loaded = None;
        if !g.ok {
            return None;
        }
        link::read_loaded(&self.link)
    }

    /// The mod changed since the game was last given it.
    pub fn changed(&self, s: &EditorState) -> bool {
        s.session.map != self.sent || s.run_focus != self.focus_sent || self.values_changed()
    }

    /// The mod's car, part, preset, engine table or menu files differ from what the game was given. They are looked at
    /// at most every `VALUES_EVERY`.
    fn values_changed(&self) -> bool {
        let mut seen = self.values_seen.borrow_mut();
        if seen.as_ref().is_none_or(|(at, _)| at.elapsed() >= VALUES_EVERY) {
            *seen = Some((std::time::Instant::now(), values_signature(&self.dir)));
        }
        seen.as_ref().is_some_and(|(_, v)| *v != self.values_sent)
    }

    /// What the game said it did with the last command (`applied live`,
    /// `reloaded: the races changed`).
    pub fn done(&self) -> Option<String> {
        self.game.as_ref().filter(|g| g.ok && g.seq == self.work && !g.note.is_empty()).map(|g| g.note.clone())
    }

    /// What the game said about the last command: its note when it could
    /// not do it.
    pub fn problem(&self) -> Option<String> {
        self.game.as_ref().filter(|g| !g.ok && g.seq == self.work).map(|g| g.note.clone())
    }
}

/// The mod as it is in the editor written to its run copy
/// (`store::run_file`) for the game; `map.obmap` and `dirty` stay as they
/// are. A mod without a name is given its folder's.
pub fn write_run_copy(s: &EditorState) -> Result<PathBuf, String> {
    let mut m = s.session.map.without(&s.left_out);
    if m.name.trim().is_empty() {
        m.name = s.session.folder.clone();
    }
    store::write_run_copy(&s.maps, &s.session.folder, &m).map_err(|e| format!("The run copy was not written: {e:#}"))
}

/// Look at a running test: when it ended, the status and (a finished
/// race) the tested mark. Some(marked) when it ended.
pub fn poll(s: &mut EditorState, test: &mut Option<TestPlay>) -> Option<bool> {
    poll_crash(s, test, &mut None)
}

/// [`poll`], the notice of a game that stopped with an error put in `crash` (the test window shows it).
pub fn poll_crash(s: &mut EditorState, test: &mut Option<TestPlay>, crash: &mut Option<super::crash_note::CrashNote>) -> Option<bool> {
    let t = test.as_mut()?;
    let end = t.poll()?;
    let mut marked = false;
    s.status = match &end {
        Ended::Done(o) => {
            if o.finished
                && let Some(r) = &t.race
            {
                match super::validate::mark_tested(&t.dir, r) {
                    Ok(()) => marked = true,
                    Err(e) => log::warn!("tested mark not kept: {e:#}"),
                }
            }
            o.words(&t.label)
        }
        Ended::Failed(how) => format!("The game ended without a result ({how}); see its log"),
        Ended::Crashed(note) => {
            let line = note.status();
            *crash = Some(note.clone());
            line
        }
    };
    if let Some(name) = &t.recording {
        s.status = format!("{} · kept as the run {name} (Runs)", s.status);
    }
    *test = None;
    s.left_out.clear();
    // The unsaved layer goes with the last run that reads it.
    link::drop_layer_when_idle(&s.maps, &s.session.folder);
    Some(marked)
}

/// The window's part: Test race (F5) and Drive here (Shift+F5) from the
/// menu's commands, the running test polled each frame (a hook of
/// `app::Panels`, no visible place of its own: it speaks in the status bar).
#[derive(Default)]
pub struct TestPanel {
    pub test: Option<TestPlay>,
    /// The race tools, told to read the tested marks again after a test
    /// marked one.
    pub races: Option<std::rc::Rc<std::cell::RefCell<super::races::Races>>>,
    /// The last problem the game reported, so the status says it once.
    pub told: Option<String>,
    /// The last thing the game said it did (command number, words), so the status says it once.
    pub told_done: Option<(u64, String)>,
    /// The notice of the last test game that stopped with an error (cleared when a new test starts or it is closed).
    pub crash: Option<super::crash_note::CrashNote>,
    /// A support file being saved for the notice.
    pub support: Option<super::crash_note::SupportJob>,
}

/// How often a running test is looked at while the window is idle.
const POLL_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

fn started_id() -> egui::Id {
    egui::Id::unique("editor.testplay.started")
}

/// How many test runs this window started (Studio's tutorial ticks its Drive it step on it).
pub fn started(ctx: &egui::Context) -> u64 {
    ctx.data(|d| d.get_temp::<u64>(started_id()).unwrap_or(0))
}

/// Count one more started test run.
pub fn count_start(ctx: &egui::Context) {
    ctx.data_mut(|d| *d.get_temp_mut_or_default::<u64>(started_id()) += 1);
}

fn strip_id() -> egui::Id {
    egui::Id::unique("editor.testplay.strip")
}

/// The game-window strip's words while a test runs (the shell draws it
/// over the view; `modes::strip`).
pub fn strip(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp::<String>(strip_id()))
}

impl super::state::Panel for TestPanel {
    fn ui(&mut self, s: &mut EditorState, ui: &mut egui::Ui) {
        self.run(s, ui);
        self.notice(s, ui.ctx());
        let words = self.test.as_ref().map(|t| super::modes::strip(t.race.as_ref().map(|r| r.name.as_str())));
        set_strip(ui.ctx(), words);
    }
}

/// Set (Some) or clear the game-window strip's words: a test runs (Studio's status bar and Jobs tab show it too).
pub fn set_strip(ctx: &egui::Context, words: Option<String>) {
    ctx.data_mut(|d| match words {
        Some(w) => {
            d.insert_temp(strip_id(), w);
        }
        None => {
            d.remove::<String>(strip_id());
        }
    });
}

impl TestPanel {
    /// The notice's two buttons (and their menu commands): the game's log opened, a support file saved.
    fn crash_commands(&mut self, s: &mut EditorState, ctx: &egui::Context) {
        use super::menu::{Command, take};
        use crate::studio::words;
        let (open, save) = (take(ctx, Command::OpenGameLog), take(ctx, Command::SaveSupportFile));
        if open {
            s.status = match self.crash.as_ref().and_then(|c| c.log.as_deref()) {
                Some(p) => match super::crash_note::open_path(p) {
                    Ok(()) => s.status.clone(),
                    Err(e) => words::log_not_opened(&e),
                },
                None => words::NO_LOG_FILE.into(),
            };
        }
        if save && self.support.is_none() {
            let out = store::editor_dir(&s.maps, &s.session.folder);
            self.support = Some(super::crash_note::SupportJob::start(&game_exe(), &s.root, &out, super::crash_note::SUPPORT_TIMEOUT));
            s.status = words::SAVING_SUPPORT_FILE.into();
        }
        if let Some(r) = self.support.as_ref().and_then(|j| j.poll()) {
            self.support = None;
            s.status = match r {
                Ok(p) => words::support_file_saved(&p.display().to_string()),
                Err(e) => words::support_file_failed(&e),
            };
        }
        if self.support.is_some() {
            ctx.request_repaint_after(POLL_EVERY);
        }
    }

    /// The notice of a game that stopped with an error: the message, the last log lines, Open log, Save support file.
    fn notice(&mut self, _s: &mut EditorState, ctx: &egui::Context) {
        use crate::studio::words;
        let Some(c) = self.crash.clone() else { return };
        let mut close = true;
        egui::Window::new(words::GAME_STOPPED).id(egui::Id::new("editor.testplay.crash")).open(&mut close).collapsible(false).default_width(560.0).show(ctx, |ui| {
            let (msg, col) = if c.message.is_empty() { (words::game_ended_with(&c.exit), super::theme::warn()) } else { (c.message.clone(), super::theme::error()) };
            ui.colored_label(col, egui::RichText::new(msg).size(14.0));
            if !c.message.is_empty() {
                ui.colored_label(super::theme::dim(), egui::RichText::new(words::game_ended_with(&c.exit)).size(12.0));
            }
            ui.add_space(6.0);
            ui.label(egui::RichText::new(if c.lines.is_empty() { words::GAME_NO_LOG_LINES } else { words::GAME_LAST_LOG_LINES }).size(12.0));
            if !c.lines.is_empty() {
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for l in &c.lines {
                        ui.add(egui::Label::new(egui::RichText::new(l).monospace().size(11.0)).wrap());
                    }
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(c.log.is_some(), egui::Button::new(words::OPEN_LOG)).clicked() {
                    super::menu::post(ctx, super::menu::Command::OpenGameLog);
                }
                if ui.add_enabled(self.support.is_none(), egui::Button::new(words::SAVE_SUPPORT_FILE)).clicked() {
                    super::menu::post(ctx, super::menu::Command::SaveSupportFile);
                }
            });
        });
        if !close {
            self.crash = None;
        }
    }

    fn run(&mut self, s: &mut EditorState, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let race = super::menu::take(&ctx, super::menu::Command::TestRace);
        let again = super::menu::take(&ctx, super::menu::Command::TestAgain);
        let drive = super::menu::take(&ctx, super::menu::Command::DriveHere);
        if let Some(marked) = poll_crash(s, &mut self.test, &mut self.crash) {
            if marked && let Some(r) = &self.races {
                r.borrow_mut().reload_tested();
            }
            ctx.request_repaint();
        }
        self.crash_commands(s, &ctx);
        let ask_loaded = super::menu::take(&ctx, super::menu::Command::WhatLoaded);
        let without = super::menu::take(&ctx, super::menu::Command::TestWithout);
        let mut race = race;
        // Test without selected props is for this one run: it never becomes the target F5 repeats.
        let mut keeps_target = true;
        if without {
            let keys: Vec<_> = s.selection.iter().filter_map(|&i| s.session.key_of(i)).collect();
            let named = s.session.map.without(&keys).props.len() < s.session.map.props.len();
            if self.test.is_some() {
                s.status = "A test is open: close its game window, then Test without selected props starts a new one".into();
            } else if !named {
                s.status = "Nothing to leave out: the selected props are not changed by this mod".into();
            } else {
                s.left_out = keys;
                race = true;
                keeps_target = false;
            }
        }
        let restart = super::menu::take(&ctx, super::menu::Command::RestartTest);
        let record = super::menu::take(&ctx, super::menu::Command::RecordDrive);
        let ghost = take_ghost(&ctx);
        let take_over = take_take_over(&ctx);
        if let Some(ask) = take_check(&ctx) {
            s.status = match start_check(&ctx, s, &ask) {
                Ok(()) => format!("Replay check of {} started (30, 60, 120 and 200 fps)", ask.name),
                Err(e) => e,
            };
        }
        s.run_telemetry = super::run_race::telemetry(&ctx);
        s.run_profile = super::run_race::profile(&ctx);
        if let Some(ask) = super::run_race::take(&ctx) {
            super::run_race::make(s, &ask);
        }
        if take_over.is_some() && self.test.is_some() {
            s.status = "A test is open: close its game window, then Take over here starts a new one".into();
            return;
        }
        if let Some(ask) = &take_over {
            let target = match (&ask.race, ask.at) {
                (Some(id), _) if s.session.map.races.iter().any(|r| &r.id == id) => Some(Target::Race(id.clone())),
                (Some(id), _) => {
                    s.status = format!("The run is of the race {id}, which this mod does not have");
                    None
                }
                (None, Some((p, h))) => Some(Target::At(p, h)),
                (None, None) => {
                    s.status = "The run does not say where it started".into();
                    None
                }
            };
            if let Some(t) = target {
                match TestPlay::start_take_over(s, &exe(&ctx), t, ask) {
                    Ok(t) => {
                        self.test = Some(t);
                        count_start(&ctx);
                    }
                    Err(e) => s.status = e,
                }
                ctx.request_repaint_after(POLL_EVERY);
            }
            return;
        }
        if ghost.is_some() && self.test.is_some() {
            s.status = "A test is open: close its game window, then Race against a run starts a new one".into();
            return;
        }
        if record && self.test.is_some() {
            // The game writes its run from its start: the open test stays as it is.
            s.status = "A test is open: close its game window, then Drive to record starts a new one".into();
            return;
        }
        // What is asked to test: the selected race (Test race), the spot (Drive here), or the target that stays (F5:
        // with none chosen yet, the selected race). Choosing replaces the target.
        let selected = |s: &EditorState| s.race.and_then(|k| s.session.map.races.get(k)).map(|r| Target::Race(r.id.clone()));
        let chosen: Option<Target> = if race {
            selected(s)
        } else if drive {
            Some(drive_spot(s))
        } else if again {
            s.test_target.clone().or_else(|| selected(s))
        } else {
            None
        };
        if let Some(t) = chosen.clone().filter(|_| keeps_target && ghost.is_none()) {
            super::target::choose(s, t);
        }
        if (race || drive || again) && chosen.is_none() && !record {
            s.status = if again && !race { words::t(words::NOTHING_TO_TEST_YET).into() } else { "Choose a race to test (Races)".into() };
        }
        if let Some(t) = self.test.as_mut() {
            let (words, quiet, done) = (t.link_words(), t.problem(), t.done());
            if ask_loaded && let Err(e) = t.ask_loaded() {
                s.status = e;
            }
            if let Some(l) = t.take_loaded() {
                s.status = l.words();
            }
            if let Err(e) = t.probe_due() {
                s.status = e;
            }
            set_link(&ctx, Some(words.to_string()));
            let aim = chosen.as_ref().map(|t| match t {
                Target::At(p, h) => Aim::At(p.x, p.y, p.z, *h),
                Target::Race(id) => Aim::Race(id.clone()),
            });
            let ask = aim.is_some() || restart;
            if ask && !t.connected() {
                s.status = "The game is not connected yet; try again in a moment".into();
            } else if ask {
                if let Some(why) = aim.as_ref().and_then(|a| match a {
                    Aim::Race(id) => blocked(s, &Target::Race(id.clone())),
                    Aim::At(..) => None,
                }) {
                    s.status = why;
                } else {
                    let op = if t.changed(s) || aim.is_some() { Op::Apply } else { Op::Restart };
                    s.status = match t.send(s, op, aim) {
                        Ok(()) => if restart { "Race started over".into() } else { "Test updated in the open game".into() },
                        Err(e) => e,
                    };
                }
            } else if t.changed(s) && t.connected() && blocked_now(s, t).is_none() {
                // An edit (a prop moved, a point added): the game takes the new mod.
                if let Err(e) = t.send(s, Op::Apply, None) {
                    s.status = e;
                }
            }
            if let Some(p) = quiet.filter(|p| self.told.as_ref() != Some(p)) {
                s.status = format!("The game kept the old run: {p}");
                self.told = Some(p);
            }
            if let Some(d) = done.filter(|d| self.told_done.as_ref() != Some(&(t.work, d.clone()))) {
                s.status = format!("Game: {d}");
                self.told_done = Some((t.work, d));
            }
            ctx.request_repaint_after(POLL_EVERY);
            return;
        }
        set_link(&ctx, None);
        self.told = None;
        self.told_done = None;
        if restart {
            s.status = "No test is running (F5 starts one)".into();
        }
        if ask_loaded {
            s.status = "No test is running (F5 starts one)".into();
        }
        let target = if let Some(g) = &ghost {
            // The race the run was made on, from its start; a free-roam run from the spot Drive here takes.
            match &g.race {
                Some(id) if s.session.map.races.iter().any(|r| &r.id == id) => Some(Target::Race(id.clone())),
                Some(id) => {
                    s.status = format!("The run is of the race {id}, which this mod does not have");
                    None
                }
                None => Some(drive_spot(s)),
            }
        } else if let Some(t) = chosen {
            Some(t)
        } else if record {
            Some(selected(s).unwrap_or_else(|| drive_spot(s)))
        } else {
            None
        };
        if let Some(t) = target {
            match TestPlay::start_run(s, &exe(&ctx), t, record, ghost.as_ref().map(|g| g.path.as_path())) {
                Ok(t) => {
                    self.test = Some(t);
                    self.crash = None;
                    count_start(&ctx);
                }
                Err(e) => s.status = e,
            }
            ctx.request_repaint_after(POLL_EVERY);
        }
        if self.test.is_none() {
            s.left_out.clear();
        }
    }
}

/// Whether an edit must wait: a race of the test with a blocking issue.
fn blocked_now(s: &EditorState, t: &TestPlay) -> Option<String> {
    blocked(s, t.target())
}

/// A run to race against: Runs' "Race it" asks, the test panel starts the game with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GhostAsk {
    /// The run file.
    pub path: PathBuf,
    /// The custom race it is of (None: free roam).
    pub race: Option<String>,
}

/// Take over here: Runs asks, the test panel starts the game replaying the run up to the tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TakeOverAsk {
    /// The run file and its name.
    pub path: PathBuf,
    pub name: String,
    /// The tick the player takes over at.
    pub tick: u64,
    /// The custom race it is of (None: free roam from `at`).
    pub race: Option<String>,
    pub at: Option<(Vec3, f32)>,
}

/// A replay check Runs asks for: the test panel writes the run copy and checks the run on a thread
/// (`ob_studio::runs::replay::check`), its verdict kept with the run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckAsk {
    pub dir: PathBuf,
    pub name: String,
}

/// The replay check under way: the run and the rate being replayed (0: starting), shared with its thread.
pub type Checking = std::sync::Arc<std::sync::Mutex<Option<(String, u32)>>>;

fn take_over_id() -> egui::Id {
    egui::Id::unique("editor.testplay.take_over")
}

fn check_id() -> egui::Id {
    egui::Id::unique("editor.testplay.check")
}

fn checking_id() -> egui::Id {
    egui::Id::unique("editor.testplay.checking")
}

/// Ask for Take over here (taken by the open editor's next frame).
pub fn ask_take_over(ctx: &egui::Context, ask: TakeOverAsk) {
    ctx.data_mut(|d| d.insert_temp(take_over_id(), ask));
    ctx.request_repaint();
}

pub(crate) fn take_take_over(ctx: &egui::Context) -> Option<TakeOverAsk> {
    ctx.data_mut(|d| d.remove_temp::<TakeOverAsk>(take_over_id()))
}

/// Ask for a replay check of a run.
pub fn ask_check(ctx: &egui::Context, ask: CheckAsk) {
    ctx.data_mut(|d| d.insert_temp(check_id(), ask));
    ctx.request_repaint();
}

pub(crate) fn take_check(ctx: &egui::Context) -> Option<CheckAsk> {
    ctx.data_mut(|d| d.remove_temp::<CheckAsk>(check_id()))
}

/// The replay check under way (the run, the rate), if any.
pub fn checking(ctx: &egui::Context) -> Option<(String, u32)> {
    let c: Option<Checking> = ctx.data(|d| d.get_temp(checking_id()));
    c.and_then(|c| c.lock().ok().and_then(|g| g.clone()))
}

/// Start the replay check `ask` on a thread: the run copy written now, the verdict kept with the run when done.
pub(crate) fn start_check(ctx: &egui::Context, s: &EditorState, ask: &CheckAsk) -> Result<(), String> {
    if checking(ctx).is_some() {
        return Err("A replay check is running; wait for it to end".into());
    }
    let file = write_run_copy(s)?;
    let flag: Checking = std::sync::Arc::new(std::sync::Mutex::new(Some((ask.name.clone(), 0))));
    ctx.data_mut(|d| d.insert_temp(checking_id(), flag.clone()));
    let (exe, root, ask, ctx2) = (exe(ctx), s.root.clone(), ask.clone(), ctx.clone());
    std::thread::Builder::new()
        .name("replay check".into())
        .spawn(move || {
            use ob_studio::runs::{library, replay};
            let run = library::path(&ask.dir, &ask.name);
            let work = ask.dir.join(format!(".replay-check-{}", std::process::id()));
            let v = replay::check(&exe, &root, &file, &run, &work, |fps| {
                if let Ok(mut g) = flag.lock() {
                    *g = Some((ask.name.clone(), fps));
                }
                ctx2.request_repaint();
            });
            let _ = std::fs::remove_dir(&work);
            let bytes = std::fs::metadata(&run).map_or(0, |m| m.len());
            let mut notes = replay::Notes::read(&ask.dir, &ask.name);
            notes.check = Some((v, bytes));
            if let Err(e) = notes.write(&ask.dir, &ask.name) {
                log::warn!("replay check: not kept: {e}");
            }
            if let Ok(mut g) = flag.lock() {
                *g = None;
            }
            ctx2.request_repaint();
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn ghost_id() -> egui::Id {
    egui::Id::unique("editor.testplay.ghost")
}

/// Ask for a test race against `ask` (taken by the open editor's next frame).
pub fn ask_ghost(ctx: &egui::Context, ask: GhostAsk) {
    ctx.data_mut(|d| d.insert_temp(ghost_id(), ask));
    ctx.request_repaint();
}

pub(crate) fn take_ghost(ctx: &egui::Context) -> Option<GhostAsk> {
    ctx.data_mut(|d| d.remove_temp::<GhostAsk>(ghost_id()))
}

fn link_id() -> egui::Id {
    egui::Id::unique("editor.testplay.link")
}

/// The status bar's words for the game link while a test runs (None: no test).
pub fn link_words(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp::<String>(link_id()))
}

fn set_link(ctx: &egui::Context, words: Option<String>) {
    ctx.data_mut(|d| match words {
        Some(w) => {
            d.insert_temp(link_id(), w);
        }
        None => {
            d.remove::<String>(link_id());
        }
    });
}

/// Drive here's spot: the ground the camera looks at (within 300 m), else
/// the ground under the camera, else the camera's own place; facing the
/// camera's way.
pub fn drive_spot(s: &EditorState) -> Target {
    let (eye, f) = (s.camera.position, s.camera.forward());
    let at = ob_assets::tools::map::edit::ray_ground(&s.session.world, eye, f, 300.0)
        .or_else(|| ob_assets::tools::map::edit::ray_ground(&s.session.world, eye, -Vec3::Z, 1500.0))
        .unwrap_or(eye);
    let heading = if f.truncate().length() > 1e-3 { f.y.atan2(f.x).to_degrees() } else { 0.0 };
    Target::At(clear_of_added_props(s, at), heading)
}

/// How far from an added prop's box the car's centre stays (half the car's length and a margin), metres.
pub const SPAWN_CLEARANCE: f32 = 3.0;

/// `at` moved out of the way of the props this mod added: the car would start inside one otherwise. A spot clear of
/// them all stays where it is; the height of a moved one is the ground's.
pub fn clear_of_added_props(s: &EditorState, at: Vec3) -> Vec3 {
    let w = &s.session.world;
    let circles: Vec<(glam::Vec2, f32)> = (s.session.base.placements.len()..w.placements.len())
        .filter_map(|i| super::overlay::placement_box(w, i))
        .map(|(t, lo, hi)| {
            let c = t.transform_point3((lo + hi) * 0.5).truncate();
            let r = super::overlay::box_corners(t, lo, hi).iter().map(|p| p.truncate().distance(c)).fold(0.0, f32::max);
            (c, r)
        })
        .collect();
    let mut xy = at.truncate();
    let mut moved = false;
    for _ in 0..8 {
        let mut again = false;
        for &(c, r) in &circles {
            let d = xy - c;
            if d.length() < r + SPAWN_CLEARANCE {
                xy = c + d.normalize_or(glam::Vec2::X) * (r + SPAWN_CLEARANCE);
                again = true;
            }
        }
        moved |= again;
        if !again {
            break;
        }
    }
    if !moved {
        return at;
    }
    let z = ob_assets::tools::map::edit::ray_ground(w, xy.extend(at.z + 50.0), -Vec3::Z, 400.0).map_or(at.z, |g| g.z);
    xy.extend(z)
}

fn hover_id() -> egui::Id {
    egui::Id::unique("editor.drive_here.hover")
}

/// The Drive here button is under the pointer or focused this frame: the view shows where the car will start.
pub fn mark_drive_hover(ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(hover_id(), now));
    ctx.request_repaint_after(std::time::Duration::from_millis(300));
}

/// The spawn marker over the view while Drive here is hovered: the car's footprint at the spot, its nose along the
/// heading, in the 3D view and the top view alike.
#[derive(Default)]
pub struct SpawnMarker;

impl super::app::Overlay for SpawnMarker {
    fn overlay(&mut self, s: &mut EditorState, ctx: &egui::Context, painter: &egui::Painter, rect: egui::Rect) -> bool {
        let stamp = ctx.data(|d| d.get_temp::<f64>(hover_id()));
        if !stamp.is_some_and(|t| ctx.input(|i| i.time) - t < 0.25) {
            return false;
        }
        let Target::At(p, heading) = drive_spot(s) else { return false };
        let Some(proj) = super::collision::Proj::of(s, ctx, rect) else { return false };
        let a = heading.to_radians();
        let (fwd, side) = (glam::Vec2::new(a.cos(), a.sin()), glam::Vec2::new(-a.sin(), a.cos()));
        let (half_l, half_w) = (2.3, 0.95);
        let at = |f: f32, w: f32| proj.at(p + (fwd * f + side * w).extend(0.0) + Vec3::Z * 0.1);
        let pts: Vec<egui::Pos2> =
            [(half_l, half_w), (half_l, -half_w), (-half_l, -half_w), (-half_l, half_w)].iter().filter_map(|&(f, w)| at(f, w)).collect();
        if pts.len() == 4 {
            painter.add(egui::Shape::convex_polygon(
                pts,
                super::overlay::colour::SELECT.gamma_multiply(0.35),
                egui::Stroke::new(2.0, super::overlay::colour::SELECT),
            ));
        }
        if let (Some(tail), Some(nose)) = (at(0.0, 0.0), at(half_l + 2.5, 0.0)) {
            super::overlay::line2d(painter, tail, nose, super::overlay::colour::SELECT, 2.0);
            super::overlay::label2d(painter, nose + egui::vec2(8.0, -8.0), "Car starts here", super::overlay::colour::INK);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::state::Panel;
    use ob_map::tools::map::format::{MapMod, RaceKind};
    use super::super::validate::Tested;
    use glam::Vec2;

    #[test]
    fn the_test_focus_dialog_takes_a_car_and_a_clock_or_neither() {
        use super::super::app::parse_focus;
        assert_eq!(parse_focus("", " "), Ok(link::Focus::default()));
        assert_eq!(parse_focus(" 240SX ", "600"), Ok(link::Focus { car: Some("240SX".into()), clock: Some(600.0) }));
        assert!(parse_focus("../x", "").is_err(), "a car name that cannot sit in a command line");
        for bad in ["0", "9999", "abc", "nan"] {
            assert!(parse_focus("", bad).is_err(), "{bad}");
        }
    }

    /// #97: a linked test run is told of a saved menu file the way it is told of a saved record.
    #[test]
    fn a_saved_menu_package_font_or_layout_is_something_the_game_must_be_told() {
        let root = std::env::temp_dir().join(format!("ob-testplay-ui-{}", std::process::id()));
        let editor = root.join(".editor");
        std::fs::create_dir_all(&editor).unwrap();
        let mut last = values_signature(&editor);
        assert!(last.is_empty());
        for f in [
            "frontend/ui/packages/UI_Main.toml",
            "frontend/ui/fonts/a.toml",
            "text/german/fonts/a.bin",
            "frontend/ui/hud-layout.toml",
            "records/cars.toml",
            "world/L4RA/horizon.toml",
        ] {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "a").unwrap();
            let now = values_signature(&editor);
            assert_eq!(now.len(), last.len() + 1, "{f}");
            assert!(now.iter().any(|v| v.0 == f), "{f}");
            last = now;
        }
        std::fs::write(root.join("frontend/ui/packages/notes.txt"), "a").unwrap();
        assert_eq!(values_signature(&editor), last);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_started_run_has_a_memory_cap() {
        let a = link::mem_cap_args();
        assert_eq!(a, ["--map-mem-cap".to_string(), link::MEM_CAP_MB.to_string()]);
    }

    #[test]
    fn the_game_is_asked_for_the_race_or_the_spot() {
        let r = Path::new("/m/my-map/.editor/test-result.txt");
        let f = Path::new("/m/my-map/.editor/run/map.obmap");
        let l = Path::new("/m/my-map/textures");
        let k = Path::new("/m/my-map/.editor/link");
        assert_eq!(
            args(f, &Target::Race("dock".into()), r, l, k, &link::Focus::default()),
            [
                "--map-file",
                "/m/my-map/.editor/run/map.obmap",
                "--map-race",
                "dock",
                "--map-result",
                "/m/my-map/.editor/test-result.txt",
                "--looks-live",
                "/m/my-map/textures",
                "--studio-link",
                "/m/my-map/.editor/link"
            ]
        );
        let a = args(f, &Target::At(Vec3::new(-1.5, 2.0, 3.25), 90.0), r, l, k, &link::Focus::default());
        assert_eq!(a[2..4], ["--map-at".to_string(), "-1.5,2,3.25,90".to_string()]);
        let focus = link::Focus { car: Some("240SX".into()), clock: Some(600.0) };
        let a = args(f, &Target::At(Vec3::ZERO, 0.0), r, l, k, &focus);
        assert_eq!(a[a.len() - 4..], ["--map-car", "240SX", "--map-clock", "600"], "the focus is the game's flags");
    }

    #[test]
    fn drive_to_record_asks_the_game_for_its_run_file_with_the_channels() {
        let (r, f) = (Path::new("/m/m/.editor/test-result.txt"), Path::new("/m/m/.editor/run/map.obmap"));
        let (l, k) = (Path::new("/m/m/textures"), Path::new("/m/m/.editor/link"));
        let plain = args(f, &Target::Race("dock".into()), r, l, k, &link::Focus::default());
        assert!(!plain.iter().any(|a| a.starts_with("--record")), "a test that is not recorded has no flag");
        let rec = Path::new("/m/m/.editor/runs/drive-dock.obrun");
        let a = run_args(f, &Target::Race("dock".into()), r, l, k, &link::Focus::default(), Some(rec), None, None);
        assert_eq!(a[..plain.len()], plain[..], "the same test");
        assert_eq!(a[plain.len()..], ["--record", "/m/m/.editor/runs/drive-dock.obrun", "--run-channels", "drive,hash,inputs,ai"]);
    }

    #[test]
    fn telemetry_is_a_local_flag_only_when_asked_for() {
        let (r, f) = (Path::new("/m/m/.editor/test-result.txt"), Path::new("/m/m/.editor/run/map.obmap"));
        let (l, k) = (Path::new("/m/m/textures"), Path::new("/m/m/.editor/link"));
        let plain = args(f, &Target::Race("dock".into()), r, l, k, &link::Focus::default());
        assert!(!plain.iter().any(|a| a == "--telemetry"), "off unless asked");
        let to = "127.0.0.1:9000".parse().unwrap();
        let a = run_args(f, &Target::Race("dock".into()), r, l, k, &link::Focus::default(), None, None, Some(to));
        assert_eq!(a[..plain.len()], plain[..], "the same test");
        assert_eq!(a[plain.len()..], ["--telemetry", "127.0.0.1:9000"]);
    }

    #[test]
    fn race_against_a_run_asks_the_game_for_its_ghost_and_nothing_else() {
        let (r, f) = (Path::new("/m/m/.editor/test-result.txt"), Path::new("/m/m/.editor/run/map.obmap"));
        let (l, k) = (Path::new("/m/m/textures"), Path::new("/m/m/.editor/link"));
        let plain = args(f, &Target::Race("dock".into()), r, l, k, &link::Focus::default());
        assert!(!plain.iter().any(|a| a == "--ghost"), "no ghost unless asked");
        let run = Path::new("/m/m/.editor/runs/drive-dock.obrun");
        let a = run_args(f, &Target::Race("dock".into()), r, l, k, &link::Focus::default(), None, Some(run), None);
        assert_eq!(a[..plain.len()], plain[..], "the same test");
        assert_eq!(a[plain.len()..], ["--ghost", "/m/m/.editor/runs/drive-dock.obrun"]);
    }

    #[test]
    fn result_lines_read() {
        let o = Outcome::parse("finished=yes place=2 of=4 time=83.412 laps=2\n");
        assert_eq!(
            o,
            Outcome { finished: true, place: Some(2), of: Some(4), time: Some(83.412), laps: Some(2), drove: false }
        );
        assert_eq!(o.words("Dock sprint"), "Tested Dock sprint: finished 2 of 4 in 1:23.412");
        assert!(!Outcome::parse("finished=no laps=1").finished);
        assert!(Outcome::parse("drove=yes future=1").drove);
        assert_eq!(Outcome::parse(""), Outcome::default());
    }

    fn state(dir: &Path, map: MapMod) -> EditorState {
        EditorState::new(
            dir.to_path_buf(),
            "L4RA",
            dir.join("maps"),
            "my-map",
            map,
            ob_assets::world::World::default(),
            ob_core::draw::camera::Camera::new(Vec3::new(10.0, 20.0, 5.0), 0.0, 0.0),
        )
    }

    /// Drive here puts the car where the camera looks, but never inside a prop this mod added.
    #[test]
    fn the_spawn_point_stays_clear_of_added_props() {
        let mut s = super::super::props::tests::state();
        let Target::At(before, _) = drive_spot(&s) else { panic!("a spot") };
        assert!(before.truncate().distance(glam::Vec2::new(10.0, 0.0)) < 1.0, "the cone the camera looks at: {before}");
        // The original cone is not an added prop: the spot stays.
        assert_eq!(clear_of_added_props(&s, before), before);
        crate::editor::props::place_new(&mut s, "XC_CONE_01", Vec3::new(10.0, 0.0, 0.0), 0.0).unwrap();
        let Target::At(after, _) = drive_spot(&s) else { panic!("a spot") };
        assert!(after.truncate().distance(glam::Vec2::new(10.0, 0.0)) >= SPAWN_CLEARANCE - 1e-3, "{after}");
        assert!(after.z.abs() < 0.1, "on the ground: {after}");
        // A spot far from it stays.
        let far = Vec3::new(100.0, 100.0, 0.0);
        assert_eq!(clear_of_added_props(&s, far), far);
    }

    /// Over the Drive here button the view shows the car's footprint at the spot, in the 3D view and the top view.
    #[test]
    fn the_spawn_marker_shows_while_drive_here_is_hovered() {
        use super::super::app::Overlay;
        let mut s = super::super::props::tests::state();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 450.0));
        let count = |s: &mut EditorState, hover: bool| {
            let ctx = egui::Context::default();
            let mut m = SpawnMarker;
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| {
                if hover {
                    mark_drive_hover(ui.ctx());
                }
                m.overlay(s, ui.ctx(), ui.painter(), rect);
            });
            out.textures_delta.clear();
            out.shapes.len()
        };
        assert_eq!(count(&mut s, false), 0, "no marker without the hover");
        assert!(count(&mut s, true) >= 3, "the footprint, the nose and its words");
    }

    #[test]
    fn the_menu_commands_reach_the_test() {
        let dir = std::env::temp_dir().join(format!("ob-testpanel-{}", std::process::id()));
        let mut s = state(&dir, MapMod::default());
        let mut panel = TestPanel::default();
        let ctx = egui::Context::default();
        super::super::menu::post(&ctx, super::super::menu::Command::TestRace);
        let _ = crate::editor::run_headless(&ctx, egui::RawInput::default(), |ui| panel.ui(&mut s, ui));
        assert_eq!(s.status, "Choose a race to test (Races)");
        assert!(panel.test.is_none() && !dir.join("maps").exists(), "nothing saved or started");
        // Drive here with no ground: the camera's own place, facing its way.
        let Target::At(at, h) = drive_spot(&s) else { panic!("a spot") };
        assert_eq!(at, Vec3::new(10.0, 20.0, 5.0));
        let f = s.camera.forward();
        assert!((h - f.y.atan2(f.x).to_degrees()).abs() < 1e-3);
    }

    /// A stand-in game (a shell script) that writes its arguments beside
    /// itself and the result line, after `pause` seconds.
    #[cfg(unix)]
    fn stand_in(dir: &Path, pause: &str) -> PathBuf {
        let exe = dir.join("game");
        crate::testkit::write_script(
            &exe,
            &format!("#!/bin/sh\nsleep {pause}\nd=${{0%/*}}\nfor a in \"$@\"; do [ \"$prev\" = --map-result ] && r=$a; [ \"$prev\" = --record ] && w=$a; prev=$a; done\nprintf '%s\\n' \"$@\" >> \"$d/args\" || exit 3\n[ -n \"$w\" ] && printf 'OBSIM 1 schema=ob.run/1.1 mode=race seed=1 race=dock hash=1\\nEND quit\\n' > \"$w\"\necho 'finished=yes place=1 of=4 time=61.5 laps=1' > \"$r\" || exit 4\n"),
        );
        exe
    }

    /// A stand-in game that panics on purpose as the real one does (exit code 101): its log in `<dir>/logs` has the
    /// panic entry the game's hook writes.
    #[cfg(unix)]
    fn panicking_stand_in(dir: &Path) -> PathBuf {
        let exe = dir.join("game");
        crate::testkit::write_script(
            &exe,
            &format!("#!/bin/sh\nmkdir -p {l}\nprintf 'Overbright 0.8 log\\n    0.500 [WARN game] loading the region\\n    1.000 [PANIC main] at src/x.rs:7: link test: a panic on purpose\\nbacktrace:\\n   0: std::panicking\\n    1.001 [WARN events] the last events (a panic):\\nwindow focused\\n' > {l}/game-20261127-100000.log\nexit 101\n", l = dir.join("logs").display()),
        );
        exe
    }

    #[cfg(unix)]
    fn state_in(scratch: &crate::testkit::Scratch) -> EditorState {
        let dir = scratch.path().to_path_buf();
        let mut race = CustomRace::new("dock", 4001, RaceKind::Sprint);
        race.checkpoints = vec![Vec2::new(1.0, 2.0), Vec2::new(30.0, 2.0)];
        let maps = dir.join("maps");
        let map = MapMod { name: "Saved".into(), races: vec![race], ..Default::default() };
        store::save(&maps, "my-map", &map).unwrap();
        EditorState::new(dir, "L4RA", maps, "my-map", map, ob_assets::world::World::default(), ob_core::draw::camera::Camera::new(Vec3::ZERO, 0.0, 0.0))
    }

    /// A linked test game that panics: the test ends within the wait, the status and the notice carry the message
    /// and the last log lines (and not the call stack); the same game ended normally leaves no notice.
    #[cfg(unix)]
    #[test]
    fn a_crashed_test_game_reports_its_message_and_last_log_lines() {
        let scratch = crate::testkit::Scratch::new("testplay-crash");
        let dir = scratch.path().to_path_buf();
        let mut s = state_in(&scratch);
        let exe = panicking_stand_in(&dir);
        let mut test = Some(start_test(&mut s, &exe, Target::Race("dock".into())).unwrap());
        test.as_mut().unwrap().logs = dir.join("logs");
        let mut crash = None;
        let t0 = std::time::Instant::now();
        while poll_crash(&mut s, &mut test, &mut crash).is_none() {
            assert!(t0.elapsed().as_secs() < 20, "the link must close when the game dies");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(test.is_none());
        let c = crash.expect("a notice");
        assert_eq!(c.message, "link test: a panic on purpose (src/x.rs:7)");
        assert!(c.exit.contains("101"), "{}", c.exit);
        let lines = c.lines.join("\n");
        assert!(lines.contains("loading the region") && lines.contains("window focused"), "{lines}");
        assert!(!lines.contains("std::panicking"), "{lines}");
        assert!(c.log.as_deref().is_some_and(|p| p.ends_with("game-20261127-100000.log")));
        assert_eq!(s.status, "The game stopped: link test: a panic on purpose (src/x.rs:7)");
        // The notice's log button opens that file only when there is one; a game that wrote none still says how it ended.
        let none = super::super::crash_note::collect("exit status: 101".into(), &dir.join("nowhere"), std::time::SystemTime::now());
        assert_eq!((none.message.as_str(), none.log.is_none(), none.status().as_str()), ("", true, "The game stopped: The game's process ended with exit status: 101"));
    }

    /// A game that was closed (exit code 0) shows no notice.
    #[cfg(unix)]
    #[test]
    fn a_game_that_closed_normally_leaves_no_notice() {
        let scratch = crate::testkit::Scratch::new("testplay-nocrash");
        let mut s = state_in(&scratch);
        let exe = stand_in(scratch.path(), "0");
        let mut test = Some(start_test(&mut s, &exe, Target::Race("dock".into())).unwrap());
        test.as_mut().unwrap().logs = scratch.path().join("logs");
        let mut crash = None;
        let t0 = std::time::Instant::now();
        while poll_crash(&mut s, &mut test, &mut crash).is_none() {
            assert!(t0.elapsed().as_secs() < 20);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(crash.is_none());
        assert!(s.status.starts_with("Tested"), "{}", s.status);
    }

    /// The support file command's answer is read, and a command that hangs is given up at its limit.
    #[cfg(unix)]
    #[test]
    fn the_support_file_job_reads_the_path_and_gives_up_at_the_limit() {
        use super::super::crash_note::SupportJob;
        let scratch = crate::testkit::Scratch::new("testplay-support");
        let dir = scratch.path().to_path_buf();
        let exe = dir.join("game");
        crate::testkit::write_script(&exe, "#!/bin/sh\n[ \"$1\" = --support-file ] || exit 2\necho \"$2/support-1.txt\"\n");
        let out = dir.join("out");
        let job = SupportJob::start(&exe, &dir, &out, std::time::Duration::from_secs(20));
        let got = loop {
            if let Some(r) = job.poll() {
                break r;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(got, Ok(out.join("support-1.txt")));
        crate::testkit::write_script(&exe, "#!/bin/sh\nsleep 30\n");
        let t = std::time::Instant::now();
        let job = SupportJob::start(&exe, &dir, &out, std::time::Duration::from_millis(300));
        let got = loop {
            if let Some(r) = job.poll() {
                break r;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert!(got.is_err() && t.elapsed().as_secs() < 10, "{got:?}");
    }

    /// [`TestPlay::start`], tried again while the stand-in is "busy": a
    /// test on another thread may fork while this one still has the
    /// script open for writing (ETXTBSY until that child execs).
    #[cfg(unix)]
    fn start_test(s: &mut EditorState, exe: &Path, t: Target) -> Result<TestPlay, String> {
        let mut tries = 0;
        loop {
            match TestPlay::start(s, exe, t.clone()) {
                Err(e) if e.contains("os error 26") && tries < 100 => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                r => return r,
            }
        }
    }

    #[cfg(unix)]
    fn wait(s: &mut EditorState, test: &mut Option<TestPlay>) -> bool {
        let t0 = std::time::Instant::now();
        loop {
            if let Some(marked) = poll(s, test) {
                return marked;
            }
            assert!(t0.elapsed().as_secs() < 20, "the stand-in game ended");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// The whole hand-off with a stand-in game: unsaved changes are tested
    /// from the run copy, `map.obmap` is never written.
    #[cfg(unix)]
    #[test]
    fn a_test_plays_the_run_copy_and_reads_its_result() {
        let scratch = crate::testkit::Scratch::new("testplay");
        let dir = scratch.path().to_path_buf();
        let exe = stand_in(&dir, "0");
        let mut race = CustomRace::new("dock", 4001, RaceKind::Sprint);
        race.name = "Dock sprint".into();
        race.checkpoints = vec![Vec2::new(1.0, 2.0), Vec2::new(30.0, 2.0)];
        let maps = dir.join("maps");
        let saved = MapMod { name: "Saved".into(), ..Default::default() };
        store::save(&maps, "my-map", &saved).unwrap();
        let on_disk = std::fs::read(maps.join("my-map").join(store::FILE)).unwrap();
        let map = MapMod { name: "Saved".into(), races: vec![race.clone()], ..Default::default() };
        let mut s = EditorState::new(
            dir.clone(),
            "L4RA",
            maps.clone(),
            "my-map",
            map.clone(),
            ob_assets::world::World::default(),
            ob_core::draw::camera::Camera::new(Vec3::ZERO, 0.0, 0.0),
        );
        s.session.dirty = true;
        // A blocking issue stops the test before anything is written.
        s.session.issues.push(super::super::state::Issue::at(
            Level::Error,
            "no road from 1 to 2".into(),
            Some(0),
            None,
        ));
        assert!(start_test(&mut s, &exe, Target::Race("dock".into())).unwrap_err().contains("no road"));
        assert!(!store::run_file(&maps, "my-map").exists());
        s.session.issues.clear();
        let mut test = Some(start_test(&mut s, &exe, Target::Race("dock".into())).unwrap());
        assert!(s.session.dirty, "still unsaved");
        assert_eq!(store::read_file(&store::run_file(&maps, "my-map")).unwrap(), map, "the run copy is the editor's mod");
        assert_eq!(s.status, "Testing Dock sprint… (testing unsaved changes)");
        assert!(wait(&mut s, &mut test), "marked");
        assert_eq!(s.status, "Tested Dock sprint: finished 1 of 4 in 1:01.500");
        assert_eq!(std::fs::read(maps.join("my-map").join(store::FILE)).unwrap(), on_disk, "map.obmap untouched");
        let editor = store::editor_dir(&maps, "my-map");
        assert!(Tested::load(&editor).is_tested(&race));
        assert!(editor.join(RESULT_FILE).is_file() && !maps.join("my-map").join(RESULT_FILE).exists());
        let argv = std::fs::read_to_string(dir.join("args")).unwrap();
        let run = store::run_file(&maps, "my-map").display().to_string();
        assert!(argv.starts_with(&format!("--map-file\n{run}\n--map-race\ndock\n--map-result\n")), "{argv}");
        let looks = maps.join("my-map").join(store::TEXTURES).display().to_string();
        let link = link::dir(&maps, "my-map").display().to_string();
        assert!(
            argv.ends_with(&format!("--looks-live\n{looks}\n--studio-link\n{link}\n--map-mem-cap\n{}\n", link::MEM_CAP_MB)),
            "textures, link and memory cap: {argv}"
        );
        // The mark is the race's content: saving the same race keeps it, a change clears it.
        store::save(&maps, "my-map", &map).unwrap();
        assert!(Tested::load(&editor).is_tested(&store::read_file(&maps.join("my-map").join(store::FILE)).unwrap().races[0]));
        race.checkpoints[1].x += 0.5;
        assert!(!Tested::load(&editor).is_tested(&race));
    }

    /// Drive to record with a stand-in game: its run file lands in the mod's runs folder under a free name, the
    /// game is asked for the channels, and the status says where the drive was kept; a second drive never
    /// replaces the first.
    #[cfg(unix)]
    #[test]
    fn a_recorded_drive_is_kept_as_a_run_in_the_list() {
        let scratch = crate::testkit::Scratch::new("testplay-record");
        let dir = scratch.path().to_path_buf();
        let exe = stand_in(&dir, "0");
        let mut race = CustomRace::new("dock", 4001, RaceKind::Sprint);
        race.name = "Dock sprint".into();
        race.checkpoints = vec![Vec2::new(1.0, 2.0), Vec2::new(30.0, 2.0)];
        let mut s = state(&dir, MapMod { name: "Rec".into(), races: vec![race], ..Default::default() });
        let runs = super::super::sim::library::dir(&s.maps, &s.session.folder);
        for name in ["drive-dock", "drive-dock-2"] {
            let mut test = None;
            let mut tries = 0;
            loop {
                match TestPlay::start_run(&mut s, &exe, Target::Race("dock".into()), true, None) {
                    Err(e) if e.contains("os error 26") && tries < 100 => {
                        tries += 1;
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                    r => break test = Some(r.unwrap()),
                }
            }
            assert_eq!(s.status, format!("Recording Dock sprint as {name}…"));
            wait(&mut s, &mut test);
            assert!(s.status.ends_with(&format!("· kept as the run {name} (Runs)")), "{}", s.status);
            assert!(super::super::sim::library::path(&runs, name).is_file(), "{name} is in the list");
        }
        let kept: Vec<String> = super::super::sim::library::list(&runs).into_iter().map(|e| e.name).collect();
        assert_eq!(kept.len(), 2, "{kept:?}");
        let argv = std::fs::read_to_string(dir.join("args")).unwrap();
        assert!(argv.contains("--record\n") && argv.contains("--run-channels\ndrive,hash,inputs,ai\n"), "{argv}");
        // A test that is open is not turned into a recording: the command says so and starts nothing.
        let mut panel = TestPanel::default();
        let ctx = egui::Context::default();
        let exe = stand_in(&dir, "5");
        panel.test = Some(start_test(&mut s, &exe, Target::Race("dock".into())).unwrap());
        super::super::menu::post(&ctx, super::super::menu::Command::RecordDrive);
        let _ = crate::editor::run_headless(&ctx, egui::RawInput::default(), |ui| panel.ui(&mut s, ui));
        assert!(s.status.starts_with("A test is open"), "{}", s.status);
        assert_eq!(super::super::sim::library::list(&runs).len(), 2);
        drop(panel);
    }

    /// Edits made while the game runs reach neither the running game's copy
    /// nor the mod file; the next test takes them.
    #[cfg(unix)]
    #[test]
    fn editing_during_a_test_leaves_its_copy_and_the_mod_alone() {
        let scratch = crate::testkit::Scratch::new("testplay-busy");
        let dir = scratch.path().to_path_buf();
        let exe = stand_in(&dir, "0.3");
        let mut s = state(&dir, MapMod { name: "Before".into(), ..Default::default() });
        let mut test = Some(start_test(&mut s, &exe, Target::At(Vec3::ZERO, 0.0)).unwrap());
        assert_eq!(s.status, "Driving from the camera's spot…");
        s.session.map.name = "During".into();
        s.session.dirty = true;
        assert!(!wait(&mut s, &mut test), "free roam marks nothing");
        let run = store::run_file(&s.maps, "my-map");
        assert!(!run.exists(), "the unsaved layer goes with the last run");
        assert!(!s.maps.join("my-map").join(store::FILE).exists(), "Test never saves");
        let mut test = Some(start_test(&mut s, &exe, Target::At(Vec3::ZERO, 0.0)).unwrap());
        assert_eq!(store::read_file(&run).unwrap().name, "During");
        assert_eq!(s.status, "Driving from the camera's spot… (testing unsaved changes)");
        wait(&mut s, &mut test);
    }

    /// Test without selected props: the rows are left out of the layer for that run only, the mod is not changed,
    /// the status says how many, and the next test is whole again.
    #[cfg(unix)]
    #[test]
    fn a_test_without_selected_props_leaves_them_out_of_one_run() {
        use ob_map::tools::map::ops::PropKey as Named;
        let scratch = crate::testkit::Scratch::new("testplay-without");
        let dir = scratch.path().to_path_buf();
        let exe = stand_in(&dir, "0.3");
        let prop = |x: f32| ob_map::tools::map::format::PropEdit::Add { section: None,
            id: format!("a{x}"),
            region: "L4RA".into(),
            solid: "XO_CONE_01".into(),
            position: Vec3::new(x, 0.0, 0.0),
            rotation: glam::Mat3::IDENTITY,
        };
        let map = MapMod { name: "Both".into(), props: vec![prop(1.0), prop(2.0)], ..Default::default() };
        let mut s = state(&dir, map.clone());
        s.left_out = vec![Named::Added("a1".into())];
        let mut test = Some(start_test(&mut s, &exe, Target::At(Vec3::ZERO, 0.0)).unwrap());
        assert_eq!(s.status, "Driving from the camera's spot… (without 1 left-out prop)");
        let run = store::run_file(&s.maps, "my-map");
        assert_eq!(store::read_file(&run).unwrap().props, vec![prop(2.0)], "the layer lacks the left-out row");
        assert_eq!(s.session.map, map, "the mod keeps it");
        wait(&mut s, &mut test);
        assert!(s.left_out.is_empty(), "one run only");
        let mut test = Some(start_test(&mut s, &exe, Target::At(Vec3::ZERO, 0.0)).unwrap());
        assert_eq!(store::read_file(&run).unwrap().props.len(), 2, "the next test is whole");
        wait(&mut s, &mut test);
    }

    /// The link with a stand-in game that stays: its state file reads as
    /// connected, an edit is sent as the run copy and an apply command, the
    /// game's note about a command it could not do reaches the status.
    #[cfg(unix)]
    #[test]
    fn the_game_stays_open_and_takes_edits() {
        let scratch = crate::testkit::Scratch::new("testplay-link");
        let dir = scratch.path().to_path_buf();
        let exe = stand_in(&dir, "5");
        let mut s = state(&dir, MapMod { name: "Before".into(), ..Default::default() });
        let mut panel = TestPanel::default();
        panel.test = Some(start_test(&mut s, &exe, Target::At(Vec3::ZERO, 0.0)).unwrap());
        let ctx = egui::Context::default();
        let frame = |s: &mut EditorState, panel: &mut TestPanel| {
            let _ = crate::editor::run_headless(&ctx, egui::RawInput::default(), |ui| panel.ui(s, ui));
        };
        let linkdir = link::dir(&s.maps, "my-map");
        let pid = panel.test.as_ref().unwrap().child.id();
        frame(&mut s, &mut panel);
        assert_eq!(link_words(&ctx).as_deref(), Some(GAME_NOT_CONNECTED), "the game has said nothing yet");
        let said = |seq: u64, ok: bool, note: &str| {
            link::write_state(&linkdir, &link::GameState { pid, seq, beat_ms: link::now_ms(), ok, note: note.into(), turns: 1 }).unwrap();
        };
        said(0, true, "");
        frame(&mut s, &mut panel);
        assert_eq!(link_words(&ctx).as_deref(), Some(GAME_CONNECTED));
        // An edit goes out: the run copy and one apply command.
        s.session.map.name = "During".into();
        frame(&mut s, &mut panel);
        assert_eq!(store::read_file(&store::run_file(&s.maps, "my-map")).unwrap().name, "During");
        let c = link::read_command(&linkdir).unwrap();
        assert_eq!((c.seq, c.op), (1, Op::Apply));
        frame(&mut s, &mut panel);
        assert_eq!(link_words(&ctx).as_deref(), Some(GAME_APPLYING), "the game has not dealt with it");
        assert_eq!(link::read_command(&linkdir).unwrap().seq, 1, "nothing changed, nothing sent again");
        said(1, true, "");
        frame(&mut s, &mut panel);
        assert_eq!(link_words(&ctx).as_deref(), Some(GAME_CONNECTED));
        // Restart race: the mod is as the game has it, so a plain restart.
        super::super::menu::post(&ctx, super::super::menu::Command::RestartTest);
        frame(&mut s, &mut panel);
        let c = link::read_command(&linkdir).unwrap();
        assert_eq!((c.seq, c.op), (2, Op::Restart));
        said(2, false, "race x is gone");
        frame(&mut s, &mut panel);
        assert!(s.status.contains("race x is gone"), "{}", s.status);
        // A game that is gone says nothing: not connected.
        link::write_state(&linkdir, &link::GameState { pid, seq: 2, beat_ms: 1, ok: true, note: String::new(), turns: 1 }).unwrap();
        frame(&mut s, &mut panel);
        assert_eq!(link_words(&ctx).as_deref(), Some(GAME_NOT_CONNECTED));
        let _ = panel.test.as_mut().unwrap().child.kill();
    }

    /// A car, part, preset or engine table file written in the mod while a test runs goes to the game as an apply
    /// that does not start the run over; the same file again goes nowhere.
    #[cfg(unix)]
    #[test]
    fn a_value_file_written_while_testing_goes_to_the_game_as_an_apply() {
        let scratch = crate::testkit::Scratch::new("testplay-values");
        let dir = scratch.path().to_path_buf();
        let exe = stand_in(&dir, "5");
        let mut s = state(&dir, MapMod::default());
        let mut test = start_test(&mut s, &exe, Target::At(Vec3::ZERO, 0.0)).unwrap();
        let linkdir = link::dir(&s.maps, "my-map");
        let pid = test.child.id();
        let said = |seq: u64| {
            link::write_state(&linkdir, &link::GameState { pid, seq, beat_ms: link::now_ms(), ok: true, note: String::new(), turns: 9 }).unwrap();
        };
        said(0);
        assert!(!test.changed(&s), "nothing written yet");
        let mod_dir = s.maps.join("my-map");
        for (file, text) in [("records/car.toml", "a"), ("records/part.toml", "b"), ("tables/drift_tune.toml", "c"), ("records/car.toml", "dd")] {
            std::fs::create_dir_all(mod_dir.join(file).parent().unwrap()).unwrap();
            std::fs::write(mod_dir.join(file), text).unwrap();
            *test.values_seen.borrow_mut() = None;
            assert!(test.changed(&s), "{file}");
            test.send(&s, Op::Apply, None).unwrap();
            assert_eq!(test.link_words(), GAME_APPLYING, "{file}");
            said(test.seq);
            assert_eq!(test.link_words(), GAME_CONNECTED, "{file}: an apply, not a start over");
            assert!(!test.changed(&s), "{file}: given");
        }
        let _ = test.child.kill();
    }

    /// The health check, the reload words and the focus over the link: a
    /// probe goes out when the game is idle and never over a command it has
    /// not read; moved props say the world reloads; a game that beats but
    /// does not answer a probe is "not answering"; a changed focus goes
    /// with an apply.
    #[cfg(unix)]
    #[test]
    fn the_link_probes_says_reloads_and_carries_the_focus() {
        use ob_map::tools::map::format::PropEdit;
        let scratch = crate::testkit::Scratch::new("testplay-probe");
        let dir = scratch.path().to_path_buf();
        let exe = stand_in(&dir, "5");
        let mut s = state(&dir, MapMod::default());
        let mut test = start_test(&mut s, &exe, Target::At(Vec3::ZERO, 0.0)).unwrap();
        test.probe_every = std::time::Duration::ZERO;
        test.probe_next = std::time::Instant::now();
        let linkdir = link::dir(&s.maps, "my-map");
        let pid = test.child.id();
        let said = |seq: u64| {
            link::write_state(&linkdir, &link::GameState { pid, seq, beat_ms: link::now_ms(), ok: true, note: String::new(), turns: 9 }).unwrap();
        };
        // Nothing said yet: no probe.
        test.link_words();
        test.probe_due().unwrap();
        assert!(link::read_command(&linkdir).is_none(), "not to a game that has not appeared");
        said(0);
        assert_eq!(test.link_words(), GAME_CONNECTED);
        test.probe_due().unwrap();
        let c = link::read_command(&linkdir).unwrap();
        assert_eq!((c.seq, c.op), (1, Op::Probe));
        // Unanswered for a while: the game beats, but does not answer.
        test.probe_due().unwrap();
        assert_eq!(link::read_command(&linkdir).unwrap().seq, 1, "one probe at a time");
        test.probe = Some((1, std::time::Instant::now() - PROBE_WAIT - std::time::Duration::from_millis(10)));
        assert_eq!(test.link_words(), GAME_NO_ANSWER);
        said(1);
        assert_eq!(test.link_words(), GAME_CONNECTED, "answered");
        // Props moved: the game applies them to the running world, no reload.
        s.session.map.props.push(PropEdit::Delete {
            target: ob_map::tools::map::format::PropRef { region: "L4RA".into(), section: 1, solid: "X".into(), at: Vec3::ZERO, nth: 0 },
        });
        test.send(&s, Op::Apply, None).unwrap();
        assert_eq!(test.link_words(), GAME_APPLYING);
        said(2);
        // A race added while the run is not that race: applied in place; the probe does not wait over it.
        s.session.map.races.push(ob_map::tools::map::format::CustomRace::new("r2", 1, ob_map::tools::map::format::RaceKind::Sprint));
        test.send(&s, Op::Apply, None).unwrap();
        assert_eq!(test.link_words(), GAME_APPLYING);
        test.probe_due().unwrap();
        assert_eq!(link::read_command(&linkdir).unwrap().op, Op::Apply, "a probe never goes over a command not read");
        said(3);
        assert_eq!(test.link_words(), GAME_CONNECTED);
        // Another change (not props): applying, not reloading.
        s.session.map.name = "Other".into();
        test.send(&s, Op::Apply, None).unwrap();
        assert_eq!(test.link_words(), GAME_APPLYING);
        said(4);
        // The run's own race changed (or a new aim): the game starts the run over.
        test.send(&s, Op::Apply, Some(Aim::Race("r2".into()))).unwrap();
        assert_eq!(test.link_words(), GAME_RELOADING, "a new aim");
        said(5);
        assert_eq!(test.link_words(), GAME_CONNECTED);
        s.session.map.races.push(ob_map::tools::map::format::CustomRace::new("r3", 1, ob_map::tools::map::format::RaceKind::Sprint));
        s.session.map.races[1].name = "Edited".into();
        test.send(&s, Op::Apply, None).unwrap();
        assert_eq!(test.link_words(), GAME_APPLYING, "another race than the run's");
        said(6);
        assert_eq!(test.link_words(), GAME_CONNECTED);
        s.session.map.races[0].name = "Edited".into();
        test.send(&s, Op::Apply, None).unwrap();
        assert_eq!(test.link_words(), GAME_RELOADING, "the run's own race");
        said(7);
        assert_eq!(test.link_words(), GAME_CONNECTED);
        // The focus goes with the next command, once.
        assert!(!test.changed(&s));
        s.run_focus = link::Focus { car: Some("240SX".into()), clock: Some(600.0) };
        assert!(test.changed(&s), "a new focus starts the run over");
        test.send(&s, Op::Apply, None).unwrap();
        assert_eq!(link::read_command(&linkdir).unwrap().focus, Some(s.run_focus.clone()));
        said(8);
        assert!(!test.changed(&s));
        test.send(&s, Op::Restart, None).unwrap();
        assert_eq!(link::read_command(&linkdir).unwrap().focus, None, "sent once");
        s.run_focus.clock = Some(0.1);
        assert!(test.send(&s, Op::Restart, None).is_err(), "a clock the game cannot take is not sent");
        let _ = test.child.kill();
    }

    /// At most `MAX_RUNS` runs at once: a new test waits for a place, and the
    /// place comes back when the run ends.
    #[cfg(unix)]
    #[test]
    fn a_test_waits_for_a_place_when_the_runs_are_all_open() {
        let scratch = crate::testkit::Scratch::new("testplay-cap");
        let dir = scratch.path().to_path_buf();
        let exe = stand_in(&dir, "5");
        let mut s = state(&dir, MapMod::default());
        let held: Vec<_> = (0..link::MAX_RUNS).map(|_| link::Slot::take(&s.maps).unwrap()).collect();
        let e = TestPlay::start(&mut s, &exe, Target::At(Vec3::ZERO, 0.0)).unwrap_err();
        assert!(e.contains("game runs are open"), "{e}");
        assert!(!store::run_file(&s.maps, "my-map").exists(), "nothing written for a run that did not start");
        drop(held);
        let mut t = start_test(&mut s, &exe, Target::At(Vec3::ZERO, 0.0)).unwrap();
        assert_eq!(link::Slot::live(&link::Slot::dir(&s.maps)), 1);
        let _ = t.child.kill();
        drop(t);
        assert_eq!(link::Slot::live(&link::Slot::dir(&s.maps)), 0, "the place is back");
    }
}
