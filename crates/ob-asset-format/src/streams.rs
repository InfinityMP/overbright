//! The streamed audio, speech and music, as open files: kind `audio-streams` (docs/modding/asset-format/audio.md §3.1.3,
//! §3.4, §3.5). `SDATA/sdat.viv` is one BIG4 archive of ten entries; the kind turns it into
//!
//! - per speech bank `<B>` (`speech/<B>.{csi,evt,idx,big}`): `audio/speech/<B>/bank.toml` (`ob.speech-bank/1.0`: the
//!   switches, events, alternatives, steps and constraints, the index entries and their records) and `lines.bin`
//!   (the `.big`, the EA streams exactly as the archive holds them);
//! - the music map `<M>` (`pfdata/<M>.{mpf,mus}`): `audio/music/<M>/map.toml` (`ob.music-map/1.0`: nodes, events and
//!   the stream table) and `streams.bin` (the `.mus`).
//!
//! The streams are not re-coded: EA-XA, MicroTalk and EALayer3 give `f32` samples (or, for the music, a decoder that
//! differs from the original's in the last bits) that 16-bit PCM cannot hold, and FLAC of them would be larger than
//! three times the original (audio.md §5). So the audio is what the game decodes today, sample for sample.
//!
//! The small control files (`.csi`, `.evt`, `.idx`, `.mpf`) stay as a shadow in the residual: the TOML holds every
//! value the engine reads from them (proven by Eq1), the shadow holds every byte. The archive's header and
//! directory stay as bytes (`kept`), the zero fill between the entries is `fill` nodes.
//!
//! The archive is not rebuilt as one buffer for the game: [`crate::mount`] answers a reader of `SDATA/sdat.viv` with a
//! sequence of slices of the stored items ([`ob_core::game_fs::Pieces`]).

use crate::digest::Alg;
use crate::graduate::multi::Scope;
use crate::graduate::{Decoded, DecodedFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{Container, Fate, KeptRef, Layout, Node, Proof};
use crate::roads_text::{BytesModel, Tab, int_value};
use crate::text::{self, Supported, toml_string};
use crate::{Refusal, Rule};
use ob_formats::formats::mpf::{RawNode, Tables};
use ob_formats::formats::speech_data::{
    Alternative, Constraint, Entry, Event, Step, parse_csi, parse_evt_switches, parse_idx,
};
use ob_formats::formats::viv::Viv;
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub const ARCHIVE: &str = "SDATA/sdat.viv";
pub const SPEECH_SCHEMA: &str = "ob.speech-bank/1.0";
pub const MUSIC_SCHEMA: &str = "ob.music-map/1.0";
const SPEECH_SUPPORTED: &[Supported] = &[Supported { kind: "speech-bank", major: 1, minor: 0 }];
const MUSIC_SUPPORTED: &[Supported] = &[Supported { kind: "music-map", major: 1, minor: 0 }];
const MAX_TEXT: usize = 32 << 20;
const MAX_ROWS: usize = 1 << 20;
const KEPT_ALIGN: usize = 16;

fn aud(rule: Rule, msg: impl Into<String>) -> Refusal {
    Refusal::new(rule, msg)
}

pub fn speech_toml_item(bank: &str) -> String {
    format!("audio/speech/{bank}/bank.toml")
}

pub fn speech_lines_item(bank: &str) -> String {
    format!("audio/speech/{bank}/lines.bin")
}

pub fn music_toml_item(map: &str) -> String {
    format!("audio/music/{map}/map.toml")
}

pub fn music_streams_item(map: &str) -> String {
    format!("audio/music/{map}/streams.bin")
}

fn plain_name(s: &str) -> bool {
    (1..=63).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

// ---- EA streams ---------------------------------------------------------------------------------------------------

/// What the `SCHl` chunk of an EA stream says (audio.md §3.1.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamInfo {
    pub codec: u8,
    pub channels: u8,
    pub rate_hz: u32,
    pub frames: u32,
    /// The stream's length in bytes through its `SCEl`.
    pub len: usize,
}

/// Checks `d` (a stream, possibly followed by other bytes) against §3.1.3: `SCHl` first, every chunk at least 8 bytes
/// and inside `d`, a known codec, a `SCEl` last, and block frame counts that sum to the header's (`AUD.10`).
pub fn check_stream(d: &[u8]) -> Result<StreamInfo, Refusal> {
    let bad = |m: &str| aud(Rule::Aud10, m.to_string());
    let le = |o: usize| d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if d.get(..4) != Some(b"SCHl") || d.get(8..10) != Some(b"PT") {
        return Err(bad("the stream does not start with an SCHl chunk of a PT header"));
    }
    let head = le(4).filter(|&s| s >= 12).ok_or_else(|| bad("the SCHl chunk is shorter than 12 bytes"))? as usize;
    let (mut codec, mut channels, mut rate, mut frames) = (10u8, 1u8, 22050u32, 0u32);
    for (t, v) in ob_formats::formats::abk::tags(d.get(..head).ok_or_else(|| bad("the SCHl chunk runs past the data"))?, 12) {
        let Some(v) = v else { continue };
        match t {
            0x82 => channels = v as u8,
            0x84 => rate = u32::from(v as u16),
            0x85 => frames = v as u32,
            0xA0 => codec = v as u8,
            _ => {}
        }
    }
    if !matches!(codec, 10 | 4 | 0x16 | 0x17) {
        return Err(bad(&format!("the codec {codec} is none of 10, 4, 0x16, 0x17")));
    }
    let (mut o, mut sum) = (head, 0u64);
    loop {
        let size = le(o + 4).filter(|&s| s >= 8).ok_or_else(|| bad("a chunk is shorter than 8 bytes or the stream has no SCEl"))? as usize;
        let tag = d.get(o..o + 4).ok_or_else(|| bad("a chunk starts past the data"))?;
        let end = o.checked_add(size).filter(|&e| e <= d.len()).ok_or_else(|| bad("a chunk runs past the data"))?;
        match tag {
            b"SCDl" => sum += u64::from(le(o + 8).ok_or_else(|| bad("an SCDl chunk without its sample count"))? & 0x7FFF_FFFF),
            b"SCEl" => {
                if sum != u64::from(frames) {
                    return Err(bad(&format!("the blocks hold {sum} frames, the header says {frames}")));
                }
                return Ok(StreamInfo { codec, channels, rate_hz: rate, frames, len: end });
            }
            b"SCCl" | b"SCLl" => {}
            _ => return Err(bad(&format!("a chunk {:?} in a stream", String::from_utf8_lossy(tag)))),
        }
        o = end;
    }
}

// ---- speech banks -------------------------------------------------------------------------------------------------

/// What the engine reads of a speech bank's control files.
#[derive(Clone, Debug, Default)]
pub struct SpeechBank {
    pub switches: Vec<(String, u32)>,
    pub events: Vec<Event>,
    pub event_switches: Vec<String>,
    pub entries: Vec<Entry>,
}

impl SpeechBank {
    pub fn from_files(csi: &[u8], evt: &[u8], idx: &[u8]) -> SpeechBank {
        let (events, event_switches) = parse_evt_switches(evt);
        SpeechBank { switches: parse_csi(csi), events, event_switches, entries: parse_idx(idx) }
    }

    /// What Eq1 compares.
    pub fn describe(&self) -> String {
        format!("{:?}\n{:?}\n{:?}\n{:?}", self.switches, self.events, self.event_switches, self.entries)
    }
}

fn ints<T: std::fmt::Display>(v: &[T]) -> String {
    v.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

/// The bank's TOML (audio.md §3.4). `big_len` is the size of `lines.bin`.
pub fn speech_toml(bank: &str, b: &SpeechBank, big_len: usize) -> String {
    let mut s = format!(
        "schema = \"{SPEECH_SCHEMA}\"\nbank = {}\nlines = {{ file = \"lines.bin\", offset = 0, count = {big_len}, layout = \"ea_stream_set\" }}\n",
        toml_string(bank)
    );
    for (name, id) in &b.switches {
        let _ = write!(s, "\n[[switch]]\nname = {}\nid = 0x{id:08X}\n", toml_string(name));
    }
    for (i, e) in b.events.iter().enumerate() {
        let _ = write!(s, "\n[[event]]\nid = 0x{:04X}\n", e.id);
        if let Some(n) = b.event_switches.get(i) {
            let _ = writeln!(s, "switch = {}", toml_string(n));
        }
        let _ = write!(
            s,
            "lifetime = {}\npriority = {}\nkeys = {}\nlimits = {}\nchance = {}\nflags = {}\nvalues = {}\n",
            e.lifetime, e.priority, e.keys, e.limits, e.chance, e.flags, e.values
        );
        for a in &e.alternatives {
            let _ = write!(
                s,
                "\n[[event.alternative]]\nweight = {}\nchance = {}\nmode = {}\nstate = {}\n",
                a.weight, a.chance, a.mode, a.state
            );
            for st in &a.steps {
                let c: Vec<String> = st
                    .constraints
                    .iter()
                    .map(|c| format!("{{ mask = 0x{:08X}, component = {}, slot = {} }}", c.mask, c.component, c.slot))
                    .collect();
                let _ = write!(
                    s,
                    "\n[[event.alternative.step]]\nentry = 0x{:04X}\nentry_component = {}\nentry_mode = {}\nconstraint = [{}]\n",
                    st.entry,
                    st.entry_component,
                    st.entry_mode,
                    c.join(", ")
                );
            }
        }
    }
    for e in &b.entries {
        let _ = write!(
            s,
            "\n[[entry]]\nid = 0x{:04X}\nselector = 0x{:04X}\nbase = {}\nunit_bytes = {}\nend_units = {}\nhistory = {}\nunions = [{}]\n",
            e.id,
            e.selector,
            e.base,
            e.unit,
            e.end / e.unit.max(1),
            e.history,
            e.unions.iter().map(|u| format!("0x{u:08X}")).collect::<Vec<_>>().join(", ")
        );
        if let Some(en) = &e.enabled {
            let _ = writeln!(s, "enabled = [{}]", ints(en));
        }
        let _ = writeln!(s, "ring = {{ position = {}, slots = [{}] }}", e.ring.0, ints(&e.ring.1));
        let recs: Vec<String> = e
            .records
            .iter()
            .map(|(o, k)| format!("{{ offset_units = {}, keys = [{}] }}", o / e.unit.max(1), ints(k)))
            .collect();
        let _ = writeln!(s, "record = [{}]", if recs.is_empty() { String::new() } else { format!("\n  {},\n", recs.join(",\n  ")) });
    }
    s
}

fn int<'a>(t: &mut Tab<'a>, k: &'a str, lo: i64, hi: i64) -> Result<i64, Refusal> {
    t.int(k, lo, hi, None)
}

fn bytes_of(v: Option<&toml::Value>, what: &str, max: usize) -> Result<Vec<u8>, Refusal> {
    let Some(v) = v else { return Ok(Vec::new()) };
    let a = v.as_array().filter(|a| a.len() <= max).ok_or_else(|| aud(Rule::Aud6, format!("{what}: an array of bytes was expected")))?;
    a.iter().map(|x| int_value(x, 0, 255).map(|x| x as u8).map_err(|m| aud(Rule::Conv6, format!("{what}: {m}")))).collect()
}

/// A bank's TOML read back: the name, the bank and the `lines` size (`AUD.6`, `CONV.*`).
pub fn parse_speech_toml(bytes: &[u8]) -> Result<(String, SpeechBank, usize), Refusal> {
    let doc = text::parse_toml(text::decode(bytes, MAX_TEXT, Rule::Conv12)?)?;
    text::check_schema(&doc, SPEECH_SUPPORTED)?;
    let mut t = Tab::new(&doc, "speech bank");
    t.str("schema")?;
    t.str("language")?;
    let name = t.str("bank")?.ok_or_else(|| aud(Rule::Conv5, "speech bank: `bank` missing"))?.to_string();
    let lines = t.table("lines")?.ok_or_else(|| aud(Rule::Aud6, "speech bank: `lines` missing"))?;
    let mut lt = Tab::new(lines, "lines");
    let (file, layout) = (lt.str("file")?.unwrap_or(""), lt.str("layout")?.unwrap_or(""));
    let (off, count) = (lt.int("offset", 0, 0, Some(0))?, lt.int("count", 0, i64::from(u32::MAX) * 4, None)?);
    if file != "lines.bin" || layout != "ea_stream_set" || off != 0 {
        return Err(aud(Rule::Aud6, "lines: lines.bin, layout ea_stream_set at offset 0 was expected"));
    }
    lt.finish()?;
    let mut b = SpeechBank::default();
    for s in t.tables("switch", MAX_ROWS)? {
        let mut st = Tab::new(s, "switch");
        let n = st.str("name")?.ok_or_else(|| aud(Rule::Conv5, "switch: `name` missing"))?.to_string();
        b.switches.push((n, int(&mut st, "id", 0, u32::MAX.into())? as u32));
        st.finish()?;
    }
    for e in t.tables("event", MAX_ROWS)? {
        let mut et = Tab::new(e, "event");
        let id = int(&mut et, "id", 0, 65535)? as u16;
        let switch = et.str("switch")?.map(str::to_string);
        let (lifetime, priority) = (int(&mut et, "lifetime", 0, 65535)? as u16, int(&mut et, "priority", 0, 65535)? as u16);
        let (keys, limits) = (int(&mut et, "keys", 0, 255)? as u8, int(&mut et, "limits", 0, 255)? as u8);
        let chance = int(&mut et, "chance", -128, 127)? as i8;
        let (flags, values) = (int(&mut et, "flags", 0, 255)? as u8, int(&mut et, "values", 0, 255)? as u8);
        let mut alternatives = Vec::new();
        for a in et.tables("alternative", 256)? {
            let mut at = Tab::new(a, "alternative");
            let mut steps = Vec::new();
            for s in at.tables("step", 64)? {
                let mut stt = Tab::new(s, "step");
                let mut constraints = Vec::new();
                for c in stt.tables("constraint", 127)? {
                    let mut ct = Tab::new(c, "constraint");
                    constraints.push(Constraint {
                        mask: int(&mut ct, "mask", 0, u32::MAX.into())? as u32,
                        component: int(&mut ct, "component", 0, 255)? as u8,
                        slot: int(&mut ct, "slot", 0, 255)? as u8,
                    });
                    ct.finish()?;
                }
                steps.push(Step {
                    entry: int(&mut stt, "entry", 0, 65535)? as u16,
                    entry_component: int(&mut stt, "entry_component", 0, 255)? as u8,
                    entry_mode: int(&mut stt, "entry_mode", 0, 255)? as u8,
                    constraints,
                });
                stt.finish()?;
            }
            alternatives.push(Alternative {
                weight: int(&mut at, "weight", 0, 255)? as u8,
                chance: int(&mut at, "chance", 0, 255)? as u8,
                mode: int(&mut at, "mode", 0, 3)? as u8,
                state: int(&mut at, "state", 0, 255)? as u8,
                steps,
            });
            at.finish()?;
        }
        et.finish()?;
        if let Some(n) = switch {
            b.event_switches.push(n);
        }
        b.events.push(Event { id, lifetime, priority, keys, limits, chance, flags, values, alternatives });
    }
    for e in t.tables("entry", MAX_ROWS)? {
        let mut et = Tab::new(e, "entry");
        let unit = int(&mut et, "unit_bytes", 256, 65536)? as u32;
        let id = int(&mut et, "id", 0, 65535)? as u16;
        let selector = int(&mut et, "selector", 0, 65535)? as u16;
        let base = int(&mut et, "base", 0, u32::MAX.into())? as u32;
        let end_units = int(&mut et, "end_units", 0, 65535)? as u32;
        let history = int(&mut et, "history", 0, 255)? as u8;
        let unions: Vec<u32> = match et.value("unions") {
            None => Vec::new(),
            Some(v) => v
                .as_array()
                .ok_or_else(|| aud(Rule::Aud6, "entry: `unions` is an array"))?
                .iter()
                .map(|x| int_value(x, 0, u32::MAX.into()).map(|x| x as u32).map_err(|m| aud(Rule::Conv6, m)))
                .collect::<Result<_, _>>()?,
        };
        let enabled = if et.has("enabled") { Some(bytes_of(et.value("enabled"), "enabled", 1 << 16)?) } else { None };
        let ring = et.table("ring")?.ok_or_else(|| aud(Rule::Aud6, "entry: `ring` missing"))?;
        let mut rt = Tab::new(ring, "ring");
        let position = int(&mut rt, "position", 0, 255)? as u8;
        let slots = bytes_of(rt.value("slots"), "slots", 255)?;
        rt.finish()?;
        if slots.len() > usize::from(history) {
            return Err(aud(Rule::Aud6, "entry: `ring` is longer than `history`"));
        }
        let mut records = Vec::new();
        for r in et.tables("record", MAX_ROWS)? {
            let mut rt = Tab::new(r, "record");
            let o = int(&mut rt, "offset_units", 0, 65535)? as u32;
            let keys = bytes_of(rt.value("keys"), "keys", 255)?;
            rt.finish()?;
            if keys.len() != unions.len() {
                return Err(aud(Rule::Aud6, "entry: the keys of its records are not as many as its unions"));
            }
            records.push((o * unit, keys));
        }
        et.finish()?;
        b.entries.push(Entry { id, selector, keys: unions.len(), records, end: end_units * unit, unit, base, history, ring: (position, slots), unions, enabled });
    }
    t.finish()?;
    Ok((name, b, count as usize))
}

// ---- the music map ------------------------------------------------------------------------------------------------

/// The map's TOML (audio.md §3.5).
pub fn music_toml(map: &str, t: &Tables, mus_len: usize) -> String {
    let mut s = format!(
        "schema = \"{MUSIC_SCHEMA}\"\nmap = {}\nstreams_data = {{ file = \"streams.bin\", offset = 0, count = {mus_len}, layout = \"ea_stream_set\" }}\n",
        toml_string(map)
    );
    let nodes: Vec<String> =
        t.nodes.iter().map(|n| format!("{{ kind = {}, stream_id = {}, next = {} }}", n.kind, n.stream_id, n.next)).collect();
    let _ = writeln!(s, "node = [\n  {},\n]", nodes.join(",\n  "));
    let events: Vec<String> = t.events.iter().map(|e| format!("{{ start_node = {e} }}")).collect();
    let _ = writeln!(s, "event = [\n  {},\n]", events.join(",\n  "));
    let streams: Vec<String> = t.streams.iter().map(|(o, f)| format!("{{ offset = {o}, frames = {f} }}")).collect();
    let _ = writeln!(s, "stream = [\n  {},\n]", streams.join(",\n  "));
    s
}

/// A map's TOML read back (`AUD.7` for a node or event outside its table).
pub fn parse_music_toml(bytes: &[u8]) -> Result<(String, Tables, usize), Refusal> {
    let doc = text::parse_toml(text::decode(bytes, MAX_TEXT, Rule::Conv12)?)?;
    text::check_schema(&doc, MUSIC_SUPPORTED)?;
    let mut t = Tab::new(&doc, "music map");
    t.str("schema")?;
    let name = t.str("map")?.ok_or_else(|| aud(Rule::Conv5, "music map: `map` missing"))?.to_string();
    let sd = t.table("streams_data")?.ok_or_else(|| aud(Rule::Aud7, "music map: `streams_data` missing"))?;
    let mut sdt = Tab::new(sd, "streams_data");
    let (file, layout) = (sdt.str("file")?.unwrap_or(""), sdt.str("layout")?.unwrap_or(""));
    let (off, count) = (sdt.int("offset", 0, 0, Some(0))?, sdt.int("count", 0, i64::from(u32::MAX) * 4, None)?);
    if file != "streams.bin" || layout != "ea_stream_set" || off != 0 {
        return Err(aud(Rule::Aud7, "streams_data: streams.bin, layout ea_stream_set at offset 0 was expected"));
    }
    sdt.finish()?;
    let mut out = Tables::default();
    for n in t.tables("node", MAX_ROWS)? {
        let mut nt = Tab::new(n, "node");
        out.nodes.push(RawNode {
            kind: int(&mut nt, "kind", 0, 255)? as u8,
            stream_id: int(&mut nt, "stream_id", 0, 65535)? as u16,
            next: int(&mut nt, "next", 0, 255)? as u8,
        });
        nt.finish()?;
    }
    for e in t.tables("event", MAX_ROWS)? {
        let mut et = Tab::new(e, "event");
        out.events.push(int(&mut et, "start_node", 0, 65535)? as u16);
        et.finish()?;
    }
    for s in t.tables("stream", MAX_ROWS)? {
        let mut st = Tab::new(s, "stream");
        let o = int(&mut st, "offset", 0, i64::MAX)? as u64;
        if o % 128 != 0 {
            return Err(aud(Rule::Aud7, "a stream offset is not a multiple of 128"));
        }
        out.streams.push((o, int(&mut st, "frames", 0, u32::MAX.into())? as u32));
        st.finish()?;
    }
    t.finish()?;
    if out.events.iter().any(|&e| usize::from(e) >= out.nodes.len()) || out.nodes.iter().any(|n| usize::from(n.next) >= out.nodes.len().max(1) && n.next != 0) {
        return Err(aud(Rule::Aud7, "a node `next` or an event `start_node` lies outside the node table"));
    }
    Ok((name, out, count as usize))
}

// ---- the kind -----------------------------------------------------------------------------------------------------

/// One group of the archive's entries a kind decodes.
enum Group {
    Speech { bank: String, csi: usize, evt: usize, idx: usize, big: usize },
    Music { map: String, mpf: usize, mus: usize },
}

fn groups(entries: &[ob_formats::formats::viv::Entry]) -> Vec<Group> {
    let find = |name: String| entries.iter().position(|e| e.name.eq_ignore_ascii_case(&name));
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for e in entries {
        let lower = e.name.to_ascii_lowercase();
        if let Some(b) = lower.strip_prefix("speech/").and_then(|r| r.strip_suffix(".big")) {
            let real = &e.name["speech/".len()..e.name.len() - 4];
            if !plain_name(real) || seen.contains(&lower) {
                continue;
            }
            seen.push(lower.clone());
            if let (Some(csi), Some(evt), Some(idx), Some(big)) =
                (find(format!("speech/{b}.csi")), find(format!("speech/{b}.evt")), find(format!("speech/{b}.idx")), find(lower.clone()))
            {
                out.push(Group::Speech { bank: real.to_string(), csi, evt, idx, big });
            }
        } else if let Some(m) = lower.strip_prefix("pfdata/").and_then(|r| r.strip_suffix(".mpf")) {
            let real = &e.name["pfdata/".len()..e.name.len() - 4];
            if let (true, Some(mus)) = (plain_name(real), find(format!("pfdata/{m}.mus")))
                && let Some(mpf) = find(lower.clone())
            {
                out.push(Group::Music { map: real.to_string(), mpf, mus });
            }
        }
    }
    out
}

/// The items and node data of one group, or why the group stays whole.
struct Planned {
    items: Vec<Item>,
    /// entry index → (items the node names, whether its bytes are a shadow)
    nodes: BTreeMap<usize, (Vec<String>, bool)>,
}

fn plan(g: &Group, data: &[u8], entries: &[ob_formats::formats::viv::Entry]) -> Result<Planned, String> {
    let bytes = |i: usize| -> Result<&[u8], String> {
        let e = &entries[i];
        data.get(e.offset as usize..(e.offset + e.size) as usize).ok_or_else(|| format!("{} lies outside the archive", e.name))
    };
    match g {
        Group::Speech { bank, csi, evt, idx, big } => {
            let b = SpeechBank::from_files(bytes(*csi)?, bytes(*evt)?, bytes(*idx)?);
            if b.entries.is_empty() && b.events.is_empty() {
                return Err(format!("speech/{bank}: the control files hold nothing the engine reads"));
            }
            let lines = bytes(*big)?;
            let toml = speech_toml(bank, &b, lines.len());
            let (_, back, _) = parse_speech_toml(toml.as_bytes()).map_err(|r| r.message)?;
            if back.describe() != b.describe() {
                return Err(format!("speech/{bank}: the text does not read back as the engine's parse"));
            }
            let t = speech_toml_item(bank);
            let l = speech_lines_item(bank);
            let mut nodes = BTreeMap::new();
            for i in [*csi, *evt, *idx] {
                nodes.insert(i, (vec![t.clone()], true));
            }
            nodes.insert(*big, (vec![t.clone(), l.clone()], false));
            Ok(Planned {
                items: vec![
                    Item { path: t, bytes: toml.into_bytes(), stored: false },
                    Item { path: l, bytes: lines.to_vec(), stored: true },
                ],
                nodes,
            })
        }
        Group::Music { map, mpf, mus } => {
            let t = Tables::parse(bytes(*mpf)?).ok_or_else(|| format!("pfdata/{map}: not an xDFP map"))?;
            let streams = bytes(*mus)?;
            let toml = music_toml(map, &t, streams.len());
            let (_, back, _) = parse_music_toml(toml.as_bytes()).map_err(|r| r.message)?;
            if back != t {
                return Err(format!("pfdata/{map}: the text does not read back as the engine's parse"));
            }
            let (ti, si) = (music_toml_item(map), music_streams_item(map));
            let mut nodes = BTreeMap::new();
            nodes.insert(*mpf, (vec![ti.clone()], true));
            nodes.insert(*mus, (vec![ti.clone(), si.clone()], false));
            Ok(Planned {
                items: vec![
                    Item { path: ti, bytes: toml.into_bytes(), stored: false },
                    Item { path: si, bytes: streams.to_vec(), stored: true },
                ],
                nodes,
            })
        }
    }
}

pub struct AudioStreams;
pub static AUDIO_STREAMS: AudioStreams = AudioStreams;

fn header_size(d: &[u8]) -> Option<usize> {
    (ob_formats::formats::viv::header_kind(d) == 3 && d.len() >= 0x10)
        .then(|| u32::from_be_bytes([d[0xC], d[0xD], d[0xE], d[0xF]]) as usize)
        .filter(|&h| h <= d.len())
}

fn kept_node(path: &str, offset: u64, bytes: &[u8], kept: &mut Vec<u8>, reason: &str) -> Node {
    kept.resize(kept.len().next_multiple_of(KEPT_ALIGN), 0);
    let at = kept.len() as u64;
    kept.extend_from_slice(bytes);
    let mut n = Node::new(path, offset, bytes.len() as u64, Fate::Kept);
    n.kept = Some(KeptRef { file: "kept".into(), offset: at, count: bytes.len() as u64, layout: Layout::RawU8 });
    n.reason = Some(reason.to_string());
    n
}

fn whole(f: &crate::graduate::InputFile, reason: &str) -> DecodedFile {
    let mut kept = Vec::new();
    let nodes = if f.bytes.is_empty() { Vec::new() } else { vec![kept_node("file", 0, &f.bytes, &mut kept, reason)] };
    DecodedFile {
        original: f.path.to_string(),
        container: Container::Plain,
        content_size: f.bytes.len() as u64,
        content_digest: Alg::Xxh3_128.of(&f.bytes),
        nodes,
        kept,
    }
}

impl Kind for AudioStreams {
    fn name(&self) -> &'static str {
        "audio-streams"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], 1050)
    }
    fn since_epoch(&self) -> u32 {
        10
    }
    fn version(&self) -> u32 {
        1
    }
    fn scope(&self) -> Scope {
        Scope::new(&["global"]).files(&[ARCHIVE])
    }

    fn decode(&self, input: &UnitInput) -> Result<Decoded, String> {
        let mut d = Decoded::default();
        for f in &input.files {
            let data = &f.bytes[..];
            let viv = header_size(data).and_then(|h| Viv::parse_header(std::path::PathBuf::new(), &data[..h]).map(|v| (h, v)));
            let Some((hs, viv)) = viv else {
                d.files.push(whole(f, "not a BIG4 archive"));
                continue;
            };
            // Entries in file order, inside the file, not overlapping, after the header.
            let mut order: Vec<usize> = (0..viv.entries.len()).collect();
            order.sort_by_key(|&i| viv.entries[i].offset);
            let ok = order.windows(2).all(|w| viv.entries[w[0]].offset + viv.entries[w[0]].size <= viv.entries[w[1]].offset)
                && order.iter().all(|&i| viv.entries[i].offset >= hs as u64 && viv.entries[i].offset + viv.entries[i].size <= data.len() as u64);
            if !ok || viv.entries.is_empty() {
                d.files.push(whole(f, "an archive whose entries do not lie in order inside the file"));
                continue;
            }
            let mut planned: BTreeMap<usize, (Vec<String>, bool)> = BTreeMap::new();
            for g in groups(&viv.entries) {
                match plan(&g, data, &viv.entries) {
                    Ok(p) => {
                        d.items.extend(p.items);
                        planned.extend(p.nodes);
                    }
                    Err(why) => log::info!("audio-streams: {why}: kept whole"),
                }
            }
            let (mut nodes, mut kept) = (Vec::new(), Vec::new());
            nodes.push(kept_node("header", 0, &data[..hs], &mut kept, "the archive's header and directory"));
            let mut cursor = hs as u64;
            for (n, &i) in order.iter().enumerate() {
                let e = &viv.entries[i];
                if e.offset > cursor {
                    let gap = &data[cursor as usize..e.offset as usize];
                    nodes.push(if gap.iter().all(|&b| b == 0) {
                        let mut f = Node::new(format!("fill/{n}"), cursor, gap.len() as u64, Fate::Fill);
                        f.fill = 0;
                        f
                    } else {
                        kept_node(&format!("gap/{n}"), cursor, gap, &mut kept, "bytes between two entries")
                    });
                }
                let body = &data[e.offset as usize..(e.offset + e.size) as usize];
                let path = format!("entry/{}", e.name);
                nodes.push(match planned.get(&i) {
                    Some((items, true)) => {
                        let mut node = Node::new(path, e.offset, e.size, Fate::Decoded);
                        node.proof = Some(Proof::Values);
                        node.items = items.clone();
                        kept.resize(kept.len().next_multiple_of(KEPT_ALIGN), 0);
                        node.kept = Some(KeptRef { file: "kept".into(), offset: kept.len() as u64, count: e.size, layout: Layout::RawU8 });
                        kept.extend_from_slice(body);
                        node
                    }
                    Some((items, false)) => {
                        let mut node = Node::new(path, e.offset, e.size, Fate::Decoded);
                        node.proof = Some(Proof::Bytes);
                        node.items = items.clone();
                        node
                    }
                    None => kept_node(&path, e.offset, body, &mut kept, "an entry no reader of the kind claims"),
                });
                cursor = e.offset + e.size;
            }
            if (cursor as usize) < data.len() {
                let tail = &data[cursor as usize..];
                nodes.push(if tail.iter().all(|&b| b == 0) {
                    Node::new("fill/tail", cursor, tail.len() as u64, Fate::Fill)
                } else {
                    kept_node("tail", cursor, tail, &mut kept, "bytes after the last entry")
                });
            }
            d.files.push(DecodedFile {
                original: f.path.to_string(),
                container: Container::Plain,
                content_size: data.len() as u64,
                content_digest: Alg::Xxh3_128.of(data),
                nodes,
                kept,
            });
        }
        Ok(d)
    }

    fn encode(&self, _unit: &str, items: &dyn ItemSet, _original: &str, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        // The `.big` and `.mus` nodes are the stored streams; the control files are shadows and never encoded.
        let p = node.items.get(1).ok_or("a stream node names its streams")?;
        out.extend_from_slice(&items.get(p).ok_or_else(|| format!("no item {p}"))?);
        Ok(())
    }

    fn stored_item(&self, _original: &str, node: &Node) -> Option<String> {
        (node.proof == Some(Proof::Bytes)).then(|| node.items.get(1).cloned()).flatten()
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in &input.files {
            let data = &f.bytes[..];
            let Some(viv) = header_size(data).and_then(|h| Viv::parse_header(std::path::PathBuf::new(), &data[..h])) else { continue };
            for g in groups(&viv.entries) {
                let Ok(p) = plan(&g, data, &viv.entries) else { continue };
                let body = |i: usize| &data[viv.entries[i].offset as usize..(viv.entries[i].offset + viv.entries[i].size) as usize];
                match g {
                    Group::Speech { bank, csi, evt, idx, big } => {
                        let b = SpeechBank::from_files(body(csi), body(evt), body(idx));
                        m.insert(format!("speech:{bank}"), format!("{}\n{}", b.describe(), Alg::Xxh3_128.of(body(big))).into_bytes());
                    }
                    Group::Music { map, mpf, mus } => {
                        let t = Tables::parse(body(mpf)).ok_or("a music map that parsed before")?;
                        m.insert(format!("music:{map}"), format!("{t:?}\n{}", Alg::Xxh3_128.of(body(mus))).into_bytes());
                    }
                }
                drop(p);
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let fail = |r: Refusal| format!("{} {}", r.rule.id(), r.message);
        let mut m = BTreeMap::new();
        for p in items.paths() {
            if let Some(bank) = p.strip_prefix("audio/speech/").and_then(|r| r.strip_suffix("/bank.toml")) {
                let (_, b, count) = parse_speech_toml(&items.get(&p).ok_or("a bank file vanished")?).map_err(fail)?;
                let lines = items.get(&speech_lines_item(bank)).ok_or_else(|| format!("{bank}: no lines.bin"))?;
                if lines.len() != count {
                    return Err(format!("AUD.6 {bank}: lines.bin has {} bytes, `count` says {count}", lines.len()));
                }
                m.insert(format!("speech:{bank}"), format!("{}\n{}", b.describe(), Alg::Xxh3_128.of(&lines)).into_bytes());
            } else if let Some(map) = p.strip_prefix("audio/music/").and_then(|r| r.strip_suffix("/map.toml")) {
                let (_, t, count) = parse_music_toml(&items.get(&p).ok_or("a map file vanished")?).map_err(fail)?;
                let streams = items.get(&music_streams_item(map)).ok_or_else(|| format!("{map}: no streams.bin"))?;
                if streams.len() != count {
                    return Err(format!("AUD.7 {map}: streams.bin has {} bytes, `count` says {count}", streams.len()));
                }
                m.insert(format!("music:{map}"), format!("{t:?}\n{}", Alg::Xxh3_128.of(&streams)).into_bytes());
            }
        }
        Ok(Box::new(BytesModel(m)))
    }
}

#[cfg(test)]
mod tests;
