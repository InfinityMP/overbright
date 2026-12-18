//! Overbright's re-simulation library (docs/developing/verify.md): a run file is checked from its recorded inputs,
//! never from what it says about itself. [`verify`] reads the file with [`Limits`], compares what the run needs with
//! what this game is ([`Here`]: the simulation build, the math, the gameplay data and settings), has a
//! [`WorldSource`] build the world the run started in from the operator's own game data, puts the run's inputs back
//! tick by tick on the world crate's [`ob_world::World`] with no window, graphics, audio or pad, writes the
//! re-simulation's own run file in memory and compares it line by line with the run's. The [`Report`] carries the
//! [`Verdict`] and, when the run re-simulated, the result the re-simulation reached (its time, place and laps) and the
//! root hash of the world at its end.
//!
//! Every verdict is one of: re-simulated identical; differs at a tick, with what differs there; refused (not a run, a
//! limit passed, another build, math, gameplay data or settings, a run the world cannot start here); ghost only (no
//! inputs, or an earlier release's run). A hostile file can not hang or blow up the verifier: its size, its lines,
//! its ticks and the time the re-simulation may take are bounded, every input is checked to be one the game can
//! produce before it reaches the world, and a panic inside the world is caught and refused.

pub mod read;
mod resim;

pub use read::{RunFile, RunKeys};
pub use resim::{Outcome, Start, WorldSource};

/// The bounds of one verification. A run past one of them is refused ([`Refusal::Limit`]) without being
/// re-simulated further; the defaults hold a 30-minute race with traffic and every channel with room to spare.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Limits {
    /// The file's size, bytes.
    pub max_bytes: usize,
    /// One line's length, bytes.
    pub max_line: usize,
    /// The file's lines.
    pub max_lines: usize,
    /// The run's ticks (60 a second of racing).
    pub max_ticks: u64,
    /// The wall-clock time the re-simulation may take (s); None: no bound (the ticks still are).
    pub max_seconds: Option<f64>,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_bytes: 64 << 20,
            max_line: 64 << 10,
            max_lines: 2_000_000,
            max_ticks: 30 * 60 * 60,
            max_seconds: Some(120.0),
        }
    }
}

/// What this game is, to compare with what a run needs (`build=`, `math=`, `data=`, `settings=` of its header).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Here {
    /// The simulation build (the release's version).
    pub build: String,
    /// The math version ([`ob_map::tools::map::sim::format::MATH`]).
    pub math: u32,
    /// The hash of the gameplay data in force (0: the game's own data).
    pub data: u64,
    /// The gameplay settings that are not native, as a run's header words them (empty: all native).
    pub settings: String,
}

impl Here {
    /// This build and math, with the gameplay data `data` and the settings `settings` the verifier runs under.
    pub fn this_build(data: u64, settings: &str) -> Here {
        Here { build: build().into(), math: ob_map::tools::map::sim::format::MATH, data, settings: settings.into() }
    }
}

/// The simulation build this library re-simulates: the release's version (a run records the same in `build=`).
pub fn build() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Why a run is not re-simulated.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Refusal {
    /// Not a run file, or not a complete one (the reasons in words).
    NotARun(String),
    /// A bound of [`Limits`] was passed.
    Limit(String),
    /// Recorded by another simulation build.
    Build { run: String },
    /// Recorded with another math version.
    Math { run: u32 },
    /// Recorded with other gameplay data (handling, collision, roads or a gameplay mod).
    Data,
    /// Recorded with other gameplay settings.
    Settings { run: String, here: String },
    /// An input of the run is not one the game produces (a forged or damaged file).
    Input { tick: u64, what: String },
    /// The run cannot start here: the world source cannot build it, or the world alone cannot re-simulate it.
    CannotHere(String),
    /// The re-simulation stopped inside the world (a bug, not the run's fault; the run is not judged).
    Stopped(String),
}

/// Why a run is a ghost only (it plays from its recorded positions everywhere and is never re-simulated).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GhostOnly {
    /// The run carries no inputs.
    NoInputs,
    /// An earlier release's run (before the same-everywhere math, or before runs said what they need).
    EarlierRelease,
}

/// The verdict on a run.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Verdict {
    /// Re-simulated from its inputs, and every line the run claims came out the same.
    Identical,
    /// Re-simulated, and the run parts from the re-simulation at `tick`: `what` says where (a car's field, an event,
    /// a result, the state hash or the tick's length) with both values.
    Differs { tick: u64, what: String },
    /// Not re-simulated.
    Refused(Refusal),
    /// Not re-simulated: a ghost only.
    GhostOnly(GhostOnly),
}

impl Verdict {
    /// Re-simulated identical.
    pub fn is_identical(&self) -> bool {
        matches!(self, Verdict::Identical)
    }

    /// A short stable word for logs and a server's records: `identical`, `differs`, `refused`, `ghost-only`.
    pub fn code(&self) -> &'static str {
        match self {
            Verdict::Identical => "identical",
            Verdict::Differs { .. } => "differs",
            Verdict::Refused(_) => "refused",
            Verdict::GhostOnly(_) => "ghost-only",
        }
    }

    /// The verdict in plain words.
    pub fn words(&self) -> String {
        match self {
            Verdict::Identical => "re-simulated from its inputs: identical".into(),
            Verdict::Differs { tick, what } => {
                format!("re-simulated from its inputs: the run differs at tick {tick} ({what})")
            }
            Verdict::Refused(r) => format!("not re-simulated: {}", r.words()),
            Verdict::GhostOnly(GhostOnly::NoInputs) => {
                "ghost only: the run has no recorded inputs, so it cannot be re-simulated".into()
            }
            Verdict::GhostOnly(GhostOnly::EarlierRelease) => {
                "ghost only: the run was recorded by an earlier release, before runs could be re-simulated on another PC"
                    .into()
            }
        }
    }
}

fn settings_words(s: &str) -> String {
    if s.is_empty() { "all native".into() } else { s.replace('+', ", ") }
}

impl Refusal {
    /// The refusal in plain words.
    pub fn words(&self) -> String {
        match self {
            Refusal::NotARun(why) => format!("not a complete run file: {why}"),
            Refusal::Limit(why) => format!("the run is past the verifier's limits: {why}"),
            Refusal::Build { run } => format!(
                "the run was recorded by Overbright {run}, this is {}: the simulation may differ between releases",
                build()
            ),
            Refusal::Math { run } => format!("the run was recorded with math version {run}, this game has {}", ob_map::tools::map::sim::format::MATH),
            Refusal::Data => "the run was recorded with other gameplay data (handling, collision, roads or a gameplay \
                              mod) than the verifier's"
                .into(),
            Refusal::Settings { run, here } => format!(
                "the run was recorded with other gameplay settings ({}; here: {})",
                settings_words(run),
                settings_words(here)
            ),
            Refusal::Input { tick, what } => format!("the input of tick {tick} is not one the game makes: {what}"),
            Refusal::CannotHere(why) => format!("the run cannot be re-simulated here: {why}"),
            Refusal::Stopped(why) => format!("the re-simulation stopped: {why}"),
        }
    }
}

/// What a verification gives.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Report {
    pub verdict: Verdict,
    /// The ticks re-simulated.
    pub ticks: u64,
    /// The result the re-simulation reached (never the run's own claim): None when it did not re-simulate.
    pub outcome: Option<Outcome>,
    /// The root hash of the re-simulated world after its last tick (xxh3 of its state file body,
    /// docs/developing/state-file.md); None when it did not re-simulate or the world had no snapshot then.
    pub root: Option<u64>,
}

impl Report {
    /// A report for a run that was not re-simulated.
    pub fn refused(r: Refusal) -> Report {
        Report { verdict: Verdict::Refused(r), ticks: 0, outcome: None, root: None }
    }
}

/// Check the run `bytes` against this game (`here`), re-simulating it on the world `source` builds, within
/// `limits`. Never panics on any input; a panic inside the world is caught and refused ([`Refusal::Stopped`]).
pub fn verify(bytes: &[u8], here: &Here, source: &mut dyn WorldSource, limits: &Limits) -> Report {
    let run = match RunFile::read(bytes, limits) {
        Ok(r) => r,
        Err(r) => return Report::refused(r),
    };
    if let Some(g) = run.ghost_only() {
        return Report { verdict: Verdict::GhostOnly(g), ticks: 0, outcome: None, root: None };
    }
    if let Err(r) = run.fits(here) {
        return Report::refused(r);
    }
    resim::resimulate(&run, source, limits)
}

#[cfg(test)]
mod tests;
