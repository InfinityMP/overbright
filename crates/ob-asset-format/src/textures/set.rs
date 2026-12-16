//! The texture set (`ob.texture-set/1.0`, textures.md §3.2) and the encoder of a plain texture pack (§5): one set is
//! one original pack; the records hold what the pack's 0x7C-byte entries hold that is not derived, and the images
//! hold the pixels. [`encode_plain`] writes the pack chunk from them, byte for byte.

use super::image::Img;
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::texture::PixelFormat;

pub const SCHEMA: &str = "ob.texture-set/1.0";
pub const ENTRY: usize = 0x7C;
pub const FORMAT_RECORD: usize = 0x20;
/// Entry +0x28 in 59,445 textures of the reference install.
pub const DEFAULT_U28: u32 = 0x001A_93CF;

pub const TEXTURE_PACK: u32 = 0xB330_0000;
pub const TPK_HEADER: u32 = 0xB331_0000;
pub const TPK_INFO: u32 = 0x3331_0001;
pub const TPK_HASHES: u32 = 0x3331_0002;
pub const TPK_TEXTURES: u32 = 0x3331_0004;
pub const TPK_FORMATS: u32 = 0x3331_0005;
pub const TPK_DATA_BLOCK: u32 = 0xB332_0000;
pub const TPK_DATA_HEADER: u32 = 0x3332_0001;
pub const TPK_DATA: u32 = 0x3332_0002;

/// What `+0x4A` holds for a format unless the record says otherwise.
pub fn usual_compression(f: PixelFormat) -> u8 {
    match f {
        PixelFormat::Dxt1 => 0x22,
        PixelFormat::Dxt3 => 0x24,
        PixelFormat::Dxt5 => 0x26,
        PixelFormat::Bgra8 => 0x20,
        _ => 0x08,
    }
}

/// One texture's record: the fields of the original's entry that are not derived from the image (textures.md §3.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rec {
    pub hash: u32,
    pub name: String,
    /// The item, relative to the set file's folder.
    pub image: String,
    pub width: u16,
    pub height: u16,
    /// +0x4A when it is not the image format's usual byte (the vinyl images' 0x80 and 0x81); 0 otherwise.
    pub compression: u8,
    pub alpha_usage: u8,
    pub blend: u8,
    pub rendering_order: u8,
    pub late_buckets: u8,
    pub scroll_kind: u8,
    pub step: i16,
    pub speed: [i16; 2],
    pub fixed: [i16; 2],
    pub u28: u32,
    pub u2c: u32,
    pub u4f: u8,
    pub u50: u8,
    pub u57: u8,
    pub u62: i16,
    pub u64: i16,
    /// +0x30 and +0x34 when they differ from the layout rule (§5.4).
    pub data_offset: Option<u32>,
    pub palette_offset: Option<u32>,
}

impl Rec {
    /// The record of an entry; None when the entry holds something the record cannot (bytes the engine fills in at
    /// run time that are not zero, a name that is not text): the pack is then not re-encoded from records.
    pub fn from_entry(e: &[u8]) -> Option<Rec> {
        if e.len() != ENTRY {
            return None;
        }
        let zero = |r: std::ops::Range<usize>| e[r].iter().all(|&b| b == 0);
        if !(zero(0..0x0C) && zero(0x4B..0x4C) && zero(0x53..0x54) && zero(0x66..0x68) && zero(0x68..ENTRY)) {
            return None;
        }
        let field = &e[0x0C..0x24];
        let len = field.iter().position(|&c| c == 0)?;
        if len == 0 || !field[len..].iter().all(|&c| c == 0) || !field[..len].iter().all(|c| (0x20..0x7F).contains(c)) {
            return None;
        }
        let name = String::from_utf8(field[..len].to_vec()).ok()?;
        if !crate::names::is_name(&name) || name.starts_with(' ') || name.ends_with(' ') {
            return None;
        }
        let u32_at = |at: usize| u32::from_le_bytes([e[at], e[at + 1], e[at + 2], e[at + 3]]);
        let i16_at = |at: usize| i16::from_le_bytes([e[at], e[at + 1]]);
        Some(Rec {
            hash: u32_at(0x24),
            name,
            image: String::new(),
            width: u16::from_le_bytes([e[0x44], e[0x45]]),
            height: u16::from_le_bytes([e[0x46], e[0x47]]),
            compression: e[0x4A],
            alpha_usage: e[0x55],
            blend: e[0x56],
            rendering_order: e[0x51],
            late_buckets: e[0x54],
            scroll_kind: e[0x52],
            step: i16_at(0x58),
            speed: [i16_at(0x5A), i16_at(0x5C)],
            fixed: [i16_at(0x5E), i16_at(0x60)],
            u28: u32_at(0x28),
            u2c: u32_at(0x2C),
            u4f: e[0x4F],
            u50: e[0x50],
            u57: e[0x57],
            u62: i16_at(0x62),
            u64: i16_at(0x64),
            data_offset: None,
            palette_offset: None,
        })
    }

    /// The entry for this record and its image, with the offsets of the layout.
    pub fn entry(&self, img: &Img, data_offset: u32, palette_offset: u32) -> [u8; ENTRY] {
        let mut e = [0u8; ENTRY];
        e[0x0C..0x0C + self.name.len()].copy_from_slice(self.name.as_bytes());
        e[0x24..0x28].copy_from_slice(&self.hash.to_le_bytes());
        e[0x28..0x2C].copy_from_slice(&self.u28.to_le_bytes());
        e[0x2C..0x30].copy_from_slice(&self.u2c.to_le_bytes());
        e[0x30..0x34].copy_from_slice(&data_offset.to_le_bytes());
        e[0x34..0x38].copy_from_slice(&palette_offset.to_le_bytes());
        e[0x38..0x3C].copy_from_slice(&(img.data.len() as u32).to_le_bytes());
        let p8 = img.format == PixelFormat::P8;
        e[0x3C..0x40].copy_from_slice(&(if p8 { 1024u32 } else { 0 }).to_le_bytes());
        e[0x40..0x44].copy_from_slice(&(img.format.level_size(img.width, img.height) as u32).to_le_bytes());
        e[0x44..0x46].copy_from_slice(&self.width.to_le_bytes());
        e[0x46..0x48].copy_from_slice(&self.height.to_le_bytes());
        e[0x48] = (31 - u32::from(self.width.max(1)).leading_zeros()) as u8;
        e[0x49] = (31 - u32::from(self.height.max(1)).leading_zeros()) as u8;
        e[0x4A] = self.compression;
        e[0x4C..0x4E].copy_from_slice(&(if p8 { 256u16 } else { 0 }).to_le_bytes());
        e[0x4E] = img.mips as u8;
        e[0x4F] = self.u4f;
        e[0x50] = self.u50;
        e[0x51] = self.rendering_order;
        e[0x52] = self.scroll_kind;
        e[0x54] = self.late_buckets;
        e[0x55] = self.alpha_usage;
        e[0x56] = self.blend;
        e[0x57] = self.u57;
        e[0x58..0x5A].copy_from_slice(&self.step.to_le_bytes());
        e[0x5A..0x5C].copy_from_slice(&self.speed[0].to_le_bytes());
        e[0x5C..0x5E].copy_from_slice(&self.speed[1].to_le_bytes());
        e[0x5E..0x60].copy_from_slice(&self.fixed[0].to_le_bytes());
        e[0x60..0x62].copy_from_slice(&self.fixed[1].to_le_bytes());
        e[0x62..0x64].copy_from_slice(&self.u62.to_le_bytes());
        e[0x64..0x66].copy_from_slice(&self.u64.to_le_bytes());
        e
    }

    /// The 0x20-byte D3D format record (§5.2): derived from the blend byte and the format.
    pub fn format_record(&self, img: &Img) -> [u8; FORMAT_RECORD] {
        let mut r = [0u8; FORMAT_RECORD];
        r[8..12].copy_from_slice(&u32::from(self.blend != 0).to_le_bytes());
        r[12..16].copy_from_slice(&5u32.to_le_bytes());
        r[16..20].copy_from_slice(&(if self.blend == 2 { 2u32 } else { 6 }).to_le_bytes());
        let d3d: [u8; 4] = match img.format {
            PixelFormat::Dxt1 => *b"DXT1",
            PixelFormat::Dxt3 => *b"DXT3",
            PixelFormat::Dxt5 => *b"DXT5",
            PixelFormat::Bgra8 => 21u32.to_le_bytes(),
            _ => 41u32.to_le_bytes(),
        };
        r[20..24].copy_from_slice(&d3d);
        r
    }
}

/// The pack's info record (`0x33310001`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub version: u32,
    pub name: String,
    pub path: String,
}

impl Info {
    pub fn from_record(r: &[u8]) -> Option<Info> {
        if r.len() != ENTRY || !r[0x64..].iter().all(|&b| b == 0) {
            return None;
        }
        let text = |s: &[u8]| -> Option<String> {
            let len = s.iter().position(|&c| c == 0)?;
            (s[len..].iter().all(|&c| c == 0) && s[..len].iter().all(|c| (0x20..0x7F).contains(c)))
                .then(|| String::from_utf8_lossy(&s[..len]).into_owned())
        };
        let info = Info {
            version: u32::from_le_bytes([r[0], r[1], r[2], r[3]]),
            name: text(&r[4..0x20])?,
            path: text(&r[0x20..0x60])?,
        };
        (info.record() == r).then_some(info)
    }

    pub fn record(&self) -> Vec<u8> {
        let mut r = vec![0u8; ENTRY];
        r[0..4].copy_from_slice(&self.version.to_le_bytes());
        let n = self.name.len().min(27);
        r[4..4 + n].copy_from_slice(&self.name.as_bytes()[..n]);
        let p = self.path.len().min(63);
        r[0x20..0x20 + p].copy_from_slice(&self.path.as_bytes()[..p]);
        r[0x60..0x64].copy_from_slice(&bin_hash(&self.path).to_le_bytes());
        r
    }
}

/// A texture set: the pack's info, then the records in the original's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Set {
    pub info: Option<Info>,
    pub textures: Vec<Rec>,
}

fn quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

impl Set {
    /// The set file's text, the same every time.
    pub fn render(&self) -> String {
        use std::fmt::Write;
        let mut t = format!("schema = \"{SCHEMA}\"\n");
        if let Some(i) = &self.info {
            let _ =
                write!(t, "\n[tpk]\nversion = {}\nname = {}\npath = {}\n", i.version, quote(&i.name), quote(&i.path));
        }
        for r in &self.textures {
            let _ = write!(
                t,
                "\n[[texture]]\nhash = \"0x{:08X}\"\nname = {}\nimage = {}\n",
                r.hash,
                quote(&r.name),
                quote(&r.image)
            );
            let _ = writeln!(t, "width_px = {}\nheight_px = {}", r.width, r.height);
            let mut int = |k: &str, v: i64, d: i64| {
                if v != d {
                    let _ = writeln!(t, "{k} = {v}");
                }
            };
            int("alpha_usage", r.alpha_usage.into(), 0);
            int("blend", r.blend.into(), 0);
            int("rendering_order", r.rendering_order.into(), 0);
            int("late_buckets", r.late_buckets.into(), 0);
            int("u_0x28", r.u28.into(), DEFAULT_U28.into());
            int("u_0x2c", r.u2c.into(), 0);
            int("u_0x4f", r.u4f.into(), 0);
            int("u_0x50", r.u50.into(), 0);
            int("u_0x57", r.u57.into(), 1);
            int("u_0x62", r.u62.into(), 256);
            int("u_0x64", r.u64.into(), 256);
            let scrolled = r.scroll_kind != 0 || r.step != 256 || r.speed != [0, 0] || r.fixed != [0, 0];
            if scrolled {
                let _ = writeln!(
                    t,
                    "scroll = {{ kind = {}, step_256th_s = {}, speed_1024th = [{}, {}], fixed_1024th = [{}, {}] }}",
                    r.scroll_kind, r.step, r.speed[0], r.speed[1], r.fixed[0], r.fixed[1]
                );
            }
            let mut tpk = Vec::new();
            if r.compression != 0 {
                tpk.push(format!("compression = {}", r.compression));
            }
            if let Some(o) = r.data_offset {
                tpk.push(format!("data_offset = {o}"));
            }
            if let Some(o) = r.palette_offset {
                tpk.push(format!("palette_offset = {o}"));
            }
            if !tpk.is_empty() {
                let _ = writeln!(t, "tpk = {{ {} }}", tpk.join(", "));
            }
        }
        t
    }
}

// ---- reading a set -----------------------------------------------------------------------------------------------

fn tex(rule: &str, msg: impl std::fmt::Display) -> String {
    format!("{rule} {msg}")
}

fn int<T: TryFrom<i64>>(t: &toml::Table, key: &str, default: i64, at: &str) -> Result<T, String> {
    let v = match t.get(key) {
        None => default,
        Some(v) => v.as_integer().ok_or_else(|| tex("TEX.1", format!("{at}: {key} is not an integer")))?,
    };
    T::try_from(v).map_err(|_| tex("TEX.19", format!("{at}: {key} = {v} is out of range")))
}

fn pair<T: TryFrom<i64> + Copy + Default>(t: &toml::Table, key: &str, at: &str) -> Result<[T; 2], String> {
    let Some(v) = t.get(key) else { return Ok([T::default(); 2]) };
    let a = v
        .as_array()
        .filter(|a| a.len() == 2)
        .ok_or_else(|| tex("TEX.1", format!("{at}: {key} is not two integers")))?;
    let one = |i: usize| {
        a[i].as_integer()
            .and_then(|n| T::try_from(n).ok())
            .ok_or_else(|| tex("TEX.19", format!("{at}: {key}[{i}] is not an integer in range")))
    };
    Ok([one(0)?, one(1)?])
}

/// A string value `"…"` as [`quote`] writes it: the only escapes are `\\` and `\"`.
fn plain_str(v: &str) -> Option<std::borrow::Cow<'_, str>> {
    let s = v.strip_prefix('"')?.strip_suffix('"')?;
    if !s.contains(['"', '\\']) {
        return Some(std::borrow::Cow::Borrowed(s));
    }
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => return None,
            '\\' => match it.next()? {
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                _ => return None,
            },
            c => out.push(c),
        }
    }
    Some(std::borrow::Cow::Owned(out))
}

/// An integer value of the type, as the writer prints it (no sign but `-`, no leading `+`, no separators).
fn plain_int<T: TryFrom<i64>>(v: &str) -> Option<T> {
    let digits = v.strip_prefix('-').unwrap_or(v);
    if digits.is_empty()
        || digits.len() > 18
        || (digits.len() > 1 && digits.starts_with('0'))
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    T::try_from(v.parse::<i64>().ok()?).ok()
}

fn plain_pair<T: TryFrom<i64>>(v: &str) -> Option<[T; 2]> {
    let (a, b) = v.strip_prefix('[')?.strip_suffix(']')?.split_once(", ")?;
    Some([plain_int(a)?, plain_int(b)?])
}

impl Set {
    /// [`Set::parse`] for the text [`Set::render`] writes (and any text of the same lines): a line-by-line reader
    /// that is several times faster than the general TOML parser, which the game's loader pays for every pack of a
    /// file it opens. None when the text is anything else (an escape, an unknown key, a hand-edited layout, a value
    /// out of range, a name or hash the rules refuse): [`Set::parse`] then reads it in full and says why.
    pub(super) fn parse_canonical(text: &str) -> Option<Set> {
        let mut lines = text.lines();
        if lines.next()? != format!("schema = \"{SCHEMA}\"") {
            return None;
        }
        let mut info = None;
        let mut textures: Vec<Rec> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut in_info = false;
        // The keys a record or the info has had: a key twice is a refusal of the general parser.
        let mut keys = std::collections::HashSet::new();
        let mut tpk: (Option<u32>, Option<String>, Option<String>) = (None, None, None);
        for line in lines {
            if line.is_empty() {
                continue;
            }
            if line == "[tpk]" {
                if info.is_some() || in_info || !textures.is_empty() {
                    return None;
                }
                in_info = true;
                keys.clear();
                continue;
            }
            if line == "[[texture]]" {
                in_info = false;
                keys.clear();
                if info.is_none() && (tpk.0.is_some() || tpk.1.is_some() || tpk.2.is_some()) {
                    let (name, path) = (tpk.1.take()?, tpk.2.take()?);
                    if name.len() > 27 || path.len() > 63 {
                        return None;
                    }
                    info = Some(Info { version: tpk.0.take()?, name, path });
                }
                textures.push(Rec {
                    hash: 0,
                    name: String::new(),
                    image: String::new(),
                    width: 0,
                    height: 0,
                    compression: 0,
                    alpha_usage: 0,
                    blend: 0,
                    rendering_order: 0,
                    late_buckets: 0,
                    scroll_kind: 0,
                    step: 256,
                    speed: [0; 2],
                    fixed: [0; 2],
                    u28: DEFAULT_U28,
                    u2c: 0,
                    u4f: 0,
                    u50: 0,
                    u57: 1,
                    u62: 256,
                    u64: 256,
                    data_offset: None,
                    palette_offset: None,
                });
                continue;
            }
            let (k, v) = line.split_once(" = ")?;
            if !keys.insert(k) {
                return None;
            }
            if in_info {
                match k {
                    "version" => tpk.0 = Some(plain_int(v)?),
                    "name" => tpk.1 = Some(plain_str(v)?.into_owned()),
                    "path" => tpk.2 = Some(plain_str(v)?.into_owned()),
                    _ => return None,
                }
                continue;
            }
            let r = textures.last_mut()?;
            match k {
                "hash" => {
                    let h = plain_str(v)?;
                    let h = h.strip_prefix("0x").filter(|h| h.len() == 8)?;
                    r.hash = u32::from_str_radix(h, 16).ok()?;
                    if !seen.insert(r.hash) {
                        return None;
                    }
                }
                "name" => {
                    let n = plain_str(v)?;
                    if n.is_empty() || n.len() > 23 || !crate::names::is_name(&n) {
                        return None;
                    }
                    r.name = n.into_owned();
                }
                "image" => r.image = plain_str(v)?.into_owned(),
                "width_px" => r.width = plain_int(v)?,
                "height_px" => r.height = plain_int(v)?,
                "alpha_usage" => r.alpha_usage = plain_int(v)?,
                "blend" => r.blend = plain_int(v)?,
                "rendering_order" => r.rendering_order = plain_int(v)?,
                "late_buckets" => r.late_buckets = plain_int(v)?,
                "u_0x28" => r.u28 = plain_int(v)?,
                "u_0x2c" => r.u2c = plain_int(v)?,
                "u_0x4f" => r.u4f = plain_int(v)?,
                "u_0x50" => r.u50 = plain_int(v)?,
                "u_0x57" => r.u57 = plain_int(v)?,
                "u_0x62" => r.u62 = plain_int(v)?,
                "u_0x64" => r.u64 = plain_int(v)?,
                "scroll" => {
                    let body = v.strip_prefix("{ kind = ")?.strip_suffix(" }")?;
                    let (kind, rest) = body.split_once(", step_256th_s = ")?;
                    let (step, rest) = rest.split_once(", speed_1024th = ")?;
                    let (speed, fixed) = rest.split_once(", fixed_1024th = ")?;
                    r.scroll_kind = plain_int(kind)?;
                    r.step = plain_int(step)?;
                    r.speed = plain_pair(speed)?;
                    r.fixed = plain_pair(fixed)?;
                }
                "tpk" => {
                    let body = v.strip_prefix("{ ")?.strip_suffix(" }")?;
                    for part in body.split(", ") {
                        let (pk, pv) = part.split_once(" = ")?;
                        match pk {
                            "compression" => r.compression = plain_int(pv)?,
                            "data_offset" => r.data_offset = Some(plain_int(pv)?),
                            "palette_offset" => r.palette_offset = Some(plain_int(pv)?),
                            _ => return None,
                        }
                    }
                }
                _ => return None,
            }
        }
        // Every record names its hash, name and image.
        if seen.len() != textures.len() || textures.iter().any(|r| r.name.is_empty() || r.image.is_empty()) {
            return None;
        }
        if info.is_none() && (tpk.0.is_some() || tpk.1.is_some() || tpk.2.is_some()) {
            return None;
        }
        Some(Set { info, textures })
    }

    /// Reads a set file; every refusal names its rule.
    pub fn parse(text: &str) -> Result<Set, String> {
        match Set::parse_canonical(text) {
            Some(s) => Ok(s),
            None => Set::parse_general(text),
        }
    }

    /// [`Set::parse`] through the general TOML parser: every text, every refusal.
    pub(super) fn parse_general(text: &str) -> Result<Set, String> {
        let doc: toml::Table = text.parse().map_err(|e| tex("TEX.1", format!("the set file does not parse: {e}")))?;
        if doc.get("schema").and_then(|v| v.as_str()) != Some(SCHEMA) {
            return Err(tex("TEX.1", format!("schema is not {SCHEMA}")));
        }
        let info = match doc.get("tpk") {
            None => None,
            Some(v) => {
                let t = v.as_table().ok_or_else(|| tex("TEX.1", "tpk is not a table"))?;
                let s = |k: &str| {
                    t.get(k)
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .ok_or_else(|| tex("TEX.1", format!("tpk.{k} is missing")))
                };
                let (name, path) = (s("name")?, s("path")?);
                if name.len() > 27 || path.len() > 63 {
                    return Err(tex("TEX.9", "tpk.name or tpk.path is too long"));
                }
                Some(Info { version: int(t, "version", 5, "tpk")?, name, path })
            }
        };
        let list = match doc.get("texture") {
            None => &[][..],
            Some(v) => v.as_array().ok_or_else(|| tex("TEX.1", "texture is not an array of tables"))?.as_slice(),
        };
        let mut textures = Vec::with_capacity(list.len());
        let mut seen = std::collections::HashSet::new();
        for (i, v) in list.iter().enumerate() {
            let t = v.as_table().ok_or_else(|| tex("TEX.1", format!("texture[{i}] is not a table")))?;
            let at = format!("texture[{i}]");
            let hash = t
                .get("hash")
                .and_then(|v| v.as_str())
                .and_then(|h| h.strip_prefix("0x"))
                .filter(|h| h.len() == 8)
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .ok_or_else(|| tex("TEX.1", format!("{at}: hash is not 0x and 8 hex digits")))?;
            if !seen.insert(hash) {
                return Err(tex("TEX.4", format!("{at}: hash 0x{hash:08X} twice in one set")));
            }
            let name = t.get("name").and_then(|v| v.as_str()).unwrap_or_default().to_string();
            if name.is_empty() || name.len() > 23 || !crate::names::is_name(&name) {
                return Err(tex("TEX.9", format!("{at}: name {name:?} is not a name of up to 23 characters")));
            }
            let image = t
                .get("image")
                .and_then(|v| v.as_str())
                .ok_or_else(|| tex("TEX.5", format!("{at}: no image")))?
                .to_string();
            let (mut kind, mut step, mut speed, mut fixed) = (0u8, 256i16, [0i16; 2], [0i16; 2]);
            if let Some(s) = t.get("scroll") {
                let s = s.as_table().ok_or_else(|| tex("TEX.1", format!("{at}: scroll is not a table")))?;
                kind = int(s, "kind", 0, &at)?;
                step = int(s, "step_256th_s", 256, &at)?;
                speed = pair(s, "speed_1024th", &at)?;
                fixed = pair(s, "fixed_1024th", &at)?;
            }
            let (mut compression, mut data_offset, mut palette_offset) = (0u8, None, None);
            if let Some(s) = t.get("tpk") {
                let s = s.as_table().ok_or_else(|| tex("TEX.1", format!("{at}: tpk is not a table")))?;
                compression = int(s, "compression", 0, &at)?;
                data_offset = s.get("data_offset").map(|_| int(s, "data_offset", 0, &at)).transpose()?;
                palette_offset = s.get("palette_offset").map(|_| int(s, "palette_offset", 0, &at)).transpose()?;
            }
            textures.push(Rec {
                hash,
                name,
                image,
                width: int(t, "width_px", 0, &at)?,
                height: int(t, "height_px", 0, &at)?,
                compression,
                alpha_usage: int(t, "alpha_usage", 0, &at)?,
                blend: int(t, "blend", 0, &at)?,
                rendering_order: int(t, "rendering_order", 0, &at)?,
                late_buckets: int(t, "late_buckets", 0, &at)?,
                scroll_kind: kind,
                step,
                speed,
                fixed,
                u28: int(t, "u_0x28", DEFAULT_U28.into(), &at)?,
                u2c: int(t, "u_0x2c", 0, &at)?,
                u4f: int(t, "u_0x4f", 0, &at)?,
                u50: int(t, "u_0x50", 0, &at)?,
                u57: int(t, "u_0x57", 1, &at)?,
                u62: int(t, "u_0x62", 256, &at)?,
                u64: int(t, "u_0x64", 256, &at)?,
                data_offset,
                palette_offset,
            });
        }
        Ok(Set { info, textures })
    }
}

// ---- the encoder of a plain pack ---------------------------------------------------------------------------------

/// A texture with its image.
pub struct Tex<'a> {
    pub rec: &'a Rec,
    pub img: &'a Img,
}

fn up(x: usize, align: usize) -> usize {
    x.div_ceil(align) * align
}

/// Where the layout rule puts each texture's data and palette (§5.4): palettes first, 1,024 bytes each from 0; then
/// each texture's data at the next multiple of 128. An entry without a palette holds the palette cursor.
pub fn rule_offsets(texs: &[(PixelFormat, usize)]) -> Vec<(u32, u32)> {
    let mut pal = Vec::with_capacity(texs.len());
    let mut cursor = 0usize;
    for (f, _) in texs {
        pal.push(cursor as u32);
        if *f == PixelFormat::P8 {
            cursor += 1024;
        }
    }
    let mut at = cursor;
    let mut out = Vec::with_capacity(texs.len());
    for (i, (_, size)) in texs.iter().enumerate() {
        let off = up(at, 128);
        out.push((off as u32, pal[i]));
        at = off + size;
    }
    out
}

fn chunk(out: &mut Vec<u8>, id: u32, body: &[u8]) {
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
}

/// A padding chunk at file offset `at` that ends so that the next chunk starts at `target` modulo `align`.
fn pad(out: &mut Vec<u8>, at: usize, align: usize, target: usize) {
    let base = at + 8;
    let next = base + (target + align - base % align) % align;
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((next - at - 8) as u32).to_le_bytes());
    out.resize(out.len() + (next - at - 8), 0);
}

/// The pack chunk (header included) of a plain pack that starts at file offset `at`, written as the original's
/// tools wrote it: padding chunks aligning the header to 64 mod 128 and the data parts to 128, the entries in the
/// records' order with their hash table and format records, and the images at the offsets of the layout.
pub fn encode_plain(set: &Set, texs: &[Tex], at: usize) -> Result<Vec<u8>, String> {
    let info = set.info.as_ref().ok_or_else(|| tex("TEX.1", "a set to encode as a pack needs its [tpk] table"))?;
    let shapes: Vec<(PixelFormat, usize)> = texs.iter().map(|t| (t.img.format, t.img.data.len())).collect();
    let rule = rule_offsets(&shapes);
    let mut entries = Vec::with_capacity(texs.len() * ENTRY);
    let mut formats = Vec::with_capacity(texs.len() * FORMAT_RECORD);
    let mut hashes = Vec::with_capacity(texs.len() * 8);
    let mut placed: Vec<(usize, &Img, usize, bool)> = Vec::new();
    let mut end = 0usize;
    for (t, (d, p)) in texs.iter().zip(&rule) {
        let (d, p) = (t.rec.data_offset.unwrap_or(*d), t.rec.palette_offset.unwrap_or(*p));
        let mut rec = t.rec.clone();
        if rec.compression == 0 {
            rec.compression = usual_compression(t.img.format);
        }
        entries.extend_from_slice(&rec.entry(t.img, d, p));
        formats.extend_from_slice(&rec.format_record(t.img));
        hashes.extend_from_slice(&rec.hash.to_le_bytes());
        hashes.extend_from_slice(&0u32.to_le_bytes());
        placed.push((d as usize, t.img, p as usize, t.img.format == PixelFormat::P8));
        end = end.max(d as usize + t.img.data.len());
        if t.img.format == PixelFormat::P8 {
            end = end.max(p as usize + 1024);
        }
    }
    let mut data = vec![0u8; end];
    for (d, img, p, p8) in &placed {
        data[*d..*d + img.data.len()].copy_from_slice(&img.data);
        if *p8 {
            data[*p..*p + 1024].copy_from_slice(&img.palette);
        }
    }

    let mut out = Vec::new();
    out.extend_from_slice(&TEXTURE_PACK.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    pad(&mut out, at + 8, 128, 64);
    let mut header = Vec::new();
    chunk(&mut header, TPK_INFO, &info.record());
    chunk(&mut header, TPK_HASHES, &hashes);
    chunk(&mut header, TPK_TEXTURES, &entries);
    chunk(&mut header, TPK_FORMATS, &formats);
    chunk(&mut out, TPK_HEADER, &header);
    let here = at + out.len();
    pad(&mut out, here, 128, 0);
    // The data block: its header, padding to 128, then the data chunk with the 0x11 filler up to the next 128.
    let mut block = Vec::new();
    let block_at = at + out.len();
    let mut dh = vec![0u8; 0x18];
    dh[8..12].copy_from_slice(&1u32.to_le_bytes());
    dh[12..16].copy_from_slice(&bin_hash(&info.path).to_le_bytes());
    chunk(&mut block, TPK_DATA_HEADER, &dh);
    let here = block_at + 8 + block.len();
    pad(&mut block, here, 128, 0);
    let data_at = block_at + 8 + block.len();
    let fill = up(data_at + 8, 128) - (data_at + 8);
    let mut body = vec![0x11u8; fill];
    body.extend_from_slice(&data);
    chunk(&mut block, TPK_DATA, &body);
    chunk(&mut out, TPK_DATA_BLOCK, &block);
    let size = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    // Reading the images back against the records: a record's size is its image's (TEX.7).
    for t in texs {
        if u32::from(t.rec.width) != t.img.width || u32::from(t.rec.height) != t.img.height {
            return Err(tex(
                "TEX.7",
                format!(
                    "{}: the image is {} x {}, the record {} x {}",
                    t.rec.name, t.img.width, t.img.height, t.rec.width, t.rec.height
                ),
            ));
        }
    }
    Ok(out)
}
