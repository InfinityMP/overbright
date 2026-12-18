//! A front-end font (`ob.font`, docs/modding/asset-format/ui.md §3.2): the original's font chunk as a model that holds
//! every byte of it, its text, and the encoder back. The game's font is what the engine's own reader makes of the
//! encoded chunk.

use super::package::check_schema;
use super::tree::{self, Num, Rd, missing};
use crate::float::write_f32;
use crate::text::toml_string;
use crate::{Refusal, Rule};
use ob_formats::formats::bundle::{read_f32, read_u16, read_u32};
use ob_formats::formats::fe_font;
use ob_formats::formats::fe_font_data::Font;
use std::fmt::Write as _;

pub const SCHEMA: &str = "ob.font/1.0";
const MAGIC: usize = 0x200;
const GLYPHS: usize = 0x80;
/// The flag of 16-byte glyph records, the only form.
const WIDE: u32 = 0x4_0000;
const FLAGS: u32 = 0x0004_0009;
const MAX_TAIL: usize = 4096;

/// The open words of the header: (`FNTF` offset, name, the value every shipped font has, or 0).
const WORDS: [(usize, &str, u32); 5] =
    [(0x04, "u_0x04", 0), (0x20, "u_0x20", u32::MAX), (0x28, "u_0x28", 0), (0x30, "u_0x30", 0), (0x34, "u_0x34", 0)];
const HALVES: [(usize, &str); 3] = [(0x08, "u_0x08"), (0x10, "u_0x10"), (0x12, "u_0x12")];
const FLOATS: [(usize, &str); 3] = [(0x2C, "u_0x2c"), (0x38, "u_0x38"), (0x3C, "u_0x3c")];
const U_0X48: (usize, &str, u32) = (0x48, "u_0x48", 1);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Glyph {
    pub code: u16,
    pub width: u8,
    pub height: u8,
    pub x: u16,
    pub y: u16,
    pub x_offset: i8,
    pub y_offset: i8,
    pub advance: i16,
    pub kerning: Vec<(u16, i8)>,
}

/// A whole font.
#[derive(Clone, Debug, PartialEq)]
pub struct FontDoc {
    pub name: String,
    source: Vec<String>,
    pub texture: String,
    texture_source: Vec<String>,
    line_height: i32,
    flags: u32,
    inv: [u32; 2],
    words: [u32; 5],
    halves: [u16; 3],
    /// Bits.
    floats: [u32; 3],
    u_0x48: u32,
    u_0x4c: [u32; 13],
    tail: Vec<u8>,
    pub(super) glyphs: Vec<Glyph>,
}

pub fn is_name(s: &str) -> bool {
    (1..=63).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
}

/// The strings of a NUL-separated name block; None when it is not in the form [`put_block`] writes.
fn block(b: &[u8]) -> Option<Vec<String>> {
    let end = b.iter().rposition(|&c| c != 0).map_or(0, |i| i + 1);
    let v = b[..end].split(|&c| c == 0).map(|s| std::str::from_utf8(s).ok().map(str::to_string)).collect::<Option<Vec<_>>>()?;
    v.iter().all(|s| !s.is_empty() && s.bytes().all(|c| (0x20..0x7F).contains(&c))).then_some(v)
}

fn put_block(o: &mut Vec<u8>, first: &str, more: &[String]) -> Result<(), String> {
    let from = o.len();
    for s in std::iter::once(first).chain(more.iter().map(String::as_str)) {
        o.extend_from_slice(s.as_bytes());
        o.push(0);
    }
    if o.len() - from > 256 {
        return Err("UI.11 a name block over 256 bytes".into());
    }
    o.resize(from + 256, 0);
    Ok(())
}

impl FontDoc {
    /// The font in the body `b` of a font chunk; None when the model does not hold every byte of it (UI.14).
    pub fn from_bytes(b: &[u8]) -> Option<FontDoc> {
        if b.len() < MAGIC + GLYPHS || &b[MAGIC..MAGIC + 4] != b"FNTF" {
            return None;
        }
        let h = &b[MAGIC..];
        let (mut name, mut texture) = (block(&b[..0x100])?, block(&b[0x100..0x200])?);
        let n = read_u16(h, 0x0A) as usize;
        let table = h.get(GLYPHS..GLYPHS + n * 16)?;
        let mut at = GLYPHS + n * 16;
        let pairs: usize = table.chunks_exact(16).map(|g| g[11] as usize).sum();
        let mut kern: &[u8] = &[];
        if pairs > 0 {
            kern = h.get(at + 4..at + 4 + pairs * 4)?;
            at += 4 + pairs * 4;
        }
        let mut k = kern.chunks_exact(4);
        let glyphs = table
            .chunks_exact(16)
            .map(|g| Glyph {
                code: read_u16(g, 0),
                width: g[2],
                height: g[3],
                x: read_u16(g, 4),
                y: read_u16(g, 6),
                x_offset: g[9] as i8,
                y_offset: g[10] as i8,
                advance: read_u16(g, 14) as i16,
                kerning: k.by_ref().take(g[11] as usize).map(|p| (read_u16(p, 0), p[2] as i8)).collect(),
            })
            .collect();
        let f = FontDoc {
            name: name.remove(0),
            source: name,
            texture: texture.remove(0),
            texture_source: texture,
            line_height: read_u32(h, 0x24) as i32,
            flags: read_u32(h, 0x0C),
            inv: [read_f32(h, 0x40).to_bits(), read_f32(h, 0x44).to_bits()],
            words: WORDS.map(|w| read_u32(h, w.0)),
            halves: HALVES.map(|w| read_u16(h, w.0)),
            floats: FLOATS.map(|w| read_u32(h, w.0)),
            u_0x48: read_u32(h, U_0X48.0),
            u_0x4c: std::array::from_fn(|i| read_u32(h, 0x4C + i * 4)),
            tail: h[at..].to_vec(),
            glyphs,
        };
        (f.check().is_ok() && f.encode().ok()? == b).then_some(f)
    }

    fn check(&self) -> Result<(), Refusal> {
        let no = |f: &str, m: &str| Err(Refusal::new(Rule::Ui11, m).in_field(f));
        if !is_name(&self.name) {
            return no("name", "1 to 63 letters, digits, `_`, `-` and `.` were expected");
        }
        if !is_name(&self.texture) {
            return no("texture", "1 to 63 letters, digits, `_`, `-` and `.` were expected");
        }
        if self.flags & WIDE == 0 {
            return no("flags", "bit 0x40000 (16-byte glyphs) must be set");
        }
        if !self.glyphs.windows(2).all(|w| w[0].code < w[1].code) {
            return no("glyph", "the codes must rise");
        }
        if self.glyphs.iter().any(|g| g.kerning.len() > 255) {
            return no("glyph", "more than 255 pairs on a glyph");
        }
        if self.glyphs.iter().map(|g| g.kerning.len()).sum::<usize>() > 65_535 {
            return no("glyph", "more than 65,535 pairs in the font");
        }
        if self.tail.len() > MAX_TAIL {
            return no("tail", "over 4,096 bytes");
        }
        Ok(())
    }

    /// The font chunk's body.
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let pairs: usize = self.glyphs.iter().map(|g| g.kerning.len()).sum();
        let table = self.glyphs.len() * 16;
        let kern = if pairs > 0 { 4 + pairs * 4 } else { 0 };
        let mut o = Vec::with_capacity(MAGIC + GLYPHS + table + kern + self.tail.len());
        put_block(&mut o, &self.name, &self.source)?;
        put_block(&mut o, &self.texture, &self.texture_source)?;
        let mut h = vec![0u8; GLYPHS];
        let mut put = |at: usize, v: u32| h[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, u32::from_le_bytes(*b"FNTF"));
        for (w, v) in WORDS.iter().zip(self.words) {
            put(w.0, v);
        }
        for (w, v) in FLOATS.iter().zip(self.floats) {
            put(w.0, v);
        }
        put(0x0C, self.flags);
        put(0x14, GLYPHS as u32);
        put(0x18, if pairs > 0 { (GLYPHS + table) as u32 } else { 0 });
        put(0x1C, (GLYPHS + table + kern + self.tail.len()) as u32);
        put(0x24, self.line_height as u32);
        put(0x40, self.inv[0]);
        put(0x44, self.inv[1]);
        put(U_0X48.0, self.u_0x48);
        for (i, v) in self.u_0x4c.iter().enumerate() {
            put(0x4C + i * 4, *v);
        }
        for (at, v) in HALVES.iter().map(|w| w.0).zip(self.halves).chain([(0x0A, self.glyphs.len() as u16)]) {
            h[at..at + 2].copy_from_slice(&v.to_le_bytes());
        }
        o.extend_from_slice(&h);
        let mut first = 0usize;
        for g in &self.glyphs {
            o.extend_from_slice(&g.code.to_le_bytes());
            o.extend_from_slice(&[g.width, g.height]);
            o.extend_from_slice(&g.x.to_le_bytes());
            o.extend_from_slice(&g.y.to_le_bytes());
            o.extend_from_slice(&[0, g.x_offset as u8, g.y_offset as u8, g.kerning.len() as u8]);
            // A glyph without pairs names pair 0.
            let at = if g.kerning.is_empty() { 0 } else { first };
            o.extend_from_slice(&(at as u16).to_le_bytes());
            o.extend_from_slice(&g.advance.to_le_bytes());
            first += g.kerning.len();
        }
        if pairs > 0 {
            o.extend_from_slice(&(pairs as u32).to_le_bytes());
            for g in &self.glyphs {
                for (before, adjust) in &g.kerning {
                    o.extend_from_slice(&before.to_le_bytes());
                    o.extend_from_slice(&[*adjust as u8, g.code as u8]);
                }
            }
        }
        o.extend_from_slice(&self.tail);
        Ok(o)
    }

    /// The font as the engine reads its chunk.
    pub fn engine(&self) -> Result<Font, String> {
        fe_font::parse(&self.encode()?).map_err(|e| e.to_string())
    }

    /// The font's text.
    pub fn write(&self) -> String {
        let mut o = String::with_capacity(self.glyphs.len() * 130 + 1024);
        let list = |v: &[String]| v.iter().map(|s| toml_string(s)).collect::<Vec<_>>().join(", ");
        let _ = writeln!(o, "schema = \"{SCHEMA}\"\nname = {}", toml_string(&self.name));
        if !self.source.is_empty() {
            let _ = writeln!(o, "source = [{}]", list(&self.source));
        }
        let _ = writeln!(o, "texture = {}", toml_string(&self.texture));
        if !self.texture_source.is_empty() {
            let _ = writeln!(o, "texture_source = [{}]", list(&self.texture_source));
        }
        let _ = writeln!(o, "line_height_px = {}", self.line_height);
        if self.flags != FLAGS {
            let _ = writeln!(o, "flags = 0x{:08X}", self.flags);
        }
        let f = |b: u32| write_f32(f32::from_bits(b));
        let _ = writeln!(o, "inv_texture_width = {}\ninv_texture_height = {}", f(self.inv[0]), f(self.inv[1]));
        for (w, v) in WORDS.iter().zip(self.words).chain([(&U_0X48, self.u_0x48)]) {
            if v != w.2 {
                let _ = writeln!(o, "{} = 0x{v:08X}", w.1);
            }
        }
        for (w, v) in HALVES.iter().zip(self.halves) {
            if v != 0 {
                let _ = writeln!(o, "{} = 0x{v:04X}", w.1);
            }
        }
        for (w, v) in FLOATS.iter().zip(self.floats) {
            if v != 1f32.to_bits() {
                let _ = writeln!(o, "{} = {}", w.1, f(v));
            }
        }
        if self.u_0x4c != [0; 13] {
            let _ = writeln!(o, "u_0x4c = [{}]", self.u_0x4c.map(|v| v.to_string()).join(", "));
        }
        if !self.tail.is_empty() {
            let hex: String = self.tail.iter().map(|b| format!("{b:02x}")).collect();
            let _ = writeln!(o, "tail = \"hex:{hex}\"");
        }
        o.push_str("\nglyph = [\n");
        for g in &self.glyphs {
            let _ = write!(
                o,
                "  {{ code = 0x{:04X}, width_px = {}, height_px = {}, x_px = {}, y_px = {}",
                g.code, g.width, g.height, g.x, g.y
            );
            for (k, v) in [("x_offset_px", g.x_offset), ("y_offset_px", g.y_offset)] {
                if v != 0 {
                    let _ = write!(o, ", {k} = {v}");
                }
            }
            let _ = write!(o, ", advance_px = {}", g.advance);
            if !g.kerning.is_empty() {
                let p: Vec<String> = g.kerning.iter().map(|(c, a)| format!("[0x{c:04X}, {a}]")).collect();
                let _ = write!(o, ", kerning = [{}]", p.join(", "));
            }
            o.push_str(" },\n");
        }
        o.push_str("]\n");
        o
    }

    /// The font of a whole file.
    pub fn parse(src: &str) -> Result<FontDoc, Refusal> {
        let doc = tree::parse(src)?;
        let mut r = Rd::new(&doc.root, &doc.nums);
        check_schema(&mut r, "font", 0)?;
        r.str("op")?;
        let name = r.str("name")?.ok_or_else(|| missing("name"))?.to_string();
        let source = r.strings("source")?.unwrap_or_default();
        let texture = r.str("texture")?.ok_or_else(|| missing("texture"))?.to_string();
        let texture_source = r.strings("texture_source")?.unwrap_or_default();
        for (k, v) in [("source", &source), ("texture_source", &texture_source)] {
            if v.iter().any(|s| s.is_empty() || !s.bytes().all(|c| (0x20..0x7F).contains(&c))) {
                return Err(Refusal::new(Rule::Conv6, "printable ASCII strings were expected").in_field(k));
            }
        }
        let line_height = r.i32("line_height_px")?.ok_or_else(|| missing("line_height_px"))?;
        let flags = r.u32("flags")?.unwrap_or(FLAGS);
        let mut inv = [0u32; 2];
        for (d, k) in inv.iter_mut().zip(["inv_texture_width", "inv_texture_height"]) {
            *d = r.f32(k)?.ok_or_else(|| missing(k))?.to_bits();
        }
        let mut words = [0u32; 5];
        for (d, w) in words.iter_mut().zip(&WORDS) {
            *d = r.u32(w.1)?.unwrap_or(w.2);
        }
        let mut halves = [0u16; 3];
        for (d, w) in halves.iter_mut().zip(&HALVES) {
            *d = r.int(w.1, 0, 65_535)?.unwrap_or(0) as u16;
        }
        let mut floats = [0u32; 3];
        for (d, w) in floats.iter_mut().zip(&FLOATS) {
            *d = r.f32(w.1)?.unwrap_or(1.0).to_bits();
        }
        let u_0x48 = r.u32(U_0X48.1)?.unwrap_or(U_0X48.2);
        let mut u_0x4c = [0u32; 13];
        if let Some(n) = r.numbers("u_0x4c")? {
            let w: Option<Vec<u32>> =
                n.iter().map(|n| if let Num::Int(i) = n { u32::try_from(*i).ok() } else { None }).collect();
            u_0x4c = w
                .and_then(|w| w.try_into().ok())
                .ok_or_else(|| Refusal::new(Rule::Conv6, "13 whole numbers were expected").in_field("u_0x4c"))?;
        }
        let tail = match r.str("tail")? {
            None => Vec::new(),
            Some(s) => crate::cars::unhex(s)
                .ok_or_else(|| Refusal::new(Rule::Conv6, "`hex:` text was expected").in_field("tail"))?,
        };
        let mut glyphs = Vec::new();
        for (i, mut t) in r.tables("glyph", 65_535)?.ok_or_else(|| missing("glyph"))?.into_iter().enumerate() {
            let mut g = Glyph::default();
            let done = glyph_code(&mut t).and_then(|c| {
                g.code = c;
                glyph_fields(&mut t, &mut g, true)
            });
            done.and_then(|()| t.finish()).map_err(|r| r.in_field(&format!("glyph[{i}]")))?;
            glyphs.push(g);
        }
        r.finish()?;
        let f = FontDoc {
            name,
            source,
            texture,
            texture_source,
            line_height,
            flags,
            inv,
            words,
            halves,
            floats,
            u_0x48,
            u_0x4c,
            tail,
            glyphs,
        };
        f.check()?;
        Ok(f)
    }
}

pub(super) fn glyph_code(t: &mut Rd) -> Result<u16, Refusal> {
    Ok(t.int("code", 0, 65_535)?.ok_or_else(|| missing("code"))? as u16)
}

/// A glyph's fields over what `g` has.
pub(super) fn glyph_fields(t: &mut Rd, g: &mut Glyph, new: bool) -> Result<(), Refusal> {
    let mut int = |key: &'static str, lo: i64, hi: i64, need: bool| match t.int(key, lo, hi)? {
        None if need && new => Err(missing(key)),
        v => Ok(v),
    };
    if let Some(v) = int("width_px", 0, 255, true)? {
        g.width = v as u8;
    }
    if let Some(v) = int("height_px", 0, 255, true)? {
        g.height = v as u8;
    }
    if let Some(v) = int("x_px", 0, 65_535, true)? {
        g.x = v as u16;
    }
    if let Some(v) = int("y_px", 0, 65_535, true)? {
        g.y = v as u16;
    }
    if let Some(v) = int("x_offset_px", -128, 127, false)? {
        g.x_offset = v as i8;
    }
    if let Some(v) = int("y_offset_px", -128, 127, false)? {
        g.y_offset = v as i8;
    }
    if let Some(v) = int("advance_px", -32_768, 32_767, true)? {
        g.advance = v as i16;
    }
    if let Some(rows) = t.rows("kerning")? {
        g.kerning = rows
            .iter()
            .map(|r| match r[..] {
                [Num::Int(c), Num::Int(a)] => Some((u16::try_from(c).ok()?, i8::try_from(a).ok()?)),
                _ => None,
            })
            .collect::<Option<_>>()
            .ok_or_else(|| Refusal::new(Rule::Conv6, "pairs [previous character, pixels] were expected").in_field("kerning"))?;
    }
    Ok(())
}
