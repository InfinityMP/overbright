//! `TrackPosMarkers<All|FreeRoam>.bin` as `world/<REGION>/routes/markers/<name>.toml`
//! (docs/modding/asset-format/roads-ai.md §3.5, §5.3): kind `ob.track-markers`, chunk `0x34146`.
//!
//! The chunk body is 8 bytes of `0x11` and then records of 0x30 bytes. Every byte is a field or a checked constant
//! (`+0x00` and `+0x04` are 11, `+0x1C` and `+0x26` are 0), so the encoder rebuilds the chunk exactly (`bytes`
//! proof). A file that breaks a constant is not claimed and stays whole in the residual.

use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::roads_text::{self as rt, Tab};
use crate::roads_text::{BytesModel, top_level};
use crate::text;
use crate::{Refusal, Rule};
use std::collections::BTreeMap;

pub const SCHEMA: &str = "ob.track-markers/1.";
pub const ID: u32 = 0x34146;
const FILL: usize = 8;
const SIZE: usize = 0x30;
const MAX: usize = 65_536;

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub name: u32,
    pub track: u16,
    pub slot: u32,
    pub position: [f32; 3],
    pub heading_bam16: u16,
    pub u_0x22: u16,
    pub u_0x28: [u8; 8],
}

fn rte(rule: Rule, msg: impl Into<String>) -> Refusal {
    Refusal::new(rule, msg)
}

/// The markers of a `0x34146` body (RTE.3 when a constant or the fill is broken or the size is no multiple).
pub fn parse(body: &[u8]) -> Result<Vec<Marker>, Refusal> {
    if body.len() < FILL || body[..FILL].iter().any(|&b| b != 0x11) || (body.len() - FILL) % SIZE != 0 {
        return Err(rte(Rule::Rte3, "the marker chunk's fill or size is wrong"));
    }
    let n = (body.len() - FILL) / SIZE;
    if n > MAX {
        return Err(rte(Rule::Conv12, "over 65,536 markers"));
    }
    body[FILL..]
        .chunks_exact(SIZE)
        .enumerate()
        .map(|(i, r)| {
            if rt::u32_at(r, 0) != 11 || rt::u32_at(r, 4) != 11 || rt::u32_at(r, 0x1C) != 0 || rt::u16_at(r, 0x26) != 0
            {
                return Err(rte(Rule::Rte3, format!("marker {i} breaks a checked constant")));
            }
            Ok(Marker {
                name: rt::u32_at(r, 8),
                track: rt::u16_at(r, 0x24),
                slot: rt::u32_at(r, 0xC),
                position: [rt::f32_at(r, 0x10), rt::f32_at(r, 0x14), rt::f32_at(r, 0x18)],
                heading_bam16: rt::u16_at(r, 0x20),
                u_0x22: rt::u16_at(r, 0x22),
                u_0x28: r[0x28..0x30].try_into().expect("8 bytes"),
            })
        })
        .collect()
}

pub fn encode(list: &[Marker]) -> Vec<u8> {
    let mut o = vec![0x11u8; FILL];
    for m in list {
        rt::put_u32(&mut o, 11);
        rt::put_u32(&mut o, 11);
        rt::put_u32(&mut o, m.name);
        rt::put_u32(&mut o, m.slot);
        for v in m.position {
            rt::put_f32(&mut o, v);
        }
        rt::put_u32(&mut o, 0);
        rt::put_u16(&mut o, m.heading_bam16);
        rt::put_u16(&mut o, m.u_0x22);
        rt::put_u16(&mut o, m.track);
        rt::put_u16(&mut o, 0);
        o.extend_from_slice(&m.u_0x28);
    }
    o
}

pub fn markers_text(region: &str, name: &str, list: &[Marker]) -> String {
    let mut o = String::new();
    rt::line(&mut o, format_args!("schema = \"{SCHEMA}0\""));
    rt::line(&mut o, format_args!("region = {}", text::toml_string(region)));
    rt::line(&mut o, format_args!("name = {}", text::toml_string(name)));
    for m in list {
        o.push_str("\n[[marker]]\n");
        rt::line(&mut o, format_args!("name = {}", rt::name_text(m.name)));
        rt::line(&mut o, format_args!("track = {}", m.track));
        if m.slot != 0 {
            rt::line(&mut o, format_args!("slot = {}", m.slot));
        }
        rt::line(&mut o, format_args!("position = {}", rt::vec(&m.position)));
        if m.heading_bam16 != 0 {
            rt::line(&mut o, format_args!("heading_bam16 = {}", m.heading_bam16));
        }
        if m.u_0x22 != 0 {
            rt::line(&mut o, format_args!("u_0x22 = {}", m.u_0x22));
        }
        if m.u_0x28 != [0; 8] {
            let hex: String = m.u_0x28.iter().map(|b| format!("{b:02x}")).collect();
            rt::line(&mut o, format_args!("u_0x28 = \"hex:{hex}\""));
        }
    }
    o
}

/// Reads a markers file of `region` / `name` (RTE.14 when they differ from the arguments).
pub fn parse_text(src: &str, region: &str, name: &str) -> Result<Vec<Marker>, Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "track-markers", major: 1, minor: 0 }])?;
    let mut tab = Tab::new(&doc, "markers file");
    tab.str("schema")?;
    for (key, want) in [("region", region), ("name", name)] {
        let got = tab.str(key)?.ok_or_else(|| rte(Rule::Conv5, format!("`{key}` missing")))?;
        if got != want {
            return Err(rte(Rule::Rte14, format!("{key} {got:?} in the file of {want:?}")));
        }
    }
    let mut out = Vec::new();
    for t in tab.tables("marker", MAX)? {
        let mut m = Tab::new(t, "marker");
        let name = m.name("name")?.ok_or_else(|| rte(Rule::Conv5, "marker: `name` missing"))?;
        let track = m.int("track", 0, 65535, None)? as u16;
        let slot = m.int("slot", 0, i64::from(u32::MAX), Some(0))? as u32;
        let position = m.floats::<3>("position", None)?;
        let heading_bam16 = m.int("heading_bam16", 0, 65535, Some(0))? as u16;
        let u_0x22 = m.int("u_0x22", 0, 65535, Some(0))? as u16;
        let u_0x28 = match m.hex("u_0x28", 8)? {
            Some(b) => b.try_into().expect("8 bytes"),
            None => [0; 8],
        };
        m.finish()?;
        out.push(Marker { name, track, slot, position, heading_bam16, u_0x22, u_0x28 });
    }
    tab.finish()?;
    Ok(out)
}

/// `(region, name)` of `TRACKS/ROUTES<R>/TrackPosMarkers<All|FreeRoam>.bin`.
pub fn markers_file(original: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = original.split('/').collect();
    if parts.len() != 3 || !parts[0].eq_ignore_ascii_case("TRACKS") || parts[1].len() <= 6 {
        return None;
    }
    if !parts[1][..6].eq_ignore_ascii_case("ROUTES") {
        return None;
    }
    let file = parts[2].to_ascii_lowercase();
    let name = match file.as_str() {
        "trackposmarkersall.bin" => "All",
        "trackposmarkersfreeroam.bin" => "FreeRoam",
        _ => return None,
    };
    Some((parts[1][6..].to_string(), name.to_string()))
}

pub fn item_path(region: &str, name: &str) -> String {
    format!("world/{region}/routes/markers/{name}.toml")
}

/// A claimed chunk: its item and the item's bytes. None when the file is not a markers file, the chunk is not
/// `0x34146` at the top level, or the body does not round-trip through its text.
pub fn claim(original: &str, path: &str, id: u32, body: &[u8]) -> Option<(String, Vec<u8>)> {
    let (region, name) = markers_file(original)?;
    if id != ID || path != format!("0x{ID:08X}") {
        return None;
    }
    let list = parse(body).ok()?;
    let src = markers_text(&region, &name, &list);
    (encode(&parse_text(&src, &region, &name).ok()?) == body).then(|| (item_path(&region, &name), src.into_bytes()))
}

/// Writes chunk `0x34146` (header and body) from the node's item.
pub fn encode_chunk(items: &dyn ItemSet, node_items: &[String], out: &mut Vec<u8>) -> Result<(), String> {
    let path = node_items.first().ok_or("a decoded node without items")?;
    let bytes = items.get(path).ok_or_else(|| format!("no item {path}"))?;
    let src = std::str::from_utf8(&bytes).map_err(|_| format!("{path}: not UTF-8 text"))?;
    // `world/<REGION>/routes/markers/<name>.toml`
    let mut p = path.split('/');
    let (region, name) = (p.nth(1).unwrap_or(""), p.nth(2).unwrap_or("").trim_end_matches(".toml"));
    let list = parse_text(src, region, name).map_err(|r| format!("{path}: {} {}", r.rule.id(), r.message))?;
    let body = encode(&list);
    out.extend_from_slice(&ID.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    Ok(())
}

/// The kind: the track position markers of a region's route folder.
pub struct TrackMarkers;
pub static TRACK_MARKERS: TrackMarkers = TrackMarkers;

struct MarkersSession;

impl Session for MarkersSession {
    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        let (item, bytes) = claim(file.path, c.path, c.id, c.body)?;
        Some(Taken {
            claim: Claim::Decode { count: 1, items: vec![item.clone()], proof: Proof::Bytes, patches: vec![] },
            items: vec![Item { path: item, bytes, stored: false }],
        })
    }
}

impl Kind for TrackMarkers {
    fn name(&self) -> &'static str {
        "track-markers"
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
        Scope::new(&["world-*"]).files(&["TRACKS/ROUTES*/TrackPosMarkers*.bin"]).chunks(Chunks::Ids(&[ID]))
    }

    fn session<'a>(&'a self, _input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(MarkersSession))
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
        for f in &input.files {
            for (id, body) in top_level(&f.bytes) {
                if let Some((item, _)) = claim(f.path, &format!("0x{id:08X}"), id, body) {
                    m.insert(item, body.to_vec());
                }
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for p in items.paths() {
            let Some(rest) = p.strip_prefix("world/").and_then(|r| r.split_once("/routes/markers/")) else { continue };
            let (region, name) = (rest.0, rest.1.trim_end_matches(".toml"));
            let bytes = items.get(&p).ok_or("item vanished")?;
            let src = std::str::from_utf8(&bytes).map_err(|_| format!("{p}: not UTF-8 text"))?;
            let list = parse_text(src, region, name).map_err(|r| format!("{p}: {} {}", r.rule.id(), r.message))?;
            m.insert(p, encode(&list));
        }
        Ok(Box::new(BytesModel(m)))
    }
}

#[cfg(test)]
mod tests;
