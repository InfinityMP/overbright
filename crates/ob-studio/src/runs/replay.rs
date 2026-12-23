//! The cross-rate replay check (docs/modding/asset-format/runs.md, "Replay"): a run recorded with its inputs
//! (`ob.run/1.2`) is replayed by the game from those inputs, headless, at 30, 60, 120 and 200 frames a second
//! (`game … --replay <run> --replay-fps <n> --stream <file>`), and each replay's state hashes are compared with the
//! run's tick for tick. A run passes when every replay has every tick of the run and no hash differs; otherwise the
//! check says at which rate and tick it first differs. The result is kept beside the run (its notes file,
//! [`Notes`]): a ghost is offered only for a run that passes.
//!
//! Plain data and a child process, so it is tested without a window: [`args`] is the game's command line,
//! [`compare`] the verdict of one replay, [`check`] the whole check with a game given.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

use super::format::Header;
use super::record::Recording;

/// The frame rates a run is replayed at.
pub const RATES: [u32; 4] = [30, 60, 120, 200];

/// What the check found.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// Every replay had every tick and the same state hashes.
    Passes { ticks: u64 },
    /// A replay's state hash differs: the first rate (in [`RATES`]' order) and the first tick, with its time.
    Differs { fps: u32, tick: u64, time: Option<f32> },
    /// A replay stopped before the run's last tick (and the hashes it has agree).
    Short { fps: u32, ticks: u64, of: u64 },
    /// The run cannot be replayed (no inputs, not complete) or a replay did not run: why, in words.
    Cannot(String),
}

impl Verdict {
    pub fn passes(&self) -> bool {
        matches!(self, Verdict::Passes { .. })
    }

    /// The row's words: "passes the replay check (1234 ticks at 30, 60, 120 and 200 fps)" or where it first differs.
    pub fn text(&self) -> String {
        match self {
            Verdict::Passes { ticks } => format!("passes the replay check ({ticks} ticks at 30, 60, 120 and 200 fps)"),
            Verdict::Differs { fps, tick, time } => format!(
                "replay check: differs at {fps} fps from tick {tick}{}",
                time.map_or(String::new(), |t| format!(" ({t:.1} s)"))
            ),
            Verdict::Short { fps, ticks, of } => {
                format!("replay check: the {fps} fps replay stopped at tick {ticks} of {of}")
            }
            Verdict::Cannot(why) => format!("no replay check: {why}"),
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Verdict::Passes { ticks } => json!({ "result": "passes", "ticks": ticks }),
            Verdict::Differs { fps, tick, time } => {
                json!({ "result": "differs", "fps": fps, "tick": tick, "time": time })
            }
            Verdict::Short { fps, ticks, of } => json!({ "result": "short", "fps": fps, "ticks": ticks, "of": of }),
            Verdict::Cannot(why) => json!({ "result": "cannot", "why": why }),
        }
    }

    pub fn from_json(v: &Value) -> Option<Verdict> {
        let n = |k: &str| v.get(k).and_then(Value::as_u64);
        Some(match v.get("result")?.as_str()? {
            "passes" => Verdict::Passes { ticks: n("ticks")? },
            "differs" => Verdict::Differs {
                fps: n("fps")? as u32,
                tick: n("tick")?,
                time: v.get("time").and_then(Value::as_f64).map(|t| t as f32),
            },
            "short" => Verdict::Short { fps: n("fps")? as u32, ticks: n("ticks")?, of: n("of")? },
            "cannot" => Verdict::Cannot(v.get("why")?.as_str()?.to_string()),
            _ => return None,
        })
    }
}

/// What a run's notes file keeps (`<name>.notes.json` beside `<name>.obrun`; renamed and deleted with the run):
/// the last replay check, for the run as it was then (its size), and the player's notes on its problem marks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notes {
    /// The verdict and the run file's size it was made on (a run file of another size is another run).
    pub check: Option<(Verdict, u64)>,
    /// "Should be here": the note typed for a mark, by the mark's tick.
    pub marks: std::collections::BTreeMap<u64, String>,
}

/// The notes file of run `name` in `dir`.
pub fn notes_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.notes.json"))
}

impl Notes {
    /// The notes of run `name` (none yet: empty).
    pub fn read(dir: &Path, name: &str) -> Notes {
        let Ok(text) = std::fs::read_to_string(notes_path(dir, name)) else { return Notes::default() };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { return Notes::default() };
        let check = v.get("check").and_then(|c| Some((Verdict::from_json(c)?, c.get("bytes")?.as_u64()?)));
        let marks = v
            .get("marks")
            .and_then(Value::as_object)
            .map(|m| m.iter().filter_map(|(k, v)| Some((k.parse().ok()?, v.as_str()?.to_string()))).collect())
            .unwrap_or_default();
        Notes { check, marks }
    }

    /// Write them (through a temporary file); no notes at all: the file goes.
    pub fn write(&self, dir: &Path, name: &str) -> Result<(), String> {
        let path = notes_path(dir, name);
        if self.check.is_none() && self.marks.is_empty() {
            let _ = std::fs::remove_file(&path);
            return Ok(());
        }
        let mut check = self.check.as_ref().map(|(v, _)| v.to_json());
        if let (Some(Value::Object(c)), Some((_, bytes))) = (check.as_mut(), self.check.as_ref()) {
            c.insert("bytes".into(), json!(bytes));
        }
        let marks: serde_json::Map<String, Value> = self.marks.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
        let text =
            serde_json::to_string_pretty(&json!({ "check": check, "marks": marks })).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text + "\n")
            .and_then(|()| std::fs::rename(&tmp, &path))
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The check's verdict, when it was made on the run as it is now (`bytes` its size).
    pub fn verdict(&self, bytes: u64) -> Option<&Verdict> {
        self.check.as_ref().filter(|c| c.1 == bytes).map(|c| &c.0)
    }
}

/// Whether run `name` passes the replay check (its notes say so for the run as it is now): only such a run is
/// offered as a ghost.
pub fn passes(dir: &Path, name: &str) -> bool {
    let bytes = std::fs::metadata(super::library::path(dir, name)).map_or(0, |m| m.len());
    Notes::read(dir, name).verdict(bytes).is_some_and(Verdict::passes)
}

/// The game's command line for a replay of `run` at `fps` into `out`, the test started as the run's header says
/// (its race or spot, car and clock) on the mod file `map_file`.
pub fn args(map_file: &Path, header: &Header, run: &Path, fps: u32, out: &Path) -> Vec<String> {
    let mut a = vec!["--map-file".to_string(), map_file.display().to_string()];
    match header.at {
        Some((p, h)) if header.race.is_empty() => a.extend(["--map-at".into(), format!("{},{},{},{h}", p.x, p.y, p.z)]),
        _ => a.extend(["--map-race".into(), header.race.clone()]),
    }
    if !header.car.is_empty() {
        a.extend(["--map-car".into(), header.car.clone()]);
    }
    if let Some(c) = header.clock {
        a.extend(["--map-clock".into(), c.to_string()]);
    }
    a.extend([
        "--replay".into(),
        run.display().to_string(),
        "--replay-fps".into(),
        fps.to_string(),
        "--stream".into(),
        out.display().to_string(),
    ]);
    a
}

/// Whether the run can be replayed at all: complete, with its inputs. Err: why not, in words.
pub fn replayable(text: &str) -> Result<Header, String> {
    let info = ob_map::tools::map::sim::complete::check_complete(text)
        .map_err(|r| format!("the run is not complete ({r})"))?;
    if !info.inputs {
        return Err(
            "the run has no inputs to replay (recorded before runs carried them); record it again with Drive to record"
                .into(),
        );
    }
    if info.header.race.is_empty() && info.header.at.is_none() {
        return Err("the run does not say where it started".into());
    }
    if info.header.math < ob_map::tools::map::sim::format::MATH {
        return Err("the run was recorded by an earlier release, before the same-everywhere math (0.11): it still \
                    plays as a ghost from its recorded positions but no longer re-simulates; record it again"
            .into());
    }
    Ok(info.header)
}

/// One replay against the run: None when it has every tick of the run with the same state hashes; else how it
/// first differs (`fps` the replay's rate).
pub fn compare(run: &Recording, replay: &Recording, fps: u32) -> Option<Verdict> {
    let p = super::telemetry::parting(run, replay, 0);
    if let Some(tick) = p.hash_tick {
        return Some(Verdict::Differs { fps, tick, time: p.time });
    }
    let last = |r: &Recording| r.frames.last().map(|f| f.tick);
    let (a, b) = (last(run).unwrap_or(0), last(replay));
    if b.is_none_or(|b| b < a) {
        return Some(Verdict::Short { fps, ticks: b.map_or(0, |b| b + 1), of: a + 1 });
    }
    // Every tick the run hashes, the replay hashes too (the same channels): a hash the replay lacks is a stop.
    if run.hashes.iter().any(|(t, _)| replay.hashes.binary_search_by_key(t, |x| x.0).is_err()) {
        return Some(Verdict::Short { fps, ticks: b.map_or(0, |b| b + 1), of: a + 1 });
    }
    None
}

/// One replay of `run` at `fps` by the game `exe` (its files at `root`) on the mod file `map_file`, into `work`: the
/// replay's text (the file is removed after). Err: the game could not start, or stopped without a replay.
fn replay_text(
    exe: &Path,
    root: &Path,
    map_file: &Path,
    header: &Header,
    run: &Path,
    fps: u32,
    work: &Path,
) -> Result<String, String> {
    std::fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    let out = work.join(format!("replay-{fps}.obrun"));
    let _ = std::fs::remove_file(&out);
    let mut cmd = Command::new(exe);
    cmd.args(args(map_file, header, run, fps, &out))
        .env("NFSU2_ROOT", root)
        .env("NFSU2_HEADLESS_ONLY", "1")
        .env("NFSU2_AUDIO_HOST", "none")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    ob_core::cache::pass_to_child(&mut cmd);
    let done = cmd.output();
    let replay = std::fs::read_to_string(&out).unwrap_or_default();
    let _ = std::fs::remove_file(&out);
    match done {
        Err(e) => Err(format!("the game could not start ({}): {e}", exe.display())),
        Ok(d) if !d.status.success() && replay.is_empty() => {
            Err(format!("the game stopped at {fps} fps without a replay ({}){}", d.status, stderr_tail(&d.stderr)))
        }
        Ok(_) => Ok(replay),
    }
}

/// The last lines the game wrote to its error output (at most 6, newest last), as `: line | line`, or nothing: what a
/// failed replay says about why.
fn stderr_tail(err: &[u8]) -> String {
    let text = String::from_utf8_lossy(err);
    let lines: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() {
        return String::new();
    }
    format!(": {}", lines[lines.len().saturating_sub(6)..].join(" | "))
}

/// One replay of the run `run` (its text `text`) read as a recording; see [`check`] for the arguments.
pub fn replay_once(
    exe: &Path,
    root: &Path,
    map_file: &Path,
    text: &str,
    run: &Path,
    fps: u32,
    work: &Path,
) -> Result<Recording, String> {
    let header = replayable(text)?;
    replay_text(exe, root, map_file, &header, run, fps, work).map(|t| Recording::read(&t))
}

/// The whole check of the run file `run` with the game `exe` (its files at `root`) on the mod file `map_file`:
/// each rate of [`RATES`] replayed in turn into `work` (`progress` hears each rate as it starts), the verdict of the
/// first that differs, or that every replay passes. The replays' files are removed after.
pub fn check(
    exe: &Path,
    root: &Path,
    map_file: &Path,
    run: &Path,
    work: &Path,
    mut progress: impl FnMut(u32),
) -> Verdict {
    let text = match std::fs::read_to_string(run) {
        Ok(t) => t,
        Err(e) => return Verdict::Cannot(format!("{}: {e}", run.display())),
    };
    let header = match replayable(&text) {
        Ok(h) => h,
        Err(e) => return Verdict::Cannot(e),
    };
    let rec = Recording::read(&text);
    if let Err(e) = std::fs::create_dir_all(work) {
        return Verdict::Cannot(format!("{}: {e}", work.display()));
    }
    for fps in RATES {
        progress(fps);
        let replay = match replay_text(exe, root, map_file, &header, run, fps, work) {
            Ok(t) => t,
            Err(e) => return Verdict::Cannot(e),
        };
        if let Some(v) = compare(&rec, &Recording::read(&replay), fps) {
            return v;
        }
    }
    Verdict::Passes { ticks: rec.frames.last().map_or(0, |f| f.tick + 1) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runs::format::{Line, StateHash};

    /// A run of `ticks` ticks whose hash at tick `bad` (and after) is another.
    fn run(ticks: u64, bad: Option<u64>) -> Recording {
        let mut r = Recording::read(
            &crate::runs::fixtures::lines(1, true, false).iter().map(|l| l.write() + "\n").collect::<String>(),
        );
        r.frames.retain(|f| f.tick < ticks);
        r.hashes = (0..ticks).map(|t| (t, if bad.is_some_and(|b| t >= b) { 7 } else { 1 })).collect();
        r
    }

    /// A replay the game ends without a file says what the game wrote last (a failure under load is then readable).
    #[test]
    fn a_failed_replay_says_the_games_last_error_lines() {
        assert_eq!(stderr_tail(b""), "");
        assert_eq!(stderr_tail(b"\n  \n"), "");
        let err = (1..=9).map(|i| format!("line {i}\n")).collect::<String>() + "Error: --replay x: no car\n\n";
        assert_eq!(
            stderr_tail(err.as_bytes()),
            ": line 5 | line 6 | line 7 | line 8 | line 9 | Error: --replay x: no car"
        );
    }

    #[test]
    fn a_replay_passes_differs_or_stops_short() {
        let a = run(40, None);
        assert_eq!(compare(&a, &run(40, None), 30), None);
        let d = compare(&a, &run(40, Some(12)), 120).unwrap();
        assert!(matches!(d, Verdict::Differs { fps: 120, tick: 12, .. }), "{d:?}");
        assert!(d.text().contains("differs at 120 fps from tick 12"), "{}", d.text());
        let n = a.frames.len() as u64;
        let s = compare(&a, &run(n / 2, None), 200).unwrap();
        assert!(matches!(s, Verdict::Short { fps: 200, .. }), "{s:?}");
        assert!(Verdict::Passes { ticks: 9 }.text().starts_with("passes the replay check"));
        let _ = (Line::End(String::new()), StateHash::default());
    }

    #[test]
    fn the_notes_keep_the_verdict_for_the_run_as_it_was_and_the_marks_notes() {
        let d = ob_testkit::Scratch::new("runs-notes");
        let dir = d.path();
        assert_eq!(Notes::read(dir, "r"), Notes::default());
        let mut n =
            Notes { check: Some((Verdict::Differs { fps: 60, tick: 3, time: Some(0.5) }, 100)), ..Default::default() };
        n.marks.insert(42, "the wall should be on the left".into());
        n.write(dir, "r").unwrap();
        let back = Notes::read(dir, "r");
        assert_eq!(back, n);
        assert!(back.verdict(100).is_some() && back.verdict(101).is_none(), "another size is another run");
        for v in
            [Verdict::Passes { ticks: 5 }, Verdict::Short { fps: 30, ticks: 1, of: 2 }, Verdict::Cannot("x".into())]
        {
            assert_eq!(Verdict::from_json(&v.to_json()), Some(v));
        }
        Notes::default().write(dir, "r").unwrap();
        assert!(!notes_path(dir, "r").exists(), "no notes: no file");
    }

    #[test]
    fn the_game_is_asked_for_the_runs_start_and_the_rate() {
        let mut h = Header { race: "dock".into(), car: "RX8".into(), clock: Some(1200.0), ..Default::default() };
        let a = args(Path::new("/m/map.obmap"), &h, Path::new("/r/a.obrun"), 120, Path::new("/w/o.obrun"));
        let s = a.join(" ");
        assert!(s.contains("--map-race dock --map-car RX8 --map-clock 1200 --replay /r/a.obrun --replay-fps 120 --stream /w/o.obrun"), "{s}");
        h.race.clear();
        h.at = Some((glam::Vec3::new(1.5, -2.0, 3.0), 90.0));
        let s = args(Path::new("/m/map.obmap"), &h, Path::new("/r/a.obrun"), 30, Path::new("/w/o.obrun")).join(" ");
        assert!(s.contains("--map-at 1.5,-2,3,90"), "{s}");
    }

    #[test]
    fn a_run_without_inputs_cannot_be_replayed() {
        let text: String = crate::runs::fixtures::lines(1, true, false).iter().map(|l| l.write() + "\n").collect();
        assert!(replayable(&text).is_err(), "not complete, no inputs");
        let mut complete =
            String::from("OBSIM 1 mode=race seed=1 race=r track=1 laps=1 checkpoints=1\nC 0 P Me\nL 0 RX8 0.0000 -\n");
        for t in 0..3 {
            complete += &format!("F {t} 0.000 0 P 1.00 2.00 3.00 0.0000 0.0000 0.0000 1.0000 0.00 0 0 1\n");
        }
        complete += "H 2 0123456789abcdef\nEND quit\n";
        assert!(replayable(&complete).unwrap_err().contains("no inputs"), "a complete run without inputs");
        let v = check(
            Path::new("/nonexistent/game"),
            Path::new("/"),
            Path::new("/m"),
            Path::new("/nonexistent/run.obrun"),
            Path::new("/tmp"),
            |_| {},
        );
        assert!(matches!(v, Verdict::Cannot(_)));
    }

    #[test]
    fn a_run_from_before_the_same_everywhere_math_plays_as_a_ghost_but_is_not_replayed() {
        let text = |math: u32| -> String {
            let mut lines = crate::runs::fixtures::sprint(20.0, 0.0, 4);
            if let Some(super::super::format::Line::Header(h)) = lines.first_mut() {
                h.math = math;
            }
            lines.iter().map(|l| l.write() + "\n").collect()
        };
        assert!(replayable(&text(super::super::format::MATH)).is_ok(), "a run of this release replays");
        let old = text(0);
        assert!(!old.lines().next().unwrap().contains("math="), "an earlier release wrote no math=");
        let why = replayable(&old).unwrap_err();
        assert!(why.contains("earlier release") && why.contains("no longer re-simulates"), "{why}");
        assert!(ob_map::tools::map::sim::ghost::GhostRun::read(&old).is_ok(), "it still reads as a ghost");
    }
}
