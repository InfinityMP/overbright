//! UI textures, fonts and menu packages from mod packs (docs/modding/hud-layout.md, "UI art"): a pack may change the
//! front end's and the HUD's pictures, fonts and screens, by the game's own names, on top of the original.
//!
//! - Textures: image files (PNG, or DDS) in `frontend/textures/images/` or `global/textures/images/ui/`, named by the
//!   texture's name hash (`0x1A2B3C4D.png`, as the texture editor writes it) or its name (`HUD_SPEEDO.png`). They
//!   are read by the UI texture loader (`texture_pack::roots` for `Domain::Ui`), the strongest pack first.
//! - Fonts: in `frontend/ui/fonts/` (every language) or `text/<language>/fonts/` (that language). `<FONT NAME>.toml`
//!   ([`ob_asset_format::ui::merge::font`]) changes single glyphs and fields of the font, or is a whole one;
//!   `<FONT NAME>.bin` is the body of the game's own font chunk (0x30201) and takes the font's place. Its glyph page
//!   is the UI texture of the page's name, replaced as any other.
//! - Menu packages (docs/modding/menus.md): `frontend/ui/packages/<NAME>.toml` changes single elements of the menu or
//!   HUD package of that name ([`ob_asset_format::ui::merge::package`]), takes its place or adds one.
//!
//! The packs are read weakest first; the stronger pack's file wins and the original is the base. Nothing in a pack, or
//! no pack: nothing changes. A file that does not read is left out with one log line naming pack, file and reason, and
//! the original (or the weaker pack's) stays.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

use crate::frontend::assets::Assets;
use ob_asset_format::ui::merge::{self, Applied};
use ob_core::fxhash::FxHashMap;
use ob_formats::formats::fe_font_data::Font;
use ob_formats::formats::feng_data::Package;
use ob_formats::formats::hash::{bin_hash, upper_hash};

/// Where a pack keeps the front end's texture images.
pub const FRONTEND_IMAGES: &str = "frontend/textures/images";
/// Where a pack keeps the in-game (HUD and global) texture images.
pub const GLOBAL_IMAGES: &str = "global/textures/images/ui";
/// Where a pack keeps the fonts every language shares.
pub const FONT_DIR: &str = "frontend/ui/fonts";
/// Where a pack keeps its changes of the menu and HUD packages.
pub const PACKAGE_DIR: &str = "frontend/ui/packages";
/// The largest font file read.
pub const MAX_FONT_BYTES: u64 = 1 << 20;
/// The largest package file read (the game's own largest is a fifth of it).
pub const MAX_PACKAGE_BYTES: u64 = 4 << 20;

/// The folders of one pack that hold UI texture images, in the order they are read.
pub fn texture_dirs_of(root: &Path) -> Vec<PathBuf> {
    [FRONTEND_IMAGES, GLOBAL_IMAGES].iter().map(|d| root.join(d)).filter(|d| d.is_dir()).collect()
}

/// The folders of one pack that hold fonts for `language`, weakest first (the shared ones, then the language's own).
pub fn font_dirs_of(root: &Path, language: &str) -> Vec<PathBuf> {
    let own = root.join("text").join(language.to_ascii_lowercase()).join("fonts");
    [root.join(FONT_DIR), own].into_iter().filter(|d| d.is_dir()).collect()
}

#[derive(Default)]
struct Mounted {
    /// (pack id, folder), the strongest pack first.
    textures: Vec<(String, PathBuf)>,
    /// (pack id, pack folder), weakest first.
    packs: Vec<(String, PathBuf)>,
}

static MOUNTED: RwLock<Mounted> = RwLock::new(Mounted { textures: Vec::new(), packs: Vec::new() });
static WARNED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Logs `msg` once per `key` for the life of the process (a font file is read for every `Assets::load`).
pub fn warn_once(key: String, msg: impl std::fmt::Display) {
    let mut w = WARNED.lock().unwrap_or_else(|e| e.into_inner());
    if !w.contains(&key) {
        w.push(key);
        log::warn!("{msg}");
    }
}

/// Mounts the UI art of the packs (weakest first, as `mod_packs::mount` has them). Empty: nothing.
pub fn mount(roots: &[(String, PathBuf)]) {
    let mut m = Mounted::default();
    for (id, root) in roots.iter().rev() {
        for d in texture_dirs_of(root) {
            m.textures.push((id.clone(), d));
        }
    }
    m.packs = roots.to_vec();
    let (t, f) = (m.textures.len(), roots.iter().filter(|r| !font_dirs_of(&r.1, "").is_empty()).count());
    if t + f > 0 {
        log::info!(
            "UI art from mod packs: texture folders in {}, fonts in {}",
            m.textures.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(", "),
            roots.iter().filter(|r| !font_dirs_of(&r.1, "").is_empty()).map(|r| r.0.as_str()).collect::<Vec<_>>().join(", ")
        );
    }
    *MOUNTED.write().unwrap_or_else(|e| e.into_inner()) = m;
}

/// The mounted packs' UI texture folders, the strongest first. None mounted: empty (the native path).
pub fn texture_dirs() -> Vec<PathBuf> {
    MOUNTED.read().unwrap_or_else(|e| e.into_inner()).textures.iter().map(|t| t.1.clone()).collect()
}

/// The file `path`, at most `max` bytes of it.
fn read_capped(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > max {
        return Err(format!("larger than {max} bytes"));
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

fn read_text(path: &Path, max: u64) -> Result<String, String> {
    String::from_utf8(read_capped(path, max)?).map_err(|_| "not UTF-8 text".to_string())
}

/// The entries of a file that were left out, as one phrase each.
fn phrases(bad: Vec<ob_asset_format::Refusal>) -> Vec<String> {
    bad.into_iter().map(|r| r.to_string()).collect()
}

/// The font the file `path` makes of `below` (the font of its name as the layers below have it), and the entries of
/// the file left out; the reason when it cannot be used.
pub fn read_font(path: &Path, below: Option<&Font>) -> Result<(Font, Vec<String>), String> {
    if has_extension(path, "toml") {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        return match merge::font(&read_text(path, MAX_FONT_BYTES)?, stem, below).map_err(|r| r.to_string())? {
            Applied::Changed(f, bad) => Ok((f, phrases(bad))),
            Applied::Added(f) => Ok((f, Vec::new())),
        };
    }
    let f = ob_asset_format::ui::font_of_chunk(&read_capped(path, MAX_FONT_BYTES)?)?;
    merge::check_font(&f)?;
    Ok((f, Vec::new()))
}

/// The package the file `path` makes of `below`, as [`read_font`].
pub fn read_package(path: &Path, below: Option<&Package>) -> Result<(Package, Vec<String>), String> {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    match merge::package(&read_text(path, MAX_PACKAGE_BYTES)?, stem, below).map_err(|r| r.to_string())? {
        Applied::Changed(p, bad) => Ok((p, phrases(bad))),
        Applied::Added(p) => Ok((p, Vec::new())),
    }
}

fn has_extension(p: &Path, x: &str) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(x))
}

fn is_toml_file(p: &Path) -> bool {
    has_extension(p, "toml") && p.is_file()
}

/// The font files of a folder: the binary ones, then the open ones, which change what is there by then.
fn font_files(dir: &Path) -> Vec<PathBuf> {
    let mut v = sorted(dir, |p| has_extension(p, "bin") && p.is_file());
    v.extend(sorted(dir, is_toml_file));
    v
}

/// The package files of a pack, sorted.
fn package_files(root: &Path) -> Vec<PathBuf> {
    sorted(&root.join(PACKAGE_DIR), is_toml_file)
}

fn sorted(dir: &Path, keep: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = ob_core::dir_order::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| keep(p)).collect();
    v.sort();
    v
}

/// The key a font file is known by: the hash of its upper-cased stem, as the game looks fonts up.
fn font_key(path: &Path) -> Option<(String, u32)> {
    let stem = path.file_stem()?.to_str()?.to_string();
    let hash = bin_hash(&stem.to_uppercase());
    Some((stem, hash))
}

/// The packs whose fonts and packages count, weakest first: the mounted ones, then the mod of a Studio test run.
fn layers() -> Vec<(String, PathBuf)> {
    super::with_test_mod(MOUNTED.read().unwrap_or_else(|e| e.into_inner()).packs.clone())
}

/// Says once what of the file `path` is not used.
fn report_left_out(id: &str, what: &str, path: &Path, bad: &[String]) {
    for why in bad {
        warn_once(format!("{}:{why}", path.display()), format_args!("mod pack {id}: {what}: an entry is left out: {why}"));
    }
}

/// Puts the mounted packs' fonts over `fonts` (the original's), weakest pack first, so the strongest wins. A file
/// that does not read is logged once and leaves the font below it.
pub fn apply_fonts(fonts: &mut HashMap<u32, Font>, language: &str) {
    for (id, root) in layers() {
        for path in font_dirs_of(&root, language).iter().flat_map(|d| font_files(d)) {
            let Some((stem, hash)) = font_key(&path) else { continue };
            match read_font(&path, fonts.get(&hash)) {
                Ok((f, bad)) => {
                    report_left_out(&id, &format!("font {stem}"), &path, &bad);
                    fonts.insert(hash, f);
                }
                Err(why) => warn_once(
                    format!("{}:{why}", path.display()),
                    format_args!("mod pack {id}: font {stem} is not used: {why}; the font stays as it was"),
                ),
            }
        }
    }
}

/// The key `stem` has in `packages`, in any case.
fn package_key(packages: &FxHashMap<String, Package>, stem: &str) -> Option<String> {
    if packages.contains_key(stem) {
        return Some(stem.to_string());
    }
    packages.keys().find(|k| k.eq_ignore_ascii_case(stem)).cloned()
}

/// Puts the mounted packs' package files over `packages` (the original's, by name without `.fng`), weakest pack
/// first. A file that does not read is logged once and leaves the package below it; with no such file nothing is
/// touched.
pub fn apply_packages(packages: &mut FxHashMap<String, Package>) {
    for (id, root) in layers() {
        for path in package_files(&root) {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            let key = package_key(packages, stem);
            match read_package(&path, key.as_ref().and_then(|k| packages.get(k))) {
                Ok((p, bad)) => {
                    report_left_out(&id, &format!("menu package {stem}"), &path, &bad);
                    packages.insert(key.unwrap_or_else(|| stem.to_string()), p);
                }
                Err(why) => warn_once(
                    format!("{}:{why}", path.display()),
                    format_args!("mod pack {id}: menu package {stem} is not used: {why}; the package stays as it was"),
                ),
            }
        }
    }
}

/// The files of the mod folder `root` that [`apply_fonts`] and [`apply_packages`] read for `language`, and the HUD
/// layout, as (path in the folder, bytes): what a running test compares to see an edit.
pub fn ui_files(root: &Path, language: &str) -> Vec<(String, Vec<u8>)> {
    let fonts = font_dirs_of(root, language).into_iter().flat_map(|d| font_files(&d));
    let all = package_files(root).into_iter().chain(fonts).chain([root.join(crate::hud_layout::FILE)]);
    all.filter_map(|p| {
        let rel = p.strip_prefix(root).ok()?.to_str()?.replace('\\', "/");
        Some((rel, std::fs::read(&p).ok()?))
    })
    .collect()
}

/// The game's own fonts for `language` to start a mod's from: (font name, the open file's text), the shared ones
/// first (`GLOBAL/GLOBALA.BUN`), then the language's, each name once.
pub fn original_fonts(root: &Path, language: &str) -> anyhow::Result<Vec<(String, String)>> {
    let files = ["GLOBAL/GLOBALA.BUN".to_string(), ob_settings::qol::language::text_file_of(language)];
    ob_asset_format::ui::texts(root, &files, ob_asset_format::ui::What::Fonts, None).map_err(anyhow::Error::msg)
}

/// The game's own menu and HUD packages as (name, the open file's text), in the order the game loads them; `only`:
/// that one.
pub fn original_packages(root: &Path, only: Option<&str>) -> anyhow::Result<Vec<(String, String)>> {
    let files = crate::frontend::assets::asset_files(ob_settings::qol::language::DEFAULT_LANGUAGE);
    ob_asset_format::ui::texts(root, &files, ob_asset_format::ui::What::Packages, only).map_err(anyhow::Error::msg)
}

/// How many UI texture files, font files and package files the folder `root` holds (no game needed; nothing is
/// decoded).
pub fn counts(root: &Path, language: &str) -> (usize, usize, usize) {
    let t = texture_dirs_of(root)
        .iter()
        .map(|d| sorted(d, |p| p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("png") || e.eq_ignore_ascii_case("dds"))).len())
        .sum();
    let f = font_dirs_of(root, language).iter().map(|d| font_files(d).len()).sum();
    (t, f, package_files(root).len())
}

/// What kind of art an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Texture,
    Font,
    Package,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Texture => "texture",
            Kind::Font => "font",
            Kind::Package => "menu package",
        }
    }
}

/// What a file of a pack does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// It replaces the game's texture or font of that name.
    Replaces,
    /// An open font or package file: it changes the game's, but for the entries left out (the reasons).
    Changes(Vec<String>),
    /// A font or package of a name the game does not have: it is added.
    Adds,
    /// A stronger pack has the same one (its id).
    Overruled(String),
    /// Not a texture or font of the game, so nothing draws it.
    Unknown,
    /// It does not read (the reason); the original is used.
    Broken(String),
}

/// One file of a pack's UI art.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    /// The game's name (as the file names it).
    pub name: String,
    pub file: PathBuf,
    pub state: State,
}

impl Item {
    /// A short line: `texture HUD_SPEEDO: replaces the original`.
    pub fn line(&self) -> String {
        let what = self.kind.word();
        let state = match &self.state {
            State::Replaces => "replaces the original".to_string(),
            State::Changes(bad) if bad.is_empty() => "changes the original".to_string(),
            State::Changes(bad) => format!("changes the original, {} left out ({})", bad.len(), bad.join("; ")),
            State::Adds => format!("a {what} the game does not have, added"),
            State::Overruled(p) => format!("overruled by {p}"),
            State::Unknown => "not a texture of the game, not used".to_string(),
            State::Broken(why) => format!("does not read ({why}), the original is used"),
        };
        format!("{what} {}: {state}", self.name)
    }
}

/// The hash a texture file's stem names: 8 hex digits (with or without `0x`), else the upper-cased name's.
fn stem_hash(stem: &str) -> u32 {
    let s = stem.strip_prefix("0x").or_else(|| stem.strip_prefix("0X")).unwrap_or(stem);
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        u32::from_str_radix(s, 16).unwrap_or(0)
    } else {
        upper_hash(stem)
    }
}

/// The UI art of one pack folder `root`, as a pack would apply it over `assets`: each file, with what it does.
/// `overruled` maps the keys a stronger pack has to its id (pass an empty map for one folder alone).
pub fn scan(root: &Path, assets: &Assets, language: &str, overruled: &mut HashMap<(Kind, u32), String>, pack: &str) -> Vec<Item> {
    let mut out = Vec::new();
    let image = |p: &Path| p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "dds"));
    for dir in texture_dirs_of(root) {
        for path in sorted(&dir, image) {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            let hash = stem_hash(stem);
            let known = assets.textures.contains_key(&hash);
            let state = if !known {
                State::Unknown
            } else if let Err(why) = super::super::render::enh::assets::texture_pack::validate(&path) {
                State::Broken(why)
            } else if let Some(by) = overruled.get(&(Kind::Texture, hash)) {
                State::Overruled(by.clone())
            } else {
                overruled.insert((Kind::Texture, hash), pack.to_string());
                State::Replaces
            };
            let name = assets.textures.get(&hash).map_or(stem.to_string(), |t| t.name.clone());
            out.push(Item { kind: Kind::Texture, name, file: path, state });
        }
    }
    for path in font_dirs_of(root, language).iter().rev().flat_map(|d| font_files(d)) {
        let Some((stem, hash)) = font_key(&path) else { continue };
        let open = has_extension(&path, "toml");
        let state = match read_font(&path, assets.fonts.get(&hash)) {
            Err(why) => State::Broken(why),
            // An open file changes what is below it, so several count side by side.
            Ok((_, bad)) if open && assets.fonts.contains_key(&hash) => State::Changes(bad),
            Ok(_) => match overruled.get(&(Kind::Font, hash)) {
                Some(by) => State::Overruled(by.clone()),
                None => {
                    overruled.insert((Kind::Font, hash), pack.to_string());
                    if assets.fonts.contains_key(&hash) { State::Replaces } else { State::Adds }
                }
            },
        };
        out.push(Item { kind: Kind::Font, name: stem, file: path, state });
    }
    for path in package_files(root) {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        let below = package_key(&assets.packages, stem).and_then(|k| assets.packages.get(&k));
        let state = match read_package(&path, below) {
            Err(why) => State::Broken(why),
            Ok((_, bad)) if below.is_some() => State::Changes(bad),
            Ok(_) => State::Adds,
        };
        out.push(Item { kind: Kind::Package, name: stem.to_string(), file: path.clone(), state });
    }
    out
}

/// The UI art of every mounted pack over `assets`, the strongest pack first: (pack id, its items).
pub fn report(assets: &Assets, language: &str) -> Vec<(String, Vec<Item>)> {
    let packs = MOUNTED.read().unwrap_or_else(|e| e.into_inner()).packs.clone();
    let mut overruled = HashMap::new();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (id, root) in packs.iter().rev() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let items = scan(root, assets, language, &mut overruled, id);
        if !items.is_empty() {
            out.push((id.clone(), items));
        }
    }
    out
}

#[cfg(test)]
mod tests;
