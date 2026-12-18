//! The hash of the gameplay data in force: what a run file records (`data=`) so that a run is re-simulated only
//! where the simulation reads the same data (docs/modding/asset-format/runs.md, "Portable runs").
//!
//! Gameplay data is what the simulation reads and a mod can change: the map mods' prop, collision and race edits, and
//! the files of the mounted packs and of a Studio test run's mod that bring record overlays (handling and the rest),
//! engine tables, races, added cars, road and collision data. Looks-only content (texture packs, the HUD, sound,
//! strings, meshes, a map mod's looks and lamps) is never in it: a pack with only those leaves the hash as it was. With
//! no gameplay mod in force it is 0, the game's own data.
use std::path::Path;

/// The top folders of a pack that carry gameplay data. Everything else (`frontend/`, `text/`, `audio/`, `movies/`,
/// `scenes/`, `textures/`, `builds/`, the manifest) is looks, text or authoring.
const GAMEPLAY_DIRS: &[&str] = &["records", "tables", "races", "world", "global", "cars"];
/// Folders (at any depth) that hold looks only.
const LOOKS_DIRS: &[&str] = &["textures", "meshes", "anim", "images", "fonts"];

fn fnv(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= u64::from(b);
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// Folds a length-prefixed field in (so two fields never run together).
fn field(h: &mut u64, bytes: &[u8]) {
    fnv(h, &(bytes.len() as u64).to_le_bytes());
    fnv(h, bytes);
}

/// The gameplay files under `root/rel`, sorted: (logical path, bytes). `top`: the top folder (`cars` keeps only
/// its text files: an added car's model is looks).
fn walk(root: &Path, rel: &str, top: &str, out: &mut Vec<(String, Vec<u8>)>) {
    let Ok(rd) = ob_core::dir_order::read_dir(root.join(rel)) else { return };
    for e in rd.into_iter().flatten() {
        let Some(name) = e.file_name().to_str().map(str::to_string) else { continue };
        let path = format!("{rel}/{name}");
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            if !LOOKS_DIRS.contains(&name.to_ascii_lowercase().as_str()) {
                walk(root, &path, top, out);
            }
        } else if ft.is_file() {
            let lower = name.to_ascii_lowercase();
            let looks = [".png", ".dds", ".gltf", ".glb", ".md"].iter().any(|x| lower.ends_with(x));
            let text_only = top == "cars" && !lower.ends_with(".toml");
            let looks = looks || (top == "world" && super::world_files::LOOKS.contains(&lower.as_str()));
            if !looks && !text_only && let Ok(b) = std::fs::read(e.path()) {
                out.push((path, b));
            }
        }
    }
}

/// The hash of the gameplay data of the folders `roots` (weakest first; pack ids are not part of it, only the
/// files): 0 when they hold none.
pub fn roots_hash(roots: &[(String, std::path::PathBuf)]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut any = false;
    for (_, root) in roots {
        for top in GAMEPLAY_DIRS {
            let mut files = Vec::new();
            walk(root, top, top, &mut files);
            for (p, b) in files {
                any = true;
                field(&mut h, p.as_bytes());
                field(&mut h, &b);
            }
        }
    }
    if any { h } else { 0 }
}

/// The hash of the gameplay edits of the map mods in force (props, collision, races, roads: not looks or lamps).
pub fn mods_hash(mods: &[(String, ob_map::tools::map::format::MapMod)]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut any = false;
    for (_, m) in mods {
        if m.props.is_empty() && m.races.is_empty() && m.collision.is_empty() && m.roads.is_empty() {
            continue;
        }
        any = true;
        for part in [serde_json::to_vec(&m.props), serde_json::to_vec(&m.races), serde_json::to_vec(&m.collision)] {
            field(&mut h, &part.unwrap_or_default());
        }
        // Only a mod with road edits has the part, so the others keep the hashes their recordings name.
        if !m.roads.is_empty() {
            field(&mut h, &serde_json::to_vec(&m.roads).unwrap_or_default());
        }
    }
    if any { h } else { 0 }
}

#[cfg(any(test, feature = "dev-harness"))]
thread_local! {
    static PINNED: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// Tests only: this thread's [`data_hash`] is `v` (None: the real one). The in-process game tests share one maps
/// folder, so mods that other tests enable at the same moment would move the hash of all enabled mods; a test that
/// records and replays pins the hash of its own mod, as a real run has with `--map-file` (that mod alone).
#[cfg(any(test, feature = "dev-harness"))]
pub fn pin_for_tests(v: Option<u64>) {
    PINNED.with(|p| p.set(v));
}

/// The hash of the gameplay data in force now: the map mods in use, the mounted packs and a test run's mod. 0: the
/// game's own data.
pub fn data_hash() -> u64 {
    #[cfg(any(test, feature = "dev-harness"))]
    if let Some(v) = PINNED.with(std::cell::Cell::get) {
        return v;
    }
    let mods = crate::tools::map::active();
    data_hash_of(&mods, &super::overlay_roots())
}

/// [`data_hash`] of the given map mods and pack folders: what a run of those alone has (a run of one mod file, with
/// no pack, is `data_hash_of(&[mod], &[])`).
pub fn data_hash_of(mods: &[(String, ob_map::tools::map::format::MapMod)], roots: &[(String, std::path::PathBuf)]) -> u64 {
    let (a, b) = (mods_hash(mods), roots_hash(roots));
    if a == 0 && b == 0 {
        return 0;
    }
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    fnv(&mut h, &a.to_le_bytes());
    fnv(&mut h, &b.to_le_bytes());
    h.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;


    fn put(root: &Path, rel: &str, bytes: &[u8]) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }

    #[test]
    fn a_pack_of_looks_only_leaves_the_hash_at_zero_and_a_gameplay_file_changes_it() {
        let sc = ob_testkit::Scratch::new("gameplay-looks");
        let d = sc.path().to_path_buf();
        put(&d, "textures/world/a.png", b"x");
        put(&d, "global/textures/images/world/b.dds", b"x");
        put(&d, "frontend/menu.bin", b"x");
        put(&d, "cars/NEW/meshes/m.glb", b"x");
        put(&d, "cars/NEW/model.bin", b"x");
        put(&d, "pack.toml", b"x");
        let roots = vec![("p".to_string(), d.clone())];
        assert_eq!(roots_hash(&roots), 0, "looks, menus and the manifest are not gameplay");
        put(&d, "records/car.toml", b"[a]\nmass = 1\n");
        let one = roots_hash(&roots);
        assert_ne!(one, 0);
        put(&d, "textures/world/a.png", b"changed");
        assert_eq!(roots_hash(&roots), one, "a texture changing leaves it");
        put(&d, "records/car.toml", b"[a]\nmass = 2\n");
        assert_ne!(roots_hash(&roots), one, "a record changing moves it");
    }

    #[test]
    fn a_map_mod_counts_by_its_props_races_and_collision_not_its_looks() {
        use ob_map::tools::map::format::{MapMod, PlacedLamp};
        let plain = MapMod::default();
        assert_eq!(mods_hash(&[("a".into(), plain.clone())]), 0);
        let lamp = PlacedLamp::new("l", "L4RA", Default::default());
        let with_lamp = MapMod { lamps: vec![lamp], ..plain };
        assert_eq!(mods_hash(&[("a".into(), with_lamp)]), 0, "a lamp is looks");
    }
}
