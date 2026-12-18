//! The route triggers, barriers and checkpoint lists of a region's `Paths*.bin` files as one open file
//! `world/<REGION>/routes/paths.toml` (docs/modding/asset-format/roads-ai.md §3.2, §5.2, §6): kind `ob.route-paths`.
//!
//! Chunks (inside the container `0x80034147` of every `Paths*.bin`):
//!
//! | Chunk | Table | Record | Proof |
//! |---|---|---|---|
//! | `0x3414A` triggers | `[[trigger]]` | `0x44 + 8 * points` bytes | `bytes` (Eq2) |
//! | `0x3414D` barriers | `[[barrier]]` | `0x24` bytes | `bytes` (Eq2) |
//! | `0x3414C` checkpoint lists | `[[checkpoints]]` | `0x110` bytes, the first `8 + 8 * count` read | `values` (Eq1; the chunk is the shadow) |
//!
//! In every known edition the triggers and barriers are byte-identical in all `Paths*.bin` of a region and the read
//! part of the checkpoint lists is too, so one `paths.toml` stands for all of them. A file whose chunks differ gets
//! `roads/<trk>.paths.toml` ("own"). This module makes the items and the claims; the unit's kind asks it about every
//! chunk of a `Paths*.bin` ([`Plan::claim`]) and calls [`encode_chunk`] for the `bytes` nodes. The road network
//! chunks `0x34148`/`0x34149` are not here.

use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::roads_text::{self as rt, BytesModel, Tab};
use crate::text;
use crate::{Refusal, Rule};
use std::collections::BTreeMap;

pub const SCHEMA: &str = "ob.route-paths/1.";
pub const ID_TRIGGERS: u32 = 0x3414A;
pub const ID_BARRIERS: u32 = 0x3414D;
pub const ID_CHECKPOINTS: u32 = 0x3414C;
const TRIGGER_FIXED: usize = 0x44;
const BARRIER_SIZE: usize = 0x24;
const CHECKPOINT_SIZE: usize = 0x110;
const MAX_POINTS: usize = 33;
const MAX_POLYGON: usize = 255;
const MAX_KIND: u32 = 20;
const TRAFFIC_KIND: u32 = 16;

// ---- the model --------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum Tail {
    /// `+0x30` a name hash and `+0x34` the GPS road point.
    Named { name: u32, gps: [i32; 3] },
    /// Kind 16: `+0x30` three spacing rows and `+0x3C` the cap column.
    Traffic { rows: [u32; 3], caps_zone: u32 },
}

#[derive(Clone, Debug)]
pub struct Trigger {
    pub kind: u32,
    pub position: [f32; 2],
    pub direction: [f32; 2],
    pub z_m: f32,
    pub u_0x18: u32,
    pub u_0x1c: u32,
    pub box_min: [f32; 2],
    pub box_max: [f32; 2],
    pub tail: Tail,
    pub polygon: Vec<[f32; 2]>,
}

#[derive(Clone, Debug)]
pub struct Barrier {
    pub ends: [[f32; 2]; 2],
    pub closed: u8,
    pub held: u8,
    pub u_0x13: u8,
    pub groups: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct Checkpoints {
    pub track: u16,
    pub loops: u8,
    pub u_0x04: u8,
    pub width_m: u8,
    pub u_0x06: u16,
    pub points: Vec<[f32; 2]>,
}

/// What one `paths.toml` holds. A table that is `None` is not in the file.
#[derive(Clone, Debug, Default)]
pub struct Paths {
    pub triggers: Option<Vec<Trigger>>,
    pub barriers: Option<Vec<Barrier>>,
    pub checkpoints: Option<Vec<Checkpoints>>,
}

fn rte(rule: Rule, msg: impl Into<String>) -> Refusal {
    Refusal::new(rule, msg)
}

// ---- chunk bodies <-> records -----------------------------------------------------------------------------------

fn pair(b: &[u8], at: usize) -> [f32; 2] {
    [rt::f32_at(b, at), rt::f32_at(b, at + 4)]
}

/// The records of a `0x3414A` body. Refused (RTE.4) when a record's size is not `0x44 + 8 * count`, a polygon has
/// over 255 points, a kind is above 20 or the kinds are not in ascending order.
pub fn parse_triggers(body: &[u8]) -> Result<Vec<Trigger>, Refusal> {
    let mut out: Vec<Trigger> = Vec::new();
    let mut at = 0usize;
    while at < body.len() {
        let r = &body[at..];
        if r.len() < TRIGGER_FIXED {
            return Err(rte(Rule::Rte4, "a trigger record is cut off").at_offset(at as u64));
        }
        let count = rt::u16_at(r, 0x40) as usize;
        let size = rt::u16_at(r, 0x42) as usize;
        if size != TRIGGER_FIXED + 8 * count || count > MAX_POLYGON || size > r.len() {
            return Err(rte(Rule::Rte4, "a trigger record's size does not fit its point count").at_offset(at as u64));
        }
        let kind = rt::u32_at(r, 0);
        if kind > MAX_KIND || out.last().is_some_and(|p| p.kind > kind) {
            return Err(
                rte(Rule::Rte4, format!("trigger kind {kind} is above 20 or out of order")).at_offset(at as u64)
            );
        }
        let tail = if kind == TRAFFIC_KIND {
            Tail::Traffic {
                rows: [rt::u32_at(r, 0x30), rt::u32_at(r, 0x34), rt::u32_at(r, 0x38)],
                caps_zone: rt::u32_at(r, 0x3C),
            }
        } else {
            Tail::Named {
                name: rt::u32_at(r, 0x30),
                gps: [rt::u32_at(r, 0x34) as i32, rt::u32_at(r, 0x38) as i32, rt::u32_at(r, 0x3C) as i32],
            }
        };
        out.push(Trigger {
            kind,
            position: pair(r, 4),
            direction: pair(r, 0xC),
            z_m: rt::f32_at(r, 0x14),
            u_0x18: rt::u32_at(r, 0x18),
            u_0x1c: rt::u32_at(r, 0x1C),
            box_min: pair(r, 0x20),
            box_max: pair(r, 0x28),
            tail,
            polygon: (0..count).map(|i| pair(r, TRIGGER_FIXED + 8 * i)).collect(),
        });
        at += size;
    }
    Ok(out)
}

pub fn encode_triggers(list: &[Trigger]) -> Vec<u8> {
    let mut o = Vec::new();
    for t in list {
        rt::put_u32(&mut o, t.kind);
        for v in t.position.iter().chain(&t.direction) {
            rt::put_f32(&mut o, *v);
        }
        rt::put_f32(&mut o, t.z_m);
        rt::put_u32(&mut o, t.u_0x18);
        rt::put_u32(&mut o, t.u_0x1c);
        for v in t.box_min.iter().chain(&t.box_max) {
            rt::put_f32(&mut o, *v);
        }
        match &t.tail {
            Tail::Named { name, gps } => {
                rt::put_u32(&mut o, *name);
                for g in gps {
                    rt::put_u32(&mut o, *g as u32);
                }
            }
            Tail::Traffic { rows, caps_zone } => {
                for r in rows {
                    rt::put_u32(&mut o, *r);
                }
                rt::put_u32(&mut o, *caps_zone);
            }
        }
        rt::put_u16(&mut o, t.polygon.len() as u16);
        rt::put_u16(&mut o, (TRIGGER_FIXED + 8 * t.polygon.len()) as u16);
        for p in &t.polygon {
            rt::put_f32(&mut o, p[0]);
            rt::put_f32(&mut o, p[1]);
        }
    }
    o
}

/// The records of a `0x3414D` body. Refused (RTE.6) for a group count above 4, and (RTE.3) for a non-zero byte in a
/// group slot past the count.
pub fn parse_barriers(body: &[u8]) -> Result<Vec<Barrier>, Refusal> {
    if body.len() % BARRIER_SIZE != 0 {
        return Err(rte(Rule::Rte3, "the barrier chunk is not a whole number of 0x24-byte records"));
    }
    let mut out = Vec::with_capacity(body.len() / BARRIER_SIZE);
    for (i, r) in body.chunks_exact(BARRIER_SIZE).enumerate() {
        let n = r[0x11] as usize;
        if n > 4 {
            return Err(rte(Rule::Rte6, format!("barrier {i} names {n} groups")));
        }
        if r[0x14 + 4 * n..0x24].iter().any(|&b| b != 0) {
            return Err(rte(Rule::Rte3, format!("barrier {i} has non-zero bytes in an unused group slot")));
        }
        out.push(Barrier {
            ends: [pair(r, 0), pair(r, 8)],
            closed: r[0x10],
            held: r[0x12],
            u_0x13: r[0x13],
            groups: (0..n).map(|k| rt::u32_at(r, 0x14 + 4 * k)).collect(),
        });
    }
    Ok(out)
}

pub fn encode_barriers(list: &[Barrier]) -> Vec<u8> {
    let mut o = Vec::with_capacity(list.len() * BARRIER_SIZE);
    for b in list {
        for e in &b.ends {
            rt::put_f32(&mut o, e[0]);
            rt::put_f32(&mut o, e[1]);
        }
        o.extend_from_slice(&[b.closed, b.groups.len() as u8, b.held, b.u_0x13]);
        for k in 0..4 {
            rt::put_u32(&mut o, b.groups.get(k).copied().unwrap_or(0));
        }
    }
    o
}

/// The records of a `0x3414C` body (the read part: the first 8 bytes and `count` points). Refused (RTE.6) for a
/// count above 33 or a track number twice.
pub fn parse_checkpoints(body: &[u8]) -> Result<Vec<Checkpoints>, Refusal> {
    if body.len() % CHECKPOINT_SIZE != 0 {
        return Err(rte(Rule::Rte6, "the checkpoint chunk is not a whole number of 0x110-byte records"));
    }
    let mut out: Vec<Checkpoints> = Vec::new();
    for r in body.chunks_exact(CHECKPOINT_SIZE) {
        let n = r[2] as usize;
        let track = rt::u16_at(r, 0);
        if n > MAX_POINTS {
            return Err(rte(Rule::Rte6, format!("a checkpoint list of {n} points")));
        }
        if out.iter().any(|c| c.track == track) {
            return Err(rte(Rule::Rte6, format!("track {track} has two checkpoint lists")));
        }
        out.push(Checkpoints {
            track,
            loops: r[3],
            u_0x04: r[4],
            width_m: r[5],
            u_0x06: rt::u16_at(r, 6),
            points: (0..n).map(|i| pair(r, 8 + 8 * i)).collect(),
        });
    }
    Ok(out)
}

/// The chunk body of a list, the unread rest of every record zero.
pub fn encode_checkpoints(list: &[Checkpoints]) -> Vec<u8> {
    let mut o = Vec::with_capacity(list.len() * CHECKPOINT_SIZE);
    for c in list {
        let start = o.len();
        rt::put_u16(&mut o, c.track);
        o.extend_from_slice(&[c.points.len() as u8, c.loops, c.u_0x04, c.width_m]);
        rt::put_u16(&mut o, c.u_0x06);
        for p in &c.points {
            rt::put_f32(&mut o, p[0]);
            rt::put_f32(&mut o, p[1]);
        }
        o.resize(start + CHECKPOINT_SIZE, 0);
    }
    o
}

/// The bytes of `body` the engine reads (every record's first `8 + 8 * count` bytes), or None when it is no list.
pub fn read_part(body: &[u8]) -> Option<Vec<u8>> {
    if body.len() % CHECKPOINT_SIZE != 0 {
        return None;
    }
    let mut o = Vec::new();
    for r in body.chunks_exact(CHECKPOINT_SIZE) {
        let n = r[2] as usize;
        if n > MAX_POINTS {
            return None;
        }
        o.extend_from_slice(&r[..8 + 8 * n]);
    }
    Some(o)
}

// ---- text -------------------------------------------------------------------------------------------------------

/// `paths.toml` text for `region`.
pub fn paths_text(region: &str, p: &Paths) -> String {
    let mut o = String::new();
    rt::line(&mut o, format_args!("schema = \"{SCHEMA}0\""));
    rt::line(&mut o, format_args!("region = {}", text::toml_string(region)));
    for t in p.triggers.iter().flatten() {
        o.push_str("\n[[trigger]]\n");
        rt::line(&mut o, format_args!("kind = {}", t.kind));
        rt::line(&mut o, format_args!("position = {}", rt::vec(&t.position)));
        if !rt::is_zero(&t.direction) {
            rt::line(&mut o, format_args!("direction = {}", rt::vec(&t.direction)));
        }
        if t.z_m.to_bits() != 0 {
            rt::line(&mut o, format_args!("z_m = {}", rt::f(t.z_m)));
        }
        if t.u_0x18 != 0 {
            rt::line(&mut o, format_args!("u_0x18 = {}", t.u_0x18));
        }
        if t.u_0x1c != 0 {
            rt::line(&mut o, format_args!("u_0x1c = {}", t.u_0x1c));
        }
        rt::line(&mut o, format_args!("box_min = {}", rt::vec(&t.box_min)));
        rt::line(&mut o, format_args!("box_max = {}", rt::vec(&t.box_max)));
        match &t.tail {
            Tail::Named { name, gps } => {
                if *name != 0 {
                    rt::line(&mut o, format_args!("name = {}", rt::name_text(*name)));
                }
                if gps.iter().any(|g| *g != 0) {
                    rt::line(&mut o, format_args!("gps = [{}, {}, {}]", gps[0], gps[1], gps[2]));
                }
            }
            Tail::Traffic { rows, caps_zone } => rt::line(
                &mut o,
                format_args!("traffic = {{ rows = [{}, {}, {}], caps_zone = {caps_zone} }}", rows[0], rows[1], rows[2]),
            ),
        }
        if !t.polygon.is_empty() {
            let pts: Vec<String> = t.polygon.iter().map(rt::vec).collect();
            rt::line(&mut o, format_args!("polygon = [{}]", pts.join(", ")));
        }
    }
    for b in p.barriers.iter().flatten() {
        o.push_str("\n[[barrier]]\n");
        rt::line(&mut o, format_args!("ends = [{}, {}]", rt::vec(&b.ends[0]), rt::vec(&b.ends[1])));
        if b.closed != 0 {
            rt::line(&mut o, format_args!("closed = {}", b.closed));
        }
        if b.held != 1 {
            rt::line(&mut o, format_args!("held = {}", b.held));
        }
        if b.u_0x13 != 0 {
            rt::line(&mut o, format_args!("u_0x13 = {}", b.u_0x13));
        }
        let g: Vec<String> = b.groups.iter().map(|h| rt::name_text(*h)).collect();
        rt::line(&mut o, format_args!("groups = [{}]", g.join(", ")));
    }
    for c in p.checkpoints.iter().flatten() {
        o.push_str("\n[[checkpoints]]\n");
        rt::line(&mut o, format_args!("track = {}", c.track));
        if c.loops != 0 {
            rt::line(&mut o, format_args!("loops = {}", c.loops));
        }
        if c.u_0x04 != 0 {
            rt::line(&mut o, format_args!("u_0x04 = {}", c.u_0x04));
        }
        if c.width_m != 0 {
            rt::line(&mut o, format_args!("width_m = {}", c.width_m));
        }
        if c.u_0x06 != 0 {
            rt::line(&mut o, format_args!("u_0x06 = {}", c.u_0x06));
        }
        let pts: Vec<String> = c.points.iter().map(rt::vec).collect();
        rt::line(&mut o, format_args!("points = [{}]", pts.join(", ")));
    }
    o
}

fn points(t: &mut Tab<'_>, key: &'static str, max: usize) -> Result<Vec<[f32; 2]>, Refusal> {
    let Some(a) = t.array(key, max)? else { return Ok(Vec::new()) };
    a.iter().map(rt::floats_value::<2>).collect::<Result<_, _>>().map_err(|r| r.in_field(key))
}

fn read_trigger(t: &toml::Table) -> Result<Trigger, Refusal> {
    let mut tab = Tab::new(t, "trigger");
    let kind = tab.int("kind", 0, i64::from(MAX_KIND), None)? as u32;
    let position = tab.floats::<2>("position", None)?;
    let direction = tab.floats::<2>("direction", Some([0.0; 2]))?;
    let z_m = tab.f32("z_m", Some(0.0))?;
    let u_0x18 = tab.int("u_0x18", 0, i64::from(u32::MAX), Some(0))? as u32;
    let u_0x1c = tab.int("u_0x1c", 0, i64::from(u32::MAX), Some(0))? as u32;
    let box_min = tab.floats::<2>("box_min", None)?;
    let box_max = tab.floats::<2>("box_max", None)?;
    let (has_name, has_gps, has_traffic) = (tab.has("name"), tab.has("gps"), tab.has("traffic"));
    let tail = if kind == TRAFFIC_KIND {
        if !has_traffic || has_name || has_gps {
            return Err(rte(Rule::Rte5, "a kind-16 trigger needs `traffic` and no `name` or `gps`"));
        }
        let tr = tab.table("traffic")?.expect("checked");
        let mut tt = Tab::new(tr, "trigger.traffic");
        let rows = tt.ints::<3>("rows", 0, i64::from(u32::MAX), None)?;
        let caps_zone = tt.int("caps_zone", 0, i64::from(u32::MAX), None)? as u32;
        tt.finish()?;
        Tail::Traffic { rows: rows.map(|r| r as u32), caps_zone }
    } else {
        if has_traffic {
            return Err(rte(Rule::Rte5, "`traffic` on a trigger that is not kind 16"));
        }
        let name = tab.name("name")?.unwrap_or(0);
        let gps = tab.ints::<3>("gps", i64::from(i32::MIN), i64::from(i32::MAX), Some([0; 3]))?;
        Tail::Named { name, gps: gps.map(|g| g as i32) }
    };
    let polygon = points(&mut tab, "polygon", MAX_POLYGON)?;
    tab.finish()?;
    Ok(Trigger { kind, position, direction, z_m, u_0x18, u_0x1c, box_min, box_max, tail, polygon })
}

fn read_barrier(t: &toml::Table) -> Result<Barrier, Refusal> {
    let mut tab = Tab::new(t, "barrier");
    let ends = tab.array("ends", 2)?.ok_or_else(|| rte(Rule::Conv5, "barrier: `ends` missing"))?;
    if ends.len() != 2 {
        return Err(rte(Rule::Conv6, "barrier: `ends` needs two points"));
    }
    let ends = [rt::floats_value::<2>(&ends[0])?, rt::floats_value::<2>(&ends[1])?];
    let closed = tab.int("closed", 0, 255, Some(0))? as u8;
    let held = tab.int("held", 0, 255, Some(1))? as u8;
    let u_0x13 = tab.int("u_0x13", 0, 255, Some(0))? as u8;
    let g = tab.array("groups", 4).map_err(|r| if r.rule == Rule::Conv12 { rte(Rule::Rte6, r.message) } else { r })?;
    let g = g.ok_or_else(|| rte(Rule::Conv5, "barrier: `groups` missing"))?;
    let mut groups = Vec::new();
    for v in g {
        let s = v.as_str().ok_or_else(|| rte(Rule::Rte7, "a group is not a nameref string"))?;
        groups.push(rt::nameref(s)?);
    }
    tab.finish()?;
    Ok(Barrier { ends, closed, held, u_0x13, groups })
}

fn read_checkpoints(t: &toml::Table) -> Result<Checkpoints, Refusal> {
    let mut tab = Tab::new(t, "checkpoints");
    let track = tab.int("track", 0, 65535, None)? as u16;
    let loops = tab.int("loops", 0, 255, Some(0))? as u8;
    let u_0x04 = tab.int("u_0x04", 0, 255, Some(0))? as u8;
    let width_m = tab.int("width_m", 0, 255, Some(0))? as u8;
    let u_0x06 = tab.int("u_0x06", 0, 65535, Some(0))? as u16;
    let pts = points(&mut tab, "points", MAX_POINTS)
        .map_err(|r| if r.rule == Rule::Conv12 { rte(Rule::Rte6, r.message) } else { r })?;
    if !tab.has("points") {
        return Err(rte(Rule::Conv5, "checkpoints: `points` missing"));
    }
    tab.finish()?;
    Ok(Checkpoints { track, loops, u_0x04, width_m, u_0x06, points: pts })
}

/// Reads a `paths.toml` (or an own `roads/<trk>.paths.toml`) of `region`. Tables absent from the text are `None`.
pub fn parse_paths(src: &str, region: &str) -> Result<Paths, Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "route-paths", major: 1, minor: 0 }])?;
    let mut tab = Tab::new(&doc, "paths.toml");
    tab.str("schema")?;
    let r = tab.str("region")?.ok_or_else(|| rte(Rule::Conv5, "paths.toml: `region` missing"))?;
    if r != region {
        return Err(rte(Rule::Rte14, format!("region {r:?} in the file of {region}")));
    }
    let mut p = Paths::default();
    if tab.has("trigger") {
        let list: Vec<Trigger> =
            tab.tables("trigger", 65535)?.into_iter().map(read_trigger).collect::<Result<_, _>>()?;
        for w in list.windows(2) {
            if w[0].kind > w[1].kind {
                return Err(rte(Rule::Rte4, "triggers are not sorted by kind"));
            }
        }
        p.triggers = Some(list);
    }
    if tab.has("barrier") {
        p.barriers = Some(tab.tables("barrier", 65535)?.into_iter().map(read_barrier).collect::<Result<_, _>>()?);
    }
    if tab.has("checkpoints") {
        let list: Vec<Checkpoints> =
            tab.tables("checkpoints", 4096)?.into_iter().map(read_checkpoints).collect::<Result<_, _>>()?;
        for (i, c) in list.iter().enumerate() {
            if list[..i].iter().any(|d| d.track == c.track) {
                return Err(rte(Rule::Rte6, format!("track {} twice", c.track)));
            }
        }
        p.checkpoints = Some(list);
    }
    tab.finish()?;
    Ok(p)
}

/// The chunk body of table `id` of `p`; a table the text lacks is an empty one (None only for another id).
pub fn body_of(p: &Paths, id: u32) -> Option<Vec<u8>> {
    match id {
        ID_TRIGGERS => Some(encode_triggers(p.triggers.as_deref().unwrap_or_default())),
        ID_BARRIERS => Some(encode_barriers(p.barriers.as_deref().unwrap_or_default())),
        ID_CHECKPOINTS => Some(encode_checkpoints(p.checkpoints.as_deref().unwrap_or_default())),
        _ => None,
    }
}

// ---- the region's plan ------------------------------------------------------------------------------------------

/// `(region, file name)` of `TRACKS/ROUTES<R>/Paths<name>.bin` (any case), else None.
pub fn paths_file(original: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = original.split('/').collect();
    if parts.len() != 3 || !parts[0].eq_ignore_ascii_case("TRACKS") {
        return None;
    }
    let region = parts[1].get(..6).filter(|p| p.eq_ignore_ascii_case("ROUTES")).map(|_| parts[1][6..].to_string())?;
    let stem = parts[2].get(..5).filter(|p| p.eq_ignore_ascii_case("Paths"))?;
    let _ = stem;
    let name = parts[2][5..].strip_suffix(".bin").or_else(|| parts[2][5..].strip_suffix(".BIN"))?;
    (!region.is_empty() && !name.is_empty()).then(|| (region, name.to_string()))
}

/// The item of a region's shared file.
pub fn item_path(region: &str) -> String {
    format!("world/{region}/routes/paths.toml")
}

/// The item of one file's own tables (`Paths<trk>.bin` of a region whose files differ).
pub fn own_item_path(region: &str, name: &str) -> String {
    format!("world/{region}/routes/roads/{name}.paths.toml")
}

/// What claims a chunk of a `Paths*.bin` file.
pub struct Claimed {
    pub item: String,
    pub proof: Proof,
}

/// The shared tables of one region and the files that differ from them.
pub struct Plan {
    region: String,
    shared: Paths,
    /// Files with tables of their own, by file name (`4001`).
    own: BTreeMap<String, Paths>,
    /// Which tables of which file are claimable: (file name, chunk id).
    ok: std::collections::BTreeSet<(String, u32)>,
}

impl Plan {
    /// The plan for the files of one region: `(original path, bytes)` of every `Paths*.bin`.
    pub fn new(region: &str, files: &[(&str, &[u8])]) -> Plan {
        let mut list: Vec<(String, &[u8])> =
            files.iter().filter_map(|(p, b)| paths_file(p).map(|(_, n)| (n, *b))).collect();
        list.sort_by(|a, b| a.0.cmp(&b.0));
        let chunks: Vec<(String, BTreeMap<u32, &[u8]>)> =
            list.iter().map(|(n, b)| (n.clone(), top_chunks(b))).collect();
        let mut plan =
            Plan { region: region.into(), shared: Paths::default(), own: BTreeMap::new(), ok: Default::default() };
        // Canonical sources: triggers and barriers from PathsFreeRoam (else the first file), checkpoints from the
        // first file that has any.
        let pick = |id: u32, prefer_free: bool| -> Option<&[u8]> {
            let by_name = |free: bool| chunks.iter().find(|(n, c)| (n == "FreeRoam") == free && c.contains_key(&id));
            let hit = if prefer_free { by_name(true).or_else(|| by_name(false)) } else { by_name(false) };
            hit.map(|(_, c)| c[&id])
        };
        let canon: [(u32, Option<&[u8]>); 3] = [
            (ID_TRIGGERS, pick(ID_TRIGGERS, true)),
            (ID_BARRIERS, pick(ID_BARRIERS, true)),
            (ID_CHECKPOINTS, pick(ID_CHECKPOINTS, false)),
        ];
        let mut canon_body: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
        for (id, body) in canon {
            let Some(body) = body else { continue };
            if let Some(model) = parse_chunk(id, body) {
                match id {
                    ID_TRIGGERS => plan.shared.triggers = Some(model.triggers.unwrap_or_default()),
                    ID_BARRIERS => plan.shared.barriers = Some(model.barriers.unwrap_or_default()),
                    _ => plan.shared.checkpoints = Some(model.checkpoints.unwrap_or_default()),
                }
                canon_body.insert(id, body.to_vec());
            }
        }
        // The shared text must give the chunks back: drop a table the text does not carry exactly.
        let src = paths_text(region, &plan.shared);
        match parse_paths(&src, region) {
            Ok(back) => {
                for id in [ID_TRIGGERS, ID_BARRIERS, ID_CHECKPOINTS] {
                    let Some(want) = canon_body.get(&id) else { continue };
                    let got = body_of(&back, id);
                    let same = match (id, &got) {
                        (_, None) => false,
                        (ID_CHECKPOINTS, Some(g)) => read_part(g) == read_part(want),
                        (_, Some(g)) => g == want,
                    };
                    if !same {
                        canon_body.remove(&id);
                        match id {
                            ID_TRIGGERS => plan.shared.triggers = None,
                            ID_BARRIERS => plan.shared.barriers = None,
                            _ => plan.shared.checkpoints = None,
                        }
                    }
                }
            }
            Err(_) => {
                canon_body.clear();
                plan.shared = Paths::default();
            }
        }
        // Every file against the shared tables.
        for (name, c) in &chunks {
            let mut differs = false;
            let mut mine = Paths::default();
            let mut parsed: Vec<u32> = Vec::new();
            for id in [ID_TRIGGERS, ID_BARRIERS, ID_CHECKPOINTS] {
                let Some(body) = c.get(&id) else { continue };
                let Some(model) = parse_chunk(id, body) else { continue };
                parsed.push(id);
                match id {
                    ID_TRIGGERS => mine.triggers = model.triggers,
                    ID_BARRIERS => mine.barriers = model.barriers,
                    _ => mine.checkpoints = model.checkpoints,
                }
                let same = canon_body
                    .get(&id)
                    .is_some_and(|w| if id == ID_CHECKPOINTS { read_part(w) == read_part(body) } else { w == body });
                differs |= !same;
            }
            if parsed.is_empty() {
                continue;
            }
            if differs {
                // Own tables must round-trip through their own text.
                let src = paths_text(region, &mine);
                let Ok(back) = parse_paths(&src, region) else { continue };
                for id in parsed {
                    let got = body_of(&back, id);
                    let want = &c[&id];
                    let same = got.as_ref().is_some_and(|g| {
                        if id == ID_CHECKPOINTS { read_part(g) == read_part(want) } else { g == want }
                    });
                    if same {
                        plan.ok.insert((name.clone(), id));
                    }
                }
                plan.own.insert(name.clone(), mine);
            } else {
                for id in parsed {
                    plan.ok.insert((name.clone(), id));
                }
            }
        }
        plan
    }

    /// The text items of the region: `(path, bytes)`.
    pub fn items(&self) -> Vec<(String, Vec<u8>)> {
        let mut v = Vec::new();
        if self.shared.triggers.is_some() || self.shared.barriers.is_some() || self.shared.checkpoints.is_some() {
            v.push((item_path(&self.region), paths_text(&self.region, &self.shared).into_bytes()));
        }
        for (n, p) in &self.own {
            v.push((own_item_path(&self.region, n), paths_text(&self.region, p).into_bytes()));
        }
        v
    }

    /// Whether the kind takes chunk `id` of file `original` (a `Paths*.bin`, a child of `0x80034147`).
    pub fn claim(&self, original: &str, path: &str, id: u32, body: &[u8]) -> Option<Claimed> {
        let _ = body;
        if path != format!("0x80034147/0x{id:08X}") || !matches!(id, ID_TRIGGERS | ID_BARRIERS | ID_CHECKPOINTS) {
            return None;
        }
        let (region, name) = paths_file(original)?;
        if region != self.region || !self.ok.contains(&(name.clone(), id)) {
            return None;
        }
        let item = if self.own.contains_key(&name) { own_item_path(&region, &name) } else { item_path(&region) };
        let proof = if id == ID_CHECKPOINTS { Proof::Values } else { Proof::Bytes };
        Some(Claimed { item, proof })
    }
}

fn top_chunks(file: &[u8]) -> BTreeMap<u32, &[u8]> {
    let mut m = BTreeMap::new();
    if file.len() < 8 || rt::u32_at(file, 0) != 0x8003_4147 || rt::u32_at(file, 4) as usize + 8 != file.len() {
        return m;
    }
    let mut at = 8;
    while at + 8 <= file.len() {
        let id = rt::u32_at(file, at);
        let size = rt::u32_at(file, at + 4) as usize;
        if at + 8 + size > file.len() {
            break;
        }
        m.entry(id).or_insert(&file[at + 8..at + 8 + size]);
        at += 8 + size;
    }
    m
}

fn parse_chunk(id: u32, body: &[u8]) -> Option<Paths> {
    let mut p = Paths::default();
    match id {
        ID_TRIGGERS => p.triggers = Some(parse_triggers(body).ok()?),
        ID_BARRIERS => p.barriers = Some(parse_barriers(body).ok()?),
        ID_CHECKPOINTS => p.checkpoints = Some(parse_checkpoints(body).ok()?),
        _ => return None,
    }
    Some(p)
}

/// [`parse_paths`] of a text this process has parsed before: the region's shared `paths.toml` is the item of the
/// three tables of every file of the region, and a reader that opens the files of a region one after the other
/// would parse its 400 KB of text once for each. The last few texts are kept by their hash and region.
fn parsed(src: &str, region: &str) -> Result<std::sync::Arc<Paths>, Refusal> {
    use std::sync::{Arc, Mutex};
    const KEPT: usize = 8;
    static MEMO: Mutex<Vec<(u128, String, Arc<Paths>)>> = Mutex::new(Vec::new());
    let key = xxhash_rust::xxh3::xxh3_128(src.as_bytes());
    if let Some((_, _, p)) = MEMO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|(k, r, _)| *k == key && r == region)
    {
        return Ok(p.clone());
    }
    let p = Arc::new(parse_paths(src, region)?);
    let mut memo = MEMO.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if memo.len() >= KEPT {
        memo.remove(0);
    }
    memo.push((key, region.to_string(), p.clone()));
    Ok(p)
}

/// Writes chunk `id` (header and body) of a `bytes` node from its item. `node_items`: the node's items.
pub fn encode_chunk(
    items: &dyn ItemSet,
    node_items: &[String],
    region: &str,
    id: u32,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    let path = node_items.first().ok_or("a decoded node without items")?;
    let bytes = items.get(path).ok_or_else(|| format!("no item {path}"))?;
    let src = std::str::from_utf8(&bytes).map_err(|_| format!("{path}: not UTF-8 text"))?;
    let p = parsed(src, region).map_err(|r| format!("{path}: {} {}", r.rule.id(), r.message))?;
    let body = body_of(&p, id).ok_or_else(|| format!("{path}: no table for chunk 0x{id:X}"))?;
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    Ok(())
}

// ---- the kind ---------------------------------------------------------------------------------------------------

/// The kind: the triggers, barriers and checkpoint lists of a region's `Paths*.bin` files.
pub struct RoutePaths;
pub static ROUTE_PATHS: RoutePaths = RoutePaths;

fn region_of(unit: &str) -> Option<&str> {
    unit.strip_prefix("world-").filter(|r| !r.is_empty())
}

/// The part of a body Eq1 compares (the read part of a checkpoint list).
fn read_body(id: u32, body: &[u8]) -> Vec<u8> {
    if id == ID_CHECKPOINTS { read_part(body).unwrap_or_default() } else { body.to_vec() }
}

struct PathsSession {
    plan: Plan,
    items: Vec<(String, Vec<u8>)>,
}

impl Session for PathsSession {
    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        let got = self.plan.claim(file.path, c.path, c.id, c.body)?;
        let items = self.items.iter().map(|(p, b)| Item { path: p.clone(), bytes: b.clone(), stored: false }).collect();
        Some(Taken {
            claim: Claim::Decode { count: 1, items: vec![got.item], proof: got.proof, patches: vec![] },
            items,
        })
    }
}

impl Kind for RoutePaths {
    fn name(&self) -> &'static str {
        "route-paths"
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
        Scope::new(&["world-*"]).files(&["TRACKS/ROUTES*/Paths*.bin"]).chunks(Chunks::Ids(&[
            ID_TRIGGERS,
            ID_BARRIERS,
            ID_CHECKPOINTS,
        ]))
    }

    fn session<'a>(&'a self, input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        let region = region_of(input.unit).ok_or("not a world unit")?;
        let files: Vec<(&str, &[u8])> = input.files.iter().map(|f| (f.path, &f.bytes[..])).collect();
        let plan = Plan::new(region, &files);
        let items = plan.items();
        Ok(Box::new(PathsSession { plan, items }))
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
        let id = rt::last_id(&node.path).ok_or("a node without a chunk id")?;
        encode_chunk(items, &node.items, region, id, out)
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let region = region_of(input.unit).ok_or("not a world unit")?;
        let files: Vec<(&str, &[u8])> = input.files.iter().map(|f| (f.path, &f.bytes[..])).collect();
        let plan = Plan::new(region, &files);
        let mut m = BTreeMap::new();
        for f in &input.files {
            for (id, body) in top_chunks(&f.bytes) {
                let path = format!("0x80034147/0x{id:08X}");
                if let Some(c) = plan.claim(f.path, &path, id, body) {
                    // A table that is present but empty has no text of its own: the models leave it out on both sides.
                    let body = read_body(id, body);
                    if !body.is_empty() {
                        m.insert(format!("{}#{id:X}", c.item), body);
                    }
                }
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let region = region_of(unit).ok_or("not a world unit")?;
        let mut m = BTreeMap::new();
        for p in items.paths() {
            if !p.starts_with(&format!("world/{region}/routes/")) || !p.ends_with("paths.toml") {
                continue;
            }
            let bytes = items.get(&p).ok_or("item vanished")?;
            let src = std::str::from_utf8(&bytes).map_err(|_| format!("{p}: not UTF-8 text"))?;
            let paths = parse_paths(src, region).map_err(|r| format!("{p}: {} {}", r.rule.id(), r.message))?;
            for id in [ID_TRIGGERS, ID_BARRIERS, ID_CHECKPOINTS] {
                if let Some(body) = body_of(&paths, id).map(|b| read_body(id, &b)).filter(|b| !b.is_empty()) {
                    m.insert(format!("{p}#{id:X}"), body);
                }
            }
        }
        Ok(Box::new(BytesModel(m)))
    }
}

#[cfg(test)]
mod tests;
