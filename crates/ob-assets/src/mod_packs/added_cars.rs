//! Added car units in the mounted packs (docs/modding/add-on-cars.md): each folder `cars/<NAME>/` of a pack that
//! holds a `GEOMETRY.BIN` is a car unit in the original's encoding, read under `CARS/<NAME>/` by the game's own car
//! load ([`ob_core::game_fs::mount_added`]). A name of an original car type or of a folder the game has is refused,
//! so an original car's files are never served from a pack. No pack with such a folder: nothing is read and nothing
//! is mounted.

use std::path::{Path, PathBuf};

use ob_core::game_fs::{self, AddedUnit};

/// The car unit folders in the pack folder `root`: `cars/<NAME>/` with a `GEOMETRY.BIN` (names without regard to
/// case), in name order. A folder whose name starts with `_` holds the pack's other car content (`cars/_any`).
pub fn units_in(root: &Path, pack: &str) -> Vec<AddedUnit> {
    let Some(cars) = child(root, "cars", true) else { return Vec::new() };
    let mut out: Vec<AddedUnit> = std::fs::read_dir(&cars)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            (!name.starts_with('_') && child(&e.path(), "GEOMETRY.BIN", false).is_some()).then(|| AddedUnit {
                name,
                pack: pack.to_string(),
                dir: e.path(),
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// `name` in `dir` without regard to case: a folder when `dir_wanted`, else a file.
fn child(dir: &Path, name: &str, dir_wanted: bool) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let t = e.file_type().ok()?;
        (e.file_name().to_str()?.eq_ignore_ascii_case(name) && if dir_wanted { t.is_dir() } else { t.is_file() })
            .then(|| e.path())
    })
}

/// Mounts the added car units of the packs `roots` (weakest first: of two units of one name the stronger pack's is
/// taken) over the game folder `game`. Base car type names come from the game's GLOBALB, read only when a pack has a
/// unit. Returns the names mounted.
pub fn mount(game: &Path, roots: &[(String, PathBuf)]) -> Vec<String> {
    let units: Vec<AddedUnit> = roots.iter().rev().flat_map(|(id, root)| units_in(root, id)).collect();
    if units.is_empty() {
        if !game_fs::added_names().is_empty() {
            game_fs::unmount_added();
        }
        return Vec::new();
    }
    game_fs::mount_added(game, units, &base_names(game));
    game_fs::added_names()
}

/// The original car type names of the game at `game` (GLOBALB's records, no pack's change).
fn base_names(game: &Path) -> Vec<String> {
    let globalb = match game_fs::read(game, "GLOBAL/GLOBALB.BUN") {
        Ok(b) => b,
        Err(e) => {
            log::warn!("added cars: the game's car types cannot be read ({e}); only the CARS folders are checked");
            return Vec::new();
        }
    };
    crate::car::car_type_records_original(&globalb).map(|v| v.into_iter().map(|(n, _)| n).collect()).unwrap_or_default()
}
