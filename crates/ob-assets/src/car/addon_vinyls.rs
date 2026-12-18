//! Add-on vinyls (docs/modding/add-on-vinyls.md): vinyls a mod pack adds to the Graphics Shop for the cars it has
//! art for. The trace of the original's vinyls is docs/modding/asset-format/textures.md section 13.
//!
//! A pack declares them in `vinyls/vinyls.toml`, with the pictures beside it:
//!
//! ```toml
//! [[vinyl]]
//! id = "flames_pro"        # [A-Z0-9_]{1,24} after upper-casing; the image is named <skin_name>_OB_<ID>
//! group = "Flames"         # one of the 28 shop groups (a name, or the kind number 0..=27)
//! level = 1                # 1..=3: price and unlock by level, as the base vinyls
//! remap = true             # REMAP: the picture's red, green and blue weigh the layer's colours 1 to 3
//! colours = 3              # NUMREMAPCOLOURS, 0..=3 (with remap)
//! unique = false           # NUMCOLOURS 0x40: takes the whole car, as the unique vinyls
//! label = "Pro Flames"     # what the shop shows
//! cars = "with-art"        # "with-art" (default) or a list of car names
//! ```
//!
//! ```text
//! vinyls/images/<ID>/<CAR>.png        the vinyl on car <CAR> (its skin name), 512 x 512 in that car's skin layout
//! vinyls/images/<ID>/<CAR>.mask.png   its mask (green channel; grey works); without one the picture's alpha is it
//! ```
//!
//! # What keeps native saves and native play native
//!
//! * A pack vinyl is a part of slot 0x40..=0x43 in a group of its own per car, met by those slots' walks after
//!   the original's two groups ([`PartDb::add_walk`]), so no original vinyl's place (the owned-part bit) moves.
//! * A pack vinyl is listed for a car **only when the pack has that car's art** (the native vinyls stay on every
//!   car, as in the original).
//! * Its hash is known to [`super::addon_parts::Declared`], so the native save never names it and the sidecar keeps
//!   it as it keeps an add-on part. With the pack off the layer comes back empty and the build keeps the hash.
//! * With no `vinyls/` folder in a pack nothing here runs.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::part_data::{Part, PartDb, SLOT_TYPES};
use ob_formats::formats::texture_data::{Blend, PixelFormat, Texture};

/// Where a pack declares its vinyls.
pub const FILE: &str = "vinyls/vinyls.toml";
/// The folder of the pictures, relative to the pack.
pub const IMAGES: &str = "vinyls/images";
/// The longest shop name (as the add-on parts').
pub const NAME_MAX: usize = super::addon_parts::NAME_MAX;
/// The side of a skin: a picture of another size is scaled to it.
pub const SIDE: u32 = 512;
/// The vinyl layers' slots.
pub const LAYER_SLOTS: std::ops::RangeInclusive<u8> = 0x40..=0x43;
/// The brand every base vinyl has (BRAND_NAME 0xEBB03E66; docs/modding/asset-format/textures.md 13.1).
const BASE_BRAND: u32 = 0x0019_E1DB;
/// NUMCOLOURS of an ordinary vinyl, and of a unique one (0x50EE90).
const COLOURS_ORDINARY: u32 = 0x10;
const COLOURS_UNIQUE: u32 = 0x40;

/// The 28 shop groups by kind (0x546040), as the original names them without the `VINYL_GROUP_` prefix.
const GROUPS: [&str; 28] = [
    "TEAR",
    "TEAR_SET",
    "STRIPES",
    "STRIPES_SET",
    "SPLASH",
    "SPLASH_SET",
    "MODERN",
    "MODERN_SET",
    "FLAMES",
    "FLAMES_SET",
    "LIGHTNING",
    "LIGHTNING_SET",
    "RACING",
    "RACING_SET",
    "FLAG",
    "FLAG_SET",
    "TRIBAL",
    "TRIBAL_SET",
    "WILD",
    "WILD_SET",
    "HOOD",
    "AFTERMARKET",
    "MANUFACTURER",
    "BODY",
    "UNIQUE",
    "TOP_LAYER",
    "ART_FACTORY",
    "CONTEST",
];

/// The kind of a shop group named `text` (`Flames`, `flame set`, `VINYL_GROUP_TEAR`, or the number).
pub fn group_kind(text: &str) -> Option<u8> {
    if let Ok(n) = text.trim().parse::<u8>() {
        return (n < 28).then_some(n);
    }
    let norm: String =
        text.trim().to_ascii_uppercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let norm = norm.strip_prefix("VINYL_GROUP_").unwrap_or(&norm).to_string();
    let pos = |n: &str| GROUPS.iter().position(|g| *g == n);
    pos(&norm)
        .or_else(|| norm.strip_suffix("_SET").and_then(|b| pos(&format!("{b}S_SET"))))
        .or_else(|| pos(&format!("{norm}S")))
        .map(|p| p as u8)
}

/// The original's name of shop group `kind`, as a title (`Tear Set`).
pub fn group_name(kind: u8) -> String {
    GROUPS.get(kind as usize).map_or_else(
        || kind.to_string(),
        |g| g.split('_').map(|w| format!("{}{}", &w[..1], w[1..].to_ascii_lowercase())).collect::<Vec<_>>().join(" "),
    )
}

/// Which cars a vinyl is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cars {
    /// Every car the pack has art for.
    WithArt,
    /// These cars (those of them the pack has art for).
    List(Vec<String>),
}

/// One vinyl as a pack declares it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewVinyl {
    /// The pack's id.
    pub source: String,
    /// The pack's folder (the pictures are read from it).
    pub root: PathBuf,
    /// The id, upper-cased.
    pub id: String,
    pub kind: u8,
    pub level: u8,
    pub remap: bool,
    pub colours: u8,
    pub unique: bool,
    /// What the shop shows.
    pub label: String,
    pub cars: Cars,
}

impl NewVinyl {
    /// The image's name part (the TEXTURE string): the picture of car C is `<C>_OB_<ID>` and its mask `..._MASK`.
    pub fn texture(&self) -> String {
        format!("OB_{}", self.id)
    }

    /// The part's hash: the same in every session, for every car.
    pub fn hash(&self) -> u32 {
        bin_hash(&self.texture())
    }

    /// The cars this vinyl is listed for: those the pack has a picture for, and the list names when it names some.
    pub fn art_cars(&self) -> Vec<String> {
        let mut out = Vec::new();
        let Some(dir) = image_dir(&self.root, &self.id) else { return out };
        let Ok(rd) = ob_core::dir_order::read_dir(dir) else { return out };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_ascii_uppercase();
            let Some(stem) = n.strip_suffix(".PNG") else { continue };
            if stem.ends_with(".MASK") || stem == "ICON" || stem.is_empty() {
                continue;
            }
            let listed = match &self.cars {
                Cars::WithArt => true,
                Cars::List(l) => l.iter().any(|c| c.eq_ignore_ascii_case(stem)),
            };
            if listed && !out.iter().any(|c| c == stem) {
                out.push(stem.to_string());
            }
        }
        out.sort();
        out
    }
}

/// The folder of a vinyl's pictures in a pack: `vinyls/images/<ID>` in any case.
fn image_dir(root: &Path, id: &str) -> Option<PathBuf> {
    let exact = root.join(IMAGES).join(id);
    if exact.is_dir() {
        return Some(exact);
    }
    ob_core::dir_order::find_ci(&root.join(IMAGES), id, ob_core::dir_order::Kind::Dir)
}

/// A file of `dir` named `name` in any case.
fn file_in(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.is_file() {
        return Some(exact);
    }
    ob_core::dir_order::find_ci(dir, name, ob_core::dir_order::Kind::File)
}

/// The declarations of one `vinyls/vinyls.toml` (`source`: the pack's id, `root`: its folder). A file that does not
/// read is the reason.
pub fn read_declarations(text: &str, source: &str, root: &Path) -> Result<Vec<NewVinyl>, String> {
    let t: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
    let Some(list) = t.get("vinyl") else { return Ok(Vec::new()) };
    let list = list.as_array().ok_or("`vinyl` is not a list")?;
    let mut out = Vec::new();
    for (i, e) in list.iter().enumerate() {
        let id =
            e.get("id").and_then(toml::Value::as_str).ok_or(format!("vinyl {}: no `id`", i + 1))?.to_ascii_uppercase();
        let group = match e.get("group") {
            Some(toml::Value::String(s)) => s.clone(),
            Some(toml::Value::Integer(n)) => n.to_string(),
            _ => return Err(format!("vinyl {id}: no `group`")),
        };
        let kind = group_kind(&group).ok_or(format!("vinyl {id}: `{group}` is no shop group"))?;
        let level = match e.get("level") {
            None => 1,
            Some(l) => l
                .as_integer()
                .and_then(|l| u8::try_from(l).ok())
                .ok_or(format!("vinyl {id}: `level` is not a number"))?,
        };
        let flag = |k: &str| e.get(k).and_then(toml::Value::as_bool).unwrap_or(false);
        let remap = flag("remap");
        let colours = match e.get("colours") {
            None => u8::from(remap) * 3,
            Some(c) => c
                .as_integer()
                .and_then(|c| u8::try_from(c).ok())
                .ok_or(format!("vinyl {id}: `colours` is not a number"))?,
        };
        let label = e.get("label").and_then(toml::Value::as_str).map_or_else(|| id.replace('_', " "), str::to_string);
        let cars = match e.get("cars") {
            None => Cars::WithArt,
            Some(toml::Value::String(s)) if s == "with-art" => Cars::WithArt,
            Some(toml::Value::Array(l)) => Cars::List(
                l.iter()
                    .map(|v| v.as_str().map(str::to_string).ok_or(format!("vinyl {id}: a car name is not text")))
                    .collect::<Result<_, _>>()?,
            ),
            Some(_) => return Err(format!("vinyl {id}: `cars` is \"with-art\" or a list of names")),
        };
        out.push(NewVinyl {
            source: source.to_string(),
            root: root.to_path_buf(),
            id,
            kind,
            level,
            remap,
            colours,
            unique: flag("unique"),
            label,
            cars,
        });
    }
    Ok(out)
}

/// What is wrong with one declaration on its own, or None.
fn problem(v: &NewVinyl) -> Option<String> {
    if v.id.is_empty()
        || v.id.len() > 24
        || !v.id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    {
        return Some("the id is 1 to 24 letters, digits or underscores".into());
    }
    if !(1..=3).contains(&v.level) {
        return Some(format!("level {}: an added vinyl is level 1 to 3", v.level));
    }
    if v.colours > 3 {
        return Some("`colours` is 0 to 3".into());
    }
    if v.colours > 0 && !v.remap {
        return Some("`colours` needs `remap = true`".into());
    }
    if v.label.is_empty() || v.label.len() > NAME_MAX || !v.label.is_ascii() {
        return Some(format!("the label must be 1 to {NAME_MAX} plain characters"));
    }
    if v.source.contains('/') {
        return Some("the pack id holds a slash".into());
    }
    None
}

/// What is wrong with a mod's declarations before the game is read (Studio's Cars workspace): per declaration, in
/// order, a problem or None. `cars` are the names a vinyl may be for (the game's and the mod's own).
pub fn check(vinyls: &[NewVinyl], cars: &[String]) -> Vec<Option<String>> {
    let mut seen = HashSet::new();
    vinyls
        .iter()
        .map(|v| {
            if let Some(p) = problem(v) {
                return Some(p);
            }
            if !seen.insert(v.hash()) {
                return Some("a vinyl of this id is declared twice".into());
            }
            let art = v.art_cars();
            if art.is_empty() {
                return Some(format!("no picture in {IMAGES}/{}/<CAR>.png", v.id));
            }
            let unknown: Vec<&String> = art.iter().filter(|c| !cars.iter().any(|k| k == *c)).collect();
            (!unknown.is_empty()).then(|| {
                format!(
                    "no car {} (a picture for it is not used)",
                    unknown.iter().map(|c| c.as_str()).collect::<Vec<_>>().join(", ")
                )
            })
        })
        .collect()
}

/// One vinyl that is in force.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddedVinyl {
    pub source: String,
    pub id: String,
    pub hash: u32,
    pub label: String,
    /// The cars it is listed for.
    pub cars: Vec<String>,
}

/// A declaration left out, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub source: String,
    pub id: String,
    pub why: String,
}

/// What [`apply`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub vinyls: Vec<AddedVinyl>,
    pub refused: Vec<Refused>,
}

/// The hash of the group that holds a pack's vinyls for one car.
fn group_hash(source: &str, car: &str) -> u32 {
    bin_hash(&format!("ADDONV_{source}_{car}"))
}

/// Adds the declared vinyls to `db`: per car a group of its own after the last, met by the walks of slots
/// 0x40..=0x43 after the original's. `decls` strongest pack first, so of two vinyls of one id the stronger pack's
/// stays. A declaration that is refused adds nothing; the rest still does.
pub fn apply(db: &mut PartDb, decls: &[NewVinyl]) -> Applied {
    let mut out = Applied::default();
    let mut seen: HashSet<u32> = HashSet::new();
    let kind = SLOT_TYPES.get(0x40).copied().unwrap_or(0);
    // Per (pack, car) group: its parts, in the order declared.
    let mut groups: Vec<(String, String, Vec<Part>)> = Vec::new();
    for v in decls {
        let why = (|| -> Result<Vec<String>, String> {
            if let Some(p) = problem(v) {
                return Err(p);
            }
            let hash = v.hash();
            if !seen.insert(hash) {
                return Err("a vinyl of this id is declared twice".into());
            }
            if db.parts.iter().any(|p| p.hash == hash && !db.in_added_walk(p)) {
                return Err(format!("the hash {hash:08X} is a part the game has"));
            }
            let mut cars: Vec<String> = v.art_cars();
            if cars.is_empty() {
                return Err(format!("no picture in {IMAGES}/{}/<CAR>.png", v.id));
            }
            cars.retain(|c| {
                let known = db.groups.contains(&bin_hash(c));
                if !known {
                    log::warn!("add-on vinyl {} of {}: no car {c} in the part database", v.id, v.source);
                }
                known
            });
            if cars.is_empty() {
                return Err("none of the cars it has pictures for is in the part database".into());
            }
            let texture = db.add_string(&v.texture()).ok_or("the string pool is full")?;
            let name = db.add_string(&v.label).ok_or("the string pool is full")?;
            let n = |s: &str| bin_hash(s);
            let attributes = db
                .add_attributes(&[
                    (n("TEXTURE"), texture as u32),
                    (n("REMAP"), u32::from(v.remap)),
                    (n("NUMREMAPCOLOURS"), v.colours as u32),
                    (n("NUMCOLOURS"), if v.unique { COLOURS_UNIQUE } else { COLOURS_ORDINARY }),
                    (n("BRAND_NAME"), BASE_BRAND),
                ])
                .ok_or("no free attribute list")?;
            let part = Part {
                hash,
                slot: kind,
                kind: v.kind,
                level: v.level,
                group: 0,
                flag: 0,
                name,
                attributes,
                model: 0xFFFF,
            };
            for c in &cars {
                match groups.iter_mut().find(|g| g.0 == v.source && g.1 == *c) {
                    Some(g) => g.2.push(part),
                    None => groups.push((v.source.clone(), c.clone(), vec![part])),
                }
            }
            Ok(cars)
        })();
        match why {
            Ok(cars) => out.vinyls.push(AddedVinyl {
                source: v.source.clone(),
                id: v.id.clone(),
                hash: v.hash(),
                label: v.label.clone(),
                cars,
            }),
            Err(why) => {
                log::warn!("add-on vinyl {} of {} is not used: {why}", v.id, v.source);
                out.refused.push(Refused { source: v.source.clone(), id: v.id.clone(), why });
            }
        }
    }
    for (source, car, parts) in groups {
        let g = group_hash(&source, &car);
        let hashes: Vec<u32> = parts.iter().map(|p| p.hash).collect();
        if db.append_group(g, &parts, &[]).is_none() {
            out.vinyls.retain(|a| !hashes.contains(&a.hash) || a.source != source);
            for h in hashes {
                out.refused.push(Refused {
                    source: source.clone(),
                    id: format!("{h:08X}"),
                    why: "no free part group (the database holds at most 256)".into(),
                });
            }
            continue;
        }
        for s in LAYER_SLOTS {
            db.add_walk(bin_hash(&car), s, g);
        }
    }
    out
}

/// A picture of a vinyl on a car as the compositor takes it: RGBA, 512 x 512 (a PNG of another size is scaled).
fn load_png(path: &Path) -> Option<image::RgbaImage> {
    let bytes = std::fs::read(path).ok()?;
    let img = crate::obpack::decode_png(&bytes).ok()?;
    Some(if img.dimensions() == (SIDE, SIDE) {
        img
    } else {
        image::imageops::resize(&img, SIDE, SIDE, image::imageops::FilterType::Triangle)
    })
}

fn texture(name: String, rgba: Vec<u8>) -> Texture {
    Texture {
        hash: bin_hash(&name),
        name,
        width: SIDE,
        height: SIDE,
        format: PixelFormat::Rgba8,
        mip_count: 1,
        data: rgba.into(),
        palette: Vec::new(),
        alpha_test: false,
        blend: Blend::None,
        rendering_order: 0,
        late_buckets: false,
        scroll: Default::default(),
    }
}

/// The picture and mask of `vinyl` on `car` (named by its skin name), as the compositor reads the original's
/// `<car>_<TEXTURE>` and `..._MASK`. The mask is the `.mask.png`'s green channel (a grey one works), or without a
/// mask file the picture's alpha: 255 replaces the skin, below it blends by alpha / 2 of 128. None without a picture.
pub fn images(vinyl: &NewVinyl, car: &str) -> Option<(Texture, Texture)> {
    let dir = image_dir(&vinyl.root, &vinyl.id)?;
    let image = load_png(&file_in(&dir, &format!("{car}.png"))?)?;
    let mask = file_in(&dir, &format!("{car}.mask.png")).and_then(|p| load_png(&p));
    let mask_rgba: Vec<u8> = match mask {
        Some(m) => m.pixels().flat_map(|p| [0, p.0[1], 0, 255]).collect(),
        None => image
            .pixels()
            .flat_map(|p| {
                let a = p.0[3];
                [0, if a == 255 { 255 } else { a / 2 }, 0, 255]
            })
            .collect(),
    };
    let name = format!("{car}_{}", vinyl.texture());
    Some((texture(name.clone(), image.into_raw()), texture(format!("{name}_MASK"), mask_rgba)))
}

/// The picture and mask of the pack vinyl whose TEXTURE string is `texture` on `car`: what the skin compositor
/// takes when a fitted vinyl is a pack's. None when no mounted pack declares it or has its picture for the car.
pub fn images_for_texture(car: &str, texture: &str) -> Option<(Texture, Texture)> {
    if !texture.starts_with("OB_") {
        return None;
    }
    let d = super::addon_parts::declared();
    d.vinyls.iter().find(|v| v.texture() == texture).and_then(|v| images(v, car))
}

#[cfg(test)]
#[path = "addon_vinyls/tests.rs"]
mod tests;
