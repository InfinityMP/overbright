//! The cars kind (docs/modding/asset-format/cars.md §5, import.md §4.2): the car types, the preset rides, the
//! performance packages and the part tables of `GLOBAL/GLOBALB.BUN` as open files.
//!
//! Unit `global` graduates through this kind. Its files other than `GLOBALB.BUN` (the compressed copy
//! `GlobalB.lzc` included: no compressor exists) are kept whole, byte for byte, so the mount serves them as the
//! kept copies. In `GLOBALB.BUN` the kind claims, chunk by chunk:
//!
//! | Chunk | Items |
//! |---|---|
//! | 0x34600 car types | `global/cars/index.toml`, `global/cars/types/<NAME>.toml` (one record each) |
//! | 0x30220 preset rides | `global/cars/presets.toml` |
//! | 0x34A15 performance packages (both career copies) | `global/cars/performance.toml` (a different second copy: `performance-2.toml`) |
//! | 0x34603..0x3460C the part database, 0x34607 slot groups, 0x34A1C costs, 0x34A1A tuning unlocks, 0x34A31 AI presets, 0x34A32, 0x34A33 | stored `.bin` items, one per chunk body |
//!
//! Everything else in the file (the other chunks and the padding) stays a residual node. The records' text files
//! write every byte of the record exactly (see [`RecLayout`]): the named fields are the record overlays' keys
//! (`records.rs`), the bytes between them are open cells `u_0x<offset>`; zero bytes are left out. So the encoder
//! is exact (`bytes` proof), and a load from the items needs no parse of the original's encoding.

use crate::digest::{Alg, Digest};
use crate::float::{self, Allow};
use crate::graduate::{Decoded, DecodedFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::records;
use crate::residual::{ChunkScaffold, Claim, Container, Fate, KeptRef, Layout, Node, Proof};
use ob_formats::formats::bundle;
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

/// The kind, registered in [`crate::graduate::builtin`].
pub static CARS: Cars = Cars;

pub struct Cars;

/// The file the kind decodes.
const GLOBALB: &str = "GLOBAL/GLOBALB.BUN";
const INDEX: &str = "global/cars/index.toml";
const TYPES: &str = "global/cars/types/";
const PRESETS: &str = "global/cars/presets.toml";
const PERFORMANCE: &str = "global/cars/performance";

const CAR_SCHEMA: &str = "ob.car-type/1.";
const INDEX_SCHEMA: &str = "ob.car-index/1.";
const PRESETS_SCHEMA: &str = "ob.car-presets/1.";
const PERFORMANCE_SCHEMA: &str = "ob.performance/1.";

/// The loader index (see [`make_tab`]): outside `global/cars/` and `global/parts/`, so it is no part of the model.
pub(crate) const LOAD_TAB: &str = "global/cars.tab";
const TAB_MAGIC: &[u8; 8] = b"OBCTAB01";

/// Fill bytes ahead of the car records in chunk 0x34600 (cars.md §3.2).
const CAR_FILL: usize = 8;

// ---- the records as the game takes them ---------------------------------------------------------------------------

// With a base set mounted, GLOBALB.BUN's bytes are put together from the items above, so these records are the items'
// values; the packs' overlays work on them as bytes.

/// The car type records of GLOBALB's bytes ([`records::CAR_SIZE`] each, the order is the type index); `None` without a
/// car type table.
pub fn type_records(globalb: &[u8]) -> Option<impl Iterator<Item = &[u8]>> {
    let c = bundle::chunks(globalb, 0).find(|c| c.id == 0x0003_4600)?;
    Some(c.payload().chunks_exact(records::CAR_SIZE))
}

/// The preset ride records of GLOBALB's bytes ([`records::PRESET_SIZE`] each); `None` without a preset table. They
/// start at the chunk's body, unaligned.
pub fn preset_records(globalb: &[u8]) -> Option<impl Iterator<Item = &[u8]>> {
    let c = bundle::chunks(globalb, 0).find(|c| c.id == 0x0003_0220)?;
    Some(c.body.chunks_exact(records::PRESET_SIZE))
}

/// Which slot's models the part animations move (chunk 0x34608): one entry per slot and group, -1 for none.
pub fn animated_slots(globalb: &[u8]) -> Vec<i8> {
    let c = bundle::chunks(globalb, 0).find(|c| c.id == 0x0003_4608);
    c.map(|c| c.body.iter().map(|&b| b as i8).collect()).unwrap_or_default()
}

/// The light materials' records of GLOBALB's bytes (chunks 0x135200, at least 0xA0 bytes each), in the file's order. No
/// kind holds them as an open file yet: they are the original's chunks with a set mounted too.
pub fn light_material_records(globalb: &[u8]) -> impl Iterator<Item = &[u8]> {
    bundle::chunks(globalb, 0).filter(|c| c.id == 0x0013_5200 && c.body.len() >= 0xA0).map(|c| c.body)
}

// ---- record layouts ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ty {
    F32,
    /// `n` words (u32) as a list `[a, b, …]`.
    Words(usize),
    /// A run of `n` bytes no named field covers (an open field): `hex:` text.
    Hex(usize),
    U8,
    I8,
    U32,
    I32,
    /// Text in `n` bytes: printable ASCII, a NUL, zeros.
    Text(usize),
}

impl Ty {
    fn len(self) -> usize {
        match self {
            Ty::U8 | Ty::I8 => 1,
            Ty::Text(n) | Ty::Hex(n) => n,
            Ty::Words(n) => 4 * n,
            _ => 4,
        }
    }
}

struct Cell {
    key: String,
    off: usize,
    ty: Ty,
}

/// One kind of record as cells that cover every byte once: the fields the record overlays name (`records.rs`),
/// the text fields, and open cells `u_0x<offset>` for the bytes between.
pub struct RecLayout {
    size: usize,
    cells: Vec<Cell>,
    by_key: KeyMap,
    /// `raw_<key>` of a text cell: its bytes as `hex:` text.
    raw: KeyMap,
}

/// A cheap hasher for the short field keys (they are looked up once per line of a record file).
#[derive(Default)]
struct Fnv(u64);

impl std::hash::Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 { 0xcbf2_9ce4_8422_2325 } else { self.0 };
        for &b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        self.0 = h;
    }
}

type KeyMap = HashMap<String, usize, std::hash::BuildHasherDefault<Fnv>>;

impl RecLayout {
    fn build(size: usize, mut named: Vec<Cell>) -> RecLayout {
        named.sort_by_key(|c| c.off);
        let mut cells: Vec<Cell> = Vec::new();
        let mut at = 0;
        let gap = |cells: &mut Vec<Cell>, from: usize, to: usize| {
            if from < to {
                cells.push(Cell { key: format!("u_0x{from:03x}"), off: from, ty: Ty::Hex(to - from) });
            }
        };
        for c in named {
            if c.off < at || c.off + c.ty.len() > size {
                // An overlapping or outside field cannot be a cell of its own (the layout test lists none).
                continue;
            }
            gap(&mut cells, at, c.off);
            at = c.off + c.ty.len();
            cells.push(c);
        }
        gap(&mut cells, at, size);
        let mut by_key = KeyMap::default();
        let mut raw = KeyMap::default();
        for (i, c) in cells.iter().enumerate() {
            by_key.insert(c.key.clone(), i);
            if matches!(c.ty, Ty::Text(_)) {
                raw.insert(format!("raw_{}", c.key), i);
            }
        }
        RecLayout { size, cells, by_key, raw }
    }

    /// The keys of the overlay catalog that no cell carries (none: the layout test asserts it).
    pub fn missing(&self, kind: &str) -> Vec<String> {
        records::catalog(kind).iter().filter(|f| !self.by_key.contains_key(&f.key)).map(|f| f.key.clone()).collect()
    }
}

fn catalog_cells(kind: &str) -> Vec<Cell> {
    records::catalog(kind)
        .iter()
        .map(|f| Cell {
            key: f.key.clone(),
            off: f.offset,
            ty: match f.ty {
                records::Ty::F32 => Ty::F32,
                records::Ty::U8 | records::Ty::Bool8 => Ty::U8,
                records::Ty::I8 => Ty::I8,
                records::Ty::U32 | records::Ty::Bool32 => Ty::U32,
                records::Ty::I32 => Ty::I32,
                records::Ty::U16 | records::Ty::I16 | records::Ty::Word(_) => {
                    unreachable!("the car records have no 16-bit and no word field")
                }
            },
        })
        .collect()
}

fn text_cell(key: &str, off: usize, n: usize) -> Cell {
    Cell { key: key.into(), off, ty: Ty::Text(n) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rec {
    Car,
    Preset,
    Package,
}

pub fn layout(rec: Rec) -> &'static RecLayout {
    static CAR: OnceLock<RecLayout> = OnceLock::new();
    static PRESET: OnceLock<RecLayout> = OnceLock::new();
    static PACKAGE: OnceLock<RecLayout> = OnceLock::new();
    match rec {
        Rec::Car => CAR.get_or_init(|| {
            let mut c = catalog_cells(records::CAR);
            c.extend([
                text_cell("name", 0, 32),
                text_cell("skin_name", 0x20, 32),
                text_cell("geometry_path", 0x40, 32),
                text_cell("geometry_lzc_path", 0x60, 32),
                text_cell("manufacturer", 0xC0, 16),
            ]);
            RecLayout::build(records::CAR_SIZE, c)
        }),
        Rec::Preset => PRESET.get_or_init(|| {
            // The 170 part slots are one list: a line each would be most of a preset's text.
            let mut c: Vec<Cell> =
                catalog_cells(records::PRESET).into_iter().filter(|c| !c.key.starts_with("slot.")).collect();
            c.extend([
                text_cell("car", 0x08, 32),
                text_cell("name", 0x28, 32),
                Cell { key: "slots".into(), off: 0x4C, ty: Ty::Words(0xAA) },
            ]);
            RecLayout::build(records::PRESET_SIZE, c)
        }),
        Rec::Package => PACKAGE.get_or_init(|| {
            let mut c = catalog_cells(records::PART);
            c.extend([
                Cell { key: "category".into(), off: 0, ty: Ty::U32 },
                Cell { key: "level".into(), off: 4, ty: Ty::U32 },
            ]);
            RecLayout::build(records::PART_SIZE, c)
        }),
    }
}

// ---- writing a record -------------------------------------------------------------------------------------------

pub(crate) fn well_formed_text(b: &[u8]) -> Option<&str> {
    let p = b.iter().position(|&x| x == 0)?;
    if b[..p].iter().all(|&x| (0x20..0x7F).contains(&x)) && b[p..].iter().all(|&x| x == 0) {
        std::str::from_utf8(&b[..p]).ok()
    } else {
        None
    }
}

/// The cells of `rec` as `key = value` lines (zero cells left out).
fn write_cells(l: &RecLayout, rec: &[u8], out: &mut String) {
    use std::fmt::Write;
    for c in &l.cells {
        let b = &rec[c.off..c.off + c.ty.len()];
        if b.iter().all(|&x| x == 0) {
            continue;
        }
        let w =
            || [b[0], b.get(1).copied().unwrap_or(0), b.get(2).copied().unwrap_or(0), b.get(3).copied().unwrap_or(0)];
        let _ = match c.ty {
            Ty::F32 => writeln!(out, "{} = {}", c.key, float::write_f32(f32::from_le_bytes(w()))),
            Ty::Words(_) => {
                let list: Vec<String> =
                    b.chunks_exact(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]).to_string()).collect();
                writeln!(out, "{} = [{}]", c.key, list.join(", "))
            }
            Ty::Hex(_) => {
                let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
                writeln!(out, "{} = \"hex:{hex}\"", c.key)
            }
            Ty::U8 => writeln!(out, "{} = {}", c.key, b[0]),
            Ty::I8 => writeln!(out, "{} = {}", c.key, b[0] as i8),
            Ty::U32 => writeln!(out, "{} = {}", c.key, u32::from_le_bytes(w())),
            Ty::I32 => writeln!(out, "{} = {}", c.key, i32::from_le_bytes(w())),
            Ty::Text(_) => match well_formed_text(b) {
                Some(t) => writeln!(out, "{} = {}", c.key, crate::text::toml_string(t)),
                None => {
                    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
                    writeln!(out, "raw_{} = \"hex:{hex}\"", c.key)
                }
            },
        };
    }
}

fn car_text(rec: &[u8]) -> String {
    let mut s = format!("schema = \"{CAR_SCHEMA}0\"\n");
    write_cells(layout(Rec::Car), rec, &mut s);
    s
}

fn multi_text(schema: &str, table: &str, rec: Rec, body: &[u8]) -> String {
    let l = layout(rec);
    let mut s = format!("schema = \"{schema}0\"\n");
    for r in body.chunks_exact(l.size) {
        s.push_str(&format!("\n[[{table}]]\n"));
        write_cells(l, r, &mut s);
    }
    s
}

fn index_text(names: &[&str]) -> String {
    let mut s = format!("schema = \"{INDEX_SCHEMA}0\"\norder = [\n");
    for n in names {
        s.push_str(&format!("  \"{n}\",\n"));
    }
    s.push_str("]\n");
    s
}

// ---- reading a record -------------------------------------------------------------------------------------------

pub(crate) type Kvs = Vec<(String, toml::Value)>;

fn fast_value(s: &str) -> Option<toml::Value> {
    if let Some(r) = s.strip_prefix('"') {
        let inner = r.strip_suffix('"')?;
        return (!inner.contains(['"', '\\'])).then(|| toml::Value::String(inner.to_string()));
    }
    let first = *s.as_bytes().first()?;
    if !(first.is_ascii_digit() || first == b'-' || first == b'+') || s.contains('_') {
        return None;
    }
    if let Ok(i) = s.parse::<i64>() {
        return Some(toml::Value::Integer(i));
    }
    s.parse::<f64>().ok().map(toml::Value::Float)
}

/// The top-level lines and the `[[table]]` sections of a text, read by line when it is in the shape the writer
/// makes, by the TOML parser otherwise.
pub(crate) fn sections(text: &str, table: &str) -> Result<(Kvs, Vec<Kvs>), String> {
    let fast = (|| {
        let mut top = Kvs::new();
        let mut secs: Vec<Kvs> = Vec::new();
        let header = format!("[[{table}]]");
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if t.starts_with('[') {
                if t != header {
                    return None;
                }
                secs.push(Kvs::new());
                continue;
            }
            let (k, v) = t.split_once('=')?;
            let (k, v) = (k.trim(), fast_value(v.trim())?);
            if k.is_empty() || !k.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-')) {
                return None;
            }
            secs.last_mut().unwrap_or(&mut top).push((k.to_string(), v));
        }
        Some((top, secs))
    })();
    if let Some(r) = fast {
        return Ok(r);
    }
    fn flatten(prefix: &str, t: &toml::Table, out: &mut Kvs) -> Result<(), String> {
        for (k, v) in t {
            let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
            match v {
                toml::Value::Table(t) => flatten(&key, t, out)?,
                v => out.push((key, v.clone())),
            }
        }
        Ok(())
    }
    let doc = crate::text::parse_toml(text).map_err(|r| r.to_string())?;
    let mut top = Kvs::new();
    let mut secs = Vec::new();
    for (k, v) in &doc {
        match v {
            toml::Value::Array(a) if k == table => {
                for t in a {
                    let t = t.as_table().ok_or_else(|| format!("{table}: not a table"))?;
                    let mut kv = Kvs::new();
                    flatten("", t, &mut kv)?;
                    secs.push(kv);
                }
            }
            toml::Value::Table(t) => flatten(k, t, &mut top)?,
            v => top.push((k.clone(), v.clone())),
        }
    }
    Ok((top, secs))
}

pub(crate) fn int_in(v: &toml::Value, lo: i64, hi: i64, key: &str) -> Result<i64, String> {
    match v {
        toml::Value::Integer(i) if (lo..=hi).contains(i) => Ok(*i),
        _ => Err(format!("{key}: an integer from {lo} to {hi} is needed")),
    }
}

fn set_cell(c: &Cell, v: &toml::Value, rec: &mut [u8]) -> Result<(), String> {
    let at = c.off;
    let allow = Allow { nan: true, infinite: true };
    match c.ty {
        Ty::Words(n) => {
            let a = v.as_array().filter(|a| a.len() == n).ok_or_else(|| format!("{}: a list of {n} numbers", c.key))?;
            for (i, w) in a.iter().enumerate() {
                let x = int_in(w, 0, u32::MAX as i64, &c.key)? as u32;
                rec[at + 4 * i..at + 4 * i + 4].copy_from_slice(&x.to_le_bytes());
            }
        }
        Ty::Hex(n) => {
            let b = v.as_str().and_then(unhex).filter(|b| b.len() == n);
            let b = b.ok_or_else(|| format!("{}: {n} bytes as hex: text are needed", c.key))?;
            rec[at..at + n].copy_from_slice(&b);
        }
        Ty::F32 => {
            let x = float::read_f32(v, allow).map_err(|r| format!("{}: {r}", c.key))?;
            rec[at..at + 4].copy_from_slice(&x.to_le_bytes());
        }
        Ty::U8 => rec[at] = int_in(v, 0, 255, &c.key)? as u8,
        Ty::I8 => rec[at] = int_in(v, -128, 127, &c.key)? as i8 as u8,
        Ty::U32 => rec[at..at + 4].copy_from_slice(&(int_in(v, 0, u32::MAX as i64, &c.key)? as u32).to_le_bytes()),
        Ty::I32 => rec[at..at + 4]
            .copy_from_slice(&(int_in(v, i32::MIN as i64, i32::MAX as i64, &c.key)? as i32).to_le_bytes()),
        Ty::Text(n) => {
            let s = v.as_str().ok_or_else(|| format!("{}: text is needed", c.key))?;
            if s.len() >= n || !s.bytes().all(|b| (0x20..0x7F).contains(&b)) {
                return Err(format!("CRS.2 {}: at most {} printable ASCII characters", c.key, n - 1));
            }
            rec[at..at + s.len()].copy_from_slice(s.as_bytes());
        }
    }
    Ok(())
}

const POW10: [f64; 16] = [1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15];

/// A plain decimal (`-12.345`: at most 15 digits, no exponent) as the f32 the f64 reading gives: the digits are
/// exact in binary64 and so is the division by a power of ten up to 1e15, so the result is the correctly rounded
/// f64, then rounded to f32 as `read_f32` does. `None` for any other spelling.
fn fast_f32(b: &[u8]) -> Option<f32> {
    let (neg, mut i) = match b.first()? {
        b'-' => (true, 1),
        b'+' => (false, 1),
        _ => (false, 0),
    };
    let (mut m, mut digits, mut frac, mut dot) = (0u64, 0, 0usize, false);
    while i < b.len() {
        match b[i] {
            d @ b'0'..=b'9' => {
                m = m * 10 + u64::from(d - b'0');
                digits += 1;
                frac += usize::from(dot);
                if digits > 15 {
                    return None;
                }
            }
            b'.' if !dot => dot = true,
            _ => return None,
        }
        i += 1;
    }
    if digits == 0 || frac > 15 {
        return None;
    }
    let mut f = m as f64 / POW10[frac];
    if neg {
        f = -f;
    }
    Some(f as f32)
}

/// A plain decimal integer.
fn fast_int(b: &[u8]) -> Option<i64> {
    let (neg, rest) = match b.first()? {
        b'-' => (true, &b[1..]),
        b'+' => (false, &b[1..]),
        _ => (false, b),
    };
    if rest.is_empty() || rest.len() > 18 {
        return std::str::from_utf8(b).ok()?.parse().ok();
    }
    let mut n = 0i64;
    for &d in rest {
        if !d.is_ascii_digit() {
            return None;
        }
        n = n * 10 + i64::from(d - b'0');
    }
    Some(if neg { -n } else { n })
}

/// A quoted basic string with only the `\\` and `\"` escapes.
fn unquote(v: &str) -> Option<std::borrow::Cow<'_, str>> {
    let q = v.strip_prefix('"')?.strip_suffix('"')?;
    if !q.contains(['\\', '"']) {
        return Some(q.into());
    }
    let mut out = String::with_capacity(q.len());
    let mut it = q.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next()? {
                e @ ('\\' | '"') => out.push(e),
                _ => return None,
            },
            '"' => return None,
            c => out.push(c),
        }
    }
    Some(out.into())
}

fn nibble(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// `hex:` text into `dst`, which must have exactly the decoded length.
pub(crate) fn unhex_into(s: &[u8], dst: &mut [u8]) -> Option<()> {
    let h = s.strip_prefix(b"hex:")?;
    if h.len() != dst.len() * 2 {
        return None;
    }
    for (d, p) in dst.iter_mut().zip(h.chunks_exact(2)) {
        *d = nibble(p[0])? << 4 | nibble(p[1])?;
    }
    Some(())
}

pub(crate) fn unhex(s: &str) -> Option<Vec<u8>> {
    let h = s.strip_prefix("hex:")?;
    let mut v = vec![0u8; h.len() / 2];
    unhex_into(s.as_bytes(), &mut v)?;
    Some(v)
}

/// Bytes as the `hex:` text [`unhex`] reads.
pub(crate) fn hex(b: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut s = String::with_capacity(4 + 2 * b.len());
    s.push_str("hex:");
    for x in b {
        let _ = write!(s, "{x:02x}");
    }
    s
}

fn record_of(l: &RecLayout, kvs: &Kvs, schema: &str) -> Result<Vec<u8>, String> {
    let mut rec = vec![0u8; l.size];
    let mut seen = vec![false; l.cells.len()];
    for (k, v) in kvs {
        if k == "schema" {
            if !v.as_str().is_some_and(|s| s.starts_with(schema)) {
                return Err(format!("schema: {schema}x is needed"));
            }
            continue;
        }
        let (i, raw) = match (l.by_key.get(k), l.raw.get(k)) {
            (Some(&i), _) => (i, false),
            (None, Some(&i)) => (i, true),
            _ => return Err(format!("{k}: no such field")),
        };
        if std::mem::replace(&mut seen[i], true) {
            return Err(format!("{k}: twice"));
        }
        let c = &l.cells[i];
        if raw {
            let b = v.as_str().and_then(unhex).filter(|b| b.len() == c.ty.len());
            let b = b.ok_or_else(|| format!("{k}: {} bytes as hex: text are needed", c.ty.len()))?;
            rec[c.off..c.off + b.len()].copy_from_slice(&b);
        } else {
            set_cell(c, v, &mut rec)?;
        }
    }
    Ok(rec)
}

fn quoted(v: &[u8]) -> Option<&[u8]> {
    let q = v.strip_prefix(b"\"")?.strip_suffix(b"\"")?;
    (!q.contains(&b'"') && !q.contains(&b'\\')).then_some(q)
}

/// The records of a text in the shape the writer makes, read line by line straight into the record bytes: no
/// values in between. `None` for any line it does not know (another spelling, a hand edit, an error): the caller
/// then reads the text with the TOML parser, which also says what is wrong.
fn fast_records(l: &RecLayout, text: &str, table: &str, schema: &str, single: bool) -> Option<Vec<Vec<u8>>> {
    let header = format!("[[{table}]]");
    let zeros = || vec![0u8; l.size];
    let mut recs = Vec::new();
    let mut cur = if single { Some(zeros()) } else { None };
    let mut seen = vec![false; l.cells.len()];
    let mut next = 0;
    for line in text.as_bytes().split(|&b| b == b'\n') {
        let t = line.trim_ascii();
        if t.is_empty() || t[0] == b'#' {
            continue;
        }
        if t[0] == b'[' {
            next = 0;
            if single || t != header.as_bytes() {
                return None;
            }
            recs.extend(cur.replace(zeros()));
            seen.fill(false);
            continue;
        }
        let eq = t.iter().position(|&b| b == b'=')?;
        let (k, v) = (t[..eq].trim_ascii(), t[eq + 1..].trim_ascii());
        if k == b"schema" {
            if (cur.is_some() && !single) || !v.strip_prefix(b"\"")?.starts_with(schema.as_bytes()) {
                return None;
            }
            continue;
        }
        let rec = cur.as_mut()?;
        // The writer puts the cells in layout order, so the next line is usually the next nonzero cell.
        let ahead = l.cells[next..].iter().position(|c| c.key.as_bytes() == k).map(|d| next + d);
        let (i, raw) = match ahead {
            Some(i) => (i, false),
            None => {
                let ks = std::str::from_utf8(k).ok()?;
                match (l.by_key.get(ks), l.raw.get(ks)) {
                    (Some(&i), _) => (i, false),
                    (None, Some(&i)) => (i, true),
                    _ => return None,
                }
            }
        };
        next = i + 1;
        if std::mem::replace(&mut seen[i], true) {
            return None;
        }
        let c = &l.cells[i];
        let at = c.off;
        if raw {
            unhex_into(quoted(v)?, &mut rec[at..at + c.ty.len()])?;
            continue;
        }
        match c.ty {
            Ty::Words(n) => {
                let list = v.strip_prefix(b"[")?.strip_suffix(b"]")?;
                let mut count = 0;
                for (i, w) in list.split(|&b| b == b',').enumerate() {
                    let x = u32::try_from(fast_int(w.trim_ascii())?).ok()?;
                    rec.get_mut(at + 4 * i..at + 4 * i + 4)?.copy_from_slice(&x.to_le_bytes());
                    count += 1;
                }
                if count != n {
                    return None;
                }
            }
            Ty::Hex(n) => {
                unhex_into(quoted(v)?, &mut rec[at..at + n])?;
            }
            Ty::F32 => {
                let x = if let Some(q) = quoted(v) {
                    let h = q.strip_prefix(b"bits:0x").filter(|h| {
                        h.len() == 8 && h.iter().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(b))
                    })?;
                    f32::from_bits(u32::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()?)
                } else {
                    match fast_f32(v) {
                        Some(x) => x,
                        None => {
                            let s = std::str::from_utf8(v).ok()?;
                            if !matches!(v.first()?, b'0'..=b'9' | b'-' | b'+') || s.contains('_') {
                                return None;
                            }
                            let f: f64 = s.parse().ok()?;
                            let x = f as f32;
                            if f.is_finite() && x.is_infinite() {
                                return None;
                            }
                            x
                        }
                    }
                };
                rec[at..at + 4].copy_from_slice(&x.to_le_bytes());
            }
            Ty::U8 | Ty::I8 | Ty::U32 | Ty::I32 => {
                let n = fast_int(v)?;
                match c.ty {
                    Ty::U8 => rec[at] = u8::try_from(n).ok()?,
                    Ty::I8 => rec[at] = i8::try_from(n).ok()? as u8,
                    Ty::U32 => rec[at..at + 4].copy_from_slice(&u32::try_from(n).ok()?.to_le_bytes()),
                    _ => rec[at..at + 4].copy_from_slice(&i32::try_from(n).ok()?.to_le_bytes()),
                }
            }
            Ty::Text(n) => {
                let s = unquote(std::str::from_utf8(v).ok()?)?;
                if s.len() >= n || !s.bytes().all(|b| (0x20..0x7F).contains(&b)) {
                    return None;
                }
                rec[at..at + s.len()].copy_from_slice(s.as_bytes());
            }
        }
    }
    recs.extend(cur);
    Some(recs)
}

fn parse_car(text: &str) -> Result<Vec<u8>, String> {
    if let Some(mut r) = fast_records(layout(Rec::Car), text, "none", CAR_SCHEMA, true) {
        return Ok(r.swap_remove(0));
    }
    let (top, secs) = sections(text, "none")?;
    if !secs.is_empty() {
        return Err("a car type file has no tables".into());
    }
    record_of(layout(Rec::Car), &top, CAR_SCHEMA)
}

fn parse_multi(text: &str, table: &str, rec: Rec, schema: &str) -> Result<Vec<u8>, String> {
    let l = layout(rec);
    if let Some(r) = fast_records(l, text, table, schema, false) {
        return Ok(r.concat());
    }
    let (top, secs) = sections(text, table)?;
    if let Some((k, _)) = top.iter().find(|(k, _)| k != "schema") {
        return Err(format!("{k}: outside the [[{table}]] tables"));
    }
    if let Some((_, v)) = top.first()
        && !v.as_str().is_some_and(|s| s.starts_with(schema))
    {
        return Err(format!("schema: {schema}x is needed"));
    }
    let mut body = Vec::with_capacity(secs.len() * l.size);
    for s in &secs {
        body.extend(record_of(l, s, schema)?);
    }
    Ok(body)
}

fn parse_index(text: &str) -> Result<Vec<String>, String> {
    let doc = crate::text::parse_toml(text).map_err(|r| r.to_string())?;
    if !doc.get("schema").and_then(|v| v.as_str()).is_some_and(|s| s.starts_with(INDEX_SCHEMA)) {
        return Err(format!("schema: {INDEX_SCHEMA}x is needed"));
    }
    let order = doc.get("order").and_then(|v| v.as_array()).ok_or("order: a list of names is needed")?;
    order.iter().map(|v| v.as_str().map(str::to_string).ok_or_else(|| "order: names are text".to_string())).collect()
}

// ---- items <-> payloads -----------------------------------------------------------------------------------------

/// What a car type's name must look like to be a file name.
fn car_name_ok(n: &str) -> bool {
    (1..=31).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn type_item(name: &str) -> String {
    format!("{TYPES}{name}.toml")
}

fn is_performance(path: &str) -> bool {
    path.strip_prefix(PERFORMANCE)
        .is_some_and(|r| r.ends_with(".toml") && r[..r.len() - 5].bytes().all(|b| b == b'-' || b.is_ascii_digit()))
}

/// An item's bytes from its payload (the chunk body bytes the item stands for; for the index the names joined by
/// a newline).
fn item_bytes(path: &str, payload: &[u8]) -> Vec<u8> {
    if path == INDEX {
        let s = String::from_utf8_lossy(payload);
        index_text(&s.split('\n').collect::<Vec<_>>()).into_bytes()
    } else if path.starts_with(TYPES) {
        car_text(payload).into_bytes()
    } else if path == PRESETS {
        multi_text(PRESETS_SCHEMA, "preset", Rec::Preset, payload).into_bytes()
    } else if is_performance(path) {
        multi_text(PERFORMANCE_SCHEMA, "package", Rec::Package, payload).into_bytes()
    } else {
        payload.to_vec()
    }
}

/// Whether a car type's payload names the car its file is named after.
fn type_name_ok(path: &str, rec: &[u8]) -> bool {
    let name = path.strip_prefix(TYPES).and_then(|n| n.strip_suffix(".toml"));
    name.is_some() && rec.len() >= 32 && well_formed_text(&rec[..32]) == name
}

/// An item's payload, read back from its bytes (the text parsed).
#[cfg(test)]
fn payload_of(items: &dyn ItemSet, path: &str) -> Result<Vec<u8>, String> {
    payload(items, path, None)
}

/// An item's payload: from the loader index while the item's text is the one the index was made from, else
/// parsed from the text.
fn payload(items: &dyn ItemSet, path: &str, tab: Option<&Tab>) -> Result<Vec<u8>, String> {
    let bytes = items.get(path).ok_or_else(|| format!("no item {path}"))?;
    if let Some((digest, p)) = tab.filter(|_| is_text_item(path)).and_then(|t| t.get(path))
        && *digest == text_key(items, path, &bytes)
        // The name check of a type file holds whichever way the payload is read.
        && (!path.starts_with(TYPES) || type_name_ok(path, p))
    {
        return Ok(p.to_vec());
    }
    if path.starts_with(crate::career::DIR) {
        // The career files have their own reader.
        return crate::career::payload(items, path);
    }
    parse_payload(path, &bytes)
}

/// The payload a text item stands for (other items: their bytes).
fn parse_payload(path: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    let text = |what: &str| std::str::from_utf8(bytes).map_err(|_| format!("{path}: {what} is not UTF-8 text"));
    let ctx = |e: String| format!("{path}: {e}");
    if path == INDEX {
        Ok(parse_index(text("the index")?).map_err(ctx)?.join("\n").into_bytes())
    } else if let Some(name) = path.strip_prefix(TYPES).and_then(|n| n.strip_suffix(".toml")) {
        let rec = parse_car(text("a car type")?).map_err(ctx)?;
        let got = well_formed_text(&rec[..32]);
        if got != Some(name) {
            return Err(format!("{path}: its name field is {got:?}, not {name}"));
        }
        Ok(rec)
    } else if path == PRESETS {
        parse_multi(text("the presets")?, "preset", Rec::Preset, PRESETS_SCHEMA).map_err(ctx)
    } else if is_performance(path) {
        parse_multi(text("the packages")?, "package", Rec::Package, PERFORMANCE_SCHEMA).map_err(ctx)
    } else {
        Ok(bytes.to_vec())
    }
}

// ---- the loader index -------------------------------------------------------------------------------------------

/// Whether an item is a text file whose payload has to be parsed (the rest are stored payloads).
fn is_text_item(path: &str) -> bool {
    path == INDEX
        || path == PRESETS
        || is_performance(path)
        || (path.starts_with(TYPES) && path.ends_with(".toml"))
        || path == crate::career::POOL_ITEM
        || crate::career::Table::of_item(path).is_some()
}

/// What an index entry is checked against: the digest of the item's text, and for a career table that reads names
/// from the string pool also the pool's text (its payload depends on both).
fn text_key(items: &dyn ItemSet, path: &str, text: &[u8]) -> u64 {
    let pooled = crate::career::Table::of_item(path).is_some_and(|t| t.pooled());
    match items.get(crate::career::POOL_ITEM).filter(|_| pooled) {
        Some(pool) => xxhash_rust::xxh3::xxh3_64_with_seed(text, xxhash_rust::xxh3::xxh3_64(&pool)),
        None => xxhash_rust::xxh3::xxh3_64(text),
    }
}

/// The loader index: for every text item, its path, the digest of the text it was made from and the payload that
/// text stands for. Derived data, never an authoring input: [`load_open`](Kind::load_open) takes a payload from it
/// only while the item's text still has that digest, and parses the text otherwise (an edited, added or renamed file),
/// with the same result. `None` when there is no text item.
fn make_tab(entries: &[(&str, u64, &[u8])]) -> Option<Vec<u8>> {
    if entries.is_empty() {
        return None;
    }
    let mut t = TAB_MAGIC.to_vec();
    t.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for (path, key, payload) in entries {
        t.extend_from_slice(&(path.len() as u16).to_le_bytes());
        t.extend_from_slice(path.as_bytes());
        t.extend_from_slice(&key.to_le_bytes());
        t.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        t.extend_from_slice(payload);
    }
    Some(t)
}

/// A loader index read: (text digest, payload) by item path.
type Tab<'a> = HashMap<&'a str, (u64, &'a [u8]), std::hash::BuildHasherDefault<Fnv>>;

/// The entries of a loader index by path. `None` when it is damaged or of another version (the loader then parses
/// every text).
fn read_tab(tab: &[u8]) -> Option<Tab<'_>> {
    fn take<'a>(r: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
        let (a, b) = r.split_at_checked(n)?;
        *r = b;
        Some(a)
    }
    let mut r = tab.strip_prefix(TAB_MAGIC)?;
    let n = u32::from_le_bytes(take(&mut r, 4)?.try_into().ok()?) as usize;
    let mut m = HashMap::with_capacity_and_hasher(n.min(4096), Default::default());
    for _ in 0..n {
        let len = u16::from_le_bytes(take(&mut r, 2)?.try_into().ok()?) as usize;
        let path = std::str::from_utf8(take(&mut r, len)?).ok()?;
        let digest = u64::from_le_bytes(take(&mut r, 8)?.try_into().ok()?);
        let size = u32::from_le_bytes(take(&mut r, 4)?.try_into().ok()?) as usize;
        m.insert(path, (digest, take(&mut r, size)?));
    }
    r.is_empty().then_some(m)
}

// ---- what is claimed --------------------------------------------------------------------------------------------

fn base_name(path: &str) -> &str {
    path.split('#').next().unwrap_or(path)
}

fn id_of(component: &str) -> Option<u32> {
    u32::from_str_radix(base_name(component).strip_prefix("0x")?, 16).ok()
}

/// The claimed chunks of a file, in the order the file walk meets them, with the items each stands for. The same
/// walk serves the decoder and the reader of the original (one classification: Eq1 compares like with like).
#[derive(Default)]
struct Reg {
    /// The career chunks the kind takes of this file (career.rs); None when it takes none.
    career: Option<crate::career::Plan>,
    car_types: bool,
    presets: bool,
    ai: usize,
    /// Items made so far by base name: (item path, the body it stands for).
    named: HashMap<String, Vec<(String, Vec<u8>)>>,
}

struct Claimed {
    /// The items the node lists (the chunk is made from them).
    items: Vec<String>,
    /// Items new with this chunk and their payloads.
    entries: Vec<(String, Vec<u8>)>,
}

impl Reg {
    fn new(globalb: &[u8], lzc: Option<&[u8]>) -> Reg {
        Reg { career: crate::career::Plan::new(globalb, lzc), ..Reg::default() }
    }

    /// The bytes of item `path` for a claimed payload.
    fn item_bytes(&self, path: &str, payload: &[u8]) -> Vec<u8> {
        match &self.career {
            Some(c) if path.starts_with(crate::career::DIR) => c.text(path, payload),
            _ => item_bytes(path, payload),
        }
    }

    fn raw(&mut self, base: &str, ext: &str, body: &[u8], dedupe: bool) -> Claimed {
        let list = self.named.entry(base.to_string()).or_default();
        if dedupe && let Some((p, _)) = list.iter().find(|(_, b)| b == body) {
            return Claimed { items: vec![p.clone()], entries: Vec::new() };
        }
        let path = if list.is_empty() { format!("{base}.{ext}") } else { format!("{base}-{}.{ext}", list.len() + 1) };
        list.push((path.clone(), body.to_vec()));
        Claimed { items: vec![path.clone()], entries: vec![(path, body.to_vec())] }
    }

    fn classify(&mut self, path: &str, id: u32, container: bool, body: &[u8]) -> Option<Claimed> {
        if let Some(c) = &self.career
            && let Some(cl) = c.claim(path, id, body)
        {
            return Some(Claimed { items: cl.items, entries: cl.entries });
        }
        if container || body.is_empty() {
            return None;
        }
        let mut parts = path.split('/');
        let (first, second, third) = (parts.next()?, parts.next(), parts.next());
        if third.is_some() {
            return None;
        }
        match (second, id) {
            (None, 0x34600) if !self.car_types => {
                let n = body.len().checked_sub(CAR_FILL)?;
                let size = records::CAR_SIZE;
                if n == 0 || n % size != 0 || body[..CAR_FILL].iter().any(|&b| b != 0x11) {
                    return None;
                }
                let mut names: Vec<&str> = Vec::new();
                for r in body[CAR_FILL..].chunks_exact(size) {
                    let name = well_formed_text(&r[..32])?;
                    if !car_name_ok(name) || names.iter().any(|m| m.eq_ignore_ascii_case(name)) {
                        return None;
                    }
                    names.push(name);
                }
                self.car_types = true;
                let mut items = vec![INDEX.to_string()];
                let mut entries = vec![(INDEX.to_string(), names.join("\n").into_bytes())];
                for (name, r) in names.iter().zip(body[CAR_FILL..].chunks_exact(size)) {
                    items.push(type_item(name));
                    entries.push((type_item(name), r.to_vec()));
                }
                Some(Claimed { items, entries })
            }
            (None, 0x30220) if !self.presets && body.len() % records::PRESET_SIZE == 0 => {
                self.presets = true;
                Some(Claimed { items: vec![PRESETS.into()], entries: vec![(PRESETS.into(), body.to_vec())] })
            }
            (None, 0x34607) => Some(self.raw("global/parts/slot-groups", "bin", body, false)),
            (Some(_), id) => match (id_of(first)?, id) {
                (0x8003_4602, 0x34603..=0x3460C) => {
                    Some(self.raw(&format!("global/parts/pool-{id:05x}"), "bin", body, false))
                }
                (0x8003_4A10, 0x34A15) if body.len() % records::PART_SIZE == 0 => {
                    Some(self.raw(PERFORMANCE, "toml", body, true))
                }
                (0x8003_4A10, 0x34A1A) => Some(self.raw("global/cars/tuning-unlocks", "bin", body, true)),
                (0x8003_4A10, 0x34A1C) => Some(self.raw("global/parts/costs", "bin", body, true)),
                (0x8003_4A30, 0x34A31) => {
                    self.ai += 1;
                    Some(self.raw(&format!("global/cars/ai-presets/{:03}", self.ai - 1), "bin", body, false))
                }
                (0x8003_4A30, 0x34A32) => Some(self.raw("global/cars/ai-bounds", "bin", body, false)),
                (0x8003_4A30, 0x34A33) => Some(self.raw("global/cars/ai-class-curves", "bin", body, false)),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The chunks of a chunk file as [`ChunkScaffold`] meets them: `f(path, id, is_container, body)` for each, depth
/// first, the path with `#n` after the nth repeat of an id among its siblings.
pub(crate) fn walk(data: &[u8], base: usize, end: usize, parent: &str, f: &mut dyn FnMut(&str, u32, bool, &[u8])) {
    let mut at = base;
    let mut seen: HashMap<u32, u32> = HashMap::new();
    while at + 8 <= end {
        let id = u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        let size = u32::from_le_bytes([data[at + 4], data[at + 5], data[at + 6], data[at + 7]]) as usize;
        if at + 8 + size > end {
            break;
        }
        let rep = seen.entry(id).or_insert(0);
        let name = if *rep == 0 { format!("0x{id:08X}") } else { format!("0x{id:08X}#{rep}") };
        *rep += 1;
        let path = if parent.is_empty() { name } else { format!("{parent}/{name}") };
        let container = id & 0x8000_0000 != 0;
        let body = &data[at + 8..at + 8 + size];
        f(&path, id, container, body);
        if container {
            walk(data, at + 8, at + 8 + size, &path, f);
        }
        at += 8 + size;
    }
}

// ---- the model --------------------------------------------------------------------------------------------------

/// The unit's model: every claimed item's payload by item path.
struct CarsModel(BTreeMap<String, Vec<u8>>);

impl Model for CarsModel {
    fn hash(&self) -> Digest {
        let mut h = xxhash_rust::xxh3::Xxh3::new();
        for (p, b) in &self.0 {
            h.update(&(p.len() as u32).to_le_bytes());
            h.update(p.as_bytes());
            h.update(&(b.len() as u64).to_le_bytes());
            h.update(b);
        }
        Digest::Xxh3_128(h.digest128().to_be_bytes())
    }
}

fn is_globalb(path: &str) -> bool {
    path.eq_ignore_ascii_case(GLOBALB)
}

/// `GlobalB.lzc` of the unit, which the game's career reader unpacks.
fn lzc_of<'a>(input: &'a UnitInput) -> Option<&'a [u8]> {
    input.files.iter().find(|f| f.path.eq_ignore_ascii_case("GLOBAL/GlobalB.lzc")).map(|f| &f.bytes[..])
}

impl Kind for Cars {
    fn name(&self) -> &'static str {
        "cars"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        3
    }

    fn version(&self) -> u32 {
        // Each earlier value was written by a different build, so a set made by either must be re-derived:
        // 2: the career data (`global/career/`), and, in another build, the loader index (`global/cars.tab`);
        // 3: both together (the index covers the car items and the career tables).
        3
    }

    fn scope(&self) -> crate::graduate::multi::Scope {
        crate::graduate::multi::Scope::new(&["global"]).files(&["GLOBAL/GLOBALB.BUN", "GLOBAL/GlobalB.lzc"])
    }

    fn decode(&self, input: &UnitInput) -> Result<Decoded, String> {
        self.decode_plugged(input, &crate::graduate::multi::NoPlug)
    }

    fn decode_plugged(&self, input: &UnitInput, plug: &dyn crate::graduate::multi::Plug) -> Result<Decoded, String> {
        let mut d = Decoded::default();
        for f in &input.files {
            let content_digest = Alg::Xxh3_128.of(&f.bytes);
            if is_globalb(f.path) {
                let reg = Reg::new(&f.bytes, lzc_of(input));
                let items = &mut d.items;
                let mut reg = reg;
                let mut texts: Vec<(String, Vec<u8>)> = Vec::new();
                let sc = ChunkScaffold::build(&f.bytes, "kept", &mut |c| {
                    if let Some(claim) = plug.claim(f, c) {
                        return claim;
                    }
                    match reg.classify(c.path, c.id, c.is_container, c.body) {
                    Some(cl) => {
                        for (p, payload) in &cl.entries {
                            items.push(Item { path: p.clone(), bytes: reg.item_bytes(p, payload), stored: true });
                            if is_text_item(p) {
                                texts.push((p.clone(), payload.clone()));
                            }
                        }
                        Claim::Decode { count: 1, items: cl.items, proof: Proof::Bytes, patches: vec![] }
                    }
                    None => Claim::Default,
                    }
                })
                .map_err(|r| r.to_string())?;
                let by_path: HashMap<&str, &[u8]> = d.items.iter().map(|i| (i.path.as_str(), &i.bytes[..])).collect();
                // Only a text that parses back to its payload gets an entry (the writer's own text always does): the
                // index never stands for a value its text does not hold.
                let mem =
                    crate::graduate::MemItems(d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect());
                let entries: Vec<(&str, u64, &[u8])> = texts
                    .iter()
                    .map(|(p, payload)| (p.as_str(), by_path[p.as_str()], &payload[..]))
                    .filter(|(p, _, want)| payload(&mem, p, None).is_ok_and(|b| b == *want))
                    .map(|(p, text, payload)| (p, text_key(&mem, p, text), payload))
                    .collect();
                if let Some(tab) = make_tab(&entries) {
                    d.items.push(Item { path: LOAD_TAB.into(), bytes: tab, stored: true });
                }
                d.files.push(DecodedFile {
                    original: f.path.to_string(),
                    container: Container::Chunks,
                    content_size: f.bytes.len() as u64,
                    content_digest,
                    nodes: sc.nodes,
                    kept: sc.kept,
                });
            } else {
                // Not the kind's: kept whole, byte for byte (the compressed copy of GLOBALB included).
                let size = f.bytes.len() as u64;
                let mut nodes = Vec::new();
                if size > 0 {
                    let mut n = Node::new("file", 0, size, Fate::Kept);
                    n.kept = Some(KeptRef { file: "kept".into(), offset: 0, count: size, layout: Layout::RawU8 });
                    n.reason = Some("no reader claims it".into());
                    nodes.push(n);
                }
                d.files.push(DecodedFile {
                    original: f.path.to_string(),
                    container: Container::Plain,
                    content_size: size,
                    content_digest,
                    nodes,
                    kept: f.bytes.to_vec(),
                });
            }
        }
        Ok(d)
    }

    fn encode(
        &self,
        _unit: &str,
        items: &dyn ItemSet,
        _original: &str,
        node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        let id = node.path.rsplit('/').next().and_then(id_of).ok_or("a node without a chunk id")?;
        let first = node.items.first().ok_or("a decoded node without items")?;
        let tab_bytes = if node.items.iter().any(|p| is_text_item(p)) { items.get(LOAD_TAB) } else { None };
        let tab = tab_bytes.as_deref().and_then(read_tab);
        let mut body = Vec::new();
        if first.starts_with(crate::career::DIR) {
            body = crate::career::body(payload(items, first, tab.as_ref())?, first);
        } else if first == INDEX {
            body.resize(CAR_FILL, 0x11);
            for p in &node.items[1..] {
                body.extend(payload(items, p, tab.as_ref())?);
            }
        } else {
            body = payload(items, first, tab.as_ref())?;
        }
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        Ok(())
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        if let Some(f) = input.files.iter().find(|f| is_globalb(f.path)) {
            let mut reg = Reg::new(&f.bytes, lzc_of(input));
            walk(&f.bytes, 0, f.bytes.len(), "", &mut |path, id, container, body| {
                if let Some(cl) = reg.classify(path, id, container, body) {
                    m.extend(cl.entries);
                }
            });
        }
        Ok(Box::new(CarsModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        // One pass on the caller's thread: with the loader index the work is a digest and a copy per item, less than
        // starting a thread costs (and on a busy machine the wait for a thread to run is the larger part).
        let tab_bytes = items.get(LOAD_TAB);
        let tab = tab_bytes.as_deref().and_then(read_tab);
        let mut m = BTreeMap::new();
        for p in items.paths() {
            if !(p.starts_with("global/cars/") || p.starts_with("global/parts/") || p.starts_with(crate::career::DIR)) {
                continue;
            }
            let b = payload(items, &p, tab.as_ref())?;
            m.insert(p, b);
        }
        // The index and the type files name each other (CRS.1).
        if let Some(names) = m.get(INDEX) {
            let names = String::from_utf8_lossy(names).into_owned();
            let listed: Vec<String> = names.split('\n').map(type_item).collect();
            let have: Vec<&String> = m.keys().filter(|k| k.starts_with(TYPES)).collect();
            if listed.len() != have.len() || !listed.iter().all(|l| m.contains_key(l)) {
                return Err("CRS.1 index.toml and types/ name other cars".into());
            }
        } else if m.keys().any(|k| k.starts_with(TYPES)) {
            return Err("CRS.1 types/ without index.toml".into());
        }
        Ok(Box::new(CarsModel(m)))
    }
}

#[cfg(test)]
mod tests;
