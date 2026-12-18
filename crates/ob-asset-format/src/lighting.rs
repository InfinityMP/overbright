//! The world's lighting as open files: kind `world-lighting` (docs/modding/asset-format/world.md §3.4.3, §3.4.4, §3.7).
//!
//! Per region unit `world-<R>`, three items, each claimed only when every container of its kind in the file reads
//! and rebuilds byte for byte (a file with one odd container keeps all of them whole, so an item is always the
//! whole of its file's chunks):
//!
//! | Original chunk (file) | Item | Schema |
//! |---|---|---|
//! | every `0x8003B600` parameter-map container of `TRACKS/<R>.BUN` | `world/<R>/fog.toml` | `ob.fog/1.0` |
//! | every `0x80135000` light pack of `TRACKS/STREAM<R>.BUN` | `world/<R>/lights.toml` | `ob.lights/1.0` |
//! | every `0x80135100` flare pack of `TRACKS/STREAM<R>.BUN` | `world/<R>/flares.toml` | `ob.flares/1.0` |
//!
//! Every byte of the chunks is a field of the text: the counts, strides and offsets are derived from the lists, the
//! link and flag words the loader overwrites are fields with their usual value as the default (written only when
//! another value stands there), and the alignment fill in front of a record array is derived from the chunk's place
//! in the file (the loader aligns on the file offset), so a pack rebuilt at its place has the original's bytes.
//!
//! The game reads the packs and the maps through [`parameter_maps`] and [`OpenPacks`]: the open items when the
//! mounted base set holds them and the file was not replaced in the game folder, else the original's bytes.

use crate::float::{self, Allow};
use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::region_items::Last;
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::roads_text::{self as rt, BytesModel, Tab};
use crate::text;
use crate::{Refusal, Rule};
use glam::{Vec2, Vec3};
use ob_formats::formats::bundle::Chunk;
use ob_formats::formats::fog_data::ParameterMap;
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::light_data::{FLARE_PACK, Flare, FlarePack, LIGHT_PACK, LightNode, LightPack, WorldLight};
use ob_formats::formats::parameter_map::{PARAMETER_MAPS, parse_parameter_maps};
use std::collections::{BTreeMap, HashMap};

/// The folder of the engine's reader the items are served under ([`ob_core::game_fs::items_of`]).
pub const FOLDER: &str = "lighting";
/// What the layer names the items: the upper-case file names.
pub const FOG_REST: &str = "FOG.TOML";
pub const LIGHTS_REST: &str = "LIGHTS.TOML";
pub const FLARES_REST: &str = "FLARES.TOML";

const MAP: u32 = 0x8003_B601;
const M_HEADER: u32 = 0x0003_B602;
const M_TYPES: u32 = 0x0003_B603;
const M_OFFSETS: u32 = 0x0003_B604;
const M_VALUES: u32 = 0x0003_B605;
const M_TREE_B: u32 = 0x0003_B607;
const M_TREE: u32 = 0x0003_B608;
const L_HEADER: u32 = 0x0013_5001;
const L_TREE: u32 = 0x0013_5002;
const L_LIGHTS: u32 = 0x0013_5003;
const F_HEADER: u32 = 0x0013_5101;
const F_FLARES: u32 = 0x0013_5102;

const ANY: Allow = Allow { infinite: true, nan: true };
/// The most maps, packs, nodes, lights and flares a text may hold (conventions §3.2 spirit: bounded input).
const MAX_MAPS: usize = 4096;
const MAX_PACKS: usize = 1 << 17;
const MAX_ROWS: usize = 1 << 20;
/// The alignment fill of the original's files.
const FILL: u8 = 0x11;

fn rte(rule: Rule, msg: impl Into<String>) -> Refusal {
    Refusal::new(rule, msg)
}

/// The three kinds of chunk the kind takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Fog,
    Lights,
    Flares,
}

impl Part {
    fn of(id: u32) -> Option<Part> {
        match id {
            PARAMETER_MAPS => Some(Part::Fog),
            LIGHT_PACK => Some(Part::Lights),
            FLARE_PACK => Some(Part::Flares),
            _ => None,
        }
    }

    fn item(self, region: &str) -> String {
        let name = match self {
            Part::Fog => "fog",
            Part::Lights => "lights",
            Part::Flares => "flares",
        };
        format!("world/{region}/{name}.toml")
    }

    fn rest(self) -> &'static str {
        match self {
            Part::Fog => FOG_REST,
            Part::Lights => LIGHTS_REST,
            Part::Flares => FLARES_REST,
        }
    }

    fn chunk(self) -> u32 {
        match self {
            Part::Fog => PARAMETER_MAPS,
            Part::Lights => LIGHT_PACK,
            Part::Flares => FLARE_PACK,
        }
    }
}

/// The parts a game file can hold (`TRACKS/L4RA.BUN`: fog; `TRACKS/STREAML4RA.BUN`: lights and flares) and the region.
fn parts_of(path: &str) -> Option<(String, Vec<Part>)> {
    let (dir, file) = path.rsplit_once('/')?;
    if !dir.eq_ignore_ascii_case("TRACKS") || !file.to_ascii_lowercase().ends_with(".bun") {
        return None;
    }
    let stem = &file[..file.len() - 4];
    if stem.len() > 6 && stem[..6].eq_ignore_ascii_case("STREAM") {
        Some((stem[6..].to_string(), vec![Part::Lights, Part::Flares]))
    } else {
        Some((stem.to_string(), vec![Part::Fog]))
    }
}

/// The items a game file's chunks are written to, as `(rest the layer names it, item path)`.
pub fn items_of_file(path: &str) -> Vec<(&'static str, String)> {
    let Some((region, parts)) = parts_of(path) else { return Vec::new() };
    parts.into_iter().map(|p| (p.rest(), p.item(&region))).collect()
}

// ---- small readers ------------------------------------------------------------------------------------------------

fn le32(b: &[u8], at: usize) -> u32 {
    rt::u32_at(b, at)
}

fn le16(b: &[u8], at: usize) -> u16 {
    rt::u16_at(b, at)
}

fn v3(b: &[u8], at: usize) -> [f32; 3] {
    [rt::f32_at(b, at), rt::f32_at(b, at + 4), rt::f32_at(b, at + 8)]
}

fn put_v3(o: &mut Vec<u8>, v: [f32; 3]) {
    for x in v {
        rt::put_f32(o, x);
    }
}

/// The children of a container body: `(id, body)` back to back, up to its end; None when they do not fit.
fn children(body: &[u8]) -> Option<Vec<(u32, usize, &[u8])>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < body.len() {
        if at + 8 > body.len() {
            return None;
        }
        let size = le32(body, at + 4) as usize;
        let b = body.get(at + 8..at + 8 + size)?;
        out.push((le32(body, at), at, b));
        at += 8 + size;
    }
    Some(out)
}

fn chunk_bytes(id: u32, body: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
}

/// The fill in front of a record array whose chunk body starts at file offset `body_at`: up to the next 16-byte
/// boundary (the loader's `(header + 0x17) & ~0xF`).
fn fill_at(body_at: u64) -> usize {
    ((16 - body_at % 16) % 16) as usize
}

/// The aligned data of a chunk whose body starts at `body_at`: None when the fill is not the original's `0x11`.
fn aligned(body: &[u8], body_at: u64) -> Option<&[u8]> {
    let pad = fill_at(body_at);
    let (f, rest) = (body.get(..pad)?, body.get(pad..)?);
    f.iter().all(|&b| b == FILL).then_some(rest)
}

fn f32_text(x: f32) -> String {
    rt::f(x)
}

fn hash_text(h: u32) -> String {
    format!("\"0x{h:08X}\"")
}

fn read_hash(t: &mut Tab, key: &'static str) -> Result<Option<u32>, Refusal> {
    t.name(key)
}

fn float_of(v: &toml::Value) -> Result<f32, Refusal> {
    float::read_f32(v, ANY)
}

// ============================================================================================================
// Fog: the parameter maps
// ============================================================================================================

#[derive(Clone, Debug, PartialEq)]
pub struct FogMap {
    pub name: u32,
    pub min: [f32; 2],
    pub max: [f32; 2],
    /// One type per field: 0 float, 1 signed integer (the engine reads every field as the float with the same bits).
    pub types: Vec<u32>,
    /// The value rows, as the 32-bit words stored.
    pub rows: Vec<Vec<u32>>,
    /// The quadtree's nodes; None: one value everywhere.
    pub tree: Option<Vec<[u16; 4]>>,
    /// The tree is the byte form (`0x3B607`).
    pub tree_bytes: bool,
}

fn parse_fog_map(map: &[u8]) -> Option<FogMap> {
    let ch = children(map)?;
    let ids: Vec<u32> = ch.iter().map(|c| c.0).collect();
    let tree_id = match &ids[..] {
        [M_HEADER, M_TYPES, M_OFFSETS, M_VALUES] => None,
        [M_HEADER, M_TYPES, M_OFFSETS, M_VALUES, t @ (M_TREE | M_TREE_B)] => Some(*t),
        _ => return None,
    };
    let h = ch[0].2;
    if h.len() != 0x24 {
        return None;
    }
    let (nodes, rows_n, stride, fields) =
        (le32(h, 0x14) as usize, le32(h, 0x18) as usize, le32(h, 0x1C) as usize, le32(h, 0x20) as usize);
    if fields == 0 || fields > 64 || stride != 4 * fields || rows_n == 0 || rows_n > MAX_ROWS {
        return None;
    }
    let (types_b, offs_b, vals) = (ch[1].2, ch[2].2, ch[3].2);
    if types_b.len() != 4 * fields || offs_b.len() != 4 * fields || vals.len() != rows_n * stride {
        return None;
    }
    if (0..fields).any(|f| le32(offs_b, 4 * f) as usize != 4 * f) {
        return None;
    }
    let types: Vec<u32> = (0..fields).map(|f| le32(types_b, 4 * f)).collect();
    if types.iter().any(|&t| t > 1) {
        return None;
    }
    let rows = (0..rows_n).map(|r| (0..fields).map(|f| le32(vals, r * stride + 4 * f)).collect()).collect();
    let (tree, tree_bytes) = match tree_id {
        None => {
            if nodes != 0 {
                return None;
            }
            (None, false)
        }
        Some(id) => {
            let (b, w) = (ch[4].2, if id == M_TREE { 8 } else { 4 });
            if b.is_empty() || b.len() % w != 0 || b.len() / w != nodes {
                return None;
            }
            let t = b
                .chunks_exact(w)
                .map(|n| if w == 8 { [le16(n, 0), le16(n, 2), le16(n, 4), le16(n, 6)] } else { n.map_u8() })
                .collect();
            (Some(t), id == M_TREE_B)
        }
    };
    Some(FogMap {
        name: le32(h, 0),
        min: [rt::f32_at(h, 4), rt::f32_at(h, 8)],
        max: [rt::f32_at(h, 0xC), rt::f32_at(h, 0x10)],
        types,
        rows,
        tree,
        tree_bytes,
    })
}

trait MapU8 {
    fn map_u8(&self) -> [u16; 4];
}

impl MapU8 for [u8] {
    fn map_u8(&self) -> [u16; 4] {
        [u16::from(self[0]), u16::from(self[1]), u16::from(self[2]), u16::from(self[3])]
    }
}

fn encode_fog_map(m: &FogMap, out: &mut Vec<u8>) {
    let fields = m.types.len();
    let mut body = Vec::new();
    let mut h = Vec::new();
    rt::put_u32(&mut h, m.name);
    for x in m.min.iter().chain(&m.max) {
        rt::put_f32(&mut h, *x);
    }
    rt::put_u32(&mut h, m.tree.as_ref().map_or(0, Vec::len) as u32);
    rt::put_u32(&mut h, m.rows.len() as u32);
    rt::put_u32(&mut h, 4 * fields as u32);
    rt::put_u32(&mut h, fields as u32);
    chunk_bytes(M_HEADER, &h, &mut body);
    let types: Vec<u8> = m.types.iter().flat_map(|t| t.to_le_bytes()).collect();
    chunk_bytes(M_TYPES, &types, &mut body);
    let offs: Vec<u8> = (0..fields as u32).flat_map(|f| (4 * f).to_le_bytes()).collect();
    chunk_bytes(M_OFFSETS, &offs, &mut body);
    let vals: Vec<u8> = m.rows.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    chunk_bytes(M_VALUES, &vals, &mut body);
    if let Some(t) = &m.tree {
        if m.tree_bytes {
            let b: Vec<u8> = t.iter().flatten().map(|&v| v as u8).collect();
            chunk_bytes(M_TREE_B, &b, &mut body);
        } else {
            let b: Vec<u8> = t.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
            chunk_bytes(M_TREE, &b, &mut body);
        }
    }
    chunk_bytes(MAP, &body, out);
}

/// The maps of one `0x8003B600` container's body.
fn parse_fog(body: &[u8]) -> Option<Vec<FogMap>> {
    let ch = children(body)?;
    if ch.is_empty() || ch.len() > MAX_MAPS {
        return None;
    }
    ch.iter().map(|(id, _, b)| (*id == MAP).then(|| parse_fog_map(b)).flatten()).collect()
}

fn encode_fog(maps: &[FogMap]) -> Vec<u8> {
    let mut o = Vec::new();
    for m in maps {
        encode_fog_map(m, &mut o);
    }
    o
}

fn fog_text(maps: &[FogMap]) -> String {
    let mut o = String::new();
    rt::line(&mut o, format_args!("schema = \"ob.fog/1.0\""));
    for m in maps {
        o.push_str("\n[[map]]\n");
        rt::line(&mut o, format_args!("name = {}", rt::name_text(m.name)));
        rt::line(&mut o, format_args!("min = {}", rt::vec(&m.min)));
        rt::line(&mut o, format_args!("max = {}", rt::vec(&m.max)));
        rt::line(&mut o, format_args!("types = [{}]", m.types.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")));
        if m.tree_bytes {
            rt::line(&mut o, format_args!("tree_bytes = true"));
        }
        o.push_str("rows = [\n");
        for r in &m.rows {
            let cells: Vec<String> = r
                .iter()
                .zip(&m.types)
                .map(|(&w, &t)| if t == 0 { f32_text(f32::from_bits(w)) } else { (w as i32).to_string() })
                .collect();
            rt::line(&mut o, format_args!("  [{}],", cells.join(", ")));
        }
        o.push_str("]\n");
        if let Some(t) = &m.tree {
            o.push_str("tree = [\n");
            for n in t {
                rt::line(&mut o, format_args!("  [{}, {}, {}, {}],", n[0], n[1], n[2], n[3]));
            }
            o.push_str("]\n");
        }
    }
    o
}

fn parse_fog_text(src: &str) -> Result<Vec<FogMap>, Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "fog", major: 1, minor: 0 }])?;
    let mut tab = Tab::new(&doc, "fog file");
    tab.str("schema")?;
    let mut out = Vec::new();
    for m in tab.tables("map", MAX_MAPS)? {
        let mut t = Tab::new(m, "map");
        let name = read_hash(&mut t, "name")?.ok_or_else(|| rte(Rule::Conv5, "map: `name` missing"))?;
        let min = t.floats::<2>("min", None)?;
        let max = t.floats::<2>("max", None)?;
        let types_v = t.array("types", 64)?.ok_or_else(|| rte(Rule::Conv5, "map: `types` missing"))?;
        let types: Vec<u32> = types_v
            .iter()
            .map(|v| rt::int_value(v, 0, 1).map(|x| x as u32).map_err(|m| rte(Rule::Conv6, m).in_field("types")))
            .collect::<Result<_, _>>()?;
        if types.is_empty() {
            return Err(rte(Rule::Conv6, "map: `types` is empty").in_field("types"));
        }
        let tree_bytes = match t.has("tree_bytes") {
            true => t.int("tree_bytes", 0, 1, None).ok().is_some_and(|v| v == 1) || tree_bytes_flag(m),
            false => false,
        };
        let rows_v = t.array("rows", MAX_ROWS)?.ok_or_else(|| rte(Rule::Conv5, "map: `rows` missing"))?;
        if rows_v.is_empty() {
            return Err(rte(Rule::Conv6, "map: `rows` needs at least one row").in_field("rows"));
        }
        let mut rows = Vec::with_capacity(rows_v.len());
        for r in rows_v {
            let a = r.as_array().filter(|a| a.len() == types.len()).ok_or_else(|| {
                rte(Rule::Conv6, format!("map: a row needs {} values", types.len())).in_field("rows")
            })?;
            let mut row = Vec::with_capacity(a.len());
            for (v, &ty) in a.iter().zip(&types) {
                row.push(if ty == 0 {
                    float_of(v).map_err(|r| r.in_field("rows"))?.to_bits()
                } else {
                    rt::int_value(v, i64::from(i32::MIN), i64::from(i32::MAX)).map_err(|m| rte(Rule::Conv6, m).in_field("rows"))?
                        as i32 as u32
                });
            }
            rows.push(row);
        }
        let tree = match t.array("tree", MAX_ROWS)? {
            None => None,
            Some(a) => {
                let hi = if tree_bytes { 255 } else { 65535 };
                let mut nodes = Vec::with_capacity(a.len());
                for n in a {
                    let q = n.as_array().filter(|q| q.len() == 4).ok_or_else(|| {
                        rte(Rule::Conv6, "map: a tree node has exactly four entries").in_field("tree")
                    })?;
                    let mut e = [0u16; 4];
                    for (d, v) in e.iter_mut().zip(q) {
                        *d = rt::int_value(v, 0, hi).map_err(|m| rte(Rule::Conv6, m).in_field("tree"))? as u16;
                    }
                    nodes.push(e);
                }
                if nodes.is_empty() {
                    return Err(rte(Rule::Conv6, "map: an empty `tree` (leave it out)").in_field("tree"));
                }
                Some(nodes)
            }
        };
        if tree.is_none() && tree_bytes {
            return Err(rte(Rule::Conv6, "map: `tree_bytes` without a `tree`").in_field("tree_bytes"));
        }
        t.finish()?;
        out.push(FogMap { name, min, max, types, rows, tree, tree_bytes });
    }
    tab.finish()?;
    Ok(out)
}

/// `tree_bytes = true` (a boolean) as the reader's integer path cannot read it.
fn tree_bytes_flag(m: &toml::Table) -> bool {
    matches!(m.get("tree_bytes"), Some(toml::Value::Boolean(true)))
}

/// The engine's maps of the text (what the game's parser makes of the chunks, by name hash).
fn engine_maps(maps: &[FogMap]) -> HashMap<u32, ParameterMap> {
    maps.iter()
        .map(|m| {
            let e = ParameterMap {
                name_hash: m.name,
                min: Vec2::new(m.min[0], m.min[1]),
                max: Vec2::new(m.max[0], m.max[1]),
                rows: m.rows.iter().map(|r| r.iter().map(|&w| f32::from_bits(w)).collect()).collect(),
                tree: m.tree.clone().unwrap_or_default(),
            };
            (m.name, e)
        })
        .collect()
}

/// What Eq1 compares of a map set: the engine's maps by name hash, floats by their bits.
fn fog_model(maps: &HashMap<u32, ParameterMap>) -> String {
    let mut keys: Vec<_> = maps.keys().copied().collect();
    keys.sort_unstable();
    let mut s = String::new();
    for k in keys {
        let m = &maps[&k];
        s.push_str(&format!(
            "{k:08x} {:08x},{:08x} {:08x},{:08x}\n",
            m.min.x.to_bits(),
            m.min.y.to_bits(),
            m.max.x.to_bits(),
            m.max.y.to_bits()
        ));
        for r in &m.rows {
            s.push_str(&r.iter().map(|x| format!("{:08x}", x.to_bits())).collect::<Vec<_>>().join(" "));
            s.push('\n');
        }
        s.push_str(&format!("{:?}\n", m.tree));
    }
    s
}

// ============================================================================================================
// Lights: the light packs
// ============================================================================================================

#[derive(Clone, Debug, PartialEq)]
pub struct LightRec {
    pub u_0x00: u32,
    pub kind: u8,
    pub sub: u8,
    pub u_0x06: u8,
    pub on: u8,
    pub u_0x08: u32,
    pub colour: [u8; 3],
    pub u_0x0f: u8,
    pub position: [f32; 3],
    pub outer: f32,
    pub direction: [f32; 3],
    pub intensity: f32,
    pub inner: f32,
    pub cone: f32,
    pub u_0x38: u32,
    pub u_0x3c: u16,
    pub name: String,
    pub u_0x5c: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NodeRec {
    pub centre: [f32; 3],
    pub u_0x0c: u16,
    pub half: [f32; 3],
    /// The entries are child nodes (count > 0) rather than lights (count <= 0).
    pub children: bool,
    pub indices: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackRec {
    pub section: u32,
    pub u_tree_0x06: u16,
    pub u_tree_0x0a: u16,
    pub nodes: Vec<NodeRec>,
    pub lights: Vec<LightRec>,
}

const LIGHT: usize = 0x60;
const NODE: usize = 0x30;
/// The default of the constant words.
const DEFAULT_U_0X38: u32 = 0x477F_4A00;
/// The name's field: from +0x3E to +0x5C, with its NUL.
const NAME_LEN: usize = 0x1E;

fn parse_light(r: &[u8]) -> Option<LightRec> {
    let nf = &r[0x3E..0x5C];
    let nul = nf.iter().position(|&b| b == 0)?;
    if !nf[..nul].iter().all(|b| (0x20..0x7F).contains(b)) || nf[nul..].iter().any(|&b| b != 0) {
        return None;
    }
    Some(LightRec {
        u_0x00: le32(r, 0),
        kind: r[4],
        sub: r[5],
        u_0x06: r[6],
        on: r[7],
        u_0x08: le32(r, 8),
        colour: [r[0xC], r[0xD], r[0xE]],
        u_0x0f: r[0xF],
        position: v3(r, 0x10),
        outer: rt::f32_at(r, 0x1C),
        direction: v3(r, 0x20),
        intensity: rt::f32_at(r, 0x2C),
        inner: rt::f32_at(r, 0x30),
        cone: rt::f32_at(r, 0x34),
        u_0x38: le32(r, 0x38),
        u_0x3c: le16(r, 0x3C),
        name: String::from_utf8_lossy(&nf[..nul]).into_owned(),
        u_0x5c: le32(r, 0x5C),
    })
}

fn encode_light(l: &LightRec, o: &mut Vec<u8>) {
    rt::put_u32(o, l.u_0x00);
    o.extend_from_slice(&[l.kind, l.sub, l.u_0x06, l.on]);
    rt::put_u32(o, l.u_0x08);
    o.extend_from_slice(&[l.colour[0], l.colour[1], l.colour[2], l.u_0x0f]);
    put_v3(o, l.position);
    rt::put_f32(o, l.outer);
    put_v3(o, l.direction);
    rt::put_f32(o, l.intensity);
    rt::put_f32(o, l.inner);
    rt::put_f32(o, l.cone);
    rt::put_u32(o, l.u_0x38);
    rt::put_u16(o, l.u_0x3c);
    let mut name = l.name.as_bytes().to_vec();
    name.resize(NAME_LEN, 0);
    o.extend_from_slice(&name);
    rt::put_u32(o, l.u_0x5c);
}

fn parse_node(n: &[u8]) -> Option<NodeRec> {
    let count = le16(n, 0xE) as i16;
    let used = usize::from(count.unsigned_abs());
    if used > 10 || (used..10).any(|i| le16(n, 0x1C + 2 * i) != 0) {
        return None;
    }
    Some(NodeRec {
        centre: v3(n, 0),
        u_0x0c: le16(n, 0xC),
        half: v3(n, 0x10),
        children: count > 0,
        indices: (0..used).map(|i| le16(n, 0x1C + 2 * i)).collect(),
    })
}

fn encode_node(n: &NodeRec, o: &mut Vec<u8>) {
    put_v3(o, n.centre);
    rt::put_u16(o, n.u_0x0c);
    let used = n.indices.len() as i16;
    rt::put_u16(o, (if n.children { used } else { -used }) as u16);
    put_v3(o, n.half);
    for i in 0..10 {
        rt::put_u16(o, n.indices.get(i).copied().unwrap_or(0));
    }
}

/// One `0x80135000` container (`at`: its header's file offset, `body`: its body) as a pack; None when any byte
/// is not a field of [`PackRec`].
fn parse_pack(at: u64, body: &[u8]) -> Option<PackRec> {
    let ch = children(body)?;
    let [(L_HEADER, h_at, h), (L_TREE, t_at, t), (L_LIGHTS, l_at, l)] = ch[..] else { return None };
    let base = at + 8;
    let h = aligned(h, base + h_at as u64 + 8)?;
    let t = aligned(t, base + t_at as u64 + 8)?;
    let l = aligned(l, base + l_at as u64 + 8)?;
    if h.len() != 0x20 || le32(h, 0) != 0 || le32(h, 4) != 0 || le32(h, 8) != 4 || h[0x10..0x1C].iter().any(|&b| b != 0) {
        return None;
    }
    let count = le32(h, 0x1C) as usize;
    if t.len() < 0x10 || le32(t, 0) != 0 || le32(t, 0xC) != 0 {
        return None;
    }
    let nodes_n = usize::from(le16(t, 8));
    if usize::from(le16(t, 4)) != count || t.len() != 0x10 + NODE * nodes_n || l.len() != LIGHT * count {
        return None;
    }
    Some(PackRec {
        section: le32(h, 0xC),
        u_tree_0x06: le16(t, 6),
        u_tree_0x0a: le16(t, 0xA),
        nodes: t[0x10..].chunks_exact(NODE).map(parse_node).collect::<Option<_>>()?,
        lights: l.chunks_exact(LIGHT).map(parse_light).collect::<Option<_>>()?,
    })
}

/// The container's body for `p`, whose header is at file offset `at`.
fn encode_pack(p: &PackRec, at: u64, out: &mut Vec<u8>) {
    let mut body = Vec::new();
    let put = |id: u32, data: Vec<u8>, body: &mut Vec<u8>| {
        let pad = fill_at(at + 8 + body.len() as u64 + 8);
        let mut b = vec![FILL; pad];
        b.extend_from_slice(&data);
        chunk_bytes(id, &b, body);
    };
    let mut h = Vec::new();
    rt::put_u32(&mut h, 0);
    rt::put_u32(&mut h, 0);
    rt::put_u32(&mut h, 4);
    rt::put_u32(&mut h, p.section);
    h.extend_from_slice(&[0; 12]);
    rt::put_u32(&mut h, p.lights.len() as u32);
    put(L_HEADER, h, &mut body);
    let mut t = Vec::new();
    rt::put_u32(&mut t, 0);
    rt::put_u16(&mut t, p.lights.len() as u16);
    rt::put_u16(&mut t, p.u_tree_0x06);
    rt::put_u16(&mut t, p.nodes.len() as u16);
    rt::put_u16(&mut t, p.u_tree_0x0a);
    rt::put_u32(&mut t, 0);
    for n in &p.nodes {
        encode_node(n, &mut t);
    }
    put(L_TREE, t, &mut body);
    let mut l = Vec::new();
    for x in &p.lights {
        encode_light(x, &mut l);
    }
    put(L_LIGHTS, l, &mut body);
    chunk_bytes(LIGHT_PACK, &body, out);
}

fn lights_text(packs: &[PackRec]) -> String {
    let mut o = String::new();
    rt::line(&mut o, format_args!("schema = \"ob.lights/1.0\""));
    for p in packs {
        o.push_str("\n[[pack]]\n");
        rt::line(&mut o, format_args!("section = {}", p.section));
        rt::line(&mut o, format_args!("u_tree_0x06 = {}", p.u_tree_0x06));
        rt::line(&mut o, format_args!("u_tree_0x0a = {}", p.u_tree_0x0a));
        for n in &p.nodes {
            o.push_str("\n[[pack.node]]\n");
            rt::line(&mut o, format_args!("centre = {}", rt::vec(&n.centre)));
            rt::line(&mut o, format_args!("half = {}", rt::vec(&n.half)));
            if n.u_0x0c != 0 {
                rt::line(&mut o, format_args!("u_0x0c = {}", n.u_0x0c));
            }
            let list = n.indices.iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
            rt::line(&mut o, format_args!("{} = [{list}]", if n.children { "children" } else { "lights" }));
        }
        for l in &p.lights {
            o.push_str("\n[[pack.light]]\n");
            rt::line(&mut o, format_args!("name = {}", text::toml_string(&l.name)));
            if l.u_0x00 != bin_hash(&l.name) {
                rt::line(&mut o, format_args!("u_0x00 = {}", hash_text(l.u_0x00)));
            }
            rt::line(&mut o, format_args!("kind = {}", l.kind));
            rt::line(&mut o, format_args!("sub = {}", l.sub));
            rt::line(&mut o, format_args!("on = {}", l.on));
            rt::line(&mut o, format_args!("colour = [{}, {}, {}]", l.colour[0], l.colour[1], l.colour[2]));
            rt::line(&mut o, format_args!("position = {}", rt::vec(&l.position)));
            rt::line(&mut o, format_args!("outer_m = {}", f32_text(l.outer)));
            rt::line(&mut o, format_args!("inner_m = {}", f32_text(l.inner)));
            rt::line(&mut o, format_args!("direction = {}", rt::vec(&l.direction)));
            rt::line(&mut o, format_args!("intensity = {}", f32_text(l.intensity)));
            rt::line(&mut o, format_args!("cone = {}", f32_text(l.cone)));
            if l.u_0x06 != 2 {
                rt::line(&mut o, format_args!("u_0x06 = {}", l.u_0x06));
            }
            if l.u_0x08 != 0 {
                rt::line(&mut o, format_args!("u_0x08 = 0x{:08X}", l.u_0x08));
            }
            if l.u_0x0f != 255 {
                rt::line(&mut o, format_args!("u_0x0f = {}", l.u_0x0f));
            }
            if l.u_0x38 != DEFAULT_U_0X38 {
                rt::line(&mut o, format_args!("u_0x38 = 0x{:08X}", l.u_0x38));
            }
            if l.u_0x3c != 0 {
                rt::line(&mut o, format_args!("u_0x3c = {}", l.u_0x3c));
            }
            if l.u_0x5c != 0 {
                rt::line(&mut o, format_args!("u_0x5c = 0x{:08X}", l.u_0x5c));
            }
        }
    }
    o
}

fn u32_key(t: &mut Tab, key: &'static str, default: u32) -> Result<u32, Refusal> {
    Ok(t.int(key, 0, i64::from(u32::MAX), Some(i64::from(default)))? as u32)
}

fn parse_lights_text(src: &str) -> Result<Vec<PackRec>, Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "lights", major: 1, minor: 0 }])?;
    let mut tab = Tab::new(&doc, "lights file");
    tab.str("schema")?;
    let mut out = Vec::new();
    for p in tab.tables("pack", MAX_PACKS)? {
        let mut t = Tab::new(p, "pack");
        let section = u32_key(&mut t, "section", u32::MAX).ok().filter(|_| t.has("section"));
        let section = section.ok_or_else(|| rte(Rule::Conv5, "pack: `section` missing"))?;
        let u6 = t.int("u_tree_0x06", 0, 65535, Some(0))? as u16;
        let ua = t.int("u_tree_0x0a", 0, 65535, Some(0))? as u16;
        let mut nodes = Vec::new();
        for n in t.tables("node", 65535)? {
            let mut nt = Tab::new(n, "node");
            let centre = nt.floats::<3>("centre", None)?;
            let half = nt.floats::<3>("half", None)?;
            let u_0x0c = nt.int("u_0x0c", 0, 65535, Some(0))? as u16;
            let (kids, lits) = (nt.has("children"), nt.has("lights"));
            if kids == lits {
                return Err(rte(Rule::Conv6, "node: exactly one of `children` and `lights`"));
            }
            let key = if kids { "children" } else { "lights" };
            let a = nt.array(key, 10)?.ok_or_else(|| rte(Rule::Conv5, "node: list missing"))?;
            let indices = a
                .iter()
                .map(|v| rt::int_value(v, 0, 65535).map(|x| x as u16).map_err(|m| rte(Rule::Conv6, m).in_field(key)))
                .collect::<Result<Vec<_>, _>>()?;
            if kids && indices.is_empty() {
                return Err(rte(Rule::Conv6, "node: `children` is empty (a leaf lists `lights`)").in_field("children"));
            }
            nt.finish()?;
            nodes.push(NodeRec { centre, u_0x0c, half, children: kids, indices });
        }
        let mut lights = Vec::new();
        for l in t.tables("light", 65535)? {
            let mut lt = Tab::new(l, "light");
            let name = lt.str("name")?.ok_or_else(|| rte(Rule::Conv5, "light: `name` missing"))?.to_string();
            if name.len() >= NAME_LEN || !name.bytes().all(|b| (0x20..0x7F).contains(&b)) {
                return Err(rte(Rule::Conv6, "light: `name` is up to 29 printable ASCII characters").in_field("name"));
            }
            let u_0x00 = read_hash(&mut lt, "u_0x00")?.unwrap_or_else(|| bin_hash(&name));
            let byte = |lt: &mut Tab, k: &'static str, d: Option<i64>| lt.int(k, 0, 255, d).map(|v| v as u8);
            let kind = byte(&mut lt, "kind", None)?;
            let sub = byte(&mut lt, "sub", Some(2))?;
            let on = byte(&mut lt, "on", Some(1))?;
            let colour = lt.ints::<3>("colour", 0, 255, None)?.map(|v| v as u8);
            let position = lt.floats::<3>("position", None)?;
            let outer = lt.f32("outer_m", None)?;
            let inner = lt.f32("inner_m", None)?;
            let direction = lt.floats::<3>("direction", None)?;
            let intensity = lt.f32("intensity", None)?;
            let cone = lt.f32("cone", None)?;
            let u_0x06 = byte(&mut lt, "u_0x06", Some(2))?;
            let u_0x08 = u32_key(&mut lt, "u_0x08", 0)?;
            let u_0x0f = byte(&mut lt, "u_0x0f", Some(255))?;
            let u_0x38 = u32_key(&mut lt, "u_0x38", DEFAULT_U_0X38)?;
            let u_0x3c = lt.int("u_0x3c", 0, 65535, Some(0))? as u16;
            let u_0x5c = u32_key(&mut lt, "u_0x5c", 0)?;
            lt.finish()?;
            lights.push(LightRec {
                u_0x00,
                kind,
                sub,
                u_0x06,
                on,
                u_0x08,
                colour,
                u_0x0f,
                position,
                outer,
                direction,
                intensity,
                inner,
                cone,
                u_0x38,
                u_0x3c,
                name,
                u_0x5c,
            });
        }
        t.finish()?;
        out.push(PackRec { section, u_tree_0x06: u6, u_tree_0x0a: ua, nodes, lights });
    }
    tab.finish()?;
    Ok(out)
}

/// The engine's pack of a record (what [`LightPack::parse`] makes of the container).
fn engine_pack(p: &PackRec) -> LightPack {
    LightPack {
        section: p.section,
        nodes: p
            .nodes
            .iter()
            .map(|n| {
                let used = n.indices.len() as i16;
                LightNode {
                    centre: Vec3::from(n.centre),
                    half: Vec3::from(n.half),
                    count: if n.children { used } else { -used },
                    indices: n.indices.clone(),
                }
            })
            .collect(),
        lights: p
            .lights
            .iter()
            .map(|l| WorldLight {
                kind: l.kind,
                sub: l.sub,
                on: l.on == 1,
                colour: l.colour,
                position: Vec3::from(l.position),
                outer: l.outer,
                direction: Vec3::from(l.direction),
                intensity: l.intensity,
                inner: l.inner,
                cone: l.cone,
            })
            .collect(),
    }
}

// ============================================================================================================
// Flares: the flare packs
// ============================================================================================================

#[derive(Clone, Debug, PartialEq)]
pub struct FlareRec {
    pub name: u32,
    pub position: [f32; 3],
    pub ground: f32,
    pub direction: [f32; 3],
    pub kind: u8,
    pub flags: u8,
    pub u_0x2e: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlarePackRec {
    pub section: u32,
    pub box_min: [f32; 3],
    pub box_max: [f32; 3],
    pub flares: Vec<FlareRec>,
}

const FLARE: usize = 0x30;
const FLARE_HEADER: usize = 0x60;
const DEFAULT_GROUND: u32 = 0x4479_C000;
const LIST_HEAD: u32 = 0x0011_E59C;

fn parse_flare_pack(at: u64, body: &[u8]) -> Option<FlarePackRec> {
    let ch = children(body)?;
    let [(F_HEADER, h_at, h), (F_FLARES, f_at, f)] = ch[..] else { return None };
    let base = at + 8;
    let h = aligned(h, base + h_at as u64 + 8)?;
    let f = aligned(f, base + f_at as u64 + 8)?;
    let zero = |a: usize, b: usize| h[a..b].iter().all(|&x| x == 0);
    if h.len() != FLARE_HEADER
        || (le32(h, 0), le32(h, 4), le32(h, 8)) != (3, 3, 3)
        || !zero(0xC, 0x30)
        || le32(h, 0x3C) != 0
        || le32(h, 0x4C) != 0
        || !zero(0x52, 0x54)
        || (le32(h, 0x58), le32(h, 0x5C)) != (LIST_HEAD, LIST_HEAD)
    {
        return None;
    }
    let count = usize::from(le16(h, 0x50));
    if f.len() != FLARE * count {
        return None;
    }
    let flares = f
        .chunks_exact(FLARE)
        .map(|r| {
            ((le32(r, 0), le32(r, 4), le32(r, 0xC)) == (11, 11, 0x00FF_FFFF)).then(|| FlareRec {
                name: le32(r, 8),
                position: v3(r, 0x10),
                ground: rt::f32_at(r, 0x1C),
                direction: v3(r, 0x20),
                kind: r[0x2C],
                flags: r[0x2D],
                u_0x2e: le16(r, 0x2E),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(FlarePackRec { section: le32(h, 0x54), box_min: v3(h, 0x30), box_max: v3(h, 0x40), flares })
}

fn encode_flare_pack(p: &FlarePackRec, at: u64, out: &mut Vec<u8>) {
    let mut body = Vec::new();
    let put = |id: u32, data: Vec<u8>, body: &mut Vec<u8>| {
        let pad = fill_at(at + 8 + body.len() as u64 + 8);
        let mut b = vec![FILL; pad];
        b.extend_from_slice(&data);
        chunk_bytes(id, &b, body);
    };
    let mut h = Vec::new();
    for _ in 0..3 {
        rt::put_u32(&mut h, 3);
    }
    h.extend_from_slice(&[0; 0x24]);
    put_v3(&mut h, p.box_min);
    rt::put_u32(&mut h, 0);
    put_v3(&mut h, p.box_max);
    rt::put_u32(&mut h, 0);
    rt::put_u16(&mut h, p.flares.len() as u16);
    h.extend_from_slice(&[0, 0]);
    rt::put_u32(&mut h, p.section);
    rt::put_u32(&mut h, LIST_HEAD);
    rt::put_u32(&mut h, LIST_HEAD);
    put(F_HEADER, h, &mut body);
    let mut f = Vec::new();
    for x in &p.flares {
        rt::put_u32(&mut f, 11);
        rt::put_u32(&mut f, 11);
        rt::put_u32(&mut f, x.name);
        rt::put_u32(&mut f, 0x00FF_FFFF);
        put_v3(&mut f, x.position);
        rt::put_f32(&mut f, x.ground);
        put_v3(&mut f, x.direction);
        f.extend_from_slice(&[x.kind, x.flags]);
        rt::put_u16(&mut f, x.u_0x2e);
    }
    put(F_FLARES, f, &mut body);
    chunk_bytes(FLARE_PACK, &body, out);
}

fn flares_text(packs: &[FlarePackRec]) -> String {
    let mut o = String::new();
    rt::line(&mut o, format_args!("schema = \"ob.flares/1.0\""));
    for p in packs {
        o.push_str("\n[[pack]]\n");
        rt::line(&mut o, format_args!("section = {}", p.section));
        rt::line(&mut o, format_args!("box_min = {}", rt::vec(&p.box_min)));
        rt::line(&mut o, format_args!("box_max = {}", rt::vec(&p.box_max)));
        for x in &p.flares {
            o.push_str("\n[[pack.flare]]\n");
            rt::line(&mut o, format_args!("name = {}", rt::name_text(x.name)));
            rt::line(&mut o, format_args!("position = {}", rt::vec(&x.position)));
            rt::line(&mut o, format_args!("direction = {}", rt::vec(&x.direction)));
            rt::line(&mut o, format_args!("kind = {}", x.kind));
            rt::line(&mut o, format_args!("flags = {}", x.flags));
            if x.u_0x2e != 0 {
                rt::line(&mut o, format_args!("u_0x2e = {}", x.u_0x2e));
            }
            if x.ground.to_bits() != DEFAULT_GROUND {
                rt::line(&mut o, format_args!("ground_m = {}", f32_text(x.ground)));
            }
        }
    }
    o
}

fn parse_flares_text(src: &str) -> Result<Vec<FlarePackRec>, Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "flares", major: 1, minor: 0 }])?;
    let mut tab = Tab::new(&doc, "flares file");
    tab.str("schema")?;
    let mut out = Vec::new();
    for p in tab.tables("pack", MAX_PACKS)? {
        let mut t = Tab::new(p, "pack");
        let section = t.int("section", 0, i64::from(u32::MAX), None)? as u32;
        let box_min = t.floats::<3>("box_min", None)?;
        let box_max = t.floats::<3>("box_max", None)?;
        let mut flares = Vec::new();
        for f in t.tables("flare", 65535)? {
            let mut ft = Tab::new(f, "flare");
            let name = read_hash(&mut ft, "name")?.ok_or_else(|| rte(Rule::Conv5, "flare: `name` missing"))?;
            let position = ft.floats::<3>("position", None)?;
            let direction = ft.floats::<3>("direction", None)?;
            let kind = ft.int("kind", 0, 255, None)? as u8;
            let flags = ft.int("flags", 0, 255, None)? as u8;
            let u_0x2e = ft.int("u_0x2e", 0, 65535, Some(0))? as u16;
            let ground = ft.f32("ground_m", Some(f32::from_bits(DEFAULT_GROUND)))?;
            ft.finish()?;
            flares.push(FlareRec { name, position, ground, direction, kind, flags, u_0x2e });
        }
        t.finish()?;
        out.push(FlarePackRec { section, box_min, box_max, flares });
    }
    tab.finish()?;
    Ok(out)
}

fn engine_flare_pack(p: &FlarePackRec) -> FlarePack {
    FlarePack {
        section: p.section,
        min: Vec3::from(p.box_min),
        max: Vec3::from(p.box_max),
        flares: p
            .flares
            .iter()
            .map(|f| Flare { position: Vec3::from(f.position), direction: Vec3::from(f.direction), kind: f.kind, flags: f.flags })
            .collect(),
    }
}

// ============================================================================================================
// The plan of a file, the claim and the encoder
// ============================================================================================================

/// What a file's chunks of one part read as: the item's text and, per container (by file offset), its number.
struct Plan {
    text: Vec<u8>,
    at: Vec<u64>,
}

/// The top-level containers of `id` in `file`: `(header offset, body)`.
fn containers(file: &[u8], id: u32) -> Vec<(u64, &[u8])> {
    let mut v = Vec::new();
    let mut at = 0usize;
    while at + 8 <= file.len() {
        let size = le32(file, at + 4) as usize;
        let Some(body) = file.get(at + 8..at + 8 + size) else { break };
        if le32(file, at) == id {
            v.push((at as u64, body));
        }
        at += 8 + size;
    }
    v
}

/// The plan of `part` for `file`; None when the file holds no chunk of it or any of them is not a field of the text
/// (or does not come back byte for byte).
fn plan(part: Part, file: &[u8]) -> Option<Plan> {
    let cs = containers(file, part.chunk());
    if cs.is_empty() {
        return None;
    }
    let at: Vec<u64> = cs.iter().map(|c| c.0).collect();
    let text = match part {
        Part::Fog => {
            // One container per file: the engine's maps of later containers replace earlier ones by name.
            let [(_, body)] = cs[..] else { return None };
            let maps = parse_fog(body)?;
            let src = fog_text(&maps);
            let back = parse_fog_text(&src).ok()?;
            (back == maps && encode_fog(&back) == body).then_some(src)?
        }
        Part::Lights => {
            let packs: Vec<PackRec> = cs.iter().map(|(a, b)| parse_pack(*a, b)).collect::<Option<_>>()?;
            let src = lights_text(&packs);
            let back = parse_lights_text(&src).ok()?;
            let same = back == packs
                && back.iter().zip(&cs).all(|(p, (a, b))| {
                    let mut o = Vec::new();
                    encode_pack(p, *a, &mut o);
                    o[8..] == **b
                });
            same.then_some(src)?
        }
        Part::Flares => {
            let packs: Vec<FlarePackRec> = cs.iter().map(|(a, b)| parse_flare_pack(*a, b)).collect::<Option<_>>()?;
            let src = flares_text(&packs);
            let back = parse_flares_text(&src).ok()?;
            let same = back == packs
                && back.iter().zip(&cs).all(|(p, (a, b))| {
                    let mut o = Vec::new();
                    encode_flare_pack(p, *a, &mut o);
                    o[8..] == **b
                });
            same.then_some(src)?
        }
    };
    Some(Plan { text: text.into_bytes(), at })
}

/// The region a unit name carries and whether `file` is its file for `part`.
fn region_of_unit(unit: &str) -> Option<&str> {
    unit.strip_prefix("world-").filter(|r| !r.is_empty())
}

pub struct Lighting;
pub static LIGHTING: Lighting = Lighting;

struct Sess {
    region: String,
    plans: HashMap<(String, u32), Option<std::sync::Arc<Plan>>>,
}

impl Session for Sess {
    fn wants(&self, file: &InputFile) -> bool {
        parts_of(file.path).is_some_and(|(r, _)| r == self.region)
    }

    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        let part = Part::of(c.id)?;
        // Top-level chunks only (a repeated id's path ends in `#n`).
        if c.path.contains('/') {
            return None;
        }
        let (region, parts) = parts_of(file.path)?;
        if region != self.region || !parts.contains(&part) {
            return None;
        }
        let key = (file.path.to_string(), c.id);
        let plan = self
            .plans
            .entry(key)
            .or_insert_with(|| plan(part, &file.bytes).map(std::sync::Arc::new))
            .clone()?;
        let k = plan.at.iter().position(|&a| a == c.offset)?;
        let item = part.item(&region);
        let items = if k == 0 {
            vec![Item { path: item.clone(), bytes: plan.text.clone(), stored: true }]
        } else {
            Vec::new()
        };
        Some(Taken {
            claim: Claim::Decode { count: 1, items: vec![item, format!("#{k}")], proof: Proof::Bytes, patches: vec![] },
            items,
        })
    }
}

/// The text of the item and the container number a decoded node names.
fn node_item<'a>(items: &'a dyn ItemSet, node: &Node) -> Result<(std::borrow::Cow<'a, [u8]>, usize), String> {
    let path = node.items.first().ok_or("a decoded node without items")?;
    let k = node
        .items
        .iter()
        .find_map(|s| s.strip_prefix('#'))
        .and_then(|s| s.parse().ok())
        .ok_or("a node without its container number")?;
    Ok((items.get(path).ok_or_else(|| format!("no item {path}"))?, k))
}

fn refused(path: &str, r: Refusal) -> String {
    format!("{path}: {} {}", r.rule.id(), r.message)
}

impl Kind for Lighting {
    fn name(&self) -> &'static str {
        "world-lighting"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        6
    }

    fn version(&self) -> u32 {
        1
    }

    fn scope(&self) -> Scope {
        Scope::new(&["world-*"])
            .files(&["TRACKS/*.BUN"])
            .chunks(Chunks::Ids(&[PARAMETER_MAPS, LIGHT_PACK, FLARE_PACK]))
    }

    fn session<'a>(&'a self, input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        let region = region_of_unit(input.unit).ok_or("not a region unit")?.to_string();
        Ok(Box::new(Sess { region, plans: HashMap::new() }))
    }

    fn encode(
        &self,
        _unit: &str,
        items: &dyn ItemSet,
        _original: &str,
        node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        let id = rt::last_id(&node.path).ok_or("a node without a chunk id")?;
        let part = Part::of(id).ok_or_else(|| format!("chunk 0x{id:08X} is not the lighting kind's"))?;
        let (bytes, k) = node_item(items, node)?;
        let path = &node.items[0];
        let src = std::str::from_utf8(&bytes).map_err(|_| format!("{path}: not UTF-8 text"))?;
        match part {
            Part::Fog => {
                let maps = parse_fog_text(src).map_err(|r| refused(path, r))?;
                chunk_bytes(PARAMETER_MAPS, &encode_fog(&maps), out);
            }
            Part::Lights => {
                static LAST: Last<Vec<PackRec>> = Last::new();
                let packs = LAST.read(src, parse_lights_text).map_err(|r| refused(path, r))?;
                let p = packs.get(k).ok_or_else(|| format!("{path} has no pack {k}"))?;
                encode_pack(p, node.offset, out);
            }
            Part::Flares => {
                static LAST: Last<Vec<FlarePackRec>> = Last::new();
                let packs = LAST.read(src, parse_flares_text).map_err(|r| refused(path, r))?;
                let p = packs.get(k).ok_or_else(|| format!("{path} has no pack {k}"))?;
                encode_flare_pack(p, node.offset, out);
            }
        }
        Ok(())
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in &input.files {
            let Some((_, parts)) = parts_of(f.path) else { continue };
            let Some(region) = region_of_unit(input.unit) else { continue };
            for part in parts {
                let Some(p) = plan(part, &f.bytes) else { continue };
                let cs = containers(&f.bytes, part.chunk());
                m.insert(part.item(region), original_model(part, &cs).into_bytes());
                drop(p);
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for p in items.paths() {
            let Some(name) = p.rsplit('/').next() else { continue };
            let part = match name {
                "fog.toml" => Part::Fog,
                "lights.toml" => Part::Lights,
                "flares.toml" => Part::Flares,
                _ => continue,
            };
            let bytes = items.get(&p).ok_or("item vanished")?;
            let src = std::str::from_utf8(&bytes).map_err(|_| format!("{p}: not UTF-8 text"))?;
            let model = match part {
                Part::Fog => fog_model(&engine_maps(&parse_fog_text(src).map_err(|r| refused(&p, r))?)),
                Part::Lights => {
                    let v: Vec<LightPack> =
                        parse_lights_text(src).map_err(|r| refused(&p, r))?.iter().map(engine_pack).collect();
                    format!("{v:?}")
                }
                Part::Flares => {
                    let v: Vec<FlarePack> =
                        parse_flares_text(src).map_err(|r| refused(&p, r))?.iter().map(engine_flare_pack).collect();
                    format!("{v:?}")
                }
            };
            m.insert(p, model.into_bytes());
        }
        Ok(Box::new(BytesModel(m)))
    }
}

/// The model of the original's chunks: what the engine's parsers make of them.
fn original_model(part: Part, cs: &[(u64, &[u8])]) -> String {
    match part {
        Part::Fog => {
            let mut file = Vec::new();
            for (_, b) in cs {
                chunk_bytes(PARAMETER_MAPS, b, &mut file);
            }
            fog_model(&parse_parameter_maps(&file).unwrap_or_default())
        }
        Part::Lights => {
            let v: Vec<LightPack> = cs.iter().map(|(a, b)| LightPack::parse(Chunk { id: LIGHT_PACK, body: b, offset: *a as usize + 8 })).collect();
            format!("{v:?}")
        }
        Part::Flares => {
            let v: Vec<FlarePack> =
                cs.iter().filter_map(|(a, b)| FlarePack::parse(Chunk { id: FLARE_PACK, body: b, offset: *a as usize + 8 })).collect();
            format!("{v:?}")
        }
    }
}

// ============================================================================================================
// The game's reader
// ============================================================================================================

/// The text of the part's item of game file `path` from the mounted base set; None without one.
fn open_text(path: &std::path::Path, rest: &str) -> Option<String> {
    let found = ob_core::game_fs::items_of(path, FOLDER);
    let (_, m) = found.iter().find(|(r, _)| r == rest)?;
    std::str::from_utf8(m).ok().map(str::to_string)
}

fn warn(path: &std::path::Path, what: &str, r: &Refusal) {
    log::warn!("{}: the open {what} file is not used ({} {}); the original file is read", path.display(), r.rule.id(), r.message);
}

/// The parameter maps of track file `track` (`TRACKS/<R>.BUN`; `bytes`: the file as the game read it), by name hash:
/// from the open fog file when the mounted base set holds it, else parsed from the original's bytes.
pub fn parameter_maps(track: &std::path::Path, bytes: &[u8]) -> Result<HashMap<u32, ParameterMap>, String> {
    if let Some(src) = open_text(track, FOG_REST) {
        match parse_fog_text(&src) {
            Ok(m) => return Ok(engine_maps(&m)),
            Err(r) => warn(track, "fog", &r),
        }
    }
    parse_parameter_maps(bytes).map_err(|e| e.to_string())
}

/// The light and flare packs of a stream file as the game reads them: the open items by the body offset (`Chunk::offset`) of the
/// container they replace, or nothing (the original's chunks are parsed).
#[derive(Default)]
pub struct OpenPacks {
    lights: HashMap<usize, LightPack>,
    flares: HashMap<usize, FlarePack>,
}

impl OpenPacks {
    /// The open items of `stream_path` (`bytes`: the file as the game read it); empty when the set holds none or the
    /// item does not match the file's containers.
    pub fn of(stream_path: &std::path::Path, bytes: &[u8]) -> OpenPacks {
        let mut o = OpenPacks::default();
        let offsets = |id: u32| containers(bytes, id).into_iter().map(|c| c.0 as usize + 8).collect::<Vec<_>>();
        if let Some(src) = open_text(stream_path, LIGHTS_REST) {
            match parse_lights_text(&src) {
                Ok(p) if p.len() == offsets(LIGHT_PACK).len() => {
                    o.lights = offsets(LIGHT_PACK).into_iter().zip(p.iter().map(engine_pack)).collect();
                }
                Ok(_) => log::warn!("{}: the open lights file does not match the file's light packs; the original is read", stream_path.display()),
                Err(r) => warn(stream_path, "lights", &r),
            }
        }
        if let Some(src) = open_text(stream_path, FLARES_REST) {
            match parse_flares_text(&src) {
                Ok(p) if p.len() == offsets(FLARE_PACK).len() => {
                    o.flares = offsets(FLARE_PACK).into_iter().zip(p.iter().map(engine_flare_pack)).collect();
                }
                Ok(_) => log::warn!("{}: the open flares file does not match the file's flare packs; the original is read", stream_path.display()),
                Err(r) => warn(stream_path, "flares", &r),
            }
        }
        o
    }

    /// The light pack of `container` (a `0x80135000` chunk of the stream file).
    pub fn light(&self, container: Chunk) -> LightPack {
        match self.lights.get(&container.offset) {
            Some(p) => p.clone(),
            None => LightPack::parse(container),
        }
    }

    /// The flare pack of `container` (a `0x80135100` chunk); None for a pack the loader drops.
    pub fn flare(&self, container: Chunk) -> Option<FlarePack> {
        match self.flares.get(&container.offset) {
            Some(p) => Some(p.clone()),
            None => FlarePack::parse(container),
        }
    }
}

#[cfg(test)]
mod tests;
