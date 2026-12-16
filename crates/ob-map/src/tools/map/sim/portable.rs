//! Whether a run file re-simulates on another PC (docs/modding/asset-format/runs.md, "Portable runs").
//!
//! A run re-simulates when it carries its inputs and everything the simulation reads matches what it was recorded
//! with: the simulation build, the math version, a hash of the gameplay data (handling, collision, roads and gameplay
//! mods; never a looks-only mod such as a texture pack), the gameplay settings that matter and the session rules. A
//! run that differs in one of them is not re-simulated: the game says which and plays the recorded positions as a
//! ghost. A run without inputs (or from before the same-everywhere math) is ghost only on every PC.
use super::format::{Header, MATH};

/// The simulation build this program runs: the release's version. A run recorded by another version is not
/// re-simulated (the simulation may have changed between two releases).
pub fn build() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// What the replaying game has, to compare with a run's header.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Here {
    /// The hash of the gameplay data in force (0: the game's own data).
    pub data: u64,
    /// The gameplay settings that are not native, as the header words them (empty: all native).
    pub settings: String,
}

/// Why a run is ghost only everywhere, or does not re-simulate here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The run carries no inputs.
    NoInputs,
    /// An earlier release's run (before the same-everywhere math, or before runs said what they need).
    EarlierRelease,
    /// Recorded with the player's garage car: its parts and tuning are not in the run.
    Garage,
    /// Another simulation build.
    Build { run: String },
    /// Another math version.
    Math { run: u32 },
    /// Other gameplay data (handling, collision, roads or a gameplay mod).
    Data,
    /// Other gameplay settings.
    Settings { run: String, here: String },
}

/// How a run plays on any PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Portability {
    /// It re-simulates on any PC that has the same simulation build, gameplay data and settings (`data`: the run
    /// was recorded with gameplay data of mods).
    Any { data: bool },
    /// It plays only as a ghost, everywhere.
    GhostOnly(Why),
}

/// How the run with this header plays on any PC.
pub fn portability(h: &Header) -> Portability {
    if !h.inputs {
        Portability::GhostOnly(Why::NoInputs)
    } else if h.math < MATH || h.build.is_empty() {
        Portability::GhostOnly(Why::EarlierRelease)
    } else if h.car.is_empty() {
        Portability::GhostOnly(Why::Garage)
    } else {
        Portability::Any { data: h.data != 0 }
    }
}

/// The label of a run in lists.
pub fn label(h: &Header) -> &'static str {
    match portability(h) {
        Portability::Any { data: false } => "Re-simulates on any PC",
        Portability::Any { data: true } => "Re-simulates on any PC (mods)",
        Portability::GhostOnly(_) => "Ghost only",
    }
}

/// Whether the run with header `h` re-simulates here (`here`: this game's data and settings). Err: the first thing
/// that differs.
pub fn check(h: &Header, here: &Here) -> Result<(), Why> {
    if let Portability::GhostOnly(w) = portability(h) {
        return Err(w);
    }
    if h.math != MATH {
        return Err(Why::Math { run: h.math });
    }
    if h.build != build() {
        return Err(Why::Build { run: h.build.clone() });
    }
    if h.data != here.data {
        return Err(Why::Data);
    }
    if h.settings != here.settings {
        return Err(Why::Settings { run: h.settings.clone(), here: here.settings.clone() });
    }
    Ok(())
}

fn settings_words(s: &str) -> String {
    if s.is_empty() { "all native".into() } else { s.replace('+', ", ") }
}

impl Why {
    /// The plain message: what differs, and that the run plays as a ghost.
    pub fn words(&self) -> String {
        match self {
            Why::NoInputs => "the run has no recorded inputs, so it cannot be re-simulated; it plays as a ghost".into(),
            Why::EarlierRelease => "the run was recorded by an earlier release, before runs could be re-simulated on another PC; it plays as a ghost".into(),
            Why::Garage => "the run was recorded with your garage's car; its parts and tuning are not in the run, so it cannot be re-simulated; it plays as a ghost".into(),
            Why::Build { run } => format!(
                "the run was recorded by Overbright {run}, this is {}: the simulation may differ between releases, so it is not re-simulated; it plays as a ghost",
                build()
            ),
            Why::Math { run } => format!(
                "the run was recorded with math version {run}, this game has {MATH}, so it is not re-simulated; it plays as a ghost"
            ),
            Why::Data => "the run was recorded with other gameplay data (handling, collision, roads or a gameplay mod): the mods on this PC differ from the ones it was recorded with, so it is not re-simulated; it plays as a ghost".into(),
            Why::Settings { run, here } => format!(
                "the run was recorded with other gameplay settings ({}; here: {}), so it is not re-simulated; it plays as a ghost",
                settings_words(run),
                settings_words(here)
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> Header {
        Header { math: MATH, build: build().into(), inputs: true, car: "RX8".into(), ..Default::default() }
    }

    #[test]
    fn a_run_of_the_garage_car_is_ghost_only() {
        let h = Header { car: String::new(), ..run() };
        assert_eq!(portability(&h), Portability::GhostOnly(Why::Garage));
        assert_eq!(label(&h), "Ghost only");
        let e = check(&h, &Here::default()).unwrap_err();
        assert!(e.words().contains("your garage's car") && e.words().contains("parts and tuning are not in the run"), "{}", e.words());
    }

    #[test]
    fn a_run_with_inputs_and_matching_data_re_simulates() {
        assert_eq!(check(&run(), &Here::default()), Ok(()));
        assert_eq!(label(&run()), "Re-simulates on any PC");
    }

    #[test]
    fn each_difference_is_named_in_words() {
        let here = Here::default();
        assert_eq!(check(&Header { data: 7, ..run() }, &here), Err(Why::Data));
        assert!(Why::Data.words().contains("gameplay mod"));
        let h = Header { settings: "traffic-more".into(), ..run() };
        let e = check(&h, &here).unwrap_err();
        assert!(e.words().contains("traffic-more") && e.words().contains("all native"), "{}", e.words());
        let e = check(&Header { build: "0.1.0".into(), ..run() }, &here).unwrap_err();
        assert!(e.words().contains("0.1.0"));
        assert_eq!(check(&run(), &Here { data: 5, ..Default::default() }), Err(Why::Data));
        assert_eq!(label(&Header { data: 7, ..run() }), "Re-simulates on any PC (mods)");
    }

    #[test]
    fn a_run_without_inputs_or_from_an_earlier_release_is_ghost_only() {
        assert_eq!(label(&Header { inputs: false, ..run() }), "Ghost only");
        assert_eq!(check(&Header { inputs: false, ..run() }, &Here::default()), Err(Why::NoInputs));
        assert_eq!(label(&Header { build: String::new(), ..run() }), "Ghost only");
        assert_eq!(label(&Header { math: 0, ..run() }), "Ghost only");
        assert_eq!(label(&Header::default()), "Ghost only");
    }

    #[test]
    fn the_new_header_keys_round_trip_and_a_header_without_them_reads() {
        use super::super::format::Line;
        let h = Header { version: 1, data: 0xabc, settings: "free-purge+outrun-gap".into(), rules: true, ..run() };
        let text = Line::Header(h.clone()).write();
        assert!(text.contains(" build=") && text.contains(" data=0000000000000abc") && text.ends_with(" inputs=1"), "{text}");
        assert_eq!(Line::parse(&text).unwrap(), Some(Line::Header(h)));
        let old = "OBSIM 1 schema=ob.run/1.4 mode=race seed=1 race=- track=0 laps=0 checkpoints=0 hash=1 math=1";
        let Some(Line::Header(o)) = Line::parse(old).unwrap() else { panic!() };
        assert!(o.build.is_empty() && !o.inputs && label(&o) == "Ghost only");
    }
}
