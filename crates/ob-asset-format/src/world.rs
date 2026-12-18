//! The world kind (docs/modding/asset-format/world.md): the regions' stream-section tables and their scenery
//! placements as open files, with a placement identity that survives a repack.
//!
//! Scope of this version (a slice of the open-files work): per region unit `world-<REGION>`
//!
//! | Original chunk | Item | Form |
//! |---|---|---|
//! | `0x34110` (stream-section table) and the first word of `0x34151` (detail limit) | `world/<REGION>/region.toml` | `[[section]]`, 0x50 bytes each; the rest of `0x34151` as `u_0x04` |
//! | `0x34101`, `0x34102`, `0x34103` of every scenery section `0x80034100` | `world/<REGION>/sections/<n>.toml` and `<n>.bin` | `[[scenery]]` (header number), `[[scenery.info]]`, the instances as an external array |
//!
//! `<n>` is the number of the stream section whose range holds the scenery chunk. Everything else of both track
//! files (visibility, lights, flares, props, emitters, collision, solids, textures, the unread chunks, the padding)
//! stays residual (kept) until the slices that own it graduate it; the routes files of the unit are kept whole.
//!
//! **Placement identity.** A placement is one scenery instance; its key is `(region, scenery section number,
//! index)`: the index counts the instances of its scenery section in file order, skipped ones included. The `.bin`
//! array keeps the original's order and the encoder writes it back in that order, so a repack gives every placement
//! the key it had ([`Placement::key`], [`placements`]).
//!
//! The instances are stored as laid out (64 bytes each, external array); the reader also accepts the inline
//! `[[scenery.placement]]` form (world.md §3.1). Every chunk of the two files this kind claims is rebuilt byte for
//! byte from the items (`bytes` proof); a chunk the writer cannot reproduce stays kept, never guessed.

use crate::digest::{Alg, Digest};
use crate::float::{self, Allow};
use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, MemItems, Model, UnitInput};
use crate::residual::{ChunkInfo, Claim, Fate, Node, Proof};
use crate::text::toml_string;
use ob_formats::formats::bundle as eb;
use ob_formats::formats::{scenery as engine_scenery, track as engine_track};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

/// The unit prefix of a region's unit.
const UNIT: &str = "world-";
const SCHEMA_REGION: &str = "ob.region/1.0";
const SCHEMA_SECTION: &str = "ob.section/1.0";

const TABLE: u32 = 0x0003_4110;
const DETAIL: u32 = 0x0003_4151;
const SCENERY: u32 = 0x8003_4100;
const HEADER: u32 = 0x0003_4101;
const INFOS: u32 = 0x0003_4102;
const INSTANCES: u32 = 0x0003_4103;

const RECORD: usize = 0x50;
const INFO: usize = 0x44;
const INSTANCE: usize = 0x40;
const HEADER_LEN: usize = 0x3C;
/// The longest remainder of `0x34151` kept in `region.toml` (the `bytes` type's limit, conventions §3.2).
const MAX_REST: usize = 4096;
/// The layout name of the instances' external array.
const LAYOUT: &str = "scenery_instance";

pub struct World;

pub static WORLD: World = World;

/// The item of a region's table.
pub fn region_item(region: &str) -> String {
    format!("world/{region}/region.toml")
}

/// The item of a stream section's file.
pub fn section_item(region: &str, number: u32) -> String {
    format!("world/{region}/sections/{number}.toml")
}

fn section_bin(region: &str, number: u32) -> String {
    format!("world/{region}/sections/{number}.bin")
}

// ---- small helpers ----------------------------------------------------------------------------------------------

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("four bytes"))
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(b[at..at + 2].try_into().expect("two bytes"))
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(le32(b, at))
}

fn put_chunk(id: u32, body: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        let _ = write!(s, "{x:02x}");
    }
    s
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
        return None;
    }
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()).collect()
}

/// The chunk id a node path ends in (`0x80034100#3/0x00034101` gives `0x34101`).
fn id_of(path: &str) -> Option<u32> {
    let last = path.rsplit('/').next()?;
    u32::from_str_radix(last.split('#').next()?.strip_prefix("0x")?, 16).ok()
}

fn f32w(x: f32) -> String {
    float::write_f32(x)
}

fn vec3w(v: [f32; 3]) -> String {
    format!("[{}, {}, {}]", f32w(v[0]), f32w(v[1]), f32w(v[2]))
}

/// A text of a fixed field: NUL-terminated and zero-filled, printable ASCII (`min..=max` characters).
fn fixed_text(b: &[u8], min: usize, max: usize) -> Option<String> {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    if end < min || end > max || end == b.len() && b.len() <= max {
        return None;
    }
    (b[end..].iter().all(|&c| c == 0) && b[..end].iter().all(|c| (0x20..0x7F).contains(c)))
        .then(|| String::from_utf8_lossy(&b[..end]).into_owned())
}

fn text_field(dst: &mut [u8], s: &str) {
    dst[..s.len()].copy_from_slice(s.as_bytes());
}

// ---- region.toml ------------------------------------------------------------------------------------------------

/// One record of the stream-section table (layout `stream_section`, world.md §3.2).
#[derive(Clone, Debug, PartialEq)]
pub struct StreamRecord {
    pub name: String,
    pub number: u32,
    pub u_0x10: u32,
    pub stream_offset: u32,
    pub stream_size: u32,
    pub u_0x1c: u32,
    pub u_0x20: u32,
    /// `u_0x24` as the three words' bits.
    pub u_0x24: [u32; 3],
    pub u_0x30: u32,
}

/// A region's table: the detail limit (first word of `0x34151`), the rest of that chunk, the records.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub name: String,
    pub detail_limit: u32,
    pub rest: Vec<u8>,
    pub sections: Vec<StreamRecord>,
}

impl StreamRecord {
    fn parse(r: &[u8]) -> Option<StreamRecord> {
        if r.len() != RECORD || le32(r, 0x0C) != 0 || r[0x34..].iter().any(|&b| b != 0) {
            return None;
        }
        Some(StreamRecord {
            name: fixed_text(&r[..8], 1, 7)?,
            number: le32(r, 8),
            u_0x10: le32(r, 0x10),
            stream_offset: le32(r, 0x14),
            stream_size: le32(r, 0x18),
            u_0x1c: le32(r, 0x1C),
            u_0x20: le32(r, 0x20),
            u_0x24: [le32(r, 0x24), le32(r, 0x28), le32(r, 0x2C)],
            u_0x30: le32(r, 0x30),
        })
    }

    fn encode(&self, out: &mut Vec<u8>) {
        let mut r = [0u8; RECORD];
        text_field(&mut r[..8], &self.name);
        r[8..12].copy_from_slice(&self.number.to_le_bytes());
        r[0x10..0x14].copy_from_slice(&self.u_0x10.to_le_bytes());
        r[0x14..0x18].copy_from_slice(&self.stream_offset.to_le_bytes());
        r[0x18..0x1C].copy_from_slice(&self.stream_size.to_le_bytes());
        r[0x1C..0x20].copy_from_slice(&self.u_0x1c.to_le_bytes());
        r[0x20..0x24].copy_from_slice(&self.u_0x20.to_le_bytes());
        for (i, w) in self.u_0x24.iter().enumerate() {
            r[0x24 + 4 * i..0x28 + 4 * i].copy_from_slice(&w.to_le_bytes());
        }
        r[0x30..0x34].copy_from_slice(&self.u_0x30.to_le_bytes());
        out.extend_from_slice(&r);
    }
}

impl Region {
    /// The chunk `0x34110`, header included.
    pub fn table_chunk(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(self.sections.len() * RECORD);
        for s in &self.sections {
            s.encode(&mut body);
        }
        let mut out = Vec::new();
        put_chunk(TABLE, &body, &mut out);
        out
    }

    /// The chunk `0x34151`, header included.
    pub fn detail_chunk(&self) -> Vec<u8> {
        let mut body = self.detail_limit.to_le_bytes().to_vec();
        body.extend_from_slice(&self.rest);
        let mut out = Vec::new();
        put_chunk(DETAIL, &body, &mut out);
        out
    }

    /// The region as `region.toml`.
    pub fn to_toml(&self) -> String {
        let mut t = format!(
            "schema = \"{SCHEMA_REGION}\"\nregion = {}\ndetail_limit = {}\n",
            toml_string(&self.name),
            self.detail_limit
        );
        if !self.rest.is_empty() {
            let _ = writeln!(t, "u_0x04 = \"hex:{}\"", hex(&self.rest));
        }
        for s in &self.sections {
            let _ = write!(t, "\n[[section]]\nname = {}\nnumber = {}\n", toml_string(&s.name), s.number);
            let mut num = |key: &str, v: u32, as_hex: bool| {
                if v != 0 {
                    let _ = if as_hex { writeln!(t, "{key} = 0x{v:08X}") } else { writeln!(t, "{key} = {v}") };
                }
            };
            num("u_0x10", s.u_0x10, false);
            num("stream_offset", s.stream_offset, false);
            num("stream_size", s.stream_size, false);
            num("u_0x1c", s.u_0x1c, false);
            num("u_0x20", s.u_0x20, false);
            if s.u_0x24 != [0; 3] {
                let _ = writeln!(t, "u_0x24 = {}", vec3w(s.u_0x24.map(f32::from_bits)));
            }
            if s.u_0x30 != 0 {
                let _ = writeln!(t, "u_0x30 = 0x{:08X}", s.u_0x30);
            }
        }
        t
    }

    /// Reads `region.toml`; `unit_region` is the unit's region name (WLD.1).
    pub fn from_toml(text: &str, unit_region: &str) -> Result<Region, String> {
        let doc = parse_doc(text)?;
        schema_of(&doc, "ob.region/1.")?;
        let name = str_of(&doc, "region")?;
        if name != unit_region {
            return Err(format!("WLD.1 region.toml names {name}, the unit is {unit_region}"));
        }
        let mut allowed =
            HashSet::from(["schema", "region", "detail_limit", "u_0x04", "section", "extras", "ext"]);
        if let Some(k) = doc.keys().find(|k| !allowed.remove(k.as_str()) && !allowed.contains(k.as_str())) {
            return Err(format!("region.toml: unknown field {k}"));
        }
        let detail_limit = u32_of(&doc, "detail_limit", None)?;
        let rest = match doc.get("u_0x04") {
            None => Vec::new(),
            Some(v) => {
                let s = v.as_str().and_then(|s| s.strip_prefix("hex:")).ok_or("u_0x04 is not a hex: string")?;
                unhex(s).filter(|b| b.len() <= MAX_REST).ok_or("u_0x04 is not hex")?
            }
        };
        let mut sections = Vec::new();
        let mut seen = HashSet::new();
        for v in doc.get("section").and_then(|v| v.as_array()).ok_or("region.toml has no [[section]]")? {
            let t = v.as_table().ok_or("a section is not a table")?;
            let name = str_of(t, "name")?;
            if name.is_empty() || name.len() > 7 || !name.bytes().all(|c| (0x21..0x7F).contains(&c)) {
                return Err(format!("WLD.2 stream section name {name:?}"));
            }
            let number = u32_of(t, "number", None)?;
            if !seen.insert(number) {
                return Err(format!("WLD.2 stream section number {number} used twice"));
            }
            let u24 = match t.get("u_0x24") {
                None => [0; 3],
                Some(v) => f32x3(v)?.map(f32::to_bits),
            };
            sections.push(StreamRecord {
                name,
                number,
                u_0x10: u32_of(t, "u_0x10", Some(0))?,
                stream_offset: u32_of(t, "stream_offset", Some(0))?,
                stream_size: u32_of(t, "stream_size", Some(0))?,
                u_0x1c: u32_of(t, "u_0x1c", Some(0))?,
                u_0x20: u32_of(t, "u_0x20", Some(0))?,
                u_0x24: u24,
                u_0x30: u32_of(t, "u_0x30", Some(0))?,
            });
        }
        Ok(Region { name, detail_limit, rest, sections })
    }

    /// The region from the original's two chunks; None when they are not exactly what the writer gives back (a
    /// name that is not printable, a pad that is not zero, the table with trailing bytes, …).
    fn from_original(region: &str, track: &[u8]) -> Option<Region> {
        let mut table = None;
        let mut detail = None;
        for c in eb::chunks(track, 0) {
            if c.id == TABLE && table.is_none() {
                table = Some(c);
            } else if c.is_container() && c.id == 0x8003_4150 && detail.is_none() {
                detail = c.children().find(|k| k.id == DETAIL);
            }
        }
        let (table, detail) = (table?, detail?);
        if table.body.len() % RECORD != 0 || detail.body.len() < 4 || detail.body.len() - 4 > MAX_REST {
            return None;
        }
        let sections: Vec<StreamRecord> =
            table.body.chunks_exact(RECORD).map(StreamRecord::parse).collect::<Option<_>>()?;
        let r = Region {
            name: region.to_string(),
            detail_limit: le32(detail.body, 0),
            rest: detail.body[4..].to_vec(),
            sections,
        };
        let numbers: HashSet<u32> = r.sections.iter().map(|s| s.number).collect();
        (numbers.len() == r.sections.len()).then_some(r)
    }
}

// ---- the toml helpers -------------------------------------------------------------------------------------------

fn parse_doc(text: &str) -> Result<toml::Table, String> {
    crate::text::parse_toml(text).map_err(|r| r.to_string())
}

fn schema_of(doc: &toml::Table, prefix: &str) -> Result<(), String> {
    match doc.get("schema").and_then(|v| v.as_str()) {
        Some(s) if s.strip_prefix(prefix).is_some_and(|m| !m.is_empty() && m.bytes().all(|c| c.is_ascii_digit())) => {
            Ok(())
        }
        other => Err(format!("a schema {prefix}<minor> was expected, found {other:?}")),
    }
}

fn str_of(t: &toml::Table, key: &str) -> Result<String, String> {
    t.get(key).and_then(|v| v.as_str()).map(str::to_string).ok_or_else(|| format!("{key} is missing or not a string"))
}

fn u32_of(t: &toml::Table, key: &str, default: Option<u32>) -> Result<u32, String> {
    match t.get(key) {
        None => default.ok_or_else(|| format!("{key} is missing")),
        Some(v) => v
            .as_integer()
            .and_then(|i| u32::try_from(i).ok())
            .ok_or_else(|| format!("{key} is not a 32-bit unsigned integer")),
    }
}

fn u16_of(t: &toml::Table, key: &str, default: Option<u16>) -> Result<u16, String> {
    match t.get(key) {
        None => default.ok_or_else(|| format!("{key} is missing")),
        Some(v) => v
            .as_integer()
            .and_then(|i| u16::try_from(i).ok())
            .ok_or_else(|| format!("{key} is not a 16-bit unsigned integer")),
    }
}

fn f32_of(v: &toml::Value) -> Result<f32, String> {
    float::read_f32(v, Allow::default()).map_err(|r| r.to_string())
}

fn f32x3(v: &toml::Value) -> Result<[f32; 3], String> {
    let a = v.as_array().filter(|a| a.len() == 3).ok_or("a vec3 was expected")?;
    Ok([f32_of(&a[0])?, f32_of(&a[1])?, f32_of(&a[2])?])
}

fn hash_of(v: &toml::Value) -> Result<u32, String> {
    let s = v.as_str().and_then(|s| s.strip_prefix("0x")).ok_or("a hash is `0x` and eight hex digits")?;
    if s.len() != 8 {
        return Err(format!("0x{s} is not eight hex digits"));
    }
    u32::from_str_radix(s, 16).map_err(|_| format!("0x{s} is not hex"))
}

// ---- scenery sections -------------------------------------------------------------------------------------------

/// One scenery info (layout `scenery_info`, 0x44 bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub name: String,
    pub lod: [u32; 3],
    pub u_0x2c: u32,
    pub radius_m: f32,
    pub u_0x40: u32,
}

impl Info {
    fn parse(r: &[u8]) -> Option<Info> {
        (r.len() == INFO && r[0x30..0x3C].iter().all(|&b| b == 0)).then_some(())?;
        Some(Info {
            name: fixed_text(&r[..0x20], 0, 31)?,
            lod: [le32(r, 0x20), le32(r, 0x24), le32(r, 0x28)],
            u_0x2c: le32(r, 0x2C),
            radius_m: f32_at(r, 0x3C),
            u_0x40: le32(r, 0x40),
        })
    }

    fn encode(&self, out: &mut Vec<u8>) {
        let mut r = [0u8; INFO];
        text_field(&mut r[..0x20], &self.name);
        for (i, h) in self.lod.iter().enumerate() {
            r[0x20 + 4 * i..0x24 + 4 * i].copy_from_slice(&h.to_le_bytes());
        }
        r[0x2C..0x30].copy_from_slice(&self.u_0x2c.to_le_bytes());
        r[0x3C..0x40].copy_from_slice(&self.radius_m.to_bits().to_le_bytes());
        r[0x40..0x44].copy_from_slice(&self.u_0x40.to_le_bytes());
        out.extend_from_slice(&r);
    }
}

/// One scenery section: its number, infos and the instances as the original lays them out (64 bytes each).
#[derive(Clone, Debug, PartialEq)]
pub struct Scenery {
    pub number: u32,
    pub infos: Vec<Info>,
    pub instances: Vec<u8>,
}

impl Scenery {
    pub fn count(&self) -> usize {
        self.instances.len() / INSTANCE
    }

    fn header_chunk(&self) -> Vec<u8> {
        let mut body = [0u8; HEADER_LEN];
        body[12..16].copy_from_slice(&self.number.to_le_bytes());
        let mut out = Vec::new();
        put_chunk(HEADER, &body, &mut out);
        out
    }

    fn infos_chunk(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(self.infos.len() * INFO);
        for i in &self.infos {
            i.encode(&mut body);
        }
        let mut out = Vec::new();
        put_chunk(INFOS, &body, &mut out);
        out
    }

    /// The instances chunk at file offset `at` (the chunk's header): `0x11` fill up to the next 16-aligned byte of
    /// the body, then the records.
    fn instances_chunk(&self, at: u64) -> Vec<u8> {
        let fill = fill_len(at);
        let mut body = vec![0x11u8; fill];
        body.extend_from_slice(&self.instances);
        let mut out = Vec::new();
        put_chunk(INSTANCES, &body, &mut out);
        out
    }
}

/// The fill ahead of the instances: the chunk's body starts at `at + 8`.
fn fill_len(at: u64) -> usize {
    ((16 - (at + 8) % 16) % 16) as usize
}

/// A scenery chunk of the stream file as the three chunks the kind reads, or None when the writer would not give
/// the same bytes (an unexpected size, a pad that is not zero, a repeated id, fill that is not `0x11`, …).
struct Parsed<'a> {
    scenery: Scenery,
    /// Offsets of the header, infos and instances chunks in the file.
    at: [u64; 3],
    data: &'a [u8],
}

fn parse_scenery(data: &[u8], chunk_at: usize, total: usize) -> Option<Parsed<'_>> {
    let body = &data[chunk_at + 8..chunk_at + total];
    let mut found: [Option<(usize, &[u8])>; 3] = [None; 3];
    let mut at = 0usize;
    while at + 8 <= body.len() {
        let id = le32(body, at);
        let size = le32(body, at + 4) as usize;
        if at + 8 + size > body.len() {
            return None;
        }
        let slot = match id {
            HEADER => Some(0),
            INFOS => Some(1),
            INSTANCES => Some(2),
            _ => None,
        };
        if let Some(s) = slot {
            if found[s].is_some() {
                return None;
            }
            found[s] = Some((chunk_at + 8 + at, &body[at + 8..at + 8 + size]));
        }
        at += 8 + size;
    }
    let [Some((ha, h)), Some((ia, i)), Some((na, n))] = found else { return None };
    if h.len() != HEADER_LEN || h[..12].iter().any(|&b| b != 0) || h[16..].iter().any(|&b| b != 0) {
        return None;
    }
    if i.len() % INFO != 0 {
        return None;
    }
    let infos: Vec<Info> = i.chunks_exact(INFO).map(Info::parse).collect::<Option<_>>()?;
    let fill = fill_len(na as u64);
    if n.len() < fill || n[..fill].iter().any(|&b| b != 0x11) || (n.len() - fill) % INSTANCE != 0 {
        return None;
    }
    let inst = &n[fill..];
    if inst.chunks_exact(INSTANCE).any(|r| le16(r, 0x3E) != 0) {
        return None;
    }
    let scenery = Scenery { number: le32(h, 12), infos, instances: inst.to_vec() };
    Some(Parsed { scenery, at: [ha as u64, ia as u64, na as u64], data })
}

/// The `<n>.toml` text of a stream section's scenery. `bin` is the file the external arrays are written into,
/// `inline` the community form that writes the instances as tables.
pub fn section_toml(number: u32, scenery: &[&Scenery], bin_name: &str, inline: bool) -> (String, Vec<u8>) {
    let mut t = format!("schema = \"{SCHEMA_SECTION}\"\nnumber = {number}\n");
    let mut bin = Vec::new();
    for s in scenery {
        let _ = write!(t, "\n[[scenery]]\nnumber = {}\n", s.number);
        if !inline {
            let offset = bin.len();
            bin.extend_from_slice(&s.instances);
            let digest = Alg::Xxh3_128.of(&s.instances);
            let _ = writeln!(
                t,
                "instances = {{ file = {}, offset = {offset}, count = {}, layout = \"{LAYOUT}\", digest = \"{digest}\" }}",
                toml_string(bin_name),
                s.count()
            );
        }
        for i in &s.infos {
            let _ = write!(t, "\n[[scenery.info]]\nname = {}\n", toml_string(&i.name));
            let _ = writeln!(t, "lod = [\"0x{:08X}\", \"0x{:08X}\", \"0x{:08X}\"]", i.lod[0], i.lod[1], i.lod[2]);
            if i.u_0x2c != 0 {
                let _ = writeln!(t, "u_0x2c = {}", i.u_0x2c);
            }
            let _ = writeln!(t, "radius_m = {}", f32w(i.radius_m));
            if i.u_0x40 != 0 {
                let _ = writeln!(t, "u_0x40 = {}", i.u_0x40);
            }
        }
        if inline {
            if s.instances.is_empty() {
                t.insert_str(t.rfind("\n[[scenery]]").map_or(0, |i| i + 1) + "[[scenery]]\n".len(), "placement = []\n");
            }
            for r in s.instances.chunks_exact(INSTANCE) {
                let _ = write!(t, "\n[[scenery.placement]]\ninfo = {}\nflags = {}\n", le16(r, 0x18), le16(r, 0x1A));
                if le32(r, 0x1C) != 0 {
                    let _ = writeln!(t, "u_0x1c = {}", le32(r, 0x1C));
                }
                let _ = writeln!(t, "position = {}", vec3w([f32_at(r, 0x20), f32_at(r, 0x24), f32_at(r, 0x28)]));
                let rot: Vec<String> = (0..9)
                    .map(|k| f32w(f32::from(i16::from_le_bytes([r[0x2C + 2 * k], r[0x2D + 2 * k]])) / 8192.0))
                    .collect();
                let _ = writeln!(t, "rotation = [{}]", rot.join(", "));
                if r[..24].iter().any(|&b| b != 0) {
                    let _ = writeln!(t, "bbox_min = {}", vec3w([f32_at(r, 0), f32_at(r, 4), f32_at(r, 8)]));
                    let _ = writeln!(t, "bbox_max = {}", vec3w([f32_at(r, 12), f32_at(r, 16), f32_at(r, 20)]));
                }
            }
        }
    }
    (t, bin)
}

/// The instance record of an inline `[[scenery.placement]]` table.
fn inline_instance(t: &toml::Table, infos: usize) -> Result<[u8; INSTANCE], String> {
    let mut r = [0u8; INSTANCE];
    let info = u16_of(t, "info", None)?;
    if usize::from(info) >= infos {
        return Err(format!("WLD.5 placement info {info} beyond the section's {infos} infos"));
    }
    r[0x18..0x1A].copy_from_slice(&info.to_le_bytes());
    r[0x1A..0x1C].copy_from_slice(&u16_of(t, "flags", None)?.to_le_bytes());
    r[0x1C..0x20].copy_from_slice(&u32_of(t, "u_0x1c", Some(0))?.to_le_bytes());
    let pos = f32x3(t.get("position").ok_or("a placement without position")?)?;
    for (k, v) in pos.iter().enumerate() {
        if !v.is_finite() {
            return Err("WLD.7 a position is not finite".into());
        }
        r[0x20 + 4 * k..0x24 + 4 * k].copy_from_slice(&v.to_bits().to_le_bytes());
    }
    let rot = t
        .get("rotation")
        .and_then(|v| v.as_array())
        .filter(|a| a.len() == 9)
        .ok_or("a placement without a 9-value rotation")?;
    for (k, v) in rot.iter().enumerate() {
        let x = f32_of(v)?;
        if !x.is_finite() {
            return Err("WLD.7 a rotation is not finite".into());
        }
        // The original stores k/8192 in a signed 16-bit word; a value off that grid is rounded to it.
        let q = (x * 8192.0).round().clamp(-32768.0, 32767.0) as i16;
        r[0x2C + 2 * k..0x2E + 2 * k].copy_from_slice(&q.to_le_bytes());
    }
    for (key, at) in [("bbox_min", 0usize), ("bbox_max", 12)] {
        if let Some(v) = t.get(key) {
            for (k, x) in f32x3(v)?.iter().enumerate() {
                r[at + 4 * k..at + 4 * k + 4].copy_from_slice(&x.to_bits().to_le_bytes());
            }
        }
    }
    Ok(r)
}

/// A stream section's file as read: its number and scenery sections (instances as 64-byte records).
#[derive(Clone, Debug, PartialEq)]
pub struct SectionFile {
    pub number: u32,
    pub scenery: Vec<Scenery>,
}

/// Reads `sections/<n>.toml` of `region`; `path` is its item path (the folder the arrays' files lie in), `items`
/// gives the `.bin` files. The digests of the arrays are checked unless the set is verified already.
pub fn read_section(items: &dyn ItemSet, path: &str, region: &str) -> Result<SectionFile, String> {
    let bytes = items.get(path).ok_or_else(|| format!("no item {path}"))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| format!("{path} is not UTF-8"))?;
    if let Some(fast) = fast::section(text) {
        return read_fast(items, path, region, fast);
    }
    let doc = parse_doc(text).map_err(|e| format!("{path}: {e}"))?;
    let at = |e: String| format!("{path}: {e}");
    schema_of(&doc, "ob.section/1.").map_err(at)?;
    let number = u32_of(&doc, "number", None).map_err(at)?;
    let stem = path.rsplit('/').next().and_then(|n| n.strip_suffix(".toml")).and_then(|n| n.parse::<u32>().ok());
    if stem != Some(number) || !path.starts_with(&format!("world/{region}/sections/")) {
        return Err(format!("WLD.1 {path} holds stream section {number}"));
    }
    let dir = &path[..path.rfind('/').map_or(0, |i| i + 1)];
    let list = doc.get("scenery").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    if list.len() > 2 {
        return Err(format!("WLD.3 {path}: {} scenery sections in one stream section", list.len()));
    }
    let mut out = SectionFile { number, scenery: Vec::new() };
    for v in &list {
        let t = v.as_table().ok_or_else(|| at("a scenery section is not a table".into()))?;
        let number = u32_of(t, "number", None).map_err(at)?;
        let mut infos = Vec::new();
        for iv in
            t.get("info").and_then(|v| v.as_array()).ok_or_else(|| at("a scenery section without infos".into()))?
        {
            let it = iv.as_table().ok_or_else(|| at("an info is not a table".into()))?;
            let name = str_of(it, "name").map_err(at)?;
            if name.len() > 31 || !name.bytes().all(|c| (0x20..0x7F).contains(&c)) {
                return Err(at(format!("an info name {name:?} is not printable ASCII of at most 31 characters")));
            }
            let lod = it
                .get("lod")
                .and_then(|v| v.as_array())
                .filter(|a| a.len() == 3)
                .ok_or_else(|| at("an info without three lod hashes".into()))?;
            infos.push(Info {
                name,
                lod: [hash_of(&lod[0]).map_err(at)?, hash_of(&lod[1]).map_err(at)?, hash_of(&lod[2]).map_err(at)?],
                u_0x2c: u32_of(it, "u_0x2c", Some(0)).map_err(at)?,
                radius_m: f32_of(it.get("radius_m").ok_or_else(|| at("an info without radius_m".into()))?)
                    .map_err(at)?,
                u_0x40: u32_of(it, "u_0x40", Some(0)).map_err(at)?,
            });
        }
        if infos.len() > 65_535 {
            return Err(at("more than 65,535 infos".into()));
        }
        let instances = match (t.get("instances"), t.get("placement")) {
            (Some(d), None) => descriptor_bytes(items, dir, d, number, items.verified()).map_err(at)?,
            (None, Some(p)) => {
                let list = p.as_array().ok_or_else(|| at("placement is not an array".into()))?;
                let mut b = Vec::with_capacity(list.len() * INSTANCE);
                for pv in list {
                    b.extend_from_slice(
                        &inline_instance(
                            pv.as_table().ok_or_else(|| at("a placement is not a table".into()))?,
                            infos.len(),
                        )
                        .map_err(at)?,
                    );
                }
                b
            }
            _ => {
                return Err(format!(
                    "WLD.4 {path}: scenery section {number} gives its instances in both forms or in neither"
                ));
            }
        };
        check_instances(path, number, infos.len(), &instances)?;
        out.scenery.push(Scenery { number, infos, instances });
    }
    Ok(out)
}

/// [`read_section`] for a section the fast reader took (the writer's own external-array form): the same rules.
fn read_fast(items: &dyn ItemSet, path: &str, region: &str, f: fast::Section) -> Result<SectionFile, String> {
    let at = |e: String| format!("{path}: {e}");
    let number = f.number;
    let stem = path.rsplit('/').next().and_then(|n| n.strip_suffix(".toml")).and_then(|n| n.parse::<u32>().ok());
    if stem != Some(number) || !path.starts_with(&format!("world/{region}/sections/")) {
        return Err(format!("WLD.1 {path} holds stream section {number}"));
    }
    let dir = &path[..path.rfind('/').map_or(0, |i| i + 1)];
    if f.scenery.len() > 2 {
        return Err(format!("WLD.3 {path}: {} scenery sections in one stream section", f.scenery.len()));
    }
    let mut out = SectionFile { number, scenery: Vec::new() };
    for s in f.scenery {
        let number = s.number;
        for i in &s.infos {
            if i.name.len() > 31 || !i.name.bytes().all(|c| (0x20..0x7F).contains(&c)) {
                return Err(at(format!("an info name {:?} is not printable ASCII of at most 31 characters", i.name)));
            }
        }
        if s.infos.len() > 65_535 {
            return Err(at("more than 65,535 infos".into()));
        }
        let d = &s.instances;
        let instances =
            array_bytes(items, dir, &d.file, d.offset, d.count, Some(&d.digest), number, items.verified()).map_err(at)?;
        check_instances(path, number, s.infos.len(), &instances)?;
        out.scenery.push(Scenery { number, infos: s.infos, instances });
    }
    Ok(out)
}

/// An instance table's rules (`WLD.5` to `WLD.7`, the count).
fn check_instances(path: &str, number: u32, infos: usize, instances: &[u8]) -> Result<(), String> {
    if instances.len() / INSTANCE > 65_535 {
        return Err(format!("{path}: more than 65,535 instances"));
    }
    for r in instances.chunks_exact(INSTANCE) {
        if usize::from(le16(r, 0x18)) >= infos {
            return Err(format!(
                "WLD.5 {path}: an instance of scenery section {number} names info {} of {infos}",
                le16(r, 0x18)
            ));
        }
        if le16(r, 0x3E) != 0 {
            return Err(format!("WLD.6 {path}: an instance's pad is not zero"));
        }
        if (0..3).any(|k| !f32_at(r, 0x20 + 4 * k).is_finite()) {
            return Err(format!("WLD.7 {path}: a position is not finite"));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn array_bytes(
    items: &dyn ItemSet,
    dir: &str,
    file: &str,
    offset: usize,
    count: usize,
    digest: Option<&str>,
    number: u32,
    verified: bool,
) -> Result<Vec<u8>, String> {
    if !file.ends_with(".bin") || file.split('/').any(|p| p.is_empty() || p == "..") {
        return Err(format!("the array file {file:?} is not a relative .bin path"));
    }
    if offset % 16 != 0 {
        return Err("an array offset is not a multiple of 16".into());
    }
    let bin = items.get(&format!("{dir}{file}")).ok_or_else(|| format!("no item {dir}{file}"))?;
    let end = count.checked_mul(INSTANCE).and_then(|n| n.checked_add(offset)).filter(|&e| e <= bin.len());
    let end = end.ok_or_else(|| format!("the array of scenery section {number} lies outside {file}"))?;
    let bytes = bin[offset..end].to_vec();
    if !verified && let Some(dg) = digest {
        let want = Digest::parse(dg).map_err(|r| r.to_string())?;
        if want.alg().of(&bytes) != want {
            return Err(format!("the instances of scenery section {number} do not match their digest"));
        }
    }
    Ok(bytes)
}

fn descriptor_bytes(
    items: &dyn ItemSet,
    dir: &str,
    v: &toml::Value,
    number: u32,
    verified: bool,
) -> Result<Vec<u8>, String> {
    let d = v.as_table().ok_or("instances is not an array descriptor")?;
    let file = str_of(d, "file")?;
    if !file.ends_with(".bin") || file.split('/').any(|p| p.is_empty() || p == "..") {
        return Err(format!("the array file {file:?} is not a relative .bin path"));
    }
    if str_of(d, "layout")? != LAYOUT {
        return Err(format!("WLD.4 scenery section {number}: the instances' layout is not {LAYOUT}"));
    }
    let offset = d.get("offset").and_then(|v| v.as_integer()).and_then(|i| usize::try_from(i).ok()).ok_or("offset")?;
    let count = d.get("count").and_then(|v| v.as_integer()).and_then(|i| usize::try_from(i).ok()).ok_or("count")?;
    let digest = match d.get("digest") {
        Some(dg) => Some(dg.as_str().ok_or("digest")?),
        None => None,
    };
    array_bytes(items, dir, &file, offset, count, digest, number, verified)
}

// ---- the model (Eq1) --------------------------------------------------------------------------------------------

#[derive(Default)]
struct MInfo {
    name: String,
    lod: [u32; 3],
    radius: f32,
}
ob_core::persist!(MInfo { name, lod, radius });

#[derive(Default)]
struct MInstance {
    bbox_min: [f32; 3],
    bbox_max: [f32; 3],
    info: u16,
    flags: u16,
    position: [f32; 3],
    rotation: [f32; 9],
}
ob_core::persist!(MInstance { bbox_min, bbox_max, info, flags, position, rotation });

#[derive(Default)]
struct MScenery {
    number: u32,
    infos: Vec<MInfo>,
    instances: Vec<MInstance>,
}
ob_core::persist!(MScenery { number, infos, instances });

#[derive(Default)]
struct MSection {
    name: String,
    number: u32,
    offset: u32,
    size: u32,
}
ob_core::persist!(MSection { name, number, offset, size });

/// What the engine builds from a region's two files: its stream-section table and, in table order, the scenery
/// sections of every stream section it loads (the `--` record never loads, world.md §1).
#[derive(Default)]
pub struct WorldModel {
    sections: Vec<MSection>,
    scenery: Vec<MScenery>,
}
ob_core::persist!(WorldModel { sections, scenery });

impl Model for WorldModel {
    fn hash(&self) -> Digest {
        crate::graduate::eq1(self)
    }
}

fn instance_model(r: &[u8]) -> MInstance {
    let f = |at| f32_at(r, at);
    // The engine's reading of the rotation: the file's rows as columns of a column-major matrix.
    let rotation = std::array::from_fn(|k| f32::from(i16::from_le_bytes([r[0x2C + 2 * k], r[0x2D + 2 * k]])) / 8192.0);
    MInstance {
        bbox_min: [f(0), f(4), f(8)],
        bbox_max: [f(12), f(16), f(20)],
        info: le16(r, 0x18),
        flags: le16(r, 0x1A),
        position: [f(0x20), f(0x24), f(0x28)],
        rotation,
    }
}

fn scenery_model(s: &Scenery) -> MScenery {
    MScenery {
        number: s.number,
        infos: s.infos.iter().map(|i| MInfo { name: i.name.clone(), lod: i.lod, radius: i.radius_m }).collect(),
        instances: s.instances.chunks_exact(INSTANCE).map(instance_model).collect(),
    }
}

fn engine_model(s: &engine_scenery::ScenerySection) -> MScenery {
    MScenery {
        number: s.section_number,
        infos: s.infos.iter().map(|i| MInfo { name: i.name.clone(), lod: i.lod_solids, radius: i.radius }).collect(),
        instances: s
            .instances
            .iter()
            .map(|i| MInstance {
                bbox_min: i.bbox_min,
                bbox_max: i.bbox_max,
                info: i.info,
                flags: i.flags,
                position: i.position.to_array(),
                rotation: i.rotation.to_cols_array(),
            })
            .collect(),
    }
}

/// The top-level scenery chunks of a stream file: (offset of the header, size with header).
fn scenery_chunks(stream: &[u8]) -> Vec<(usize, usize)> {
    eb::chunks(stream, 0).filter(|c| c.id == SCENERY).map(|c| (c.offset - 8, c.body.len() + 8)).collect()
}

fn region_of(unit: &str) -> Option<&str> {
    unit.strip_prefix(UNIT).filter(|r| !r.is_empty())
}

fn is_file(path: &str, region: &str, stream: bool) -> bool {
    let want = if stream { format!("TRACKS/STREAM{region}.BUN") } else { format!("TRACKS/{region}.BUN") };
    path.replace('\\', "/").eq_ignore_ascii_case(&want)
}

// ---- placements -------------------------------------------------------------------------------------------------

/// A placement's key: (region, scenery section number, index in that section) (world.md §2).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlacementKey {
    pub region: String,
    pub scenery: u32,
    pub index: u32,
}

impl PlacementKey {
    /// The key as `placements.toml` writes it inside a region: `<scenery>/<index>`.
    pub fn short(&self) -> String {
        format!("{}/{}", self.scenery, self.index)
    }
}

impl std::fmt::Display for PlacementKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "placement:{}/{}/{}", self.region, self.scenery, self.index)
    }
}

/// One original placement as the open files hold it.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub key: PlacementKey,
    /// The stream section whose file holds the placement's scenery section.
    pub stream_section: u32,
    pub info: u16,
    pub flags: u16,
    pub position: [f32; 3],
    /// The drawn solids' hashes (LOD A, B, C) of the placement's info.
    pub lod: [u32; 3],
}

/// Every original placement of a region in the engine's order (stream sections in table order, scenery sections
/// in chunk order, instances in index order), read from the open files of the unit `world-<region>`.
pub fn placements(region: &str, items: &dyn ItemSet) -> Result<Vec<Placement>, String> {
    let (reg, files) = read_region(region, items)?;
    let _ = reg;
    let mut out = Vec::new();
    for f in &files {
        for s in &f.scenery {
            for (index, r) in s.instances.chunks_exact(INSTANCE).enumerate() {
                let info = le16(r, 0x18);
                out.push(Placement {
                    key: PlacementKey { region: region.to_string(), scenery: s.number, index: index as u32 },
                    stream_section: f.number,
                    info,
                    flags: le16(r, 0x1A),
                    position: [f32_at(r, 0x20), f32_at(r, 0x24), f32_at(r, 0x28)],
                    lod: s.infos[usize::from(info)].lod,
                });
            }
        }
    }
    Ok(out)
}

/// The region table and the section files that load, in table order (the `--` record and stream sections without a
/// file give none), with the region's own rules checked (WLD.1 to WLD.7).
pub fn read_region(region: &str, items: &dyn ItemSet) -> Result<(Region, Vec<SectionFile>), String> {
    let path = region_item(region);
    let bytes = items.get(&path).ok_or_else(|| format!("no item {path}"))?;
    let reg = Region::from_toml(std::str::from_utf8(&bytes).map_err(|_| format!("{path} is not UTF-8"))?, region)?;
    let mut files = Vec::new();
    let mut numbers = HashSet::new();
    // The section files are read side by side (each is its own small document), then checked in table order.
    let read: Vec<Result<Option<SectionFile>, String>> = {
        use rayon::prelude::*;
        let listed: Vec<u32> = reg.sections.iter().filter(|s| s.number != 0).map(|s| s.number).collect();
        listed
            .par_iter()
            .map(|&n| {
                let p = section_item(region, n);
                if items.get(&p).is_none() {
                    return Ok(None);
                }
                read_section(items, &p, region).map(Some)
            })
            .collect()
    };
    for f in read {
        let Some(f) = f? else { continue };
        for sc in &f.scenery {
            if !numbers.insert(sc.number) {
                return Err(format!("WLD.3 scenery section {} is used twice in {region}", sc.number));
            }
        }
        files.push(f);
    }
    // A file of the folder that the table does not list is not loaded: it is a wrong place (WLD.1).
    let known: HashSet<String> = reg.sections.iter().map(|s| section_item(region, s.number)).collect();
    for p in items.paths() {
        if p.starts_with(&format!("world/{region}/sections/")) && p.ends_with(".toml") && !known.contains(&p) {
            return Err(format!("WLD.1 {p} holds a stream section region.toml does not list"));
        }
    }
    Ok((reg, files))
}

// ---- the kind ---------------------------------------------------------------------------------------------------

/// What `decode` makes of the two track files of a region.
struct Plan {
    /// The claimed chunks of the track file by header offset: (item names).
    track: HashMap<u64, Vec<String>>,
    /// The same for the stream file.
    stream: HashMap<u64, Vec<String>>,
    /// The scenery sections taken over (their numbers).
    taken: HashSet<u32>,
    items: Vec<Item>,
}

/// The stream section whose range holds a whole chunk, when exactly one loaded (non-zero) record does.
fn owner(reg: &Region, at: usize, total: usize) -> Option<u32> {
    let mut found = None;
    for s in reg.sections.iter().filter(|s| s.number != 0) {
        let (from, to) = (s.stream_offset as usize, s.stream_offset as usize + s.stream_size as usize);
        if at >= from && at + total <= to {
            if found.is_some() {
                return None;
            }
            found = Some(s.number);
        }
    }
    found
}

fn plan(region: &str, track: Option<&[u8]>, stream: Option<&[u8]>) -> Plan {
    let mut p = Plan { track: HashMap::new(), stream: HashMap::new(), taken: HashSet::new(), items: Vec::new() };
    let (Some(track), reg) = (track, region) else { return p };
    let Some(r) = Region::from_original(reg, track) else { return p };
    // The two chunks of the table.
    let item = region_item(reg);
    let toml = r.to_toml();
    let again = Region::from_toml(&toml, reg).ok();
    let table_at = eb::chunks(track, 0).find(|c| c.id == TABLE).map(|c| c.offset as u64 - 8);
    let detail_at = eb::chunks(track, 0)
        .filter(|c| c.is_container() && c.id == 0x8003_4150)
        .find_map(|c| c.children().find(|k| k.id == DETAIL))
        .map(|k| k.offset as u64 - 8);
    if again.as_ref() != Some(&r) {
        return p;
    }
    let (Some(t), Some(d)) = (table_at, detail_at) else { return p };
    p.track.insert(t, vec![item.clone()]);
    p.track.insert(d, vec![item.clone()]);
    p.items.push(Item { path: item, bytes: toml.into_bytes(), stored: true });
    let Some(stream) = stream else { return p };
    // The scenery sections, grouped by the stream section that holds them.
    let mut groups: BTreeMap<u32, Vec<Parsed>> = BTreeMap::new();
    let mut used = HashSet::new();
    let mut dup = HashSet::new();
    for (at, total) in scenery_chunks(stream) {
        let Some(n) = owner(&r, at, total) else { continue };
        let Some(parsed) = parse_scenery(stream, at, total) else { continue };
        if !used.insert(parsed.scenery.number) {
            dup.insert(parsed.scenery.number);
        }
        groups.entry(n).or_default().push(parsed);
    }
    for (n, list) in groups {
        if list.len() > 2 || list.iter().any(|s| dup.contains(&s.scenery.number)) {
            continue;
        }
        let refs: Vec<&Scenery> = list.iter().map(|s| &s.scenery).collect();
        let bin_name = format!("{n}.bin");
        let (toml, bin) = section_toml(n, &refs, &bin_name, false);
        let (tp, bp) = (section_item(reg, n), section_bin(reg, n));
        for s in &list {
            let sel = format!("#{}", s.scenery.number);
            let first = [tp.clone(), sel.clone()];
            p.stream.insert(s.at[0], first.to_vec());
            p.stream.insert(s.at[1], first.to_vec());
            p.stream.insert(s.at[2], vec![tp.clone(), bp.clone(), sel]);
            let _ = s.data;
            p.taken.insert(s.scenery.number);
        }
        p.items.push(Item { path: tp, bytes: toml.into_bytes(), stored: true });
        p.items.push(Item { path: bp, bytes: bin, stored: true });
    }
    p
}

impl Kind for World {
    fn name(&self) -> &'static str {
        "world"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        4
    }

    fn version(&self) -> u32 {
        // 2: the region and section files and the big file maps are stored, so the game maps them in place (the loader
        // of the open files).
        2
    }

    fn stores_big_maps(&self) -> bool {
        true
    }

    fn scope(&self) -> Scope {
        Scope::new(&["world-*"])
            .files(&["TRACKS/*.BUN"])
            .chunks(Chunks::Ids(&[TABLE, DETAIL, HEADER, INFOS, INSTANCES]))
    }

    fn session<'a>(&'a self, input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        let region = region_of(input.unit).ok_or("not a world unit")?.to_string();
        let track = input.files.iter().find(|f| is_file(f.path, &region, false));
        let stream = input.files.iter().find(|f| is_file(f.path, &region, true));
        let plan = plan(&region, track.map(|f| &f.bytes[..]), stream.map(|f| &f.bytes[..]));
        // Each claimed chunk must come back byte for byte from the items before it is claimed.
        let check = MemItems(plan.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect());
        Ok(Box::new(WorldSession { region, plan, check }))
    }

    fn encode(
        &self,
        unit: &str,
        items: &dyn ItemSet,
        _original: &str,
        node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        let region = region_of(unit).ok_or("not a world unit")?;
        self.encode_with(region, items, node, out)
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let region = region_of(input.unit).ok_or("not a world unit")?;
        let mut m = WorldModel::default();
        let (Some(track), Some(stream)) = (
            input.files.iter().find(|f| is_file(f.path, region, false)),
            input.files.iter().find(|f| is_file(f.path, region, true)),
        ) else {
            return Ok(Box::new(m));
        };
        let table = engine_track::parse_streaming_sections(&track.bytes).map_err(|e| format!("{e:#}"))?;
        m.sections = table
            .iter()
            .map(|s| MSection { name: s.name.clone(), number: s.number, offset: s.file_offset, size: s.size })
            .collect();
        // What the kind takes over (the model is of that, never of the chunks it leaves kept).
        let taken = plan(region, Some(&track.bytes), Some(&stream.bytes)).taken;
        let chunks: Vec<_> = eb::chunks(&stream.bytes, 0).filter(|c| c.id == SCENERY).collect();
        for s in table.iter().filter(|s| s.number != 0) {
            let (from, to) = (s.file_offset as usize, s.file_offset as usize + s.size as usize);
            for c in chunks.iter().filter(|c| c.offset - 8 >= from && c.offset + c.body.len() <= to) {
                let sec = engine_scenery::parse_scenery_section(*c).map_err(|e| format!("{e:#}"))?;
                if taken.contains(&sec.section_number) {
                    m.scenery.push(engine_model(&sec));
                }
            }
        }
        Ok(Box::new(m))
    }

    fn load_open(&self, unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let region = region_of(unit).ok_or("not a world unit")?;
        let mut m = WorldModel::default();
        if items.get(&region_item(region)).is_none() {
            return Ok(Box::new(m));
        }
        let (reg, files) = read_region(region, items)?;
        m.sections = reg
            .sections
            .iter()
            .map(|s| MSection { name: s.name.clone(), number: s.number, offset: s.stream_offset, size: s.stream_size })
            .collect();
        for f in &files {
            m.scenery.extend(f.scenery.iter().map(scenery_model));
        }
        Ok(Box::new(m))
    }
}

/// A node with the items a claim names (the encoder reads only `path`, `offset` and `items`).
fn node_with(n: &Node, items: &[String]) -> Node {
    let mut n = n.clone();
    n.items = items.to_vec();
    n
}

/// One region's decoding: the plan made of its two track files, asked about each chunk.
struct WorldSession {
    region: String,
    plan: Plan,
    check: MemItems,
}

impl Session for WorldSession {
    fn wants(&self, file: &InputFile) -> bool {
        is_file(file.path, &self.region, false) || is_file(file.path, &self.region, true)
    }

    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        let claims = if is_file(file.path, &self.region, false) { &self.plan.track } else { &self.plan.stream };
        let names = claims.get(&c.offset)?;
        let node = Node::new(c.path, c.offset, c.size, Fate::Decoded);
        let mut out = Vec::new();
        let rebuilt = WORLD.encode_with(&self.region, &self.check, &node_with(&node, names), &mut out);
        if !(rebuilt.is_ok() && out[..] == file.bytes[c.offset as usize..(c.offset + c.size) as usize]) {
            return None;
        }
        let items = self
            .plan
            .items
            .iter()
            .filter(|i| names.contains(&i.path))
            .map(|i| Item { path: i.path.clone(), bytes: i.bytes.clone(), stored: i.stored })
            .collect();
        Some(Taken {
            claim: Claim::Decode { count: 1, items: names.clone(), proof: Proof::Bytes, patches: vec![] },
            items,
        })
    }
}

thread_local! {
    /// The section file the encoder read last: the three chunks of a scenery section are rebuilt one after the
    /// other from the same file.
    static LAST_SECTION: std::cell::RefCell<Option<(String, Digest, std::sync::Arc<SectionFile>)>> =
        const { std::cell::RefCell::new(None) };
}

/// [`read_section`] for a rebuild: the last file read is reused when its path and the digest of its text are the same (the three chunks of one scenery section follow each other).
fn read_section_cached(
    items: &dyn ItemSet,
    path: &str,
    region: &str,
) -> Result<std::sync::Arc<SectionFile>, String> {
    let _g = ob_core::prof::span("world encode: get");
    let bytes = items.get(path).ok_or_else(|| format!("no item {path}"))?;
    drop(_g);
    let tag = Alg::Xxh3_128.of(&bytes);
    let hit = LAST_SECTION.with(|c| {
        c.borrow().as_ref().filter(|(p, t, _)| p == path && *t == tag).map(|(_, _, f)| f.clone())
    });
    if let Some(f) = hit {
        return Ok(f);
    }
    let _r = ob_core::prof::span("world encode: read section");
    let f = std::sync::Arc::new(read_section(items, path, region)?);
    drop(_r);
    LAST_SECTION.with(|c| *c.borrow_mut() = Some((path.to_string(), tag, f.clone())));
    Ok(f)
}

impl World {
    fn encode_with(&self, region: &str, items: &dyn ItemSet, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        let id = id_of(&node.path).ok_or("a node without a chunk id")?;
        let first = node.items.first().ok_or("a decoded node without items")?;
        match id {
            TABLE | DETAIL => {
                let bytes = items.get(first).ok_or_else(|| format!("no item {first}"))?;
                let reg =
                    Region::from_toml(std::str::from_utf8(&bytes).map_err(|_| "region.toml is not UTF-8")?, region)?;
                out.extend_from_slice(&if id == TABLE { reg.table_chunk() } else { reg.detail_chunk() });
            }
            HEADER | INFOS | INSTANCES => {
                let want: u32 = node
                    .items
                    .iter()
                    .find_map(|s| s.strip_prefix('#'))
                    .and_then(|s| s.parse().ok())
                    .ok_or("a scenery node without its section number")?;
                let file = read_section_cached(items, first, region)?;
                let s = file
                    .scenery
                    .iter()
                    .find(|s| s.number == want)
                    .ok_or_else(|| format!("{first} has no scenery section {want}"))?;
                out.extend_from_slice(&match id {
                    HEADER => s.header_chunk(),
                    INFOS => s.infos_chunk(),
                    _ => s.instances_chunk(node.offset),
                });
            }
            _ => return Err(format!("chunk 0x{id:08X} is not the world kind's")),
        }
        Ok(())
    }
}

// ---- the game's reader of the open files -------------------------------------------------------------------------

/// The items of a region as the mounted layer holds them, by their logical path.
struct MappedItems(HashMap<String, ob_core::game_fs::Mapped>);

impl ItemSet for MappedItems {
    fn get(&self, path: &str) -> Option<std::borrow::Cow<'_, [u8]>> {
        self.0.get(path).map(|m| std::borrow::Cow::Borrowed(&m[..]))
    }
    fn paths(&self) -> Vec<String> {
        let mut v: Vec<String> = self.0.keys().cloned().collect();
        v.sort();
        v
    }
    fn verified(&self) -> bool {
        true
    }
}

/// `L4RA` of `TRACKS/L4RA.BUN`.
fn region_of_track_file(path: &std::path::Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_suffix(".BUN").or_else(|| name.strip_suffix(".bun"))?;
    (!stem.is_empty() && !stem.to_ascii_uppercase().starts_with("STREAM")).then(|| stem.to_ascii_uppercase())
}

/// A scenery section as the engine's parser gives it ([`engine_scenery::parse_scenery_section`]).
fn engine_section(s: &Scenery) -> engine_scenery::ScenerySection {
    engine_scenery::ScenerySection {
        section_number: s.number,
        infos: s
            .infos
            .iter()
            .map(|i| engine_scenery::SceneryInfo { name: i.name.clone(), lod_solids: i.lod, radius: i.radius_m })
            .collect(),
        instances: s
            .instances
            .chunks_exact(INSTANCE)
            .map(|r| {
                let m: [f32; 9] = std::array::from_fn(|k| f32::from(i16::from_le_bytes([r[0x2C + 2 * k], r[0x2D + 2 * k]])) / 8192.0);
                engine_scenery::SceneryInstance {
                    bbox_min: [f32_at(r, 0), f32_at(r, 4), f32_at(r, 8)],
                    bbox_max: [f32_at(r, 12), f32_at(r, 16), f32_at(r, 20)],
                    info: le16(r, 0x18),
                    flags: le16(r, 0x1A),
                    position: glam::Vec3::new(f32_at(r, 0x20), f32_at(r, 0x24), f32_at(r, 0x28)),
                    rotation: glam::Mat3::from_cols_array(&m),
                }
            })
            .collect(),
    }
}

/// The scenery sections of the region of the track file at `path` (`TRACKS/<R>.BUN`) as the engine's parser gives
/// them from the stream file, each with the stream section that holds it, in the engine's order (stream sections in
/// table order, scenery sections in file order), when the mounted base set holds every scenery chunk of the region as
/// items; None otherwise (no set, a region the set has not graduated or not whole, a file replaced in the game
/// folder): the game then reads the original file. The files are checked as at import (`WLD.1` to `WLD.7`).
pub fn open_scenery(path: &std::path::Path) -> Option<Result<Vec<(u32, engine_scenery::ScenerySection)>, String>> {
    let region = region_of_track_file(path)?;
    let found = ob_core::game_fs::items_of(path, "world");
    if found.is_empty() {
        return None;
    }
    let items = MappedItems(found.into_iter().map(|(rest, m)| (format!("world/{region}/{rest}"), m)).collect());
    Some(read_region(&region, &items).map(|(_, files)| {
        files.iter().flat_map(|f| f.scenery.iter().map(|s| (f.number, engine_section(s)))).collect()
    }))
}

/// The chunk ids of the scenery chunks the loader of the open files does not read from the stream file: pass them to
/// [`ob_core::game_fs::sparse`] once [`open_scenery`] answered.
pub const OPEN_SCENERY_CHUNKS: [u32; 3] = [HEADER, INFOS, INSTANCES];

mod fast;

#[cfg(test)]
mod tests;
