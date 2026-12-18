//! Map mods and the map editor's logic (docs/modding/map-editor.md).
//!
//! A map mod is an overlay in Overbright's own data folder
//! (`<data>/maps/<folder>/map.obmap`, [`store`]): scenery edits (move,
//! delete, add placements) and custom races on a base track's road
//! network. The mods listed in `maps/enabled.txt` are applied to each
//! world as it loads ([`load_world`]) and their races can be raced from
//! the editor. The game's own files are never written. With no mod
//! enabled nothing is read beyond that list and the world is the
//! original's. Their road edits reach every route file the game reads
//! ([`road_source::use_mods`]).
//!
//! The editor itself (free camera, picking, the edits) is opt-in: only a
//! start with `--editor` makes it reachable ([`editor_enabled`]).

pub mod edit;
pub mod road_source;
// The map data without a world (crates/ob-map), at its old paths.
use ob_map::tools::map::{format, ops, store};

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

pub use format::*;

/// What the map mods did to one world (`World::map_overlay`).
#[derive(Clone, Debug, Default)]
pub struct Applied {
    /// The original placements a mod moved or hid, with their names as
    /// the original data has them.
    pub originals: HashMap<usize, PropRef>,
    /// Where the original placements a mod moved stood before (exactly),
    /// so they keep their names and their twins' `nth`.
    pub original_at: HashMap<usize, glam::Vec3>,
    /// The same placements' whole transforms as the original data has them
    /// (where their static collision stands in the packs).
    pub original_transform: HashMap<usize, glam::Mat4>,
    /// What the edits did to the static collision (`World::apply_scenery_collision`).
    pub collision: crate::world::PropCollision,
    /// Counts the editor's live re-applies that changed the static
    /// collision (its collision view is built again when it moves).
    pub collision_version: u64,
    /// The added placements: the mod folder and the add's id.
    pub added: HashMap<usize, (String, String)>,
    /// The first added placement (all after it are added).
    pub first_added: Option<usize>,
    /// What the knock-over props of the placements an edit moved, hid or
    /// added are made from: an original's props as loaded, an added one's
    /// the prop it copies. A move places these (so the result does not
    /// depend on the moves before it), and an add that takes after a
    /// deleted original is still a knock-over prop (`World::add_placement`).
    pub prop_roots: HashMap<usize, Vec<crate::world::Prop>>,
    pub moved: usize,
    pub deleted: usize,
    /// Edits naming a placement or solid the world does not have.
    pub missing: usize,
    /// The same edits one by one (the mod folder or pack, the item's key, why it was skipped): the base set is not
    /// the one the mod was made for, so the edit is left out instead of moving the wrong thing.
    pub skipped: Vec<(String, String, String)>,
    /// The originals indexed for naming them, and what the editor's live
    /// re-apply keeps (`World::reapply_map_mod`).
    pub index: crate::world::MapIndex,
    /// A live re-apply changed the world after its loaded state was taken
    /// ([`crate::world::World::reset_to_loaded`] takes it again first).
    pub loaded_stale: bool,
    /// The texture swaps and tints made (`World::apply_looks`).
    pub looks: crate::world::LooksApplied,
}

impl Applied {
    /// The placement the add `id` of the mod in `folder` became.
    pub fn placement_of_add(&self, folder: &str, id: &str) -> Option<usize> {
        self.added.iter().find(|(_, (f, a))| f == folder && a == id).map(|(i, _)| *i)
    }
}

/// A run with Studio's link (`--studio-link`): its worlds keep their
/// original placements beside the modded state ([`crate::world::World::reapply_map_mod`]),
/// so an edit from Studio can be applied in place. Off: the world is made as ever.
pub static LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_live(on: bool) {
    LIVE.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn live() -> bool {
    LIVE.load(std::sync::atomic::Ordering::Relaxed)
}

pub static EDITOR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub type Mods = Arc<Vec<(String, MapMod)>>;
/// `--map-mod <folder>` or `--map-file <path>` (a test run started by the
/// desktop editor): this one mod for the whole run instead of
/// `enabled.txt`'s list.
pub static ONLY: RwLock<Option<Only>> = RwLock::new(None);
/// The enabled mods read, by the maps folder they were read from (a test
/// with its own data folder has its own).
pub static ACTIVE: RwLock<Option<HashMap<std::path::PathBuf, Mods>>> = RwLock::new(None);

/// The editor is reachable (the game was started with `--editor`).
pub fn editor_enabled() -> bool {
    EDITOR.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_editor_enabled(on: bool) {
    EDITOR.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The one mod a run applies ([`set_only`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Only {
    /// The mod in `<maps>/<folder>/map.obmap` (`--map-mod`).
    Folder(String),
    /// A mod file anywhere (`--map-file`, the editor's run copy of unsaved
    /// changes), known in the run as the mod `folder` (its races are found
    /// under that name).
    File { folder: String, path: std::path::PathBuf },
}

impl Only {
    /// The name the run knows the mod by.
    pub fn folder(&self) -> &str {
        match self {
            Only::Folder(f) | Only::File { folder: f, .. } => f,
        }
    }

    /// The file it is read from (`dir`: the maps folder).
    pub fn path(&self, dir: &std::path::Path) -> std::path::PathBuf {
        match self {
            Only::Folder(f) => dir.join(f).join(store::FILE),
            Only::File { path, .. } => path.clone(),
        }
    }
}

/// Apply only this mod for the rest of the run, whatever `enabled.txt`
/// lists (None: the list again). Nothing is written.
pub fn set_only(only: Option<Only>) {
    *ONLY.write().unwrap() = only;
    ACTIVE.write().unwrap().take();
}

/// The one mod [`set_only`] chose.
pub fn only() -> Option<Only> {
    ONLY.read().unwrap().clone()
}

/// The mods in use read from `dir`: the [`set_only`] one, else the
/// enabled ones.
pub fn read_mods(dir: &std::path::Path, only: Option<Only>) -> Vec<(String, MapMod)> {
    match only {
        Some(o) => match store::read_file(&o.path(dir)) {
            Ok(m) => vec![(o.folder().to_string(), m)],
            Err(e) => {
                log::warn!("map mod {} not loaded: {e:#}", o.folder());
                Vec::new()
            }
        },
        None => {
            // The plain map mods and the mod packs switched on, as one stack (`mod_packs::mount_all`).
            crate::mod_packs::mount_all(dir)
        }
    }
}

/// The enabled map mods, read from the data folder on first use.
pub fn active() -> Mods {
    let dir = store::maps_dir();
    if let Some(m) = ACTIVE.read().unwrap().as_ref().and_then(|a| a.get(&dir)) {
        return m.clone();
    }
    let mods: Mods = Arc::new(read_mods(&dir, only()));
    if !mods.is_empty() {
        log::info!("map mods enabled: {}", mods.iter().map(|m| m.0.as_str()).collect::<Vec<_>>().join(", "));
    }
    ACTIVE.write().unwrap().get_or_insert_with(HashMap::new).insert(dir, mods.clone());
    mods
}

/// The enabled mods read again from the data folder (the editor's after
/// a save).
pub fn reload_active() -> Mods {
    let dir = store::maps_dir();
    let mods: Mods = Arc::new(read_mods(&dir, only()));
    ACTIVE.write().unwrap().get_or_insert_with(HashMap::new).insert(dir, mods.clone());
    mods
}

/// The texture folders of the map mods in use (docs/modding/studio-looks.md, "In the player's game"):
/// `<maps>/<folder>/textures/world` (`car` false) or `…/car` of each mod [`active`] reads that has one, the
/// strongest first (`enabled.txt` applies its mods in order, the last the strongest; a test run's one mod alone).
/// Read again at most every half second (the texture loader asks for every texture). No mod enabled, or none
/// with textures: empty, the native path.
pub fn texture_roots(car: bool) -> Vec<std::path::PathBuf> {
    struct Seen {
        at: std::time::Instant,
        dir: std::path::PathBuf,
        world: Vec<std::path::PathBuf>,
        car: Vec<std::path::PathBuf>,
    }
    static CACHE: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
    let dir = store::maps_dir();
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = c.as_ref().is_some_and(|s| s.dir == dir && s.at.elapsed() < std::time::Duration::from_millis(500));
    if !fresh {
        let mods = active();
        // The packs switched on come above the plain map mods (`mod_packs::mount`); the packs' own folders are
        // theirs to name (`mod_packs::texture_dirs`).
        let roots = |car: bool| -> Vec<std::path::PathBuf> {
            let mut v = crate::mod_packs::texture_dirs(car);
            v.extend(
                mods.iter()
                    .rev()
                    .filter(|(f, _)| crate::mod_packs::root_of(f).is_none())
                    .map(|(f, _)| dir.join(f).join(store::TEXTURES).join(if car { "car" } else { "world" }))
                    .filter(|d| d.is_dir()),
            );
            v
        };
        let (world, car) = (roots(false), roots(true));
        let new = c.as_ref().is_none_or(|s| s.dir != dir || s.world != world || s.car != car);
        if new && !(world.is_empty() && car.is_empty()) {
            log::info!("map mod textures: {} world, {} car folders", world.len(), car.len());
        }
        *c = Some(Seen { at: std::time::Instant::now(), dir, world, car });
    }
    let s = c.as_ref().expect("filled above");
    if car { s.car.clone() } else { s.world.clone() }
}

/// A world as the game drives it: [`crate::world::World::load`], then the
/// packs' world files and the enabled map mods' edits for the region.
pub fn load_world(root: &std::path::Path, region: &str) -> anyhow::Result<crate::world::World> {
    let mut world = crate::world::World::load(root, region)?;
    crate::mod_packs::world_files::apply(&mut world, region);
    let mods = active();
    // The packs' channels of the world animations; they are part of the world a race starts from again.
    if crate::mod_packs::anims::apply_world(&mut world, region) {
        world.retake_loaded();
    }
    if live() && let [(folder, map)] = &mods[..] {
        // Studio's link: the same world, made so that its original data
        // stays at hand for the next edit.
        world.reapply_map_mod(region, folder, map);
        world.retake_loaded();
    } else if !mods.is_empty() {
        world.apply_map_mods(region, &mods);
    }
    Ok(world)
}

/// A race preset an enabled mod or pack supplies (`ob.race`, `races/<id>.toml`; a map mod's `[race]`).
#[derive(Clone, Debug)]
pub struct SavedRace {
    /// The pack or map mod's folder.
    pub folder: String,
    pub race: CustomRace,
}

impl SavedRace {
    /// The name shown in lists: the race's name, else its id.
    pub fn title(&self) -> &str {
        if self.race.name.trim().is_empty() { &self.race.id } else { &self.race.name }
    }
}

/// Every race preset of the enabled mods and packs, the weakest layer first, in each mod's order. Empty with no
/// mod enabled: nothing in the game changes then.
pub fn saved_races() -> Vec<SavedRace> {
    active().iter().flat_map(|(f, m)| m.races.iter().map(|r| SavedRace { folder: f.clone(), race: r.clone() })).collect()
}

/// The custom race `id` of the mod in `folder` among the enabled mods.
pub fn find_race(folder: &str, id: &str) -> Option<CustomRace> {
    active().iter().find(|m| m.0 == folder)?.1.races.iter().find(|r| r.id == id).cloned()
}


#[cfg(test)]
mod only_tests {
    use super::*;

    #[test]
    fn one_chosen_mod_replaces_the_enabled_list() {
        // `read_mods` mounts the packs switched on (process-wide): take turns with the tests that set them, and
        // read a folder of this test's own, never the shared data home.
        let _stack = crate::mod_packs::test_lock();
        let home = std::env::temp_dir().join(format!("ob-map-only-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        ob_core::platform::dirs::set_thread_data_home(home.clone());
        let dir = std::env::temp_dir().join(format!("ob-map-only-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let m = |name: &str| MapMod { name: name.into(), ..Default::default() };
        store::save(&dir, "on", &m("On")).unwrap();
        store::save(&dir, "off", &m("Off")).unwrap();
        store::set_enabled(&dir, "on", true).unwrap();
        let before = std::fs::read_to_string(dir.join(store::ENABLED)).unwrap();
        let names = |v: Vec<(String, MapMod)>| v.into_iter().map(|(f, _)| f).collect::<Vec<_>>();
        assert_eq!(names(read_mods(&dir, None)), ["on"]);
        assert_eq!(names(read_mods(&dir, Some(Only::Folder("off".into())))), ["off"], "only the chosen one, on or off");
        assert!(read_mods(&dir, Some(Only::Folder("missing".into()))).is_empty());
        // A file anywhere, known by the folder it was given.
        let copy = dir.join("on").join(store::EDITOR_DIR).join(store::RUN_DIR).join(store::FILE);
        store::write_run_copy(&dir, "on", &m("On, unsaved")).unwrap();
        let file = Only::File { folder: "on".into(), path: copy.clone() };
        let got = read_mods(&dir, Some(file));
        assert_eq!((got.len(), got[0].0.as_str(), got[0].1.name.as_str()), (1, "on", "On, unsaved"));
        assert_eq!(store::read_file(&dir.join("on").join(store::FILE)).unwrap().name, "On", "the saved mod is untouched");
        let gone = Only::File { folder: "on".into(), path: dir.join("nowhere.obmap") };
        assert!(read_mods(&dir, Some(gone)).is_empty());
        assert_eq!(std::fs::read_to_string(dir.join(store::ENABLED)).unwrap(), before, "the list is never written");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&home);
    }
}
