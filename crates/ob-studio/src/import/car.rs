//! The car importer: a car folder from the community's tools (`CARS/<NAME>/` with `GEOMETRY.BIN` and `TEXTURES.BIN`,
//! what NFS-CarToolkit writes; docs/modding/community-formats.md) brought into the open mod as an added car
//! (docs/modding/add-on-cars.md). The folder's files are copied unchanged to `cars/<NAME>/` of the mod, and the car
//! is declared in the mod's `cars/added.toml` as a copy of a car the game has, so the car registry gives it its
//! record, its slot and its parts. Nothing is converted: the game reads the files with its own readers.
//!
//! What the file or folder named can be: the car folder, or its `GEOMETRY.BIN` or `TEXTURES.BIN`. A `car.toml` next
//! to them may name the car to copy the record from (`copy_of = "TAXI"`); without it the copy is of [`DEFAULT_COPY`].
//! The community's database edits (endscripts) and sound files are other importers' work; saves are never read or
//! written.

use std::path::{Path, PathBuf};

use ob_formats::formats::bundle::{self, id};
use ob_formats::formats::solid::parse_solid_list;

use super::{Failed, Importer, Verdict};
use crate::cars::{self, AddedCar};
use crate::session::Level;

/// The car an imported car is a copy of when the folder does not say.
pub const DEFAULT_COPY: &str = "PEUGOT";
/// The folder's optional note that names the car to copy.
pub const NOTE_FILE: &str = "car.toml";
/// The files of a car unit that are brought in, as the loader names them.
pub const UNIT_FILES: [&str; 4] = ["GEOMETRY.BIN", "TEXTURES.BIN", "VINYLS.BIN", "PARTS_ANIMATIONS.BIN"];

/// The importer for car folders. `base`: the game's car type names when known (None: read from the game folder the
/// first time they are needed; a game that cannot be read leaves the name unchecked, and the verdicts say so).
pub struct Car {
    pub base: Option<Vec<String>>,
}

impl Car {
    pub fn new() -> Car {
        Car { base: None }
    }

    pub fn with_base(base: Vec<String>) -> Car {
        Car { base: Some(base) }
    }

    fn base_names(&self) -> Option<Vec<String>> {
        if let Some(b) = &self.base {
            return Some(b.clone());
        }
        let root = ob_assets::qol::setup::game_root()?;
        let globalb = ob_core::game_fs::read(&root, "GLOBAL/GLOBALB.BUN").ok()?;
        let v = ob_assets::car::car_type_records_original(&globalb).ok()?;
        Some(v.into_iter().map(|(n, _)| n).collect())
    }
}

impl Default for Car {
    fn default() -> Car {
        Car::new()
    }
}

/// A car folder as found: where it is, the car's name and what is in it.
struct Unit {
    dir: PathBuf,
    /// The car type name: the folder's name as the game spells it.
    name: String,
    /// The unit files present, by their canonical names (the file on disk).
    files: Vec<(&'static str, PathBuf)>,
    /// Other files in the folder (not brought in).
    ignored: Vec<String>,
}

fn child(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        (e.file_name().to_str()?.eq_ignore_ascii_case(name) && e.file_type().ok()?.is_file()).then(|| e.path())
    })
}

/// The car folder `path` names: itself, or the folder of its `GEOMETRY.BIN` / `TEXTURES.BIN`.
fn unit_dir(path: &Path) -> Option<PathBuf> {
    let dir = if path.is_dir() {
        path.to_path_buf()
    } else {
        let f = path.file_name()?.to_str()?;
        if !(f.eq_ignore_ascii_case("GEOMETRY.BIN") || f.eq_ignore_ascii_case("TEXTURES.BIN")) {
            return None;
        }
        path.parent()?.to_path_buf()
    };
    child(&dir, "GEOMETRY.BIN").map(|_| dir)
}

fn unit(path: &Path) -> Option<Unit> {
    let dir = unit_dir(path)?;
    let dir = dir.canonicalize().unwrap_or(dir);
    let name = cars::tidy(dir.file_name()?.to_str()?);
    let files = UNIT_FILES.iter().filter_map(|n| child(&dir, n).map(|p| (*n, p))).collect();
    let mut ignored: Vec<String> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|n| !UNIT_FILES.iter().any(|u| u.eq_ignore_ascii_case(n)) && !n.eq_ignore_ascii_case(NOTE_FILE))
        .collect();
    ignored.sort();
    Some(Unit { dir, name, files, ignored })
}

/// The car the folder's note names, if it has a note: the name, or the reason the note does not read.
fn note_copy(u: &Unit) -> Result<Option<String>, String> {
    let Some(p) = child(&u.dir, NOTE_FILE) else { return Ok(None) };
    let text = std::fs::read_to_string(&p).map_err(|e| format!("{NOTE_FILE} does not read: {e}"))?;
    let t: toml::Table = text.parse().map_err(|e: toml::de::Error| format!("{NOTE_FILE}: {}", e.message()))?;
    match t.get("copy_of") {
        None => Ok(None),
        Some(v) => v.as_str().map(|s| Some(cars::tidy(s))).ok_or_else(|| format!("{NOTE_FILE}: `copy_of` is not text")),
    }
}

/// The mod's declaration file, as written now (None: none yet; Err: it does not read).
fn declared(mod_dir: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(mod_dir.join(cars::FILE)) {
        Ok(t) => cars::read(Some(&t)).map(|_| Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// The names of the solids of a geometry file.
fn solid_names(bytes: &[u8]) -> Result<Vec<String>, String> {
    let mut names = vec![];
    for list in bundle::chunks(bytes, 0).filter(|c| c.id == id::SOLID_LIST) {
        names.extend(parse_solid_list(list).map_err(|e| format!("{e:#}"))?.into_iter().map(|s| s.name));
    }
    Ok(names)
}

impl Importer for Car {
    fn name(&self) -> &'static str {
        "Car folder"
    }

    fn detect(&self, file: &Path) -> bool {
        unit_dir(file).is_some()
    }

    fn verdicts(&self, file: &Path, mod_dir: &Path) -> Vec<Verdict> {
        let Some(u) = unit(file) else { return vec![Verdict::new(Level::Error, "This is not a car folder")] };
        let mut v = vec![];
        let (err, warn, info) = (Level::Error, Level::Warning, Level::Info);
        let name = u.name.clone();
        // The name.
        if let Some(p) = cars::name_problem(&name) {
            v.push(Verdict::new(err, format!("The folder's name {name} cannot be a car's: {p}")));
        } else {
            v.push(Verdict::new(info, format!("The car is {name}")));
        }
        if let Some(base) = self.base_names() {
            if base.iter().any(|b| *b == name) {
                v.push(Verdict::new(
                    err,
                    format!("{name} is a car the game has; an added car needs a name of its own"),
                ));
            }
        } else {
            v.push(Verdict::new(warn, "The game's car list is not available, so the name is not checked against it"));
        }
        // The files.
        let have = |n: &str| u.files.iter().find(|(f, _)| *f == n).map(|(_, p)| p);
        let geometry = have("GEOMETRY.BIN").and_then(|p| std::fs::read(p).ok());
        match &geometry {
            None => v.push(Verdict::new(err, "GEOMETRY.BIN does not read")),
            Some(bytes) => match solid_names(bytes) {
                Err(e) => v.push(Verdict::new(err, format!("GEOMETRY.BIN does not read as the game's models: {e}"))),
                Ok(names) if names.is_empty() => v.push(Verdict::new(err, "GEOMETRY.BIN holds no models")),
                Ok(names) => {
                    let own = names.iter().filter(|n| n.starts_with(&format!("{name}_"))).count();
                    v.push(Verdict::new(info, format!("GEOMETRY.BIN: {} models, {own} named {name}_…", names.len())));
                    if own == 0 {
                        v.push(Verdict::new(
                            err,
                            format!("No model is named {name}_…; the game finds a car's parts by its name"),
                        ));
                    }
                    if !bundle::chunks(bytes, 0).any(|c| c.id == ob_formats::formats::collision::COLLISION_VOLUMES) {
                        v.push(Verdict::new(info, "No collision volume: the car gets the game's default box"));
                    }
                }
            },
        }
        match have("TEXTURES.BIN") {
            None => v.push(Verdict::new(err, "TEXTURES.BIN is missing (an empty file is allowed)")),
            Some(p) => match std::fs::read(p) {
                Err(e) => v.push(Verdict::new(err, format!("TEXTURES.BIN does not read: {e}"))),
                Ok(b) if b.is_empty() => {
                    v.push(Verdict::new(info, "TEXTURES.BIN is empty: the car uses the game's shared textures only"))
                }
                Ok(b) => match ob_assets::car::texture_packs(&b) {
                    Ok(t) if t.is_empty() => v.push(Verdict::new(err, "TEXTURES.BIN holds no textures the game reads")),
                    Ok(t) => v.push(Verdict::new(info, format!("TEXTURES.BIN: {} textures", t.len()))),
                    Err(e) => {
                        v.push(Verdict::new(err, format!("TEXTURES.BIN does not read as the game's textures: {e:#}")))
                    }
                },
            },
        }
        for opt in ["VINYLS.BIN", "PARTS_ANIMATIONS.BIN"] {
            if have(opt).is_some() {
                v.push(Verdict::new(info, format!("{opt} comes along")));
            }
        }
        if !u.ignored.is_empty() {
            v.push(Verdict::new(warn, format!("Not brought in: {}", u.ignored.join(", "))));
        }
        // The record to copy.
        let copy = match note_copy(&u) {
            Ok(c) => c,
            Err(e) => {
                v.push(Verdict::new(err, e));
                None
            }
        };
        let src = copy.clone().unwrap_or_else(|| DEFAULT_COPY.to_string());
        if let Some(base) = self.base_names() {
            let in_mod = declared(mod_dir).ok().flatten().and_then(|t| cars::read(Some(&t)).ok()).unwrap_or_default();
            if !base.iter().any(|b| *b == src) && in_mod.get(&src).is_none() {
                v.push(Verdict::new(err, format!("There is no car {src} to take the record from")));
            }
        }
        if copy.is_some() {
            v.push(Verdict::new(info, format!("Takes {src}'s record, parts and sounds ({NOTE_FILE})")));
        } else {
            v.push(Verdict::new(
                warn,
                format!("Takes {DEFAULT_COPY}'s record, parts and sounds ({NOTE_FILE}: copy_of picks another)"),
            ));
        }
        // The mod, and the other packs.
        let target = mod_dir.join("cars").join(&name);
        let named = names_car(mod_dir, &name);
        if target.exists() && (named || !target.is_dir()) {
            v.push(Verdict::new(err, format!("The mod has cars/{name} already; nothing is written over it")));
        } else if target.exists() {
            v.push(Verdict::new(
                warn,
                format!("cars/{name}/ is left from a car that was removed; the files the import writes replace the ones with the same names"),
            ));
        }
        match declared(mod_dir) {
            Err(e) => v.push(Verdict::new(err, format!("The mod's {} does not read: {e}", cars::FILE))),
            Ok(Some(t)) if cars::read(Some(&t)).is_ok_and(|a| a.get(&name).is_some()) => {
                v.push(Verdict::new(err, format!("{name} is already one of this mod's cars")));
            }
            Ok(_) => {}
        }
        for other in cars::others_of(mod_dir).into_iter().filter(|o| o.name == name) {
            v.push(Verdict::new(
                warn,
                format!(
                    "{} adds a car named {name} too; with both on, only one of them is used",
                    other.pack.as_deref().unwrap_or("Another pack")
                ),
            ));
        }
        if !target.exists() || !named {
            v.push(Verdict::new(info, format!("Goes in cars/{name}/ of the mod and is listed in {}", cars::FILE)));
        }
        v.push(Verdict::new(info, "Saves are not touched; the car is offered in Quick Race"));
        // The dialog shows the first lines: what stops the import and what to look at come first.
        v.sort_by_key(|x| std::cmp::Reverse(x.level));
        v
    }

    fn import(&self, file: &Path, mod_dir: &Path) -> Result<Vec<PathBuf>, Failed> {
        if !super::importable(&self.verdicts(file, mod_dir)) {
            return Err(Failed::Disk("the folder did not pass its checks".into()));
        }
        let u = unit(file).ok_or(Failed::Unknown)?;
        let target = mod_dir.join("cars").join(&u.name);
        if target.exists() && (names_car(mod_dir, &u.name) || !target.is_dir()) {
            return Err(Failed::Exists(target));
        }
        // A folder no entry names is what a removed car left (Studio deletes nothing): taken over, and kept on a failure.
        let fresh = !target.exists();
        let disk = |e: std::io::Error| Failed::Disk(e.to_string());
        let copy = note_copy(&u).map_err(Failed::Disk)?.unwrap_or_else(|| DEFAULT_COPY.to_string());
        let before = declared(mod_dir).map_err(Failed::Disk)?;
        let entry = AddedCar { name: u.name.clone(), copy_of: copy, pack: None, unlock: None, tables: Default::default() };
        let mut text = before
            .clone()
            .unwrap_or_else(|| "# Cars this mod adds (Studio, Cars). Each is a copy of another car.\n".into());
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!("\n[[added]]\nname = {:?}\ncopy_of = {:?}\n", entry.name, entry.copy_of));
        let rel = |p: &Path| p.strip_prefix(mod_dir).map(Path::to_path_buf).unwrap_or_else(|_| p.to_path_buf());
        // All or nothing: the unit's files first, taken away again when one fails; then the declaration.
        let mut written = vec![];
        let result = (|| {
            for (n, from) in &u.files {
                let bytes = std::fs::read(from)?;
                let to = target.join(n);
                ob_core::platform::fs::write_atomic(&to, &bytes, false)?;
                written.push(rel(&to));
            }
            let decl = mod_dir.join(cars::FILE);
            ob_core::platform::fs::write_atomic(&decl, text.as_bytes(), false)?;
            written.push(rel(&decl));
            Ok(())
        })();
        if let Err(e) = result {
            if fresh {
                let _ = std::fs::remove_dir_all(&target);
            }
            return Err(disk(e));
        }
        Ok(written)
    }
}

/// Whether an entry of the mod's `cars/added.toml` names the car.
fn names_car(mod_dir: &Path, name: &str) -> bool {
    declared(mod_dir).ok().flatten().and_then(|t| cars::read(Some(&t)).ok()).is_some_and(|a| a.get(name).is_some())
}

#[cfg(test)]
mod tests;
