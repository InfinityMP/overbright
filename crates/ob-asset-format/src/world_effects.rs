//! The world's effects as open files: kind `world-effects` (docs/modding/asset-format/world.md §3.4.6, §3.7, §3.8).
//!
//! | Original chunk (file) | Item | Schema |
//! |---|---|---|
//! | `0x34250` horizon fog sources of `TRACKS/<R>.BUN` | `world/<R>/horizon.toml` | `ob.horizon/1.0` |
//! | `0x35021` particle effect descriptions of `TRACKS/<R>.BUN` | `world/<R>/effects.toml` | `ob.effects/1.0` |
//! | every `0x35020` pack of placed emitters of `TRACKS/STREAM<R>.BUN` | `world/<R>/emitters.toml` | `ob.emitters/1.0` |
//!
//! Every byte is a field of the text or derived (counts, versions, list links, a name's hash, the alignment fill); an
//! item is written only when all of its file's chunks come back byte for byte ([`crate::region_items`]). The game
//! reads them through [`horizon_sources`], [`descriptions`] and [`OpenEmitters`]: the open items when the mounted
//! base set holds them and the file was not replaced in the game folder, else the original's bytes.

use crate::region_items::{self as ri, Last, Part, Raw, RegionKind, hex32, missing};
use crate::roads_text::{self as rt, Tab};
use crate::text::{self, toml_string};
use crate::{Refusal, Rule};
use glam::{Mat4, Vec3};
use ob_formats::formats::bundle::{self, Chunk};
use ob_formats::formats::effect_data::{Cubic, Description, HorizonSource, Placed};
use ob_formats::formats::effects::{self as original, DESCRIPTION_CHUNK, HORIZON_SOURCES, PLACED_EMITTERS};
use ob_formats::formats::hash::bin_hash;
use std::collections::HashMap;
use std::path::Path;

/// The folder of the engine's reader the items are served under ([`ob_core::game_fs::items_of`]).
pub const FOLDER: &str = "world-effects";
/// What the layer names the items: the upper-case file names.
pub const HORIZON_REST: &str = "HORIZON.TOML";
pub const EFFECTS_REST: &str = "EFFECTS.TOML";
pub const EMITTERS_REST: &str = "EMITTERS.TOML";

const SOURCE: usize = 0x64;
const EFFECT: usize = 0x220;
const EMITTER: usize = 0xD0;
/// The list link's words on disk; the game overwrites them.
const LINK: u32 = 11;
/// The type of the sources the horizon fog reads (0x5DB910).
const HORIZON_TYPE: u32 = 6;
/// The usual value of a source's word at +0x30 (its reader is not known).
const U_0X30: f32 = 0.2;
const MAX_ROWS: usize = 65536;
/// The names of an effect, its texture and its group, and of an emitter: (offset, room).
const EFFECT_NAME: (usize, usize) = (0x180, 0x40);
const TEXTURE_NAME: (usize, usize) = (0x1C0, 0x30);
const GROUP_NAME: (usize, usize) = (0x1F0, 0x30);
const EMITTER_NAME: (usize, usize) = (0x90, 0x40);

pub(crate) static WORLD_EFFECTS: RegionKind = RegionKind {
    name: "world-effects",
    epoch: 9,
    ids: &[HORIZON_SOURCES, DESCRIPTION_CHUNK, PLACED_EMITTERS],
    parts: &[
        Part {
            file: "horizon.toml",
            rest: HORIZON_REST,
            stream: false,
            container: 0,
            ids: &[HORIZON_SOURCES],
            text: |c| Some(horizon_text(&parse_sources(only(c)?)?)),
            encode: encode_horizon,
            original_model: |c| per_chunk(c, original::parse_sources),
            open_model: |s| Ok(format!("{:?}", [sources(&parse_horizon_text(s)?)])),
        },
        Part {
            file: "effects.toml",
            rest: EFFECTS_REST,
            stream: false,
            container: 0,
            ids: &[DESCRIPTION_CHUNK],
            text: |c| Some(effects_text(&parse_effects(only(c)?)?)),
            encode: encode_effects,
            original_model: |c| per_chunk(c, original::parse_descriptions),
            open_model: |s| Ok(format!("{:?}", [engine_effects(&parse_effects_text(s)?)])),
        },
        Part {
            file: "emitters.toml",
            rest: EMITTERS_REST,
            stream: true,
            container: 0,
            ids: &[PLACED_EMITTERS],
            text: |c| Some(emitters_text(&c.iter().map(parse_pack).collect::<Option<Vec<_>>>()?)),
            encode: encode_emitters,
            original_model: |c| {
                format!("{:?}", c.iter().map(|r| original::parse_placed(r.chunk().aligned(16))).collect::<Vec<_>>())
            },
            open_model: |s| Ok(format!("{:?}", parse_emitters_text(s)?.iter().map(PackRec::engine).collect::<Vec<_>>())),
        },
    ],
};

/// What a parser of whole files makes of each chunk alone (the fill in front of the data is the chunk's own).
fn per_chunk<T: std::fmt::Debug>(chunks: &[Raw], parse: fn(&[u8]) -> Vec<T>) -> String {
    let one = |r: &Raw| {
        let mut file = Vec::new();
        ri::put_aligned(r.id, 0, r.aligned().unwrap_or_default(), &mut file);
        parse(&file)
    };
    format!("{:?}", chunks.iter().map(one).collect::<Vec<_>>())
}

/// The one chunk a file has of an id (every region has exactly one, some without records).
fn only<'a, 'b>(c: &'b [Raw<'a>]) -> Option<&'b Raw<'a>> {
    let [one] = c else { return None };
    Some(one)
}

/// The records of a chunk with the header `head` (two words), `version` and the count.
fn rows<'a>(c: &Raw<'a>, version: u32, size: usize) -> Option<([u32; 2], std::slice::ChunksExact<'a, u8>)> {
    let b = c.aligned()?;
    let (h, rows) = b.split_at_checked(0x10)?;
    let fits = rt::u32_at(h, 8) == version && Some(rows.len()) == (rt::u32_at(h, 0xC) as usize).checked_mul(size);
    fits.then(|| ([rt::u32_at(h, 0), rt::u32_at(h, 4)], rows.chunks_exact(size)))
}

fn head(words: [u32; 2], version: u32, count: usize) -> Vec<u8> {
    let mut b = Vec::new();
    [words[0], words[1], version, count as u32].iter().for_each(|&x| rt::put_u32(&mut b, x));
    b
}

fn linked(r: &[u8]) -> bool {
    (rt::u32_at(r, 0), rt::u32_at(r, 4)) == (LINK, LINK)
}

fn name_of(r: &[u8], (at, room): (usize, usize)) -> Option<String> {
    ri::name_at(&r[at..at + room])
}

fn no_chunk(k: usize) -> Refusal {
    Refusal::new(Rule::Conv5, format!("no chunk {k}"))
}

/// An entry's `index` in a whole file: its place, so that an entry copied into a mod names the same record.
fn index_field(t: &mut Tab, what: &str, at: usize) -> Result<(), Refusal> {
    match ri::u32_field(t, "index", None)? as usize {
        i if i == at => Ok(()),
        i => Err(Refusal::new(Rule::Conv6, format!("{what}: `index` is {i} at place {at}")).in_field("index")),
    }
}

pub(super) fn start<'a>(doc: &'a toml::Table, kind: &'static str, what: &str, list: &'static str) -> Result<Tab<'a>, Refusal> {
    text::check_schema(doc, &[text::Supported { kind, major: 1, minor: 0 }])?;
    let mut tab = Tab::new(doc, what);
    tab.str("schema")?;
    if tab.has(list) { Ok(tab) } else { Err(missing(what, list)) }
}

// ============================================================================================================
// Horizon fog sources
// ============================================================================================================

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SourceRec {
    kind: u32,
    colour: [f32; 3],
    position: [f32; 3],
    full: f32,
    u_0x30: f32,
    start: f32,
    u_0x44: [f32; 4],
    u_0x58: [f32; 3],
}

fn parse_sources(c: &Raw) -> Option<Vec<SourceRec>> {
    let (words, rows) = rows(c, 2, SOURCE)?;
    let one = |r: &[u8]| {
        let known = linked(r)
            && ri::zero(&r[0x18..0x20])
            && ri::zero(&r[0x3C..0x40])
            && [(0x38, 0.5f32), (0x40, 1.0), (0x54, 1.0)].iter().all(|&(at, x)| rt::u32_at(r, at) == x.to_bits());
        known.then(|| SourceRec {
            kind: rt::u32_at(r, 8),
            colour: ri::floats_at(r, 0xC),
            position: ri::floats_at(r, 0x20),
            full: rt::f32_at(r, 0x2C),
            u_0x30: rt::f32_at(r, 0x30),
            start: rt::f32_at(r, 0x34),
            u_0x44: ri::floats_at(r, 0x44),
            u_0x58: ri::floats_at(r, 0x58),
        })
    };
    (words == [3, 3]).then(|| rows.map(one).collect())?
}

fn encode_horizon(src: &str, id: u32, k: usize, at: u64, out: &mut Vec<u8>) -> Result<(), Refusal> {
    let list = parse_horizon_text(src)?;
    if k != 0 {
        return Err(no_chunk(k));
    }
    let mut b = head([3, 3], 2, list.len());
    for s in &list {
        [LINK, LINK, s.kind].iter().for_each(|&x| rt::put_u32(&mut b, x));
        ri::put_floats(&mut b, &s.colour);
        b.extend_from_slice(&[0; 8]);
        ri::put_floats(&mut b, &s.position);
        ri::put_floats(&mut b, &[s.full, s.u_0x30, s.start, 0.5, 0.0, 1.0]);
        ri::put_floats(&mut b, &s.u_0x44);
        rt::put_f32(&mut b, 1.0);
        ri::put_floats(&mut b, &s.u_0x58);
    }
    ri::put_aligned(id, at, &b, out);
    Ok(())
}

fn source_text(o: &mut String, index: usize, s: &SourceRec) {
    rt::line(o, format_args!("\n[[source]]\nindex = {index}"));
    if s.kind != HORIZON_TYPE {
        rt::line(o, format_args!("type = {}", s.kind));
    }
    rt::line(o, format_args!("colour = {}", rt::vec(&s.colour)));
    rt::line(o, format_args!("position = {}", rt::vec(&s.position)));
    rt::line(o, format_args!("start_m = {}", rt::f(s.start)));
    rt::line(o, format_args!("full_m = {}", rt::f(s.full)));
    if s.u_0x30.to_bits() != U_0X30.to_bits() {
        rt::line(o, format_args!("u_0x30 = {}", rt::f(s.u_0x30)));
    }
    if !rt::is_zero(&s.u_0x44) {
        rt::line(o, format_args!("u_0x44 = {}", rt::vec(&s.u_0x44)));
    }
    if !rt::is_zero(&s.u_0x58) {
        rt::line(o, format_args!("u_0x58 = {}", rt::vec(&s.u_0x58)));
    }
}

fn horizon_text(list: &[SourceRec]) -> String {
    let mut o = String::from("schema = \"ob.horizon/1.0\"\n");
    if list.is_empty() {
        o.push_str("source = []\n");
    }
    list.iter().enumerate().for_each(|(i, s)| source_text(&mut o, i, s));
    o
}

/// The fields of a source; one that is left out keeps `below`'s value (None: the fields with a meaning are required).
fn read_source(t: &mut Tab, below: Option<&SourceRec>) -> Result<SourceRec, Refusal> {
    Ok(SourceRec {
        kind: ri::u32_field(t, "type", Some(below.map_or(HORIZON_TYPE, |b| b.kind)))?,
        colour: t.floats("colour", below.map(|b| b.colour))?,
        position: t.floats("position", below.map(|b| b.position))?,
        full: t.f32("full_m", below.map(|b| b.full))?,
        u_0x30: t.f32("u_0x30", Some(below.map_or(U_0X30, |b| b.u_0x30)))?,
        start: t.f32("start_m", below.map(|b| b.start))?,
        u_0x44: t.floats("u_0x44", Some(below.map_or([0.0; 4], |b| b.u_0x44)))?,
        u_0x58: t.floats("u_0x58", Some(below.map_or([0.0; 3], |b| b.u_0x58)))?,
    })
}

pub(crate) fn parse_horizon_text(src: &str) -> Result<Vec<SourceRec>, Refusal> {
    let doc = text::parse_toml(src)?;
    let mut tab = start(&doc, "horizon", "horizon fog file", "source")?;
    let mut out = Vec::new();
    for (i, s) in tab.tables("source", MAX_ROWS)?.into_iter().enumerate() {
        let mut t = Tab::new(s, "horizon fog source");
        index_field(&mut t, "horizon fog source", i)?;
        out.push(read_source(&mut t, None)?);
        t.finish()?;
    }
    tab.finish()?;
    Ok(out)
}

impl SourceRec {
    fn engine(&self, index: u32) -> HorizonSource {
        HorizonSource { index, colour: self.colour, position: Vec3::from(self.position), full: self.full, start: self.start }
    }

    fn of(s: &HorizonSource) -> SourceRec {
        SourceRec {
            kind: HORIZON_TYPE,
            colour: s.colour,
            position: s.position.to_array(),
            full: s.full,
            u_0x30: U_0X30,
            start: s.start,
            u_0x44: [0.0; 4],
            u_0x58: [0.0; 3],
        }
    }
}

/// The sources the engine uses: those of the horizon fog's type.
fn sources(list: &[SourceRec]) -> Vec<HorizonSource> {
    let one = |(i, s): (usize, &SourceRec)| (s.kind == HORIZON_TYPE).then(|| s.engine(i as u32));
    list.iter().enumerate().filter_map(one).collect()
}

// ============================================================================================================
// Particle effect descriptions
// ============================================================================================================

/// The byte fields at +0x18..+0x22, in order.
const BYTES: [&str; 10] = [
    "cone_spread",
    "columns_log2",
    "rows_log2",
    "fps",
    "random_frame",
    "random_flip",
    "carried",
    "aspect",
    "orientation",
    "low_detail",
];
/// The pairs (a value and its spread) at +0x24, +0x2C, ... in order.
const PAIRS: [&str; 5] = ["on_time_s", "off_time_s", "rate", "life_s", "speed"];

/// A name and its hash; the text is empty where only the hash is known.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Word {
    text: String,
    hash: u32,
}

impl Word {
    fn named(text: String) -> Word {
        Word { hash: bin_hash(&text), text }
    }

    fn hash(hash: u32) -> Word {
        Word { text: String::new(), hash }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EffectRec {
    name: String,
    texture: Word,
    group: Word,
    bytes: [u8; 10],
    pairs: [[f32; 2]; 5],
    spin_range: f32,
    cone: f32,
    inherit: [f32; 2],
    marker_group: u32,
    offset: [f32; 3],
    extent: [f32; 3],
    range: f32,
    gravity: f32,
    drag: f32,
    max_pixels: f32,
    key_times: [f32; 4],
    key_colours: [f32; 16],
    key_sizes: [f32; 4],
    key_spins: [f32; 4],
    colour: [f32; 16],
    size: [f32; 16],
}

fn parse_effects(c: &Raw) -> Option<Vec<EffectRec>> {
    let (words, rows) = rows(c, 4, EFFECT)?;
    let one = |r: &[u8]| {
        let name = name_of(r, EFFECT_NAME)?;
        let (texture, group) = (Word::named(name_of(r, TEXTURE_NAME)?), Word::named(name_of(r, GROUP_NAME)?));
        let hashes = [bin_hash(&name), texture.hash, group.hash];
        let known = linked(r)
            && (0..3).all(|i| rt::u32_at(r, 8 + 4 * i) == hashes[i])
            && [(0x14, 0x18), (0x22, 0x24), (0x6C, 0x70), (0x7C, 0x80)].iter().all(|&(a, b)| ri::zero(&r[a..b]));
        known.then(|| EffectRec {
            name,
            texture,
            group,
            bytes: std::array::from_fn(|i| r[0x18 + i]),
            pairs: std::array::from_fn(|i| ri::floats_at(r, 0x24 + 8 * i)),
            spin_range: rt::f32_at(r, 0x4C),
            cone: rt::f32_at(r, 0x50),
            inherit: ri::floats_at(r, 0x54),
            marker_group: rt::u32_at(r, 0x5C),
            offset: ri::floats_at(r, 0x60),
            extent: ri::floats_at(r, 0x70),
            range: rt::f32_at(r, 0x80),
            gravity: rt::f32_at(r, 0x84),
            drag: rt::f32_at(r, 0x88),
            max_pixels: rt::f32_at(r, 0x8C),
            key_times: ri::floats_at(r, 0x90),
            key_colours: ri::floats_at(r, 0xA0),
            key_sizes: ri::floats_at(r, 0xE0),
            key_spins: ri::floats_at(r, 0xF0),
            colour: ri::floats_at(r, 0x100),
            size: ri::floats_at(r, 0x140),
        })
    };
    (words == [7, 7]).then(|| rows.map(one).collect())?
}

impl EffectRec {
    /// The 0x220-byte record.
    fn record(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(EFFECT);
        let hashes = [bin_hash(&self.name), self.texture.hash, self.group.hash];
        [LINK, LINK, hashes[0], hashes[1], hashes[2], 0].iter().for_each(|&x| rt::put_u32(&mut b, x));
        b.extend_from_slice(&self.bytes);
        b.extend_from_slice(&[0; 2]);
        self.pairs.iter().for_each(|p| ri::put_floats(&mut b, p));
        ri::put_floats(&mut b, &[self.spin_range, self.cone, self.inherit[0], self.inherit[1]]);
        rt::put_u32(&mut b, self.marker_group);
        ri::put_floats(&mut b, &self.offset);
        rt::put_u32(&mut b, 0);
        ri::put_floats(&mut b, &self.extent);
        rt::put_u32(&mut b, 0);
        ri::put_floats(&mut b, &[self.range, self.gravity, self.drag, self.max_pixels]);
        ri::put_floats(&mut b, &self.key_times);
        ri::put_floats(&mut b, &self.key_colours);
        ri::put_floats(&mut b, &self.key_sizes);
        ri::put_floats(&mut b, &self.key_spins);
        ri::put_floats(&mut b, &self.colour);
        ri::put_floats(&mut b, &self.size);
        ri::put_name(&mut b, &self.name, EFFECT_NAME.1);
        ri::put_name(&mut b, &self.texture.text, TEXTURE_NAME.1);
        ri::put_name(&mut b, &self.group.text, GROUP_NAME.1);
        b
    }

    fn engine(&self) -> Description {
        let b = &self.bytes;
        let rows = |m: &[f32; 16]| Cubic(std::array::from_fn(|r| std::array::from_fn(|c| m[4 * r + c])));
        Description {
            name: self.name.clone(),
            hash: bin_hash(&self.name),
            texture: self.texture.hash,
            group: self.group.hash,
            spherical: b[0] == 0,
            columns_log2: b[1],
            rows_log2: b[2],
            fps: b[3],
            random_frame: b[4] != 0,
            random_flip: b[5] != 0,
            carried: b[6] != 0,
            aspect: (b[7] as i8).clamp(0, 3) as u8,
            orientation: b[8] & 0xF,
            low_detail: b[9] != 0,
            on_time: self.pairs[0],
            off_time: self.pairs[1],
            rate: self.pairs[2],
            life: self.pairs[3],
            speed: self.pairs[4],
            spin_range: self.spin_range,
            cone: self.cone,
            inherit: self.inherit,
            offset: Vec3::from(self.offset),
            extent: Vec3::from(self.extent),
            range: self.range,
            gravity: self.gravity,
            drag: self.drag,
            max_pixels: self.max_pixels,
            color: rows(&self.colour),
            size: rows(&self.size),
            marker_group: self.marker_group,
            key_times: self.key_times,
            key_colors: rows(&self.key_colours).0,
        }
    }
}

impl EffectRec {
    fn of(d: &Description) -> EffectRec {
        let rows = |m: &[[f32; 4]; 4]| -> [f32; 16] { std::array::from_fn(|i| m[i / 4][i % 4]) };
        let b = u8::from;
        EffectRec {
            name: d.name.clone(),
            texture: Word::hash(d.texture),
            group: Word::hash(d.group),
            bytes: [
                b(!d.spherical),
                d.columns_log2,
                d.rows_log2,
                d.fps,
                b(d.random_frame),
                b(d.random_flip),
                b(d.carried),
                d.aspect,
                d.orientation,
                b(d.low_detail),
            ],
            pairs: [d.on_time, d.off_time, d.rate, d.life, d.speed],
            spin_range: d.spin_range,
            cone: d.cone,
            inherit: d.inherit,
            marker_group: d.marker_group,
            offset: d.offset.to_array(),
            extent: d.extent.to_array(),
            range: d.range,
            gravity: d.gravity,
            drag: d.drag,
            max_pixels: d.max_pixels,
            key_times: d.key_times,
            key_colours: rows(&d.key_colors),
            key_sizes: [0.0; 4],
            key_spins: [0.0; 4],
            colour: rows(&d.color.0),
            size: rows(&d.size.0),
        }
    }
}

fn engine_effects(list: &[EffectRec]) -> Vec<Description> {
    list.iter().map(EffectRec::engine).collect()
}

fn encode_effects(src: &str, id: u32, k: usize, at: u64, out: &mut Vec<u8>) -> Result<(), Refusal> {
    let list = parse_effects_text(src)?;
    if k != 0 {
        return Err(no_chunk(k));
    }
    let mut b = head([7, 7], 4, list.len());
    list.iter().for_each(|e| b.extend_from_slice(&e.record()));
    ri::put_aligned(id, at, &b, out);
    Ok(())
}

/// 16 floats as four rows of four.
fn four_rows(m: &[f32; 16]) -> String {
    let rows: Vec<String> = m.chunks_exact(4).map(|r| rt::vec(&[r[0], r[1], r[2], r[3]])).collect();
    format!("[{}]", rows.join(", "))
}

fn read_rows<'a>(t: &mut Tab<'a>, what: &str, key: &'a str, below: Option<[f32; 16]>) -> Result<[f32; 16], Refusal> {
    let Some(a) = t.array(key, 4)? else { return below.ok_or_else(|| missing(what, key)) };
    if a.len() != 4 {
        return Err(Refusal::new(Rule::Conv6, format!("{what}: `{key}` is four rows of four numbers")).in_field(key));
    }
    let mut m = [0.0; 16];
    for (row, v) in m.chunks_exact_mut(4).zip(a) {
        row.copy_from_slice(&rt::floats_value::<4>(v).map_err(|r| r.in_field(key))?);
    }
    Ok(m)
}

fn effect_text(o: &mut String, e: &EffectRec) {
    o.push_str("\n[[effect]]\n");
    rt::line(o, format_args!("name = {}", toml_string(&e.name)));
    for (key, w) in [("texture", &e.texture), ("group", &e.group)] {
        let v = if w.text.is_empty() { hex32(w.hash) } else { toml_string(&w.text) };
        rt::line(o, format_args!("{key} = {v}"));
    }
    for (key, v) in BYTES.iter().zip(e.bytes) {
        rt::line(o, format_args!("{key} = {v}"));
    }
    for (key, v) in PAIRS.iter().zip(&e.pairs) {
        rt::line(o, format_args!("{key} = {}", rt::vec(v)));
    }
    rt::line(o, format_args!("spin_range_deg = {}", rt::f(e.spin_range)));
    rt::line(o, format_args!("cone_deg = {}", rt::f(e.cone)));
    rt::line(o, format_args!("inherit = {}", rt::vec(&e.inherit)));
    rt::line(o, format_args!("marker_group = {}", e.marker_group));
    rt::line(o, format_args!("offset = {}", rt::vec(&e.offset)));
    rt::line(o, format_args!("extent = {}", rt::vec(&e.extent)));
    for (key, v) in [("range_m", e.range), ("gravity", e.gravity), ("drag", e.drag), ("max_pixels", e.max_pixels)] {
        rt::line(o, format_args!("{key} = {}", rt::f(v)));
    }
    rt::line(o, format_args!("key_times = {}", rt::vec(&e.key_times)));
    rt::line(o, format_args!("key_colours = {}", four_rows(&e.key_colours)));
    rt::line(o, format_args!("key_sizes = {}", rt::vec(&e.key_sizes)));
    rt::line(o, format_args!("key_spins = {}", rt::vec(&e.key_spins)));
    rt::line(o, format_args!("colour = {}", four_rows(&e.colour)));
    rt::line(o, format_args!("size = {}", four_rows(&e.size)));
}

fn effects_text(list: &[EffectRec]) -> String {
    let mut o = String::from("schema = \"ob.effects/1.0\"\n");
    if list.is_empty() {
        o.push_str("effect = []\n");
    }
    list.iter().for_each(|e| effect_text(&mut o, e));
    o
}

/// A required name that fits `room` bytes with its NUL.
fn read_name<'a>(t: &mut Tab<'a>, what: &str, key: &'a str, room: usize) -> Result<String, Refusal> {
    let n = t.str(key)?.ok_or_else(|| missing(what, key))?;
    if n.is_empty() || n.len() >= room || !n.bytes().all(|b| (0x21..0x7F).contains(&b)) {
        let m = format!("{what}: `{key}` is 1 to {} printable ASCII characters without spaces", room - 1);
        return Err(Refusal::new(Rule::Conv6, m).in_field(key));
    }
    Ok(n.to_string())
}

/// A name, or a hash (`0x` and eight digits) where only that is known; left out, `below`'s.
fn read_word<'a>(t: &mut Tab<'a>, key: &'a str, room: usize, below: Option<&Word>) -> Result<Word, Refusal> {
    if let (Some(b), false) = (below, t.has(key)) {
        return Ok(b.clone());
    }
    let n = read_name(t, "effect", key, room)?;
    if n.starts_with("0x") { rt::nameref(&n).map(Word::hash).map_err(|r| r.in_field(key)) } else { Ok(Word::named(n)) }
}

/// The fields of an effect but its name; one that is left out keeps `below`'s value (None: all are required).
fn read_effect(t: &mut Tab, name: String, below: Option<&EffectRec>) -> Result<EffectRec, Refusal> {
    const W: &str = "effect";
    let mut bytes = [0; 10];
    for (i, key) in BYTES.into_iter().enumerate() {
        bytes[i] = t.int(key, 0, 255, below.map(|b| i64::from(b.bytes[i])))? as u8;
    }
    let mut pairs = [[0.0; 2]; 5];
    for (i, key) in PAIRS.into_iter().enumerate() {
        pairs[i] = t.floats(key, below.map(|b| b.pairs[i]))?;
    }
    Ok(EffectRec {
        name,
        texture: read_word(t, "texture", TEXTURE_NAME.1, below.map(|b| &b.texture))?,
        group: read_word(t, "group", GROUP_NAME.1, below.map(|b| &b.group))?,
        bytes,
        pairs,
        spin_range: t.f32("spin_range_deg", below.map(|b| b.spin_range))?,
        cone: t.f32("cone_deg", below.map(|b| b.cone))?,
        inherit: t.floats("inherit", below.map(|b| b.inherit))?,
        marker_group: ri::u32_field(t, "marker_group", below.map(|b| b.marker_group))?,
        offset: t.floats("offset", below.map(|b| b.offset))?,
        extent: t.floats("extent", below.map(|b| b.extent))?,
        range: t.f32("range_m", below.map(|b| b.range))?,
        gravity: t.f32("gravity", below.map(|b| b.gravity))?,
        drag: t.f32("drag", below.map(|b| b.drag))?,
        max_pixels: t.f32("max_pixels", below.map(|b| b.max_pixels))?,
        key_times: t.floats("key_times", below.map(|b| b.key_times))?,
        key_colours: read_rows(t, W, "key_colours", below.map(|b| b.key_colours))?,
        key_sizes: t.floats("key_sizes", below.map(|b| b.key_sizes))?,
        key_spins: t.floats("key_spins", below.map(|b| b.key_spins))?,
        colour: read_rows(t, W, "colour", below.map(|b| b.colour))?,
        size: read_rows(t, W, "size", below.map(|b| b.size))?,
    })
}

pub(crate) fn parse_effects_text(src: &str) -> Result<Vec<EffectRec>, Refusal> {
    let doc = text::parse_toml(src)?;
    let mut tab = start(&doc, "effects", "effects file", "effect")?;
    let mut out = Vec::new();
    for e in tab.tables("effect", MAX_ROWS)? {
        let mut t = Tab::new(e, "effect");
        let name = read_name(&mut t, "effect", "name", EFFECT_NAME.1)?;
        out.push(read_effect(&mut t, name, None)?);
        t.finish()?;
    }
    tab.finish()?;
    Ok(out)
}

// ============================================================================================================
// Placed emitters
// ============================================================================================================

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EmitterRec {
    name: String,
    description: u32,
    state: u32,
    u_0x28: u32,
    switch: u32,
    transform: [f32; 16],
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PackRec {
    section: u32,
    emitters: Vec<EmitterRec>,
}

fn parse_pack(c: &Raw) -> Option<PackRec> {
    let (words, rows) = rows(c, 6, EMITTER)?;
    let one = |r: &[u8]| {
        let name = name_of(r, EMITTER_NAME)?;
        let known = linked(r)
            && rt::u32_at(r, 8) == bin_hash(&name)
            && [(0x14, 0x28), (0x30, 0x40), (0x80, 0x90)].iter().all(|&(a, b)| ri::zero(&r[a..b]));
        known.then(|| EmitterRec {
            name,
            description: rt::u32_at(r, 0xC),
            state: rt::u32_at(r, 0x10),
            u_0x28: rt::u32_at(r, 0x28),
            switch: rt::u32_at(r, 0x2C),
            transform: ri::floats_at(r, 0x40),
        })
    };
    let emitters = rows.map(one).collect::<Option<_>>()?;
    (words[1] == 0).then_some(PackRec { section: words[0], emitters })
}

fn encode_emitters(src: &str, id: u32, k: usize, at: u64, out: &mut Vec<u8>) -> Result<(), Refusal> {
    static LAST: Last<Vec<PackRec>> = Last::new();
    let all = LAST.read(src, parse_emitters_text)?;
    let p = all.get(k).ok_or_else(|| no_chunk(k))?;
    let mut b = head([p.section, 0], 6, p.emitters.len());
    for e in &p.emitters {
        [LINK, LINK, bin_hash(&e.name), e.description, e.state].iter().for_each(|&x| rt::put_u32(&mut b, x));
        b.extend_from_slice(&[0; 0x14]);
        rt::put_u32(&mut b, e.u_0x28);
        rt::put_u32(&mut b, e.switch);
        b.extend_from_slice(&[0; 0x10]);
        ri::put_floats(&mut b, &e.transform);
        b.extend_from_slice(&[0; 0x10]);
        ri::put_name(&mut b, &e.name, EMITTER_NAME.1);
    }
    ri::put_aligned(id, at, &b, out);
    Ok(())
}

/// The text of a switch: `FREE_ROAM`, a barrier group's name, else the hash.
fn switch_text(h: u32) -> String {
    if h == bin_hash("FREE_ROAM") { toml_string("FREE_ROAM") } else { rt::name_text(h) }
}

fn emitter_text(o: &mut String, index: usize, e: &EmitterRec) {
    rt::line(o, format_args!("\n[[pack.emitter]]\nindex = {index}"));
    rt::line(o, format_args!("name = {}", toml_string(&e.name)));
    rt::line(o, format_args!("effect = {}", hex32(e.description)));
    if e.state != 1 {
        rt::line(o, format_args!("state = {}", e.state));
    }
    if e.switch != 0 {
        rt::line(o, format_args!("switch = {}", switch_text(e.switch)));
    }
    if e.u_0x28 != 0 {
        rt::line(o, format_args!("u_0x28 = 0x{:08X}", e.u_0x28));
    }
    rt::line(o, format_args!("transform = {}", rt::vec(&e.transform)));
}

fn emitters_text(packs: &[PackRec]) -> String {
    let mut o = String::from("schema = \"ob.emitters/1.0\"\n");
    for p in packs {
        rt::line(&mut o, format_args!("\n[[pack]]\nsection = {}", p.section));
        if p.emitters.is_empty() {
            o.push_str("emitter = []\n");
        }
        p.emitters.iter().enumerate().for_each(|(i, e)| emitter_text(&mut o, i, e));
    }
    o
}

/// The fields of an emitter but its name; one that is left out keeps `below`'s value.
fn read_emitter(t: &mut Tab, name: String, below: Option<&EmitterRec>) -> Result<EmitterRec, Refusal> {
    let description = match (t.name("effect")?, below) {
        (Some(h), _) => h,
        (None, Some(b)) => b.description,
        (None, None) => return Err(missing("emitter", "effect")),
    };
    Ok(EmitterRec {
        name,
        description,
        state: ri::u32_field(t, "state", Some(below.map_or(1, |b| b.state)))?,
        u_0x28: ri::u32_field(t, "u_0x28", Some(below.map_or(0, |b| b.u_0x28)))?,
        switch: t.name("switch")?.unwrap_or(below.map_or(0, |b| b.switch)),
        transform: t.floats("transform", below.map(|b| b.transform))?,
    })
}

pub(crate) fn parse_emitters_text(src: &str) -> Result<Vec<PackRec>, Refusal> {
    const W: &str = "emitter";
    let doc = text::parse_toml(src)?;
    let mut tab = start(&doc, "emitters", "emitters file", "pack")?;
    let mut out = Vec::new();
    for p in tab.tables("pack", MAX_ROWS)? {
        let mut t = Tab::new(p, "emitter pack");
        let section = ri::u32_field(&mut t, "section", None)?;
        if !t.has(W) {
            return Err(missing("emitter pack", W));
        }
        let mut emitters = Vec::new();
        for (i, e) in t.tables(W, MAX_ROWS)?.into_iter().enumerate() {
            let mut t = Tab::new(e, W);
            index_field(&mut t, W, i)?;
            let name = read_name(&mut t, W, "name", EMITTER_NAME.1)?;
            emitters.push(read_emitter(&mut t, name, None)?);
            t.finish()?;
        }
        t.finish()?;
        out.push(PackRec { section, emitters });
    }
    tab.finish()?;
    Ok(out)
}

impl EmitterRec {
    fn engine(&self, section: u32, index: u32) -> Placed {
        Placed {
            section,
            index,
            name: self.name.clone(),
            description: self.description,
            state: self.state,
            switch: self.switch,
            transform: Mat4::from_cols_array(&self.transform),
        }
    }

    fn of(p: &Placed) -> EmitterRec {
        EmitterRec {
            name: p.name.clone(),
            description: p.description,
            state: p.state,
            u_0x28: 0,
            switch: p.switch,
            transform: p.transform.to_cols_array(),
        }
    }
}

impl PackRec {
    /// What [`original::parse_placed`] makes of the chunk.
    fn engine(&self) -> Vec<Placed> {
        self.emitters.iter().enumerate().map(|(i, e)| e.engine(self.section, i as u32)).collect()
    }
}

// ============================================================================================================
// The game's reader
// ============================================================================================================

/// The horizon fog sources of track file `track` (`TRACKS/<R>.BUN`; `bytes`: the file as the game read it).
pub fn horizon_sources(track: &Path, bytes: &[u8]) -> Vec<HorizonSource> {
    match ri::open(track, FOLDER, HORIZON_REST, parse_horizon_text) {
        Some(list) => sources(&list),
        None => original::parse_sources(bytes),
    }
}

/// The particle effect descriptions of track file `track` (`bytes`: the file as the game read it), in file order.
pub fn descriptions(track: &Path, bytes: &[u8]) -> Vec<Description> {
    match ri::open(track, FOLDER, EFFECTS_REST, parse_effects_text) {
        Some(list) => engine_effects(&list),
        None => original::parse_descriptions(bytes),
    }
}

/// The effect descriptions of a file no kind has in the open (`GLOBALB.BUN`, the menu scene's file).
pub fn file_descriptions(bytes: &[u8]) -> Vec<Description> {
    original::parse_descriptions(bytes)
}

/// The placed emitters of a file no kind has in the open, in file order.
pub fn file_emitters(bytes: &[u8]) -> Vec<Placed> {
    let mut out = Vec::new();
    bundle::walk(bundle::chunks(bytes, 0), &mut |c| {
        if c.id == PLACED_EMITTERS {
            out.extend(original::parse_placed(c.aligned(16)));
        }
    });
    out
}

/// Whether `id` is a pack of placed emitters in a stream section.
pub fn is_emitter_pack(id: u32) -> bool {
    id == PLACED_EMITTERS
}

/// The packs of placed emitters of a stream file as the game reads them: the open packs by the body offset
/// (`Chunk::offset`) of the chunk they replace, or nothing (the original's chunks are parsed).
#[derive(Default)]
pub struct OpenEmitters(HashMap<usize, Vec<Placed>>);

impl OpenEmitters {
    /// The open packs of `stream` (`bytes`: the file as the game read it); empty when the set holds none or the item
    /// does not match the file's packs.
    pub fn of(stream: &Path, bytes: &[u8]) -> OpenEmitters {
        let Some(packs) = ri::open(stream, FOLDER, EMITTERS_REST, parse_emitters_text) else {
            return OpenEmitters::default();
        };
        let chunks = ri::chunks_of(bytes, &[PLACED_EMITTERS]);
        if chunks.len() != packs.len() {
            log::warn!(
                "{}: the open emitters file does not match the file's packs; the original is read",
                stream.display()
            );
            return OpenEmitters::default();
        }
        OpenEmitters(chunks.iter().map(|c| c.at as usize + 8).zip(packs.iter().map(PackRec::engine)).collect())
    }

    /// The emitters of `chunk` (a `0x35020` chunk of the stream file).
    pub fn placed(&self, chunk: Chunk) -> Vec<Placed> {
        self.0.get(&chunk.offset).cloned().unwrap_or_else(|| original::parse_placed(chunk.aligned(16)))
    }
}

/// Every placed emitter of the stream file at `stream` (`bytes`: the file as the game read it), in the file's order.
pub fn placed_emitters(stream: &Path, bytes: &[u8]) -> Vec<Placed> {
    let open = OpenEmitters::of(stream, bytes);
    ob_formats::formats::bundle::chunks(bytes, 0).filter(|c| is_emitter_pack(c.id)).flat_map(|c| open.placed(c)).collect()
}

pub mod merge;
#[cfg(test)]
mod tests;
