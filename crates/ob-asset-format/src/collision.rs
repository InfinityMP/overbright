//! Collision in open files (docs/modding/asset-format/collision.md): kind `collision`.
//!
//! * a stream section's collision pack (`0x80034130` in `STREAM<R>.BUN`) as `world/<R>/collision/<n>.toml` and
//!   `<n>.bin` (`ob.collision/1.0`: the header in the TOML file, the faces, references and cells as arrays);
//! * the barrier groups (`0x3412F`) and the knock-over props' volumes (`0x80034020`) of `<R>.BUN` as
//!   `world/<R>/collision/shared.toml` (`ob.collision-shared/1.0`).
//!
//! Every byte is a field or a checked constant, so the encoders rebuild the chunks exactly (`bytes` proof). A chunk
//! that breaks a constant or an invariant is not claimed and stays whole in the residual; an open file that breaks
//! one is refused with the rule's id (`COL.1` .. `COL.9`, `CONV.11`).
//!
//! The volumes' chunks keep the original's alignment filler (`0x11` up to the next 16-byte file offset), so their
//! encoder needs the offset the chunk is written at: the length of the bytes written so far.

use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::roads::{Array, Want, pack, read_arrays};
use crate::roads_text::{self as rt, BytesModel, Tab};
use crate::text;
use crate::{Refusal, Rule};
use ob_formats::formats::bundle;
use ob_formats::formats::collision as engine;
use std::collections::{BTreeMap, HashMap, HashSet};

pub const PACK: u32 = 0x8003_4130;
pub const GROUPS: u32 = 0x0003_412F;
pub const VOLUMES: u32 = 0x8003_4020;
const HEADER: u32 = 0x0003_4131;
const FACES: u32 = 0x0003_4134;
const REFS: u32 = 0x0003_4136;
const CELLS: u32 = 0x0003_4137;
const V_HEADER: u32 = 0x0003_9200;
const V_VERTICES: u32 = 0x0003_9201;
const V_LINKS: u32 = 0x0003_9202;

pub const SCHEMA: &str = "ob.collision/1.";
pub const SHARED_SCHEMA: &str = "ob.collision-shared/1.";

const FACE: usize = 32;
const REF: usize = 4;
const CELL: usize = 4;
const GROUP: usize = 32;
const V_HEADER_LEN: usize = 88;
const VERTEX: usize = 48;
/// A pack's header body.
const HEADER_LEN: usize = 48;
const MAX_FACES: usize = 65_536;
const MAX_REFS: usize = 65_536;
const MAX_CELLS: usize = 1 << 20;
const MAX_GROUPS: usize = 256;
const MAX_VOLUMES: usize = 4096;
const MAX_VERTICES: usize = 4096;
const MAX_LINKS: usize = 65_536;

fn err(rule: Rule, msg: impl Into<String>) -> Refusal {
    Refusal::new(rule, msg)
}

// ---- the pack -------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    pub section: u16,
    pub width: u16,
    pub height: u16,
    pub origin: [f32; 2],
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    /// `0x34134`: 32-byte records (layout `collision_face`).
    pub faces: Vec<u8>,
    /// `0x34136`: 4-byte records, face and sub-cell mask (`collision_ref`).
    pub refs: Vec<u8>,
    /// `0x34137`: 4-byte records, first reference and count (`collision_cell`).
    pub cells: Vec<u8>,
}

fn u16_at(b: &[u8], at: usize) -> usize {
    usize::from(rt::u16_at(b, at))
}

impl Pack {
    fn face_count(&self) -> usize {
        self.faces.len() / FACE
    }

    /// The pack chunk's body: the four children back to back (as `CollisionPack::write` of the engine crate).
    pub fn encode(&self) -> Vec<u8> {
        let mut h = Vec::with_capacity(HEADER_LEN);
        rt::put_u16(&mut h, self.section);
        rt::put_u16(&mut h, 0);
        rt::put_u16(&mut h, self.width);
        rt::put_u16(&mut h, self.height);
        for v in self.origin {
            rt::put_f32(&mut h, v);
        }
        for v in self.bounds_min {
            rt::put_f32(&mut h, v);
        }
        rt::put_u32(&mut h, 0);
        for v in self.bounds_max {
            rt::put_f32(&mut h, v);
        }
        rt::put_u32(&mut h, 0);
        let mut o = Vec::with_capacity(h.len() + self.faces.len() + self.refs.len() + self.cells.len() + 32);
        for (id, data) in [(HEADER, &h), (FACES, &self.faces), (REFS, &self.refs), (CELLS, &self.cells)] {
            o.extend_from_slice(&id.to_le_bytes());
            o.extend_from_slice(&(data.len() as u32).to_le_bytes());
            o.extend_from_slice(data);
        }
        o
    }

    /// The pack chunk's body read back (`CONV.11` for a pad that is not zero, `COL.2` for a layout that is not the
    /// four children in order, once each).
    pub fn parse(body: &[u8]) -> Result<Pack, Refusal> {
        let mut at = 0;
        let mut kids: Vec<&[u8]> = Vec::new();
        for want in [HEADER, FACES, REFS, CELLS] {
            if at + 8 > body.len() || rt::u32_at(body, at) != want {
                return Err(err(Rule::Col2, format!("the pack's child {want:#x} is not where it belongs")));
            }
            let size = rt::u32_at(body, at + 4) as usize;
            let b = body
                .get(at + 8..at + 8 + size)
                .ok_or_else(|| err(Rule::Col2, format!("the pack's child {want:#x} runs past the chunk")))?;
            kids.push(b);
            at += 8 + size;
        }
        if at != body.len() {
            return Err(err(Rule::Col2, "bytes after the pack's four children"));
        }
        let h = kids[0];
        if h.len() != HEADER_LEN {
            return Err(err(Rule::Col2, "the pack's header is not 48 bytes"));
        }
        if rt::u16_at(h, 2) != 0 || rt::u32_at(h, 0x1C) != 0 || rt::u32_at(h, 0x2C) != 0 {
            return Err(err(Rule::Conv11, "a pad of the pack's header is not zero"));
        }
        for (b, n) in [(kids[1], FACE), (kids[2], REF), (kids[3], CELL)] {
            if b.len() % n != 0 {
                return Err(err(Rule::Col2, "an array's size is not a whole number of records"));
            }
        }
        Ok(Pack {
            section: rt::u16_at(h, 0),
            width: rt::u16_at(h, 4),
            height: rt::u16_at(h, 6),
            origin: [rt::f32_at(h, 8), rt::f32_at(h, 12)],
            bounds_min: [rt::f32_at(h, 16), rt::f32_at(h, 20), rt::f32_at(h, 24)],
            bounds_max: [rt::f32_at(h, 32), rt::f32_at(h, 36), rt::f32_at(h, 40)],
            faces: kids[1].to_vec(),
            refs: kids[2].to_vec(),
            cells: kids[3].to_vec(),
        })
    }

    /// The invariants a reader checks (collision.md §3.1). `groups`: the number of barrier groups when known.
    pub fn check(&self, groups: Option<usize>) -> Result<(), Refusal> {
        let (faces, refs) = (self.face_count(), self.refs.len() / REF);
        if self.cells.len() / CELL != usize::from(self.width) * usize::from(self.height) {
            return Err(err(Rule::Col2, "`cells` does not have width x height entries"));
        }
        for (i, f) in self.faces.chunks_exact(FACE).enumerate() {
            if rt::u16_at(f, 6) != 0xFFFF {
                return Err(err(Rule::Col5, format!("face {i}: `cache_slot` is not 0xFFFF")));
            }
            if let Some(n) = groups
                && usize::from(f[0]) >= n.max(1)
            {
                return Err(err(Rule::Col6, format!("face {i}: group {} has no barrier group", f[0])));
            }
        }
        for (i, r) in self.refs.chunks_exact(REF).enumerate() {
            if u16_at(r, 0) >= faces {
                return Err(err(Rule::Col3, format!("reference {i} names face {}, of {faces}", u16_at(r, 0))));
            }
        }
        for (c, cell) in self.cells.chunks_exact(CELL).enumerate() {
            let (first, count) = (u16_at(cell, 0), u16_at(cell, 2));
            if first + count > refs {
                return Err(err(Rule::Col3, format!("cell {c}: references {first}..{} of {refs}", first + count)));
            }
            let mut walled = false;
            for r in self.refs.chunks_exact(REF).skip(first).take(count) {
                let flags = self.faces[u16_at(r, 0) * FACE + 3];
                let solid = flags & 0x0A != 0;
                if !solid && walled {
                    return Err(err(Rule::Col4, format!("cell {c} lists a floor after a wall or a 0x08 face")));
                }
                walled |= solid;
            }
        }
        Ok(())
    }
}

/// `world/<R>/collision/<n>`.
fn pack_base(region: &str, section: u16) -> String {
    format!("world/{region}/collision/{section}")
}

/// The `<n>.toml` and `<n>.bin` items of a pack.
pub fn pack_items(region: &str, p: &Pack) -> Vec<Item> {
    let base = pack_base(region, p.section);
    let file = format!("{}.bin", p.section);
    let (bin, lines) = pack(
        &file,
        &[
            Array { key: "faces", layout: "collision_face", elem: FACE, bytes: &p.faces },
            Array { key: "refs", layout: "collision_ref", elem: REF, bytes: &p.refs },
            Array { key: "cells", layout: "collision_cell", elem: CELL, bytes: &p.cells },
        ],
    );
    let mut o = String::new();
    rt::line(&mut o, format_args!("schema = \"{SCHEMA}0\""));
    rt::line(&mut o, format_args!("section = {}", p.section));
    rt::line(&mut o, format_args!("width = {}", p.width));
    rt::line(&mut o, format_args!("height = {}", p.height));
    rt::line(&mut o, format_args!("origin = {}", rt::vec(&p.origin)));
    rt::line(&mut o, format_args!("bounds_min = {}", rt::vec(&p.bounds_min)));
    rt::line(&mut o, format_args!("bounds_max = {}", rt::vec(&p.bounds_max)));
    o.push_str(&lines);
    vec![
        Item { path: format!("{base}.toml"), bytes: o.into_bytes(), stored: true },
        Item { path: format!("{base}.bin"), bytes: bin, stored: true },
    ]
}

/// A pack read from its items (`toml_path` is `world/<R>/collision/<n>.toml`). Refuses what the rules of
/// collision.md §8 say; `groups`: the region's number of barrier groups when its shared file is there.
pub fn read_pack(items: &dyn ItemSet, toml_path: &str, groups: Option<usize>) -> Result<Pack, Refusal> {
    read_pack_in(items, toml_path, groups).map_err(|r| r.at_path(toml_path))
}

fn read_pack_in(items: &dyn ItemSet, toml_path: &str, groups: Option<usize>) -> Result<Pack, Refusal> {
    let bytes = items.get(toml_path).ok_or_else(|| err(Rule::Conv5, "the pack's file is missing"))?;
    let src = std::str::from_utf8(&bytes).map_err(|_| err(Rule::Conv2, "not UTF-8 text"))?;
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "collision", major: 1, minor: 0 }])?;
    let name = toml_path.rsplit('/').next().unwrap_or("").trim_end_matches(".toml");
    let mut t = Tab::new(&doc, "collision pack");
    t.str("schema")?;
    let section = t.int("section", 0, 65535, None)?;
    if name.parse::<i64>().ok() != Some(section) {
        return Err(err(Rule::Col1, format!("`section = {section}` in the file {name}.toml")));
    }
    let width = t.int("width", 0, 65535, None)? as u16;
    let height = t.int("height", 0, 65535, None)? as u16;
    let origin = t.floats::<2>("origin", None)?;
    let bounds_min = t.floats::<3>("bounds_min", None)?;
    let bounds_max = t.floats::<3>("bounds_max", None)?;
    for k in ["faces", "refs", "cells"] {
        t.table(k)?;
    }
    t.finish()?;
    let want: [Want; 3] = [
        ("faces", "collision_face", FACE, MAX_FACES, true),
        ("refs", "collision_ref", REF, MAX_REFS, true),
        ("cells", "collision_cell", CELL, MAX_CELLS, true),
    ];
    let (bin, d) = read_arrays(&doc, toml_path, items, &want)?;
    let slice = |i: usize| d[i].as_ref().map(|s| bin[s.offset..s.offset + s.len].to_vec()).unwrap_or_default();
    let pack = Pack {
        section: section as u16,
        width,
        height,
        origin,
        bounds_min,
        bounds_max,
        faces: slice(0),
        refs: slice(1),
        cells: slice(2),
    };
    pack.check(groups)?;
    Ok(pack)
}

// ---- the barrier groups -----------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub hash: u32,
    pub u_0x04: u32,
    pub on: u8,
    pub name: String,
}

/// The `0x3412F` body (`CONV.11` when a name is not NUL-terminated zero-filled text, `COL.8` for a limit or a
/// repeated name).
pub fn parse_groups(body: &[u8]) -> Result<Vec<Group>, Refusal> {
    if body.is_empty() || body.len() % GROUP != 0 {
        return Err(err(Rule::Col8, "the barrier groups' chunk is empty or not whole 32-byte entries"));
    }
    let list: Vec<Group> = body
        .chunks_exact(GROUP)
        .map(|r| {
            let field = &r[9..32];
            let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
            if end == field.len()
                || field[end..].iter().any(|&b| b != 0)
                || !field[..end].iter().all(|b| (0x20..0x7F).contains(b))
            {
                return Err(err(Rule::Conv11, "a group's name is not NUL-terminated, zero-filled text"));
            }
            Ok(Group {
                hash: rt::u32_at(r, 0),
                u_0x04: rt::u32_at(r, 4),
                on: r[8],
                name: String::from_utf8_lossy(&field[..end]).into_owned(),
            })
        })
        .collect::<Result<_, _>>()?;
    check_groups(&list)?;
    Ok(list)
}

fn check_groups(list: &[Group]) -> Result<(), Refusal> {
    if list.len() > MAX_GROUPS {
        return Err(err(Rule::Col8, format!("{} barrier groups, at most {MAX_GROUPS}", list.len())));
    }
    let mut seen = HashSet::new();
    for g in list {
        if g.name.len() > 22 {
            return Err(err(Rule::Conv12, format!("the group name {:?} is over 22 characters", g.name)));
        }
        if !seen.insert(&g.name) {
            return Err(err(Rule::Col8, format!("two barrier groups are named {:?}", g.name)));
        }
    }
    Ok(())
}

pub fn encode_groups(list: &[Group]) -> Vec<u8> {
    let mut o = Vec::with_capacity(list.len() * GROUP);
    for g in list {
        rt::put_u32(&mut o, g.hash);
        rt::put_u32(&mut o, g.u_0x04);
        o.push(g.on);
        let mut name = [0u8; 23];
        name[..g.name.len()].copy_from_slice(g.name.as_bytes());
        o.extend_from_slice(&name);
    }
    o
}

// ---- the prop volumes -------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    /// Record +0x08, +0x0A, +0x0C: the link count, the first link and the index the vertex reports (as stored).
    pub count: i16,
    pub first: i16,
    pub support: i16,
    /// Record +0x00..+0x08, +0x0E..+0x10 and +0x1C..+0x30: no reader uses them ([`DEFAULT_OTHER`] in the
    /// original).
    pub other: [u8; 30],
}

/// What a record's unread bytes are in the reference install's volumes (`03 00 00 00 03 00 00 00`, then 2 and 20
/// zero bytes).
const DEFAULT_OTHER: [u8; 30] = {
    let mut o = [0u8; 30];
    o[0] = 3;
    o[4] = 3;
    o
};

#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    pub name: String,
    pub hash: u32,
    /// Header +0x00, +0x04, +0x08, +0x0C, +0x10.
    pub words: [u32; 5],
    /// Header +0x14: the vertex count the header states (the records may be more or fewer).
    pub vertex_count: u32,
    /// Header +0x3C..+0x58.
    pub tail: [u8; 28],
    pub vertices: Vec<Vertex>,
    pub links: Vec<i16>,
}

fn i16_at(b: &[u8], at: usize) -> i16 {
    rt::u16_at(b, at) as i16
}

/// The alignment filler a chunk body needs at body offset `at` (file offset): up to the next multiple of 16.
fn fill_at(at: usize) -> usize {
    (16 - at % 16) % 16
}

/// The children of a volumes chunk, from the body at file offset `body_at`. `COL.9` for a layout that is not
/// header, vertices and links, once per volume, with exactly the filler the engine's files have.
pub fn parse_volumes(body: &[u8], body_at: usize) -> Result<Vec<Volume>, Refusal> {
    let bad = |m: &str| err(Rule::Col9, m.to_string());
    let mut at = 0;
    let mut out: Vec<Volume> = Vec::new();
    while at < body.len() {
        let mut part = |want: u32| -> Result<&[u8], Refusal> {
            if at + 8 > body.len() || rt::u32_at(body, at) != want {
                return Err(bad("a volume's chunk is not where it belongs"));
            }
            let size = rt::u32_at(body, at + 4) as usize;
            let b = body.get(at + 8..at + 8 + size).ok_or_else(|| bad("a volume's chunk runs past its container"))?;
            let fill = fill_at(body_at + at + 8);
            if b.len() < fill || b[..fill].iter().any(|&x| x != 0x11) {
                return Err(bad("a volume's chunk does not start with the alignment filler"));
            }
            at += 8 + size;
            Ok(&b[fill..])
        };
        let h = part(V_HEADER)?;
        let v = part(V_VERTICES)?;
        let l = part(V_LINKS)?;
        if h.len() != V_HEADER_LEN || v.len() % VERTEX != 0 || l.len() % 2 != 0 {
            return Err(bad("a volume's chunk has a size no record layout gives"));
        }
        let name_field = &h[28..60];
        let end = name_field.iter().position(|&b| b == 0).unwrap_or(32);
        if end == 32
            || name_field[end..].iter().any(|&b| b != 0)
            || !name_field[..end].iter().all(|b| (0x20..0x7F).contains(b))
        {
            return Err(err(Rule::Conv11, "a volume's name is not NUL-terminated, zero-filled text"));
        }
        out.push(Volume {
            name: String::from_utf8_lossy(&name_field[..end]).into_owned(),
            hash: rt::u32_at(h, 24),
            words: [rt::u32_at(h, 0), rt::u32_at(h, 4), rt::u32_at(h, 8), rt::u32_at(h, 12), rt::u32_at(h, 16)],
            vertex_count: rt::u32_at(h, 20),
            tail: h[60..88].try_into().expect("28 bytes"),
            vertices: v
                .chunks_exact(VERTEX)
                .map(|r| {
                    let mut other = [0u8; 30];
                    other[..8].copy_from_slice(&r[..8]);
                    other[8..10].copy_from_slice(&r[0xE..0x10]);
                    other[10..].copy_from_slice(&r[0x1C..0x30]);
                    Vertex {
                        position: [rt::f32_at(r, 16), rt::f32_at(r, 20), rt::f32_at(r, 24)],
                        count: i16_at(r, 8),
                        first: i16_at(r, 0xA),
                        support: i16_at(r, 0xC),
                        other,
                    }
                })
                .collect(),
            links: l.chunks_exact(2).map(|p| i16::from_le_bytes([p[0], p[1]])).collect(),
        });
    }
    Ok(out)
}

/// The whole volumes chunk (header and body) written at file offset `at`.
pub fn encode_volumes(list: &[Volume], at: usize) -> Vec<u8> {
    let mut o = Vec::new();
    o.extend_from_slice(&VOLUMES.to_le_bytes());
    o.extend_from_slice(&[0; 4]);
    let body_at = at + 8;
    let child = |o: &mut Vec<u8>, id: u32, payload: &[u8]| {
        let fill = fill_at(body_at + (o.len() - 8) + 8);
        o.extend_from_slice(&id.to_le_bytes());
        o.extend_from_slice(&((fill + payload.len()) as u32).to_le_bytes());
        o.extend(std::iter::repeat_n(0x11u8, fill));
        o.extend_from_slice(payload);
    };
    for v in list {
        let mut h = Vec::with_capacity(V_HEADER_LEN);
        for w in &v.words {
            rt::put_u32(&mut h, *w);
        }
        rt::put_u32(&mut h, v.vertex_count);
        rt::put_u32(&mut h, v.hash);
        let mut name = [0u8; 32];
        name[..v.name.len()].copy_from_slice(v.name.as_bytes());
        h.extend_from_slice(&name);
        h.extend_from_slice(&v.tail);
        child(&mut o, V_HEADER, &h);
        let mut vs = Vec::with_capacity(v.vertices.len() * VERTEX);
        for x in &v.vertices {
            vs.extend_from_slice(&x.other[..8]);
            rt::put_u16(&mut vs, x.count as u16);
            rt::put_u16(&mut vs, x.first as u16);
            rt::put_u16(&mut vs, x.support as u16);
            vs.extend_from_slice(&x.other[8..10]);
            for p in x.position {
                rt::put_f32(&mut vs, p);
            }
            vs.extend_from_slice(&x.other[10..]);
        }
        child(&mut o, V_VERTICES, &vs);
        let ls: Vec<u8> = v.links.iter().flat_map(|l| l.to_le_bytes()).collect();
        child(&mut o, V_LINKS, &ls);
    }
    let size = (o.len() - 8) as u32;
    o[4..8].copy_from_slice(&size.to_le_bytes());
    o
}

fn check_volumes(list: &[Volume]) -> Result<(), Refusal> {
    if list.len() > MAX_VOLUMES {
        return Err(err(Rule::Conv12, format!("{} volumes, at most {MAX_VOLUMES}", list.len())));
    }
    let mut seen = HashSet::new();
    for v in list {
        if v.name.len() > 31 {
            return Err(err(Rule::Conv12, format!("the volume name {:?} is over 31 characters", v.name)));
        }
        if !seen.insert((&v.name, v.hash)) {
            return Err(err(Rule::Col9, format!("two volumes are named {:?}", v.name)));
        }
        let n = v.vertices.len();
        if v.links.iter().any(|&l| l >= 0 && l as usize >= n) {
            return Err(err(Rule::Col9, format!("{}: a link names a vertex that is not there", v.name)));
        }
        for (i, x) in v.vertices.iter().enumerate() {
            // Negative values read as 0 (parse_collision_volumes).
            let (first, count) = (x.first.max(0) as usize, x.count.max(0) as usize);
            if first + count > v.links.len() {
                return Err(err(Rule::Col9, format!("{}: vertex {i}'s links run outside `links`", v.name)));
            }
            if v.links[first..first + count].iter().any(|&l| l >= 0 && l as usize >= n) {
                return Err(err(Rule::Col9, format!("{}: vertex {i} links a vertex that is not there", v.name)));
            }
            if x.support >= 0 && x.support as usize >= n {
                return Err(err(Rule::Col9, format!("{}: vertex {i} reports a support that is not there", v.name)));
            }
        }
    }
    Ok(())
}

// ---- shared.toml ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shared {
    pub groups: Vec<Group>,
    pub volumes: Vec<Volume>,
}

fn hash_text(h: u32) -> String {
    format!("\"0x{h:08X}\"")
}

fn hex(b: &[u8]) -> String {
    format!("hex:{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
}

fn ints(v: impl Iterator<Item = i64>) -> String {
    format!("[{}]", v.map(|x| x.to_string()).collect::<Vec<_>>().join(", "))
}

pub fn shared_text(s: &Shared) -> String {
    let mut o = String::new();
    rt::line(&mut o, format_args!("schema = \"{SHARED_SCHEMA}0\""));
    for g in &s.groups {
        o.push_str("\n[[barrier_group]]\n");
        rt::line(&mut o, format_args!("hash = {}", hash_text(g.hash)));
        rt::line(&mut o, format_args!("name = {}", text::toml_string(&g.name)));
        if g.u_0x04 != 0 {
            rt::line(&mut o, format_args!("u_0x04 = {}", g.u_0x04));
        }
        rt::line(&mut o, format_args!("on = {}", g.on));
    }
    for v in &s.volumes {
        o.push_str("\n[[volume]]\n");
        rt::line(&mut o, format_args!("name = {}", text::toml_string(&v.name)));
        rt::line(&mut o, format_args!("hash = {}", hash_text(v.hash)));
        rt::line(&mut o, format_args!("header_words = {}", ints(v.words.iter().map(|w| i64::from(*w)))));
        if v.vertex_count as usize != v.vertices.len() {
            rt::line(&mut o, format_args!("vertex_count = {}", v.vertex_count));
        }
        if v.tail != [0; 28] {
            rt::line(&mut o, format_args!("header_tail = \"{}\"", hex(&v.tail)));
        }
        let verts: Vec<String> = v.vertices.iter().map(|x| rt::vec(&x.position)).collect();
        rt::line(&mut o, format_args!("vertices = [{}]", verts.join(", ")));
        rt::line(&mut o, format_args!("support = {}", ints(v.vertices.iter().map(|x| i64::from(x.support)))));
        rt::line(&mut o, format_args!("first = {}", ints(v.vertices.iter().map(|x| i64::from(x.first)))));
        rt::line(&mut o, format_args!("count = {}", ints(v.vertices.iter().map(|x| i64::from(x.count)))));
        if v.vertices.iter().any(|x| x.other != DEFAULT_OTHER) {
            let all: Vec<String> = v.vertices.iter().map(|x| format!("\"{}\"", hex(&x.other))).collect();
            rt::line(&mut o, format_args!("vertex_other = [{}]", all.join(", ")));
        }
        rt::line(&mut o, format_args!("links = {}", ints(v.links.iter().map(|l| i64::from(*l)))));
    }
    o
}

fn hash_of(t: &mut Tab, key: &'static str) -> Result<u32, Refusal> {
    let s = t.str(key)?.ok_or_else(|| err(Rule::Conv5, format!("`{key}` missing")))?;
    s.strip_prefix("0x")
        .filter(|h| h.len() == 8 && h.bytes().all(|c| matches!(c, b'0'..=b'9' | b'A'..=b'F')))
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .ok_or_else(|| err(Rule::Conv6, format!("`{key}`: `0x` and 8 upper-case hex digits were expected")))
}

fn int_list(t: &mut Tab<'_>, key: &'static str, lo: i64, hi: i64, max: usize) -> Result<Vec<i64>, Refusal> {
    t.array(key, max)?
        .ok_or_else(|| err(Rule::Conv5, format!("`{key}` missing")))?
        .iter()
        .map(|v| rt::int_value(v, lo, hi).map_err(|m| err(Rule::Conv6, format!("`{key}`: {m}"))))
        .collect()
}

pub fn parse_shared(src: &str) -> Result<Shared, Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "collision-shared", major: 1, minor: 0 }])?;
    let mut t = Tab::new(&doc, "collision shared file");
    t.str("schema")?;
    let mut s = Shared::default();
    for g in t.tables("barrier_group", MAX_GROUPS + 1)? {
        let mut g = Tab::new(g, "barrier group");
        let hash = hash_of(&mut g, "hash")?;
        let name = g.str("name")?.ok_or_else(|| err(Rule::Conv5, "barrier group: `name` missing"))?.to_string();
        let u_0x04 = g.int("u_0x04", 0, i64::from(u32::MAX), Some(0))? as u32;
        let on = g.int("on", 0, 255, None)? as u8;
        g.finish()?;
        s.groups.push(Group { hash, u_0x04, on, name });
    }
    check_groups(&s.groups)?;
    for v in t.tables("volume", MAX_VOLUMES + 1)? {
        let mut v = Tab::new(v, "volume");
        let name = v.str("name")?.ok_or_else(|| err(Rule::Conv5, "volume: `name` missing"))?.to_string();
        let hash = hash_of(&mut v, "hash")?;
        let w = v.ints::<5>("header_words", 0, i64::from(u32::MAX), None)?;
        let tail = match v.hex("header_tail", 28)? {
            Some(b) => b.try_into().expect("28 bytes"),
            None => [0; 28],
        };
        let positions: Vec<[f32; 3]> = v
            .array("vertices", MAX_VERTICES)?
            .ok_or_else(|| err(Rule::Conv5, "volume: `vertices` missing"))?
            .iter()
            .map(rt::floats_value::<3>)
            .collect::<Result<_, _>>()?;
        let n = positions.len();
        let lists = [
            int_list(&mut v, "support", -32768, 32767, MAX_VERTICES)?,
            int_list(&mut v, "first", -32768, 32767, MAX_VERTICES)?,
            int_list(&mut v, "count", -32768, 32767, MAX_VERTICES)?,
        ];
        if lists.iter().any(|l| l.len() != n) {
            return Err(err(
                Rule::Col9,
                format!("{name}: `support`, `first` or `count` differs in length from `vertices`"),
            ));
        }
        let vertex_count = v.int("vertex_count", 0, i64::from(u32::MAX), Some(n as i64))? as u32;
        let others: Option<Vec<[u8; 30]>> = match v.array("vertex_other", MAX_VERTICES)? {
            None => None,
            Some(a) if a.len() == n => Some(
                a.iter()
                    .map(|x| {
                        x.as_str()
                            .and_then(crate::cars::unhex)
                            .and_then(|b| <[u8; 30]>::try_from(b).ok())
                            .ok_or_else(|| err(Rule::Conv6, "`vertex_other`: `hex:` text of 30 bytes was expected"))
                    })
                    .collect::<Result<_, _>>()?,
            ),
            Some(_) => {
                return Err(err(Rule::Col9, format!("{name}: `vertex_other` differs in length from `vertices`")));
            }
        };
        let links: Vec<i16> =
            int_list(&mut v, "links", -32768, 32767, MAX_LINKS)?.into_iter().map(|l| l as i16).collect();
        v.finish()?;
        let vertices = positions
            .iter()
            .enumerate()
            .map(|(i, p)| Vertex {
                position: *p,
                support: lists[0][i] as i16,
                first: lists[1][i] as i16,
                count: lists[2][i] as i16,
                other: others.as_ref().map_or(DEFAULT_OTHER, |o| o[i]),
            })
            .collect();
        s.volumes.push(Volume {
            name,
            hash,
            words: [w[0] as u32, w[1] as u32, w[2] as u32, w[3] as u32, w[4] as u32],
            vertex_count,
            tail,
            vertices,
            links,
        });
    }
    t.finish()?;
    check_volumes(&s.volumes)?;
    Ok(s)
}

pub fn shared_path(region: &str) -> String {
    format!("world/{region}/collision/shared.toml")
}

/// The shared file of `region` read from the items, when it is there.
pub fn read_shared(items: &dyn ItemSet, region: &str) -> Result<Option<Shared>, Refusal> {
    let path = shared_path(region);
    let Some(bytes) = items.get(&path) else { return Ok(None) };
    let src = std::str::from_utf8(&bytes).map_err(|_| err(Rule::Conv2, "not UTF-8 text").at_path(&path))?;
    parse_shared(src).map(Some).map_err(|r| r.at_path(&path))
}

// ---- what the kind takes of a unit ------------------------------------------------------------------------------

/// The unit's `<R>`.
fn region_of(unit: &str) -> Option<&str> {
    unit.strip_prefix("world-").filter(|r| !r.is_empty())
}

/// `TRACKS/<R>.BUN` (`stream`: false) or `TRACKS/STREAM<R>.BUN`, whatever the case.
fn is_file(path: &str, region: &str, stream: bool) -> bool {
    let want = if stream { format!("TRACKS/STREAM{region}.BUN") } else { format!("TRACKS/{region}.BUN") };
    path.eq_ignore_ascii_case(&want)
}

/// One claimed chunk: its items and what the model holds of it.
struct Take {
    items: Vec<Item>,
    model: Vec<(String, Vec<u8>)>,
}

/// The claimed chunks of a unit, by file and the chunk header's offset.
struct Plan {
    takes: BTreeMap<(String, u64), Take>,
}

fn model_key(what: &str, region: &str, name: &str) -> String {
    format!("{what}:{region}/{name}")
}

fn plan(region: &str, files: &[InputFile]) -> Plan {
    let mut takes = BTreeMap::new();
    let mut groups_n = None;
    if let Some(f) = files.iter().find(|f| is_file(f.path, region, false)) {
        let top: Vec<bundle::Chunk> = bundle::chunks(&f.bytes, 0).collect();
        let once = |id: u32| {
            let mut m = top.iter().filter(|c| c.id == id);
            m.next().filter(|_| m.next().is_none())
        };
        let mut s = Shared::default();
        let mut at: Vec<(u64, u32)> = Vec::new();
        let mut body_of: HashMap<u32, Vec<u8>> = HashMap::new();
        if let Some(c) = once(GROUPS)
            && let Ok(list) = parse_groups(c.body)
            && encode_groups(&list) == c.body
        {
            groups_n = Some(list.len());
            at.push((c.offset as u64 - 8, GROUPS));
            body_of.insert(GROUPS, c.body.to_vec());
            s.groups = list;
        }
        if let Some(c) = once(VOLUMES)
            && let Ok(list) = parse_volumes(c.body, c.offset)
            && encode_volumes(&list, c.offset - 8)[8..] == *c.body
            && check_volumes(&list).is_ok()
        {
            at.push((c.offset as u64 - 8, VOLUMES));
            s.volumes = list;
        }
        // The text must read back to the same values, and so to the same bytes.
        let src = shared_text(&s);
        if !at.is_empty()
            && let Ok(back) = parse_shared(&src)
            && encode_groups(&back.groups) == encode_groups(&s.groups)
            && encode_volumes(&back.volumes, 0) == encode_volumes(&s.volumes, 0)
        {
            let item = Item { path: shared_path(region), bytes: src.into_bytes(), stored: true };
            for (off, id) in at {
                let model = if id == GROUPS {
                    vec![(model_key("groups", region, "shared"), body_of.remove(&GROUPS).unwrap_or_default())]
                } else {
                    vec![(model_key("volumes", region, "shared"), encode_volumes(&s.volumes, 0)[8..].to_vec())]
                };
                takes.insert(
                    (f.path.to_string(), off),
                    Take {
                        items: vec![Item { path: item.path.clone(), bytes: item.bytes.clone(), stored: true }],
                        model,
                    },
                );
            }
        } else {
            groups_n = None;
        }
    }
    if let Some(f) = files.iter().find(|f| is_file(f.path, region, true)) {
        let mut seen = HashSet::new();
        // The loader serves the packs in section order (the open files keep no file order): a pack that comes
        // after a higher section stays whole.
        let mut last = 0;
        for c in bundle::chunks(&f.bytes, 0).filter(|c| c.id == PACK) {
            let Ok(p) = Pack::parse(c.body) else { continue };
            if p.check(groups_n).is_err() || p.section < last || !seen.insert(p.section) {
                continue;
            }
            let items = pack_items(region, &p);
            let mem = crate::graduate::MemItems(items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect());
            let toml_path = items[0].path.clone();
            if read_pack(&mem, &toml_path, groups_n).ok().is_none_or(|b| b.encode() != c.body) {
                seen.remove(&p.section);
                continue;
            }
            let key = model_key("pack", region, &p.section.to_string());
            last = p.section;
            takes
                .insert((f.path.to_string(), c.offset as u64 - 8), Take { items, model: vec![(key, c.body.to_vec())] });
        }
    }
    Plan { takes }
}

struct ColSession {
    plan: Plan,
}

impl Session for ColSession {
    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        if !c.path.starts_with("0x") || c.path.contains('/') {
            return None;
        }
        let t = self.plan.takes.get(&(file.path.to_string(), c.offset))?;
        let items =
            t.items.iter().map(|i| Item { path: i.path.clone(), bytes: i.bytes.clone(), stored: i.stored }).collect();
        let paths = t.items.iter().map(|i| i.path.clone()).collect();
        Some(Taken { claim: Claim::Decode { count: 1, items: paths, proof: Proof::Bytes, patches: vec![] }, items })
    }
}

/// The kind: static collision (packs, barrier groups) and the prop volumes of a region's track files.
pub struct CollisionKind;
pub static COLLISION: CollisionKind = CollisionKind;

impl Kind for CollisionKind {
    fn name(&self) -> &'static str {
        "collision"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        4
    }

    fn version(&self) -> u32 {
        1
    }

    fn scope(&self) -> Scope {
        Scope::new(&["world-*"]).files(&["TRACKS/*.BUN"]).chunks(Chunks::Ids(&[PACK, GROUPS, VOLUMES]))
    }

    fn session<'a>(&'a self, input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        let region = region_of(input.unit).ok_or("not a world unit")?;
        Ok(Box::new(ColSession { plan: plan(region, &input.files) }))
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
        let fail = |r: Refusal| format!("{} {}", r.rule.id(), r.message);
        match rt::last_id(node.path.split('#').next().unwrap_or("")) {
            Some(PACK) => {
                let path = node.items.first().ok_or("a decoded node without items")?;
                let groups = read_shared(items, region).map_err(fail)?.map(|s| s.groups.len());
                let body = read_pack(items, path, groups).map_err(fail)?.encode();
                out.extend_from_slice(&PACK.to_le_bytes());
                out.extend_from_slice(&(body.len() as u32).to_le_bytes());
                out.extend_from_slice(&body);
            }
            Some(GROUPS) => {
                let s = read_shared(items, region).map_err(fail)?.ok_or("no shared collision file")?;
                let body = encode_groups(&s.groups);
                out.extend_from_slice(&GROUPS.to_le_bytes());
                out.extend_from_slice(&(body.len() as u32).to_le_bytes());
                out.extend_from_slice(&body);
            }
            Some(VOLUMES) => {
                let s = read_shared(items, region).map_err(fail)?.ok_or("no shared collision file")?;
                let chunk = encode_volumes(&s.volumes, out.len());
                out.extend_from_slice(&chunk);
            }
            _ => return Err(format!("{}: not a collision chunk", node.path)),
        }
        Ok(())
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let region = region_of(input.unit).ok_or("not a world unit")?;
        let p = plan(region, &input.files);
        Ok(Box::new(BytesModel(p.takes.into_values().flat_map(|t| t.model).collect())))
    }

    fn load_open(&self, unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let region = region_of(unit).ok_or("not a world unit")?;
        let fail = |p: &str, r: Refusal| format!("{p}: {} {}", r.rule.id(), r.message);
        let shared = read_shared(items, region).map_err(|r| fail("shared.toml", r))?;
        let groups = shared.as_ref().filter(|s| !s.groups.is_empty()).map(|s| s.groups.len());
        let mut m = BTreeMap::new();
        if let Some(s) = &shared {
            if !s.groups.is_empty() {
                m.insert(model_key("groups", region, "shared"), encode_groups(&s.groups));
            }
            if !s.volumes.is_empty() {
                m.insert(model_key("volumes", region, "shared"), encode_volumes(&s.volumes, 0)[8..].to_vec());
            }
        }
        let prefix = format!("world/{region}/collision/");
        for p in items.paths() {
            let Some(name) = p.strip_prefix(&prefix).and_then(|r| r.strip_suffix(".toml")) else { continue };
            if name == "shared" {
                continue;
            }
            let pack = read_pack(items, &p, groups).map_err(|r| fail(&p, r))?;
            m.insert(model_key("pack", region, name), pack.encode());
        }
        Ok(Box::new(BytesModel(m)))
    }
}

// ---- the game's reader of the open files ----------------------------------------------------------------------

/// The items of one game file as the mounted layer holds them (`<n>.toml`, `<n>.bin`, `shared.toml`), as an item set.
struct Mapped(Vec<(String, ob_core::game_fs::Mapped)>);

impl ItemSet for Mapped {
    fn get(&self, path: &str) -> Option<std::borrow::Cow<'_, [u8]>> {
        self.0.iter().find(|(p, _)| p == path).map(|(_, m)| std::borrow::Cow::Borrowed(&m[..]))
    }
    fn paths(&self) -> Vec<String> {
        self.0.iter().map(|(p, _)| p.clone()).collect()
    }
}

/// `L4RA` of `TRACKS/L4RA.BUN` or `TRACKS/STREAML4RA.BUN`.
fn region_of_file(path: &std::path::Path, stream: bool) -> Option<String> {
    let stem = path.file_name()?.to_str()?.strip_suffix(".BUN").or_else(|| path.file_name()?.to_str()?.strip_suffix(".bun"))?;
    let r = if stream { stem.strip_prefix("STREAM").or_else(|| stem.strip_prefix("stream"))? } else { stem };
    (!r.is_empty()).then(|| r.to_ascii_uppercase())
}

fn items_in(path: &std::path::Path, region: &str) -> Option<Mapped> {
    let found = ob_core::game_fs::items_of(path, "collision");
    if found.is_empty() {
        return None;
    }
    Some(Mapped(found.into_iter().map(|(rest, m)| (format!("world/{region}/collision/{rest}"), m)).collect()))
}

/// The collision packs of the stream file at `path` (`TRACKS/STREAM<R>.BUN`) as the original's chunk bodies, in the
/// order of the file (ascending sections: the kind leaves any other pack whole), when the mounted base set holds
/// every pack of the file as items; None otherwise (no set, a region the set has not graduated, a file replaced in
/// the game folder): the game then reads the original file. Every pack is checked as at import (`COL.1`-`COL.6`, the
/// groups' count from the region's shared file); a refusal says which pack and why.
pub fn open_packs(path: &std::path::Path) -> Option<Result<Vec<Vec<u8>>, Refusal>> {
    let region = region_of_file(path, true)?;
    let items = items_in(path, &region)?;
    let track = path.with_file_name(format!("{region}.BUN"));
    let groups = match open_shared_items(&track, &region) {
        Some(Ok(s)) => Some(s.groups.len()),
        Some(Err(e)) => return Some(Err(e)),
        None => None,
    };
    Some(packs_in(&items, &region, groups))
}

/// The packs of `items` (`world/<region>/collision/<n>.toml` and `.bin`) as chunk bodies in ascending sections,
/// each checked as at import.
fn packs_in(items: &dyn ItemSet, region: &str, groups: Option<usize>) -> Result<Vec<Vec<u8>>, Refusal> {
    let prefix = format!("world/{region}/collision/");
    let mut sections: Vec<u16> = Vec::new();
    for p in items.paths() {
        if let Some(n) = p.strip_prefix(&prefix).and_then(|r| r.strip_suffix(".toml")) {
            sections.push(
                n.parse::<u16>()
                    .map_err(|_| err(Rule::Col1, format!("the pack file {p} is not named after a section")))?,
            );
        }
    }
    sections.sort_unstable();
    sections.iter().map(|n| read_pack(items, &format!("{prefix}{n}.toml"), groups).map(|p| p.encode())).collect()
}

/// The barrier groups' and the volumes' chunks of the track file at `path` (`TRACKS/<R>.BUN`) as the engine's
/// parsers read them.
pub struct OpenShared {
    /// The body of the `0x3412F` chunk, when the set holds the groups as items.
    pub groups: Option<Vec<u8>>,
    /// The `0x80034020` chunk's body, written for offset 0 (its children's filler follows that offset), when the set
    /// holds the volumes.
    pub volumes: Option<Vec<u8>>,
}

fn open_shared_items(path: &std::path::Path, region: &str) -> Option<Result<Shared, Refusal>> {
    let items = items_in(path, region)?;
    Some(read_shared(&items, region).and_then(|s| s.ok_or_else(|| err(Rule::Conv5, "the shared collision file is missing"))))
}

/// The shared collision file of the track file at `path`, when the mounted base set holds it as an item (see
/// [`open_packs`]); each of the groups and the volumes is there only when the file's chunk was graduated whole.
pub fn open_shared(path: &std::path::Path) -> Option<Result<OpenShared, Refusal>> {
    let region = region_of_file(path, false)?;
    Some(open_shared_items(path, &region)?.map(|s| OpenShared {
        groups: (!s.groups.is_empty()).then(|| encode_groups(&s.groups)),
        volumes: (!s.volumes.is_empty()).then(|| encode_volumes(&s.volumes, 0)[8..].to_vec()),
    }))
}

/// What the engine reads of a track file's collision: the barrier groups and the knock-over props' volumes.
#[derive(Default)]
pub struct TrackCollision {
    pub groups: Vec<engine::BarrierGroup>,
    pub volumes: Vec<engine::CollisionVolume>,
}

/// The collision of the track file at `path` (`bytes`: the file as the game read it): the groups and the volumes from
/// the base set's items when it holds them, each else from the original's chunks. A refused item is the error.
pub fn track_collision(path: &std::path::Path, bytes: &[u8]) -> Result<TrackCollision, Refusal> {
    let open = open_shared(path).transpose()?;
    let body = |id: u32, body| bundle::Chunk { id, body, offset: 8 };
    let groups = match open.as_ref().and_then(|s| s.groups.as_deref()) {
        Some(b) => engine::parse_barrier_groups(body(GROUPS, b)),
        None => bundle::chunks(bytes, 0).find(|c| c.id == GROUPS).map(engine::parse_barrier_groups).unwrap_or_default(),
    };
    let volumes = match open.as_ref().and_then(|s| s.volumes.as_deref()) {
        Some(b) => engine::parse_collision_volumes(body(VOLUMES, b)),
        None => {
            let mut out = Vec::new();
            bundle::walk(bundle::chunks(bytes, 0), &mut |c| {
                if c.id == VOLUMES {
                    out.extend(engine::parse_collision_volumes(c));
                }
            });
            out
        }
    };
    Ok(TrackCollision { groups, volumes })
}

/// A collision pack as the engine takes it: its section, its faces and its grid.
pub struct EnginePack {
    pub section: Option<u16>,
    pub faces: Vec<engine::CollisionFace>,
    pub grid: Option<engine::CollisionGrid>,
}

/// The collision packs of the stream file at `path` (`bytes`: the file as the game read it) in the file's order, and
/// whether they came from the base set's items ([`open_packs`]). A refused item is the error.
pub fn stream_packs(path: &std::path::Path, bytes: &[u8]) -> Result<(Vec<EnginePack>, bool), Refusal> {
    use rayon::prelude::*;
    let open = open_packs(path).transpose()?;
    let chunks: Vec<bundle::Chunk> = match &open {
        Some(bodies) => bodies.iter().map(|b| bundle::Chunk { id: PACK, body: b, offset: 8 }).collect(),
        None => bundle::chunks(bytes, 0).filter(|c| c.id == PACK).collect(),
    };
    let packs = chunks.into_par_iter().map(|c| {
        let (section, faces) = engine::parse_collision_pack(c);
        EnginePack { section, faces, grid: engine::parse_collision_grid(c) }
    });
    Ok((packs.collect(), open.is_some()))
}

/// The collision volume `name` with vertices at the top level of a car's geometry file (`<CAR>_CV`). The volumes stay
/// in the residual of a graduated car, so they are the original's chunks with a set mounted too.
pub fn car_volume(geometry: &[u8], name: &str) -> Option<engine::CollisionVolume> {
    let volumes = bundle::chunks(geometry, 0).filter(|c| c.id == VOLUMES).flat_map(engine::parse_collision_volumes);
    volumes.into_iter().find(|v| v.name == name && !v.vertices.is_empty())
}

/// A face as the 32-byte record a pack stores (the `faces` array of `<n>.bin` too).
pub fn face_record(f: &engine::CollisionFace) -> [u8; 32] {
    engine::face_record(f)
}

/// The pack a written pack chunk reads back as; `None` when it does not read.
pub fn read_back(chunk: &[u8]) -> Option<engine::CollisionPack> {
    bundle::chunks(chunk, 0).next().and_then(|c| engine::CollisionPack::parse(c).ok())
}

#[cfg(test)]
pub(crate) mod tests;
