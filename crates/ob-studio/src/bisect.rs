//! Find the broken mod (docs/modding/studio.md, "Bench", Find the broken mod): given a problem that shows with the
//! player's mods on, the mods are switched on and off in halves on a temporary stack until one mod (or, when two need
//! each other, the smallest group) is left that causes it.
//!
//! The player's own mods are never touched: every trial builds its own folder ([`TempStack`]: the packs linked or copied in,
//! an `order.txt` of its own) and the checks and the test game read that folder. No window: the Bench page and the
//! command line's `bench find` read these functions.
//!
//! The search ([`find`]) takes any [`Probe`]: a check that fails ([`Check`]), a value out of range ([`Range`]), a crash
//! in the test game or a run that differs ([`Game`]). The mods are tried in the player's order; a problem that only
//! shows with two mods together is named with both.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use ob_asset_format::layering::{self, KindRules};
use ob_asset_format::order::{Line, Order};

/// What one trial found.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// The problem shows (what it is, in words).
    Bad(String),
    Good,
}

/// Something that tests a stack: the mods in `on`, the others off.
pub trait Probe {
    fn test(&mut self, on: &[String]) -> Result<Outcome, String>;
}

/// One trial, for the progress view.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub n: usize,
    pub on: Vec<String>,
    pub bad: bool,
    /// What the problem was, or what was tried.
    pub note: String,
}

/// How the search ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// The mods that cause it (one; two or more only when it needs them together) and what the problem is.
    Culprit { mods: Vec<String>, what: String, trials: usize },
    /// The problem does not come from the mods: the reason in words.
    NotFromMods(String),
    Cancelled,
    Failed(String),
}

/// The most trials a search of `n` mods needs when one mod causes it: the two checks and the halving.
pub fn estimate(n: usize) -> usize {
    2 + (usize::BITS - n.max(1).saturating_sub(1).leading_zeros()) as usize * 2
}

struct Search<'a> {
    probe: &'a mut dyn Probe,
    cancel: &'a AtomicBool,
    progress: &'a mut dyn FnMut(&Step),
    n: usize,
    what: String,
}

enum Stop {
    Cancelled,
    Failed(String),
}

impl Search<'_> {
    fn bad(&mut self, on: &[String]) -> Result<bool, Stop> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Stop::Cancelled);
        }
        let out = self.probe.test(on).map_err(Stop::Failed)?;
        self.n += 1;
        let (bad, note) = match out {
            Outcome::Bad(w) => (true, w),
            Outcome::Good => (false, String::new()),
        };
        if bad && self.what.is_empty() {
            self.what = note.clone();
        }
        (self.progress)(&Step { n: self.n, on: on.to_vec(), bad, note });
        Ok(bad)
    }

    /// The smallest part of `c` that, with `keep` on, shows the problem. Known: `keep` and `c` together show it and
    /// `keep` alone does not.
    fn minimal(&mut self, keep: &[String], c: &[String]) -> Result<Vec<String>, Stop> {
        if c.len() <= 1 {
            return Ok(c.to_vec());
        }
        let (h1, h2) = c.split_at(c.len() / 2);
        let with = |extra: &[String]| -> Vec<String> { keep.iter().chain(extra).cloned().collect() };
        if self.bad(&with(h1))? {
            return self.minimal(keep, h1);
        }
        if self.bad(&with(h2))? {
            return self.minimal(keep, h2);
        }
        // Neither half alone: the problem needs a mod of each. Find the one in the second half with the first on,
        // then the one in the first half with that on.
        let s2 = self.minimal(&with(h1), h2)?;
        let k2 = with(&s2);
        if self.bad(&k2)? {
            return Ok(s2);
        }
        let s1 = self.minimal(&k2, h1)?;
        Ok(s1.into_iter().chain(s2).collect())
    }
}

/// Finds the mods of `all` (in the player's order) that cause what `probe` finds. `progress` hears every trial; `cancel`
/// is looked at before each (the search then ends as [`Found::Cancelled`]).
pub fn find(
    all: &[String],
    probe: &mut dyn Probe,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&Step),
) -> Found {
    let mut s = Search { probe, cancel, progress, n: 0, what: String::new() };
    let run = |s: &mut Search| -> Result<Found, Stop> {
        if all.is_empty() {
            return Ok(Found::NotFromMods("no mod is on".into()));
        }
        if !s.bad(all)? {
            return Ok(Found::NotFromMods("the problem does not show with every mod on".into()));
        }
        if s.bad(&[])? {
            return Ok(Found::NotFromMods("the problem shows with no mod on".into()));
        }
        let mods = s.minimal(&[], all)?;
        Ok(Found::Culprit { mods, what: s.what.clone(), trials: s.n })
    };
    match run(&mut s) {
        Ok(f) => f,
        Err(Stop::Cancelled) => Found::Cancelled,
        Err(Stop::Failed(e)) => Found::Failed(e),
    }
}

// ---- the temporary stack -------------------------------------------------------------------------------------------

/// The player's packs that are switched on, in the order the game stacks them (the weakest first).
pub fn stack_of(mods_dir: &Path) -> Vec<String> {
    let order = std::fs::read(mods_dir.join(ob_asset_format::modpack::ORDER_FILE))
        .ok()
        .and_then(|b| Order::parse(&b).ok())
        .map(|o| o.0)
        .unwrap_or_default();
    let installed: Vec<String> = ob_asset_format::modpack::scan(mods_dir).packs.into_iter().map(|p| p.id).collect();
    let (mut on, _) = order.enabled(|id| installed.iter().any(|i| i == id));
    // `order.txt` lists the strongest first.
    on.reverse();
    on
}

/// A folder of its own with some of the player's packs in: `<root>/mods` and the order of the player's
/// `order.txt` with only those on. The game reads it through `NFSU2_DATA_DIR=<root>`.
pub struct TempStack {
    pub root: PathBuf,
}

impl TempStack {
    /// Builds the stack in `root` (the folder is made empty first) from the packs in `real_mods` with `on` switched on.
    pub fn build(real_mods: &Path, root: &Path, on: &[String]) -> Result<TempStack, String> {
        let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
        let mods = root.join(ob_asset_format::modpack::MODS_DIR);
        let _ = std::fs::remove_dir_all(&mods);
        std::fs::create_dir_all(&mods).map_err(|e| io(&mods, e))?;
        let scan = ob_asset_format::modpack::scan(real_mods);
        let mut order = std::fs::read(real_mods.join(ob_asset_format::modpack::ORDER_FILE))
            .ok()
            .and_then(|b| Order::parse(&b).ok())
            .map(|o| o.0)
            .unwrap_or_default();
        for l in &mut order.lines {
            if let Line::Pack { id, on: sw } = l {
                *sw = on.iter().any(|o| o == id);
            }
        }
        for p in scan.packs.iter().filter(|p| on.iter().any(|o| *o == p.id)) {
            let from = p.source.path();
            let to = mods.join(from.file_name().ok_or_else(|| format!("{}: no name", from.display()))?);
            link(from, &to).map_err(|e| io(&to, e))?;
        }
        let file = mods.join(ob_asset_format::modpack::ORDER_FILE);
        std::fs::write(&file, order.render()).map_err(|e| io(&file, e))?;
        Ok(TempStack { root: root.to_path_buf() })
    }

    pub fn mods(&self) -> PathBuf {
        self.root.join(ob_asset_format::modpack::MODS_DIR)
    }
}

/// `from` (a pack folder or file) put at `to`: files hard-linked where the disk allows, else copied (the scan of the
/// mods folder does not follow symbolic links, so a link would not be a pack).
fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            link(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::hard_link(from, to).or_else(|_| std::fs::copy(from, to).map(|_| ()))
    }
}

// ---- the probes ----------------------------------------------------------------------------------------------------

/// A check that fails: the stack's own checks (the engine range, the base set, residual data, dependencies and
/// conflicts) refuse a pack that is on.
pub struct Check {
    pub real_mods: PathBuf,
    pub work: PathBuf,
}

impl Probe for Check {
    fn test(&mut self, on: &[String]) -> Result<Outcome, String> {
        let t = TempStack::build(&self.real_mods, &self.work, on)?;
        let plan = ob_asset_format::modpack::plan(
            &t.mods(),
            ob_assets::mod_packs::mounted_base().as_ref(),
            &ob_assets::mod_packs::engine(),
        );
        Ok(match plan.refused.first() {
            Some((id, why)) => Outcome::Bad(format!("{id}: {why}")),
            None => Outcome::Good,
        })
    }
}

/// A value out of range: an item of the stack's merged data (`kind` `race` or `placement`) whose `field` is a number
/// outside `min..=max`.
pub struct Range {
    pub real_mods: PathBuf,
    pub work: PathBuf,
    pub kind: String,
    pub field: String,
    pub min: f64,
    pub max: f64,
}

impl Probe for Range {
    fn test(&mut self, on: &[String]) -> Result<Outcome, String> {
        let t = TempStack::build(&self.real_mods, &self.work, on)?;
        let (_, maps) = ob_assets::mod_packs::stack_in(&t.mods(), ob_assets::mod_packs::mounted_base().as_ref());
        let (mut base, mut places, mut races) = (Vec::new(), Vec::new(), Vec::new());
        for (id, m) in &maps {
            let (b, p, r) = ob_assets::mod_packs::layers(m, id);
            for (k, t) in b {
                if !base.iter().any(|(x, _): &(String, toml::Table)| *x == k) {
                    base.push((k, t));
                }
            }
            places.push(p);
            races.push(r);
        }
        let merged = if self.kind == "placement" {
            layering::merge(base, &places, &KindRules::ALL)
        } else {
            layering::merge(Vec::new(), &races, &KindRules::ALL)
        };
        for item in &merged.items {
            let Some(v) = crate::changes::get(item, &self.field, &KindRules::ALL) else { continue };
            let n = v.as_float().or_else(|| v.as_integer().map(|i| i as f64));
            if let Some(n) = n.filter(|n| *n < self.min || *n > self.max) {
                return Ok(Outcome::Bad(format!(
                    "{} {} of {}: {n} is outside {} to {}",
                    self.kind, self.field, item.key, self.min, self.max
                )));
            }
        }
        Ok(Outcome::Good)
    }
}

/// What the test game is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// It starts and replays the run (a crash, or no replay at all, is the problem).
    Crash,
    /// The replay of the run is not the run (a state hash or a tick differs).
    Differs,
}

/// A crash in the test game, or a run that differs: the recorded run replayed headless on the stack at `fps`.
pub struct Game {
    pub exe: PathBuf,
    pub root: PathBuf,
    pub map_file: PathBuf,
    pub run: PathBuf,
    pub real_mods: PathBuf,
    pub work: PathBuf,
    pub fps: u32,
    pub ask: Ask,
}

impl Probe for Game {
    fn test(&mut self, on: &[String]) -> Result<Outcome, String> {
        use crate::runs::{record::Recording, replay};
        let text = std::fs::read_to_string(&self.run).map_err(|e| format!("{}: {e}", self.run.display()))?;
        let t = TempStack::build(&self.real_mods, &self.work.join("stack"), on)?;
        // The game reads the temporary folder as its own data folder: the player's stays untouched.
        let out = replay_in(self, &t, &text);
        Ok(match (out, self.ask) {
            (Err(e), _) => Outcome::Bad(format!("the test game fails: {e}")),
            (Ok(_), Ask::Crash) => Outcome::Good,
            (Ok(r), Ask::Differs) => match replay::compare(&Recording::read(&text), &r, self.fps) {
                Some(v) => Outcome::Bad(v.text()),
                None => Outcome::Good,
            },
        })
    }
}

fn replay_in(g: &Game, t: &TempStack, text: &str) -> Result<crate::runs::record::Recording, String> {
    let header = crate::runs::replay::replayable(text)?;
    let out = g.work.join(format!("replay-{}.obrun", g.fps));
    let _ = std::fs::remove_file(&out);
    let mut cmd = std::process::Command::new(&g.exe);
    cmd.args(crate::runs::replay::args(&g.map_file, &header, &g.run, g.fps, &out))
        .env("NFSU2_ROOT", &g.root)
        .env("NFSU2_DATA_DIR", &t.root)
        .env("NFSU2_HEADLESS_ONLY", "1")
        .env("NFSU2_AUDIO_HOST", "none")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    ob_core::cache::pass_to_child(&mut cmd);
    let status = cmd.status().map_err(|e| format!("could not start ({}): {e}", g.exe.display()))?;
    let replay = std::fs::read_to_string(&out).unwrap_or_default();
    let _ = std::fs::remove_file(&out);
    if !status.success() && replay.is_empty() {
        return Err(format!("it stopped without a replay ({status})"));
    }
    Ok(crate::runs::record::Recording::read(&replay))
}

#[cfg(test)]
#[path = "bisect_tests.rs"]
mod tests;
