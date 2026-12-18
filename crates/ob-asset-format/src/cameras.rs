//! The camera tracks, chunks `0x8003B200` (route), `0x8003B201` (generic) and `0x8003B202` (typed), as
//! `<unit>/anim/<file>.cameras.toml` (docs/modding/asset-format/animation.md §3.5, §5): kind `ob.camera-tracks`.
//!
//! One file per camera chunk. The chunk is a list of `0x3B210` groups; a group is `key`, the track count, then per
//! track a 0x20-byte header and `n` entries of 0x88 bytes. Every byte is a field of the text (the run-time link
//! words, the unread bytes and the name's stale tail included), so the encoder rebuilds the chunk exactly (`bytes`
//! proof). A chunk that breaks the layout (a stray child chunk, a count that does not fit, a name with a control
//! character or without its NUL) is not claimed and stays whole in the residual.
//!
//! The reader of the open files ([`open_groups`]) gives the engine's own [`CameraGroup`]s: it encodes the text back
//! to the chunk's bytes and runs the engine's parser on them, so the model is the one the parser gives the original
//! (Eq1). [`groups`] is what the game calls: the open items when the mounted base set holds the file as such, the
//! original file otherwise.

use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::roads_text::{self as rt, BytesModel, Tab, top_level};
use crate::text;
use crate::{Refusal, Rule};
use ob_formats::formats::bundle::Chunk;
use ob_formats::formats::camera_data::{CameraGroup, GENERIC_CAMERAS, ROUTE_CAMERAS, TYPED_CAMERAS};
use ob_formats::formats::camera_tracks::parse_camera_tracks;
use std::collections::BTreeMap;

pub const SCHEMA: &str = "ob.camera-tracks/1.";
const GROUP: u32 = 0x0003_B210;
const HEAD: usize = 8;
const TRACK: usize = 0x20;
const ENTRY: usize = 0x88;
/// The longest name (`Track 0`): 14 bytes with the NUL.
const NAME: usize = 14;
/// The item of a game file's camera chunk in a folder of the engine's reader ([`ob_core::game_fs::items_of`]).
pub const FOLDER: &str = "anim";
/// What the layer names the item: the part after `<file name>.`.
pub const REST: &str = "CAMERAS.TOML";

fn rte(rule: Rule, msg: impl Into<String>) -> Refusal {
    Refusal::new(rule, msg)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub mover: u8,
    pub blend: u8,
    pub spline: u8,
    pub u_0x03: u8,
    pub eye_space: u8,
    pub look_space: u8,
    pub avoid: [u8; 2],
    pub frozen_frame: u8,
    pub shake: u8,
    pub u_0x0a: u16,
    pub start: f32,
    pub tangent: [f32; 2],
    pub eye: [[f32; 3]; 2],
    pub look: [[f32; 3]; 2],
    pub fov: [f32; 2],
    pub params: [[f32; 2]; 4],
    pub tail: [u8; 0x18],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub u_0x00: u32,
    pub u_0x04: u32,
    pub u_0x08: u32,
    pub duration: f32,
    pub u_0x11: u8,
    pub name: String,
    /// The bytes after the name's NUL up to +0x1F.
    pub name_tail: Vec<u8>,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub key: u32,
    pub tracks: Vec<Track>,
}

/// `route`, `generic` or `typed`, with its chunk id and the most groups a manager holds.
fn kind_of(id: u32) -> Option<(&'static str, usize)> {
    match id {
        ROUTE_CAMERAS => Some(("route", 3000)),
        GENERIC_CAMERAS => Some(("generic", 256)),
        TYPED_CAMERAS => Some(("typed", 100)),
        _ => None,
    }
}

fn id_of(kind: &str) -> Option<u32> {
    [ROUTE_CAMERAS, GENERIC_CAMERAS, TYPED_CAMERAS].into_iter().find(|&i| kind_of(i).is_some_and(|k| k.0 == kind))
}

// ---- the chunk's bytes ------------------------------------------------------------------------------------------

fn f32_at(b: &[u8], at: usize) -> f32 {
    rt::f32_at(b, at)
}

fn parse_entry(e: &[u8]) -> Entry {
    let v3 = |at| [f32_at(e, at), f32_at(e, at + 4), f32_at(e, at + 8)];
    Entry {
        mover: e[0],
        blend: e[1],
        spline: e[2],
        u_0x03: e[3],
        eye_space: e[4],
        look_space: e[5],
        avoid: [e[6], e[7]],
        frozen_frame: e[8],
        shake: e[9],
        u_0x0a: rt::u16_at(e, 0x0A),
        start: f32_at(e, 0x0C),
        tangent: [f32_at(e, 0x10), f32_at(e, 0x14)],
        eye: [v3(0x18), v3(0x24)],
        look: [v3(0x30), v3(0x3C)],
        fov: [f32_at(e, 0x48), f32_at(e, 0x4C)],
        params: std::array::from_fn(|i| [f32_at(e, 0x50 + 8 * i), f32_at(e, 0x54 + 8 * i)]),
        tail: e[0x70..0x88].try_into().expect("24 bytes"),
    }
}

fn parse_group(g: &[u8]) -> Result<Group, Refusal> {
    let bad = |m: &str| rte(Rule::Rte3, format!("camera group: {m}"));
    if g.len() < HEAD {
        return Err(bad("shorter than its head"));
    }
    let (key, count) = (rt::u32_at(g, 0), rt::u32_at(g, 4) as usize);
    if count > g.len() / TRACK {
        return Err(bad("a track count the bytes cannot hold"));
    }
    let mut at = HEAD;
    let mut tracks = Vec::with_capacity(count);
    for _ in 0..count {
        let h = g.get(at..at + TRACK).ok_or_else(|| bad("a truncated track header"))?;
        let n = h[0x10] as usize;
        let body = g.get(at + TRACK..at + TRACK + n * ENTRY).ok_or_else(|| bad("truncated entries"))?;
        let field = &h[0x12..0x20];
        let nul = field.iter().position(|&b| b == 0).ok_or_else(|| bad("a name without its NUL"))?;
        if !field[..nul].iter().all(|b| (0x20..0x7F).contains(b)) {
            return Err(bad("a name with a character outside printable ASCII"));
        }
        tracks.push(Track {
            u_0x00: rt::u32_at(h, 0),
            u_0x04: rt::u32_at(h, 4),
            u_0x08: rt::u32_at(h, 8),
            duration: f32_at(h, 0x0C),
            u_0x11: h[0x11],
            name: String::from_utf8_lossy(&field[..nul]).into_owned(),
            name_tail: field[nul + 1..].to_vec(),
            entries: body.chunks_exact(ENTRY).map(parse_entry).collect(),
        });
        at += TRACK + n * ENTRY;
    }
    if at != g.len() {
        return Err(bad("bytes after the last track"));
    }
    Ok(Group { key, tracks })
}

/// The groups of a camera chunk's body (children: `0x3B210` chunks and nothing else, back to back).
pub fn parse(id: u32, body: &[u8]) -> Result<Vec<Group>, Refusal> {
    let Some((_, max)) = kind_of(id) else { return Err(rte(Rule::Rte3, "not a camera chunk")) };
    let mut out = Vec::new();
    let mut at = 0;
    while at < body.len() {
        if at + 8 > body.len() || rt::u32_at(body, at) != GROUP {
            return Err(rte(Rule::Rte3, "a child of the camera chunk is not a group"));
        }
        let size = rt::u32_at(body, at + 4) as usize;
        let g = body.get(at + 8..at + 8 + size).ok_or_else(|| rte(Rule::Rte3, "a group runs past its chunk"))?;
        out.push(parse_group(g)?);
        if out.len() > max {
            return Err(rte(Rule::Conv12, format!("over {max} groups")));
        }
        at += 8 + size;
    }
    Ok(out)
}

pub fn encode(groups: &[Group]) -> Vec<u8> {
    let mut o = Vec::new();
    for g in groups {
        let mut b = Vec::new();
        rt::put_u32(&mut b, g.key);
        rt::put_u32(&mut b, g.tracks.len() as u32);
        for t in &g.tracks {
            rt::put_u32(&mut b, t.u_0x00);
            rt::put_u32(&mut b, t.u_0x04);
            rt::put_u32(&mut b, t.u_0x08);
            rt::put_f32(&mut b, t.duration);
            b.push(t.entries.len() as u8);
            b.push(t.u_0x11);
            let mut name = t.name.as_bytes().to_vec();
            name.push(0);
            name.extend_from_slice(&t.name_tail);
            name.resize(NAME, 0);
            b.extend_from_slice(&name);
            for e in &t.entries {
                b.extend_from_slice(&[e.mover, e.blend, e.spline, e.u_0x03, e.eye_space, e.look_space]);
                b.extend_from_slice(&e.avoid);
                b.extend_from_slice(&[e.frozen_frame, e.shake]);
                rt::put_u16(&mut b, e.u_0x0a);
                rt::put_f32(&mut b, e.start);
                for v in e.tangent {
                    rt::put_f32(&mut b, v);
                }
                for p in e.eye.iter().chain(&e.look) {
                    for v in p {
                        rt::put_f32(&mut b, *v);
                    }
                }
                for v in e.fov {
                    rt::put_f32(&mut b, v);
                }
                for p in e.params {
                    for v in p {
                        rt::put_f32(&mut b, v);
                    }
                }
                b.extend_from_slice(&e.tail);
            }
        }
        rt::put_u32(&mut o, GROUP);
        rt::put_u32(&mut o, b.len() as u32);
        o.extend_from_slice(&b);
    }
    o
}

// ---- the text ---------------------------------------------------------------------------------------------------

fn hex(b: &[u8]) -> String {
    format!("hex:{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
}

pub fn cameras_text(id: u32, groups: &[Group]) -> String {
    let (kind, _) = kind_of(id).expect("a camera chunk id");
    let mut o = String::new();
    rt::line(&mut o, format_args!("schema = \"{SCHEMA}0\""));
    rt::line(&mut o, format_args!("kind = \"{kind}\""));
    for g in groups {
        o.push_str("\n[[group]]\n");
        if id == TYPED_CAMERAS {
            rt::line(&mut o, format_args!("key = {}", g.key));
        } else {
            rt::line(&mut o, format_args!("key = 0x{:08X}", g.key));
        }
        for t in &g.tracks {
            o.push_str("\n[[group.track]]\n");
            rt::line(&mut o, format_args!("name = {}", text::toml_string(&t.name)));
            rt::line(&mut o, format_args!("duration_s = {}", rt::f(t.duration)));
            for (k, v) in [("u_0x00", t.u_0x00), ("u_0x04", t.u_0x04), ("u_0x08", t.u_0x08)] {
                if v != 0 {
                    rt::line(&mut o, format_args!("{k} = 0x{v:08X}"));
                }
            }
            if t.u_0x11 != 0 {
                rt::line(&mut o, format_args!("u_0x11 = {}", t.u_0x11));
            }
            if t.name_tail.iter().any(|&b| b != 0) {
                rt::line(&mut o, format_args!("name_tail = \"{}\"", hex(&t.name_tail)));
            }
            for e in &t.entries {
                o.push_str("\n[[group.track.entry]]\n");
                rt::line(&mut o, format_args!("mover = {}", e.mover));
                for (k, v) in [("blend", e.blend), ("spline", e.spline), ("u_0x03", e.u_0x03)] {
                    if v != 0 {
                        rt::line(&mut o, format_args!("{k} = {v}"));
                    }
                }
                rt::line(&mut o, format_args!("eye_space = {}", e.eye_space));
                rt::line(&mut o, format_args!("look_space = {}", e.look_space));
                if e.avoid != [0, 0] {
                    rt::line(&mut o, format_args!("avoid = [{}, {}]", e.avoid[0], e.avoid[1]));
                }
                for (k, v) in [("frozen_frame", e.frozen_frame), ("shake", e.shake)] {
                    if v != 0 {
                        rt::line(&mut o, format_args!("{k} = {v}"));
                    }
                }
                if e.u_0x0a != 0 {
                    rt::line(&mut o, format_args!("u_0x0a = {}", e.u_0x0a));
                }
                rt::line(&mut o, format_args!("start = {}", rt::f(e.start)));
                rt::line(&mut o, format_args!("tangent = {}", rt::vec(&e.tangent)));
                let pair = |p: &[[f32; 3]; 2]| format!("[{}, {}]", rt::vec(&p[0]), rt::vec(&p[1]));
                rt::line(&mut o, format_args!("eye = {}", pair(&e.eye)));
                rt::line(&mut o, format_args!("look = {}", pair(&e.look)));
                rt::line(&mut o, format_args!("fov = {}", rt::vec(&e.fov)));
                let params: Vec<String> = e.params.iter().map(rt::vec).collect();
                rt::line(&mut o, format_args!("params = [{}]", params.join(", ")));
                if e.tail != [0; 0x18] {
                    rt::line(&mut o, format_args!("tail = \"{}\"", hex(&e.tail)));
                }
            }
        }
    }
    o
}

fn vec3_pair(t: &mut Tab, key: &'static str) -> Result<[[f32; 3]; 2], Refusal> {
    let a = t.array(key, 2)?.ok_or_else(|| rte(Rule::Conv5, format!("entry: `{key}` missing")))?;
    if a.len() != 2 {
        return Err(rte(Rule::Conv6, format!("entry: `{key}` needs two points")).in_field(key));
    }
    let mut o = [[0f32; 3]; 2];
    for (d, v) in o.iter_mut().zip(a) {
        *d = rt::floats_value::<3>(v).map_err(|r| r.in_field(key))?;
    }
    Ok(o)
}

/// Reads a camera file: its chunk id and groups (CONV.x for the text's own faults, CONV.12 past a manager's limit).
pub fn parse_text(src: &str) -> Result<(u32, Vec<Group>), Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "camera-tracks", major: 1, minor: 0 }])?;
    let mut tab = Tab::new(&doc, "camera file");
    tab.str("schema")?;
    let kind = tab.str("kind")?.ok_or_else(|| rte(Rule::Conv5, "`kind` missing"))?;
    let id = id_of(kind).ok_or_else(|| rte(Rule::Conv6, format!("`kind` {kind:?} is not route, generic or typed")))?;
    let max = kind_of(id).map_or(0, |k| k.1);
    let mut out = Vec::new();
    for g in tab.tables("group", max)? {
        let mut gt = Tab::new(g, "group");
        let key = gt.int("key", 0, i64::from(u32::MAX), None)? as u32;
        let mut tracks = Vec::new();
        for t in gt.tables("track", usize::MAX)? {
            let mut tt = Tab::new(t, "track");
            let name = tt.str("name")?.ok_or_else(|| rte(Rule::Conv5, "track: `name` missing"))?.to_string();
            if name.len() > NAME - 1 || !name.bytes().all(|b| (0x20..0x7F).contains(&b)) {
                return Err(rte(Rule::Conv6, "track: `name` is up to 13 printable ASCII characters").in_field("name"));
            }
            let duration = tt.f32("duration_s", None)?;
            let u32f = |tt: &mut Tab, k: &'static str| tt.int(k, 0, i64::from(u32::MAX), Some(0)).map(|v| v as u32);
            let (u_0x00, u_0x04, u_0x08) =
                (u32f(&mut tt, "u_0x00")?, u32f(&mut tt, "u_0x04")?, u32f(&mut tt, "u_0x08")?);
            let u_0x11 = tt.int("u_0x11", 0, 255, Some(0))? as u8;
            let tail_len = NAME - 1 - name.len();
            let mut name_tail = tt.hex("name_tail", tail_len)?.unwrap_or_default();
            name_tail.resize(tail_len, 0);
            let mut entries = Vec::new();
            for e in tt.tables("entry", 255)? {
                let mut et = Tab::new(e, "entry");
                let byte = |et: &mut Tab, k: &'static str, d: Option<i64>| et.int(k, 0, 255, d).map(|v| v as u8);
                let mover = byte(&mut et, "mover", None)?;
                let blend = byte(&mut et, "blend", Some(0))?;
                let spline = byte(&mut et, "spline", Some(0))?;
                let u_0x03 = byte(&mut et, "u_0x03", Some(0))?;
                let eye_space = byte(&mut et, "eye_space", None)?;
                let look_space = byte(&mut et, "look_space", None)?;
                let avoid = et.ints::<2>("avoid", 0, 255, Some([0, 0]))?.map(|v| v as u8);
                let frozen_frame = byte(&mut et, "frozen_frame", Some(0))?;
                let shake = byte(&mut et, "shake", Some(0))?;
                let u_0x0a = et.int("u_0x0a", 0, 65535, Some(0))? as u16;
                let start = et.f32("start", None)?;
                let tangent = et.floats::<2>("tangent", None)?;
                let eye = vec3_pair(&mut et, "eye")?;
                let look = vec3_pair(&mut et, "look")?;
                let fov = et.floats::<2>("fov", None)?;
                let pa = et.array("params", 4)?.ok_or_else(|| rte(Rule::Conv5, "entry: `params` missing"))?;
                if pa.len() != 4 {
                    return Err(rte(Rule::Conv6, "entry: `params` needs four pairs").in_field("params"));
                }
                let mut params = [[0f32; 2]; 4];
                for (d, v) in params.iter_mut().zip(pa) {
                    *d = rt::floats_value::<2>(v).map_err(|r| r.in_field("params"))?;
                }
                let tail = match et.hex("tail", 0x18)? {
                    Some(b) => b.try_into().expect("24 bytes"),
                    None => [0; 0x18],
                };
                et.finish()?;
                entries.push(Entry {
                    mover,
                    blend,
                    spline,
                    u_0x03,
                    eye_space,
                    look_space,
                    avoid,
                    frozen_frame,
                    shake,
                    u_0x0a,
                    start,
                    tangent,
                    eye,
                    look,
                    fov,
                    params,
                    tail,
                });
            }
            tt.finish()?;
            tracks.push(Track { u_0x00, u_0x04, u_0x08, duration, u_0x11, name, name_tail, entries });
        }
        gt.finish()?;
        out.push(Group { key, tracks });
    }
    tab.finish()?;
    Ok((id, out))
}

// ---- files and items --------------------------------------------------------------------------------------------

/// Whether `path` (a game file, original spelling) can hold the camera chunks: the track bundles and the
/// `InGame*.bun` files.
pub fn is_camera_file(path: &str) -> bool {
    let p: Vec<&str> = path.split('/').collect();
    match p[..] {
        [top, file] if top.eq_ignore_ascii_case("GLOBAL") => {
            let l = file.to_ascii_lowercase();
            l.starts_with("ingame") && l.ends_with(".bun")
        }
        [top, file] if top.eq_ignore_ascii_case("TRACKS") => file.to_ascii_lowercase().ends_with(".bun"),
        _ => false,
    }
}

/// The item of `file`'s camera chunk in unit `unit`: `world/<REGION>/anim/<name>.cameras.toml` or
/// `global/anim/<name>.cameras.toml`.
pub fn item_path(unit: &str, file: &str) -> Option<String> {
    let name = file.rsplit('/').next()?;
    if unit == "global" {
        return Some(format!("global/anim/{name}.cameras.toml"));
    }
    let region = unit.strip_prefix("world-").filter(|r| !r.is_empty())?;
    Some(format!("world/{region}/anim/{name}.cameras.toml"))
}

/// A claimed chunk: its item and the item's bytes. None when the file cannot hold camera chunks, the chunk is not
/// at the top level, or the body does not round-trip through its text.
pub fn claim(unit: &str, original: &str, path: &str, id: u32, body: &[u8]) -> Option<(String, Vec<u8>)> {
    if !is_camera_file(original) || kind_of(id).is_none() || path != format!("0x{id:08X}") {
        return None;
    }
    let item = item_path(unit, original)?;
    let groups = parse(id, body).ok()?;
    let src = cameras_text(id, &groups);
    let (id2, back) = parse_text(&src).ok()?;
    (id2 == id && encode(&back) == body).then(|| (item, src.into_bytes()))
}

fn chunk_bytes(id: u32, body: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
}

/// Writes the camera chunk (header and body) from the node's item.
pub fn encode_chunk(items: &dyn ItemSet, node_items: &[String], out: &mut Vec<u8>) -> Result<(), String> {
    let path = node_items.first().ok_or("a decoded node without items")?;
    let bytes = items.get(path).ok_or_else(|| format!("no item {path}"))?;
    let src = std::str::from_utf8(&bytes).map_err(|_| format!("{path}: not UTF-8 text"))?;
    let (id, groups) = parse_text(src).map_err(|r| format!("{path}: {} {}", r.rule.id(), r.message))?;
    chunk_bytes(id, &encode(&groups), out);
    Ok(())
}

/// The engine's groups of a chunk body: what the game's parser makes of it.
fn engine(id: u32, body: &[u8]) -> Vec<CameraGroup> {
    parse_camera_tracks(Chunk { id, body, offset: 8 }).unwrap_or_default()
}

/// The engine's groups from the text of a camera file.
pub fn groups_of_text(src: &str) -> Result<Vec<CameraGroup>, Refusal> {
    let (id, g) = parse_text(src)?;
    Ok(engine(id, &encode(&g)))
}

/// The groups of game file `file` (`TRACKS/L4RA.BUN`, `GLOBAL/InGameRace.bun`) in `root`, chunk `id`, read from the
/// open items of the mounted base set; None when the set holds the file in no such form (no set, a unit it did not
/// graduate, a chunk the graduation kept whole, a file replaced in the game folder, a text that does not read):
/// the game then reads the original file ([`groups`]).
pub fn open_groups(path: &std::path::Path, id: u32) -> Option<Vec<CameraGroup>> {
    let found = ob_core::game_fs::items_of(path, FOLDER);
    let (_, m) = found.iter().find(|(rest, _)| rest == REST)?;
    let src = std::str::from_utf8(m).ok()?;
    match parse_text(src) {
        Ok((got, g)) if got == id => Some(engine(id, &encode(&g))),
        Ok(_) => None,
        Err(r) => {
            log::warn!(
                "{}: the open camera file is not used ({} {}); the original file is read",
                path.display(),
                r.rule.id(),
                r.message
            );
            None
        }
    }
}

/// The camera groups of chunk `id` in game file `file` below `root`: from the open items when the mounted base set
/// holds them, else from the original's bytes (a JDLZ file unpacked, containers searched). Empty when the file or
/// the chunk is missing.
pub fn groups(root: &std::path::Path, file: &str, id: u32) -> Vec<CameraGroup> {
    if let Some(g) = open_groups(&root.join(file), id) {
        return g;
    }
    let Ok(raw) = ob_core::game_fs::read(root, file) else { return Vec::new() };
    let data = if raw.starts_with(b"JDLZ") { ob_formats::formats::jdlz::decompress(&raw).unwrap_or(raw) } else { raw };
    let mut out = Vec::new();
    let mut stack = vec![(&data[..], 0usize)];
    while let Some((d, base)) = stack.pop() {
        for c in ob_formats::formats::bundle::chunks(d, base) {
            if c.id == id {
                out.extend(parse_camera_tracks(c).unwrap_or_default());
            } else if c.id & 0x8000_0000 != 0 {
                stack.push((c.body, c.offset));
            }
        }
    }
    out
}

// ---- the kind ---------------------------------------------------------------------------------------------------

/// The kind: the camera chunks of the track bundles and the `InGame*.bun` files.
pub struct CameraTracks;
pub static CAMERA_TRACKS: CameraTracks = CameraTracks;

struct CamSession {
    unit: String,
}

impl Session for CamSession {
    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        let (item, bytes) = claim(&self.unit, file.path, c.path, c.id, c.body)?;
        Some(Taken {
            claim: Claim::Decode { count: 1, items: vec![item.clone()], proof: Proof::Bytes, patches: vec![] },
            items: vec![Item { path: item, bytes, stored: true }],
        })
    }
}

/// The model Eq1 compares: per item, the engine's groups (their `Debug` text) from the chunk's bytes.
fn model_entry(id: u32, body: &[u8]) -> Vec<u8> {
    format!("{:?}", engine(id, body)).into_bytes()
}

impl Kind for CameraTracks {
    fn name(&self) -> &'static str {
        "camera-tracks"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        5
    }

    fn version(&self) -> u32 {
        1
    }

    fn scope(&self) -> Scope {
        Scope::new(&["world-*", "global"]).files(&["TRACKS/*.BUN", "GLOBAL/InGame*.bun"]).chunks(Chunks::Ids(&[
            ROUTE_CAMERAS,
            GENERIC_CAMERAS,
            TYPED_CAMERAS,
        ]))
    }

    fn session<'a>(&'a self, input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(CamSession { unit: input.unit.to_string() }))
    }

    fn encode(
        &self,
        _unit: &str,
        items: &dyn ItemSet,
        _original: &str,
        node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        encode_chunk(items, &node.items, out)
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in input.files.iter().filter(|f| is_camera_file(f.path)) {
            for (id, body) in top_level(&f.bytes) {
                if let Some((item, _)) = claim(input.unit, f.path, &format!("0x{id:08X}"), id, body) {
                    m.insert(item, model_entry(id, body));
                }
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for p in items.paths().into_iter().filter(|p| p.ends_with(".cameras.toml")) {
            let bytes = items.get(&p).ok_or("item vanished")?;
            let src = std::str::from_utf8(&bytes).map_err(|_| format!("{p}: not UTF-8 text"))?;
            let (id, g) = parse_text(src).map_err(|r| format!("{p}: {} {}", r.rule.id(), r.message))?;
            m.insert(p, model_entry(id, &encode(&g)));
        }
        Ok(Box::new(BytesModel(m)))
    }
}

#[cfg(test)]
mod tests;
