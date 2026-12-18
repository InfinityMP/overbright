//! The roads kind, first part (docs/modding/asset-format/roads-ai.md §3.3, §3.4, §5.1, §5.2): the road networks
//! (`ob.road-net`) and the AI route files (`ob.ai-routes`) of `TRACKS/ROUTES<REGION>/` as open files.
//!
//! The route folders belong to the unit `world-<REGION>`. In it the kind decodes
//!
//! | File | Chunks | Items |
//! |---|---|---|
//! | `Paths<trk>.bin` | `0x80034147` → `0x34148` nodes, `0x34149` segments (a run of the container's first two children) | `world/<R>/routes/roads/<trk>.toml` + `.bin` |
//! | `Routes<trk>F.bin`, `…B.bin`, `RoutesFreeRoam.bin`, `RoutesAll.bin` | the whole file: `0x34121` (records with their control points), `0x34122` (junctions), `0x34123` (intersections) | `world/<R>/routes/ai/<name>.toml` + `.bin` |
//!
//! A `.bin` is a plain concatenation of fixed-size record arrays, each starting at a multiple of 256, gaps zero.
//! The route file's records and points are stored apart (the original interleaves each record with its points), the
//! junction chunk's 4-byte zero prefix is not stored; the encoder puts all of it back. The records are the original's
//! bytes (Eq2 by identity: the `u_*` fields of roads-ai.md are open and stay where they are).
//!
//! A file that does not fit (a cut-off record, other chunk ids or order, a junction prefix that is not zero, ids that
//! are not ascending, a limit of roads-ai.md §3.9 broken) is kept whole in the residual, never refused: the
//! edition becomes `custom`. A damaged *item* is refused by [`read_routes`] / [`read_road`] with the rule it breaks.
//!
//! Everything else of a Paths file (`0x3414A`, `0x3414C`, `0x3414D`), the markers files and every other file of the
//! unit are not this module's. The kind's chunk claims are listed in [`Roads::decode`] (`take`): one line per part of
//! the kind, and the rest stays residual.

use crate::digest::{Alg, Digest};
use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::text;
use crate::{Refusal, Rule};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The kind, registered in [`crate::graduate::builtin`].
pub static ROADS: Roads = Roads;

pub struct Roads;

// ---- the original's records ------------------------------------------------------------------------------------

const ROUTE_RECORD: usize = 0x8C;
const ROUTE_POINT: usize = 0x38;
const ROUTE_JUNCTION: usize = 0x20;
const ROUTE_INTERSECTION: usize = 0x114;
const ROAD_NODE: usize = 0x18;
const ROAD_SEGMENT: usize = 0xDC;
/// The junction chunk's zero prefix.
const JUNCTION_PREFIX: usize = 4;
/// Where each array of a `.bin` starts: a multiple of this.
const ARRAY_ALIGN: usize = 256;

const CH_RECORDS: u32 = 0x34121;
const CH_JUNCTIONS: u32 = 0x34122;
const CH_INTERSECTIONS: u32 = 0x34123;
const CH_PATHS: u32 = 0x8003_4147;
const CH_NODES: u32 = 0x34148;
const CH_SEGMENTS: u32 = 0x34149;

/// roads-ai.md §3.9.
const MAX_RECORDS: usize = 4096;
const MAX_RECORD_ID: u16 = 2048;
const MAX_JUNCTIONS: usize = 65_534;
const MAX_INTERSECTIONS: usize = 63;
const MAX_NET: usize = 65_535;

const AI_SCHEMA: &str = "ob.ai-routes/1.0";
const ROAD_SCHEMA: &str = "ob.road-net/1.0";
const SUPPORTED: &[text::Supported] = &[
    text::Supported { kind: "ai-routes", major: 1, minor: 0 },
    text::Supported { kind: "road-net", major: 1, minor: 0 },
];

// ---- names -----------------------------------------------------------------------------------------------------

/// What a file of a route folder is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    /// `Routes<name>.bin` of the region.
    Ai { region: String, name: String },
    /// `Paths<trk>.bin` of the region.
    Road { region: String, track: u16 },
}

/// Whether `name` is a route file's name: `<trk>F`, `<trk>B`, `FreeRoam` or `All`.
fn is_route_name(name: &str) -> bool {
    name == "FreeRoam"
        || name == "All"
        || (name.len() >= 2
            && name.len() <= 6
            && name[..name.len() - 1].bytes().all(|c| c.is_ascii_digit())
            && matches!(name.as_bytes()[name.len() - 1], b'F' | b'B'))
}

fn is_track(name: &str) -> Option<u16> {
    if name.is_empty() || name.len() > 5 || !name.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    name.parse().ok()
}

/// The kind's file at `path` (`TRACKS/ROUTESL4RA/Routes4001F.bin`), by the original's names (any case).
fn source_of(path: &str) -> Option<Source> {
    let parts: Vec<&str> = path.split('/').collect();
    let [top, dir, file] = parts[..] else { return None };
    if !top.eq_ignore_ascii_case("TRACKS") || !dir.is_ascii() || !file.is_ascii() || dir.len() <= 6 {
        return None;
    }
    let (head, region) = dir.split_at(6);
    if !head.eq_ignore_ascii_case("ROUTES") || !region.bytes().all(|c| c.is_ascii_alphanumeric()) || region.len() > 8 {
        return None;
    }
    if file.len() < 5 || !file[file.len() - 4..].eq_ignore_ascii_case(".bin") {
        return None;
    }
    let stem = &file[..file.len() - 4];
    let region = region.to_string();
    if stem.len() > 6 && stem[..6].eq_ignore_ascii_case("Routes") {
        let name = match stem[6..].to_ascii_lowercase().as_str() {
            "freeroam" => "FreeRoam".to_string(),
            "all" => "All".to_string(),
            other => other.to_ascii_uppercase(),
        };
        return is_route_name(&name).then_some(Source::Ai { region, name });
    }
    if stem.len() > 5 && stem[..5].eq_ignore_ascii_case("Paths") {
        return Some(Source::Road { region, track: is_track(&stem[5..])? });
    }
    None
}

impl Source {
    fn base(&self) -> String {
        match self {
            Source::Ai { region, name } => format!("world/{region}/routes/ai/{name}"),
            Source::Road { region, track } => format!("world/{region}/routes/roads/{track}"),
        }
    }
}

/// The source a toml item at `path` stands for (`world/L4RA/routes/ai/4001F.toml`), by the item layout of §2.
fn source_of_item(path: &str) -> Option<Source> {
    let rest = path.strip_prefix("world/")?.strip_suffix(".toml")?;
    let parts: Vec<&str> = rest.split('/').collect();
    let [region, "routes", sub, name] = parts[..] else { return None };
    if !(2..=8).contains(&region.len()) || !region.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let region = region.to_string();
    match sub {
        "ai" => is_route_name(name).then(|| Source::Ai { region, name: name.to_string() }),
        "roads" => is_track(name).map(|track| Source::Road { region, track }),
        _ => None,
    }
}

// ---- chunks ----------------------------------------------------------------------------------------------------

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// The chunks of `data[..end]` from `from` as `(offset, id, body)`: all of them, or None unless they tile
/// `from..end` exactly.
fn tile(data: &[u8], from: usize, end: usize) -> Option<Vec<(usize, u32, &[u8])>> {
    let mut at = from;
    let mut out = Vec::new();
    while at < end {
        if at + 8 > end {
            return None;
        }
        let id = u32_at(data, at);
        let size = u32_at(data, at + 4) as usize;
        let body_end = (at + 8).checked_add(size).filter(|e| *e <= end)?;
        out.push((at, id, &data[at + 8..body_end]));
        at = body_end;
    }
    Some(out)
}

/// The first `n` chunks at `from` (the rest of the level need not be well formed).
fn first_chunks(data: &[u8], from: usize, end: usize, n: usize) -> Option<Vec<(usize, u32, &[u8])>> {
    let mut at = from;
    let mut out = Vec::new();
    while out.len() < n {
        if at + 8 > end {
            return None;
        }
        let id = u32_at(data, at);
        let size = u32_at(data, at + 4) as usize;
        let body_end = (at + 8).checked_add(size).filter(|e| *e <= end)?;
        out.push((at, id, &data[at + 8..body_end]));
        at = body_end;
    }
    Some(out)
}

fn push_chunk(out: &mut Vec<u8>, id: u32, body_len: usize) {
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&(body_len as u32).to_le_bytes());
}

// ---- the arrays of a route file --------------------------------------------------------------------------------

/// The records and points of a `0x34121` body, apart: None unless the records tile the body exactly, every record
/// id is below 2048 and they ascend (`RTE.2`), and no limit of §3.8 is broken.
fn split_records(body: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let (mut records, mut points) = (Vec::new(), Vec::new());
    let (mut at, mut last, mut n) = (0usize, None::<u16>, 0usize);
    while at < body.len() {
        if at + ROUTE_RECORD > body.len() {
            return None;
        }
        let count = usize::try_from(i16::from_le_bytes([body[at + 0x34], body[at + 0x35]])).ok()?;
        let end = at + ROUTE_RECORD + count * ROUTE_POINT;
        if end > body.len() {
            return None;
        }
        let id = u16_at(body, at + 0x0A);
        if id >= MAX_RECORD_ID || last.is_some_and(|l| id <= l) {
            return None;
        }
        last = Some(id);
        n += 1;
        if n > MAX_RECORDS {
            return None;
        }
        records.extend_from_slice(&body[at..at + ROUTE_RECORD]);
        points.extend_from_slice(&body[at + ROUTE_RECORD..end]);
        at = end;
    }
    Some((records, points))
}

/// The `0x34121` body from the apart arrays (`RTE.1`, `RTE.2`).
fn join_records(records: &[u8], points: &[u8]) -> Result<Vec<u8>, Refusal> {
    let mut out = Vec::with_capacity(records.len() + points.len());
    let (mut taken, mut last) = (0usize, None::<u16>);
    for rec in records.chunks_exact(ROUTE_RECORD) {
        let count = i16::from_le_bytes([rec[0x34], rec[0x35]]);
        let count = usize::try_from(count).map_err(|_| {
            Refusal::new(Rule::Rte1, format!("a record's `point_count` is {count}")).in_field("records")
        })?;
        let end = taken + count * ROUTE_POINT;
        let Some(own) = points.get(taken..end) else {
            return Err(Refusal::new(
                Rule::Rte1,
                "the points array holds fewer points than the records' counts add up to",
            )
            .in_field("points"));
        };
        let id = u16_at(rec, 0x0A);
        if id >= MAX_RECORD_ID || last.is_some_and(|l| id <= l) {
            return Err(Refusal::new(
                Rule::Rte2,
                format!("record id {id} is not ascending or not below {MAX_RECORD_ID}"),
            )
            .in_field("records"));
        }
        last = Some(id);
        out.extend_from_slice(rec);
        out.extend_from_slice(own);
        taken = end;
    }
    if taken != points.len() {
        return Err(Refusal::new(Rule::Rte1, "the points array holds more points than the records' counts add up to")
            .in_field("points"));
    }
    Ok(out)
}

/// The apart arrays of a route file the kind takes (`records`, `points`, `junctions`, `intersections`).
type RouteArrays<'a> = (Vec<u8>, Vec<u8>, Option<&'a [u8]>, Option<&'a [u8]>);

fn route_arrays(data: &[u8]) -> Option<RouteArrays<'_>> {
    let chunks = tile(data, 0, data.len())?;
    let ids: Vec<u32> = chunks.iter().map(|c| c.1).collect();
    if !matches!(&ids[..], [CH_RECORDS] | [CH_RECORDS, CH_JUNCTIONS] | [CH_RECORDS, CH_JUNCTIONS, CH_INTERSECTIONS]) {
        return None;
    }
    let (records, points) = split_records(chunks[0].2)?;
    let junctions = match chunks.get(1) {
        Some((_, _, b)) => {
            let rest = b.get(JUNCTION_PREFIX..).filter(|_| b[..JUNCTION_PREFIX] == [0; JUNCTION_PREFIX])?;
            if rest.len() % ROUTE_JUNCTION != 0 || rest.len() / ROUTE_JUNCTION > MAX_JUNCTIONS {
                return None;
            }
            Some(rest)
        }
        None => None,
    };
    let intersections = match chunks.get(2) {
        Some((_, _, b)) => {
            if b.len() % ROUTE_INTERSECTION != 0 || b.len() / ROUTE_INTERSECTION > MAX_INTERSECTIONS {
                return None;
            }
            Some(*b)
        }
        None => None,
    };
    Some((records, points, junctions, intersections))
}

// ---- writing the items -----------------------------------------------------------------------------------------

/// One array to write: its descriptor key, layout and bytes.
pub(crate) struct Array<'a> {
    pub key: &'static str,
    pub layout: &'static str,
    pub elem: usize,
    pub bytes: &'a [u8],
}

/// The `.bin` (arrays at multiples of 256, gaps zero) and the descriptor lines of its arrays.
pub(crate) fn pack(file: &str, arrays: &[Array]) -> (Vec<u8>, String) {
    let mut bin: Vec<u8> = Vec::new();
    let mut lines = String::new();
    for a in arrays {
        bin.resize(bin.len().next_multiple_of(ARRAY_ALIGN), 0);
        let offset = bin.len();
        bin.extend_from_slice(a.bytes);
        lines.push_str(&format!(
            "{} = {{ file = \"{file}\", offset = {offset}, count = {}, layout = \"{}\", digest = \"{}\" }}\n",
            a.key,
            a.bytes.len() / a.elem,
            a.layout,
            Alg::Xxh3_128.of(a.bytes)
        ));
    }
    (bin, lines)
}

fn items_of(base: &str, toml: String, bin: Vec<u8>) -> Vec<Item> {
    vec![
        Item { path: format!("{base}.toml"), bytes: toml.into_bytes(), stored: false },
        Item { path: format!("{base}.bin"), bytes: bin, stored: true },
    ]
}

/// A Paths file's network the kind takes: where the run of its two chunks is and the items.
struct NetPlan {
    /// Offset of the `0x34148` chunk's header; the run is that chunk and the `0x34149` after it.
    at: usize,
    items: Vec<Item>,
}

fn plan_road(region: &str, track: u16, data: &[u8]) -> Option<NetPlan> {
    // One container over the whole file; its first two children are the network.
    let top = first_chunks(data, 0, data.len(), 1)?;
    let (_, CH_PATHS, body) = top[0] else { return None };
    if 8 + body.len() != data.len() {
        return None;
    }
    let kids = first_chunks(data, 8, data.len(), 2)?;
    let ((at, CH_NODES, nodes), (_, CH_SEGMENTS, segs)) = (kids[0], kids[1]) else { return None };
    if nodes.len() % ROAD_NODE != 0 || segs.len() % ROAD_SEGMENT != 0 {
        return None;
    }
    if nodes.len() / ROAD_NODE > MAX_NET || segs.len() / ROAD_SEGMENT > MAX_NET {
        return None;
    }
    let base = Source::Road { region: region.into(), track }.base();
    let (bin, lines) = pack(
        &format!("{track}.bin"),
        &[
            Array { key: "nodes", layout: "road_node", elem: ROAD_NODE, bytes: nodes },
            Array { key: "segments", layout: "road_segment", elem: ROAD_SEGMENT, bytes: segs },
        ],
    );
    let toml = format!("schema = \"{ROAD_SCHEMA}\"\nregion = \"{region}\"\ntrack = {track}\n{lines}");
    Some(NetPlan { at, items: items_of(&base, toml, bin) })
}

fn plan_ai(region: &str, name: &str, data: &[u8]) -> Option<(Vec<Item>, usize)> {
    let (records, points, junctions, intersections) = route_arrays(data)?;
    let mut arrays = vec![
        Array { key: "records", layout: "route_record", elem: ROUTE_RECORD, bytes: &records },
        Array { key: "points", layout: "route_point", elem: ROUTE_POINT, bytes: &points },
    ];
    let mut chunks = 1;
    if let Some(j) = junctions {
        arrays.push(Array { key: "junctions", layout: "route_junction", elem: ROUTE_JUNCTION, bytes: j });
        chunks += 1;
    }
    if let Some(i) = intersections {
        arrays.push(Array { key: "intersections", layout: "route_intersection", elem: ROUTE_INTERSECTION, bytes: i });
        chunks += 1;
    }
    let base = Source::Ai { region: region.into(), name: name.into() }.base();
    let (bin, lines) = pack(&format!("{name}.bin"), &arrays);
    let engine = if name == "All" { "engine_reads = false\n" } else { "" };
    let toml = format!("schema = \"{AI_SCHEMA}\"\nregion = \"{region}\"\nname = \"{name}\"\n{engine}{lines}");
    Some((items_of(&base, toml, bin), chunks))
}

// ---- reading the items (the strict reader) ---------------------------------------------------------------------

/// An array's place in the `.bin`.
pub(crate) struct Span {
    pub offset: usize,
    pub len: usize,
}

/// What a descriptor must be: `(key, layout, element size, element limit, required)`.
pub(crate) type Want = (&'static str, &'static str, usize, usize, bool);

const DESC_KEYS: &[&str] = &["file", "offset", "count", "layout", "digest"];

fn uint(v: &toml::Value, field: &str) -> Result<u64, Refusal> {
    v.as_integer()
        .and_then(|i| u64::try_from(i).ok())
        .ok_or_else(|| Refusal::new(Rule::Conv6, "a non-negative integer was expected").in_field(field))
}

/// The `.bin` next to `toml_path` and the places of the arrays `want` names in `doc`. Refuses (`RTE.1`) a wrong
/// layout, a range outside the file or over another, or a count past its limit; (`RTE.3`) a digest that differs or
/// bytes outside every array that are not zero.
pub(crate) fn read_arrays(
    doc: &toml::Table,
    toml_path: &str,
    items: &dyn ItemSet,
    want: &[Want],
) -> Result<(Vec<u8>, Vec<Option<Span>>), Refusal> {
    let dir = toml_path.rsplit_once('/').map_or("", |(d, _)| d);
    let mut bin_name: Option<String> = None;
    let mut found: Vec<Option<(Span, Option<Digest>)>> = Vec::new();
    for &(key, layout, elem, limit, required) in want {
        let Some(v) = doc.get(key) else {
            if required {
                return Err(Refusal::new(Rule::Conv5, "missing array descriptor").in_field(key));
            }
            found.push(None);
            continue;
        };
        let t =
            v.as_table().ok_or_else(|| Refusal::new(Rule::Conv6, "an array descriptor was expected").in_field(key))?;
        if let Some(k) = t.keys().find(|k| !DESC_KEYS.contains(&k.as_str())) {
            return Err(Refusal::new(Rule::Conv4, format!("unknown key `{k}`")).in_field(key));
        }
        let get = |k: &str| {
            t.get(k)
                .ok_or_else(|| Refusal::new(Rule::Conv5, format!("`{k}` is missing")).in_field(&format!("{key}.{k}")))
        };
        let file = get("file")?
            .as_str()
            .ok_or_else(|| Refusal::new(Rule::Conv6, "a string was expected").in_field(&format!("{key}.file")))?;
        if file.contains('/') || file.contains('\\') || !file.ends_with(".bin") || file.starts_with('.') {
            return Err(
                Refusal::new(Rule::Rte1, "`file` names a .bin next to the toml file").in_field(&format!("{key}.file"))
            );
        }
        match &bin_name {
            None => bin_name = Some(file.to_string()),
            Some(b) if b != file => {
                return Err(
                    Refusal::new(Rule::Rte1, "the arrays are in more than one .bin").in_field(&format!("{key}.file"))
                );
            }
            _ => {}
        }
        if get("layout")?.as_str() != Some(layout) {
            return Err(Refusal::new(Rule::Rte1, format!("`layout = \"{layout}\"` was expected"))
                .in_field(&format!("{key}.layout")));
        }
        let offset = uint(get("offset")?, &format!("{key}.offset"))?;
        let count = uint(get("count")?, &format!("{key}.count"))?;
        if offset % 16 != 0 {
            return Err(Refusal::new(Rule::Rte1, "`offset` is not a multiple of 16").in_field(&format!("{key}.offset")));
        }
        if count > limit as u64 {
            return Err(Refusal::new(Rule::Rte1, format!("{count} elements; the limit is {limit}"))
                .in_field(&format!("{key}.count")));
        }
        let digest = match t.get("digest") {
            None => None,
            Some(d) => {
                Some(Digest::parse(d.as_str().unwrap_or_default()).map_err(|r| r.in_field(&format!("{key}.digest")))?)
            }
        };
        let offset = usize::try_from(offset)
            .map_err(|_| Refusal::new(Rule::Rte1, "`offset` is too large").in_field(&format!("{key}.offset")))?;
        found.push(Some((Span { offset, len: count as usize * elem }, digest)));
    }
    let name = bin_name.ok_or_else(|| Refusal::new(Rule::Conv5, "no array descriptor"))?;
    let bin_path = if dir.is_empty() { name } else { format!("{dir}/{name}") };
    let bin = items.get(&bin_path).ok_or_else(|| Refusal::new(Rule::Rte1, format!("{bin_path} is missing")))?;
    // Every range inside the file, none over another, the digests right.
    let mut spans: Vec<(usize, usize, &str)> = Vec::new();
    for (w, f) in want.iter().zip(&found) {
        let Some((s, digest)) = f else { continue };
        let end = s.offset.checked_add(s.len).filter(|e| *e <= bin.len()).ok_or_else(|| {
            Refusal::new(Rule::Rte1, format!("`{}` runs past the end of {bin_path}", w.0)).in_field(w.0)
        })?;
        if let Some(dg) = digest
            && Alg::Xxh3_128.of(&bin[s.offset..end]) != *dg
        {
            return Err(Refusal::new(Rule::Rte3, format!("`{}`'s bytes do not match its digest", w.0)).in_field(w.0));
        }
        if s.len > 0 {
            spans.push((s.offset, end, w.0));
        }
    }
    spans.sort();
    if let Some(p) = spans.windows(2).find(|p| p[0].1 > p[1].0) {
        return Err(Refusal::new(Rule::Rte1, format!("`{}` overlaps `{}`", p[0].2, p[1].2)));
    }
    let mut at = 0;
    for (s, e, key) in &spans {
        if bin[at..*s].iter().any(|b| *b != 0) {
            return Err(Refusal::new(Rule::Rte3, format!("bytes before `{key}` that are no array's are not zero"))
                .at_offset(at as u64));
        }
        at = *e;
    }
    if bin[at..].iter().any(|b| *b != 0) {
        return Err(Refusal::new(Rule::Rte3, "bytes after the last array that are no array's are not zero")
            .at_offset(at as u64));
    }
    Ok((bin.into_owned(), found.into_iter().map(|f| f.map(|x| x.0)).collect()))
}

/// The toml item `toml_path`, parsed and checked for its schema and keys.
fn check_doc(items: &dyn ItemSet, toml_path: &str, kind: &str, allowed: &[&str]) -> Result<toml::Table, Refusal> {
    let bytes = items.get(toml_path).ok_or_else(|| Refusal::new(Rule::Rte1, "the toml item is missing"))?;
    let text = text::decode(&bytes, text::MAX_TOML_BYTES, Rule::Conv12)?;
    let doc = text::parse_toml(text)?;
    if text::check_schema(&doc, SUPPORTED)?.kind != kind {
        return Err(Refusal::new(Rule::Conv3, format!("not an ob.{kind} file")).in_field("schema"));
    }
    if let Some(k) = doc.keys().find(|k| !allowed.contains(&k.as_str()) && !["extras", "ext"].contains(&k.as_str())) {
        return Err(Refusal::new(Rule::Conv4, format!("unknown key `{k}`")));
    }
    Ok(doc)
}

fn text_is(doc: &toml::Table, key: &str, want: &str) -> Result<(), Refusal> {
    match doc.get(key) {
        Some(toml::Value::String(s)) if s == want => Ok(()),
        Some(toml::Value::String(_)) => {
            Err(Refusal::new(Rule::Rte14, format!("`{key}` differs from the file's path")).in_field(key))
        }
        Some(_) => Err(Refusal::new(Rule::Conv6, "a string was expected").in_field(key)),
        None => Err(Refusal::new(Rule::Conv5, "missing").in_field(key)),
    }
}

/// A route file's bytes, rebuilt from the items of `toml_path` (`world/<R>/routes/ai/<name>.toml`). Refuses a
/// damaged item: `RTE.1`, `RTE.2`, `RTE.3`, `RTE.14` for a `region` or `name` that differs from the path, and the
/// conventions' rules for the text.
pub fn read_routes(items: &dyn ItemSet, toml_path: &str) -> Result<Vec<u8>, Refusal> {
    read_routes_in(items, toml_path).map_err(|r| r.at_path(toml_path))
}

fn read_routes_in(items: &dyn ItemSet, toml_path: &str) -> Result<Vec<u8>, Refusal> {
    let Some(Source::Ai { region, name }) = source_of_item(toml_path) else {
        return Err(Refusal::new(Rule::Rte14, "not the path of an AI route file"));
    };
    let doc = check_doc(
        items,
        toml_path,
        "ai-routes",
        &["schema", "region", "name", "engine_reads", "records", "points", "junctions", "intersections"],
    )?;
    text_is(&doc, "region", &region)?;
    text_is(&doc, "name", &name)?;
    if doc.get("engine_reads").is_some_and(|v| !v.is_bool()) {
        return Err(Refusal::new(Rule::Conv6, "a boolean was expected").in_field("engine_reads"));
    }
    let want: [Want; 4] = [
        ("records", "route_record", ROUTE_RECORD, MAX_RECORDS, true),
        ("points", "route_point", ROUTE_POINT, (u32::MAX as usize) / ROUTE_POINT, true),
        ("junctions", "route_junction", ROUTE_JUNCTION, MAX_JUNCTIONS, false),
        ("intersections", "route_intersection", ROUTE_INTERSECTION, MAX_INTERSECTIONS, false),
    ];
    let (bin, d) = read_arrays(&doc, toml_path, items, &want)?;
    let slice = |i: usize| d[i].as_ref().map(|s| &bin[s.offset..s.offset + s.len]);
    let body = join_records(slice(0).unwrap_or_default(), slice(1).unwrap_or_default())?;
    let mut out = Vec::with_capacity(bin.len() + 64);
    push_chunk(&mut out, CH_RECORDS, body.len());
    out.extend_from_slice(&body);
    if let Some(j) = slice(2) {
        push_chunk(&mut out, CH_JUNCTIONS, JUNCTION_PREFIX + j.len());
        out.extend_from_slice(&[0; JUNCTION_PREFIX]);
        out.extend_from_slice(j);
    }
    if let Some(i) = slice(3) {
        push_chunk(&mut out, CH_INTERSECTIONS, i.len());
        out.extend_from_slice(i);
    }
    Ok(out)
}

/// A network's two chunks (`0x34148`, `0x34149`) rebuilt from the items of `toml_path`
/// (`world/<R>/routes/roads/<trk>.toml`). Refuses a damaged item as [`read_routes`] does.
pub fn read_road(items: &dyn ItemSet, toml_path: &str) -> Result<Vec<u8>, Refusal> {
    read_road_in(items, toml_path).map_err(|r| r.at_path(toml_path))
}

fn read_road_in(items: &dyn ItemSet, toml_path: &str) -> Result<Vec<u8>, Refusal> {
    let Some(Source::Road { region, track }) = source_of_item(toml_path) else {
        return Err(Refusal::new(Rule::Rte14, "not the path of a road network"));
    };
    let doc = check_doc(items, toml_path, "road-net", &["schema", "region", "track", "nodes", "segments", "paths"])?;
    text_is(&doc, "region", &region)?;
    match doc.get("track") {
        Some(v) if v.as_integer() == Some(i64::from(track)) => {}
        Some(v) if v.is_integer() => {
            return Err(Refusal::new(Rule::Rte14, "`track` differs from the file's name").in_field("track"));
        }
        Some(_) => return Err(Refusal::new(Rule::Conv6, "an integer was expected").in_field("track")),
        None => return Err(Refusal::new(Rule::Conv5, "missing").in_field("track")),
    }
    if doc.get("paths").is_some_and(|v| !matches!(v.as_str(), Some("region" | "own"))) {
        return Err(Refusal::new(Rule::Conv6, "`region` or `own` was expected").in_field("paths"));
    }
    let want: [Want; 2] =
        [("nodes", "road_node", ROAD_NODE, MAX_NET, true), ("segments", "road_segment", ROAD_SEGMENT, MAX_NET, true)];
    let (bin, d) = read_arrays(&doc, toml_path, items, &want)?;
    let slice = |i: usize| d[i].as_ref().map(|s| &bin[s.offset..s.offset + s.len]).unwrap_or_default();
    let mut out = Vec::with_capacity(bin.len() + 16);
    for (id, b) in [(CH_NODES, slice(0)), (CH_SEGMENTS, slice(1))] {
        push_chunk(&mut out, id, b.len());
        out.extend_from_slice(b);
    }
    Ok(out)
}

// ---- the kind --------------------------------------------------------------------------------------------------

/// What the kind takes of a file: its items and the run of chunks they stand for `(offset, count)`. None when the
/// file is not the kind's, does not fit, or an earlier file already made one of the items.
fn take(path: &str, bytes: &[u8], seen: &mut HashSet<String>) -> Option<(Vec<Item>, (u64, u32))> {
    let (items, run) = match source_of(path)? {
        Source::Ai { region, name } => {
            let (items, chunks) = plan_ai(&region, &name, bytes)?;
            (items, (0u64, chunks as u32))
        }
        Source::Road { region, track } => {
            let p = plan_road(&region, track, bytes)?;
            (p.items, (p.at as u64, 2u32))
        }
    };
    if items.iter().any(|i| seen.contains(&i.path)) {
        return None;
    }
    seen.extend(items.iter().map(|i| i.path.clone()));
    Some((items, run))
}

/// The model of a unit's route folder: one digest per file the kind takes, of what today's parsers make of its
/// chunks. Eq1 compares the parse of the original's bytes with the parse of the bytes the items rebuild.
struct RoadsModel(BTreeMap<String, Digest>);

impl Model for RoadsModel {
    fn hash(&self) -> Digest {
        let mut buf = Vec::new();
        for (k, d) in &self.0 {
            buf.extend_from_slice(k.as_bytes());
            buf.push(0);
            buf.extend_from_slice(d.bytes());
        }
        Alg::Xxh3_128.of(&buf)
    }
}

/// What the engine's parsers make of a route file or of a network's two chunks.
fn parsed(source: &Source, bytes: &[u8]) -> Digest {
    let text = match source {
        Source::Ai { .. } => {
            let f = ob_formats::formats::ai_routes::RouteFile::parse(bytes);
            format!("{:?}|{:?}|{:?}|{:?}", f.records, f.junctions, f.intersections, f.record_tracks)
        }
        Source::Road { .. } => format!("{:?}", ob_formats::formats::roads::RoadNet::parse(bytes)),
    };
    Alg::Xxh3_128.of(text.as_bytes())
}

/// The files the kind takes (path -> items and the run of chunks they stand for), each answered once.
struct RoadsSession {
    taken: HashMap<String, (Vec<Item>, (u64, u32))>,
}

impl Session for RoadsSession {
    fn wants(&self, file: &InputFile) -> bool {
        self.taken.contains_key(file.path)
    }

    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        let (_, (at, count)) = self.taken.get(file.path)?;
        if c.offset != *at || c.id == CH_PATHS {
            return None;
        }
        let count = *count;
        let (items, _) = self.taken.get_mut(file.path)?;
        let items = std::mem::take(items);
        let paths = items.iter().map(|i| i.path.clone()).collect();
        Some(Taken { claim: Claim::Decode { count, items: paths, proof: Proof::Bytes, patches: vec![] }, items })
    }
}

impl Kind for Roads {
    fn name(&self) -> &'static str {
        "roads"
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
        Scope::new(&["world-*"])
            .files(&["TRACKS/ROUTES*/Routes*.bin", "TRACKS/ROUTES*/Paths*.bin"])
            .chunks(Chunks::Ids(&[CH_RECORDS, CH_NODES]))
    }

    fn session<'a>(&'a self, input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        let mut seen = HashSet::new();
        let mut taken = HashMap::new();
        for f in &input.files {
            if let Some((items, run)) = take(f.path, &f.bytes, &mut seen) {
                taken.insert(f.path.to_string(), (items, run));
            }
        }
        Ok(Box::new(RoadsSession { taken }))
    }

    fn encode(
        &self,
        _unit: &str,
        items: &dyn ItemSet,
        _original: &str,
        node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        let first = node.items.first().ok_or("a decoded node without items")?;
        let bytes = match source_of_item(first) {
            Some(Source::Ai { .. }) => read_routes(items, first),
            Some(Source::Road { .. }) => read_road(items, first),
            None => return Err(format!("{first} is not an item of the roads kind")),
        }
        .map_err(|r| r.to_string())?;
        out.extend_from_slice(&bytes);
        Ok(())
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        let mut seen = HashSet::new();
        for f in &input.files {
            let Some((_, (at, count))) = take(f.path, &f.bytes, &mut seen) else { continue };
            let Some(source) = source_of(f.path) else { continue };
            let at = at as usize;
            let end = if matches!(source, Source::Ai { .. }) {
                f.bytes.len()
            } else {
                let kids = first_chunks(&f.bytes, 8, f.bytes.len(), count as usize).unwrap_or_default();
                kids.last().map_or(at, |k| k.0 + 8 + k.2.len())
            };
            m.insert(source.base(), parsed(&source, &f.bytes[at..end]));
        }
        Ok(Box::new(RoadsModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for p in items.paths() {
            let Some(source) = source_of_item(&p) else { continue };
            let bytes = match &source {
                Source::Ai { .. } => read_routes(items, &p),
                Source::Road { .. } => read_road(items, &p),
            }
            .map_err(|r| r.to_string())?;
            m.insert(source.base(), parsed(&source, &bytes));
        }
        Ok(Box::new(RoadsModel(m)))
    }
}

#[cfg(test)]
mod tests;
