//! What the region kinds that write one text per game file share (`smackables`, `world_anims`): a [`Part`] is the set
//! of chunk ids of a region's track or stream file that one item holds. The item is written only when **every** chunk
//! of the part in the file reads and rebuilds byte for byte; a file with one odd chunk keeps all of them whole, so an
//! item is always the whole of its file's chunks. A decoded node names its item and `#<k>`, the chunk's number among
//! the file's chunks of its id.

use crate::digest::{Alg, Digest};
use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::roads_text::{self as rt, BytesModel};
use crate::{Refusal, Rule};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The alignment fill of the original's files.
pub(crate) const FILL: u8 = 0x11;

/// One chunk of a game file: its id, the file offset of its header and its body.
pub(crate) struct Raw<'a> {
    pub id: u32,
    pub at: u64,
    pub body: &'a [u8],
}

impl<'a> Raw<'a> {
    /// The data after the fill up to the next 16-byte boundary of the file (the loader's `(header + 0x17) & ~0xF`);
    /// None when the fill is not the original's `0x11`.
    pub fn aligned(&self) -> Option<&'a [u8]> {
        let pad = fill_at(self.at);
        let (f, rest) = (self.body.get(..pad)?, self.body.get(pad..)?);
        f.iter().all(|&b| b == FILL).then_some(rest)
    }

    /// The chunk as the engine's parsers take it.
    pub fn chunk(&self) -> ob_formats::formats::bundle::Chunk<'a> {
        ob_formats::formats::bundle::Chunk { id: self.id, body: self.body, offset: self.at as usize + 8 }
    }
}

/// The fill in the body of a chunk whose header is at file offset `at`.
pub(crate) fn fill_at(at: u64) -> usize {
    ((16 - (at + 8) % 16) % 16) as usize
}

/// The chunk `id` at file offset `at` with `data` behind the fill.
pub(crate) fn put_aligned(id: u32, at: u64, data: &[u8], out: &mut Vec<u8>) {
    let pad = fill_at(at);
    rt::put_u32(out, id);
    rt::put_u32(out, (pad + data.len()) as u32);
    out.resize(out.len() + pad, FILL);
    out.extend_from_slice(data);
}

/// The chunk `id` with `body` as it is.
pub(crate) fn put_chunk(id: u32, body: &[u8], out: &mut Vec<u8>) {
    rt::put_u32(out, id);
    rt::put_u32(out, body.len() as u32);
    out.extend_from_slice(body);
}

/// The top-level chunks of `file` whose id is in `ids`, in file order.
pub(crate) fn chunks_of<'a>(file: &'a [u8], ids: &[u32]) -> Vec<Raw<'a>> {
    chunks_at(file, 0, ids)
}

fn chunks_at<'a>(bytes: &'a [u8], from: usize, ids: &[u32]) -> Vec<Raw<'a>> {
    let (mut v, mut at) = (Vec::new(), from);
    for (id, body) in rt::top_level(bytes) {
        if ids.contains(&id) {
            v.push(Raw { id, at: at as u64, body });
        }
        at += 8 + body.len();
    }
    v
}

/// What one item holds and how it is read and written.
pub(crate) struct Part {
    /// The item's file name (`props.toml`).
    pub file: &'static str,
    /// What the layer names it (upper case).
    pub rest: &'static str,
    /// The chunks are the stream file's (`TRACKS/STREAM<R>.BUN`), else the track file's.
    pub stream: bool,
    pub ids: &'static [u32],
    /// The top-level container the chunks stand in; 0: they are top-level chunks themselves.
    pub container: u32,
    /// The text of the file's chunks of the part (never empty); None when a byte of any of them has no field.
    pub text: fn(&[Raw]) -> Option<String>,
    /// Chunk number `k` of id `id`, whole (header included), for the file offset `at`.
    pub encode: fn(&str, u32, usize, u64, &mut Vec<u8>) -> Result<(), Refusal>,
    /// What the engine's parsers make of the original's chunks, and the same of the text (Eq1).
    pub original_model: fn(&[Raw]) -> String,
    pub open_model: fn(&str) -> Result<String, Refusal>,
}

impl Part {
    /// The part's chunks of `file`, in file order, with their offsets in the file.
    pub fn chunks<'a>(&self, file: &'a [u8]) -> Vec<Raw<'a>> {
        if self.container == 0 {
            return chunks_of(file, self.ids);
        }
        let inside = |c: Raw<'a>| chunks_at(c.body, c.at as usize + 8, self.ids);
        chunks_of(file, &[self.container]).into_iter().flat_map(inside).collect()
    }

    fn item(&self, region: &str) -> String {
        format!("world/{region}/{}", self.file)
    }

    /// The item's text, when every chunk comes back from it byte for byte.
    fn plan(&self, chunks: &[Raw]) -> Option<String> {
        if chunks.is_empty() {
            return None;
        }
        let src = (self.text)(chunks)?;
        let mut seen: HashMap<u32, usize> = HashMap::new();
        for c in chunks {
            let k = seen.entry(c.id).or_default();
            let mut o = Vec::with_capacity(c.body.len() + 8);
            (self.encode)(&src, c.id, *k, c.at, &mut o).ok()?;
            if o.get(8..)? != c.body {
                return None;
            }
            *k += 1;
        }
        Some(src)
    }
}

/// The region of a track (`TRACKS/L4RA.BUN`, false) or stream file (`TRACKS/STREAML4RA.BUN`, true).
fn region_file(path: &str) -> Option<(&str, bool)> {
    let (dir, file) = path.rsplit_once('/')?;
    let stem = file.len().checked_sub(4).filter(|&n| file.is_char_boundary(n))?;
    if !dir.eq_ignore_ascii_case("TRACKS") || !file[stem..].eq_ignore_ascii_case(".bun") {
        return None;
    }
    let stem = &file[..stem];
    Some(match stem.get(..6) {
        Some(s) if stem.len() > 6 && s.eq_ignore_ascii_case("STREAM") => (&stem[6..], true),
        _ => (stem, false),
    })
}

/// A kind made of parts.
pub(crate) struct RegionKind {
    pub name: &'static str,
    pub epoch: u32,
    pub ids: &'static [u32],
    pub parts: &'static [Part],
}

impl RegionKind {
    /// The items a game file's chunks are written to, as `(what the layer names it, item path)`.
    pub fn items_of_file(&self, path: &str) -> Vec<(&'static str, String)> {
        let Some((region, stream)) = region_file(path) else { return Vec::new() };
        self.parts.iter().filter(|p| p.stream == stream).map(|p| (p.rest, p.item(region))).collect()
    }

    fn part(&self, id: u32) -> Option<&'static Part> {
        self.parts.iter().find(|p| p.ids.contains(&id))
    }

    /// The text and the chunks' places, by part, of one file.
    fn plans(&self, file: &InputFile, stream: bool) -> Vec<Plan> {
        self.parts
            .iter()
            .filter(|p| p.stream == stream)
            .filter_map(|part| {
                let chunks = part.chunks(&file.bytes);
                let text = part.plan(&chunks)?;
                Some(Plan { part, text: text.into_bytes(), at: chunks.iter().map(|c| (c.id, c.at)).collect() })
            })
            .collect()
    }
}

/// What a file's chunks of one part read as: the item's text and each chunk's id and file offset.
struct Plan {
    part: &'static Part,
    text: Vec<u8>,
    at: Vec<(u32, u64)>,
}

struct Sess<'k> {
    kind: &'k RegionKind,
    region: String,
    plans: HashMap<String, Vec<Plan>>,
}

impl Session for Sess<'_> {
    fn wants(&self, file: &InputFile) -> bool {
        region_file(file.path).is_some_and(|(r, _)| r == self.region)
    }

    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        // A chunk at the part's place only: at the top level, or directly in the part's container (a repeated id's
        // path ends in `#n`).
        let depth = usize::from(self.kind.part(c.id)?.container != 0);
        if c.path.matches('/').count() != depth {
            return None;
        }
        let (region, stream) = region_file(file.path).filter(|(r, _)| *r == self.region)?;
        if !self.plans.contains_key(file.path) {
            self.plans.insert(file.path.to_string(), self.kind.plans(file, stream));
        }
        let plan = self.plans[file.path].iter().find(|p| p.part.ids.contains(&c.id))?;
        let n = plan.at.iter().position(|&a| a == (c.id, c.offset))?;
        let k = plan.at[..n].iter().filter(|a| a.0 == c.id).count();
        let item = plan.part.item(region);
        let items = match n {
            0 => vec![Item { path: item.clone(), bytes: plan.text.clone(), stored: true }],
            _ => Vec::new(),
        };
        Some(Taken {
            claim: Claim::Decode { count: 1, items: vec![item, format!("#{k}")], proof: Proof::Bytes, patches: vec![] },
            items,
        })
    }
}

fn refused(path: &str, r: &Refusal) -> String {
    format!("{path}: {} {}", r.rule.id(), r.message)
}

fn utf8<'a>(path: &str, b: &'a [u8]) -> Result<&'a str, String> {
    std::str::from_utf8(b).map_err(|_| format!("{path}: not UTF-8 text"))
}

impl Kind for RegionKind {
    fn name(&self) -> &'static str {
        self.name
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        self.epoch
    }

    fn version(&self) -> u32 {
        1
    }

    fn scope(&self) -> Scope {
        Scope::new(&["world-*"]).files(&["TRACKS/*.BUN"]).chunks(Chunks::Ids(self.ids))
    }

    fn session<'a>(&'a self, input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        let region = input.unit.strip_prefix("world-").filter(|r| !r.is_empty()).ok_or("not a region unit")?;
        Ok(Box::new(Sess { kind: self, region: region.to_string(), plans: HashMap::new() }))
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
        let part = self.part(id).ok_or_else(|| format!("chunk 0x{id:08X} is not the {} kind's", self.name))?;
        let path = node.items.first().ok_or("a decoded node without items")?;
        let k = node.items.iter().find_map(|s| s.strip_prefix('#')).and_then(|s| s.parse().ok());
        let k = k.ok_or("a node without its chunk number")?;
        let bytes = items.get(path).ok_or_else(|| format!("no item {path}"))?;
        (part.encode)(utf8(path, &bytes)?, id, k, node.offset, out).map_err(|r| refused(path, &r))
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in &input.files {
            let Some((region, stream)) = region_file(f.path) else { continue };
            for p in self.plans(f, stream) {
                m.insert(p.part.item(region), (p.part.original_model)(&p.part.chunks(&f.bytes)).into_bytes());
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for p in items.paths() {
            let name = p.rsplit('/').next().unwrap_or_default();
            let Some(part) = self.parts.iter().find(|x| x.file == name) else { continue };
            let bytes = items.get(&p).ok_or("item vanished")?;
            let model = (part.open_model)(utf8(&p, &bytes)?).map_err(|r| refused(&p, &r))?;
            m.insert(p, model.into_bytes());
        }
        Ok(Box::new(BytesModel(m)))
    }
}

/// The last texts a kind read, by the text's digest: a file's chunks are rebuilt one node after the other from the
/// same item, which is then read once and not once per chunk.
pub(crate) struct Last<T>(Mutex<Vec<(Digest, Arc<T>)>>);

impl<T> Last<T> {
    pub const fn new() -> Last<T> {
        Last(Mutex::new(Vec::new()))
    }

    pub fn read(&self, src: &str, parse: fn(&str) -> Result<T, Refusal>) -> Result<Arc<T>, Refusal> {
        let key = Alg::Xxh3_128.of(src.as_bytes());
        let held = || self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, t)) = held().iter().find(|(k, _)| *k == key) {
            return Ok(t.clone());
        }
        let t = Arc::new(parse(src)?);
        let mut h = held();
        if h.len() >= 2 {
            h.remove(0);
        }
        h.push((key, t.clone()));
        Ok(t)
    }
}

// ---- the game's reader ------------------------------------------------------------------------------------------

/// The item of game file `path` from the mounted base set, read by `parse`; None without one, or (with a warning)
/// for a text that is refused: the caller then reads the original's bytes.
pub(crate) fn open<T>(
    path: &Path,
    folder: &str,
    rest: &str,
    parse: impl FnOnce(&str) -> Result<T, Refusal>,
) -> Option<T> {
    let found = ob_core::game_fs::items_of(path, folder);
    let (_, m) = found.iter().find(|(r, _)| r == rest)?;
    let read = std::str::from_utf8(m).map_err(|_| Refusal::new(Rule::Conv1, "not UTF-8 text")).and_then(parse);
    match read {
        Ok(t) => Some(t),
        Err(r) => {
            log::warn!(
                "{}: the open file {rest} is not used ({} {}); the original file is read",
                path.display(),
                r.rule.id(),
                r.message
            );
            None
        }
    }
}

// ---- small shared fields ----------------------------------------------------------------------------------------

pub(crate) fn floats_at<const N: usize>(b: &[u8], at: usize) -> [f32; N] {
    std::array::from_fn(|i| rt::f32_at(b, at + 4 * i))
}

pub(crate) fn put_floats(o: &mut Vec<u8>, v: &[f32]) {
    for x in v {
        rt::put_f32(o, *x);
    }
}

pub(crate) fn zero(b: &[u8]) -> bool {
    b.iter().all(|&x| x == 0)
}

/// A NUL-terminated, zero-filled name of printable ASCII; None for anything else.
pub(crate) fn name_at(b: &[u8]) -> Option<String> {
    let nul = b.iter().position(|&c| c == 0)?;
    (nul > 0 && zero(&b[nul..]) && b[..nul].iter().all(|c| (0x21..0x7F).contains(c)))
        .then(|| String::from_utf8_lossy(&b[..nul]).into_owned())
}

pub(crate) fn put_name(o: &mut Vec<u8>, name: &str, len: usize) {
    let end = o.len() + len;
    o.extend_from_slice(name.as_bytes());
    o.resize(end, 0);
}

/// A required name that fits a field of `len` bytes with its NUL.
pub(crate) fn name_field(t: &mut rt::Tab, what: &str, len: usize) -> Result<String, Refusal> {
    let n = t.str("name")?.ok_or_else(|| missing(what, "name"))?;
    if n.is_empty() || n.len() >= len || !n.bytes().all(|b| (0x21..0x7F).contains(&b)) {
        let m = format!("{what}: `name` is 1 to {} printable ASCII characters without spaces", len - 1);
        return Err(Refusal::new(Rule::Conv6, m).in_field("name"));
    }
    Ok(n.to_string())
}

pub(crate) fn missing(what: &str, key: &str) -> Refusal {
    Refusal::new(Rule::Conv5, format!("{what}: `{key}` missing")).in_field(key)
}

/// A required name or hash.
pub(crate) fn hash_field<'a>(t: &mut rt::Tab<'a>, what: &str, key: &'a str) -> Result<u32, Refusal> {
    t.name(key)?.ok_or_else(|| missing(what, key))
}

/// Exactly `N` names or hashes.
pub(crate) fn hashes_field<'a, const N: usize>(
    t: &mut rt::Tab<'a>,
    what: &str,
    key: &'a str,
) -> Result<[u32; N], Refusal> {
    let bad = || Refusal::new(Rule::Conv6, format!("{what}: `{key}` is {N} names or hashes")).in_field(key);
    let a = t.array(key, N)?.ok_or_else(|| missing(what, key))?;
    let mut o = [0; N];
    if a.len() != N {
        return Err(bad());
    }
    for (d, v) in o.iter_mut().zip(a) {
        *d = rt::nameref(v.as_str().ok_or_else(bad)?).map_err(|r| r.in_field(key))?;
    }
    Ok(o)
}

pub(crate) fn u32_field<'a>(t: &mut rt::Tab<'a>, key: &'a str, default: Option<u32>) -> Result<u32, Refusal> {
    Ok(t.int(key, 0, i64::from(u32::MAX), default.map(i64::from))? as u32)
}

pub(crate) fn hex32(h: u32) -> String {
    format!("\"{}\"", crate::names::format_hash32(h))
}

pub(crate) fn hex32s(v: &[u32]) -> String {
    format!("[{}]", v.iter().map(|&h| hex32(h)).collect::<Vec<_>>().join(", "))
}
