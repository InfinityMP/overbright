//! Animation and scenes from mod packs (docs/modding/animation.md, docs/modding/asset-format/animation.md §4): a pack
//! may change single channels of the world's, the cars' and the in-engine scenes' animations, and single entries of a
//! scene's characters, events and header, of a car's rest matrices and of the table the race scenes are picked from.
//!
//! | File in the pack | Changes |
//! |---|---|
//! | `world/<REGION>/anim/<any>.banks.toml` | channels of the region's world animations |
//! | `cars/<CAR>/anim/<any>.banks.toml`, `<any>.pivots.toml` | the car's part animations and their rest matrices |
//! | `scenes/<NAME>/anim/<any>.banks.toml`, `scene.toml`, `events.toml` | the in-engine scene |
//! | `global/anim/<any>.scene-table.toml` | which start and ending scenes a race may take |
//!
//! The packs are read weakest first over the game's own data. No pack, or no such file: nothing changes. A file that
//! does not read is left out whole, a channel that does not fit alone, each with one log line naming pack and file.

use std::path::{Path, PathBuf};

use ob_asset_format::Refusal;
use ob_asset_format::anim::keys::{self, Authored, ChannelChange, FromKeys};
use ob_asset_format::anim::merge::{List, Merged};
use ob_asset_format::anim::{self, Objects, banks, scene, table};
use ob_core::game_fs;
use ob_formats::formats::channel_data::Channel;
use ob_formats::formats::part_anim_data::{Keys, PartAnimations};
use ob_formats::formats::skeleton_data::Skeleton;

use super::ui_art::warn_once;
use crate::world::World;

/// The largest file read of a pack.
const MAX_BYTES: u64 = 32 << 20;

/// A pack's files of a unit's folder (`world/L4RA/anim`; the unit's name in any case) that end in `end`, by name.
fn files_of(root: &Path, unit: &[&str], end: &str) -> Vec<PathBuf> {
    let mut dir = root.to_path_buf();
    for name in unit {
        let Ok(rd) = ob_core::dir_order::read_dir(&dir) else { return Vec::new() };
        let found = rd.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name));
        let Some(e) = found else { return Vec::new() };
        dir = e.path();
    }
    if dir.is_file() {
        return vec![dir];
    }
    let Ok(rd) = ob_core::dir_order::read_dir(&dir) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| name_of(p).ends_with(end)).collect();
    v.sort();
    v
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let m = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if m.len() > MAX_BYTES {
        return Err(format!("larger than {MAX_BYTES} bytes"));
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

fn read_text(path: &Path) -> Result<String, String> {
    String::from_utf8(read(path)?).map_err(|_| "not UTF-8 text".into())
}

fn left_out(pack: &str, path: &Path, what: &str, why: impl std::fmt::Display) {
    warn_once(
        format!("anim:{}:{what}:{why}", path.display()),
        format_args!("mod pack {pack}: {}: {what} is not used: {why}", path.display()),
    );
}

/// The changes a bank file makes, and the channels left out with the reason.
pub fn read_changes(path: &Path) -> Result<(Vec<ChannelChange>, Vec<Refusal>), String> {
    let beside = |f: &str| read(&path.parent()?.join(f)).ok();
    keys::parse_changes(&read_text(path)?, &beside).map_err(|r| r.to_string())
}

/// The packs' channel changes of a unit: (pack, file, changes), weakest first.
fn changes(unit: &[&str]) -> Vec<(String, PathBuf, Vec<ChannelChange>)> {
    let mut out = Vec::new();
    for (pack, root) in super::overlay_roots() {
        for path in files_of(&root, unit, ".banks.toml") {
            match read_changes(&path) {
                Ok((c, bad)) => {
                    bad.iter().for_each(|r| left_out(&pack, &path, "a channel", r));
                    out.push((pack.clone(), path, c));
                }
                Err(why) => left_out(&pack, &path, "the file", why),
            }
        }
    }
    out
}

fn apply<T: FromKeys>(list: &mut Vec<(String, T)>, unit: &[&str], undecoded: &dyn Fn() -> Vec<String>) {
    for (pack, path, c) in changes(unit) {
        for r in keys::apply(list, &c, &|n| undecoded().iter().any(|u| u == n)) {
            left_out(&pack, &path, "a channel", r);
        }
    }
}

/// The game's file `base` with the packs' files of `unit` ending in `end` over it; None when no pack has one.
fn merged(
    unit: &[&str],
    end: &str,
    base: &dyn Fn() -> Option<String>,
    lists: &'static [List],
    check: &dyn Fn(&toml::Table) -> Result<(), Refusal>,
) -> Option<Merged> {
    let mut out: Option<Merged> = None;
    for (pack, root) in super::overlay_roots() {
        for path in files_of(&root, unit, end) {
            if out.is_none() {
                match base().map(|b| Merged::new(&b, lists)) {
                    Some(Ok(m)) => out = Some(m),
                    _ => {
                        left_out(&pack, &path, "the file", "the game's own file it changes does not read");
                        return None;
                    }
                }
            }
            let added = read_text(&path).and_then(|t| out.as_mut().expect("set above").add(&t, check).map_err(|r| r.to_string()));
            if let Err(why) = added {
                left_out(&pack, &path, "the file", why);
            }
        }
    }
    out
}

// ---- the world --------------------------------------------------------------------------------------------------

/// Puts the packs' channels over the world animations of `region`; whether a pack has any.
pub fn apply_world(world: &mut World, region: &str) -> bool {
    let all = changes(&["world", region, "anim"]);
    let any = !all.is_empty();
    for (pack, path, c) in all {
        for r in world.change_channels(&c) {
            left_out(&pack, &path, "a channel", r);
        }
    }
    any
}

/// The world animations of a running world read again, with the packs as they are now.
pub fn reload_world(world: &mut World, root: &Path, region: &str) -> Result<(), String> {
    world.reload_animations(root, region).map_err(|e| format!("TRACKS/{region}.BUN: {e}"))?;
    apply_world(world, region);
    Ok(())
}

/// The world-animation files of the mod folder `root` as (path in the folder, bytes): what a running test compares
/// to see an edit. The scenes, the cars' part animations and the save and credit texts are read when they are next
/// used.
pub fn world_files(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for unit in units_in(root, "world") {
        for path in files_of(root, &["world", &unit, "anim"], "") {
            let name = name_of(&path);
            if (name.ends_with(".banks.toml") || name.ends_with(".bin"))
                && let Ok(b) = read(&path)
            {
                out.push((format!("world/{unit}/anim/{name}"), b));
            }
        }
    }
    out
}

/// The folders of `root/kind`, sorted.
fn units_in(root: &Path, kind: &str) -> Vec<String> {
    let Ok(rd) = ob_core::dir_order::read_dir(root.join(kind)) else { return Vec::new() };
    let dirs = rd.flatten().filter(|e| e.path().is_dir());
    let mut v: Vec<String> = dirs.filter_map(|e| e.file_name().into_string().ok()).collect();
    v.sort();
    v
}

// ---- the cars ---------------------------------------------------------------------------------------------------

fn parts_file(root: &Path, car: &str) -> Option<PathBuf> {
    game_fs::find_in(root, &format!("CARS/{car}"), "PARTS_ANIMATIONS.BIN")
}

/// `CARS\<car>\PARTS_ANIMATIONS.BIN` with the packs' changes; None when the car has none (the game then has no
/// "PartsAnimations" for it and 0x433CD0 answers 1, shut, for every channel).
pub fn part_animations(root: &Path, car: &str) -> Option<PartAnimations> {
    let file = parts_file(root, car)?;
    let warn = |e: String| log::warn!("{car} PARTS_ANIMATIONS: {e}");
    let mut parts = anim::parts(&file).map_err(warn).ok()?;
    let unit = ["cars", car, "anim"];
    apply(&mut parts.channels, &unit, &Vec::new);
    let check = |d: &toml::Table| banks::parse_pivots(d).map(drop);
    if let Some(m) = merged(&unit, ".pivots.toml", &|| banks::pivots_text(&file), banks::PIVOT_LISTS, &check)
        && let Ok(p) = banks::pivot_matrices(&m.result())
    {
        parts.pivots = p;
    }
    PartAnimations::from_parts(car, parts.channels, parts.pivots).map_err(warn).ok()
}

// ---- the scenes -------------------------------------------------------------------------------------------------

/// The files of one in-engine scene (`ShopEnter1`) as the game reads them, with the packs' changes.
pub struct SceneFiles {
    name: String,
    root: PathBuf,
    /// The bundle's bytes, read only when the base set does not hold its objects as open files.
    file: Option<Vec<u8>>,
    header: Option<scene::Header>,
    characters: Vec<scene::Character>,
}

impl SceneFiles {
    /// The scene's bundle in the game folder, as a game path.
    pub fn bundle(name: &str) -> String {
        format!("NIS/Scene_{name}_BundleB.bun")
    }

    /// Opens the scene; an error without its bundle, or when a pack switches the scene off (the game then goes on as
    /// it does when the file is missing).
    pub fn open(root: &Path, name: &str) -> Result<SceneFiles, String> {
        let game_path = Self::bundle(name);
        let path = game_fs::path(root, &game_path);
        let open = scene::open_scene(&path);
        let mut s = SceneFiles { name: name.into(), root: root.into(), file: None, header: None, characters: Vec::new() };
        if open.is_none() || Objects::open(&path).is_none() {
            s.file = Some(game_fs::read(root, &game_path).map_err(|e| format!("{game_path}: {e}"))?);
        }
        (s.header, s.characters) = match (open, &s.file) {
            (Some(o), _) => (Some(o.header()), o.characters()),
            (None, Some(f)) => scene::original_scene(f),
            (None, None) => unreachable!("read above"),
        };
        let check = |d: &toml::Table| scene::parse(d).map(drop);
        let base = || scene::scene_text(&path, &game_path);
        if let Some(m) = merged(&["scenes", name, "scene.toml"], "", &base, scene::SCENE_LISTS, &check) {
            if m.disabled() {
                return Err(format!("the scene {name} is switched off by a mod pack"));
            }
            if let Ok(p) = scene::parse(&m.result()) {
                (s.header, s.characters) = (Some(p.header()), p.characters());
            }
        }
        Ok(s)
    }

    pub fn header(&self) -> Option<&scene::Header> {
        self.header.as_ref()
    }

    pub fn characters(&self) -> &[scene::Character] {
        &self.characters
    }

    fn objects(&self) -> Objects<'_> {
        match &self.file {
            Some(f) => Objects::of(f),
            None => Objects::open(&game_fs::path(&self.root, &Self::bundle(&self.name))).unwrap_or_default(),
        }
    }

    /// The channels whose name `want` accepts, in order.
    pub fn channels(&self, want: &dyn Fn(&str) -> bool) -> Vec<(String, Channel)> {
        let objects = self.objects();
        let mut list = objects.channels(want);
        for (pack, path, c) in changes(&["scenes", &self.name, "anim"]) {
            let c: Vec<_> = c.into_iter().filter(|c| want(&c.name)).collect();
            for r in keys::apply(&mut list, &c, &|n| objects.undecoded().iter().any(|u| u == n)) {
                left_out(&pack, &path, "a channel", r);
            }
        }
        list
    }

    pub fn skeletons(&self) -> Result<Vec<Skeleton>, String> {
        self.objects().skeletons()
    }

    /// The event track as its lines; empty when the scene has none.
    pub fn track(&self) -> String {
        let path = game_fs::path(&self.root, &format!("NIS/Scene_{}_EvtTrk.txt", self.name));
        let unit = ["scenes", &self.name[..], "events.toml"];
        let check = |d: &toml::Table| scene::parse_events(d).map(drop);
        merged(&unit, "", &|| scene::events_text(&path), scene::EVENT_LISTS, &check)
            .and_then(|m| scene::parse_events(&m.result()).ok())
            .map_or_else(|| scene::events(&path), |e| scene::track_text(&e))
    }
}

/// The table of race start and ending scenes (chunk 0x37070's body) with the packs' changes.
pub fn scene_table(root: &Path) -> Result<Vec<u8>, String> {
    let path = game_fs::path(root, "GLOBAL/InGameCommon.bun");
    let check = |d: &toml::Table| table::parse(d).map(drop);
    merged(&["global", "anim"], ".scene-table.toml", &|| table::table_text(&path), table::TABLE_LISTS, &check)
        .and_then(|m| table::parse(&m.result()).ok())
        .map_or_else(|| table::load(&path), Ok)
}

// ---- for the tools ----------------------------------------------------------------------------------------------

/// What a unit of the game animates, as the files a mod starts from.
#[derive(Default)]
pub struct Original {
    /// The channels as plain keys, in the game's order.
    pub channels: Vec<(String, Authored)>,
    /// The names of the channels this version does not read (they cannot be changed).
    pub undecoded: Vec<String>,
    /// The other files of the unit: (path in a mod's folder, text).
    pub files: Vec<(String, String)>,
}

/// The units with animations a mod can change: `world/<REGION>`, `cars/<CAR>`, `scenes/<NAME>` and `global`.
pub fn units(root: &Path) -> Vec<String> {
    let names = |dir: &str| -> Vec<String> {
        let Ok(rd) = ob_core::dir_order::read_dir(game_fs::path(root, dir)) else { return Vec::new() };
        let mut v: Vec<String> = rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
        v.sort();
        v
    };
    let mut out = vec!["global".to_string()];
    for f in names("TRACKS") {
        let region = f.to_ascii_uppercase();
        if let Some(r) = region.strip_suffix(".BUN").filter(|r| r.starts_with("L4R") && r.len() == 4) {
            out.push(format!("world/{r}"));
        }
    }
    let cars = names("CARS").into_iter().filter(|c| parts_file(root, c).is_some());
    out.extend(cars.map(|c| format!("cars/{}", c.to_ascii_uppercase())));
    let scenes = names("NIS");
    out.extend(
        scenes.iter().filter_map(|f| f.strip_prefix("Scene_")?.strip_suffix("_BundleB.bun")).map(|n| format!("scenes/{n}")),
    );
    out
}

/// A part animation's channel as keys; one without any (the part does not turn or does not move) as the one key that
/// leaves the part where it is.
fn part_keys(name: &str, k: &Keys) -> Authored {
    let rest: &[f32] = if name.ends_with("_q") { &[0.0, 0.0, 0.0, 1.0] } else { &[0.0; 3] };
    if k.values.is_empty() {
        Authored::of_keys(&Keys { width: rest.len() as u32, values: rest.to_vec(), frames: k.frames.max(1) })
    } else {
        Authored::of_keys(k)
    }
}

/// The animations of `unit` (as [`units`] names them) from the game's files, without any pack.
pub fn original(root: &Path, unit: &str) -> Result<Original, String> {
    let mut o = Original::default();
    let file = |name: String, text: Option<String>| text.map(|t| (format!("{unit}/{name}"), t));
    let objects = |path: &Path, o: &mut Original| -> Result<(), String> {
        let bytes = game_fs::read_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let found = Objects::of(&bytes);
        o.channels = found.channels(&|_| true).iter().map(|(n, c)| (n.clone(), Authored::of_channel(c))).collect();
        o.undecoded = found.undecoded();
        Ok(())
    };
    match unit.split_once('/') {
        Some(("world", r)) => objects(&game_fs::path(root, &format!("TRACKS/{r}.BUN")), &mut o)?,
        Some(("cars", car)) => {
            let path = parts_file(root, car).ok_or_else(|| format!("{unit}: the game has no part animations of it"))?;
            o.channels = anim::parts(&path)?.channels.iter().map(|(n, k)| (n.clone(), part_keys(n, k))).collect();
            o.files.extend(file("anim/PARTS_ANIMATIONS.pivots.toml".into(), banks::pivots_text(&path)));
        }
        Some(("scenes", name)) => {
            let game_path = SceneFiles::bundle(name);
            let path = game_fs::path(root, &game_path);
            objects(&path, &mut o)?;
            o.files.extend(file("scene.toml".into(), scene::scene_text(&path, &game_path)));
            let track = game_fs::path(root, &format!("NIS/Scene_{name}_EvtTrk.txt"));
            o.files.extend(file("events.toml".into(), scene::events_text(&track)));
        }
        None if unit == "global" => {
            let path = game_fs::path(root, "GLOBAL/InGameCommon.bun");
            o.files.extend(file("anim/InGameCommon.scene-table.toml".into(), table::table_text(&path)));
        }
        _ => return Err(format!("{unit}: not world/<REGION>, cars/<CAR>, scenes/<NAME> or global")),
    }
    Ok(o)
}

/// One animation file of a mod's folder as the game takes it.
pub struct Checked {
    /// The path in the mod's folder.
    pub file: String,
    /// How many channels or entries of it are used.
    pub used: usize,
    /// What is not used, with the reason.
    pub refused: Vec<String>,
}

/// Every animation file of the mod folder `dir` against the game's own data, as the game would take it alone.
pub fn check_mod(root: &Path, dir: &Path) -> Vec<Checked> {
    let mut out = Vec::new();
    let kinds = ["world", "cars", "scenes"].into_iter();
    let mut units: Vec<String> = kinds.flat_map(|k| units_in(dir, k).into_iter().map(move |u| format!("{k}/{u}"))).collect();
    units.push("global".into());
    // Two spellings of a folder are one unit, as for the game.
    let mut seen = std::collections::BTreeSet::new();
    units.retain(|u| seen.insert(u.to_ascii_lowercase()));
    for unit in units {
        let parts: Vec<&str> = unit.split('/').collect();
        let here = |sub: &str| files_of(dir, &[&parts[..], &[sub]].concat(), "");
        let mut files = here("anim");
        if parts[0] == "scenes" {
            files.extend(["scene.toml", "events.toml"].iter().flat_map(|f| here(f)));
        }
        let ends = [".banks.toml", ".pivots.toml", ".scene-table.toml", "scene.toml", "events.toml"];
        files.retain(|f| f.is_file() && ends.iter().any(|e| name_of(f).ends_with(e)));
        if files.is_empty() {
            continue;
        }
        let spelled = match parts[..] {
            [k @ ("world" | "cars"), n] => format!("{k}/{}", n.to_ascii_uppercase()),
            _ => unit.clone(),
        };
        let base = original(root, &spelled);
        for path in files {
            let file = path.strip_prefix(dir).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            let (used, refused) = match &base {
                Ok(base) => check_file(base, &path).unwrap_or_else(|why| (0, vec![why])),
                Err(why) => (0, vec![why.clone()]),
            };
            out.push(Checked { file, used, refused });
        }
    }
    out
}

/// How many entries of the file at `path` are used over `base`, and the refused ones.
fn check_file(base: &Original, path: &Path) -> Result<(usize, Vec<String>), String> {
    let name = name_of(path);
    if name.ends_with(".banks.toml") {
        let (c, bad) = read_changes(path)?;
        let total = c.len();
        let mut list: Vec<(String, Channel)> = base.channels.iter().map(|(n, k)| (n.clone(), Channel::from_keys(k))).collect();
        let odd = keys::apply(&mut list, &c, &|n| base.undecoded.iter().any(|u| u == n));
        return Ok((total - odd.len(), bad.iter().chain(&odd).map(|r| r.to_string()).collect()));
    }
    let kind = name.rsplitn(3, '.').nth(1).unwrap_or_default().to_string();
    let found = base.files.iter().find(|f| f.0.ends_with(&format!("{kind}.toml")));
    let (_, text) = found.ok_or("the game has no such file to change")?;
    let (lists, check): (&'static [List], fn(&toml::Table) -> Result<(), Refusal>) = match &kind[..] {
        "pivots" => (banks::PIVOT_LISTS, |d| banks::parse_pivots(d).map(drop)),
        "scene-table" => (table::TABLE_LISTS, |d| table::parse(d).map(drop)),
        "events" => (scene::EVENT_LISTS, |d| scene::parse_events(d).map(drop)),
        _ => (scene::SCENE_LISTS, |d| scene::parse(d).map(drop)),
    };
    let mut m = Merged::new(text, lists).map_err(|r| r.to_string())?;
    m.add(&read_text(path)?, &check).map_err(|r| r.to_string())?;
    Ok((1, Vec::new()))
}

#[cfg(test)]
mod tests;
