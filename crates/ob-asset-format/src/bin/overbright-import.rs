//! `overbright-import`: the one-time import of the player's own copy of the game into an Overbright base set
//! (docs/modding/asset-format/import.md §9). A console program: the launcher runs it as a child and reads its
//! `key=value` lines; other lines are for people.
//!
//! ```text
//! overbright-import import [--game <dir>] [--base <dir>] [--force]
//! overbright-import verify [--base <dir>] [--id <id>]
//! overbright-import repair [--game <dir>] [--base <dir>] [--id <id>]
//! overbright-import fingerprint [--game <dir>] [--manifest]
//! overbright-import plan [--base <dir>] [--id <id>]
//! overbright-import graduate [--base <dir>] [--id <id>] [--kind <name>]... [--unit <name>]... [--cook]
//! overbright-import cook [--base <dir>] [--id <id>]
//! overbright-import bench-unit --set <dir> --unit <name> [--json <file>] [--trace <file>]
//! ```
//!
//! `--game` defaults to `NFSU2_ROOT`; `--base` to the `base` folder in Overbright's own folder. The game folder is
//! only ever read.

use ob_asset_format::import::{self, Edition, Options, Outcome, Verdict};
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: overbright-import import|verify|repair|fingerprint|plan|estimate|graduate|cook|bench-unit [--game <dir>] [--base <dir>] [--id <id>] [--force] [--manifest] [--kind <name>] [--without-kind <name>] [--unit <name>] [--cook] [--against <set>]";

fn main() {
    std::process::exit(run(std::env::args().skip(1).collect()));
}

fn line(l: &str) {
    println!("{l}");
}

fn print_estimate(set: &std::path::Path, e: &ob_asset_format::graduate::estimate::Estimate) {
    use ob_asset_format::graduate::estimate::size_text;
    // Per kind: the new-bundle bytes of the files the kind answered for (a unit of several kinds splits by file).
    let mut per: std::collections::BTreeMap<&str, (usize, u64)> = Default::default();
    for u in &e.units {
        for (k, b) in &u.by_kind {
            let r = per.entry(k).or_default();
            r.0 += 1;
            r.1 += b;
        }
    }
    for (k, (n, b)) in &per {
        line(&format!("estimate_kind={k} units={n} after={}", size_text(*b)));
    }
    let free = ob_core::platform::fs::free_space(set).map_or("unknown".to_string(), size_text);
    line(&format!(
        "estimate_total now={} after={} growth={} needs={} free={free} basis={:?}",
        size_text(e.old),
        size_text(e.new),
        size_text(e.growth),
        size_text(e.peak),
        e.basis
    ));
}

fn fail(msg: impl std::fmt::Display) -> i32 {
    println!("error={msg}");
    println!("ok=0");
    1
}

fn run(argv: Vec<String>) -> i32 {
    if argv.first().map(String::as_str) == Some("--version") {
        println!("{} importer", ob_core::build_info::version_line());
        return 0;
    }
    let mut verb = None;
    let (mut game, mut base, mut id) = (None, None, None);
    let (mut force, mut manifest, mut cook) = (false, false, false);
    let (mut only_kinds, mut only_units, mut without_kinds) = (Vec::new(), Vec::new(), Vec::<String>::new());
    let (mut set, mut json, mut trace): (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>) = (None, None, None);
    let mut against: Option<PathBuf> = None;
    let mut it = argv.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--game" => game = it.next().map(PathBuf::from),
            "--base" => base = it.next().map(PathBuf::from),
            "--id" => id = it.next(),
            "--force" => force = true,
            "--cook" => cook = true,
            "--set" => set = it.next().map(PathBuf::from),
            "--against" => against = it.next().map(PathBuf::from),
            "--json" => json = it.next().map(PathBuf::from),
            "--trace" => trace = it.next().map(PathBuf::from),
            "--kind" => only_kinds.extend(it.next()),
            "--unit" => only_units.extend(it.next()),
            "--without-kind" => without_kinds.extend(it.next()),
            "--manifest" => manifest = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return 0;
            }
            v if verb.is_none() && !v.starts_with('-') => verb = Some(v.to_string()),
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
    }
    let game = game.or_else(|| std::env::var_os("NFSU2_ROOT").map(PathBuf::from));
    let base = base.unwrap_or_else(|| ob_core::platform::dirs::app().join("base"));
    let need_game = || game.clone().ok_or("no game folder: pass --game <dir> or set NFSU2_ROOT");
    match verb.as_deref() {
        Some("import") => {
            let game = match need_game() {
                Ok(g) => g,
                Err(e) => return fail(e),
            };
            // A killed run leaves the staging folder and its journal; the next run resumes.
            let opt = Options { force, ..Options::default() };
            match import::import(&game, &base, &opt, &line) {
                Ok(Outcome::Done { .. }) => {
                    line("ok=1");
                    0
                }
                Ok(Outcome::Stopped { units_done, units, .. }) => {
                    fail(format!("stopped after {units_done} of {units} units; run again to resume"))
                }
                Err(r) => fail(r),
            }
        }
        Some("verify") | Some("repair") => {
            let set = match set_dir(&base, id.as_deref()) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            let threads = Options::default().threads;
            if verb.as_deref() == Some("verify") {
                return match import::verify(&set, threads, &line) {
                    Ok(d) if d.is_empty() => {
                        line("ok=1");
                        0
                    }
                    Ok(d) => {
                        for (u, r) in &d {
                            line(&format!("damaged={u} {r}"));
                        }
                        fail(format!(
                            "{} damaged unit(s); `overbright-import repair` rebuilds them from the game folder",
                            d.len()
                        ))
                    }
                    Err(r) => fail(r),
                };
            }
            let game = match need_game() {
                Ok(g) => g,
                Err(e) => return fail(e),
            };
            match import::repair(&set, &game, &Options::default(), &line) {
                Ok(_) => {
                    line("ok=1");
                    0
                }
                Err(r) => fail(r),
            }
        }
        Some("plan") | Some("graduate") | Some("cook") => {
            let set = match set_dir(&base, id.as_deref()) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            // `--without-kind <name>` leaves a kind out of the run: the set a kind's load-speed gate measures against
            // (`scripts/checks/loadgate.sh`, scene `unit`) is graduated without it.
            let mut kinds = ob_asset_format::graduate::builtin();
            kinds.retain(|k| !without_kinds.iter().any(|w| w == k.name()));
            if verb.as_deref() == Some("plan") {
                return match ob_asset_format::graduate::plan(&set, &kinds) {
                    Ok(p) => {
                        for (unit, step) in p {
                            // `--kind` and `--unit` limit the list as they limit a graduation.
                            let name = match &step {
                                ob_asset_format::graduate::Step::Graduate { kind }
                                | ob_asset_format::graduate::Step::Regraduate { kind, .. }
                                | ob_asset_format::graduate::Step::Current { kind } => (*kind).to_string(),
                                ob_asset_format::graduate::Step::Unknown { kind } => kind.clone(),
                                _ => String::new(),
                            };
                            if (only_kinds.is_empty() && only_units.is_empty())
                                || ob_asset_format::graduate::estimate::selected(&unit, &name, &only_kinds, &only_units)
                            {
                                line(&format!("unit={unit} {step:?}"));
                                if let ob_asset_format::graduate::Step::Regraduate { from, to, .. } = &step {
                                    line(&format!(
                                        "note={unit}: written by an older decoder (version {from}, now {to}); it stays readable as it is, and `graduate` re-derives it from the set's own open files (no game folder needed)"
                                    ));
                                }
                            }
                        }
                        // What the graduation would write, and what the disk must have (import.md §10).
                        let threads = ob_asset_format::graduate::GradOptions::default().threads;
                        match ob_asset_format::graduate::estimate::plan_estimate(&set, &kinds, threads, &only_kinds, &only_units) {
                            Ok(e) => print_estimate(&set, &e),
                            Err(r) => return fail(r),
                        }
                        line("ok=1");
                        0
                    }
                    Err(r) => fail(r),
                };
            }
            let cook_all = |kinds: &[&'static dyn ob_asset_format::graduate::Kind]| -> Result<(), String> {
                let Some(dir) = ob_core::platform::dirs::cache() else { return Err("no cache folder".into()) };
                let store = ob_asset_format::cooked::CookedStore::new(dir.join("cooked"));
                let (cooked, hits) = ob_asset_format::cooked::cook_set(
                    &set,
                    &store,
                    kinds,
                    ob_asset_format::cooked::Target::Desktop,
                    &line,
                )
                .map_err(|r| r.to_string())?;
                line(&format!("cooked={} already={}", cooked.len(), hits.len()));
                Ok(())
            };
            if verb.as_deref() == Some("cook") {
                return match cook_all(&kinds) {
                    Ok(()) => {
                        line("ok=1");
                        0
                    }
                    Err(e) => fail(e),
                };
            }
            let opt = ob_asset_format::graduate::GradOptions {
                kinds: kinds.clone(),
                only_kinds,
                only_units,
                ..Default::default()
            };
            match ob_asset_format::graduate::graduate(&set, &opt, &line) {
                Ok(rep) if rep.failed.is_empty() => {
                    line(&format!("graduated={} skipped={}", rep.graduated.len(), rep.skipped));
                    if cook && let Err(e) = cook_all(&kinds) {
                        return fail(e);
                    }
                    line("ok=1");
                    0
                }
                Ok(rep) => {
                    for (u, r) in &rep.failed {
                        line(&format!("failed={u} {r}"));
                    }
                    fail(format!("{} unit(s) did not pass their proof and stay as they were", rep.failed.len()))
                }
                Err(r) => fail(r),
            }
        }
        Some("estimate") => {
            // The estimate against a fully graduated set: `--set <set with the record> --against <graduated set>`
            // (the same folder for one set). Sizes only; nothing is read of the bundles' content.
            let (Some(rs), Some(a)) = (set.clone(), against.clone().or_else(|| set.clone())) else {
                return fail("estimate needs --set <dir> and --against <dir>");
            };
            let mut kinds = ob_asset_format::graduate::builtin();
            kinds.retain(|k| !without_kinds.iter().any(|w| w == k.name()));
            match ob_asset_format::graduate::estimate::compare(&rs, &a, &kinds) {
                Ok(rows) => {
                    let (mut e, mut t) = (0u64, 0u64);
                    for c in &rows {
                        line(&format!("unit={} estimate={} actual={} kinds={}", c.unit, c.estimate, c.actual, c.kinds));
                        e += c.estimate;
                        t += c.actual;
                    }
                    line(&format!("estimate_total={e} actual_total={t} ratio={:.3}", e as f64 / t.max(1) as f64));
                    line("ok=1");
                    0
                }
                Err(r) => fail(r),
            }
        }
        Some("bench-unit") => {
            // The load-speed gate's run (scripts/checks/loadgate.sh, scene `unit`): one timed load of one unit.
            let (Some(set), Some(unit)) = (set.clone(), only_units.first().cloned()) else {
                return fail("bench-unit needs --set <dir> and --unit <name>");
            };
            match ob_asset_format::graduate::bench_unit(&set, &unit, &ob_asset_format::graduate::builtin()) {
                Ok(r) => {
                    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
                    println!(
                        "asset layer: {}: unit {unit} ({}) from base set, {}",
                        r.set_id,
                        r.kind,
                        if r.open_files { "open files" } else { "original encoding" }
                    );
                    println!("bench unit {unit}: open {:.3} ms, load {:.3} ms, model {}", ms(r.open), ms(r.load), r.model);
                    if let Some(j) = &json {
                        let t = format!("{{\"load_ms\": {:.4}, \"first_frame_ms\": 0.0}}\n", ms(r.open + r.load));
                        if let Err(e) = std::fs::write(j, t) {
                            return fail(format!("{}: {e}", j.display()));
                        }
                    }
                    if let Some(t) = &trace {
                        let us = |d: std::time::Duration| d.as_secs_f64() * 1e6;
                        let text = format!(
                            "[\n{{\"name\":\"unit open\",\"ph\":\"X\",\"ts\":0,\"dur\":{:.1}}},\n{{\"name\":\"unit load\",\"ph\":\"X\",\"ts\":{:.1},\"dur\":{:.1}}}\n]\n",
                            us(r.open),
                            us(r.open),
                            us(r.load)
                        );
                        if let Err(e) = std::fs::write(t, text) {
                            return fail(format!("{}: {e}", t.display()));
                        }
                    }
                    line("ok=1");
                    0
                }
                Err(r) => fail(r),
            }
        }
        Some("fingerprint") => {
            let game = match need_game() {
                Ok(g) => g,
                Err(e) => return fail(e),
            };
            let mut scan = match import::scan(&game) {
                Ok(s) => s,
                Err(r) => return fail(r),
            };
            if let Err(r) = import::fingerprint(&mut scan, Options::default().threads, &|_| {}) {
                return fail(r);
            }
            if manifest {
                print!("{}", Edition::manifest_of(&scan));
                return 0;
            }
            let v = Edition::lookup(&scan, &import::editions());
            line(&format!("files={} bytes={}", scan.files.len(), scan.total()));
            line(&format!("identity=sha256:{}", import::hex(&scan.identity().unwrap_or_default())));
            match &v {
                Verdict::Known(e) => line(&format!("edition={} known", e.key)),
                Verdict::Custom { differing } => {
                    line("edition=custom custom");
                    for (p, why) in differing {
                        line(&format!("differs={p} {why}"));
                    }
                }
            }
            line("ok=1");
            0
        }
        _ => {
            eprintln!("{USAGE}");
            2
        }
    }
}

/// The base set to check: `--id`, else `active.txt`, else the only one there.
fn set_dir(base: &Path, id: Option<&str>) -> Result<PathBuf, String> {
    if let Some(id) = id {
        return Ok(base.join(id));
    }
    if let Ok(b) = std::fs::read(base.join("active.txt"))
        && let Ok(Some(id)) = ob_asset_format::order::parse_active(&b)
    {
        return Ok(base.join(id));
    }
    let sets: Vec<PathBuf> = ob_core::dir_order::read_dir(base)
        .map_err(|e| format!("{}: {e}", base.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("import.toml").is_file())
        .collect();
    match sets.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(format!("no base set in {}", base.display())),
        _ => Err(format!("several base sets in {}: pass --id", base.display())),
    }
}
