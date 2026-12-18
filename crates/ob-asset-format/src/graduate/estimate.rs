//! What a graduation will write, said before it writes anything (docs/modding/asset-format/import.md §10).
//!
//! Graduated bundles are bigger than the kept ones: a block-compressed car vinyl pack of 14 MB becomes 1,787
//! mip-mapped images of 640 MB when stored whole (22 MB as KTX 2.0 with Zstandard levels). Every [`Kind`](super::Kind) therefore **has to say** how many bytes of the new
//! bundle one of its files makes ([`Kind::estimate`](super::Kind::estimate), a required method: a kind without one
//! does not compile, and `every_kind_states_its_growth` fails for one whose answer is empty). A kind that can
//! compute the size from what it already reads cheaply answers [`Basis::Computed`]; the others use [`measured`]: a
//! factor per file pattern, measured on a fully graduated set (`estimate_matches_the_open_set`, an ignored test and
//! `overbright-import estimate --against`), with a margin on top.
//!
//! The run's need is the sum over the units to do of the growth, plus what is in flight at the peak: a new bundle is
//! written beside the old one, so each unit being worked on needs its whole new bundle while the old still stands.

use super::multi;
use super::{Kind, lay3};
use crate::import::{self, Record};
use crate::{Refusal, Rule};
use std::collections::BTreeMap;
use std::path::Path;

/// How sure an estimate is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Basis {
    /// Worked out from the file itself (a size the kind can read without decoding).
    Computed,
    /// A factor measured on a graduated set, with [`MARGIN_PERMILLE`] on top.
    Measured,
}

/// One source file of a unit, as the record has it (the estimate never reads the file).
#[derive(Clone, Copy, Debug)]
pub struct EstFile<'a> {
    pub path: &'a str,
    pub size: u64,
}

/// What one file adds to its unit's new bundle: items, the file's map and the kept bytes together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Growth {
    pub bytes: u64,
    pub basis: Basis,
}

/// The margin on a measured factor: the next game edition's files differ a little.
pub const MARGIN_PERMILLE: u64 = 1100;
/// A file's map, its kept-copy entry and the bundle's directory entries.
pub const PER_FILE: u64 = 8 << 10;
/// The bundle's own directory and headers.
pub const PER_BUNDLE: u64 = 64 << 10;

/// Measured growth: the first pattern of `table` that matches the file's path (`*` any run, `/` included, case
/// ignored) gives the factor in thousandths of the file's size, else `default`.
pub fn measured(f: &EstFile, table: &[(&str, u32)], default: u32) -> Growth {
    let permille = table.iter().find(|(p, _)| multi::glob_match(p, f.path)).map_or(default, |&(_, m)| m);
    let raw = f.size as u128 * permille as u128 / 1000;
    Growth { bytes: (raw * MARGIN_PERMILLE as u128 / 1000) as u64 + PER_FILE, basis: Basis::Measured }
}

/// A measured rate with a fixed part: files matching `pattern` of at least `min_size` bytes make `fixed` bytes
/// (what a fixed set of images makes whatever the source file's size) and `permille` of the file's size on top
/// (the kept copy and the map).
#[derive(Clone, Copy, Debug)]
pub struct Rate {
    pub pattern: &'static str,
    pub min_size: u64,
    pub fixed: u64,
    pub permille: u32,
}

/// [`measured`] with fixed parts: the first rate that matches (pattern and size) answers; the margin applies to
/// the proportional part at [`MARGIN_PERMILLE`], to the fixed part at [`FIXED_MARGIN_PERMILLE`].
pub fn measured_rates(f: &EstFile, rates: &[Rate], table: &[(&str, u32)], default: u32) -> Growth {
    if let Some(r) = rates.iter().find(|r| f.size >= r.min_size && multi::glob_match(r.pattern, f.path)) {
        let var = f.size as u128 * r.permille as u128 / 1000 * MARGIN_PERMILLE as u128 / 1000;
        let fixed = r.fixed as u128 * FIXED_MARGIN_PERMILLE as u128 / 1000;
        return Growth { bytes: (var + fixed) as u64 + PER_FILE, basis: Basis::Measured };
    }
    measured(f, table, default)
}

/// The margin on a fixed part (the game's own set of images, the same in every file of its kind).
pub const FIXED_MARGIN_PERMILLE: u64 = 1030;

/// A file the kind takes and reads nearly as it is (the new copy holds it again with its map): the factor measured
/// over the plain kinds of the reference set, 1.0 to 1.15 (world-L4RD 1.15, global 1.05).
pub const PLAIN: u32 = 1100;

/// One unit's estimate.
#[derive(Clone, Debug)]
pub struct UnitEstimate {
    pub unit: String,
    /// Bytes of the unit's bundle now.
    pub old: u64,
    /// Bytes its new bundle will have.
    pub new: u64,
    pub basis: Basis,
    /// Per kind (the kind that answered for each file, `kept` for a file no kind takes): new-bundle bytes.
    pub by_kind: BTreeMap<String, u64>,
}

/// The estimate of a run.
#[derive(Clone, Debug, Default)]
pub struct Estimate {
    pub units: Vec<UnitEstimate>,
    /// Per kind: units, bytes now, bytes after.
    pub by_kind: BTreeMap<String, (usize, u64, u64)>,
    pub old: u64,
    pub new: u64,
    /// What the set grows by when everything is done.
    pub growth: u64,
    /// The most the disk holds beyond today at any moment: the growth plus the old copies of the units in flight.
    pub peak: u64,
    pub basis: Option<Basis>,
}

/// The new bundle's size for a unit's files, by the kinds that take them (`members`, the unit's kinds).
pub fn estimate_unit(
    members: &[&'static dyn Kind],
    unit: &str,
    files: &[EstFile],
) -> (u64, Basis, BTreeMap<String, u64>) {
    let mut total = PER_BUNDLE;
    let mut basis = Basis::Computed;
    let mut by_kind: BTreeMap<String, u64> = BTreeMap::new();
    for f in files {
        // Kinds that share a file by chunks each answer for the file as a whole; the largest answer stands.
        let best = members
            .iter()
            .filter(|k| k.scope().matches_file(f.path))
            .map(|k| (k.name(), k.estimate(unit, f)))
            .max_by_key(|(_, g)| g.bytes);
        let (name, g) = best.unwrap_or(("kept", Growth { bytes: f.size + PER_FILE, basis: Basis::Computed }));
        total += g.bytes;
        basis = basis.max(g.basis);
        *by_kind.entry(name.to_string()).or_default() += g.bytes;
    }
    (total, basis, by_kind)
}

/// The estimate for the units of `set` that `todo` names (unit, kinds of the run) with the bundles' current sizes.
pub fn estimate_units(
    rec: &Record,
    todo: &[(String, Vec<&'static dyn Kind>)],
    threads: usize,
) -> Result<Estimate, Refusal> {
    let mut e = Estimate::default();
    let mut olds = Vec::new();
    for (unit, members) in todo {
        let files: Vec<EstFile> = rec
            .scan
            .files
            .iter()
            .filter(|f| import::unit_of(&f.path) == *unit)
            .map(|f| EstFile { path: &f.path, size: f.size })
            .collect();
        if rec.units.get(unit).is_none() {
            return Err(lay3(format!("no unit {unit}")));
        }
        let old = rec.bundles.get(unit).map_or(0, |b| b.0);
        let (new, basis, by_kind) = estimate_unit(members, unit, &files);
        let label = members.iter().map(|k| k.name()).collect::<Vec<_>>().join("+");
        let row = e.by_kind.entry(label).or_default();
        row.0 += 1;
        row.1 += old;
        row.2 += new;
        e.old += old;
        e.new += new;
        e.growth += new.saturating_sub(old);
        e.basis = Some(e.basis.map_or(basis, |b| b.max(basis)));
        olds.push(old);
        e.units.push(UnitEstimate { unit: unit.clone(), old, new, basis, by_kind });
    }
    olds.sort_unstable_by(|a, b| b.cmp(a));
    let inflight: u64 = olds.iter().take(threads.max(1)).sum();
    e.peak = e.growth + inflight + (1 << 20);
    Ok(e)
}

/// "20.5 GB", "480 MB": the import's wording (`import.rs`, IMP.2).
pub fn size_text(b: u64) -> String {
    import::mib(b)
}

/// The refusal when `need` bytes are wanted and `free` are there: the import's words (IMP.2).
pub fn no_space(what: &str, need: u64, free: u64, set: &Path) -> Refusal {
    let mut probe = set.to_path_buf();
    while !probe.exists() && probe.pop() {}
    Refusal::new(
        Rule::Imp2,
        format!("{what} needs {}, {} free on {}", size_text(need), size_text(free), probe.display()),
    )
}

/// Whether an I/O error says the disk is full.
pub fn is_disk_full(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::StorageFull
        || matches!(e.raw_os_error(), Some(28) /* ENOSPC */ | Some(112) /* ERROR_DISK_FULL */ | Some(39))
}

/// A write error as a refusal: a full disk is IMP.2 (the run stops, nothing half-written stays), anything else the
/// importer's "cannot write".
pub fn write_err(path: &Path, e: std::io::Error) -> Refusal {
    if is_disk_full(&e) {
        let mut probe = path.to_path_buf();
        while !probe.exists() && probe.pop() {}
        let free =
            ob_core::platform::fs::free_space(&probe).map_or(String::new(), |f| format!(", {} free", size_text(f)));
        Refusal::new(
            Rule::Imp2,
            format!("the disk ran full while writing {}{free} on {}", path.display(), probe.display()),
        )
    } else {
        import::io_err("cannot write", path, e)
    }
}

/// Whether a unit of kind `name` (a composite's name joins its kinds with `+`) is in the run the filters ask for:
/// the same test [`super::graduate`] applies. Empty filters take everything.
pub fn selected(unit: &str, name: &str, only_kinds: &[String], only_units: &[String]) -> bool {
    (only_kinds.is_empty() || name.split('+').any(|n| only_kinds.iter().any(|k| k == n)))
        && (only_units.is_empty() || only_units.iter().any(|u| u == unit))
}

/// The estimate for what [`super::plan`] says is to do in `set` (units to graduate or re-derive), limited to the
/// kinds and units the filters name, as `graduate` limits its run.
pub fn plan_estimate(
    set: &Path,
    kinds: &[&'static dyn Kind],
    threads: usize,
    only_kinds: &[String],
    only_units: &[String],
) -> Result<Estimate, Refusal> {
    let rec = import::read_record(set)?;
    let todo: Vec<(String, Vec<&'static dyn Kind>)> = super::plan(set, kinds)?
        .into_iter()
        .filter_map(|(u, s)| match s {
            super::Step::Graduate { kind } | super::Step::Regraduate { kind, .. }
                if selected(&u, kind, only_kinds, only_units) =>
            {
                let m = multi::members(kinds, &u);
                Some((u, m))
            }
            _ => None,
        })
        .collect();
    estimate_units(&rec, &todo, threads)
}

/// One unit's estimate against the bundle that exists (`actual_set` holds the graduated bundles, `record_set` the
/// record whose source files the estimate reads; both may be one set).
#[derive(Clone, Debug)]
pub struct Compared {
    pub unit: String,
    pub kinds: String,
    pub estimate: u64,
    pub actual: u64,
}

/// Compares the estimate of every unit a registered kind takes with the size of that unit's bundle in `actual_set`.
pub fn compare(record_set: &Path, actual_set: &Path, kinds: &[&'static dyn Kind]) -> Result<Vec<Compared>, Refusal> {
    let rec = import::read_record(record_set)?;
    let mut out = Vec::new();
    for unit in rec.units.keys() {
        let members = multi::members(kinds, unit);
        if members.is_empty() {
            continue;
        }
        let files: Vec<EstFile> = rec
            .scan
            .files
            .iter()
            .filter(|f| import::unit_of(&f.path) == *unit)
            .map(|f| EstFile { path: &f.path, size: f.size })
            .collect();
        let (est, ..) = estimate_unit(&members, unit, &files);
        let p = actual_set.join("bundles").join(format!("{unit}.obz"));
        let actual = std::fs::metadata(&p).map_err(|e| import::io_err("cannot read", &p, e))?.len();
        let kinds = members.iter().map(|k| k.name()).collect::<Vec<_>>().join("+");
        out.push(Compared { unit: unit.clone(), kinds, estimate: est, actual });
    }
    Ok(out)
}
