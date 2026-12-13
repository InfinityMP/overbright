//! Profile sets: a named group of working copies kept together, for testing a mod against the same set of
//! profiles again and again (a fresh career, a finished one, a rich one). A set lives in Studio's own folder
//! (`<copies>/sets/<SET>/<NAME>/<NAME>`); taking it out writes its profiles into a folder you name (never the
//! game's own profile folder), which a test run then uses as its profile folder.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use ob_formats::formats::native_save::NativeSave;

use super::copy::{self, Working, valid_name};

fn root(dir: &Path) -> PathBuf {
    dir.join("sets")
}

/// A set: its name and the profiles in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub name: String,
    pub dir: PathBuf,
    pub members: Vec<String>,
}

/// The sets under `dir` (the working copies' folder), by name.
pub fn list(dir: &Path) -> Vec<Set> {
    let mut v: Vec<Set> = std::fs::read_dir(root(dir))
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().into_string().ok())
                .map(|n| {
                    let sd = root(dir).join(&n);
                    Set { members: copy::copies(&sd).into_iter().map(|c| c.name).collect(), dir: sd, name: n }
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|s| s.name.to_ascii_uppercase());
    v
}

/// Keep the current state of `members` as the set `name` (a set of that name is replaced).
pub fn make(dir: &Path, name: &str, members: &[Working]) -> Result<Set> {
    ensure!(valid_name(name), "`{name}` is not a name for a set (letters, digits, space, _ and -, up to 31)");
    ensure!(!members.is_empty(), "a set needs at least one profile");
    let sd = root(dir).join(name);
    if sd.exists() {
        std::fs::remove_dir_all(&sd)?;
    }
    for m in members {
        let bytes = std::fs::read(&m.file).with_context(|| m.file.display().to_string())?;
        NativeSave::parse(&bytes).with_context(|| format!("{} does not read", m.name))?;
        ob_core::platform::fs::write_atomic(&sd.join(&m.name).join(&m.name), &bytes, false)?;
        // The member's save sidecar (its added cars) is kept with it.
        if let Some(side) = copy::sidecar_of(&m.file, &m.name) {
            let to = ob_assets::mod_packs::sidecar::path_in(&sd.join(&m.name), &m.name);
            ob_core::platform::fs::write_atomic(&to, &std::fs::read(&side)?, false)?;
        }
    }
    let mut names: Vec<String> = members.iter().map(|m| m.name.clone()).collect();
    names.sort_by_key(|n| n.to_ascii_uppercase());
    Ok(Set { name: name.to_string(), members: names, dir: sd })
}

pub fn find(dir: &Path, name: &str) -> Option<Set> {
    list(dir).into_iter().find(|s| s.name.eq_ignore_ascii_case(name))
}

/// Write the set's profiles as `<to>/<NAME>/<NAME>`; refused inside (or around) the game's profile folder.
pub fn export(set: &Set, to: &Path, profiles: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for c in copy::copies(&set.dir) {
        out.push(copy::export(&c, to, profiles)?);
    }
    ensure!(!out.is_empty(), "the set is empty");
    Ok(out)
}

/// Make the set's profiles the working copies again (what each had is kept as a backup).
pub fn restore(dir: &Path, set: &Set, profiles: &Path) -> Result<usize> {
    let mut n = 0;
    for c in copy::copies(&set.dir) {
        let origin = copy::Origin { name: c.name.clone(), file: c.file.clone() };
        let was = copy::find(dir, &c.name).and_then(|w| w.origin());
        let made = copy::make(dir, profiles, &origin)?;
        // The copy still comes from the profile it came from, not from the set.
        if let Some(o) = was {
            ob_core::platform::fs::write_atomic(&made.dir.join("origin.txt"), o.display().to_string().as_bytes(), false)?;
        }
        n += 1;
    }
    Ok(n)
}

pub fn remove(set: &Set) -> Result<()> {
    ensure!(set.dir.parent().is_some_and(|p| p.ends_with("sets")), "not a set");
    std::fs::remove_dir_all(&set.dir).with_context(|| set.dir.display().to_string())
}
