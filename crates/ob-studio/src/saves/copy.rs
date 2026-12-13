//! Working copies of profile saves. Studio never changes a player's save: a profile is read where the game keeps
//! it, copied into Studio's own folder, and every edit is written into that copy, after the copy's previous bytes
//! were kept as a backup. Putting a copy back as a profile is a step of its own (the launcher's Saves page).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use ob_formats::formats::native_save as ns;
use ob_formats::formats::native_save::NativeSave;

use super::edit::Draft;
use super::view::{CAREER_COMPLETE, Profile};

/// Studio's folder of working copies (beside its extensions).
pub fn default_dir() -> PathBuf {
    ob_core::platform::dirs::app().join("studio-saves")
}

/// A profile as the game keeps it (read only here).
#[derive(Clone, Debug, PartialEq)]
pub struct Origin {
    pub name: String,
    pub file: PathBuf,
}

/// The profiles under the game's profile folder `root`, by name. Nothing is written.
pub fn originals(root: &Path) -> Vec<Origin> {
    ob_menus::frontend::profiles::list_in(root)
        .into_iter()
        .map(|name| Origin { file: ob_menus::frontend::profiles::find_in(root, &name), name })
        .collect()
}

/// A working copy: `<dir>/<NAME>/<NAME>`.
#[derive(Clone, Debug, PartialEq)]
pub struct Working {
    pub name: String,
    pub dir: PathBuf,
    pub file: PathBuf,
}

impl Working {
    fn at(dir: &Path, name: &str) -> Working {
        let folder = dir.join(name);
        Working { name: name.to_string(), file: folder.join(name), dir: folder }
    }

    pub fn exists(&self) -> bool {
        self.file.is_file()
    }

    fn backups_dir(&self) -> PathBuf {
        self.dir.join("backups")
    }

    /// The copy's earlier states, oldest first.
    pub fn backups(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(self.backups_dir())
            .map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file()).collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    /// Keep the copy's current bytes as the next backup (`0001`, `0002` …); the path, or None with no copy yet.
    fn keep(&self) -> Result<Option<PathBuf>> {
        if !self.exists() {
            return Ok(None);
        }
        let bytes = std::fs::read(&self.file).with_context(|| self.file.display().to_string())?;
        let n = self.backups().len() + 1;
        let to = self.backups_dir().join(format!("{n:04}-{}", self.name));
        ob_core::platform::fs::write_atomic(&to, &bytes, false).with_context(|| to.display().to_string())?;
        ensure!(std::fs::read(&to)? == bytes, "the backup differs from the copy");
        Ok(Some(to))
    }

    pub fn read(&self) -> Result<NativeSave> {
        let bytes = std::fs::read(&self.file).with_context(|| self.file.display().to_string())?;
        NativeSave::parse(&bytes)
    }
}

/// The copies in `dir`, by name.
pub fn copies(dir: &Path) -> Vec<Working> {
    let mut v: Vec<Working> = std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().into_string().ok())
                .map(|n| Working::at(dir, &n))
                .filter(Working::exists)
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|c| c.name.to_ascii_uppercase());
    v
}

/// The copy of `name` in `dir`, if there is one.
pub fn find(dir: &Path, name: &str) -> Option<Working> {
    copies(dir).into_iter().find(|c| c.name.eq_ignore_ascii_case(name))
}

/// A profile or copy to compare, by what the person types: `profile:NAME` (a profile of the game, read only),
/// `copy:NAME` (a working copy) or a bare `NAME` (the working copy when there is one, else the profile). Returns
/// the label (`copy MIKE`, `profile MIKE`) and the save.
pub fn read_side(dir: &Path, profiles: &Path, spec: &str) -> Result<(String, NativeSave)> {
    let spec = spec.trim();
    let (kind, name) = match spec.split_once(':') {
        Some(("profile", n)) => (Some(true), n.trim()),
        Some(("copy", n)) => (Some(false), n.trim()),
        _ => (None, spec),
    };
    ensure!(!name.is_empty(), "no profile or copy named");
    if kind != Some(true)
        && let Some(c) = find(dir, name)
    {
        return Ok((format!("copy {}", c.name), c.read()?));
    }
    if kind != Some(false)
        && let Some(o) = originals(profiles).into_iter().find(|o| o.name.eq_ignore_ascii_case(name))
    {
        let bytes = std::fs::read(&o.file).with_context(|| o.file.display().to_string())?;
        return Ok((format!("profile {}", o.name), NativeSave::parse(&bytes).with_context(|| format!("{} does not read as a profile", o.name))?));
    }
    bail!("no {} `{name}`", match kind { Some(true) => "profile", Some(false) => "working copy", None => "profile or working copy" })
}

fn inside(a: &Path, b: &Path) -> bool {
    let (a, b) = (a.canonicalize().unwrap_or_else(|_| a.to_path_buf()), b.canonicalize().unwrap_or_else(|_| b.to_path_buf()));
    a.starts_with(&b)
}

/// Copy the profile `origin` into `dir` as a working copy. The profile's file is only read. A copy of the same
/// name that is already there is kept as a backup first, then replaced. `profiles` is the game's profile folder:
/// `dir` may not be inside it, so a copy can never land among the player's profiles.
pub fn make(dir: &Path, profiles: &Path, origin: &Origin) -> Result<Working> {
    ensure!(!inside(dir, profiles), "the working copies cannot be kept in the game's profile folder");
    ensure!(!origin.name.is_empty() && !origin.name.contains(['/', '\\']) && origin.name != "." && origin.name != "..", "`{}` is not a profile name", origin.name);
    let bytes = std::fs::read(&origin.file).with_context(|| origin.file.display().to_string())?;
    NativeSave::parse(&bytes).with_context(|| format!("{} does not read as a profile", origin.name))?;
    let copy = Working::at(dir, &origin.name);
    copy.keep()?;
    ob_core::platform::fs::write_atomic(&copy.file, &bytes, false).with_context(|| copy.file.display().to_string())?;
    ensure!(std::fs::read(&copy.file)? == bytes, "the copy differs from the profile");
    // Where it came from, for the compare and for putting it back.
    let _ = ob_core::platform::fs::write_atomic(&copy.dir.join("origin.txt"), origin.file.display().to_string().as_bytes(), false);
    // The profile's save sidecar comes along (the added cars of its career slots), as the copy's own: a set
    // member's from its folder, a profile's from where the game reads it, beside the profiles' folder.
    let beside = origin.file.parent().and_then(Path::parent).and_then(sidecar_for);
    let from = sidecar_of(&origin.file, &origin.name)
        .or_else(|| beside.map(|d| ob_assets::mod_packs::sidecar::path_in(&d, &origin.name)).filter(|p| p.is_file()));
    if let Some(from) = from {
        copy_sidecar(&from, &copy.dir, &copy.name)?;
    }
    Ok(copy)
}

/// The save sidecar (`mod_packs::sidecar`) of a working copy or a set member whose file is `file`
/// (`<NAME>/<NAME>`): `<NAME>/<name>.toml` beside the file, when there is one.
pub fn sidecar_of(file: &Path, name: &str) -> Option<PathBuf> {
    file.parent().map(|d| ob_assets::mod_packs::sidecar::path_in(d, name)).filter(|p| p.is_file())
}

/// Copy the sidecar `from` as the sidecar of `name` in the folder `root` (checked to read back).
fn copy_sidecar(from: &Path, root: &Path, name: &str) -> Result<PathBuf> {
    let text = std::fs::read(from).with_context(|| from.display().to_string())?;
    let to = ob_assets::mod_packs::sidecar::path_in(root, name);
    ob_core::platform::fs::write_atomic(&to, &text, false).with_context(|| to.display().to_string())?;
    ensure!(std::fs::read(&to)? == text, "the sidecar copy differs");
    Ok(to)
}

/// What a finding of the check on open is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The game's reader refuses the file.
    Unreadable,
    Checksum,
    Stage,
    Bank,
    Count,
    Difficulty,
    Visits,
    Reputation,
    Car,
    Ahead,
    Name,
}

/// A finding of the check on open.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// The game cannot load the file (true) or something looks odd (false).
    pub error: bool,
    pub kind: Kind,
    pub text: String,
}

/// The check made when a copy is opened: the container the way the game's reader checks it, then what the
/// payload holds against what the game writes. Never changes anything.
pub fn check(bytes: &[u8]) -> Vec<Problem> {
    let mut v = Vec::new();
    let s = match NativeSave::parse(bytes) {
        Ok(s) => s,
        Err(e) => return vec![Problem { error: true, kind: Kind::Unreadable, text: e.to_string() }],
    };
    let mut warn = |kind: Kind, text: String| v.push(Problem { error: false, kind, text });
    let word = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
    if ns::checksum(&bytes[ns::HEADER_LEN..ns::HEADER_LEN + 8]) != word(0x10) || ns::checksum(&bytes[ns::HEADER_LEN + 8..]) != word(0x14) {
        warn(Kind::Checksum, "A section checksum is wrong; the game loads it anyway and a write fixes it".into());
    }
    let p = Profile::read(&s);
    if p.stage > CAREER_COMPLETE {
        warn(Kind::Stage, format!("The stage is {}, past the career's end ({CAREER_COMPLETE})", p.stage));
    }
    if p.cash > super::edit::MAX_CASH {
        warn(Kind::Bank, format!("The bank holds {}, more than the game shows", super::view::money(p.cash)));
    }
    if p.stats.races_entered > super::edit::MAX_COUNT {
        warn(Kind::Count, format!("{} races entered is not a count the game reaches", p.stats.races_entered));
    }
    if p.settings.difficulty > 2 {
        warn(Kind::Difficulty, format!("The difficulty is {}, not Easy, Normal or Hard", p.settings.difficulty));
    }
    if s.u32(ns::VISIT_COUNT) as usize > ns::VISIT_MAX {
        warn(Kind::Visits, "The visit table holds more entries than the game keeps".into());
    }
    if p.stages.iter().any(|g| !g.reputation.is_finite()) {
        warn(Kind::Reputation, "A stage's reputation is not a number".into());
    }
    for c in &p.cars {
        if c.has_car == Some(true) && c.type_hash == 0 {
            warn(Kind::Car, format!("{} says it has a car but holds no car type", c.place.key()));
        }
    }
    let done = p.stages_done();
    if p.stage <= CAREER_COMPLETE && done > p.stage as usize + 1 {
        warn(Kind::Ahead, format!("{done} stages are completed but the career is at stage {}", p.stage));
    }
    if s.name().is_empty() {
        warn(Kind::Name, "The profile has no name".into());
    }
    v
}

/// What an apply did.
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    /// The copy's bytes from before, kept here.
    pub backup: Option<PathBuf>,
    /// The summary lines (`cash: $ 1,000 -> $ 50,000`).
    pub lines: Vec<String>,
}

/// Write `draft` into the copy: the changes are applied to the copy's own bytes and read back, the old bytes are
/// kept as a backup, and the new ones replace the file through a temporary file. A refusal changes nothing.
pub fn apply(copy: &Working, draft: &Draft) -> Result<Applied> {
    ensure!(!draft.is_empty(), "nothing to apply");
    ensure!(copy.file.starts_with(&copy.dir), "not a working copy");
    let base = copy.read()?;
    let new = draft.applied(&base)?;
    let lines = draft.summary(&base).iter().map(|l| l.text()).collect();
    let backup = copy.keep()?;
    ob_core::platform::fs::write_atomic(&copy.file, &new.to_bytes(), false).with_context(|| copy.file.display().to_string())?;
    if copy.read()? != new {
        if let Some(b) = &backup {
            let _ = std::fs::copy(b, &copy.file);
        }
        bail!("the written copy does not read back as the draft; the earlier bytes are back");
    }
    write_sidecar(copy, draft, &base, &new)?;
    Ok(Applied { backup, lines })
}

/// The copy's save sidecar (`<copy folder>/<name>.toml`, `mod_packs::sidecar`) after `draft` was written as `new`: an
/// entry for each slot the draft makes hold an added car (the parts and the ten levels the slot's record holds now), the
/// entries of other slots kept while their slot is still the bytes they recorded, and none for a slot the draft gave
/// another car. No file is made when no slot holds an added car.
fn write_sidecar(copy: &Working, draft: &Draft, base: &NativeSave, new: &NativeSave) -> Result<()> {
    use ob_assets::mod_packs::sidecar as sc;
    let file = sc::path_in(&copy.dir, &copy.name);
    let old = std::fs::read_to_string(&file).ok();
    if draft.added.is_empty() && old.is_none() {
        return Ok(());
    }
    let digest_in = |s: &NativeSave, n: usize| {
        let o = s.slot(n);
        sc::slot_check(&s.payload[o..o + ns::SLOT_LEN])
    };
    let digest = |n: usize| digest_in(new, n);
    let swapped = |n: usize| draft.changes.iter().any(|c| matches!(c.field, super::edit::Field::Car(m) if usize::from(m) == n));
    let mut cars: Vec<sc::Car> = old
        .as_deref()
        .map(sc::parse_cars)
        .unwrap_or_default()
        .into_iter()
        .filter(|c| c.slot < 5 && !swapped(c.slot) && !draft.added.iter().any(|a| usize::from(a.slot) == c.slot))
        // An entry another program's change of the slot already made stale stays stale (the game drops it).
        .filter(|c| c.check == digest_in(base, c.slot))
        .map(|c| sc::Car { check: digest(c.slot), ..c })
        .collect();
    for a in &draft.added {
        let at = super::view::Place::Career(a.slot).record(new);
        let dword = |o: usize| u32::from_le_bytes(new.payload[at + o..at + o + 4].try_into().unwrap());
        let installed: Vec<(u8, u32)> = (0..ns::PART_SLOTS)
            .map(|k| (k as u8, dword(ns::REC_PARTS + 4 * k)))
            .filter(|&(k, h)| h != 0 && !a.stock.contains(&(k, h)))
            .collect();
        let mut levels = [0u32; 10];
        for (i, l) in levels.iter_mut().enumerate() {
            *l = dword(ns::REC_UPGRADE + 4 * i);
        }
        cars.push(sc::Car {
            slot: usize::from(a.slot),
            name: a.car.clone(),
            native: a.native.clone(),
            check: digest(usize::from(a.slot)),
            owned: installed.clone(),
            installed,
            levels: Some(levels),
            ..sc::Car::default()
        });
    }
    cars.sort_by_key(|c| c.slot);
    let packs = old.as_deref().map(sc::parse).unwrap_or_default();
    // The add-on parts the profile keeps are kept as they were (the draft does not change them).
    let parts = old.as_deref().map(|t| ob_assets::car::addon_parts::entries_text(&ob_assets::car::addon_parts::parse_entries(t))).unwrap_or_default();
    sc::write_with_in(&copy.dir, &copy.name, &packs, &cars, &parts, false).with_context(|| file.display().to_string())
}

/// Put the copy's last backup back (the apply before it is undone); the bytes it had are kept as a backup too.
pub fn undo(copy: &Working) -> Result<PathBuf> {
    let last = copy.backups().pop().context("no earlier state")?;
    let bytes = std::fs::read(&last)?;
    NativeSave::parse(&bytes)?;
    copy.keep()?;
    ob_core::platform::fs::write_atomic(&copy.file, &bytes, false)?;
    Ok(last)
}

/// Car names by type hash from the game folder's car types, as the launcher's Saves page shows them.
pub fn car_names(game: &Path) -> Option<std::collections::HashMap<u32, String>> {
    ob_assets::car::shown_names(game, ob_assets::game_assets::text_language())
}

/// Whether `name` can be a working copy's name: 1 to 31 letters, digits, spaces, `_` and `-`, not starting with a
/// space (it is a folder name and the payload's name, which the game keeps in 32 bytes).
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 31
        && !name.starts_with(' ')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'))
}

impl Working {
    /// The profile this copy was made from, as its file path, when it is known.
    pub fn origin(&self) -> Option<PathBuf> {
        std::fs::read_to_string(self.dir.join("origin.txt")).ok().map(|t| PathBuf::from(t.trim())).filter(|p| !p.as_os_str().is_empty())
    }
}

/// A new copy named `to` from `from`: the folder, the file and the payload's name change together, nothing else.
/// Refused when a copy of that name is there.
pub fn duplicate(dir: &Path, from: &Working, to: &str) -> Result<Working> {
    ensure!(valid_name(to), "`{to}` is not a name for a profile (letters, digits, space, _ and -, up to 31)");
    ensure!(find(dir, to).is_none(), "a copy named {to} is already there");
    let mut save = from.read()?;
    save.set_name(to);
    let new = Working::at(dir, to);
    ob_core::platform::fs::write_atomic(&new.file, &save.to_bytes(), false)?;
    if let Some(o) = from.origin() {
        let _ = ob_core::platform::fs::write_atomic(&new.dir.join("origin.txt"), o.display().to_string().as_bytes(), false);
    }
    ensure!(new.read()? == save, "the new copy does not read back");
    if let Some(from) = sidecar_of(&from.file, &from.name) {
        copy_sidecar(&from, &new.dir, &new.name)?;
    }
    Ok(new)
}

/// A copy under another name (a duplicate, then the old one removed; its backups go with it).
pub fn rename(dir: &Path, from: &Working, to: &str) -> Result<Working> {
    let new = duplicate(dir, from, to)?;
    if !from.dir.eq(&new.dir) {
        remove(from)?;
    }
    Ok(new)
}

/// Remove a working copy with its backups. Only a folder under Studio's own folder with a copy in it goes.
pub fn remove(copy: &Working) -> Result<()> {
    ensure!(copy.file.starts_with(&copy.dir) && copy.file.is_file(), "not a working copy");
    std::fs::remove_dir_all(&copy.dir).with_context(|| copy.dir.display().to_string())
}

/// Put backup `n` (counted from 1, as `Working::backups` lists them) back as the copy; what the copy had is kept
/// as a backup first.
pub fn restore(copy: &Working, n: usize) -> Result<PathBuf> {
    let b = copy.backups().get(n.wrapping_sub(1)).cloned().context("no such backup")?;
    let bytes = std::fs::read(&b)?;
    NativeSave::parse(&bytes)?;
    copy.keep()?;
    ob_core::platform::fs::write_atomic(&copy.file, &bytes, false)?;
    Ok(b)
}

/// Write the copy as `<to>/<NAME>/<NAME>` (a folder of profiles for a test run to use). Refused inside the game's
/// own profile folder: nothing of Studio's is put among the player's profiles. The copy's save sidecar (the added
/// cars of its career slots) goes where the game reads it for that folder, beside it:
/// `<to>/../NFS Underground 2 Mods/<name>.toml` ([`sidecar_for`]); never the player's own sidecar folder.
pub fn export(copy: &Working, to: &Path, profiles: &Path) -> Result<PathBuf> {
    ensure!(!inside(to, profiles) && !inside(profiles, to), "that folder is, or holds, the game's profile folder");
    let bytes = std::fs::read(&copy.file)?;
    NativeSave::parse(&bytes)?;
    let side = sidecar_of(&copy.file, &copy.name);
    let root = sidecar_for(to);
    if side.is_some() {
        let root = root.as_deref().context("the folder has no parent for the save sidecar")?;
        let player = sidecar_for(profiles);
        ensure!(
            player.as_deref().is_none_or(|p| !inside(root, p) && !inside(p, root)),
            "the save sidecar would go into the player's own sidecar folder"
        );
    }
    let file = to.join(&copy.name).join(&copy.name);
    ob_core::platform::fs::write_atomic(&file, &bytes, false)?;
    if let (Some(from), Some(root)) = (side, root) {
        copy_sidecar(&from, &root, &copy.name)?;
    }
    Ok(file)
}

/// The folder the game reads the save sidecars of the profiles' folder `profiles` from: beside it (the data
/// home's `NFS Underground 2 Mods`, `mod_packs::sidecar::root`).
pub fn sidecar_for(profiles: &Path) -> Option<PathBuf> {
    profiles.parent().map(|d| d.join(ob_assets::mod_packs::sidecar::FOLDER))
}
