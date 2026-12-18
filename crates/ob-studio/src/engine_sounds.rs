//! Engine sounds in Studio (docs/modding/studio.md "Engine sounds"; the format: docs/modding/asset-format/audio.md
//! §3.3): the engine recordings of the game and of the open mod with the cars that play them, the sound bench (an
//! rpm sweep through the game's own granular player, written as a WAV or played on a click), and the assignment of a
//! recording to a car type in the mod's `audio/engine/assign.toml`. The Browser's Engine sounds chip, `engine list`,
//! `engine sweep`, `engine add` and `engine assign` read and write through here.
//!
//! The sweep is what the engine's accel layer plays: the recording's own rate, the rpm aimed at block by block
//! (0x467230, 60 ms glides as the game's engine voice) and filled by `Granular::fill` (0x466D30). The volume chain,
//! the bank layers and the mixer are not in it.

use std::path::{Path, PathBuf};

use ob_asset_format::engine_sounds as es;
use ob_audio::audio::gin::{Gin, Granular};

/// Where a recording comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum From {
    /// The game folder's `SOUND/ENGINE/<name>.gin`.
    Game(PathBuf),
    /// The open mod's `audio/engine/recordings/<name>.toml` and its payload (a GIN, or a FLAC with the TOML
    /// file's tables).
    Mod(PathBuf, Box<es::Recording>),
}

/// One recording, as the Browser lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    /// The name (the file name without `.gin`).
    pub name: String,
    pub from: From,
    pub header: es::GinHeader,
    /// The car types that play it as their accel layer: (car type name, engine level), the executable's choice.
    pub used_by: Vec<(String, u8)>,
    /// The car types the mod assigns it to (car type name, engine level).
    pub assigned: Vec<(String, u8)>,
}

impl Recording {
    pub fn seconds(&self) -> f32 {
        self.header.frames as f32 / self.header.rate_hz.max(1) as f32
    }

    /// "1100–8200 rpm · 32000 Hz · 3.5 s".
    pub fn describe(&self) -> String {
        format!(
            "{:.0}–{:.0} rpm · {} Hz · {:.1} s · {} cycles",
            self.header.min_rpm,
            self.header.max_rpm,
            self.header.rate_hz,
            self.seconds(),
            self.header.cycle_starts.len().saturating_sub(1)
        )
    }
}

/// The game's car type names by index (GLOBALB's car type table), for the "used by" lists; empty when unreadable.
pub fn car_types(root: &Path) -> Vec<String> {
    ob_core::game_fs::read(root, "GLOBAL/GLOBALB.BUN")
        .ok()
        .and_then(|g| ob_assets::car::car_type_records_original(&g).ok())
        .map(|v| v.into_iter().map(|(n, _)| n).collect())
        .unwrap_or_default()
}

/// The cars the mod in `mod_dir` adds (`cars/added.toml`), each with the type index its engine sound is read at: the car
/// its `engine` names, else the game's car it is a copy of. One whose car the game does not have is left out.
fn added_types(mod_dir: &Path, types: &[String]) -> Vec<(String, usize)> {
    let text = std::fs::read_to_string(mod_dir.join(crate::cars::FILE)).ok();
    let added = crate::cars::read(text.as_deref()).unwrap_or_default();
    let index = |car: &str| types.iter().position(|t| t.eq_ignore_ascii_case(car));
    added
        .cars
        .iter()
        .filter_map(|c| {
            let engine = crate::cars::tables_of(&added, &c.name).engine;
            let at = engine.as_deref().and_then(index).or_else(|| index(&crate::cars::base_of(&added, &c.name)?))?;
            Some((c.name.clone(), at))
        })
        .collect()
}

/// The accel recording (GIN file name) the executable picks for car type `t` at engine `level` (0x459240,
/// 0x7F2230, 0x7F0DE0; without the Car Sound Tuner opt-in).
pub fn native_gin(t: usize, level: usize) -> Option<String> {
    use ob_audio::audio::engine;
    let row = engine::sound_index(t);
    let entry = *engine::LEVELS.get(row)?.get(level)? as usize;
    Some(format!("GIN_{}", engine::GINS.get(entry)?))
}

/// Every recording of the game folder `root` and the mod folder `mod_dir`, by name (a mod's recording of a game
/// name is listed once, as the mod's).
pub fn list(root: Option<&Path>, mod_dir: Option<&Path>) -> Vec<Recording> {
    let mut out: Vec<Recording> = Vec::new();
    let types = root.map(car_types).unwrap_or_default();
    if let Some(root) = root {
        let dir = ob_core::game_fs::path(root, "SOUND/ENGINE");
        let mut files: Vec<PathBuf> =
            std::fs::read_dir(&dir).map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
        files.retain(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("gin")));
        files.sort();
        for p in files {
            let Some(name) = p.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue };
            let Ok(h) = std::fs::read(&p).map_err(|_| ()).and_then(|b| es::gin_header(&b).map_err(|_| ())) else {
                continue;
            };
            out.push(Recording { name, from: From::Game(p), header: h, used_by: Vec::new(), assigned: Vec::new() });
        }
    }
    let mut assignments = Vec::new();
    if let Some(m) = mod_dir {
        let (loaded, _) = es::load(&[(String::new(), m.to_path_buf())]);
        for (_, r, gin) in loaded.recordings {
            out.retain(|o| !o.name.eq_ignore_ascii_case(&r.name));
            out.push(Recording {
                name: r.name.clone(),
                header: r.header.clone(),
                from: From::Mod(gin, Box::new(r)),
                used_by: Vec::new(),
                assigned: Vec::new(),
            });
        }
        assignments = loaded.assignments;
    }
    let added = mod_dir.map(|m| added_types(m, &types)).unwrap_or_default();
    for (t, car) in types.iter().enumerate().chain(added.iter().map(|(car, t)| (*t, car))) {
        for level in 0..es::LEVELS {
            if let Some(g) = native_gin(t, level)
                && let Some(r) = out.iter_mut().find(|r| r.name.eq_ignore_ascii_case(&g))
            {
                r.used_by.push((car.clone(), level as u8));
            }
        }
    }
    for (_, a) in assignments {
        if let Some(r) = out.iter_mut().find(|r| r.name.eq_ignore_ascii_case(&a.accel)) {
            r.assigned.extend(a.levels.iter().map(|&l| (a.car.clone(), l)));
        }
    }
    out.sort_by_key(|r| r.name.to_ascii_lowercase());
    out
}

/// "350Z, 350Z (level 2) …": the cars of a used-by list, a car with every level once.
pub fn cars_words(v: &[(String, u8)]) -> String {
    let mut names: Vec<String> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for (car, _) in v {
        if seen.contains(&car.as_str()) {
            continue;
        }
        seen.push(car);
        let levels: Vec<u8> = v.iter().filter(|x| &x.0 == car).map(|x| x.1).collect();
        names.push(if levels.len() == es::LEVELS {
            car.clone()
        } else {
            format!("{car} (level {})", levels.iter().map(u8::to_string).collect::<Vec<_>>().join(", "))
        });
    }
    names.join(", ")
}

/// The recording's GIN bytes.
/// The recording as the granular player reads it: a GIN parsed, a mod's FLAC decoded with its tables.
pub fn gin_of(r: &Recording) -> Result<Gin, String> {
    if let From::Mod(path, rec) = &r.from
        && rec.format == es::Format::Flac
    {
        let s = ob_assets::engine_sounds::decode_flac(rec, path)?;
        let p = ob_assets::engine_sounds::Payload::Pcm(s.into(), rec.header.clone());
        return Gin::from_payload(&p).ok_or_else(|| format!("{}: the tables do not fit the samples", r.name));
    }
    let b = gin_bytes(r)?;
    es::gin_header(&b).map_err(|e| e.to_string())?;
    Gin::parse(&b).ok_or_else(|| format!("{}: the GIN cannot be read", r.name))
}

pub fn gin_bytes(r: &Recording) -> Result<Vec<u8>, String> {
    let p = match &r.from {
        From::Game(p) | From::Mod(p, _) => p,
    };
    std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// The bench's sweep: `seconds` long from `from_rpm` to `to_rpm` and back down when `back` (the throttle let go),
/// rendered by the granular player at the recording's own rate. Mono 16-bit samples and their rate.
pub fn sweep(gin: &[u8], from_rpm: f32, to_rpm: f32, seconds: f32, back: bool) -> Result<(u32, Vec<i16>), String> {
    es::gin_header(gin).map_err(|e| e.to_string())?;
    let g = Gin::parse(gin).ok_or("the GIN cannot be read")?;
    Ok(sweep_gin(g, from_rpm, to_rpm, seconds, back))
}

/// [`sweep`] of a recording already read ([`gin_of`]).
pub fn sweep_gin(g: Gin, from_rpm: f32, to_rpm: f32, seconds: f32, back: bool) -> (u32, Vec<i16>) {
    let rate = g.rate;
    let mut player = Granular::new(g);
    let block = player.block().max(1);
    let total = ((seconds.clamp(0.5, 120.0) * rate as f32) as usize).max(block);
    let mut out = vec![0i16; total.div_ceil(block) * block];
    let blocks = out.len() / block;
    for (k, chunk) in out.chunks_mut(block).enumerate() {
        let t = k as f32 / blocks.max(1) as f32;
        let x = if back { 1.0 - (2.0 * t - 1.0).abs() } else { t };
        player.set_rpm(from_rpm + (to_rpm - from_rpm) * x, 60.0);
        player.fill(chunk);
    }
    out.truncate(total);
    (rate, out)
}

/// A mono 16-bit WAV file.
pub fn wav(rate: u32, samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut d = Vec::with_capacity(44 + data as usize);
    d.extend_from_slice(b"RIFF");
    d.extend_from_slice(&(36 + data).to_le_bytes());
    d.extend_from_slice(b"WAVEfmt ");
    for v in [16u32, 0x0001_0001, rate, rate * 2, 0x0010_0002] {
        d.extend_from_slice(&v.to_le_bytes());
    }
    d.extend_from_slice(b"data");
    d.extend_from_slice(&data.to_le_bytes());
    samples.iter().for_each(|s| d.extend_from_slice(&s.to_le_bytes()));
    d
}

/// A sweep's loudness over time: RMS (dBFS) of each of `parts` equal parts, the peak and how many samples clip
/// (a look at the sound without listening to it).
pub fn analyse(samples: &[i16], parts: usize) -> (Vec<f32>, i16, usize) {
    let n = parts.max(1);
    let size = samples.len().div_ceil(n).max(1);
    let rms = samples
        .chunks(size)
        .map(|c| {
            let e = c.iter().map(|&s| (f64::from(s) / 32768.0).powi(2)).sum::<f64>() / c.len().max(1) as f64;
            (10.0 * e.max(1e-12).log10()) as f32
        })
        .collect();
    let peak = samples.iter().map(|s| s.saturating_abs()).max().unwrap_or(0);
    let clipped = samples.iter().filter(|&&s| s == i16::MAX || s == i16::MIN).count();
    (rms, peak, clipped)
}

/// The bench's sweep of recording `r` written as `<dir>/<name>-sweep.wav` (from `from` to `upto` rpm and back over
/// `seconds`), with the local-only note when it is the game's recording. The file and the sweep's
/// [`analyse`] in 6 parts.
pub fn write_sweep(
    dir: &Path,
    game_root: Option<&Path>,
    r: &Recording,
    from: f32,
    upto: f32,
    seconds: f32,
) -> Result<(PathBuf, (Vec<f32>, i16, usize), f32), String> {
    crate::browser::gltf::check_target(dir, game_root)?;
    let (rate, samples) = sweep_gin(gin_of(r)?, from, upto, seconds, true);
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let file = dir.join(format!("{}-sweep.wav", r.name));
    ob_core::platform::fs::write_atomic(&file, &wav(rate, &samples), false)
        .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    if matches!(r.from, From::Game(_)) {
        let note = dir.join(crate::browser::gltf::NOTE_FILE);
        ob_core::platform::fs::write_atomic(&note, crate::browser::gltf::NOTE.as_bytes(), false)
            .map_err(|e| format!("cannot write {}: {e}", note.display()))?;
    }
    Ok((file, analyse(&samples, 6), samples.len() as f32 / rate.max(1) as f32))
}

/// The recording named `name` (any case) of a [`list`].
pub fn named<'a>(all: &'a [Recording], name: &str) -> Option<&'a Recording> {
    let name = name.trim();
    let name = name.strip_suffix(".gin").or_else(|| name.strip_suffix(".GIN")).unwrap_or(name);
    all.iter().find(|r| r.name.eq_ignore_ascii_case(name))
}

/// Adds a GIN to the mod as a recording (`op`: `add` for a new name, `replace` for one of the game's): the GIN next
/// to its TOML file in `audio/engine/recordings/`. The logical paths written.
pub fn add(mod_dir: &Path, name: &str, gin: &[u8], op: es::Op) -> Result<Vec<String>, String> {
    let file = format!("{name}.gin");
    let r = es::recording_from_gin(name, op, &file, gin).map_err(|e| e.to_string())?;
    let dir = mod_dir.join(es::RECORDINGS_DIR);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let gin_path = dir.join(&file);
    if gin_path.exists() {
        return Err(format!("{file}: the mod has a file of this name already; nothing is written over it"));
    }
    std::fs::write(&gin_path, gin).map_err(|e| {
        let _ = std::fs::remove_file(&gin_path);
        format!("{file}: {e}")
    })?;
    if let Err(e) = std::fs::write(dir.join(format!("{name}.toml")), es::render_recording(&r)) {
        // The take in progress goes too: no GIN without its TOML.
        let _ = std::fs::remove_file(&gin_path);
        return Err(format!("{name}.toml: {e}"));
    }
    Ok(vec![format!("{}/{file}", es::RECORDINGS_DIR), format!("{}/{name}.toml", es::RECORDINGS_DIR)])
}

/// Assigns the recording `accel` (and `decel`) to car type `car` at `levels` in the mod's assignment file; a line
/// the car had at those levels is replaced. `accel` None takes the car's lines at those levels out (back to the
/// game's choice). The assignment as written.
pub fn assign(
    mod_dir: &Path,
    car: &str,
    levels: &[u8],
    accel: Option<&str>,
    decel: Option<&str>,
) -> Result<es::AssignmentFile, String> {
    let path = mod_dir.join(es::ASSIGNMENT_FILE);
    let mut f = match std::fs::read(&path) {
        Ok(b) => es::parse_assignment(&b).map_err(|e| format!("{}: {e}", es::ASSIGNMENT_FILE))?,
        Err(_) => es::AssignmentFile::default(),
    };
    if levels.is_empty() || levels.iter().any(|&l| usize::from(l) >= es::LEVELS) {
        return Err("engine levels are 0–3".into());
    }
    for a in &mut f.cars {
        if a.car.eq_ignore_ascii_case(car) {
            a.levels.retain(|l| !levels.contains(l));
        }
    }
    f.cars.retain(|a| !a.levels.is_empty());
    if let Some(accel) = accel {
        let mut levels = levels.to_vec();
        levels.sort_unstable();
        levels.dedup();
        f.cars.push(es::Assignment {
            car: car.to_string(),
            levels,
            accel: accel.to_string(),
            decel: decel.map(str::to_string),
        });
    }
    let text = es::render_assignment(&f);
    es::parse_assignment(text.as_bytes()).map_err(|e| e.to_string())?;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    if f.cars.is_empty() {
        let _ = std::fs::remove_file(&path);
    } else {
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", es::ASSIGNMENT_FILE))?;
    }
    Ok(f)
}

/// What adding the GIN `file` as `name` (default the file's name without `.gin`) would add, before anything is written:
/// the recording as the list would say it, or why it is refused.
pub fn check_file(file: &Path, name: Option<&str>) -> Result<String, String> {
    let name = name
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .or_else(|| file.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let gin = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let r = es::recording_from_gin(&name, es::Op::Add, &format!("{name}.gin"), &gin).map_err(|e| e.to_string())?;
    let h = &r.header;
    Ok(format!(
        "{name}: {:.0}–{:.0} rpm · {} Hz · {:.1} s",
        h.min_rpm,
        h.max_rpm,
        h.rate_hz,
        h.frames as f32 / h.rate_hz.max(1) as f32
    ))
}

/// Why an engine edit was refused: what the caller asked for is wrong (`usage`), or the disk or the file is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub usage: bool,
    pub why: String,
}

fn usage(why: impl Into<String>) -> Refused {
    Refused { usage: true, why: why.into() }
}

/// The engine levels typed as `0,2,3`; empty is all four.
pub fn parse_levels(text: &str) -> Result<Vec<u8>, String> {
    if text.trim().is_empty() {
        return Ok((0..es::LEVELS as u8).collect());
    }
    let v: Result<Vec<u8>, _> = text.split(',').map(|x| x.trim().parse::<u8>()).collect();
    match v {
        Ok(v) if v.iter().all(|&l| usize::from(l) < es::LEVELS) => Ok(v),
        _ => Err("numbers 0 to 3, comma-separated".into()),
    }
}

/// What [`add_file`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub name: String,
    /// The name is one of the game's recordings, which the mod's now replaces.
    pub replaces: bool,
    pub files: Vec<String>,
}

/// Adds the GIN file `file` to the mod as a recording named `name` (default the file's name without `.gin`); a name
/// the game has replaces that recording.
pub fn add_file(mod_dir: &Path, all: &[Recording], file: &Path, name: Option<&str>) -> Result<Added, Refused> {
    let name = name
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .or_else(|| file.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let gin = std::fs::read(file).map_err(|e| Refused { usage: false, why: format!("{}: {e}", file.display()) })?;
    let replaces = all.iter().any(|r| matches!(r.from, From::Game(_)) && r.name.eq_ignore_ascii_case(&name));
    let op = if replaces { es::Op::Replace } else { es::Op::Add };
    let files = add(mod_dir, &name, &gin, op).map_err(|why| Refused { usage: false, why })?;
    Ok(Added { name, replaces, files })
}

/// What [`assign_named`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assigned {
    pub car: String,
    pub levels: Vec<u8>,
    pub recording: Option<String>,
    pub decel: Option<String>,
    pub lines: usize,
}

/// The car type the game has, or the mod in `mod_dir` adds, under `car` (any case), as it is spelled there.
pub fn car_named(root: Option<&Path>, mod_dir: &Path, car: &str) -> Result<String, Refused> {
    let mut types = root.map(car_types).unwrap_or_default();
    let added = std::fs::read_to_string(mod_dir.join(crate::cars::FILE)).ok();
    types.extend(crate::cars::read(added.as_deref()).unwrap_or_default().cars.into_iter().map(|c| c.name));
    types
        .iter()
        .find(|t| t.eq_ignore_ascii_case(car))
        .cloned()
        .ok_or_else(|| usage(format!("--car: no car type `{car}` (see `data show --kind car`)")))
}

/// Gives car type `car` the recording `recording` (and `decel`) at the engine `levels` typed as `0,1` (empty: all),
/// checked against the game's car types and the recordings in `all`; no recording takes the car's lines at those
/// levels out.
pub fn assign_named(
    mod_dir: &Path,
    root: Option<&Path>,
    all: &[Recording],
    car: &str,
    levels: &str,
    recording: Option<&str>,
    decel: Option<&str>,
) -> Result<Assigned, Refused> {
    let car = car_named(root, mod_dir, car)?;
    let levels = parse_levels(levels).map_err(|e| usage(format!("--levels: {e}")))?;
    let (rec, decel) = (recording.filter(|r| !r.is_empty()), decel.filter(|r| !r.is_empty()));
    for r in rec.iter().chain(decel.iter()) {
        if named(all, r).is_none() {
            return Err(usage(format!("no engine recording `{r}` (see `engine list`)")));
        }
    }
    let canon = |r: &str| named(all, r).map(|x| x.name.clone());
    let (rec, decel) = (rec.and_then(canon), decel.and_then(canon));
    let f = assign(mod_dir, &car, &levels, rec.as_deref(), decel.as_deref()).map_err(|why| Refused { usage: false, why })?;
    Ok(Assigned { car, levels, recording: rec, decel, lines: f.cars.len() })
}

#[cfg(test)]
mod tests;
