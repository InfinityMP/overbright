//! The original's sound banks, engine recordings, mix maps and reverb presets as open files: kind `audio`
//! (docs/modding/asset-format/audio.md §3.1, §3.2, §3.3, §3.6, §3.7). The units `audio-frontend`, `audio-ingame`,
//! `audio-engine` and `audio-common` hold the files of `SOUND/`:
//!
//! - `SOUND/<DIR>/<STEM>.abk` → `audio/<sub>/banks/<DIR>/<STEM>.toml` (`ob.sound-bank/1.0`: the index of events and
//!   slots) and `<STEM>.bin` (the whole bank image, byte for byte: the EA-XA samples are kept as the original codes
//!   them, because the decoder's output is unrounded `f32` that 16-bit PCM cannot hold, audio.md §5);
//! - `*.gin` → `audio/<sub>/recordings/<NAME>.toml` (`ob.engine-recording/1.0`, `format = "gin"`) and `<NAME>.bin`;
//! - `SOUND/MIXMAPS/*.mxb` → `audio/common/mixmaps/<NAME>.toml` (`ob.mix-map/1.0`: the words the engine reads; the
//!   file's other bytes stay as a shadow in the residual, audio.md §6);
//! - `SOUND/FXEDIT/*.fx` → `audio/common/reverb/<NAME>.toml` (`ob.reverb-preset/1.0`: every byte, rebuilt by the
//!   encoder).
//!
//! Every other file of `SOUND/` (the `EVT_SYS` switch tables no engine code reads) is kept whole.
//!
//! A bank image is the file: [`bank_image`] and [`recording_image`] give the bytes the audio engine loads, so the
//! game reads the stored item in place and needs no rebuild.

use crate::digest::Alg;
use crate::engine_sounds::{self, Format, Op, Recording};
use crate::graduate::multi::Scope;
use crate::graduate::{Decoded, DecodedFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{Container, Fate, KeptRef, Layout, Node, Proof};
use crate::roads_text::{BytesModel, Tab, int_value};
use crate::text::{self, Supported, toml_string};
use crate::{Refusal, Rule};
use ob_formats::formats::abk::{self, Index};
use ob_formats::formats::mixmap_data::{self, Channel, Raw, Section};
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub const BANK_SCHEMA: &str = "ob.sound-bank/1.0";
pub const MIX_SCHEMA: &str = "ob.mix-map/1.0";
pub const FX_SCHEMA: &str = "ob.reverb-preset/1.0";
const BANK_SUPPORTED: &[Supported] = &[Supported { kind: "sound-bank", major: 1, minor: 0 }];
const MIX_SUPPORTED: &[Supported] = &[Supported { kind: "mix-map", major: 1, minor: 0 }];
const FX_SUPPORTED: &[Supported] = &[Supported { kind: "reverb-preset", major: 1, minor: 0 }];
const MAX_TEXT: usize = 8 << 20;
/// The most slots and events one bank may list.
const MAX_ROWS: usize = 65536;

fn aud(rule: Rule, msg: impl Into<String>) -> Refusal {
    Refusal::new(rule, msg)
}

/// `audio-engine` → `engine`.
pub fn sub_of(unit: &str) -> &str {
    unit.strip_prefix("audio-").unwrap_or(unit)
}

/// What kind of file a path of `SOUND/` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Bank,
    Recording,
    MixMap,
    Reverb,
}

/// The kind of the file at `path` (extension, without regard to case), if it is one the kind decodes.
pub fn file_kind(path: &str) -> Option<FileKind> {
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    match ext.as_str() {
        "abk" => Some(FileKind::Bank),
        "gin" => Some(FileKind::Recording),
        "mxb" => Some(FileKind::MixMap),
        "fx" => Some(FileKind::Reverb),
        _ => None,
    }
}

/// The folder below `SOUND/` and the stem: `SOUND/IG_GLOBAL/ENV_COMMON_MB.abk` → (`IG_GLOBAL`, `ENV_COMMON_MB`).
fn split_path(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix("SOUND/").or_else(|| path.strip_prefix("sound/")).or_else(|| path.get(6..).filter(|_| path[..6].eq_ignore_ascii_case("SOUND/")))?;
    let (dir, name) = rest.rsplit_once('/').unwrap_or(("", rest));
    Some((dir, name.rsplit_once('.')?.0))
}

fn plain_name(s: &str) -> bool {
    (1..=63).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// The bank key `<DIR>/<STEM>`.
pub fn bank_key(path: &str) -> Option<String> {
    let (dir, stem) = split_path(path)?;
    (!dir.is_empty() && plain_name(stem) && dir.split('/').all(plain_name)).then(|| format!("{dir}/{stem}"))
}

pub fn bank_toml_item(sub: &str, key: &str) -> String {
    format!("audio/{sub}/banks/{key}.toml")
}

pub fn bank_bin_item(sub: &str, key: &str) -> String {
    format!("audio/{sub}/banks/{key}.bin")
}

pub fn recording_toml_item(sub: &str, name: &str) -> String {
    format!("audio/{sub}/recordings/{name}.toml")
}

pub fn recording_bin_item(sub: &str, name: &str) -> String {
    format!("audio/{sub}/recordings/{name}.bin")
}

pub fn mix_item(name: &str) -> String {
    format!("audio/common/mixmaps/{name}.toml")
}

pub fn reverb_item(name: &str) -> String {
    format!("audio/common/reverb/{name}.toml")
}

/// The item holding the bytes of the original file `path` of unit `unit`, when the kind decoded it as a bank or an
/// engine recording (the stored image; the file itself).
pub fn image_item(unit: &str, path: &str) -> Option<String> {
    let sub = sub_of(unit);
    match file_kind(path)? {
        FileKind::Bank => bank_key(path).map(|k| bank_bin_item(sub, &k)),
        FileKind::Recording => split_path(path).map(|(_, stem)| recording_bin_item(sub, stem)),
        _ => None,
    }
}

// ---- sound banks --------------------------------------------------------------------------------------------------

/// One BNKl slot of a bank's index (audio.md §3.2.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub slot: u16,
    /// False for a slot whose offset is 0 or whose header is not `PT`: the engine never starts it.
    pub present: bool,
    /// Tag 0xA0. 10 is EA-XA (`codec = "ea_xa"`); any other value is written as `codec_id` and marked open.
    pub codec: u8,
    pub channels: u8,
    pub rate_hz: u32,
    pub frames: u32,
    pub loop_start: Option<i32>,
    pub loop_length: Option<i32>,
    /// From the image's start: the BNKl offset plus tag 0x88.
    pub data_offset: u64,
    /// The bytes the EA-XA decoder reads for `frames` samples.
    pub data_size: u64,
}

/// The tables the audio engine plays a bank image from: its samples, event modules and events; `None` for a file that is
/// not a bank. The image is the stored `.bin` item of a base set and the original's `.abk` alike, so this reads both.
pub fn bank_tables(image: &[u8]) -> Option<Index> {
    Index::parse(image)
}

/// The words the audio engine reads of a mix map file (`SOUND/MIXMAPS/*.mxb`, which a base set gives back byte for byte).
pub fn mix_map(file: &[u8]) -> Option<Raw> {
    Raw::parse(file)
}

/// What a bank's TOML holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankIndex {
    pub module_count: usize,
    /// (name, module, kind word)
    pub events: Vec<(String, usize, u32)>,
    pub sounds: Vec<Slot>,
}

impl BankIndex {
    /// The index of an image, as the engine's parser reads it; `None` for a file that is not a bank (`AUD.1`).
    pub fn of_image(image: &[u8]) -> Option<BankIndex> {
        if image.len() < 0x40 || u32::from_le_bytes(image[0x14..0x18].try_into().ok()?) as usize != image.len() {
            return None;
        }
        let i = Index::parse(image)?;
        let sounds = i
            .samples
            .iter()
            .enumerate()
            .map(|(n, s)| match s {
                None => Slot {
                    slot: n as u16,
                    present: false,
                    codec: 10,
                    channels: 1,
                    rate_hz: 22050,
                    frames: 0,
                    loop_start: None,
                    loop_length: None,
                    data_offset: 0,
                    data_size: 0,
                },
                Some(s) => {
                    let at = i.bank + s.data;
                    let span = image.get(at..).map_or(0, |d| abk::xa_span(d, s.samples as usize));
                    Slot {
                        slot: n as u16,
                        present: true,
                        codec: s.codec,
                        channels: s.channels,
                        rate_hz: s.rate,
                        frames: s.samples,
                        loop_start: s.loop_start,
                        loop_length: s.loop_length,
                        data_offset: at as u64,
                        data_size: span as u64,
                    }
                }
            })
            .collect();
        // Fewer than 65,536 slots: a u16 holds them.
        (i.samples.len() <= MAX_ROWS).then(|| BankIndex {
            module_count: i.modules.len(),
            events: i.events.iter().map(|e| (e.name.clone(), e.module, e.kind)).collect(),
            sounds,
        })
    }

    /// The bank's TOML. `bin` is the image file's name next to it.
    pub fn to_toml(&self, key: &str, bin: &str, image: &[u8]) -> String {
        let mut s = format!(
            "schema = \"{BANK_SCHEMA}\"\nbank = {}\nimage = {{ file = {}, offset = 0, count = {}, layout = \"abk_image\", digest = \"{}\" }}\nmodule_count = {}\n",
            toml_string(key),
            toml_string(bin),
            image.len(),
            Alg::Xxh3_128.of(image),
            self.module_count
        );
        for (name, module, kind) in &self.events {
            let _ = write!(s, "\n[[event]]\nname = {}\nmodule = {module}\nkind = {kind}\n", toml_string(name));
        }
        for x in &self.sounds {
            let _ = write!(s, "\n[[sound]]\nslot = {}\n", x.slot);
            if !x.present {
                s += "present = false\n";
                continue;
            }
            if x.codec == 10 {
                s += "codec = \"ea_xa\"\n";
            } else {
                // Not traced: only EA-XA appears in the reference install.
                let _ = writeln!(s, "codec = \"other\"\ncodec_id = {}", x.codec);
            }
            let _ = write!(s, "channels = {}\nrate_hz = {}\nframes = {}\n", x.channels, x.rate_hz, x.frames);
            if let Some(v) = x.loop_start {
                let _ = writeln!(s, "loop_start = {v}");
            }
            if let Some(v) = x.loop_length {
                let _ = writeln!(s, "loop_length = {v}");
            }
            let _ = write!(s, "data_offset = {}\ndata_size = {}\n", x.data_offset, x.data_size);
        }
        s
    }
}

/// A bank's TOML read back: the key, the image's descriptor (file, size, digest) and the index.
pub struct BankFile {
    pub key: String,
    pub bin: String,
    pub size: usize,
    pub digest: Option<String>,
    pub index: BankIndex,
}

fn opt_i32<'a>(st: &mut Tab<'a>, k: &'a str) -> Result<Option<i32>, Refusal> {
    Ok(if st.has(k) { Some(st.int(k, i64::from(i32::MIN), i64::from(i32::MAX), None)? as i32) } else { None })
}

/// Reads a bank file `audio/<sub>/banks/<key>.toml` (`AUD.2` for a table that does not fit, `CONV.*`).
pub fn parse_bank_toml(bytes: &[u8]) -> Result<BankFile, Refusal> {
    let doc = text::parse_toml(text::decode(bytes, MAX_TEXT, Rule::Conv12)?)?;
    text::check_schema(&doc, BANK_SUPPORTED)?;
    let mut t = Tab::new(&doc, "bank");
    t.str("schema")?;
    let key = t.str("bank")?.ok_or_else(|| aud(Rule::Conv5, "bank: `bank` missing"))?.to_string();
    let image = t.table("image")?.ok_or_else(|| aud(Rule::Aud1, "bank: `image` missing"))?;
    let mut it = Tab::new(image, "image");
    let bin = it.str("file")?.unwrap_or("").to_string();
    let offset = it.int("offset", 0, 0, Some(0))?;
    let size = it.int("count", 0, i64::from(u32::MAX), None)? as usize;
    let layout = it.str("layout")?.unwrap_or("");
    let digest = it.str("digest")?.map(str::to_string);
    if layout != "abk_image" || offset != 0 {
        return Err(aud(Rule::Aud1, "image: layout abk_image at offset 0 was expected"));
    }
    it.finish()?;
    let module_count = t.int("module_count", 0, 65535, None)? as usize;
    let mut events = Vec::new();
    for e in t.tables("event", MAX_ROWS)? {
        let mut et = Tab::new(e, "event");
        let name = et.str("name")?.ok_or_else(|| aud(Rule::Conv5, "event: `name` missing"))?.to_string();
        events.push((name, et.int("module", 0, 65535, None)? as usize, et.int("kind", 0, u32::MAX.into(), None)? as u32));
        et.finish()?;
    }
    let mut sounds = Vec::new();
    for s in t.tables("sound", MAX_ROWS)? {
        let mut st = Tab::new(s, "sound");
        let slot = st.int("slot", 0, 65535, None)? as u16;
        let present = match st.value("present") {
            None => true,
            Some(toml::Value::Boolean(b)) => *b,
            Some(_) => return Err(aud(Rule::Conv6, "sound: `present` is a boolean")),
        };
        let x = if present {
            let codec = match st.str("codec")?.unwrap_or("ea_xa") {
                "ea_xa" => 10,
                "other" => st.int("codec_id", 0, 255, None)? as u8,
                c => return Err(aud(Rule::Conv6, format!("sound: codec {c:?} is not known"))),
            };
            Slot {
                slot,
                present,
                codec,
                channels: st.int("channels", 0, 255, Some(1))? as u8,
                rate_hz: st.int("rate_hz", 0, u32::MAX.into(), Some(22050))? as u32,
                frames: st.int("frames", 0, u32::MAX.into(), None)? as u32,
                loop_start: opt_i32(&mut st, "loop_start")?,
                loop_length: opt_i32(&mut st, "loop_length")?,
                data_offset: st.int("data_offset", 0, u32::MAX.into(), None)? as u64,
                data_size: st.int("data_size", 0, u32::MAX.into(), None)? as u64,
            }
        } else {
            Slot { slot, present, codec: 10, channels: 1, rate_hz: 22050, frames: 0, loop_start: None, loop_length: None, data_offset: 0, data_size: 0 }
        };
        sounds.push(x);
        st.finish()?;
    }
    t.finish()?;
    Ok(BankFile { key, bin, size, digest, index: BankIndex { module_count, events, sounds } })
}

/// A bank's TOML against its image: the whole check of `AUD.1` and `AUD.2` (the size, the digest the TOML records and
/// every index field the image holds).
pub fn check_bank(file: &BankFile, image: &[u8]) -> Result<(), Refusal> {
    if image.len() != file.size {
        return Err(aud(Rule::Aud1, format!("the image has {} bytes, `count` says {}", image.len(), file.size)));
    }
    let want = BankIndex::of_image(image).ok_or_else(|| aud(Rule::Aud1, "the image is not an ABKC bank whose size field is its size"))?;
    if want != file.index {
        return Err(aud(Rule::Aud2, format!("the index of bank {} differs from its image", file.key)));
    }
    if let Some(d) = &file.digest
        && crate::digest::Digest::parse(d)?.alg().of(image) != crate::digest::Digest::parse(d)?
    {
        return Err(aud(Rule::Aud1, "the image does not have the digest the bank file records"));
    }
    Ok(())
}

// ---- engine recordings --------------------------------------------------------------------------------------------

/// The recording file of a base set: as a pack's (`engine_sounds::render_recording`) without `op`.
pub fn recording_toml(name: &str, bin: &str, gin: &[u8]) -> Result<String, Refusal> {
    let rec = engine_sounds::recording_from_gin(name, Op::Replace, bin, gin)?;
    Ok(engine_sounds::render_recording(&rec).replacen("op = \"replace\"\n", "", 1))
}

/// A base set's recording file read back and checked against its GIN (`AUD.5`).
pub fn parse_recording_toml(name: &str, bytes: &[u8], gin: &[u8]) -> Result<Recording, Refusal> {
    let text = text::decode(bytes, engine_sounds::MAX_FILE, Rule::Conv12)?;
    let patched;
    let src = if text.contains("\nop = ") {
        text
    } else {
        patched = text.replacen("\nname = ", "\nop = \"replace\"\nname = ", 1);
        &patched
    };
    let rec = engine_sounds::parse_recording(name, src.as_bytes())?;
    if rec.format != Format::Gin {
        return Err(aud(Rule::Aud5, "a base set's recording is a gin file"));
    }
    engine_sounds::check_payload(&rec, gin)?;
    Ok(rec)
}

// ---- mix maps -----------------------------------------------------------------------------------------------------

fn words(w: &[u32]) -> String {
    w.iter().map(|v| format!("0x{v:08X}")).collect::<Vec<_>>().join(", ")
}

/// A mix map's TOML (audio.md §3.6).
pub fn mix_toml(name: &str, raw: &Raw) -> String {
    let mut s = format!("schema = \"{MIX_SCHEMA}\"\nname = {}\n", toml_string(name));
    for sec in &raw.sections {
        s += "\n[[section]]\n";
        if !sec.controls.is_empty() {
            let c: Vec<String> =
                sec.controls.iter().map(|c| format!("{{ id = 0x{:08X}, level = 0x{:08X}, input = 0x{:08X} }}", c[0], c[1], c[2])).collect();
            let _ = writeln!(s, "control = [\n  {},\n]", c.join(",\n  "));
        }
        if !sec.threed.is_empty() {
            let c: Vec<String> = sec
                .threed
                .iter()
                .map(|(id, v)| {
                    let vs: Vec<String> = v.iter().map(|w| format!("[{}]", words(w))).collect();
                    format!("{{ id = 0x{id:08X}, variant = [{}] }}", vs.join(", "))
                })
                .collect();
            let _ = writeln!(s, "control_3d = [\n  {},\n]", c.join(",\n  "));
        }
        if !sec.events.is_empty() {
            let c: Vec<String> = sec.events.iter().map(|w| format!("[{}]", words(w))).collect();
            let _ = writeln!(s, "event = [\n  {},\n]", c.join(",\n  "));
        }
        for (key, list) in [("sub", &sec.subs), ("master", &sec.masters)] {
            for c in list {
                let _ = write!(s, "\n[[section.{key}]]\nid = 0x{:08X}\nw1 = 0x{:08X}\n", c.id, c.w1);
                if let Some(o) = c.out {
                    let _ = writeln!(s, "out = 0x{o:08X}");
                }
                let _ = writeln!(s, "words = [{}]", words(&c.words));
                if let Some((head, entries)) = &c.map {
                    let _ = writeln!(s, "map = {{ head = 0x{head:08X}, entries = [{}] }}", words(entries));
                }
            }
        }
    }
    s
}

fn u32_list(v: &toml::Value, n: Option<usize>, what: &str) -> Result<Vec<u32>, Refusal> {
    let a = v.as_array().ok_or_else(|| aud(Rule::Conv6, format!("{what}: an array of integers was expected")))?;
    if n.is_some_and(|n| n != a.len()) || a.len() > 4096 {
        return Err(aud(Rule::Aud8, format!("{what}: {} words where {} were expected", a.len(), n.map_or("few".into(), |n| n.to_string()))));
    }
    a.iter().map(|x| int_value(x, 0, u32::MAX.into()).map(|x| x as u32).map_err(|m| aud(Rule::Conv6, format!("{what}: {m}")))).collect()
}

fn mix_channel(t: &toml::Table, what: &str) -> Result<Channel, Refusal> {
    let mut c = Tab::new(t, what);
    let id = c.int("id", 0, u32::MAX.into(), None)? as u32;
    let w1 = c.int("w1", 0, u32::MAX.into(), None)? as u32;
    let long = id & 0x1000_0000 == 0;
    let out = if c.has("out") { Some(c.int("out", 0, u32::MAX.into(), None)? as u32) } else { None };
    if out.is_some() != long {
        return Err(aud(Rule::Aud8, format!("{what}: `out` is present exactly when bit 28 of the id is clear")));
    }
    let words = match c.value("words") {
        Some(v) => u32_list(v, None, what)?,
        None => Vec::new(),
    };
    if words.len() != ((id >> 16) & 0xFF) as usize {
        return Err(aud(Rule::Aud8, format!("{what}: {} words, the id says {}", words.len(), (id >> 16) & 0xFF)));
    }
    let map = match c.table("map")? {
        None => None,
        Some(m) => {
            let mut mt = Tab::new(m, "map");
            let head = mt.int("head", 0, u32::MAX.into(), None)? as u32;
            let entries = match mt.value("entries") {
                Some(v) => u32_list(v, None, "map")?,
                None => Vec::new(),
            };
            mt.finish()?;
            if entries.len() != (head & 0xF) as usize {
                return Err(aud(Rule::Aud8, "map: the entry count differs from the head's low nibble"));
            }
            Some((head, entries))
        }
    };
    c.finish()?;
    Ok(Channel { id, w1, out, words, map })
}

/// A mix map's TOML read back into the words the engine reads (`AUD.8`).
pub fn parse_mix_toml(bytes: &[u8]) -> Result<(String, Raw), Refusal> {
    let doc = text::parse_toml(text::decode(bytes, MAX_TEXT, Rule::Conv12)?)?;
    text::check_schema(&doc, MIX_SUPPORTED)?;
    let mut t = Tab::new(&doc, "mix map");
    t.str("schema")?;
    t.str("op")?;
    let name = t.str("name")?.ok_or_else(|| aud(Rule::Conv5, "mix map: `name` missing"))?.to_string();
    let mut raw = Raw::default();
    let secs = t.tables("section", mixmap_data::MAX_SECTIONS)?;
    for s in secs {
        let mut st = Tab::new(s, "section");
        let mut sec = Section::default();
        for c in st.tables("control", MAX_ROWS)? {
            let mut ct = Tab::new(c, "control");
            sec.controls.push([
                ct.int("id", 0, u32::MAX.into(), None)? as u32,
                ct.int("level", 0, u32::MAX.into(), None)? as u32,
                ct.int("input", 0, u32::MAX.into(), None)? as u32,
            ]);
            ct.finish()?;
        }
        for c in st.tables("control_3d", MAX_ROWS)? {
            let mut ct = Tab::new(c, "control_3d");
            let id = ct.int("id", 0, u32::MAX.into(), None)? as u32;
            let mut variants = Vec::new();
            for v in ct.array("variant", 16)?.map(|a| a.as_slice()).unwrap_or(&[]) {
                let w = u32_list(v, Some(6), "variant")?;
                variants.push([w[0], w[1], w[2], w[3], w[4], w[5]]);
            }
            ct.finish()?;
            if variants.len() != ((id >> 24) & 0xF) as usize {
                return Err(aud(Rule::Aud8, "control_3d: the variant count differs from the id's byte 3"));
            }
            sec.threed.push((id, variants));
        }
        for v in st.array("event", MAX_ROWS)?.map(|a| a.as_slice()).unwrap_or(&[]) {
            let w = u32_list(v, Some(7), "event")?;
            sec.events.push([w[0], w[1], w[2], w[3], w[4], w[5], w[6]]);
        }
        for c in st.tables("sub", MAX_ROWS)? {
            sec.subs.push(mix_channel(c, "sub")?);
        }
        for c in st.tables("master", MAX_ROWS)? {
            sec.masters.push(mix_channel(c, "master")?);
        }
        st.finish()?;
        raw.sections.push(sec);
    }
    t.finish()?;
    Ok((name, raw))
}

// ---- reverb presets -----------------------------------------------------------------------------------------------

/// The size of a module record by kind (0x818A08).
const RECORD: [usize; 10] = [4, 8, 4, 4, 8, 8, 4, 8, 4, 4];
const HEADER: usize = 0x38;
const CONFIGS: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FxModule {
    pub kind: u8,
    pub channels: u8,
    pub p2: i16,
    /// Only the 8-byte kinds (1, 4, 5, 7).
    pub p4: Option<i16>,
    pub p6: Option<i16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FxLink {
    pub from: u32,
    pub to: u32,
    /// Byte +8: **open**.
    pub u_0x08: u8,
    /// Byte +9: which input of `to` the link feeds (1 or 2).
    pub input: u8,
    /// Bytes +10..12: **open**.
    pub u_0x0a: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FxConfig {
    pub modules: Vec<FxModule>,
    pub links: Vec<FxLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fx {
    /// Header bytes 2–3 (0x0B00).
    pub version: u16,
    pub configs: Vec<FxConfig>,
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|s| u16::from_be_bytes([s[0], s[1]]))
}

impl Fx {
    /// The preset a file holds; `None` for a file the encoder would not give back byte for byte (the importer then
    /// keeps it whole).
    pub fn parse(file: &[u8]) -> Option<Fx> {
        if file.get(..2)? != b"FX" || be32(file, 4)? as usize != file.len() {
            return None;
        }
        let version = be16(file, 2)?;
        let mut p = HEADER;
        let mut configs = Vec::new();
        for c in 0..CONFIGS {
            let (n, l) = (be32(file, 8 + 4 * c)? as usize, be32(file, 32 + 4 * c)? as usize);
            let mut cfg = FxConfig::default();
            for _ in 0..n {
                let kind = *file.get(p)?;
                let size = *RECORD.get(kind as usize)?;
                let r = file.get(p..p + size)?;
                let eight = size == 8;
                cfg.modules.push(FxModule {
                    kind,
                    channels: r[1],
                    p2: be16(r, 2)? as i16,
                    p4: eight.then(|| be16(r, 4).map(|v| v as i16)).flatten(),
                    p6: eight.then(|| be16(r, 6).map(|v| v as i16)).flatten(),
                });
                p += size;
            }
            for _ in 0..l {
                let r = file.get(p..p + 12)?;
                cfg.links.push(FxLink { from: be32(r, 0)?, to: be32(r, 4)?, u_0x08: r[8], input: r[9], u_0x0a: be16(r, 10)? });
                p += 12;
            }
            configs.push(cfg);
        }
        let fx = Fx { version, configs };
        (p == file.len() && fx.encode() == file).then_some(fx)
    }

    /// The file: the header (the file size is the sum of the parts), then each configuration's modules and links.
    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::new();
        for c in &self.configs {
            for m in &c.modules {
                body.extend_from_slice(&[m.kind, m.channels]);
                body.extend_from_slice(&m.p2.to_be_bytes());
                if let (Some(a), Some(b)) = (m.p4, m.p6) {
                    body.extend_from_slice(&a.to_be_bytes());
                    body.extend_from_slice(&b.to_be_bytes());
                }
            }
            for l in &c.links {
                body.extend_from_slice(&l.from.to_be_bytes());
                body.extend_from_slice(&l.to.to_be_bytes());
                body.extend_from_slice(&[l.u_0x08, l.input]);
                body.extend_from_slice(&l.u_0x0a.to_be_bytes());
            }
        }
        let mut out = Vec::with_capacity(HEADER + body.len());
        out.extend_from_slice(b"FX");
        out.extend_from_slice(&self.version.to_be_bytes());
        out.extend_from_slice(&((HEADER + body.len()) as u32).to_be_bytes());
        for c in &self.configs {
            out.extend_from_slice(&(c.modules.len() as u32).to_be_bytes());
        }
        for c in &self.configs {
            out.extend_from_slice(&(c.links.len() as u32).to_be_bytes());
        }
        out.extend(body);
        out
    }

    pub fn to_toml(&self, name: &str) -> String {
        let mut s = format!("schema = \"{FX_SCHEMA}\"\nname = {}\nversion = 0x{:04X}\n", toml_string(name), self.version);
        for c in &self.configs {
            s += "\n[[config]]\n";
            let m: Vec<String> = c
                .modules
                .iter()
                .map(|m| {
                    let mut o = format!("{{ kind = {}, channels = {}, p2 = {}", m.kind, m.channels, m.p2);
                    if let (Some(a), Some(b)) = (m.p4, m.p6) {
                        let _ = write!(o, ", p4 = {a}, p6 = {b}");
                    }
                    o + " }"
                })
                .collect();
            let _ = writeln!(s, "module = [{}]", if m.is_empty() { String::new() } else { format!("\n  {},\n", m.join(",\n  ")) });
            let l: Vec<String> = c
                .links
                .iter()
                .map(|l| {
                    format!("{{ from = {}, to = {}, u_0x08 = {}, input = {}, u_0x0a = {} }}", l.from, l.to, l.u_0x08, l.input, l.u_0x0a)
                })
                .collect();
            let _ = writeln!(s, "link = [{}]", if l.is_empty() { String::new() } else { format!("\n  {},\n", l.join(",\n  ")) });
        }
        s
    }

    /// A preset's TOML read back (`AUD.9`).
    pub fn from_toml(bytes: &[u8]) -> Result<(String, Fx), Refusal> {
        let doc = text::parse_toml(text::decode(bytes, MAX_TEXT, Rule::Conv12)?)?;
        text::check_schema(&doc, FX_SUPPORTED)?;
        let mut t = Tab::new(&doc, "reverb preset");
        t.str("schema")?;
        t.str("op")?;
        let name = t.str("name")?.ok_or_else(|| aud(Rule::Conv5, "reverb preset: `name` missing"))?.to_string();
        let version = t.int("version", 0, 65535, None)? as u16;
        let cfgs = t.tables("config", CONFIGS + 1)?;
        if cfgs.len() != CONFIGS {
            return Err(aud(Rule::Aud9, format!("{} configurations, exactly {CONFIGS} are required", cfgs.len())));
        }
        let mut configs = Vec::new();
        for c in cfgs {
            let mut ct = Tab::new(c, "config");
            let mut cfg = FxConfig::default();
            for m in ct.tables("module", 4096)? {
                let mut mt = Tab::new(m, "module");
                let kind = mt.int("kind", 0, 255, None)? as u8;
                let Some(&size) = RECORD.get(kind as usize) else {
                    return Err(aud(Rule::Aud9, format!("module kind {kind} is above 9")));
                };
                let channels = mt.int("channels", 0, 255, None)? as u8;
                let p2 = mt.int("p2", -32768, 32767, None)? as i16;
                let (p4, p6) = if size == 8 {
                    (Some(mt.int("p4", -32768, 32767, None)? as i16), Some(mt.int("p6", -32768, 32767, None)? as i16))
                } else if mt.has("p4") || mt.has("p6") {
                    return Err(aud(Rule::Aud9, format!("kind {kind} has no p4 and p6")));
                } else {
                    (None, None)
                };
                mt.finish()?;
                cfg.modules.push(FxModule { kind, channels, p2, p4, p6 });
            }
            for l in ct.tables("link", 65536)? {
                let mut lt = Tab::new(l, "link");
                let link = FxLink {
                    from: lt.int("from", 0, u32::MAX.into(), None)? as u32,
                    to: lt.int("to", 0, u32::MAX.into(), None)? as u32,
                    u_0x08: lt.int("u_0x08", 0, 255, None)? as u8,
                    input: lt.int("input", 0, 255, None)? as u8,
                    u_0x0a: lt.int("u_0x0a", 0, 65535, None)? as u16,
                };
                lt.finish()?;
                cfg.links.push(link);
            }
            ct.finish()?;
            for l in &cfg.links {
                if l.from as usize >= cfg.modules.len() || l.to as usize >= cfg.modules.len() {
                    return Err(aud(Rule::Aud9, "a link names a module that does not exist"));
                }
            }
            configs.push(cfg);
        }
        t.finish()?;
        Ok((name, Fx { version, configs }))
    }
}

// ---- the kind -----------------------------------------------------------------------------------------------------

pub struct Audio;
pub static AUDIO: Audio = Audio;

fn keep_whole(f: &crate::graduate::InputFile, reason: &str) -> DecodedFile {
    let size = f.bytes.len() as u64;
    let mut nodes = Vec::new();
    if size > 0 {
        let mut n = Node::new("file", 0, size, Fate::Kept);
        n.kept = Some(KeptRef { file: "kept".into(), offset: 0, count: size, layout: Layout::RawU8 });
        n.reason = Some(reason.to_string());
        nodes.push(n);
    }
    DecodedFile {
        original: f.path.to_string(),
        container: Container::Plain,
        content_size: size,
        content_digest: Alg::Xxh3_128.of(&f.bytes),
        nodes,
        kept: if size > 0 { f.bytes.to_vec() } else { Vec::new() },
    }
}

/// A file's decoded form: its items and node, or why it stays whole.
struct Taken {
    items: Vec<Item>,
    node: Node,
    kept: Vec<u8>,
}

fn decode_file(sub: &str, f: &crate::graduate::InputFile, used: &mut Vec<String>) -> Result<Taken, String> {
    let bytes = &f.bytes[..];
    let size = bytes.len() as u64;
    let mut node = Node::new("file", 0, size, Fate::Decoded);
    let kind = file_kind(f.path).ok_or("a file no reader of the kind claims")?;
    let (stem_dir, stem) = split_path(f.path).ok_or("a file outside SOUND")?;
    let _ = stem_dir;
    match kind {
        FileKind::Bank => {
            let key = bank_key(f.path).ok_or("a bank whose name the key grammar does not hold")?;
            if used.iter().any(|u| u.eq_ignore_ascii_case(&format!("bank:{key}"))) {
                return Err("a bank whose key an earlier file has".into());
            }
            used.push(format!("bank:{key}"));
            let index = BankIndex::of_image(bytes).ok_or("not an ABKC bank whose size field is its size")?;
            let (t, b) = (bank_toml_item(sub, &key), bank_bin_item(sub, &key));
            let toml = index.to_toml(&key, &format!("{}.bin", key.rsplit('/').next().unwrap()), bytes);
            node.proof = Some(Proof::Bytes);
            node.items = vec![t.clone(), b.clone()];
            Ok(Taken {
                items: vec![
                    Item { path: t, bytes: toml.into_bytes(), stored: false },
                    Item { path: b, bytes: bytes.to_vec(), stored: true },
                ],
                node,
                kept: Vec::new(),
            })
        }
        FileKind::Recording => {
            if !engine_sounds::is_recording_name(stem) || used.iter().any(|u| u.eq_ignore_ascii_case(stem)) {
                return Err("a recording whose name is not unique or not a key".into());
            }
            let toml = recording_toml(stem, &format!("{stem}.bin"), bytes).map_err(|r| r.message)?;
            used.push(stem.to_string());
            let (t, b) = (recording_toml_item(sub, stem), recording_bin_item(sub, stem));
            node.proof = Some(Proof::Bytes);
            node.items = vec![t.clone(), b.clone()];
            Ok(Taken {
                items: vec![
                    Item { path: t, bytes: toml.into_bytes(), stored: false },
                    Item { path: b, bytes: bytes.to_vec(), stored: true },
                ],
                node,
                kept: Vec::new(),
            })
        }
        FileKind::MixMap => {
            if !plain_name(stem) {
                return Err("a mix map whose name is not a key".into());
            }
            let raw = Raw::parse(bytes).ok_or("a mix map the engine's parser refuses")?;
            let toml = mix_toml(stem, &raw);
            // The words are proven by Eq1; the file's other bytes (block heads, offset tables) are the shadow.
            if parse_mix_toml(toml.as_bytes()).map_err(|r| r.message)?.1 != raw {
                return Err("a mix map whose text does not read back".into());
            }
            node.proof = Some(Proof::Values);
            node.kept = Some(KeptRef { file: "kept".into(), offset: 0, count: size, layout: Layout::RawU8 });
            let t = mix_item(stem);
            node.items = vec![t.clone()];
            Ok(Taken { items: vec![Item { path: t, bytes: toml.into_bytes(), stored: false }], node, kept: bytes.to_vec() })
        }
        FileKind::Reverb => {
            if !plain_name(stem) {
                return Err("a preset whose name is not a key".into());
            }
            let fx = Fx::parse(bytes).ok_or("a preset the encoder does not give back byte for byte")?;
            let toml = fx.to_toml(stem);
            let (_, back) = Fx::from_toml(toml.as_bytes()).map_err(|r| r.message)?;
            if back != fx {
                return Err("a preset whose text does not read back".into());
            }
            node.proof = Some(Proof::Bytes);
            let t = reverb_item(stem);
            node.items = vec![t.clone()];
            Ok(Taken { items: vec![Item { path: t, bytes: toml.into_bytes(), stored: false }], node, kept: Vec::new() })
        }
    }
}

fn describe_bank(i: &BankIndex, digest: &crate::digest::Digest) -> Vec<u8> {
    format!("{i:?}\n{digest}").into_bytes()
}

impl Kind for Audio {
    fn name(&self) -> &'static str {
        "audio"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], 1100)
    }
    fn since_epoch(&self) -> u32 {
        10
    }
    fn version(&self) -> u32 {
        1
    }
    fn scope(&self) -> Scope {
        Scope::new(&["audio-*"]).files(&["SOUND/*"])
    }

    fn decode(&self, input: &UnitInput) -> Result<Decoded, String> {
        let sub = sub_of(input.unit);
        let mut d = Decoded::default();
        let mut used = Vec::new();
        for f in &input.files {
            match decode_file(sub, f, &mut used) {
                Ok(t) => {
                    d.items.extend(t.items);
                    d.files.push(DecodedFile {
                        original: f.path.to_string(),
                        container: Container::Plain,
                        content_size: f.bytes.len() as u64,
                        content_digest: Alg::Xxh3_128.of(&f.bytes),
                        nodes: vec![t.node],
                        kept: t.kept,
                    });
                }
                Err(why) => d.files.push(keep_whole(f, &why)),
            }
        }
        Ok(d)
    }

    fn encode(&self, _unit: &str, items: &dyn ItemSet, _original: &str, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        let first = node.items.first().ok_or("an audio node names its items")?;
        let get = |p: &str| items.get(p).ok_or_else(|| format!("no item {p}"));
        let fail = |r: Refusal| format!("{} {}", r.rule.id(), r.message);
        if first.contains("/banks/") || first.contains("/recordings/") {
            // The image is the stored `.bin` item.
            out.extend_from_slice(&get(node.items.get(1).ok_or("a bank node names its image")?)?);
        } else if first.contains("/reverb/") {
            let (_, fx) = Fx::from_toml(&get(first)?).map_err(fail)?;
            out.extend(fx.encode());
        } else {
            return Err(format!("{first} is not an item the encoder writes"));
        }
        Ok(())
    }

    fn stored_item(&self, _original: &str, node: &Node) -> Option<String> {
        let first = node.items.first()?;
        (first.contains("/banks/") || first.contains("/recordings/")).then(|| node.items.get(1).cloned()).flatten()
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in &input.files {
            let Some(kind) = file_kind(f.path) else { continue };
            let Some((_, stem)) = split_path(f.path) else { continue };
            let digest = Alg::Xxh3_128.of(&f.bytes);
            match kind {
                FileKind::Bank => {
                    if let (Some(key), Some(i)) = (bank_key(f.path), BankIndex::of_image(&f.bytes)) {
                        m.insert(format!("bank:{key}"), describe_bank(&i, &digest));
                    }
                }
                FileKind::Recording => {
                    if let Ok(h) = engine_sounds::gin_header(&f.bytes) {
                        m.insert(format!("gin:{stem}"), format!("{h:?}\n{digest}").into_bytes());
                    }
                }
                FileKind::MixMap => {
                    if let Some(raw) = Raw::parse(&f.bytes) {
                        m.insert(format!("mix:{stem}"), format!("{raw:?}").into_bytes());
                    }
                }
                FileKind::Reverb => {
                    if let Some(fx) = Fx::parse(&f.bytes) {
                        m.insert(format!("fx:{stem}"), format!("{fx:?}").into_bytes());
                    }
                }
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let sub = sub_of(unit);
        let fail = |r: Refusal| format!("{} {}", r.rule.id(), r.message);
        let mut m = BTreeMap::new();
        let banks = format!("audio/{sub}/banks/");
        let recs = format!("audio/{sub}/recordings/");
        for p in items.paths() {
            if let Some(key) = p.strip_prefix(&banks).and_then(|r| r.strip_suffix(".toml")) {
                let t = items.get(&p).ok_or("a bank file vanished")?;
                let bin = items.get(&bank_bin_item(sub, key)).ok_or_else(|| format!("{key}: no image"))?;
                let file = parse_bank_toml(&t).map_err(fail)?;
                check_bank(&file, &bin).map_err(fail)?;
                m.insert(format!("bank:{key}"), describe_bank(&file.index, &Alg::Xxh3_128.of(&bin)));
            } else if let Some(name) = p.strip_prefix(&recs).and_then(|r| r.strip_suffix(".toml")) {
                let t = items.get(&p).ok_or("a recording file vanished")?;
                let bin = items.get(&recording_bin_item(sub, name)).ok_or_else(|| format!("{name}: no GIN"))?;
                let rec = parse_recording_toml(name, &t, &bin).map_err(fail)?;
                m.insert(format!("gin:{name}"), format!("{:?}\n{}", rec.header, Alg::Xxh3_128.of(&bin)).into_bytes());
            } else if let Some(name) = p.strip_prefix("audio/common/mixmaps/").and_then(|r| r.strip_suffix(".toml")) {
                let (_, raw) = parse_mix_toml(&items.get(&p).ok_or("a mix map vanished")?).map_err(fail)?;
                m.insert(format!("mix:{name}"), format!("{raw:?}").into_bytes());
            } else if let Some(name) = p.strip_prefix("audio/common/reverb/").and_then(|r| r.strip_suffix(".toml")) {
                let (_, fx) = Fx::from_toml(&items.get(&p).ok_or("a preset vanished")?).map_err(fail)?;
                m.insert(format!("fx:{name}"), format!("{fx:?}").into_bytes());
            }
        }
        Ok(Box::new(BytesModel(m)))
    }
}

/// The bank image of the item set: the stored `.bin` (the original's file, byte for byte).
pub fn bank_image(items: &dyn ItemSet, sub: &str, key: &str) -> Option<ob_core::cache::Bytes> {
    items.get_bytes(&bank_bin_item(sub, key))
}

/// The GIN file of the item set.
pub fn recording_image(items: &dyn ItemSet, sub: &str, name: &str) -> Option<ob_core::cache::Bytes> {
    items.get_bytes(&recording_bin_item(sub, name))
}

#[cfg(test)]
mod tests;
