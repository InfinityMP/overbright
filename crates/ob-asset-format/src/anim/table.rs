//! Which scenes the game may pick for a race start and an ending: kind `scene-table` (animation.md §3.8). Chunk
//! `0x37070` of `GLOBAL/InGameCommon.bun` is `global/anim/InGameCommon.bun.scene-table.toml` (`ob.scene-table/1.0`).
//! Every byte is a field of the text or a free place, which is zero; a chunk with anything else stays whole.

use super::banks::utf8;
use super::merge::List;
use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::region_items as ri;
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::roads_text::{self as rt, BytesModel, Tab, line, u16_at, u32_at};
use crate::text::{self, Supported};
use crate::{Refusal, Rule};
use ob_formats::formats::bundle;
use ob_formats::formats::hash::bin_hash;
use std::collections::BTreeMap;
use std::path::Path;

const TABLE: u32 = 0x0003_7070;
pub(crate) const REST: &str = "TABLE.TOML";
const ITEM: &str = "global/anim/InGameCommon.bun.scene-table.toml";
const FILE: &str = "GLOBAL/InGameCommon.bun";
const LEN: usize = 0xEBC;

/// A list of the table: where its count and its records are, how long a record is and how many fit.
struct Place {
    key: &'static str,
    count: usize,
    at: usize,
    size: usize,
    cap: usize,
}

const RACE: Place = Place { key: "race_start", count: 0, at: 0x1C, size: 12, cap: 48 };
const ENDING: Place = Place { key: "ending", count: 4, at: 0x25C, size: 8, cap: 8 };
const THIRD: Place = Place { key: "u_list_0x29c", count: 8, at: 0x29C, size: 16, cap: 2 };
const MULTI: Place = Place { key: "multiplayer_start", count: 0xC, at: 0x2BC, size: 20, cap: 8 };
const SHOP: Place = Place { key: "shop", count: 0x10, at: 0x35C, size: 8, cap: 4 };
const TRACKS: [Place; 2] = [
    Place { key: "track_list", count: 0x14, at: 0x37C, size: 12, cap: 120 },
    Place { key: "track_list", count: 0x18, at: 0x91C, size: 12, cap: 120 },
];

/// A cell of a record: its key, its place and how it is written.
#[derive(Clone, Copy)]
enum Cell {
    Scene,
    U8(&'static str, usize),
    U16(&'static str, usize),
    U32(&'static str, usize),
    /// Six bytes, as a list: one per grid slot.
    Six(&'static str, usize),
    /// Bytes left out when zero: where and how many.
    Rest(usize, usize),
}
use Cell::*;

/// The cells of each list's records.
fn cells(key: &str) -> &'static [Cell] {
    match key {
        "race_start" => {
            &[Scene, U8("variant", 4), U8("flags", 5), U8("min_racers", 6), U8("max_racers", 7), U8("start_kind", 8)]
        }
        "multiplayer_start" => &[
            Scene,
            U8("variant", 4),
            U8("flags", 5),
            U8("min_racers", 6),
            U8("max_racers", 7),
            U8("start_kind", 8),
            Six("slot_cars", 12),
            Rest(18, 2),
        ],
        "track_list" => {
            &[U16("track", 0), U16("scene_mask", 2), U32("entries_low", 4), U16("entries_high", 8), U16("endings", 10)]
        }
        // 0x436C3F: 16 bytes apart, the track number compared at +6 (0x436C65). No call of 0x436840 asks for it (case 2).
        "u_list_0x29c" => &[Scene, U8("variant", 4), U8("flags", 5), U16("track", 6), Rest(8, 8)],
        // 0x436840 case 4: +6 & 1 for a shop's entry, & 2 for its exit.
        "shop" => &[Scene, U8("variant", 4), U8("flags", 5), U8("sides", 6), Rest(7, 1)],
        _ => &[Scene, U8("variant", 4), U8("flags", 5), Rest(6, 2)],
    }
}

/// The scenes whose names the table's hashes are written as.
fn scene_name(h: u32) -> Option<String> {
    let numbered = (1..=40).flat_map(|n| ["IntroNis", "EndingNis"].map(|p| format!("{p}{n:02}")));
    let others = ["ShopEnter1", "ShopExit1", "CareerNis1", "DynoEnter", "DynoExit", "DemoFlyIn"].map(String::from);
    numbered.chain(others).find(|n| bin_hash(n) == h)
}

fn cell_text(c: Cell, r: &[u8]) -> Option<String> {
    Some(match c {
        Scene => {
            let h = u32_at(r, 0);
            format!("scene = \"scene:{}\"", scene_name(h).unwrap_or_else(|| crate::names::format_hash32(h)))
        }
        U8("flags", at) => format!("flags = 0x{:02X}", r[at]),
        U8("variant", 4) if r[4] == 0 && r.len() == 20 => return None,
        U8(k, at) => format!("{k} = {}", r[at]),
        U16(k @ "track", at) => format!("{k} = {}", u16_at(r, at)),
        U16(k, at) => format!("{k} = 0x{:04X}", u16_at(r, at)),
        U32(k, at) => format!("{k} = 0x{:08X}", u32_at(r, at)),
        Six(k, at) => format!("{k} = {:?}", &r[at..at + 6]),
        Rest(at, n) if r[at..at + n].iter().all(|&b| b == 0) => return None,
        Rest(at, n) => format!("rest = \"{}\"", crate::cars::hex(&r[at..at + n])),
    })
}

fn put_cell(c: Cell, t: &mut Tab<'_>, r: &mut [u8]) -> Result<(), Refusal> {
    match c {
        Scene => {
            let s = t.str("scene")?.ok_or_else(|| ri::missing("entry", "scene"))?;
            let name = s.strip_prefix("scene:").ok_or_else(|| {
                Refusal::new(Rule::Conv6, "`scene:<name or hash>` was expected").in_field("scene")
            })?;
            r[..4].copy_from_slice(&rt::nameref(name)?.to_le_bytes());
        }
        U8(k, at) => {
            let default = (k == "variant" && r.len() == 20).then_some(0);
            r[at] = t.int(k, 0, 255, default)? as u8;
        }
        U16(k, at) => r[at..at + 2].copy_from_slice(&(t.int(k, 0, 65535, None)? as u16).to_le_bytes()),
        U32(k, at) => r[at..at + 4].copy_from_slice(&ri::u32_field(t, k, None)?.to_le_bytes()),
        Six(k, at) => r[at..at + 6].copy_from_slice(&t.ints::<6>(k, 0, 255, None)?.map(|v| v as u8)),
        Rest(at, n) => {
            if let Some(b) = t.hex("rest", n)? {
                r[at..at + n].copy_from_slice(&b);
            }
        }
    }
    Ok(())
}

fn records<'a>(b: &'a [u8], p: &Place) -> Option<Vec<&'a [u8]>> {
    let n = u32_at(b, p.count) as usize;
    (n <= p.cap).then(|| (0..n).map(|k| &b[p.at + k * p.size..p.at + (k + 1) * p.size]).collect())
}

fn write(b: &[u8]) -> Option<String> {
    if b.len() != LEN {
        return None;
    }
    let mut o = String::from("schema = \"ob.scene-table/1.0\"\n");
    let inline = |key: &str, r: &[u8]| cells(key).iter().filter_map(|&c| cell_text(c, r)).collect::<Vec<_>>();
    o.push_str("track_list = [\n");
    for p in &TRACKS {
        o.push_str("  [\n");
        for r in records(b, p)? {
            line(&mut o, format_args!("    {{ {} }},", inline(p.key, r).join(", ")));
        }
        o.push_str("  ],\n");
    }
    o.push_str("]\n");
    let lists = [RACE, ENDING, THIRD, MULTI, SHOP];
    for p in &lists {
        if records(b, p)?.is_empty() {
            line(&mut o, format_args!("{} = []", p.key));
        }
    }
    for p in &lists {
        for r in records(b, p)? {
            line(&mut o, format_args!("\n[[{}]]\n{}", p.key, inline(p.key, r).join("\n")));
        }
    }
    Some(o)
}

/// Reads a whole scene table (`ob.scene-table/1.0`) as the chunk's body, which [`crate`]'s callers parse as the game
/// does.
pub fn parse(doc: &toml::Table) -> Result<Vec<u8>, Refusal> {
    text::check_schema(doc, &[Supported { kind: "scene-table", major: 1, minor: 0 }])?;
    let mut t = Tab::new(doc, "scene table");
    t.str("schema")?;
    let mut b = vec![0u8; LEN];
    let mut put = |p: &Place, rows: Vec<&toml::Table>| -> Result<(), Refusal> {
        if rows.len() > p.cap {
            return Err(Refusal::new(Rule::Conv12, format!("{} entries, at most {}", rows.len(), p.cap)).in_field(p.key));
        }
        b[p.count..p.count + 4].copy_from_slice(&(rows.len() as u32).to_le_bytes());
        for (k, r) in rows.into_iter().enumerate() {
            let mut r = Tab::new(r, p.key);
            for &c in cells(p.key) {
                put_cell(c, &mut r, &mut b[p.at + k * p.size..p.at + (k + 1) * p.size])?;
            }
            r.finish()?;
        }
        Ok(())
    };
    for p in [RACE, ENDING, THIRD, MULTI, SHOP] {
        // The two lists the game does not read may be missing.
        if !t.has(p.key) && p.key != THIRD.key && p.key != SHOP.key {
            return Err(ri::missing("scene table", p.key));
        }
        put(&p, t.tables(p.key, 4096)?)?;
    }
    let lists = t.array("track_list", 2)?.filter(|a| a.len() == 2);
    let lists = lists.ok_or_else(|| ri::missing("scene table", "track_list (two lists)"))?;
    for (p, l) in TRACKS.iter().zip(lists) {
        let rows = l.as_array().and_then(|a| a.iter().map(|v| v.as_table()).collect::<Option<Vec<_>>>());
        put(p, rows.ok_or_else(|| Refusal::new(Rule::Conv6, "a list of tables was expected").in_field("track_list"))?)?;
    }
    t.finish()?;
    Ok(b)
}

fn parse_src(src: &str) -> Result<Vec<u8>, Refusal> {
    parse(&text::parse_toml(src)?)
}

/// The table's text, when the body comes back from it byte for byte.
fn plan(b: &[u8]) -> Option<String> {
    let t = write(b)?;
    (parse_src(&t).ok()? == b).then_some(t)
}

pub(crate) fn items_of_file(path: &str) -> Vec<(&'static str, String)> {
    if path.eq_ignore_ascii_case(FILE) { vec![(REST, ITEM.to_string())] } else { Vec::new() }
}

pub struct SceneTable;

pub static SCENE_TABLE: SceneTable = SceneTable;

struct Sess(bool);

impl Session for Sess {
    fn claim(&mut self, _file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        // The game reads the first one.
        if std::mem::replace(&mut self.0, true) {
            return None;
        }
        let bytes = plan(c.body)?.into_bytes();
        Some(Taken {
            claim: Claim::Decode { count: 1, items: vec![ITEM.into()], proof: Proof::Bytes, patches: vec![] },
            items: vec![Item { path: ITEM.into(), bytes, stored: true }],
        })
    }
}

impl Kind for SceneTable {
    fn name(&self) -> &'static str {
        "scene-table"
    }

    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        10
    }

    fn version(&self) -> u32 {
        1
    }

    fn scope(&self) -> Scope {
        Scope::new(&["global"]).files(&[FILE]).chunks(Chunks::Ids(&[TABLE]))
    }

    fn session<'a>(&'a self, _input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(Sess(false)))
    }

    fn encode(&self, _unit: &str, items: &dyn ItemSet, _original: &str, _node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        let b = items.get(ITEM).ok_or_else(|| format!("no item {ITEM}"))?;
        let body = parse_src(utf8(ITEM, &b)?).map_err(|r| format!("{ITEM}: {r}"))?;
        ri::put_chunk(TABLE, &body, out);
        Ok(())
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in input.files.iter().filter(|f| f.path.eq_ignore_ascii_case(FILE)) {
            if let Some(b) = chunk_of(&f.bytes).filter(|b| plan(b).is_some()) {
                m.insert(ITEM.to_string(), b);
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        if let Some(b) = items.get(ITEM) {
            m.insert(ITEM.to_string(), parse_src(utf8(ITEM, &b)?).map_err(|r| format!("{ITEM}: {r}"))?);
        }
        Ok(Box::new(BytesModel(m)))
    }
}

// ---- the game's reader ------------------------------------------------------------------------------------------

/// The first 0x37070 chunk's body in a file's bytes (packed or not).
fn chunk_of(file: &[u8]) -> Option<Vec<u8>> {
    let unpacked = file.starts_with(b"JDLZ").then(|| ob_formats::formats::jdlz::decompress(file).ok()).flatten();
    let mut found = None;
    bundle::walk(bundle::chunks(unpacked.as_deref().unwrap_or(file), 0), &mut |c| {
        if c.id == TABLE && found.is_none() {
            found = Some(c.body.to_vec());
        }
    });
    found
}

/// The table's body from the game file at `path` (`GLOBAL/InGameCommon.bun`): built from the open file where the
/// mounted base set holds it, else the original's.
pub fn load(path: &Path) -> Result<Vec<u8>, String> {
    if let Some(b) = ri::open(path, super::SCENE_FOLDER, REST, parse_src) {
        return Ok(b);
    }
    let file = ob_core::game_fs::read_file(path).map_err(|e| format!("InGameCommon.bun: {e}"))?;
    chunk_of(&file).ok_or_else(|| "no NIS table (0x37070)".into())
}

/// The table's file: the open item, else the original's in the same form.
pub fn table_text(path: &Path) -> Option<String> {
    let original = || plan(&chunk_of(&ob_core::game_fs::read_file(path).ok()?)?);
    super::scene::item_text(path, REST).or_else(original)
}

pub const TABLE_LISTS: &[List] = &[
    List::of("race_start"),
    List::of("ending"),
    List::of("u_list_0x29c"),
    List::of("multiplayer_start"),
    List::of("shop"),
    List { key: "track_list", add: false, disable: false, nested: true },
];
