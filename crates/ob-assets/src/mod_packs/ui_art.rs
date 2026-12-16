//! UI textures and fonts from mod packs (docs/modding/hud-layout.md, "UI art"): a pack may replace the front end's and
//! the HUD's pictures and fonts, by the game's own names, on top of the original.
//!
//! - Textures: image files (PNG, or DDS) in `frontend/textures/images/` or `global/textures/images/ui/`, named by the
//!   texture's name hash (`0x1A2B3C4D.png`, as the texture editor writes it) or its name (`HUD_SPEEDO.png`). They
//!   are read by the UI texture loader (`texture_pack::roots` for `Domain::Ui`), the strongest pack first.
//! - Fonts: files `<FONT NAME>.bin` in `frontend/ui/fonts/` (every language) or `text/<language>/fonts/` (that
//!   language), each the body of the game's own font chunk (0x30201: the name, the texture name and the `FNTF` glyph
//!   table, [`Font::parse`](crate::frontend::feng::font::Font::parse)). A font replaces the font of the same name; its
//!   glyph page is the UI texture of the page's name, replaced as any other.
//!
//! The packs are read weakest first; the stronger pack's file wins and the original is the base. Nothing in a pack, or
//! no pack: nothing changes. A file that does not read is left out with one log line naming pack, file and reason, and
//! the original (or the weaker pack's) stays.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

use crate::frontend::assets::Assets;
use crate::frontend::feng::font::Font;
use ob_formats::formats::hash::{bin_hash, upper_hash};

/// Where a pack keeps the front end's texture images.
pub const FRONTEND_IMAGES: &str = "frontend/textures/images";
/// Where a pack keeps the in-game (HUD and global) texture images.
pub const GLOBAL_IMAGES: &str = "global/textures/images/ui";
/// Where a pack keeps the fonts every language shares.
pub const FONT_DIR: &str = "frontend/ui/fonts";
/// The largest font file read.
pub const MAX_FONT_BYTES: u64 = 1 << 20;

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

/// Reads the font file `path` as the game would read the chunk body; the reason when it cannot be used.
pub fn read_font(path: &Path) -> Result<Font, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_FONT_BYTES {
        return Err(format!("larger than {MAX_FONT_BYTES} bytes"));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let f = Font::parse(&bytes).map_err(|e| e.to_string())?;
    if f.glyphs.is_empty() {
        return Err("no glyphs".into());
    }
    if !(f.line_height > 0.0 && f.line_height <= 512.0) {
        return Err(format!("line height {} is out of range", f.line_height));
    }
    if !f.texture_size.iter().all(|s| s.is_finite() && *s >= 1.0 && *s <= 16384.0) {
        return Err("the glyph page size is out of range".into());
    }
    Ok(f)
}

fn is_font_file(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin")) && p.is_file()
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

/// Puts the mounted packs' fonts over `fonts` (the original's), weakest pack first, so the strongest wins. A file
/// that does not read is logged once and leaves the font below it.
pub fn apply_fonts(fonts: &mut HashMap<u32, Font>, language: &str) {
    let packs = MOUNTED.read().unwrap_or_else(|e| e.into_inner()).packs.clone();
    for (id, root) in packs {
        for dir in font_dirs_of(&root, language) {
            for path in sorted(&dir, is_font_file) {
                let Some((stem, hash)) = font_key(&path) else { continue };
                match read_font(&path) {
                    Ok(f) => {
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
}

/// The game's own fonts for `language` as font files to start a mod's from: (font name, the font chunk's body), the
/// shared ones first (`GLOBAL/GLOBALA.BUN`), then the language's, each name once.
pub fn original_fonts(root: &Path, language: &str) -> anyhow::Result<Vec<(String, Vec<u8>)>> {
    use ob_formats::formats::bundle::{chunks, walk};
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    for file in ["GLOBAL/GLOBALA.BUN".to_string(), ob_settings::qol::language::text_file_of(language)] {
        let data = crate::frontend::assets::read_bundle(&ob_core::game_fs::path(root, &file))?;
        walk(chunks(&data, 0), &mut |c| {
            if c.id == 0x30201
                && let Ok(f) = Font::parse(c.body)
                && !out.iter().any(|(n, _)| n.eq_ignore_ascii_case(&f.name))
            {
                out.push((f.name.clone(), c.body.to_vec()));
            }
        });
    }
    Ok(out)
}

/// How many UI texture files and font files the folder `root` holds (no game needed; nothing is decoded).
pub fn counts(root: &Path, language: &str) -> (usize, usize) {
    let t = texture_dirs_of(root)
        .iter()
        .map(|d| sorted(d, |p| p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("png") || e.eq_ignore_ascii_case("dds"))).len())
        .sum();
    let f = font_dirs_of(root, language).iter().map(|d| sorted(d, is_font_file).len()).sum();
    (t, f)
}

/// What kind of art an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Texture,
    Font,
}

/// What a file of a pack does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// It replaces the game's texture or font of that name.
    Replaces,
    /// A font of a name the game does not have: it is added.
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
        let what = match self.kind {
            Kind::Texture => "texture",
            Kind::Font => "font",
        };
        let state = match &self.state {
            State::Replaces => "replaces the original".to_string(),
            State::Adds => "a font the game does not have, added".to_string(),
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
    for dir in font_dirs_of(root, language).into_iter().rev() {
        for path in sorted(&dir, is_font_file) {
            let Some((stem, hash)) = font_key(&path) else { continue };
            let state = match read_font(&path) {
                Err(why) => State::Broken(why),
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
