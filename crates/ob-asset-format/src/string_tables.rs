//! The languages' string tables as open files: kind `strings` (docs/modding/asset-format/text.md §3.1–3.3). Chunk
//! `0x39000` of `LANGUAGES/<Lang>.bin` becomes `text/<language>/strings.toml` (`ob.strings/1.0`: every string by the
//! hash of its label, in the original's text order) and `charmap.bin` (the language's character map as it is), with
//! the unit's manifest `language.toml` (`ob.language/1.0`).
//!
//! A string is written as the text the game shows; where the text would not give the stored bytes back (every Korean
//! string: its map is not one the engine reads) it is written as its bytes and decoded when the file is read, as the
//! parser does. A table that does not come back byte for byte stays whole.
//!
//! [`load`] is the game's reader: the open items where the mounted base set holds them, else the original's chunk.
//! The strings a mod pack gives are another module's ([`crate::strings`]).

use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::region_items::chunks_of;
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::roads_text::{BytesModel, put_u32, u16_at, u32_at};
use crate::strings::{LANGUAGE_SCHEMA, SCHEMA, hash_word, text_problem, toml_string};
use crate::ui::tree::{self, Rd};
use crate::{Refusal, Rule};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// The folder of the engine's reader the items are served under ([`ob_core::game_fs::items_of`]).
pub const FOLDER: &str = "strings";
const STRINGS: &str = "STRINGS.TOML";
const CHARMAP: &str = "CHARMAP.BIN";
/// The chunk of a language file that holds its string table.
pub const TABLE: u32 = 0x0003_9000;
const FONT: u32 = 0x0003_0201;
/// The character-map region: a `u32` and 3,072 `u16` entries.
const CHARMAP_LEN: usize = 4 + 2 * 3072;
const HEAD: usize = 16;
const TABLE_AT: usize = HEAD + CHARMAP_LEN;
const MAX_STRINGS: usize = 1 << 20;

/// The language key of a file of `LANGUAGES/` (`english` for `LANGUAGES/English.bin`).
fn language_of(path: &str) -> Option<String> {
    let (dir, file) = path.rsplit_once('/')?;
    let stem = file.len().checked_sub(4).filter(|&n| file.is_char_boundary(n))?;
    (dir.eq_ignore_ascii_case("LANGUAGES") && file[stem..].eq_ignore_ascii_case(".bin"))
        .then(|| file[..stem].to_ascii_lowercase())
        .filter(|k| k != "languagetextures" && crate::strings::valid_language_key(k))
}

/// The items of a game file's string table, as `(what the layer names it, item path)`.
pub(crate) fn items_of_file(path: &str) -> Vec<(&'static str, String)> {
    let Some(l) = language_of(path) else { return Vec::new() };
    vec![(STRINGS, format!("text/{l}/strings.toml")), (CHARMAP, format!("text/{l}/charmap.bin"))]
}

// ---- the original's texts ---------------------------------------------------------------------------------------

/// The map the engine converts a language's texts through: the region when its first word is 256, None for every other
/// (each byte is then its own character).
fn map_of(region: &[u8]) -> Option<&[u8]> {
    (region.len() >= 4 + 512 && u32_at(region, 0) == 256).then_some(region)
}

/// 0x50D3C0, the language text converter (ECX = the map: u32 256, then
/// u16 entries). Per byte `c`: under 0x80 it is itself; else `v =
/// entry[c]`: 0 keeps the byte, ≥ 0x80 is the character, and 1..0x7F is a
/// double-byte lead: the next byte `d` is always taken, and under 0x80
/// gives '_' (the error flag), else the u16 at map + 2·((v << 7) + d) −
/// 0xFC (entry v·128 + d − 0x80), '_' when that is 0. The text ends at the
/// first character 0 written — a '_' from a lead before the NUL runs on.
/// Without a map (0x43E000) every byte is itself. The global 0x838530 that
/// makes every byte itself is taken as clear (its writer is not traced).
pub fn decode(map: Option<&[u8]>, text: &[u8]) -> String {
    let entry = |m: &[u8], k: usize| m.get(4 + 2 * k..6 + 2 * k).map_or(0, |w| u16::from_le_bytes([w[0], w[1]]));
    let mut out = String::new();
    let mut i = 0;
    while let Some(&c) = text.get(i) {
        i += 1;
        let ch: u32 = match map {
            Some(m) if c >= 0x80 => {
                let v = entry(m, usize::from(c));
                if v == 0 {
                    u32::from(c)
                } else if v >= 0x80 {
                    u32::from(v)
                } else {
                    let d = text.get(i).copied().unwrap_or(0);
                    i += 1;
                    if d < 0x80 {
                        u32::from(b'_')
                    } else {
                        match entry(m, (usize::from(v) << 7) + usize::from(d) - 0x80) {
                            0 => u32::from(b'_'),
                            w => u32::from(w),
                        }
                    }
                }
            }
            _ => u32::from(c),
        };
        if ch == 0 {
            break;
        }
        out.push(char::from_u32(ch).unwrap_or('_'));
    }
    out
}

/// The single byte each character of a language is stored as (its map turned round; a character two bytes give is the
/// lower one's).
fn encoder(map: &[u8]) -> HashMap<char, u8> {
    let mut m = HashMap::new();
    for b in (0x80..=0xFFu8).rev() {
        let c = match u16_at(map, 4 + 2 * usize::from(b)) {
            0 => u32::from(b),
            v if v >= 0x80 => u32::from(v),
            _ => continue,
        };
        if let Some(c) = char::from_u32(c) {
            m.insert(c, b);
        }
    }
    m
}

fn encode_text(enc: &HashMap<char, u8>, s: &str) -> Option<Vec<u8>> {
    s.chars().map(|c| if (c as u32) < 0x80 { Some(c as u8) } else { enc.get(&c).copied() }).collect()
}

/// A little-endian u32 of the table, 0 past its end (fuzz: counts and offsets come from the file).
fn read_u32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
}

/// The strings of a language file as the engine reads them, by the hash of their label.
///
/// ```text
/// u32 header size (16)   u32 count   u32 table offset   u32 text offset
/// u32 256, then u16 entries: the character map (a non-zero entry is the
///   code point a byte shows as: English maps 0x81 ’, 0x82 ™, 0x83 –,
///   0x84 ”, 0x86 …, 0x87 “, 0x88 „; zero keeps the byte; 1..0x7F
///   starts a double-byte pair, see [`decode`]; bytes under 0x80 are
///   never mapped)
/// table: count × { u32 hash, u32 offset into the text }, sorted by hash
/// text:  NUL-terminated texts
/// ```
pub fn parse_original(file: &[u8]) -> Result<HashMap<u32, String>, String> {
    let chunk =
        ob_formats::formats::bundle::chunks(file, 0).find(|c| c.id == TABLE).ok_or("no string table")?;
    let b = chunk.body;
    // At most as many entries as the table has room for.
    let count = (read_u32(b, 4) as usize).min(b.len().saturating_sub(read_u32(b, 8) as usize) / 8);
    let table = read_u32(b, 8) as usize;
    let text = read_u32(b, 12) as usize;
    // The character map after the header (Wine, menus15: Options' "EA
    // GAMES\x82 TRAX" shows "EA GAMES™ TRAX"). The chunk handler 0x5125B0
    // keeps it at 0x8383DC (the u32 256, then the u16 entries) and the
    // FE texts convert through 0x50D3C0 ([`decode`]).
    let hdr = read_u32(b, 0) as usize;
    let map = (b.len() >= hdr + 4 + 512 && read_u32(b, hdr) == 256).then(|| &b[hdr..]);
    let mut out = HashMap::with_capacity(count);
    for i in 0..count {
        let hash = read_u32(b, table + i * 8);
        let at = text + read_u32(b, table + i * 8 + 4) as usize;
        out.insert(hash, decode(map, &b[at.min(b.len())..]));
    }
    Ok(out)
}

// ---- the open file ----------------------------------------------------------------------------------------------

/// What one string of the file holds.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stored {
    Text(String),
    /// The original's bytes without the NUL.
    Bytes(Vec<u8>),
}

/// A string table: (hash, string) in the texts' order.
struct Table(Vec<(u32, Stored)>);

/// A table's body taken apart: the character-map region and (hash, stored bytes) in text order. None for a layout
/// the encoder does not write.
fn split(b: &[u8]) -> Option<(&[u8], Vec<(u32, &[u8])>)> {
    if b.len() < TABLE_AT {
        return None;
    }
    let count = u32_at(b, 4) as usize;
    let text_at = TABLE_AT + count.checked_mul(8)?;
    if u32_at(b, 0) as usize != HEAD || u32_at(b, 8) as usize != TABLE_AT || u32_at(b, 12) as usize != text_at {
        return None;
    }
    let texts = b.get(text_at..)?;
    let mut rows: Vec<(u32, u32)> = b[TABLE_AT..text_at].chunks_exact(8).map(|r| (u32_at(r, 0), u32_at(r, 4))).collect();
    rows.sort_by_key(|r| r.1);
    let mut out = Vec::with_capacity(count);
    for (hash, at) in rows {
        let t = texts.get(at as usize..)?;
        out.push((hash, &t[..t.iter().position(|&c| c == 0)?]));
    }
    Some((&b[HEAD..TABLE_AT], out))
}

/// The chunk's body from the map region and the strings' bytes in text order.
fn join(region: &[u8], texts: &[(u32, std::borrow::Cow<[u8]>)]) -> Vec<u8> {
    let text_at = TABLE_AT + 8 * texts.len();
    let mut out = Vec::with_capacity(text_at + texts.iter().map(|t| t.1.len() + 1).sum::<usize>() + 3);
    [HEAD, texts.len(), TABLE_AT, text_at].iter().for_each(|&x| put_u32(&mut out, x as u32));
    out.extend_from_slice(region);
    let mut rows = Vec::with_capacity(texts.len());
    let mut at = 0u32;
    for (h, t) in texts {
        rows.push((*h, at));
        at += t.len() as u32 + 1;
    }
    rows.sort_unstable();
    for (h, at) in rows {
        put_u32(&mut out, h);
        put_u32(&mut out, at);
    }
    for (_, t) in texts {
        out.extend_from_slice(t);
        out.push(0);
    }
    out.resize(out.len().next_multiple_of(4), 0);
    out
}

fn write(table: &Table) -> String {
    let mut o = String::with_capacity(table.0.len() * 80);
    o.push_str(&format!("schema = \"{SCHEMA}\"\n"));
    for (hash, s) in &table.0 {
        o.push_str(&format!("\n[[string]]\nhash = \"{}\"\n", hash_word(*hash)));
        match s {
            Stored::Text(t) => o.push_str(&format!("text = {}\n", toml_string(t))),
            Stored::Bytes(b) => o.push_str(&format!("bytes = \"{}\"\n", crate::cars::hex(b))),
        }
    }
    o
}

fn refuse(rule: Rule, hash: u32, why: &str) -> Refusal {
    Refusal::new(rule, format!("string {}: {why}", hash_word(hash)))
}

fn parse(src: &str) -> Result<Table, Refusal> {
    let doc = tree::parse(src)?;
    let mut r = Rd::new(&doc.root, &doc.nums);
    crate::ui::package::check_schema(&mut r, "strings", 0)?;
    let rows = r.tables("string", MAX_STRINGS)?.unwrap_or_default();
    r.finish()?;
    let mut seen = std::collections::HashSet::with_capacity(rows.len());
    let mut out = Vec::with_capacity(rows.len());
    for mut t in rows {
        let hash = t.hash("hash")?.ok_or_else(|| tree::missing("hash"))?;
        if let Some(l) = t.str("label")?
            && !(crate::strings::valid_label(l) && crate::strings::label_matches(l, hash))
        {
            return Err(refuse(Rule::Txt4, hash, "the label does not give the hash"));
        }
        let (text, bytes) = (t.str("text")?, t.str("bytes")?);
        t.finish()?;
        if !seen.insert(hash) {
            return Err(refuse(Rule::Txt2, hash, "in the file twice"));
        }
        out.push((
            hash,
            match (text, bytes) {
                (Some(_), Some(_)) => return Err(refuse(Rule::Txt3, hash, "both `text` and `bytes`")),
                (None, Some(b)) => match crate::cars::unhex(b) {
                    Some(b) if !b.contains(&0) => Stored::Bytes(b),
                    _ => return Err(refuse(Rule::Txt3, hash, "`bytes` is not `hex:` text without a zero byte")),
                },
                (t, None) => {
                    let t = t.unwrap_or_default();
                    if let Some(why) = text_problem(t) {
                        return Err(refuse(Rule::Txt5, hash, &why));
                    }
                    Stored::Text(t.to_string())
                }
            },
        ));
    }
    Ok(Table(out))
}

fn charmap(b: &[u8]) -> Result<&[u8], Refusal> {
    if b.len() == CHARMAP_LEN { Ok(b) } else { Err(Refusal::new(Rule::Txt6, format!("{} bytes", b.len()))) }
}

/// The chunk's body the two items stand for.
fn encoded(text: &str, region: &[u8]) -> Result<Vec<u8>, Refusal> {
    let enc = encoder(charmap(region)?);
    let table = parse(text)?;
    let mut rows = Vec::with_capacity(table.0.len());
    for (h, s) in table.0 {
        rows.push((
            h,
            match s {
                Stored::Bytes(b) => b.into(),
                Stored::Text(t) => {
                    encode_text(&enc, &t).ok_or_else(|| refuse(Rule::Txt5, h, "a character the language's map lacks"))?.into()
                }
            },
        ));
    }
    Ok(join(region, &rows))
}

/// The strings of the open file, by hash, as [`parse_original`] gives the original's.
fn open_strings(text: &str, region: &[u8]) -> Result<HashMap<u32, String>, Refusal> {
    let map = map_of(charmap(region)?);
    let one = |s| match s {
        Stored::Text(t) => t,
        Stored::Bytes(b) => decode(map, &b),
    };
    Ok(parse(text)?.0.into_iter().map(|(h, s)| (h, one(s))).collect())
}

/// The text and the map region of a table's body, when they give the body back byte for byte.
fn plan(body: &[u8]) -> Option<(String, &[u8])> {
    let (region, texts) = split(body)?;
    let map = map_of(region);
    let enc = map.map(encoder);
    let one = |b: &[u8]| {
        // The text form only where the game's own map is proven to give the bytes back (text.md §3.3).
        let text = enc.as_ref().and_then(|e| {
            let t = decode(map, b);
            (text_problem(&t).is_none() && encode_text(e, &t).as_deref() == Some(b)).then_some(t)
        });
        text.map_or_else(|| Stored::Bytes(b.to_vec()), Stored::Text)
    };
    let text = write(&Table(texts.iter().map(|(h, b)| (*h, one(b))).collect()));
    (encoded(&text, region).ok()? == body).then_some((text, region))
}

/// The unit's manifest for the language file `path`.
fn manifest(path: &str, file: &[u8]) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let name = &name[..name.len() - 4];
    let role = match name.to_ascii_lowercase().as_str() {
        "labels" => "labels",
        "largest" => "layout_test",
        _ => "player",
    };
    let mut o = format!(
        "schema = \"{LANGUAGE_SCHEMA}\"\nname = {}\nrole = \"{role}\"\noriginal = {}\n",
        toml_string(name),
        toml_string(path)
    );
    o.push_str("charmap = { file = \"charmap.bin\", offset = 0, count = 1, layout = \"charmap_region\" }\nfonts = [");
    let mut any = false;
    for f in chunks_of(file, &[FONT]).iter().filter_map(|c| crate::ui::font::FontDoc::from_bytes(c.body)) {
        o.push_str(&format!("\n  \"font:{}\",", f.name));
        any = true;
    }
    o.push_str(if any { "\n]\n" } else { "]\n" });
    o
}

// ---- the kind ---------------------------------------------------------------------------------------------------

pub struct StringTables;

pub static STRING_TABLES: StringTables = StringTables;

struct StringSession;

impl Session for StringSession {
    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        // The one table the engine reads: the file's first, at the top level.
        if c.path.contains('/') || chunks_of(&file.bytes, &[TABLE]).first()?.at != c.offset {
            return None;
        }
        let [strings, map] = &items_of_file(file.path)[..] else { return None };
        let (text, region) = plan(c.body)?;
        let language = strings.1.replace("strings.toml", "language.toml");
        Some(Taken {
            claim: Claim::Decode {
                count: 1,
                items: vec![strings.1.clone(), map.1.clone()],
                proof: Proof::Bytes,
                patches: vec![],
            },
            items: vec![
                Item { path: strings.1.clone(), bytes: text.into_bytes(), stored: true },
                Item { path: map.1.clone(), bytes: region.to_vec(), stored: true },
                Item { path: language, bytes: manifest(file.path, &file.bytes).into_bytes(), stored: true },
            ],
        })
    }
}

fn utf8<'a>(path: &str, b: &'a [u8]) -> Result<&'a str, String> {
    std::str::from_utf8(b).map_err(|_| format!("{path}: not UTF-8 text"))
}

/// The strings by hash, as the bytes the two models are compared by.
fn model_bytes(m: HashMap<u32, String>) -> Vec<u8> {
    let mut o = Vec::new();
    for (h, t) in m.into_iter().collect::<BTreeMap<_, _>>() {
        put_u32(&mut o, h);
        put_u32(&mut o, t.len() as u32);
        o.extend_from_slice(t.as_bytes());
    }
    o
}

/// What a language file makes of itself, its fonts' text with it (thousandths, measured on the reference set): the
/// scripts with few characters or several bytes a character grow the most, the rest between 1.70 and 1.86 times.
const GROWTH: &[(&str, u32)] = &[
    ("LANGUAGES/Chinese*.bin", 5950),
    ("LANGUAGES/Japanese*.bin", 5450),
    ("LANGUAGES/Thai*.bin", 4750),
    ("LANGUAGES/Korean*.bin", 3450),
    ("LANGUAGES/Labels*.bin", 2600),
    ("LANGUAGES/LanguageTextures.bin", crate::graduate::estimate::PLAIN),
    ("LANGUAGES/*.bin", 1900),
];

impl Kind for StringTables {
    fn name(&self) -> &'static str {
        "strings"
    }

    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, GROWTH, crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        10
    }

    fn version(&self) -> u32 {
        1
    }

    fn scope(&self) -> Scope {
        Scope::new(&["text-*"]).files(&["LANGUAGES/*.bin"]).chunks(Chunks::Ids(&[TABLE]))
    }

    fn session<'a>(&'a self, _input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(StringSession))
    }

    fn encode(&self, _unit: &str, items: &dyn ItemSet, _original: &str, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        let [text, map] = &node.items[..] else { return Err("a string table names its text and its map".into()) };
        let get = |p: &str| items.get(p).ok_or_else(|| format!("no item {p}"));
        let body = encoded(utf8(text, &get(text)?)?, &get(map)?).map_err(|r| format!("{text}: {r}"))?;
        crate::region_items::put_chunk(TABLE, &body, out);
        Ok(())
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in &input.files {
            if chunks_of(&f.bytes, &[TABLE]).first().and_then(|c| plan(c.body)).is_none() {
                continue;
            }
            if let Some((_, item)) = items_of_file(f.path).into_iter().next() {
                m.insert(item, model_bytes(parse_original(&f.bytes)?));
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for p in items.paths().into_iter().filter(|p| p.starts_with("text/") && p.ends_with("/strings.toml")) {
            let map = p.replace("strings.toml", "charmap.bin");
            let region = items.get(&map).ok_or_else(|| format!("no item {map}"))?;
            let text = items.get(&p).ok_or("item vanished")?;
            let strings = open_strings(utf8(&p, &text)?, &region).map_err(|r| format!("{p}: {r}"))?;
            m.insert(p, model_bytes(strings));
        }
        Ok(Box::new(BytesModel(m)))
    }
}

// ---- the game's reader ------------------------------------------------------------------------------------------

/// The strings of the language file at `path` (`LANGUAGES/<Lang>.bin`), by the hash of their label: from the open
/// items where the mounted base set holds them, else from the original file. The result is the same either way.
pub fn load(path: &Path) -> Result<HashMap<u32, String>, String> {
    let items = ob_core::game_fs::items_of(path, FOLDER);
    let get = |n: &str| items.iter().find(|i| i.0 == n).map(|i| &i.1);
    if let (Some(text), Some(map)) = (get(STRINGS), get(CHARMAP)) {
        match utf8(STRINGS, text).and_then(|t| open_strings(t, map).map_err(|r| r.to_string())) {
            Ok(m) => return Ok(m),
            Err(e) => {
                log::warn!("{}: the open strings are not used ({e}); the original file is read", path.display());
            }
        }
    }
    let bytes = ob_core::game_fs::read_file(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    parse_original(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests;
