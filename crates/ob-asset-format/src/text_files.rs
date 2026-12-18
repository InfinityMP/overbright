//! The small text files as open files: kind `text-files` (docs/modding/asset-format/text.md §3.4–3.7).
//!
//! | Original | Item |
//! |---|---|
//! | `CREDITS/<FILE>.TXT` | `text/<language>/credits/<FILE>.toml` (`ob.credits/1.0`) |
//! | `LANGUAGES/agree.<ext>`, `agree-ucs2.chi` | `text/<language>/legal/<file>.toml` (`ob.legal-text/1.0`) |
//! | `memcard/LOCALE_<LOCALE>.loc` | `text/<locale>/memcard.toml` (`ob.memcard-text/1.0`) |
//! | `SUBTITLES/<NAME>` | `movies/subtitles/<NAME>.toml` (`ob.subtitles/1.0`) |
//!
//! Each file is one node whose bytes the encoder writes back exactly; a file it cannot write back stays whole.
//! [`credits`] and [`memcard`] are the game's readers: the open item where the mounted base set holds it, else the
//! original file. The licence texts and the subtitle cues have no reader in the game (text.md §1).

use crate::digest::Alg;
use crate::graduate::multi::{Scope, kept_whole};
use crate::graduate::{Decoded, DecodedFile, InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{Container, Fate, Node, Proof};
use crate::roads_text::{BytesModel, Tab, put_u16, put_u32, u16_at, u32_at};
use crate::strings::{LANGUAGE_SCHEMA, toml_string};
use crate::text::{self, Supported};
use crate::{Refusal, Rule};
use std::collections::BTreeMap;
use std::path::Path;

/// The folder of the engine's readers the items are served under ([`ob_core::game_fs::items_of`]).
pub const FOLDER: &str = "text-files";
const REST: &str = "TEXT.TOML";
const MAX_LINE: usize = 4096;
const MAX_LINES: usize = 100_000;
const MAX_SAVE_TEXT: usize = 1024;
/// The locales that have save-library texts and no string table in the original: their unit's `language.toml` comes
/// with the save texts (the others' comes with their strings).
const SAVE_TEXT_LOCALES: [(&str, &str); 7] = [
    ("brazilian_portuguese", "Brazilian Portuguese"),
    ("czech", "Czech"),
    ("finnish", "Finnish"),
    ("greek", "Greek"),
    ("norwegian", "Norwegian"),
    ("polish", "Polish"),
    ("portuguese", "Portuguese"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Credits,
    Legal,
    Memcard,
    Subtitles,
}

/// What the game file `path` is and the item it becomes.
fn place(path: &str) -> Option<(What, String)> {
    let (dir, file) = path.rsplit_once('/')?;
    let unit = crate::import::unit_of(path);
    let language = unit.strip_prefix("text-").filter(|l| crate::strings::valid_language_key(l));
    let is = |d: &str| dir.eq_ignore_ascii_case(d);
    let upper = file.to_ascii_uppercase();
    if is("CREDITS") && upper.ends_with(".TXT") {
        Some((What::Credits, format!("text/{}/credits/{}.toml", language?, &file[..file.len() - 4])))
    } else if is("LANGUAGES") && upper.starts_with("AGREE") {
        Some((What::Legal, format!("text/{}/legal/{file}.toml", language?)))
    } else if is("memcard") && upper.starts_with("LOCALE_") && upper.ends_with(".LOC") {
        Some((What::Memcard, format!("text/{}/memcard.toml", language?)))
    } else if is("SUBTITLES") {
        Some((What::Subtitles, format!("movies/subtitles/{file}.toml")))
    } else {
        None
    }
}

fn what_of_item(item: &str) -> Option<What> {
    if !item.ends_with(".toml") {
        None
    } else if item.starts_with("movies/subtitles/") {
        Some(What::Subtitles)
    } else if item.starts_with("text/") && item.contains("/credits/") {
        Some(What::Credits)
    } else if item.starts_with("text/") && item.contains("/legal/") {
        Some(What::Legal)
    } else if item.starts_with("text/") && item.ends_with("/memcard.toml") {
        Some(What::Memcard)
    } else {
        None
    }
}

/// The items of a game file, as `(what the layer names it, item path)`.
pub(crate) fn items_of_file(path: &str) -> Vec<(&'static str, String)> {
    place(path).map(|(_, item)| (REST, item)).into_iter().collect()
}

// ---- lines of text ----------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    Windows1252,
    Utf8,
    Utf16,
}

impl Encoding {
    const ALL: [(Encoding, &str); 3] =
        [(Encoding::Windows1252, "windows-1252"), (Encoding::Utf8, "utf-8"), (Encoding::Utf16, "utf-16le")];

    fn word(self) -> &'static str {
        Encoding::ALL.iter().find(|e| e.0 == self).map_or("", |e| e.1)
    }
}

/// The characters Windows-1252 shows for the bytes 0x80 to 0x9F; 0 for the five it leaves undefined.
const CP1252: [u16; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017D, 0, 0,
    0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
];

fn utf16(b: &[u8]) -> Option<String> {
    if !b.len().is_multiple_of(2) {
        return None;
    }
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16(&units).ok()
}

/// A file of lines: credits and licence texts.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Lines {
    encoding: Encoding,
    bom: bool,
    crlf: bool,
    lines: Vec<String>,
}

impl Lines {
    /// The file `b` in `encoding`, None when it is not in it or its line endings are mixed.
    fn read(b: &[u8], encoding: Encoding) -> Option<Lines> {
        let mark: &[u8] = match encoding {
            Encoding::Windows1252 => &[],
            Encoding::Utf8 => &[0xEF, 0xBB, 0xBF],
            Encoding::Utf16 => &[0xFF, 0xFE],
        };
        let bom = !mark.is_empty() && b.starts_with(mark);
        let b = if bom { &b[mark.len()..] } else { b };
        let text = match encoding {
            Encoding::Utf8 => std::str::from_utf8(b).ok()?.to_string(),
            Encoding::Utf16 => utf16(b)?,
            Encoding::Windows1252 => b
                .iter()
                .map(|&c| match c {
                    0x80..=0x9F => Some(CP1252[usize::from(c) - 0x80]).filter(|&v| v != 0).and_then(|v| char::from_u32(v.into())),
                    c => Some(char::from(c)),
                })
                .collect::<Option<String>>()?,
        };
        let crlf = text.contains("\r\n");
        let lines: Vec<String> = text.split(if crlf { "\r\n" } else { "\n" }).map(str::to_string).collect();
        let l = Lines { encoding, bom, crlf, lines };
        (l.check().is_ok() && !l.lines[0].starts_with('\u{FEFF}')).then_some(l)
    }

    fn check(&self) -> Result<(), Refusal> {
        for (i, l) in self.lines.iter().enumerate() {
            let no = |rule, why: &str| Err(Refusal::new(rule, format!("line {}: {why}", i + 1)).in_field("lines"));
            if l.contains(['\r', '\n']) {
                return no(Rule::Txt7, "a line holds a line break");
            }
            if l.contains('\0') || l.len() > MAX_LINE {
                return no(Rule::Txt5, "a NUL, or longer than 4,096 bytes");
            }
        }
        if self.lines.is_empty() || self.lines.len() > MAX_LINES {
            return Err(Refusal::new(Rule::Conv12, "1 to 100,000 lines are expected").in_field("lines"));
        }
        Ok(())
    }

    fn encode(&self) -> Result<Vec<u8>, Refusal> {
        let text = self.lines.join(if self.crlf { "\r\n" } else { "\n" });
        Ok(match self.encoding {
            Encoding::Utf8 => {
                let mut o = if self.bom { vec![0xEF, 0xBB, 0xBF] } else { Vec::new() };
                o.extend_from_slice(text.as_bytes());
                o
            }
            Encoding::Utf16 => {
                let mut o = if self.bom { vec![0xFF, 0xFE] } else { Vec::new() };
                text.encode_utf16().for_each(|u| put_u16(&mut o, u));
                o
            }
            Encoding::Windows1252 => text
                .chars()
                .map(|c| match c as u32 {
                    v @ (0..=0x7F | 0xA0..=0xFF) => Some(v as u8),
                    v => CP1252.iter().position(|&x| x != 0 && u32::from(x) == v).map(|i| 0x80 + i as u8),
                })
                .collect::<Option<Vec<u8>>>()
                .ok_or_else(|| Refusal::new(Rule::Txt7, "a character Windows-1252 cannot write").in_field("lines"))?,
        })
    }

    fn write(&self, what: What) -> String {
        let mut o = String::new();
        if what == What::Credits {
            o.push_str("schema = \"ob.credits/1.0\"\n");
        } else {
            o.push_str(&format!("schema = \"ob.legal-text/1.0\"\nencoding = \"{}\"\n", self.encoding.word()));
        }
        // Each kind's default is left out (text.md §3.4, §3.5).
        if self.bom != (what == What::Credits) {
            o.push_str(&format!("bom = {}\n", self.bom));
        }
        if !self.crlf {
            o.push_str("line_ending = \"lf\"\n");
        }
        o.push_str("lines = [\n");
        for l in &self.lines {
            o.push_str(&format!("  {},\n", toml_string(l)));
        }
        o.push_str("]\n");
        o
    }

    fn parse(src: &str, what: What) -> Result<Lines, Refusal> {
        let doc = text::parse_toml(src)?;
        let credits = what == What::Credits;
        let kind = if credits { "credits" } else { "legal-text" };
        text::check_schema(&doc, &[Supported { kind, major: 1, minor: 0 }])?;
        let mut t = Tab::new(&doc, "text file");
        t.str("schema")?;
        t.str("op")?;
        let bad = |key: &str, why: &str| Refusal::new(Rule::Conv6, why.to_string()).in_field(key);
        let encoding = if credits {
            Encoding::Utf16
        } else {
            let w = t.str("encoding")?.ok_or_else(|| crate::region_items::missing("text file", "encoding"))?;
            Encoding::ALL.iter().find(|e| e.1 == w).ok_or_else(|| bad("encoding", "windows-1252, utf-8 or utf-16le"))?.0
        };
        let bom = t.bool("bom", credits)?;
        let crlf = match t.str("line_ending")? {
            None | Some("crlf") => true,
            Some("lf") => false,
            Some(_) => return Err(bad("line_ending", "crlf or lf")),
        };
        let a = t.array("lines", MAX_LINES)?.ok_or_else(|| crate::region_items::missing("text file", "lines"))?;
        let lines = a.iter().map(|v| v.as_str().map(str::to_string)).collect::<Option<Vec<_>>>();
        let lines = lines.ok_or_else(|| bad("lines", "an array of strings was expected"))?;
        t.finish()?;
        let l = Lines { encoding, bom, crlf, lines };
        l.check()?;
        Ok(l)
    }
}

// ---- the save library's texts -----------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct SaveTexts {
    locale: String,
    /// What comes before the `LOCL` block.
    header: Vec<u8>,
    /// Each text and how many zero units follow the one that ends it.
    texts: Vec<(String, u8)>,
}

impl SaveTexts {
    fn read(path: &str, b: &[u8]) -> Option<SaveTexts> {
        let file = path.rsplit('/').next()?;
        let locale = file.get(7..file.len() - 4)?.to_ascii_uppercase();
        let at = b.windows(4).position(|w| w == b"LOCL")?;
        let l = &b[at..];
        let n = u32::from_le_bytes(l.get(0xC..0x10)?.try_into().ok()?) as usize;
        let offsets: Vec<usize> =
            l.get(0x10..0x10usize.checked_add(n.checked_mul(4)?)?)?.chunks_exact(4).map(|c| u32_at(c, 0) as usize).collect();
        let mut texts = Vec::new();
        for (i, &o) in offsets.iter().enumerate() {
            let units = l.get(o..offsets.get(i + 1).copied().unwrap_or(l.len()))?;
            let end = units.chunks_exact(2).position(|c| c == [0, 0])? * 2;
            let nul = (units.len() - end) / 2 - 1;
            texts.push((utf16(&units[..end])?, u8::try_from(nul).ok().filter(|&n| n <= 8)?));
        }
        let s = SaveTexts { locale, header: b[..at].to_vec(), texts };
        s.check().is_ok().then_some(s)
    }

    fn check(&self) -> Result<(), Refusal> {
        let bad = |key: &str, why: &str| Err(Refusal::new(Rule::Conv6, why.to_string()).in_field(key));
        let l = &self.locale;
        if l.is_empty() || l.len() > 40 || l.starts_with('_') || !l.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') {
            return bad("locale", "1 to 40 capital letters and _");
        }
        if self.texts.len() > 256 {
            return Err(Refusal::new(Rule::Txt8, format!("{} texts", self.texts.len())).in_field("text"));
        }
        if self.texts.iter().any(|t| t.0.contains('\0') || t.0.len() > MAX_SAVE_TEXT) {
            return Err(Refusal::new(Rule::Txt5, "a NUL, or longer than 1,024 bytes").in_field("text"));
        }
        Ok(())
    }

    fn encode(&self) -> Vec<u8> {
        let mut body = Vec::new();
        let mut offsets = Vec::new();
        for (t, nul) in &self.texts {
            offsets.push(0x10 + 4 * self.texts.len() + body.len());
            t.encode_utf16().for_each(|u| put_u16(&mut body, u));
            body.resize(body.len() + 2 * (usize::from(*nul) + 1), 0);
        }
        let mut o = self.header.clone();
        o.extend_from_slice(b"LOCL");
        put_u32(&mut o, (0x10 + 4 * self.texts.len() + body.len()) as u32);
        put_u32(&mut o, 0);
        put_u32(&mut o, self.texts.len() as u32);
        offsets.iter().for_each(|&x| put_u32(&mut o, x as u32));
        o.extend_from_slice(&body);
        o
    }

    fn write(&self) -> String {
        let mut o = format!("schema = \"ob.memcard-text/1.0\"\nlocale = \"{}\"\n", self.locale);
        if !self.header.is_empty() {
            o.push_str(&format!("header = \"{}\"\n", crate::cars::hex(&self.header)));
        }
        o.push_str("text = [\n");
        for (t, nul) in &self.texts {
            let n = if *nul == 1 { String::new() } else { format!(", extra_nul = {nul}") };
            o.push_str(&format!("  {{ text = {}{n} }},\n", toml_string(t)));
        }
        o.push_str("]\n");
        o
    }

    fn parse(src: &str) -> Result<SaveTexts, Refusal> {
        let doc = text::parse_toml(src)?;
        text::check_schema(&doc, &[Supported { kind: "memcard-text", major: 1, minor: 0 }])?;
        let mut t = Tab::new(&doc, "save texts");
        t.str("schema")?;
        t.str("op")?;
        let locale = t.str("locale")?.ok_or_else(|| crate::region_items::missing("save texts", "locale"))?.to_string();
        let header = match t.str("header")? {
            None => Vec::new(),
            Some(h) => crate::cars::unhex(h)
                .ok_or_else(|| Refusal::new(Rule::Conv6, "`hex:` text was expected").in_field("header"))?,
        };
        if !t.has("text") {
            return Err(crate::region_items::missing("save texts", "text"));
        }
        let mut texts = Vec::new();
        for e in t.tables("text", 65536)? {
            let mut e = Tab::new(e, "text");
            let s = e.str("text")?.ok_or_else(|| crate::region_items::missing("text", "text"))?.to_string();
            texts.push((s, e.int("extra_nul", 0, 8, Some(1))? as u8));
            e.finish()?;
        }
        t.finish()?;
        let s = SaveTexts { locale, header, texts };
        s.check()?;
        Ok(s)
    }
}

// ---- the subtitle cues ------------------------------------------------------------------------------------------

/// The records of one movie's cues: (time, the unread word, the label's hash); the last one's time is 0xFFFF.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Cues {
    cues: Vec<(u16, u16, u32)>,
    end: (u16, u32),
}

const CUE_END: u16 = 0xFFFF;

impl Cues {
    fn read(b: &[u8]) -> Option<Cues> {
        if b.is_empty() || !b.len().is_multiple_of(8) {
            return None;
        }
        let mut cues: Vec<_> = b.chunks_exact(8).map(|r| (u16_at(r, 0), u16_at(r, 2), u32_at(r, 4))).collect();
        let last = cues.pop()?;
        (last.0 == CUE_END && cues.iter().all(|c| c.0 != CUE_END)).then_some(Cues { cues, end: (last.1, last.2) })
    }

    fn encode(&self) -> Vec<u8> {
        let mut o = Vec::new();
        for &(t, u, h) in self.cues.iter().chain([&(CUE_END, self.end.0, self.end.1)]) {
            put_u16(&mut o, t);
            put_u16(&mut o, u);
            put_u32(&mut o, h);
        }
        o
    }

    fn write(&self) -> String {
        let unread = |u: u16| if u == 0 { String::new() } else { format!(", u_0x02 = {u}") };
        let mut o = String::from("schema = \"ob.subtitles/1.0\"\ncue = [\n");
        for &(t, u, h) in &self.cues {
            o.push_str(&format!("  {{ time = {t}, label_hash = \"0x{h:08X}\"{} }},\n", unread(u)));
        }
        o.push_str(&format!("]\nend = {{ label_hash = \"0x{:08X}\"{} }}\n", self.end.1, unread(self.end.0)));
        o
    }

    fn parse(src: &str) -> Result<Cues, Refusal> {
        let doc = text::parse_toml(src)?;
        text::check_schema(&doc, &[Supported { kind: "subtitles", major: 1, minor: 0 }])?;
        let mut t = Tab::new(&doc, "cues");
        t.str("schema")?;
        t.str("op")?;
        fn label(e: &mut Tab) -> Result<u32, Refusal> {
            let s = e.str("label_hash")?.ok_or_else(|| crate::region_items::missing("cue", "label_hash"))?;
            crate::names::parse_hash32(s).map_err(|r| r.in_field("label_hash"))
        }
        let mut cues = Vec::new();
        if !t.has("cue") {
            return Err(crate::region_items::missing("cues", "cue"));
        }
        for e in t.tables("cue", 8191)? {
            let mut e = Tab::new(e, "cue");
            let time = e.int("time", 0, 65535, None)? as u16;
            if time == CUE_END {
                return Err(Refusal::new(Rule::Txt9, "time 65535 is the end record's").in_field("time"));
            }
            let h = label(&mut e)?;
            cues.push((time, e.int("u_0x02", 0, 65535, Some(0))? as u16, h));
            e.finish()?;
        }
        let end = t.table("end")?.ok_or_else(|| crate::region_items::missing("cues", "end"))?;
        let mut e = Tab::new(end, "end");
        let h = label(&mut e)?;
        let end = (e.int("u_0x02", 0, 65535, Some(0))? as u16, h);
        e.finish()?;
        t.finish()?;
        Ok(Cues { cues, end })
    }
}

// ---- the kind ---------------------------------------------------------------------------------------------------

/// The text of the game file, when the file comes back from it byte for byte.
fn plan(what: What, path: &str, b: &[u8]) -> Option<String> {
    let t = match what {
        What::Credits => Lines::read(b, Encoding::Utf16)?.write(what),
        // UTF-16 and UTF-8 by their byte-order marks, else Windows-1252.
        What::Legal => {
            let e = if b.starts_with(&[0xFF, 0xFE]) {
                Encoding::Utf16
            } else if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
                Encoding::Utf8
            } else {
                Encoding::Windows1252
            };
            Lines::read(b, e)?.write(what)
        }
        What::Memcard => SaveTexts::read(path, b)?.write(),
        What::Subtitles => Cues::read(b)?.write(),
    };
    (encoded(what, &t).ok()? == b).then_some(t)
}

/// The game file the text stands for.
fn encoded(what: What, src: &str) -> Result<Vec<u8>, Refusal> {
    match what {
        What::Credits | What::Legal => Lines::parse(src, what)?.encode(),
        What::Memcard => Ok(SaveTexts::parse(src)?.encode()),
        What::Subtitles => Ok(Cues::parse(src)?.encode()),
    }
}

/// What the game's readers (or, for a file without one, the file's own content) make of a file.
fn model(what: What, b: &[u8]) -> Vec<u8> {
    let lines = match what {
        What::Credits => credit_lines(b),
        What::Memcard => save_texts(b),
        What::Legal | What::Subtitles => return b.to_vec(),
    };
    format!("{lines:?}").into_bytes()
}

fn open_model(what: What, src: &str) -> Result<Vec<u8>, Refusal> {
    let lines = match what {
        What::Credits => Lines::parse(src, what)?.lines,
        What::Memcard => SaveTexts::parse(src)?.engine(),
        What::Legal | What::Subtitles => return encoded(what, src),
    };
    Ok(format!("{lines:?}").into_bytes())
}

pub struct TextFiles;

pub static TEXT_FILES: TextFiles = TextFiles;

impl Kind for TextFiles {
    fn name(&self) -> &'static str {
        "text-files"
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
        // The licence texts by name: a pattern would meet the language files' kinds.
        Scope::new(&["text-*", "movies"]).files(&[
            "CREDITS/*",
            "memcard/*",
            "SUBTITLES/*",
            "LANGUAGES/agree.eng",
            "LANGUAGES/agree.usa",
            "LANGUAGES/agree.fre",
            "LANGUAGES/agree.ger",
            "LANGUAGES/agree.ita",
            "LANGUAGES/agree.spa",
            "LANGUAGES/agree.dut",
            "LANGUAGES/agree.swe",
            "LANGUAGES/agree.kor",
            "LANGUAGES/agree.chi",
            "LANGUAGES/agree-ucs2.chi",
        ])
    }

    fn decode(&self, input: &UnitInput) -> Result<Decoded, String> {
        let mut d = Decoded::default();
        for f in &input.files {
            let Some((item, text)) =
                place(f.path).and_then(|(what, item)| plan(what, f.path, &f.bytes).map(|t| (item, t)))
            else {
                d.files.push(kept_whole(f, "a text file that does not read"));
                continue;
            };
            let mut n = Node::new("file", 0, f.bytes.len() as u64, Fate::Decoded);
            n.items = vec![item.clone()];
            n.proof = Some(Proof::Bytes);
            d.files.push(DecodedFile {
                original: f.path.to_string(),
                container: Container::Plain,
                content_size: f.bytes.len() as u64,
                content_digest: Alg::Xxh3_128.of(&f.bytes),
                nodes: vec![n],
                kept: Vec::new(),
            });
            d.items.push(Item { path: item.clone(), bytes: text.into_bytes(), stored: true });
            let save_only = item.strip_suffix("/memcard.toml").and_then(|i| i.strip_prefix("text/"));
            if let Some((key, name)) = save_only.and_then(|k| SAVE_TEXT_LOCALES.iter().find(|l| l.0 == k)) {
                d.items.push(Item {
                    path: format!("text/{key}/language.toml"),
                    bytes: format!("schema = \"{LANGUAGE_SCHEMA}\"\nname = \"{name}\"\nrole = \"save_text\"\n").into_bytes(),
                    stored: true,
                });
            }
        }
        Ok(d)
    }

    fn encode(&self, _unit: &str, items: &dyn ItemSet, _original: &str, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        let path = node.items.first().ok_or("a text file names its item")?;
        let what = what_of_item(path).ok_or_else(|| format!("{path} is not a text file's item"))?;
        let b = items.get(path).ok_or_else(|| format!("no item {path}"))?;
        out.extend_from_slice(&encoded(what, utf8(path, &b)?).map_err(|r| format!("{path}: {r}"))?);
        Ok(())
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let read = |f: &InputFile| {
            let (what, item) = place(f.path)?;
            plan(what, f.path, &f.bytes)?;
            Some((item, model(what, &f.bytes)))
        };
        Ok(Box::new(BytesModel(input.files.iter().filter_map(read).collect())))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for p in items.paths() {
            let Some(what) = what_of_item(&p) else { continue };
            let b = items.get(&p).ok_or("item vanished")?;
            m.insert(p.clone(), open_model(what, utf8(&p, &b)?).map_err(|r| format!("{p}: {r}"))?);
        }
        Ok(Box::new(BytesModel(m)))
    }
}

fn utf8<'a>(path: &str, b: &'a [u8]) -> Result<&'a str, String> {
    std::str::from_utf8(b).map_err(|_| format!("{path}: not UTF-8 text"))
}

// ---- the game's readers -----------------------------------------------------------------------------------------

/// The lines the Credits screen makes of a credits file's bytes.
fn credit_lines(bytes: &[u8]) -> Vec<String> {
    let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let text = String::from_utf16_lossy(&units);
    text.trim_start_matches('\u{FEFF}').split('\n').map(|l| l.trim_end_matches('\r').to_string()).collect()
}

/// The texts of a save library file's bytes ("LOCH" header, "LOCI" index, "LOCL" a count at +0x0C and the strings'
/// offsets from the LOCL tag at +0x10, UTF-16LE, NUL-terminated), no-break spaces read as spaces.
pub fn save_texts(data: &[u8]) -> Vec<String> {
    let Some(at) = data.windows(4).position(|w| w == b"LOCL") else { return Vec::new() };
    let u = |o: usize| data.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let n = u(at + 0xC).unwrap_or(0).min(256);
    (0..n)
        .map(|i| {
            let start = at + u(at + 0x10 + 4 * i).unwrap_or(usize::MAX / 2);
            let units: Vec<u16> = data
                .get(start..)
                .unwrap_or(&[])
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&c| c != 0)
                .collect();
            String::from_utf16_lossy(&units).replace('\u{a0}', " ")
        })
        .collect()
}

impl SaveTexts {
    fn engine(self) -> Vec<String> {
        self.texts.into_iter().map(|t| t.0.replace('\u{a0}', " ")).collect()
    }
}

/// The lines of the credits file at `path` (`CREDITS/UK_ENGLISH.TXT`); a missing file gives one empty line, as the
/// screen always had it.
pub fn credits(path: &Path) -> Vec<String> {
    match crate::region_items::open(path, FOLDER, REST, |s| Lines::parse(s, What::Credits)) {
        Some(l) => l.lines,
        None => credit_lines(&ob_core::game_fs::read_file(path).unwrap_or_default()),
    }
}

/// The save library's texts of the file at `path` (`memcard/LOCALE_ENGLISH.loc`), by index; none when it is missing.
pub fn memcard(path: &Path) -> Vec<String> {
    match crate::region_items::open(path, FOLDER, REST, SaveTexts::parse) {
        Some(t) => t.engine(),
        None => save_texts(&ob_core::game_fs::read_file(path).unwrap_or_default()),
    }
}

/// How many records the cue file at `path` (`SUBTITLES/<NAME>`) holds, its end record with them.
pub fn cue_count(path: &Path) -> Option<usize> {
    match crate::region_items::open(path, FOLDER, REST, Cues::parse) {
        Some(c) => Some(c.cues.len() + 1),
        None => ob_core::game_fs::read_file(path).ok().map(|b| b.len() / 8),
    }
}

/// The lines of a mod pack's credits file (`text/<language>/credits/<FILE>.toml`).
pub fn parse_credits(src: &str) -> Result<Vec<String>, Refusal> {
    Lines::parse(src, What::Credits).map(|l| l.lines)
}

/// The texts of a mod pack's save-texts file (`text/<language>/memcard.toml`), by index.
pub fn parse_memcard(src: &str) -> Result<Vec<String>, Refusal> {
    SaveTexts::parse(src).map(SaveTexts::engine)
}

/// The game file at `path` (credits or save texts) as the text a mod's file starts from: the open item, else the
/// original's content in the same form. None when there is no such file or it does not read.
pub fn file_text(path: &Path, game_path: &str) -> Option<String> {
    let (what, _) = place(game_path)?;
    let items = ob_core::game_fs::items_of(path, FOLDER);
    if let Some(t) = items.iter().find(|i| i.0 == REST).and_then(|i| std::str::from_utf8(&i.1).ok()) {
        return Some(t.to_string());
    }
    plan(what, game_path, &ob_core::game_fs::read_file(path).ok()?)
}

/// The path in a mod folder of the open file for the game file `game_path` (`CREDITS/UK_ENGLISH.TXT`).
pub fn item_of(game_path: &str) -> Option<String> {
    place(game_path).map(|p| p.1)
}

#[cfg(test)]
mod tests;
