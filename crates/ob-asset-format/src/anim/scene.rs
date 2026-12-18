//! The in-engine scenes: kind `scenes` (animation.md §3.6, §3.7). The header (`0x37030`) and the characters
//! (`0x37040`) of `NIS/Scene_<NAME>_BundleB.bun` are `scenes/<NAME>/scene.toml` (`ob.scene/1.0`); the event track
//! `NIS/Scene_<NAME>_EvtTrk.txt` is `scenes/<NAME>/events.toml` (`ob.scene-events/1.0`).
//!
//! Every byte of the two chunks is a field or derived. The event track's text stays in the base set as it is (its
//! comments and spacing have no field); the game reads the events, which give the consumers the same words.

use super::banks::{join_matrix, same_bits, split_matrix, utf8};
use super::merge::List;
use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::region_items::{self as ri, Last, Raw, chunks_of, hex32, hex32s, missing};
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::roads_text::{self as rt, BytesModel, Tab, line};
use crate::text::{self, Supported, toml_string};
use crate::{Refusal, Rule};
use ob_formats::formats::bundle;
use ob_formats::formats::hash::bin_hash;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

const SCENE: u32 = 0x8003_7020;
const HEADER: u32 = 0x0003_7030;
const CHARACTER: u32 = 0x0003_7040;
const RECORD: usize = 0x90;
pub(crate) const SCENE_REST: &str = "SCENE.TOML";
pub(crate) const EVENTS_REST: &str = "EVENTS.TOML";
const MAX_EVENTS: usize = 65535;
const MAX_ARGS: usize = 16;
const W: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// The scene of a file of `NIS/` with this end (`ShopEnter1` for `NIS/Scene_ShopEnter1_BundleB.bun`).
fn scene_of<'a>(path: &'a str, end: &str) -> Option<&'a str> {
    let (dir, file) = path.rsplit_once('/')?;
    let at = file.len().checked_sub(end.len()).filter(|&n| file.is_char_boundary(n) && n > 6)?;
    let (head, name) = (file.get(..6)?, file.get(6..at)?);
    let ok = dir.eq_ignore_ascii_case("NIS") && head.eq_ignore_ascii_case("Scene_") && file[at..].eq_ignore_ascii_case(end);
    (ok && valid_name(name)).then_some(name)
}

pub(crate) fn bundle_scene(path: &str) -> Option<&str> {
    scene_of(path, "_BundleB.bun")
}

fn track_scene(path: &str) -> Option<&str> {
    scene_of(path, "_EvtTrk.txt")
}

fn valid_name(n: &str) -> bool {
    (1..=15).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The items of a game file, as `(what the layer names it, item path)`.
pub(crate) fn items_of_file(path: &str) -> Vec<(&'static str, String)> {
    if let Some(n) = bundle_scene(path) {
        vec![(SCENE_REST, format!("scenes/{n}/scene.toml"))]
    } else if let Some(n) = track_scene(path) {
        vec![(EVENTS_REST, format!("scenes/{n}/events.toml"))]
    } else {
        Vec::new()
    }
}

// ---- the header and the characters ------------------------------------------------------------------------------

/// A scene's header as the game uses it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// The key of the scene's camera group.
    pub hash: u32,
    pub scene_type: u32,
    pub cars: u32,
    pub length: u32,
    pub marks: [u32; 2],
    pub description: String,
}

/// A character's record as the game uses it.
#[derive(Clone, Debug, PartialEq)]
pub struct Character {
    pub name: u32,
    pub flags: u32,
    /// Row vectors, translation last.
    pub matrix: [f32; 16],
    pub solids: [u32; 3],
    pub anim: u32,
    pub skeleton: u32,
    pub rate: f32,
    pub delay: f32,
    pub range: [u32; 2],
}

/// The words of a character's record without a known use, by offset.
const OPEN_WORDS: [(&str, usize, u32); 6] =
    [("u_0x00", 0, 1), ("u_0x08", 8, 0), ("u_0x5c", 0x5C, 0), ("u_0x7c", 0x7C, 0), ("u_0x88", 0x88, 0), ("u_0x8c", 0x8C, 0)];

#[derive(Clone, Debug, PartialEq)]
struct Record {
    engine: Character,
    channels: [u32; 3],
    open: [u32; 6],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    name: String,
    header: Header,
    open: [u32; 2],
    characters: Vec<Record>,
}

/// The header of chunk 0x37030's body, read as the game's loader always did: a short body gives zeros.
fn lenient_header(b: &[u8]) -> Header {
    let u = |o: usize| b.get(o..o + 4).map_or(0, |w| rt::u32_at(w, 0));
    let mut h = Header { hash: u(0), scene_type: u(0x18), length: u(0x28), ..Header::default() };
    if b.len() >= 0x34 {
        h.cars = u(0x24);
        h.marks = [u(0x2C), u(0x30)];
        h.description = b[0x34..].iter().take_while(|&&b| b != 0).map(|&b| b as char).collect();
    }
    h
}

/// A record of at least the 0x88 bytes the game reads.
fn character(r: &[u8]) -> Option<Character> {
    let u = |o: usize| rt::u32_at(r, o);
    (r.len() >= 0x88).then(|| Character {
        name: u(4),
        flags: u(0xC),
        matrix: ri::floats_at(r, 0x10),
        solids: [u(0x50), u(0x54), u(0x58)],
        anim: u(0x6C),
        skeleton: u(0x70),
        rate: f32::from_bits(u(0x74)),
        delay: f32::from_bits(u(0x78)),
        range: [u(0x80), u(0x84)],
    })
}

fn read_header(b: &[u8]) -> Option<Scene> {
    let name = ri::name_at(b.get(4..0x14)?)?;
    let header = lenient_header(b);
    let s = Scene { name, header, open: [rt::u32_at(b, 0x1C), rt::u32_at(b.get(..0x35)?, 0x20)], characters: Vec::new() };
    (encode_header(&s) == b).then_some(s)
}

fn encode_header(s: &Scene) -> Vec<u8> {
    let h = &s.header;
    let mut o = Vec::new();
    rt::put_u32(&mut o, h.hash);
    ri::put_name(&mut o, &s.name, 16);
    [0, h.scene_type, s.open[0], s.open[1], h.cars, h.length, h.marks[0], h.marks[1]].iter().for_each(|&x| rt::put_u32(&mut o, x));
    o.extend_from_slice(h.description.as_bytes());
    o.push(0);
    o.resize(o.len().next_multiple_of(4), 0);
    o
}

fn read_record(r: &[u8]) -> Option<Record> {
    (r.len() == RECORD).then(|| Record {
        engine: character(r).expect("long enough"),
        channels: [rt::u32_at(r, 0x60), rt::u32_at(r, 0x64), rt::u32_at(r, 0x68)],
        open: OPEN_WORDS.map(|w| rt::u32_at(r, w.1)),
    })
}

fn encode_record(r: &Record) -> Vec<u8> {
    let (e, u) = (&r.engine, &r.open);
    let mut o = Vec::with_capacity(RECORD);
    [u[0], e.name, u[1], e.flags].iter().for_each(|&x| rt::put_u32(&mut o, x));
    ri::put_floats(&mut o, &e.matrix);
    e.solids.iter().chain([&u[2]]).chain(&r.channels).chain([&e.anim, &e.skeleton]).for_each(|&x| rt::put_u32(&mut o, x));
    ri::put_floats(&mut o, &[e.rate, e.delay]);
    [u[3], e.range[0], e.range[1], u[4], u[5]].iter().for_each(|&x| rt::put_u32(&mut o, x));
    o
}

fn reference(scope: &str, h: u32) -> String {
    format!("\"{scope}:{}\"", crate::names::format_hash32(h))
}

impl Scene {
    fn write(&self) -> String {
        let h = &self.header;
        let mut o = format!("schema = \"ob.scene/1.0\"\nname = \"{}\"\n", self.name);
        if h.hash != bin_hash(&self.name) {
            line(&mut o, format_args!("hash = {}", hex32(h.hash)));
        }
        line(&mut o, format_args!("type = {}", h.scene_type));
        for (k, v) in ["u_0x1c", "u_0x20"].iter().zip(self.open) {
            if v != 1 {
                line(&mut o, format_args!("{k} = {v}"));
            }
        }
        line(&mut o, format_args!("cars = {}\nlength_frames = {}\nmarks_frames = {:?}", h.cars, h.length, h.marks));
        if !h.description.is_empty() {
            line(&mut o, format_args!("description = {}", toml_string(&h.description)));
        }
        for c in &self.characters {
            let e = &c.engine;
            line(&mut o, format_args!("\n[[character]]\nname = {}\nflags = 0x{:X}", hex32(e.name), e.flags));
            let (axes, translation, w) = split_matrix(&e.matrix);
            line(&mut o, format_args!("axes = {}\ntranslation = {}", rt::vec(&axes), rt::vec(&translation)));
            if !same_bits(&w, &W) {
                line(&mut o, format_args!("u_w = {}", rt::vec(&w)));
            }
            let solids = e.solids.map(|s| if s == 0 { hex32(0) } else { reference("solid", s) });
            line(&mut o, format_args!("solids = [{}]", solids.join(", ")));
            if c.channels != [0; 3] {
                line(&mut o, format_args!("channels = {}", hex32s(&c.channels)));
            }
            line(&mut o, format_args!("anim = {}", reference("anim", e.anim)));
            line(&mut o, format_args!("skeleton = {}", reference("skeleton", e.skeleton)));
            if e.rate.to_bits() != 1f32.to_bits() {
                line(&mut o, format_args!("rate = {}", rt::f(e.rate)));
            }
            if e.delay.to_bits() != 0 {
                line(&mut o, format_args!("delay_s = {}", rt::f(e.delay)));
            }
            if e.range != [0; 2] {
                line(&mut o, format_args!("loop_range_frames = {:?}", e.range));
            }
            for (w, v) in OPEN_WORDS.iter().zip(c.open) {
                if v != w.2 {
                    line(&mut o, format_args!("{} = {v}", w.0));
                }
            }
        }
        o
    }

    pub fn header(&self) -> Header {
        self.header.clone()
    }

    pub fn characters(&self) -> Vec<Character> {
        self.characters.iter().map(|c| c.engine.clone()).collect()
    }
}

/// `scope:<name or hash>` as the hash.
fn reference_field<'a>(t: &mut Tab<'a>, key: &'a str, scope: &str) -> Result<u32, Refusal> {
    let s = t.str(key)?.ok_or_else(|| missing("character", key))?;
    reference_value(s, scope).map_err(|r| r.in_field(key))
}

fn reference_value(s: &str, scope: &str) -> Result<u32, Refusal> {
    match s.strip_prefix(scope).and_then(|r| r.strip_prefix(':')) {
        Some(r) => rt::nameref(r),
        None => Err(Refusal::new(Rule::Conv6, format!("`{scope}:<name or hash>` was expected"))),
    }
}

/// Reads a whole scene file (`ob.scene/1.0`).
pub fn parse(doc: &toml::Table) -> Result<Scene, Refusal> {
    text::check_schema(doc, &[Supported { kind: "scene", major: 1, minor: 0 }])?;
    let mut t = Tab::new(doc, "scene");
    t.str("schema")?;
    let bad = |why: &str| Refusal::new(Rule::Ani6, why.to_string());
    let name = t.str("name")?.ok_or_else(|| missing("scene", "name"))?.to_string();
    if !valid_name(&name) {
        return Err(bad("a name is 1 to 15 letters, digits and _").in_field("name"));
    }
    let hash = t.name("hash")?.unwrap_or_else(|| bin_hash(&name));
    let description = t.str("description")?.unwrap_or_default().to_string();
    if description.len() > 200 || !description.bytes().all(|b| (0x20..0x7F).contains(&b)) {
        return Err(bad("at most 200 printable ASCII characters").in_field("description"));
    }
    let header = Header {
        hash,
        scene_type: ri::u32_field(&mut t, "type", None)?,
        cars: ri::u32_field(&mut t, "cars", None)?,
        length: ri::u32_field(&mut t, "length_frames", None)?,
        marks: t.ints("marks_frames", 0, u32::MAX.into(), None)?.map(|v| v as u32),
        description,
    };
    let open = [ri::u32_field(&mut t, "u_0x1c", Some(1))?, ri::u32_field(&mut t, "u_0x20", Some(1))?];
    let mut characters = Vec::new();
    for c in t.tables("character", 256)? {
        let mut c = Tab::new(c, "character");
        let solids = c.array("solids", 3)?.filter(|a| a.len() == 3).ok_or_else(|| missing("character", "solids"))?;
        let solid = |v: &toml::Value| match v.as_str() {
            Some("0x00000000") => Ok(0),
            s => reference_value(s.unwrap_or_default(), "solid").map_err(|r| r.in_field("solids")),
        };
        let solids = [solid(&solids[0])?, solid(&solids[1])?, solid(&solids[2])?];
        let mut open = [0; 6];
        for (o, w) in open.iter_mut().zip(OPEN_WORDS) {
            *o = ri::u32_field(&mut c, w.0, Some(w.2))?;
        }
        let channels = if c.has("channels") { ri::hashes_field(&mut c, "character", "channels")? } else { [0; 3] };
        characters.push(Record {
            engine: Character {
                name: ri::hash_field(&mut c, "character", "name")?,
                flags: ri::u32_field(&mut c, "flags", None)?,
                matrix: join_matrix(
                    &c.floats("axes", None)?,
                    &c.floats("translation", None)?,
                    &c.floats("u_w", Some(W))?,
                ),
                solids,
                anim: reference_field(&mut c, "anim", "anim")?,
                skeleton: reference_field(&mut c, "skeleton", "skeleton")?,
                rate: c.f32("rate", Some(1.0))?,
                delay: c.f32("delay_s", Some(0.0))?,
                range: c.ints("loop_range_frames", 0, u32::MAX.into(), Some([0; 2]))?.map(|v| v as u32),
            },
            channels,
            open,
        });
        c.finish()?;
    }
    t.finish()?;
    Ok(Scene { name, header, open, characters })
}

fn parse_src(src: &str) -> Result<Scene, Refusal> {
    parse(&text::parse_toml(src)?)
}

/// The scene container's children in a bundle: (id, file offset, body).
fn scene_chunks(file: &[u8]) -> Vec<Raw<'_>> {
    let mut v = Vec::new();
    for c in chunks_of(file, &[SCENE]) {
        let at = c.at + 8;
        v.extend(chunks_of(c.body, &[HEADER, CHARACTER]).into_iter().map(|k| Raw { id: k.id, at: at + k.at, body: k.body }));
    }
    v
}

/// The scene file of a bundle, when every byte of its header and records comes back from it.
fn plan_scene(name: &str, file: &[u8]) -> Option<String> {
    let chunks = scene_chunks(file);
    let [h] = &chunks.iter().filter(|c| c.id == HEADER).collect::<Vec<_>>()[..] else { return None };
    let mut s = read_header(h.body)?;
    for c in chunks.iter().filter(|c| c.id == CHARACTER) {
        s.characters.push(read_record(c.aligned()?)?);
    }
    if !s.name.eq_ignore_ascii_case(name) || s.characters.len() > 256 {
        return None;
    }
    let text = s.write();
    let back = parse_src(&text).ok()?;
    let same = encode_header(&back) == h.body
        && chunks.iter().filter(|c| c.id == CHARACTER).zip(&back.characters).all(|(c, r)| c.aligned() == Some(&encode_record(r)[..]));
    same.then_some(text)
}

// ---- the events -------------------------------------------------------------------------------------------------

/// One word of an event as the file holds it.
#[derive(Clone, Debug, PartialEq)]
enum Token {
    Int(i64),
    Float(f32),
    Word(String),
}

impl Token {
    /// The token rule (animation.md §3.7).
    fn of(w: &str) -> Token {
        let digits = w.strip_prefix('-').unwrap_or(w);
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) && let Ok(i) = w.parse() {
            return Token::Int(i);
        }
        let number = digits.strip_suffix('f').unwrap_or(digits);
        let dots = number.bytes().filter(|&b| b == b'.').count();
        let form = number.bytes().any(|b| b.is_ascii_digit()) && dots <= 1 && number.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        match w.strip_suffix('f').unwrap_or(w).parse::<f32>() {
            Ok(v) if form && v.is_finite() => Token::Float(v),
            _ => Token::Word(w.to_string()),
        }
    }

    fn read(v: &toml::Value) -> Result<Token, Refusal> {
        let bad = |why: &str| Refusal::new(Rule::Ani7, why.to_string());
        match v {
            toml::Value::Integer(i) => Ok(Token::Int(*i)),
            toml::Value::Float(_) => {
                let v = crate::float::read_f32(v, crate::roads_text::ANY)?;
                if v.is_finite() { Ok(Token::Float(v)) } else { Err(bad("a number that is not finite")) }
            }
            toml::Value::String(s) if !valid_word(s) => Err(bad("a word is 1 to 200 characters without spaces")),
            toml::Value::String(s) => match Token::of(s) {
                Token::Word(s) => Ok(Token::Word(s)),
                _ => Err(bad("a number is written as a number")),
            },
            _ => Err(bad("a number or a word was expected")),
        }
    }

    fn toml(&self) -> String {
        match self {
            Token::Int(i) => i.to_string(),
            Token::Float(f) => rt::f(*f),
            Token::Word(w) => toml_string(w),
        }
    }

    /// The word the consumers read. A number with a point stays one, so it is never taken for a car's number.
    fn word(&self) -> String {
        match self {
            Token::Int(i) => i.to_string(),
            Token::Float(f) => format!("{f:?}"),
            Token::Word(w) => w.clone(),
        }
    }
}

fn valid_word(s: &str) -> bool {
    !s.is_empty() && s.len() <= 200 && !s.contains("//") && !s.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    frame: Token,
    kind: String,
    args: Vec<Token>,
}

/// The events of a track's text; None when a line does not fit the file's form.
fn read_track(text: &str) -> Option<Vec<Event>> {
    let mut out = Vec::new();
    for l in text.lines() {
        let w: Vec<&str> = l.split("//").next().unwrap_or_default().split_whitespace().collect();
        if w.first() != Some(&"EVENT:") {
            continue;
        }
        if w.len() < 3 || w.len() > 3 + MAX_ARGS || !w.iter().all(|w| valid_word(w)) {
            return None;
        }
        out.push(Event { frame: Token::of(w[1]), kind: w[2].into(), args: w[3..].iter().map(|w| Token::of(w)).collect() });
    }
    (out.len() <= MAX_EVENTS).then_some(out)
}

fn write_events(events: &[Event]) -> String {
    let mut o = String::from("schema = \"ob.scene-events/1.0\"\n");
    if events.is_empty() {
        o.push_str("event = []\n");
    }
    for e in events {
        line(&mut o, format_args!("\n[[event]]\nframe = {}\nkind = {}", e.frame.toml(), toml_string(&e.kind)));
        if !e.args.is_empty() {
            let args: Vec<String> = e.args.iter().map(Token::toml).collect();
            line(&mut o, format_args!("args = [{}]", args.join(", ")));
        }
    }
    o
}

/// Reads a whole event file (`ob.scene-events/1.0`).
pub fn parse_events(doc: &toml::Table) -> Result<Vec<Event>, Refusal> {
    text::check_schema(doc, &[Supported { kind: "scene-events", major: 1, minor: 0 }])?;
    let mut t = Tab::new(doc, "events file");
    t.str("schema")?;
    if !t.has("event") {
        return Err(missing("events file", "event"));
    }
    let mut out = Vec::new();
    for e in t.tables("event", MAX_EVENTS)? {
        let frame = Token::read(e.get("frame").ok_or_else(|| missing("event", "frame"))?).map_err(|r| r.in_field("frame"))?;
        let args = match e.get("args") {
            None => Vec::new(),
            Some(toml::Value::Array(a)) if a.len() <= MAX_ARGS => {
                a.iter().map(Token::read).collect::<Result<_, _>>().map_err(|r: Refusal| r.in_field("args"))?
            }
            Some(_) => return Err(Refusal::new(Rule::Ani7, "at most 16 arguments").in_field("args")),
        };
        let kind = e.get("kind").and_then(|k| k.as_str()).filter(|k| valid_word(k));
        let kind = kind.ok_or_else(|| Refusal::new(Rule::Ani7, "a word was expected").in_field("kind"))?;
        if let Some(k) = e.keys().find(|k| !["frame", "kind", "args", "extras", "ext"].contains(&k.as_str())) {
            return Err(Refusal::new(Rule::Conv4, "event: unknown key").in_field(k));
        }
        out.push(Event { frame, kind: kind.to_string(), args });
    }
    t.finish()?;
    Ok(out)
}

/// The events as the track's lines, which the game's consumers read.
pub fn track_text(events: &[Event]) -> String {
    let mut o = String::new();
    for e in events {
        o.push_str("EVENT: ");
        o.push_str(&e.frame.word());
        o.push(' ');
        o.push_str(&e.kind);
        for a in &e.args {
            o.push(' ');
            o.push_str(&a.word());
        }
        o.push('\n');
    }
    o
}

// ---- the kind ---------------------------------------------------------------------------------------------------

pub struct Scenes;

pub static SCENES: Scenes = Scenes;

#[derive(Default)]
struct Sess {
    /// The scene files by game file, and whether the item is written.
    scenes: HashMap<String, (String, Vec<u64>, bool)>,
    events: Vec<Item>,
}

/// The events file of a track's bytes.
fn plan_events(b: &[u8]) -> Option<String> {
    // The game reads no text from a track that is not UTF-8.
    let events = read_track(std::str::from_utf8(b).ok()?)?;
    let text = write_events(&events);
    (parse_events(&text::parse_toml(&text).ok()?).ok()? == events).then_some(text)
}

impl Session for Sess {
    fn wants(&self, file: &InputFile) -> bool {
        self.scenes.contains_key(file.path)
    }

    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        let name = bundle_scene(file.path)?;
        let (text, at, written) = self.scenes.get_mut(file.path)?;
        let k = at.iter().position(|&a| a == c.offset)?;
        let item = format!("scenes/{name}/scene.toml");
        let items = match std::mem::replace(written, true) {
            false => vec![Item { path: item.clone(), bytes: text.clone().into_bytes(), stored: true }],
            true => Vec::new(),
        };
        // The header is the node without a number, then the records.
        let mut named = vec![item];
        if c.id == CHARACTER {
            named.push(format!("#{}", k - 1));
        }
        Some(Taken { claim: Claim::Decode { count: 1, items: named, proof: Proof::Bytes, patches: vec![] }, items })
    }

    fn finish(&mut self) -> Vec<Item> {
        std::mem::take(&mut self.events)
    }
}

impl Kind for Scenes {
    fn name(&self) -> &'static str {
        "scenes"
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
        Scope::new(&["scenes"]).files(&["NIS/*"]).chunks(Chunks::Ids(&[HEADER, CHARACTER]))
    }

    fn session<'a>(&'a self, input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        let mut s = Sess::default();
        for f in &input.files {
            if let Some(t) = bundle_scene(f.path).and_then(|n| plan_scene(n, &f.bytes)) {
                // The header first, whatever its place in the file.
                let mut at: Vec<(bool, u64)> = scene_chunks(&f.bytes).iter().map(|c| (c.id != HEADER, c.at)).collect();
                at.sort_unstable();
                s.scenes.insert(f.path.to_string(), (t, at.into_iter().map(|a| a.1).collect(), false));
            }
            if let Some((n, t)) = track_scene(f.path).and_then(|n| Some((n, plan_events(&f.bytes)?))) {
                s.events.push(Item { path: format!("scenes/{n}/events.toml"), bytes: t.into_bytes(), stored: true });
            }
        }
        Ok(Box::new(s))
    }

    fn encode(&self, _unit: &str, items: &dyn ItemSet, _original: &str, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        static LAST: Last<Scene> = Last::new();
        let path = node.items.first().ok_or("a decoded node without items")?;
        let b = items.get(path).ok_or_else(|| format!("no item {path}"))?;
        let s = LAST.read(utf8(path, &b)?, parse_src).map_err(|r| format!("{path}: {r}"))?;
        match node.items.get(1) {
            None => ri::put_chunk(HEADER, &encode_header(&s), out),
            Some(k) => {
                let k = k.strip_prefix('#').and_then(|k| k.parse::<usize>().ok());
                let r = k.and_then(|k| s.characters.get(k)).ok_or_else(|| format!("{path}: no such character"))?;
                ri::put_aligned(CHARACTER, node.offset, &encode_record(r), out);
            }
        }
        Ok(())
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in &input.files {
            if let Some(n) = bundle_scene(f.path).filter(|n| plan_scene(n, &f.bytes).is_some()) {
                m.insert(format!("scenes/{n}/scene.toml"), format!("{:?}", original_scene(&f.bytes)).into_bytes());
            }
            if let Some(n) = track_scene(f.path).filter(|_| plan_events(&f.bytes).is_some()) {
                let events = read_track(&String::from_utf8_lossy(&f.bytes)).unwrap_or_default();
                m.insert(format!("scenes/{n}/events.toml"), track_text(&events).into_bytes());
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for p in items.paths().into_iter().filter(|p| p.starts_with("scenes/")) {
            let (scene, events) = (p.ends_with("/scene.toml"), p.ends_with("/events.toml"));
            if !scene && !events {
                continue;
            }
            let b = items.get(&p).ok_or("item vanished")?;
            let no = |r: Refusal| format!("{p}: {r}");
            let doc = text::parse_toml(utf8(&p, &b)?).map_err(no)?;
            let model = if scene {
                let s = parse(&doc).map_err(no)?;
                format!("{:?}", (Some(s.header()), s.characters()))
            } else {
                track_text(&parse_events(&doc).map_err(no)?)
            };
            m.insert(p.clone(), model.into_bytes());
        }
        Ok(Box::new(BytesModel(m)))
    }
}

// ---- the game's readers -----------------------------------------------------------------------------------------

/// The header (the last one, as the game's loader takes it) and the characters of a bundle's bytes.
pub fn original_scene(file: &[u8]) -> (Option<Header>, Vec<Character>) {
    let (mut header, mut characters) = (None, Vec::new());
    for s in bundle::chunks(file, 0).filter(|c| c.id == SCENE) {
        // 0x437790 takes a container's first header.
        if let Some(h) = bundle::chunks(s.body, s.offset).find(|h| h.id == HEADER) {
            header = Some(lenient_header(h.body));
        }
        characters.extend(s.children().filter(|k| k.id == CHARACTER).filter_map(|c| character(c.aligned(16))));
    }
    (header, characters)
}

/// The scene file of the bundle at `path` from the mounted base set.
pub fn open_scene(path: &Path) -> Option<Scene> {
    ri::open(path, super::SCENE_FOLDER, SCENE_REST, parse_src)
}

/// The event track at `path` as its lines: from the open events, else the file's text (empty without one).
pub fn events(path: &Path) -> String {
    let open = |s: &str| parse_events(&text::parse_toml(s)?);
    match ri::open(path, super::SCENE_FOLDER, EVENTS_REST, open) {
        Some(e) => track_text(&e),
        None => original_track(path).unwrap_or_default(),
    }
}

fn original_track(path: &Path) -> Option<String> {
    ob_core::game_fs::read_file(path).ok().and_then(|b| String::from_utf8(b.to_vec()).ok())
}

pub const SCENE_LISTS: &[List] = &[List { key: "character", add: false, disable: false, nested: false }];
pub const EVENT_LISTS: &[List] = &[List { key: "event", add: true, disable: true, nested: false }];

/// The scene file of the bundle at `path`: the open item, else the original's in the same form.
pub fn scene_text(path: &Path, game_path: &str) -> Option<String> {
    item_text(path, SCENE_REST).or_else(|| plan_scene(bundle_scene(game_path)?, &ob_core::game_fs::read_file(path).ok()?))
}

/// The events file of the track at `path`: the open item, else the original's in the same form.
pub fn events_text(path: &Path) -> Option<String> {
    item_text(path, EVENTS_REST).or_else(|| plan_events(&ob_core::game_fs::read_file(path).ok()?))
}

pub(super) fn item_text(path: &Path, rest: &str) -> Option<String> {
    let items = ob_core::game_fs::items_of(path, super::SCENE_FOLDER);
    let (_, m) = items.iter().find(|i| i.0 == rest)?;
    std::str::from_utf8(m).ok().map(str::to_string)
}
