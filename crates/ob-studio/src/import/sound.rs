//! The sound importer: an engine sound pack of the community's NFSU2 Car Sound Tuner (its `scripts/CarSoundData`
//! tables and the recordings under `SOUND/ENGINE`; docs/modding/community-formats.md, docs/modding/sound-packs.md)
//! brought into the open mod as engine recordings and an engine-sound assignment (docs/modding/asset-format/audio.md
//! §3.3). The pack's tables are read with the reader the game uses for an install of the tuner
//! ([`ob_audio::audio::car::tuner::read_tables`]), so a car gets the recording the tuner would make it play; only a
//! car whose recording differs from the game's own is assigned.
//!
//! What the mod can hold is the recording (a GIN file) and the choice of a recording per car type and engine level.
//! Everything else the pack sets (banks, volumes, rpm ranges and mix points of an engine record, shift patterns,
//! turbos, sweeteners, idle launches) is named in the verdicts as not taken, and so is every recording or car it
//! cannot take, with the reason. The pack's folder is only read; saves and the game folder are never touched.
//!
//! What the path can be: the pack's folder (the one that holds `scripts/`), its `scripts` folder, its
//! `CarSoundData` folder, or any file in it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ob_asset_format::engine_sounds as es;
use ob_audio::audio::car::tuner::{self, Data, Ini};
use ob_audio::audio::engine;

use super::{Failed, Importer, Verdict};
use crate::session::Level;

/// The tuner's tables, one folder each.
const TABLES: [&str; 8] = [
    "CarTypeMapping",
    "CarDataMapping",
    "EngineData",
    "DualGinsu",
    "ShiftPatterns",
    "SweetnerDataSet",
    "TurboDataSet",
    "AccelFromIdle",
];
/// The tables whose files this importer cannot bring in (the mod has no place for them), and what they hold.
const NOT_TAKEN: [(&str, &str); 4] = [
    ("ShiftPatterns", "shift patterns"),
    ("SweetnerDataSet", "shift and sputter sweeteners"),
    ("TurboDataSet", "turbo records"),
    ("AccelFromIdle", "idle launch records"),
];

/// The importer for engine sound packs. `base`: the game's car type names when known (None: read from the game
/// folder when needed; a game that cannot be read stops the import, since a car cannot be told from a name that is
/// not one).
pub struct Sound {
    pub base: Option<Vec<String>>,
}

impl Sound {
    pub fn new() -> Sound {
        Sound { base: None }
    }

    pub fn with_base(base: Vec<String>) -> Sound {
        Sound { base: Some(base) }
    }

    fn base_names(&self) -> Option<Vec<String>> {
        if let Some(b) = &self.base {
            return Some(b.clone());
        }
        let root = ob_assets::qol::setup::game_root()?;
        let v = crate::engine_sounds::car_types(&root);
        (!v.is_empty()).then_some(v)
    }
}

impl Default for Sound {
    fn default() -> Sound {
        Sound::new()
    }
}

fn child(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find_map(|e| e.file_name().to_str()?.eq_ignore_ascii_case(name).then(|| e.path()))
}

fn is_named(p: &Path, name: &str) -> bool {
    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(name))
}

/// The folder that holds a pack's `scripts` folder, when `path` is it, the `scripts` folder, the `CarSoundData`
/// folder or a file below one of them.
fn pack_root(path: &Path) -> Option<PathBuf> {
    let has_data = |d: &Path| child(d, "scripts").and_then(|s| child(&s, "CarSoundData")).is_some_and(|c| c.is_dir());
    if path.is_dir() && has_data(path) {
        return Some(path.to_path_buf());
    }
    if path.is_dir() && is_named(path, "scripts") && child(path, "CarSoundData").is_some_and(|c| c.is_dir()) {
        return path.parent().map(Path::to_path_buf);
    }
    path.ancestors().find(|a| is_named(a, "CarSoundData") && a.is_dir()).and_then(|c| {
        let scripts = c.parent()?;
        (is_named(scripts, "scripts")).then(|| scripts.parent().map(Path::to_path_buf))?
    })
}

/// The recording name of a tuner file name: without the `.gin` the tuner adds.
fn stem(name: &str) -> String {
    let n = name.trim();
    if n.len() > 4 && n[n.len() - 4..].eq_ignore_ascii_case(".gin") {
        n[..n.len() - 4].to_string()
    } else {
        n.to_string()
    }
}

/// What the recording a car plays is, from the tables: (accel, decel when the engine record plays one).
fn plays(d: &Data, row: usize, level: usize) -> (String, Option<String>) {
    let e = &d.engines[d.mapping[row.min(tuner::MAX - 1)][level][0].min(tuner::MAX - 1)];
    let decel = e.rec.hybrid.then(|| stem(d.decels[e.rec.decel.min(tuner::MAX - 1)].gin));
    (stem(e.rec.gin), decel)
}

/// Whether two engine records agree in everything but which recordings they play.
fn same_values(a: &tuner::Engine, b: &tuner::Engine) -> bool {
    let bare = |e: &tuner::Engine| {
        let mut r = e.rec;
        r.gin = "";
        r.hybrid = false;
        r.decel = 0;
        format!(
            "{} {} {} {} {r:?}",
            e.main_bank.to_ascii_lowercase(),
            e.aux_bank.to_ascii_lowercase(),
            e.car_id,
            e.launch
        )
    };
    bare(a) == bare(b)
}

/// A refusal: what and why.
struct Refused {
    what: String,
    why: String,
}

/// A car type's assignment the pack makes: the recordings and the levels.
#[derive(Clone, Debug, PartialEq)]
struct Pick {
    car: String,
    accel: String,
    decel: Option<String>,
    levels: Vec<u8>,
}

/// A recording to bring in.
struct Take {
    name: String,
    gin: Vec<u8>,
    op: es::Op,
}

struct Plan {
    /// The verdicts that always show (what was found).
    found: Vec<Verdict>,
    takes: Vec<Take>,
    picks: Vec<Pick>,
    refused: Vec<Refused>,
    /// Recordings the mod has already, as the pack has them (the assignments use them).
    reused: Vec<String>,
    /// Things the assignments do not carry, named once.
    dropped: Vec<String>,
    /// What stops the import.
    errors: Vec<String>,
}

fn decel_same_names(a: &Option<String>, b: &Option<String>) -> bool {
    a.as_deref().map(str::to_ascii_lowercase) == b.as_deref().map(str::to_ascii_lowercase)
}

/// The recordings the game has: every accel and decel recording its engine tables name.
fn game_recording_names() -> Vec<String> {
    let native = tuner::builtin();
    engine::GINS
        .iter()
        .map(|g| format!("GIN_{g}"))
        .chain(native.engines.iter().map(|e| stem(e.rec.gin)))
        .chain(native.decels.iter().map(|d| stem(d.gin)))
        .collect()
}

/// The pack's tables read, and what is taken from them.
fn plan(pack: &Path, mod_dir: &Path, base: Option<Vec<String>>) -> Plan {
    let mut p = Plan {
        found: Vec::new(),
        takes: Vec::new(),
        picks: Vec::new(),
        refused: Vec::new(),
        reused: Vec::new(),
        dropped: Vec::new(),
        errors: Vec::new(),
    };
    let Some(root) = pack_root(pack) else {
        p.errors.push("This is not a Car Sound Tuner pack: no scripts/CarSoundData folder".into());
        return p;
    };
    let data_dir = child(&root, "scripts").and_then(|s| child(&s, "CarSoundData")).unwrap_or_else(|| root.clone());
    let mut files: BTreeMap<&str, Vec<PathBuf>> = BTreeMap::new();
    for t in TABLES {
        let mut v: Vec<PathBuf> = child(&data_dir, t)
            .and_then(|d| std::fs::read_dir(d).ok())
            .map(|d| {
                d.flatten()
                    .map(|e| e.path())
                    .filter(|f| f.is_file() && f.extension().is_some_and(|x| x.eq_ignore_ascii_case("ini")))
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        files.insert(t, v);
    }
    let total: usize = files.values().map(Vec::len).sum();
    if total == 0 {
        p.errors.push("scripts/CarSoundData holds no ini files of the tuner".into());
        return p;
    }
    p.found.push(Verdict::new(
        Level::Info,
        format!("Car Sound Tuner pack: {total} ini files ({} car mappings)", files["CarTypeMapping"].len()),
    ));
    // The pack's own off switch is the plugin's, not the mod's: named, not obeyed.
    if let Some(s) = child(&child(&root, "scripts").unwrap_or_default(), "NFSU2CarSoundTunerSettings.ini")
        && let Ok(b) = std::fs::read(&s)
        && Ini::parse(&b).int("Main", "EnableCarSoundTuner", 1) != 1
    {
        p.found
            .push(Verdict::new(Level::Warning, "The pack's settings switch the tuner off; its files are read anyway"));
    }
    // Keys the tuner does not read.
    let mut odd = Vec::new();
    for (t, list) in &files {
        for f in list {
            if let Ok(b) = std::fs::read(f) {
                for (s, k) in Ini::parse(&b).unknown(t) {
                    odd.push(format!("{t}/{}: [{s}] {k}", f.file_name().and_then(|n| n.to_str()).unwrap_or("?")));
                }
            }
        }
    }
    if !odd.is_empty() {
        p.refused.push(Refused {
            what: format!("{} keys ({})", odd.len(), odd.iter().take(2).cloned().collect::<Vec<_>>().join("; ")),
            why: "the tuner does not read them either".into(),
        });
    }
    let Some(names) = base else {
        p.errors
            .push("The game's car list is not available, so a car cannot be told from a name that is not one".into());
        return p;
    };
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let pack_data = tuner::read_tables(&root, &refs);
    let native = tuner::builtin();
    // Pack car mappings naming a car the game does not have.
    for f in &files["CarTypeMapping"] {
        let n = f.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        if !names.iter().any(|b| b.eq_ignore_ascii_case(n)) {
            p.refused.push(Refused {
                what: format!("the mapping of {n}"),
                why: "the game has no car of that name; the mod's added cars take their sound from the car they copy"
                    .into(),
            });
        }
    }
    // What each car plays, against what the game plays.
    let mut values_differ = 0usize;
    let mut hybrid_differs: Vec<String> = Vec::new();
    let mut wanted: BTreeMap<String, Vec<(String, u8, Option<String>)>> = BTreeMap::new();
    for (t, car) in names.iter().enumerate() {
        let row_native = engine::sound_index(t);
        let row = pack_data.types.get(t).copied().flatten().unwrap_or(row_native);
        let mut by: Vec<((String, Option<String>), Vec<u8>)> = Vec::new();
        for level in 0..es::LEVELS {
            let (acc_p, dec_p) = plays(&pack_data, row, level);
            let (acc_n, dec_n) = plays(&native, row_native, level);
            let e_p = &pack_data.engines[pack_data.mapping[row.min(tuner::MAX - 1)][level][0].min(tuner::MAX - 1)];
            let e_n = &native.engines[native.mapping[row_native.min(tuner::MAX - 1)][level][0].min(tuner::MAX - 1)];
            let hybrid_same = e_p.rec.hybrid == e_n.rec.hybrid;
            if !hybrid_same && !hybrid_differs.contains(car) {
                // The car's own engine record decides whether a decel recording plays at all.
                hybrid_differs.push(car.clone());
            }
            let decel_same = !hybrid_same || decel_same_names(&dec_p, &dec_n);
            if !same_values(e_p, e_n) {
                values_differ += 1;
            }
            if acc_p.eq_ignore_ascii_case(&acc_n) && decel_same {
                continue;
            }
            // The decel is named only when the car's engine record plays one and the pack changes it.
            let key = (acc_p, if hybrid_same && !decel_same { dec_p } else { None });
            match by.iter_mut().find(|(k, _)| *k == key) {
                Some((_, l)) => l.push(level as u8),
                None => by.push((key, vec![level as u8])),
            }
        }
        for ((acc, dec), levels) in by {
            for l in &levels {
                wanted.entry(acc.clone()).or_default().push((car.clone(), *l, dec.clone()));
            }
            p.picks.push(Pick { car: car.clone(), accel: acc, decel: dec, levels });
        }
    }
    if values_differ > 0 {
        p.dropped.push("the engine records' banks, volumes, rpm ranges and mix points".into());
    }
    for (t, what) in NOT_TAKEN {
        if !files[t].is_empty() {
            p.dropped.push(format!("{what} ({} files)", files[t].len()));
        }
    }
    for car in &hybrid_differs {
        p.refused.push(Refused {
            what: format!("{car}'s deceleration recording"),
            why: "the car's own engine record decides whether one plays; the accel recording is taken".into(),
        });
    }
    // The banks of the pack.
    let engine_dir = child(&root, "SOUND").and_then(|s| child(&s, "ENGINE"));
    let banks: usize = engine_dir
        .as_ref()
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|d| d.flatten().filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("abk"))).count())
        .unwrap_or(0);
    if banks > 0 {
        p.dropped.push(format!("sound banks ({banks} .abk files)"));
    }
    // Recordings: each name an assignment needs.
    let game = game_recording_names();
    let in_game = |n: &str| game.iter().any(|g| g.eq_ignore_ascii_case(n));
    let (loaded, _) = es::load(&[(String::new(), mod_dir.to_path_buf())]);
    let mut usable: BTreeMap<String, bool> = BTreeMap::new();
    let mut needs: Vec<String> =
        p.picks.iter().flat_map(|k| std::iter::once(k.accel.clone()).chain(k.decel.clone())).collect();
    needs.sort_by_key(|n| n.to_ascii_lowercase());
    needs.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    for n in needs {
        let mut why: Option<String> = None;
        if !es::is_recording_name(&n) {
            why = Some("not a name of 1-63 letters, digits and _".into());
        } else if let Some(file) = engine_dir.as_ref().and_then(|d| child(d, &format!("{n}.gin"))) {
            match std::fs::read(&file) {
                Err(e) => why = Some(format!("does not read: {e}")),
                Ok(gin) => match es::gin_header(&gin) {
                    Err(e) => why = Some(format!("is not a recording the game reads: {e}")),
                    Ok(_) => {
                        let mine = loaded.recording(&n).map(|r| r.2.clone()).or_else(|| {
                            let t = mod_dir.join(es::RECORDINGS_DIR).join(format!("{n}.toml"));
                            t.exists().then(|| mod_dir.join(es::RECORDINGS_DIR).join(format!("{n}.gin")))
                        });
                        if let Some(own) = mine {
                            if std::fs::read(&own).is_ok_and(|b| b == gin) {
                                p.reused.push(n.clone());
                            } else {
                                why = Some(
                                    "the mod has a recording of this name already; nothing is written over it".into(),
                                );
                            }
                        } else if p.takes.iter().all(|t| !t.name.eq_ignore_ascii_case(&n)) {
                            let op = if in_game(&n) { es::Op::Replace } else { es::Op::Add };
                            p.takes.push(Take { name: n.clone(), gin, op });
                        }
                    }
                },
            }
        } else if !in_game(&n) && loaded.recording(&n).is_none() {
            why = Some("is not in the pack's SOUND/ENGINE and the game has no recording of this name".into());
        }
        if let Some(w) = &why {
            p.refused.push(Refused { what: format!("recording {n}"), why: w.clone() });
        }
        usable.insert(n.to_ascii_lowercase(), why.is_none());
    }
    // Assignments: only those whose recordings are usable, and not over the mod's own.
    let existing = match std::fs::read(mod_dir.join(es::ASSIGNMENT_FILE)) {
        Ok(b) => match es::parse_assignment(&b) {
            Ok(f) => f,
            Err(e) => {
                p.errors.push(format!("The mod's {} does not read: {e}", es::ASSIGNMENT_FILE));
                es::AssignmentFile::default()
            }
        },
        Err(_) => es::AssignmentFile::default(),
    };
    let ok = |n: &str| usable.get(&n.to_ascii_lowercase()).copied().unwrap_or(false);
    let mut keep = Vec::new();
    for k in std::mem::take(&mut p.picks) {
        if !ok(&k.accel) || k.decel.as_deref().is_some_and(|d| !ok(d)) {
            p.refused.push(Refused {
                what: format!("{} (levels {})", k.car, join(&k.levels)),
                why: "a recording it plays cannot be taken".into(),
            });
            continue;
        }
        let (free, taken): (Vec<u8>, Vec<u8>) = k
            .levels
            .iter()
            .partition(|l| !existing.cars.iter().any(|a| a.car.eq_ignore_ascii_case(&k.car) && a.levels.contains(l)));
        if !taken.is_empty() {
            p.refused.push(Refused {
                what: format!("{} (levels {})", k.car, join(&taken)),
                why: "the mod assigns a recording to them already".into(),
            });
        }
        if !free.is_empty() {
            keep.push(Pick { levels: free, ..k });
        }
    }
    p.picks = keep;
    // Recordings only an assignment that was refused needed are not brought in.
    let used: Vec<String> =
        p.picks.iter().flat_map(|k| std::iter::once(k.accel.clone()).chain(k.decel.clone())).collect();
    p.takes.retain(|t| used.iter().any(|u| u.eq_ignore_ascii_case(&t.name)));
    if p.picks.is_empty() {
        p.errors.push("Nothing in the pack can be taken: no car plays a recording that differs from the game's".into());
    }
    p
}

fn join(levels: &[u8]) -> String {
    levels.iter().map(u8::to_string).collect::<Vec<_>>().join(", ")
}

/// Refusals as verdict lines: those with one reason in one line, the names after it.
fn refusal_lines(refused: &[Refused]) -> Vec<Verdict> {
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    for r in refused {
        match groups.iter_mut().find(|(w, _)| *w == r.why) {
            Some((_, v)) => v.push(&r.what),
            None => groups.push((&r.why, vec![&r.what])),
        }
    }
    groups
        .into_iter()
        .map(|(why, what)| {
            let shown: Vec<&str> = what.iter().take(3).copied().collect();
            let more = if what.len() > 3 { format!(" and {} more", what.len() - 3) } else { String::new() };
            Verdict::new(Level::Warning, format!("Not taken: {}{more}: {why}", shown.join(", ")))
        })
        .collect()
}

impl Importer for Sound {
    fn name(&self) -> &'static str {
        "Sound pack"
    }

    fn detect(&self, file: &Path) -> bool {
        pack_root(file).is_some()
    }

    fn verdicts(&self, file: &Path, mod_dir: &Path) -> Vec<Verdict> {
        let p = plan(file, mod_dir, self.base_names());
        let mut v = p.found;
        v.extend(p.errors.iter().map(|e| Verdict::new(Level::Error, e.clone())));
        if p.errors.is_empty() {
            let mut cars: Vec<&str> = p.picks.iter().map(|k| k.car.as_str()).collect();
            cars.dedup();
            v.push(Verdict::new(
                Level::Info,
                format!(
                    "Takes {} recordings and gives {} car types a recording of the pack ({})",
                    p.takes.len() + p.reused.len(),
                    cars.len(),
                    cars.iter().take(6).copied().collect::<Vec<_>>().join(", ")
                ),
            ));
            for t in &p.takes {
                if t.op == es::Op::Replace {
                    v.push(Verdict::new(
                        Level::Warning,
                        format!("{} replaces the game's recording of that name for every car that plays it", t.name),
                    ));
                }
            }
            if !p.reused.is_empty() {
                v.push(Verdict::new(Level::Info, format!("The mod has {} already, the same", p.reused.join(", "))));
            }
            v.push(Verdict::new(
                Level::Info,
                format!("Goes in {}/ and {} of the mod", es::RECORDINGS_DIR, es::ASSIGNMENT_FILE),
            ));
        }
        v.extend(refusal_lines(&p.refused));
        if !p.dropped.is_empty() {
            v.push(Verdict::new(
                Level::Warning,
                format!("Not taken, the mod has no place for it: {}", p.dropped.join("; ")),
            ));
        }
        v.push(Verdict::new(Level::Info, "Saves and the game folder are not touched; the pack's files are only read"));
        v.sort_by_key(|x| std::cmp::Reverse(x.level));
        v
    }

    fn import(&self, file: &Path, mod_dir: &Path) -> Result<Vec<PathBuf>, Failed> {
        let p = plan(file, mod_dir, self.base_names());
        if !p.errors.is_empty() {
            return Err(Failed::Disk("the pack did not pass its checks".into()));
        }
        for t in &p.takes {
            let rec = mod_dir.join(es::RECORDINGS_DIR).join(format!("{}.toml", t.name));
            if rec.exists() {
                return Err(Failed::Exists(rec));
            }
            let gin = rec.with_extension("gin");
            if gin.exists() {
                return Err(Failed::Exists(gin));
            }
        }
        let assign_path = mod_dir.join(es::ASSIGNMENT_FILE);
        let before = std::fs::read(&assign_path).ok();
        let mut written: Vec<PathBuf> = Vec::new();
        let result = (|| -> Result<(), String> {
            for t in &p.takes {
                crate::engine_sounds::add(mod_dir, &t.name, &t.gin, t.op)?;
                written.push(Path::new(es::RECORDINGS_DIR).join(format!("{}.gin", t.name)));
                written.push(Path::new(es::RECORDINGS_DIR).join(format!("{}.toml", t.name)));
            }
            for k in &p.picks {
                crate::engine_sounds::assign(mod_dir, &k.car, &k.levels, Some(&k.accel), k.decel.as_deref())?;
            }
            written.push(PathBuf::from(es::ASSIGNMENT_FILE));
            Ok(())
        })();
        if let Err(e) = result {
            for w in &written {
                if w.as_path() != Path::new(es::ASSIGNMENT_FILE) {
                    let _ = std::fs::remove_file(mod_dir.join(w));
                }
            }
            match before {
                Some(b) => {
                    let _ = std::fs::write(&assign_path, b);
                }
                None => {
                    let _ = std::fs::remove_file(&assign_path);
                }
            }
            return Err(Failed::Disk(e));
        }
        Ok(written)
    }
}

#[cfg(test)]
mod tests;
