//! The textures kind (docs/modding/asset-format/textures.md): the texture packs (TPK, chunk `0xB3300000`) of the game's
//! files become one set file and one image per texture; the pack chunks are written back from them exactly (Eq2).
//!
//! What a pack becomes:
//!
//! - A **plain** pack (entries `0x33310004`, all of the world, the track maps, the shops, the scenes, the HUD files and
//!   the global packs) is decoded to `textures/<file>/<n>.toml` and `textures/<file>/<n>/<HASH>.dds|png`, and the
//!   encoder writes the chunk again from them: proof `bytes`. A pack the encoder does not reproduce (an entry the
//!   records cannot hold, an odd layout) is decoded all the same and its chunk kept as the shadow copy: proof `values`.
//! - A **block-compressed** pack (`0x33310003`, one JDLZ or HUFF block per texture: the car textures, the vinyls, the
//!   magazines, the language and the dynamic textures) is decoded the same way (its blocks give the images and the
//!   entries' fields), with the chunk kept as the shadow copy: no compressor for the game's streams exists, so the
//!   original's bytes are not made again. Proof `values`.
//! - A pack the engine's parser does not read as texture records (the version-4 vinyl packs, which hold both tables;
//!   a damaged pack) is kept whole, byte for byte.
//!
//! `<file>` is the original file's path in lower case with every character outside `[a-z0-9-]` as `_` and no
//! extension; `<n>` counts the packs of the file in the file's order. A whole-file JDLZ file is kept as it is: it cannot
//! be served again from its decoded content. `FrontB.lzc`'s packs are items all the same, beside the kept file (the
//! kind `textures-frontb`, [`crate::ui::TEXTURES_FRONTB`]).
//!
//! The kind holds the model of the engine's parser (`ob_formats::formats::texture::Texture`) for Eq1; the loader that
//! the game uses is the next slice's. Two kinds share the code: `textures` (every unit with packs) and
//! `textures-globalb`, a plug-in of the cars kind for the packs inside `GLOBAL/GLOBALB.BUN`.

pub mod image;
pub mod ktx2;
pub mod set;

use crate::digest::Digest;
use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use image::Img;
use ob_core::cache::{Persist, Writer};
use ob_formats::formats::bundle::{self, Chunk};
use ob_formats::formats::texture::{self as engine, Blend, PixelFormat, Scroll, Texture};
use set::{Rec, Set, Tex};

pub struct Textures;

pub static TEXTURES: Textures = Textures;

/// The group a pack's items go under: `<file>` of the module docs.
pub fn file_id(original: &str) -> String {
    let stem = original.rsplit_once('.').map_or(original, |(s, _)| s);
    stem.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else if c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn set_path(file: &str, n: usize) -> String {
    format!("textures/{}/{n}.toml", file_id(file))
}

fn is_wrapped(bytes: &[u8]) -> bool {
    matches!(bytes.get(..4), Some(b"JDLZ" | b"HUFF" | b"RefP" | b"COMP"))
}

/// The pack chunks of a file in the file's order (the order of the ordinals `<n>`).
fn packs(bytes: &[u8]) -> Vec<Chunk<'_>> {
    let mut out = Vec::new();
    if is_wrapped(bytes) {
        return out;
    }
    bundle::walk(bundle::chunks(bytes, 0), &mut |c| {
        if c.id == set::TEXTURE_PACK {
            out.push(c);
        }
    });
    out
}

/// A pack as the engine's parser reads it, with every texture representable as a record and an image.
struct Parsed {
    plain: bool,
    info: Option<set::Info>,
    textures: Vec<(Texture, Rec)>,
}

fn classify(pack: Chunk<'_>) -> Option<Parsed> {
    let header = pack.child(set::TPK_HEADER)?;
    let blocks = header.child(engine_blocks_id()).is_some();
    let table = header.child(set::TPK_TEXTURES).is_some();
    if blocks && table {
        // The version-4 packs: the engine's parser takes the blocks' pixels for entries (textures.md §10).
        return None;
    }
    let parsed = engine::parse_texture_pack_entries(pack).ok()?;
    let mut seen = std::collections::HashSet::new();
    let mut textures = Vec::with_capacity(parsed.len());
    for (t, entry) in parsed {
        let mut rec = Rec::from_entry(&entry)?;
        if !seen.insert(t.hash) || rec.hash != t.hash || rec.name != t.name {
            return None;
        }
        if t.format == PixelFormat::P8 && t.palette.len() != 1024
            || t.format != PixelFormat::P8 && !t.palette.is_empty()
        {
            return None;
        }
        if rec.compression == set::usual_compression(t.format) {
            rec.compression = 0;
        }
        textures.push((t, rec));
    }
    let info = header.child(set::TPK_INFO).and_then(|c| set::Info::from_record(c.body));
    Some(Parsed { plain: !blocks, info, textures })
}

fn engine_blocks_id() -> u32 {
    0x3331_0003
}

fn img_of(t: &Texture) -> Img {
    Img {
        format: t.format,
        width: t.width,
        height: t.height,
        mips: t.mip_count,
        data: t.data.to_vec(),
        palette: t.palette.clone(),
    }
}

/// The set and the item paths of a parsed pack under `dir` (`textures/<file>/<n>`).
fn make_set(p: &Parsed, dir: &str) -> Set {
    let imgs: Vec<Img> = p.textures.iter().map(|(t, _)| img_of(t)).collect();
    let n = dir.rsplit('/').next().unwrap_or(dir);
    let mut textures = Vec::with_capacity(imgs.len());
    for ((t, rec), img) in p.textures.iter().zip(&imgs) {
        let mut rec = rec.clone();
        rec.image = format!("{n}/{:08X}.{}", t.hash, image::extension_in(!p.plain, img));
        textures.push(rec);
    }
    Set { info: p.info.clone(), textures }
}

struct Built {
    items: Vec<Item>,
    proof: Proof,
}

/// The items of one pack and how its chunk is proved; None when the pack stays as it is.
fn build(pack: Chunk<'_>, at: usize, whole: &[u8], dir: &str, p: Parsed) -> Option<Built> {
    let imgs: Vec<Img> = p.textures.iter().map(|(t, _)| img_of(t)).collect();
    let mut set = make_set(&p, dir);
    if p.plain {
        // The entries' offsets that are not the rule's go into the records.
        let shapes: Vec<(PixelFormat, usize)> = imgs.iter().map(|i| (i.format, i.data.len())).collect();
        let rule = set::rule_offsets(&shapes);
        let table = pack.child(set::TPK_HEADER)?.child(set::TPK_TEXTURES)?.body;
        for (i, (rec, (d, pal))) in set.textures.iter_mut().zip(&rule).enumerate() {
            let e = table.get(i * set::ENTRY..(i + 1) * set::ENTRY)?;
            let le = |o: usize| u32::from_le_bytes([e[o], e[o + 1], e[o + 2], e[o + 3]]);
            if le(0x30) != *d {
                rec.data_offset = Some(le(0x30));
            }
            if le(0x34) != *pal {
                rec.palette_offset = Some(le(0x34));
            }
        }
    }
    let exact = p.plain && {
        let texs: Vec<Tex> = set.textures.iter().zip(&imgs).map(|(rec, img)| Tex { rec, img }).collect();
        set::encode_plain(&set, &texs, at).is_ok_and(|b| b == whole)
    };
    let mut items = vec![Item { path: format!("{dir}.toml"), bytes: set.render().into_bytes(), stored: true }];
    for (rec, img) in set.textures.iter().zip(&imgs) {
        items.push(Item {
            path: format!("{}/{}", dir.rsplit_once('/')?.0, rec.image),
            bytes: image::write_in(!p.plain, img).ok()?,
            stored: true,
        });
    }
    Some(Built { items, proof: if exact { Proof::Bytes } else { Proof::Values } })
}

// ---- the model ----------------------------------------------------------------------------------------------------

/// The engine's textures of every pack, keyed `textures/<file>/<n>`, in key order.
pub struct Packs(pub Vec<(String, Vec<Texture>)>);

impl Model for Packs {
    fn hash(&self) -> Digest {
        let mut h = xxhash_rust::xxh3::Xxh3::new();
        h.update(&(self.0.len() as u64).to_le_bytes());
        for (k, v) in &self.0 {
            let mut w = Writer::default();
            k.put(&mut w);
            (v.len() as u64).put(&mut w);
            h.update(&w.buf);
            for t in v {
                let mut w = Writer::default();
                t.put(&mut w);
                h.update(&w.buf);
            }
        }
        Digest::Xxh3_128(h.digest128().to_be_bytes())
    }
}

fn scroll_of(r: &Rec) -> Scroll {
    Scroll {
        kind: r.scroll_kind,
        speed: [f32::from(r.speed[0]) / 1024.0, f32::from(r.speed[1]) / 1024.0],
        step: f32::from(r.step) / 256.0,
        fixed: [f32::from(r.fixed[0]) * -1.0 / 1024.0, f32::from(r.fixed[1]) * -1.0 / 1024.0],
    }
}

/// The engine's texture of a record and its image: what the parser makes of the entry and the pixels.
pub fn texture_of(r: &Rec, img: Img) -> Texture {
    texture_from(r, (img.format, img.width, img.height, img.mips), img.data.into(), img.palette)
}

fn texture_from(r: &Rec, (format, width, height, mips): (PixelFormat, u32, u32, u32), data: ob_core::cache::Bytes, palette: Vec<u8>) -> Texture {
    Texture {
        name: r.name.clone(),
        hash: r.hash,
        width,
        height,
        format,
        mip_count: mips,
        data,
        palette,
        alpha_test: r.alpha_usage == 1,
        blend: Blend::from_entry_byte(r.blend),
        rendering_order: r.rendering_order,
        late_buckets: r.late_buckets != 0,
        scroll: scroll_of(r),
    }
}

// ---- the game's reader of the open files -------------------------------------------------------------------------

/// The textures of the game file at `path` (a `TEXTURES.BIN`, a vinyl file, a HUD file, `GLOBALB.BUN`...) as the
/// engine's parser gives them ([`engine::parse_texture_pack_where`] over every pack chunk of the file), one list per
/// pack chunk in the file's order, with only the textures whose hash `keep` takes when it is given, read from the
/// open items of the mounted base set; None when the set holds the file's packs in no such form (no set, a unit the
/// set did not graduate, an added car, a file replaced in the game folder, a file the graduation kept whole): the
/// game then reads the original file. The textures are the ones the parser gives (Eq1), and the pixels of a DDS
/// image stay in the mapped bundle: no copy.
pub fn open_packs(path: &std::path::Path, keep: Option<&(dyn Fn(u32) -> bool + Sync)>) -> Option<Vec<Vec<Texture>>> {
    let items = ob_core::game_fs::items_of(path, "textures");
    if items.is_empty() {
        return None;
    }
    match open_items(&items, keep) {
        Ok(t) => {
            log::debug!("{}: {} texture pack(s) read from the base set's items", path.display(), t.len());
            Some(t)
        }
        Err(m) => {
            log::warn!("{}: the open texture items are not used ({m}); the original file is read", path.display());
            None
        }
    }
}

/// [`open_packs`] with the packs one after the other: the textures of the file.
pub fn open_textures(path: &std::path::Path, keep: Option<&(dyn Fn(u32) -> bool + Sync)>) -> Option<Vec<Texture>> {
    open_packs(path, keep).map(|p| p.into_iter().flatten().collect())
}

fn pack_chunks(file: &[u8]) -> Vec<Chunk<'_>> {
    let mut packs = Vec::new();
    bundle::walk(bundle::chunks(file, 0), &mut |c| {
        if c.id == bundle::id::TEXTURE_PACK {
            packs.push(c);
        }
    });
    packs
}

/// The textures of every texture pack in the bytes of a game file, one result per pack in the file's order.
pub fn packs_of(file: &[u8]) -> Vec<Result<Vec<Texture>, String>> {
    pack_chunks(file).into_iter().map(|p| engine::parse_texture_pack(p).map_err(|e| format!("{e:#}"))).collect()
}

/// [`packs_of`] with the packs at the file's top level only (the scene bundles are read so).
pub fn top_packs_of(file: &[u8]) -> Vec<Result<Vec<Texture>, String>> {
    let packs = bundle::chunks(file, 0).filter(|c| c.id == bundle::id::TEXTURE_PACK);
    packs.map(|p| engine::parse_texture_pack(p).map_err(|e| format!("{e:#}"))).collect()
}

/// [`packs_of`] one pack after the other; the first pack that does not read is the error.
pub fn textures_of(file: &[u8]) -> Result<Vec<Texture>, String> {
    let mut out = Vec::new();
    for p in pack_chunks(file) {
        out.extend(engine::parse_texture_pack(p).map_err(|e| format!("{e:#}"))?);
    }
    Ok(out)
}

/// The textures of the game file at `path` whose hash is one of `hashes`: from the open items, else from the
/// original, of which only the packs' headers and the images asked for are touched (the file stays mapped). A pack that
/// does not read gives none; a file that is not there gives none.
pub fn pick_textures(path: &std::path::Path, hashes: &[u32]) -> Vec<Texture> {
    let want = |h: u32| hashes.contains(&h);
    let mut found = match open_textures(path, Some(&want)) {
        Some(t) => t,
        None if hashes.is_empty() => Vec::new(),
        None => match ob_core::cache::SourceBytes::open(path) {
            Ok(data) => {
                let packs = pack_chunks(&data).into_iter();
                packs.filter_map(|p| engine::parse_texture_pack_where(p, &want).ok()).flatten().collect()
            }
            Err(_) => Vec::new(),
        },
    };
    found.retain(|t| want(t.hash));
    found
}

fn open_items(
    items: &[(String, ob_core::game_fs::Mapped)],
    keep: Option<&(dyn Fn(u32) -> bool + Sync)>,
) -> Result<Vec<Vec<Texture>>, String> {
    use rayon::prelude::*;
    let images: std::collections::HashMap<&str, &ob_core::game_fs::Mapped> =
        items.iter().filter(|(r, _)| !r.ends_with(".TOML")).map(|(r, m)| (r.as_str(), m)).collect();
    let mut sets: Vec<(usize, &ob_core::game_fs::Mapped)> = Vec::new();
    for (rest, m) in items.iter().filter(|(r, _)| r.ends_with(".TOML")) {
        let n = rest.trim_end_matches(".TOML").parse::<usize>().map_err(|_| format!("TEX.2 the set item {rest}"))?;
        sets.push((n, m));
    }
    sets.sort_by_key(|s| s.0);
    if sets.iter().enumerate().any(|(i, s)| s.0 != i) {
        return Err("TEX.2 the packs of the file are not all items".into());
    }
    sets.par_iter()
        .map(|&(n, m)| {
            let text = std::str::from_utf8(m).map_err(|_| format!("TEX.1 set {n} is not text"))?;
            let set = Set::parse(text).map_err(|e| format!("set {n}: {e}"))?;
            let mut wanted = Vec::new();
            for r in set.textures {
                if keep.is_some_and(|k| !k(r.hash)) {
                    continue;
                }
                let img = images
                    .get(r.image.to_ascii_uppercase().as_str())
                    .ok_or_else(|| format!("TEX.5 set {n}: no image {}", r.image))?;
                wanted.push((r, *img));
            }
            wanted
                .into_par_iter()
                .map(|(r, m)| {
                    let item = m.bytes_in(0..m.len()).ok_or("an item outside its map")?;
                    texture_of_item(&r, &r.image, item)
                })
                .collect()
        })
        .collect()
}

/// The path of the image of record `r` of the set at `path` (TEX.5: inside the set's folder, named once).
fn image_at(path: &str, r: &Rec, named: &mut std::collections::HashSet<String>) -> Result<String, String> {
    let folder = path.rsplit_once('/').map_or("", |(f, _)| f);
    let at = format!("{folder}/{}", r.image);
    crate::names::logical_path(&at, false).map_err(|e| format!("TEX.5 {path}: {e}"))?;
    if r.image.contains("..") || !named.insert(at.clone()) {
        return Err(format!("TEX.5 {path}: the image {} lies outside the folder or is named twice", r.image));
    }
    Ok(at)
}

fn parse_set(items: &dyn ItemSet, path: &str) -> Result<Set, String> {
    let text = items.get(path).ok_or_else(|| format!("TEX.2 no item {path}"))?;
    Set::parse(std::str::from_utf8(&text).map_err(|_| format!("TEX.1 {path} is not text"))?)
        .map_err(|m| format!("{path}: {m}"))
}

/// The textures of one set file with their images, read from the items.
fn read_set(items: &dyn ItemSet, path: &str) -> Result<(Set, Vec<Img>), String> {
    let set = parse_set(items, path)?;
    let mut imgs = Vec::with_capacity(set.textures.len());
    let mut named = std::collections::HashSet::new();
    for r in &set.textures {
        let at = image_at(path, r, &mut named)?;
        let bytes = items.get(&at).ok_or_else(|| format!("TEX.5 {path}: no image {}", r.image))?;
        let img = image::read(&at, &bytes)?;
        if img.width != u32::from(r.width) || img.height != u32::from(r.height) {
            return Err(format!(
                "TEX.7 {at}: the image is {} x {}, the record {} x {}",
                img.width, img.height, r.width, r.height
            ));
        }
        imgs.push(img);
    }
    Ok((set, imgs))
}

/// The textures of one set file, read from the items the way the game's loader reads them: the pixels of a DDS are
/// slices of the item's bytes (no copy where they are mapped), the checks of [`read_set`].
fn read_set_textures(items: &dyn ItemSet, path: &str) -> Result<Vec<Texture>, String> {
    use rayon::prelude::*;
    let set = parse_set(items, path)?;
    let mut named = std::collections::HashSet::new();
    let mut at = Vec::with_capacity(set.textures.len());
    for r in &set.textures {
        at.push(image_at(path, r, &mut named)?);
    }
    set.textures
        .par_iter()
        .zip(at.par_iter())
        .map(|(r, at)| {
            let item = items.get_bytes(at).ok_or_else(|| format!("TEX.5 {path}: no image {}", r.image))?;
            texture_of_item(r, at, item)
        })
        .collect()
}

/// A texture from its record and the bytes of its image item (`name` is the item's path, for messages).
fn texture_of_item(r: &Rec, name: &str, item: ob_core::cache::Bytes) -> Result<Texture, String> {
    let (shape, data, palette) = if name.ends_with(".png") {
        let img = image::read_png(&item).map_err(|m| format!("{name}: {m}"))?;
        ((img.format, img.width, img.height, img.mips), img.data.into(), img.palette)
    } else if name.ends_with(".dds") {
        let v = image::view_dds(&item).map_err(|m| format!("{name}: {m}"))?;
        let data = item.slice(v.data.clone()).ok_or_else(|| format!("TEX.11 {name}: the levels lie outside the item"))?;
        ((v.format, v.width, v.height, v.mips), data, item[v.palette.clone()].to_vec())
    } else if name.ends_with(".ktx2") {
        // Zstandard levels are inflated here, each to the size its image says (bounded, ktx2.rs).
        let v = ktx2::view(&item).map_err(|m| format!("{name}: {m}"))?;
        let data = v.data(&item).map_err(|m| format!("{name}: {m}"))?;
        ((v.format, v.width, v.height, v.mips), data.into(), v.palette)
    } else {
        return Err(format!("TEX.12 {name}: an image that is neither PNG, DDS nor KTX 2.0"));
    };
    if shape.1 != u32::from(r.width) || shape.2 != u32::from(r.height) {
        return Err(format!(
            "TEX.7 {name}: the image is {} x {}, the record {} x {}",
            shape.1, shape.2, r.width, r.height
        ));
    }
    Ok(texture_from(r, shape, data, palette))
}

fn is_set_item(p: &str) -> bool {
    p.starts_with("textures/") && p.ends_with(".toml")
}

/// The items of the packs of `GLOBAL/GLOBALB.BUN`: the plug-in's (the unit's other kinds read the rest).
fn is_globalb_item(p: &str) -> bool {
    p.starts_with("textures/global_globalb/")
}

/// The items of the packs inside `FRONTEND/FrontB.lzc`: the kind `textures-frontb`'s ([`crate::ui::TEXTURES_FRONTB`]).
pub(crate) fn is_frontb_item(p: &str) -> bool {
    p.starts_with("textures/frontend_frontb/")
}

/// The items of every pack of `content`, what the packed file `path` unpacks to; None when a pack is not representable
/// (a file is written with all its packs or none).
pub(crate) fn items_of_content(path: &str, content: &[u8]) -> Option<Vec<Item>> {
    let mut out = Vec::new();
    for (n, pack) in packs(content).into_iter().enumerate() {
        let at = pack.offset - 8;
        let whole = content.get(at..pack.offset + pack.body.len())?;
        let dir = set_path(path, n);
        out.extend(build(pack, at, whole, dir.trim_end_matches(".toml"), classify(pack)?)?.items);
    }
    Some(out)
}

/// The engine's textures of the packs of files given as (path, content).
pub(crate) fn content_model(files: &[(&str, std::borrow::Cow<[u8]>)]) -> Packs {
    let mut m: Vec<(String, Vec<Texture>)> = Vec::new();
    for (path, content) in files {
        let packs: Option<Vec<Parsed>> = packs(content).into_iter().map(classify).collect();
        for (n, p) in packs.into_iter().flatten().enumerate() {
            let key = set_path(path, n).trim_end_matches(".toml").to_string();
            m.push((key, p.textures.into_iter().map(|(t, _)| t).collect()));
        }
    }
    m.sort_by(|a, b| a.0.cmp(&b.0));
    Packs(m)
}

/// The model of the open files: the textures of every set item `keep` names.
pub(crate) fn open_model(items: &dyn ItemSet, keep: impl Fn(&str) -> bool) -> Result<Box<dyn Model>, String> {
    let mut m: Vec<(String, Vec<Texture>)> = Vec::new();
    for path in items.paths().into_iter().filter(|p| is_set_item(p) && keep(p)) {
        let textures = read_set_textures(items, &path)?;
        m.push((path.trim_end_matches(".toml").to_string(), textures));
    }
    m.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(Box::new(Packs(m)))
}

// ---- the kind -----------------------------------------------------------------------------------------------------

/// One unit's decoding: asked about each texture pack of a file in the file's order.
struct TexSession {
    /// The file the counter is for, and the packs met in it so far (the `<n>` of the items).
    file: String,
    n: usize,
    /// The file's packs as the engine's parser reads them, in file order (taken as each is claimed), and whether
    /// every one of them is representable: a file is graduated with all its packs or with none, so the loader
    /// (textures.md §12) never has to merge the items of some packs with the original's bytes of the others.
    parsed: Vec<Option<Parsed>>,
    all: bool,
}

impl TexSession {
    fn new() -> TexSession {
        TexSession { file: String::new(), n: 0, parsed: Vec::new(), all: false }
    }
}

impl Session for TexSession {
    fn wants(&self, file: &InputFile) -> bool {
        !packs(&file.bytes).is_empty()
    }

    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        if self.file != file.path {
            self.file = file.path.to_string();
            self.n = 0;
            self.parsed = packs(&file.bytes).into_iter().map(classify).collect();
            self.all = self.parsed.iter().all(Option::is_some);
        }
        let k = self.n;
        self.n += 1;
        let parsed = if self.all { self.parsed.get_mut(k).and_then(Option::take) } else { None };
        let Some(parsed) = parsed else {
            return Some(Taken {
                claim: Claim::Keep(
                    "a file with a texture pack the engine's parser does not read as texture records is kept whole",
                ),
                items: Vec::new(),
            });
        };
        let bytes = &file.bytes[..];
        let pack = Chunk { id: c.id, body: c.body, offset: c.offset as usize + 8 };
        let whole = &bytes[c.offset as usize..(c.offset + c.size) as usize];
        let dir = set_path(file.path, k);
        let dir = dir.trim_end_matches(".toml").to_string();
        match build(pack, c.offset as usize, whole, &dir, parsed) {
            Some(b) => {
                let names = b.items.iter().map(|i| i.path.clone()).collect();
                Some(Taken {
                    claim: Claim::Decode { count: 1, items: names, proof: b.proof, patches: vec![] },
                    items: b.items,
                })
            }
            None => Some(Taken {
                claim: Claim::Keep("a texture pack the engine's parser does not read as texture records"),
                items: Vec::new(),
            }),
        }
    }
}

/// Growth by measurement (graduate::estimate, import.md §10), on a fully graduated reference set. A car's vinyl pack
/// decodes to the game's fixed set of 1,787 to 1,791 images of 512 x 512 palette pixels; as KTX 2.0 with Zstandard
/// levels they are 21.6 to 22.4 MB, whatever the pack's size (12 to 17 MB, a larger one only keeps more of the
/// original as its shadow), plus the set's 0.27 MB of records; the shadow stays beside them.
const VINYL_RATES: &[crate::graduate::estimate::Rate] = &[crate::graduate::estimate::Rate {
    pattern: "CARS/*/VINYLS.BIN",
    min_size: 8 << 20,
    fixed: 23_000_000,
    permille: 1_010,
}];
const TABLE: &[(&str, u32)] = &[
    ("CARS/TEXTURES.BIN", 4_900),
    ("CARS/WHEELS/TEXTURES.BIN", 2_800),
    ("CARS/*/TEXTURES.BIN", 3_000),
    ("FRONTEND/MAGAZINES_STREAMING_*", 2_100),
    ("FRONTEND/*", 1_650),
    ("GLOBAL/GLOBALB.LZC", 2_500),
];

impl Kind for Textures {
    fn name(&self) -> &'static str {
        "textures"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured_rates(file, VINYL_RATES, TABLE, crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        // The epoch that registers the kind with its loader (textures.md §12): the next one.
        4
    }

    fn version(&self) -> u32 {
        // 2: set files are stored (read in place); a file is graduated with all its packs or none.
        // 3: the images of block-compressed packs (vinyls, car textures, magazines) are KTX 2.0 files with
        // Zstandard levels (ktx2.rs); a set of version 2 reads as it is and is re-derived by `plan`.
        3
    }

    fn scope(&self) -> Scope {
        // The folders of every unit that holds texture packs, by pattern the meshes kind's exceptions name too (a car
        // folder's other files are the meshes kind's). `GLOBAL/GLOBALB.BUN` is the cars kind's file: its packs go to
        // the plug-in `textures-globalb`.
        Scope::new(&["frontend", "scenes", "cars-*", "world-*", "global"])
            .files(&[
                "FRONTEND/*",
                "NIS/*",
                "TRACKS/*",
                "GLOBAL/*",
                "SDATA/*",
                "PFDATA/*",
                "SPEECH/*",
                "LANGUAGES/*",
                "SCRIPTS/*",
                "SOUND/*",
                "CARS/TEXTURES.BIN",
                "CARS/*/TEXTURES.BIN",
                "CARS/*/VINYLS.BIN",
            ])
            // `FrontB.lzc` is packed as a whole: `textures-frontb` writes the packs of its content.
            .files_except(&["GLOBAL/GLOBALB.BUN", "GLOBAL/GlobalB.lzc", "FRONTEND/FrontB.lzc", "SDATA/sdat.viv"])
            .chunks(Chunks::Ids(&[set::TEXTURE_PACK]))
    }

    fn session<'a>(&'a self, _input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(TexSession::new()))
    }

    fn encode(
        &self,
        _unit: &str,
        items: &dyn ItemSet,
        _original: &str,
        node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        let path = node.items.first().ok_or("a texture node names its set file")?;
        let (set, imgs) = read_set(items, path)?;
        let texs: Vec<Tex> = set.textures.iter().zip(&imgs).map(|(rec, img)| Tex { rec, img }).collect();
        out.extend_from_slice(&set::encode_plain(&set, &texs, node.offset as usize)?);
        Ok(())
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m: Vec<(String, Vec<Texture>)> = Vec::new();
        for f in &input.files {
            for (n, pack) in packs(&f.bytes).into_iter().enumerate() {
                if let Some(p) = classify(pack) {
                    let key = set_path(f.path, n).trim_end_matches(".toml").to_string();
                    m.push((key, p.textures.into_iter().map(|(t, _)| t).collect()));
                }
            }
        }
        m.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(Box::new(Packs(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        open_model(items, |p| !is_globalb_item(p) && !is_frontb_item(p))
    }
}

/// The packs inside `GLOBAL/GLOBALB.BUN`, a file of the cars kind: a plug-in of it. One kind has one scope, hence
/// the second name; its items carry the file as the first kind's do, so they do not clash.
pub struct TexturesGlobalB;

pub static TEXTURES_GLOBALB: TexturesGlobalB = TexturesGlobalB;

impl Kind for TexturesGlobalB {
    fn name(&self) -> &'static str {
        "textures-globalb"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        4
    }

    fn version(&self) -> u32 {
        // 2: set files are stored (read in place); a file is graduated with all its packs or none.
        // 3: the images of block-compressed packs (vinyls, car textures, magazines) are KTX 2.0 files with
        // Zstandard levels (ktx2.rs); a set of version 2 reads as it is and is re-derived by `plan`.
        3
    }

    fn scope(&self) -> Scope {
        Scope::new(&["global"]).files(&["GLOBAL/GLOBALB.BUN"]).chunks(Chunks::Ids(&[set::TEXTURE_PACK])).within("cars")
    }

    fn session<'a>(&'a self, _input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(TexSession::new()))
    }

    fn encode(
        &self,
        unit: &str,
        items: &dyn ItemSet,
        original: &str,
        node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        TEXTURES.encode(unit, items, original, node, out)
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        TEXTURES.load_original(input)
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        open_model(items, is_globalb_item)
    }
}

/// A texture pack of plain `A8R8G8B8` textures for other crates' tests: `(hash, name, width, height, fill)` each,
/// one pack chunk after a leading padding chunk, as a car's `TEXTURES.BIN` holds it.
#[doc(hidden)]
pub fn test_pack(textures: &[(u32, &str, u16, u16, u8)]) -> Vec<u8> {
    let imgs: Vec<Img> = textures
        .iter()
        .map(|&(_, _, w, h, fill)| Img {
            format: PixelFormat::Bgra8,
            width: w as u32,
            height: h as u32,
            mips: 1,
            data: [fill, fill, fill, 255].repeat(w as usize * h as usize),
            palette: vec![],
        })
        .collect();
    let recs: Vec<Rec> = textures
        .iter()
        .map(|&(hash, name, w, h, _)| Rec {
            hash,
            name: name.into(),
            image: String::new(),
            width: w,
            height: h,
            compression: 0,
            alpha_usage: 1,
            blend: 2,
            rendering_order: 5,
            late_buckets: 0,
            scroll_kind: 0,
            step: 0,
            speed: [0, 0],
            fixed: [0, 0],
            u28: set::DEFAULT_U28,
            u2c: 0,
            u4f: 0,
            u50: 0,
            u57: 1,
            u62: 256,
            u64: 256,
            data_offset: None,
            palette_offset: None,
        })
        .collect();
    let set = Set { info: Some(set::Info { version: 5, name: "TEST".into(), path: "Test\\Test.tpk".into() }), textures: recs };
    let texs: Vec<Tex> = set.textures.iter().zip(&imgs).map(|(rec, img)| Tex { rec, img }).collect();
    let mut f = Vec::new();
    f.extend_from_slice(&0u32.to_le_bytes());
    f.extend_from_slice(&24u32.to_le_bytes());
    f.extend_from_slice(&[0; 24]);
    let at = f.len();
    f.extend(set::encode_plain(&set, &texs, at).unwrap_or_default());
    f
}

#[cfg(test)]
mod tests;
