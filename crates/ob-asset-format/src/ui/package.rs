//! A menu package (`ob.fe-package`, docs/modding/asset-format/ui.md §3.1): the original's FEng file as a model that
//! holds every byte of it, its text, and the encoder back. The same reader of the text's tables also puts a mod
//! pack's changes on a loaded package ([`super::merge`]).

use super::tree::{self, Doc, Num, Rd, missing, to_f32};
use crate::float::write_f32;
use crate::names::format_hash32;
use crate::text::toml_string;
use crate::{Refusal, Rule};
use ob_formats::formats::feng_data::{Attributes, Event, Kind, MessageNode, Object, Package, Resource, ResourceKind, Script, Track};
use ob_formats::formats::hash::fe_hash;
use ob_formats::formats::feng::{self, tags2, tags4};
use std::fmt::Write as _;

pub const SCHEMA: &str = "ob.fe-package/1.0";
/// The schema of a mod's changes.
pub const MERGE_SCHEMA: &str = "ob.fe-package/1.1";
/// The highest minor version read: 1.1 adds a pack's changes of single elements.
pub const MINOR: u32 = 1;

/// The bit of an object's flags that makes it a button of the package.
const BUTTON: u32 = 0x1000_0000;
pub(super) const MAX_OBJECTS: usize = 65_535;
const MAX_RESOURCES: usize = 4096;
const MAX_SCRIPTS: usize = 1024;
const MAX_TRACKS: usize = 1024;
const MAX_LIST: usize = 4096;
/// Track lengths are 24 bits.
const MAX_LENGTH: i64 = 0xFF_FFFF;

/// What an object's record holds beside what the engine reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Extra {
    pub sb: u32,
    /// Whether the record has an `If` and a `MsgR` tag.
    pub image_flags: bool,
    pub responses: bool,
}

/// A whole package: what the engine loads, and the rest of the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Pkg {
    pub package: Package,
    pub(super) extra: Vec<Extra>,
    u_0x0c: u32,
    targ: Vec<u32>,
    package_responses: Option<Vec<MessageNode>>,
}

/// The name a package's file goes by: its stored name without `.fng` (UI.1).
pub fn stem(name: &str) -> Option<&str> {
    name.strip_suffix(".fng").filter(|s| is_stem(s))
}

pub fn is_stem(s: &str) -> bool {
    (1..=59).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn word(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
}

// ---- the original's bytes ---------------------------------------------------------------------------------------

impl Pkg {
    /// The package in `b` (an unpacked FEng file); None when the model does not hold every byte of it (UI.14).
    pub fn from_bytes(b: &[u8]) -> Option<Pkg> {
        let package = feng::parse(b).ok()?;
        let mut p = Pkg { package, extra: Vec::new(), u_0x0c: 0, targ: Vec::new(), package_responses: None };
        let (_, body) = tags4(b).next()?;
        for (tag, part) in tags4(body) {
            match &tag {
                b"PkHd" => p.u_0x0c = word(part, 12),
                b"Targ" => p.targ = (0..part.len() / 4).map(|i| word(part, i * 4)).collect(),
                b"PkgR" => p.package_responses = Some(feng::parse_responses(part)),
                [b'O', b'b', b'j', _] => {
                    for (_, o) in tags4(part).filter(|(t, _)| &t[..3] == b"FOb") {
                        let mut e = Extra::default();
                        for (t, v) in tags4(o) {
                            match &t {
                                b"ObjD" => {
                                    for (t, v) in tags2(v) {
                                        match &t {
                                            b"Sb" => e.sb = word(v, 0),
                                            b"If" => e.image_flags = true,
                                            _ => {}
                                        }
                                    }
                                }
                                b"MsgR" => e.responses = true,
                                _ => {}
                            }
                        }
                        p.extra.push(e);
                    }
                }
                _ => {}
            }
        }
        (p.check().is_ok() && p.encode().ok()? == b).then_some(p)
    }

    /// The FEng file, in the tag order of every package of the game.
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let p = &self.package;
        let mut out = Vec::new();
        tag4(&mut out, b"FEn\xE7", |o| {
            tag4(o, b"PkHd", |o| {
                let (name, path) = (latin(&p.name)?, latin(&p.path)?);
                for w in [0x0002_0000, 0, p.resources.len() as u32, self.u_0x0c, name.len() as u32 + 1, path.len() as u32 + 1] {
                    u32(o, w);
                }
                let at = o.len();
                for s in [name, path] {
                    o.extend_from_slice(&s);
                    o.push(0);
                }
                pad(o, at);
                Ok(())
            })?;
            tag4(o, b"TypS", |o| {
                let mut seen: Vec<u32> = Vec::new();
                for ob in &p.objects {
                    if !seen.contains(&ob.kind.code()) {
                        seen.push(ob.kind.code());
                        u32(o, ob.kind.code());
                        u32(o, ob.attributes.len as u32 * 4);
                    }
                }
                Ok(())
            })?;
            tag4(o, b"Res\xCC", |o| {
                let mut at = Vec::with_capacity(p.resources.len());
                tag4(o, b"RsNm", |o| {
                    let from = o.len();
                    for r in &p.resources {
                        at.push((o.len() - from) as u32);
                        o.extend_from_slice(&latin(&r.name)?);
                        o.push(0);
                    }
                    pad(o, from);
                    Ok(())
                })?;
                tag4(o, b"RsRq", |o| {
                    u32(o, p.resources.len() as u32);
                    for (r, at) in p.resources.iter().zip(&at) {
                        for w in [r.hash, *at, resource_code(r.kind), 0, 0, 0] {
                            u32(o, w);
                        }
                    }
                    Ok(())
                })
            })?;
            tag4(o, b"Obj\xCC", |o| {
                tag4(o, b"Butn", |o| {
                    u32(o, buttons(&p.objects));
                    Ok(())
                })?;
                for (ob, e) in p.objects.iter().zip(&self.extra) {
                    tag4(o, b"FOb\xEA", |o| object(o, ob, e))?;
                }
                Ok(())
            })?;
            if let Some(r) = &self.package_responses {
                tag4(o, b"PkgR", |o| responses(o, r))?;
            }
            tag4(o, b"Targ", |o| {
                self.targ.iter().for_each(|w| u32(o, *w));
                Ok(())
            })
        })?;
        Ok(out)
    }

    /// The checks of a package's own consistency (UI.2 to UI.8).
    pub(super) fn check(&self) -> Result<(), Refusal> {
        let p = &self.package;
        if stem(&p.name).is_none() {
            return Err(Refusal::new(Rule::Ui1, format!("{:?} is not a package name", p.name)).in_field("name"));
        }
        check_objects(p)?;
        let mut sizes: Vec<(u32, usize)> = Vec::new();
        for (i, o) in p.objects.iter().enumerate() {
            match sizes.iter().find(|s| s.0 == o.kind.code()) {
                Some(s) if s.1 != o.attributes.len => {
                    return Err(at_object(i, Refusal::new(Rule::Ui5, "another state size than the kind's first object").in_field("state")));
                }
                Some(_) => {}
                None => sizes.push((o.kind.code(), o.attributes.len)),
            }
        }
        Ok(())
    }
}

fn at_object(i: usize, r: Refusal) -> Refusal {
    r.in_field(&format!("object[{i}]"))
}

/// The rules between the objects of a package and its resources.
pub(super) fn check_objects(p: &Package) -> Result<(), Refusal> {
    let mut groups: ob_core::fxhash::FxHashMap<u32, bool> = Default::default();
    for (i, o) in p.objects.iter().enumerate() {
        check_object(o, p.resources.len(), |id| groups.get(&id).copied()).map_err(|r| at_object(i, r))?;
        if groups.insert(o.guid, o.kind == Kind::Group).is_some() {
            return Err(at_object(i, Refusal::new(Rule::Ui2, format!("a second object with id {}", o.guid)).in_field("id")));
        }
    }
    Ok(())
}

/// One object's rules; `earlier(id)`: whether the earlier object `id` is a group, None when there is none.
pub(super) fn check_object(o: &Object, resources: usize, earlier: impl Fn(u32) -> Option<bool>) -> Result<(), Refusal> {
    if let Some(up) = o.parent
        && earlier(up) != Some(true)
    {
        return Err(Refusal::new(Rule::Ui3, format!("{up} is no earlier group of the package")).in_field("parent"));
    }
    if o.resource as usize >= resources {
        return Err(Refusal::new(Rule::Ui4, format!("{} of {resources} resources", o.resource)).in_field("resource"));
    }
    for (n, s) in o.scripts.iter().enumerate() {
        let at = |r: Refusal| r.in_field(&format!("script[{n}]"));
        if o.scripts[..n].iter().any(|t| t.name == s.name) {
            return Err(at(Refusal::new(Rule::Ui2, "a second script of this name").in_field("name_hash")));
        }
        if let Some(c) = s.chain
            && !o.scripts.iter().any(|t| t.name == c)
        {
            return Err(at(Refusal::new(Rule::Ui8, format!("{} is no script of the object", format_hash32(c))).in_field("chain")));
        }
        for (k, t) in s.tracks.iter().enumerate() {
            if t.offset + t.base.len() > o.attributes.len {
                let r = Refusal::new(Rule::Ui7, format!("drives words past the state's {}", o.attributes.len));
                return Err(at(r.in_field("target_word").in_field(&format!("track[{k}]"))));
            }
        }
    }
    Ok(())
}

/// `Butn`: how many objects are buttons.
pub(super) fn buttons(objects: &[Object]) -> u32 {
    objects.iter().filter(|o| o.flags & BUTTON != 0).count() as u32
}

fn u32(o: &mut Vec<u8>, w: u32) {
    o.extend_from_slice(&w.to_le_bytes());
}

fn pad(o: &mut Vec<u8>, from: usize) {
    while !(o.len() - from).is_multiple_of(4) {
        o.push(0);
    }
}

fn latin(s: &str) -> Result<Vec<u8>, String> {
    s.chars().map(|c| u8::try_from(c as u32).ok().filter(|b| *b != 0).ok_or(format!("{s:?} is not Latin-1 text"))).collect()
}

fn tag4(o: &mut Vec<u8>, tag: &[u8; 4], f: impl FnOnce(&mut Vec<u8>) -> Result<(), String>) -> Result<(), String> {
    o.extend_from_slice(tag);
    let at = o.len();
    u32(o, 0);
    f(o)?;
    let n = (o.len() - at - 4) as u32;
    o[at..at + 4].copy_from_slice(&n.to_le_bytes());
    Ok(())
}

fn tag2(o: &mut Vec<u8>, tag: &[u8; 2], words: &[u32]) -> Result<(), String> {
    o.extend_from_slice(tag);
    let n = u16::try_from(words.len() * 4).map_err(|_| format!("UI.9 {} bytes in one tag", words.len() * 4))?;
    o.extend_from_slice(&n.to_le_bytes());
    words.iter().for_each(|w| u32(o, *w));
    Ok(())
}

fn responses(o: &mut Vec<u8>, nodes: &[MessageNode]) -> Result<(), String> {
    for n in nodes {
        tag2(o, b"Mi", &[n.message])?;
        tag2(o, b"MC", &[n.entries.len() as u32])?;
        for e in &n.entries {
            tag2(o, b"Ri", &e[..1])?;
            tag2(o, b"Ru", &e[1..2])?;
            tag2(o, b"Rt", &e[2..])?;
        }
    }
    Ok(())
}

fn object(o: &mut Vec<u8>, ob: &Object, e: &Extra) -> Result<(), String> {
    tag4(o, b"ObjD", |o| {
        tag2(o, b"Ot", &[ob.kind.code()])?;
        tag2(o, b"Oh", &[ob.hash])?;
        tag2(o, b"OP", &[ob.guid, ob.hash, ob.flags, ob.resource])?;
        if let Some(p) = ob.parent {
            tag2(o, b"PA", &[p])?;
        }
        if e.image_flags {
            tag2(o, b"If", &[ob.image_flags])?;
        }
        if ob.kind == Kind::String {
            tag2(o, b"Sb", &[e.sb])?;
            let mut t: Vec<u8> = ob.text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            pad(&mut t, 0);
            let words: Vec<u32> = (0..t.len() / 4).map(|i| word(&t, i * 4)).collect();
            tag2(o, b"St", &words)?;
            tag2(o, b"Sj", &[ob.justify])?;
            tag2(o, b"Sl", &[ob.leading as u32])?;
            tag2(o, b"Sw", &[ob.max_width])?;
            tag2(o, b"SH", &[ob.label.unwrap_or(0)])?;
        }
        tag2(o, b"SA", &ob.attributes.words[..ob.attributes.len])
    })?;
    for s in &ob.scripts {
        tag4(o, b"Scrp", |o| {
            tag2(o, b"Sh", &[s.name, s.length, s.flags, s.tracks.len() as u32])?;
            if let Some(c) = s.chain {
                tag2(o, b"Sc", &[c])?;
            }
            for t in &s.tracks {
                tag2(o, b"FI", &[u32::from_le_bytes([t.param, t.size, t.interpolation, t.flags]), t.length])?;
                tag2(o, b"To", &[t.offset as u32])?;
                let mut kd = vec![u32::MAX];
                kd.extend_from_slice(&t.base);
                for (at, d) in &t.keys {
                    kd.push(*at);
                    kd.extend_from_slice(d);
                }
                tag2(o, b"Kd", &kd)?;
            }
            if !s.events.is_empty() {
                let ev: Vec<u32> = s.events.iter().flat_map(|e| [e.message, e.target, e.time]).collect();
                tag2(o, b"EV", &ev)?;
            }
            Ok(())
        })?;
    }
    if e.responses {
        tag4(o, b"MsgR", |o| responses(o, &ob.messages))?;
    }
    Ok(())
}

// ---- names ------------------------------------------------------------------------------------------------------

const KINDS: [&str; 12] = [
    "image", "string", "model", "list", "group", "code_list", "movie", "effect", "colored_image", "anim_image",
    "simple_image", "multi_image",
];

const RESOURCE_KINDS: [(&str, u32); 4] = [("untextured", 0), ("texture", 1), ("font", 2), ("movie", 4)];

pub(super) fn resource_code(k: ResourceKind) -> u32 {
    match k {
        ResourceKind::Untextured => 0,
        ResourceKind::Texture => 1,
        ResourceKind::Font => 2,
        ResourceKind::Other(k) => k,
    }
}

fn resource_kind(code: u32) -> ResourceKind {
    match code {
        0 => ResourceKind::Untextured,
        1 => ResourceKind::Texture,
        2 => ResourceKind::Font,
        k => ResourceKind::Other(k),
    }
}

/// The name behind a hash of an object, a script or a label, when it is one the game's own code uses
/// (`ui/names.txt`).
fn known(hash: u32) -> Option<&'static str> {
    static NAMES: std::sync::OnceLock<std::collections::HashMap<u32, &'static str>> = std::sync::OnceLock::new();
    NAMES
        .get_or_init(|| {
            include_str!("names.txt")
                .lines()
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(|l| (fe_hash(l), l))
                .collect()
        })
        .get(&hash)
        .copied()
}

// ---- the text ---------------------------------------------------------------------------------------------------

impl Pkg {
    /// The package's text.
    pub fn write(&self) -> String {
        let p = &self.package;
        let mut o = String::with_capacity(p.objects.len() * 900 + 1024);
        let _ = writeln!(o, "schema = \"{SCHEMA}\"\nname = {}", toml_string(&p.name));
        if !p.path.is_empty() {
            let _ = writeln!(o, "path = {}", toml_string(&p.path));
        }
        if self.u_0x0c != 0 {
            let _ = writeln!(o, "u_0x0c = 0x{:08X}", self.u_0x0c);
        }
        let _ = writeln!(o, "targ = [{}]", self.targ.iter().map(|w| format!("0x{w:08X}")).collect::<Vec<_>>().join(", "));
        if let Some(r) = &self.package_responses {
            write_responses(&mut o, "package_responses", r);
        }
        for r in &p.resources {
            let code = resource_code(r.kind);
            let kind = RESOURCE_KINDS.iter().find(|k| k.1 == code).map_or("untextured", |k| k.0);
            let _ = write!(
                o,
                "\n[[resource]]\nname = {}\nkind = \"{kind}\"\nhash = \"{}\"\n",
                toml_string(&r.name),
                format_hash32(r.hash)
            );
        }
        for (ob, e) in p.objects.iter().zip(&self.extra) {
            write_object(&mut o, ob, e);
        }
        o
    }

    /// The text of a mod's file that names the object `id` alone, with the fields it has.
    pub(super) fn write_one(&self, id: u32) -> Option<String> {
        let at = self.package.objects.iter().position(|o| o.guid == id)?;
        let mut o = format!("schema = \"{MERGE_SCHEMA}\"\nname = {}\n", toml_string(&self.package.name));
        write_object(&mut o, &self.package.objects[at], &self.extra[at]);
        Some(o)
    }

    /// The package of a whole file (a base set's, or a pack's that replaces or adds one).
    pub fn parse(src: &str) -> Result<Pkg, Refusal> {
        let doc = tree::parse(src)?;
        read(&doc)
    }
}

fn write_responses(o: &mut String, key: &str, nodes: &[MessageNode]) {
    if nodes.is_empty() {
        let _ = writeln!(o, "{key} = []");
        return;
    }
    let _ = writeln!(o, "{key} = [");
    for n in nodes {
        let _ = write!(o, "  {{ message = \"{}\", entries = [", format_hash32(n.message));
        for (i, e) in n.entries.iter().enumerate() {
            let _ = write!(o, "{}[0x{:08X}, 0x{:08X}, 0x{:08X}]", if i > 0 { ", " } else { "" }, e[0], e[1], e[2]);
        }
        o.push_str("] },\n");
    }
    o.push_str("]\n");
}

fn floats(o: &mut String, key: &str, w: &[u32]) {
    let _ = write!(o, "{key} = [");
    for (i, x) in w.iter().enumerate() {
        o.push_str(if i > 0 { ", " } else { "" });
        o.push_str(&write_f32(f32::from_bits(*x)));
    }
    o.push_str("]\n");
}

fn ints(w: &[u32]) -> String {
    format!("[{}]", w.iter().map(|x| (*x as i32).to_string()).collect::<Vec<_>>().join(", "))
}

/// A track's value as its `param` types it.
fn typed(param: u8, w: &[u32]) -> String {
    match param {
        1 | 6 => ints(w),
        2..=5 => format!("[{}]", w.iter().map(|x| write_f32(f32::from_bits(*x))).collect::<Vec<_>>().join(", ")),
        _ => format!("[{}]", w.iter().map(|x| format!("0x{x:08X}")).collect::<Vec<_>>().join(", ")),
    }
}

/// Writes `name_hash`, and `name` when it is known.
fn write_name(o: &mut String, hash: u32) {
    let _ = writeln!(o, "name_hash = \"{}\"", format_hash32(hash));
    if let Some(n) = known(hash) {
        let _ = writeln!(o, "name = {}", toml_string(n));
    }
}

fn write_object(o: &mut String, ob: &Object, e: &Extra) {
    let _ = writeln!(o, "\n[[object]]\nid = {}", ob.guid);
    write_name(o, ob.hash);
    let kind = KINDS.get(ob.kind.code().wrapping_sub(1) as usize).copied().unwrap_or("image");
    let _ = writeln!(o, "kind = \"{kind}\"");
    if ob.flags != 0 {
        let _ = writeln!(o, "flags = 0x{:08X}", ob.flags);
    }
    let _ = writeln!(o, "resource = {}", ob.resource);
    if let Some(p) = ob.parent {
        let _ = writeln!(o, "parent = {p}");
    }
    if e.image_flags {
        let _ = writeln!(o, "image_flags = 0x{:08X}", ob.image_flags);
    }
    if e.responses {
        write_responses(o, "responses", &ob.messages);
    }
    let w = &ob.attributes.words;
    let _ = writeln!(o, "\n[object.state]\ncolor_bgra = {}", ints(&w[..4]));
    for (key, r) in [("pivot", 4..7), ("position", 7..10), ("rotation", 10..14), ("size", 14..17)] {
        floats(o, key, &w[r]);
    }
    if ob.attributes.len >= 21 {
        floats(o, "uv", &w[17..21]);
    }
    if ob.attributes.len >= 37 {
        let c: Vec<String> = w[21..37].chunks_exact(4).map(ints).collect();
        let _ = writeln!(o, "corner_colors_bgra = [{}]", c.join(", "));
    }
    if ob.kind == Kind::String {
        let label = ob.label.unwrap_or(0);
        let _ = writeln!(o, "\n[object.text]\ntext = {}\nlabel_hash = \"{}\"", toml_string(&ob.text), format_hash32(label));
        if let Some(n) = known(label).filter(|n| is_label(n)) {
            let _ = writeln!(o, "label = \"{n}\"");
        }
        if ob.justify != 0 {
            let _ = writeln!(o, "justify = 0x{:X}", ob.justify);
        }
        if ob.leading != 0 {
            let _ = writeln!(o, "leading = {}", ob.leading);
        }
        if ob.max_width != 0 {
            let _ = writeln!(o, "wrap_width = {}", ob.max_width);
        }
        let _ = writeln!(o, "sb = 0x{:X}", e.sb);
    }
    for s in &ob.scripts {
        o.push_str("\n[[object.script]]\n");
        write_name(o, s.name);
        let _ = writeln!(o, "length_ms = {}", s.length);
        if s.flags != 0 {
            let _ = writeln!(o, "flags = {}", s.flags);
        }
        if let Some(c) = s.chain {
            let _ = writeln!(o, "chain = \"{}\"", format_hash32(c));
        }
        if !s.events.is_empty() {
            o.push_str("events = [\n");
            for e in &s.events {
                let _ = writeln!(
                    o,
                    "  {{ message = \"{}\", target = {}, time_ms = {} }},",
                    format_hash32(e.message),
                    e.target as i32,
                    e.time
                );
            }
            o.push_str("]\n");
        }
        for t in &s.tracks {
            let _ = write!(o, "\n[[object.script.track]]\nparam = {}\n", t.param);
            if t.interpolation != 1 {
                let _ = writeln!(o, "interpolation = {}", t.interpolation);
            }
            if t.flags != 0 {
                let _ = writeln!(o, "mode = 0x{:02X}", t.flags);
            }
            let _ = writeln!(o, "length_ms = {}\ntarget_word = {}\nbase = {}", t.length, t.offset, typed(t.param, &t.base));
            if !t.keys.is_empty() {
                o.push_str("keys = [\n");
                for (at, d) in &t.keys {
                    let _ = writeln!(o, "  {{ time_ms = {at}, delta = {} }},", typed(t.param, d));
                }
                o.push_str("]\n");
            }
        }
    }
}

fn is_label(s: &str) -> bool {
    (1..=63).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

// ---- reading ----------------------------------------------------------------------------------------------------

/// The package of a document that holds all of it.
pub(super) fn read(doc: &Doc) -> Result<Pkg, Refusal> {
    let mut r = Rd::new(&doc.root, &doc.nums);
    check_schema(&mut r, "fe-package", MINOR)?;
    r.str("op")?;
    let name = r.str("name")?.ok_or_else(|| missing("name"))?.to_string();
    let path = r.str("path")?.unwrap_or("").to_string();
    if path.chars().count() > 200 || !path.chars().all(|c| matches!(c, ' '..='~' | '\u{A0}'..='\u{FF}')) {
        return Err(Refusal::new(Rule::Conv6, "up to 200 printable Latin-1 characters").in_field("path"));
    }
    let u_0x0c = r.u32("u_0x0c")?.unwrap_or(0);
    let targ = r
        .numbers("targ")?
        .ok_or_else(|| missing("targ"))?
        .iter()
        .map(|n| word_of(*n).ok_or_else(|| Refusal::new(Rule::Conv6, "whole 32-bit words were expected").in_field("targ")))
        .collect::<Result<_, _>>()?;
    let package_responses = read_responses(&mut r, "package_responses")?;
    let mut package = Package { name, path, resources: Vec::new(), objects: Vec::new(), buttons: Vec::new() };
    for (i, mut t) in r.tables("resource", MAX_RESOURCES)?.unwrap_or_default().into_iter().enumerate() {
        let res = read_resource(&mut t, true).and_then(|v| t.finish().map(|()| v));
        package.resources.push(res.map_err(|r| r.in_field(&format!("resource[{i}]")))?);
    }
    let objects = r.tables("object", MAX_OBJECTS)?.unwrap_or_default();
    let mut extra = Vec::with_capacity(objects.len());
    package.objects.reserve(objects.len());
    for (i, t) in objects.into_iter().enumerate() {
        let (o, e) = read_object(t, &package.resources).map_err(|r| at_object(i, r))?;
        package.objects.push(o);
        extra.push(e);
    }
    package.buttons = vec![buttons(&package.objects)];
    r.finish()?;
    let p = Pkg { package, extra, u_0x0c, targ, package_responses };
    p.check()?;
    Ok(p)
}

/// The `schema` key: kind `ob.<kind>`, major 1, up to `minor`.
pub(crate) fn check_schema(r: &mut Rd, kind: &'static str, minor: u32) -> Result<(), Refusal> {
    let mut t = toml::Table::new();
    if let Some(s) = r.str("schema")? {
        t.insert("schema".into(), toml::Value::String(s.into()));
    }
    crate::text::check_schema(&t, &[crate::text::Supported { kind, major: 1, minor }]).map(|_| ())
}

fn word_of(n: Num) -> Option<u32> {
    match n {
        Num::Int(i) => u32::try_from(i).ok(),
        Num::Float(_) => None,
    }
}

fn i32_word(n: Num) -> Option<u32> {
    match n {
        Num::Int(i) => i32::try_from(i).ok().map(|v| v as u32),
        Num::Float(_) => None,
    }
}

pub(super) fn read_resource(t: &mut Rd, whole: bool) -> Result<Resource, Refusal> {
    let name = t.str("name")?.ok_or_else(|| missing("name"))?.to_string();
    if !(1..=255).contains(&name.len()) || !name.bytes().all(|c| (0x20..0x7F).contains(&c)) {
        return Err(Refusal::new(Rule::Conv6, "1 to 255 printable ASCII characters").in_field("name"));
    }
    let kind = t.str("kind")?.ok_or_else(|| missing("kind"))?;
    let code = RESOURCE_KINDS.iter().find(|k| k.0 == kind).map(|k| k.1);
    let code = code.ok_or_else(|| Refusal::new(Rule::Conv6, format!("{kind:?} is no kind of resource")).in_field("kind"))?;
    let hash = match t.hash("hash")? {
        None if whole => return Err(missing("hash")),
        h => h.unwrap_or_else(|| fe_hash(&name)),
    };
    Ok(Resource { name, hash, kind: resource_kind(code) })
}

/// A `name_hash` with its optional `name` beside it, or the name alone (UI.10).
pub(super) fn read_name(t: &mut Rd) -> Result<Option<u32>, Refusal> {
    let (hash, name) = (t.hash("name_hash")?, t.str("name")?);
    if let (Some(h), Some(n)) = (hash, name)
        && fe_hash(n) != h
    {
        let m = format!("{n:?} has the hash {}, not {}", format_hash32(fe_hash(n)), format_hash32(h));
        return Err(Refusal::new(Rule::Ui10, m).in_field("name"));
    }
    Ok(hash.or(name.map(fe_hash)))
}

pub(super) fn read_responses(t: &mut Rd, key: &str) -> Result<Option<Vec<MessageNode>>, Refusal> {
    let Some(nodes) = t.tables(key, MAX_LIST)? else { return Ok(None) };
    let mut out: Vec<MessageNode> = Vec::with_capacity(nodes.len());
    for (i, mut n) in nodes.into_iter().enumerate() {
        let node = read_node(&mut n).and_then(|v| n.finish().map(|()| v)).map_err(|r| r.in_field(&format!("{key}[{i}]")))?;
        if out.iter().any(|m| m.message == node.message) {
            return Err(Refusal::new(Rule::Ui2, "a second answer to this message").in_field(&format!("{key}[{i}]")));
        }
        out.push(node);
    }
    Ok(Some(out))
}

pub(super) fn read_node(n: &mut Rd) -> Result<MessageNode, Refusal> {
    let message = n.hash("message")?.ok_or_else(|| missing("message"))?;
    let rows = n.rows("entries")?.ok_or_else(|| missing("entries"))?;
    let entries = rows
        .iter()
        .map(|r| match r[..] {
            [a, b, c] => Some([word_of(a)?, word_of(b)?, word_of(c)?]),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| Refusal::new(Rule::Conv6, "each entry is three whole numbers").in_field("entries"))?;
    Ok(MessageNode { message, entries })
}

fn read_object(mut t: Rd, resources: &[Resource]) -> Result<(Object, Extra), Refusal> {
    let id = t.u32("id")?.ok_or_else(|| missing("id"))?;
    let mut o = blank(id);
    let mut e = Extra::default();
    o.hash = read_name(&mut t)?.ok_or_else(|| missing("name_hash"))?;
    object_fields(&mut t, &mut o, &mut e, resources, true)?;
    if let Some(r) = read_responses(&mut t, "responses")? {
        e.responses = true;
        o.messages = r;
    }
    for (i, s) in t.tables("script", MAX_SCRIPTS)?.unwrap_or_default().into_iter().enumerate() {
        o.scripts.push(read_script(s).map_err(|r| r.in_field(&format!("script[{i}]")))?);
    }
    t.finish()?;
    Ok((o, e))
}

/// An object with nothing set.
pub(super) fn blank(id: u32) -> Object {
    Object {
        kind: Kind::Other(0),
        hash: 0,
        guid: id,
        flags: 0,
        resource: 0,
        parent: None,
        attributes: Attributes { words: [0; 37], len: 0 },
        image_flags: 0,
        text: String::new(),
        label: None,
        justify: 0,
        leading: 0,
        max_width: 0,
        scripts: Vec::new(),
        messages: Vec::new(),
        disabled: false,
    }
}

/// The plain fields, the state and the text of an object over what `o` has. `new`: the object is defined here, so the
/// required fields must be there.
pub(super) fn object_fields(t: &mut Rd, o: &mut Object, e: &mut Extra, resources: &[Resource], new: bool) -> Result<(), Refusal> {
    match t.str("kind")? {
        Some(k) => {
            let code = KINDS.iter().position(|n| *n == k);
            let code = code.ok_or_else(|| Refusal::new(Rule::Conv6, format!("{k:?} is no kind of object")).in_field("kind"))?;
            let kind = Kind::from(code as u32 + 1);
            if !new && kind != o.kind {
                return Err(Refusal::new(Rule::Mrg3, "an object's kind cannot be changed").in_field("kind"));
            }
            o.kind = kind;
        }
        None if new => return Err(missing("kind")),
        None => {}
    }
    if let Some(v) = t.u32("flags")? {
        o.flags = v;
    }
    // The place in the resource list, or (in a pack's file) the resource's name.
    match t.get("resource") {
        None if new => return Err(missing("resource")),
        None => {}
        Some(tree::V::Str(s)) => {
            let at = resources.iter().position(|r| r.name.eq_ignore_ascii_case(s));
            let at = at.ok_or_else(|| Refusal::new(Rule::Ui4, format!("no resource is named {s:?}")).in_field("resource"))?;
            o.resource = at as u32;
        }
        Some(_) => o.resource = t.u32("resource")?.unwrap_or(0),
    }
    if let Some(p) = t.u32("parent")? {
        o.parent = Some(p);
    }
    if let Some(v) = t.u32("image_flags")? {
        (o.image_flags, e.image_flags) = (v, true);
    }
    match t.table("state")? {
        Some(s) => read_state(s, &mut o.attributes, new).map_err(|r| r.in_field("state"))?,
        None if new => return Err(missing("state")),
        None => {}
    }
    match t.table("text")? {
        Some(_) if o.kind != Kind::String => {
            return Err(Refusal::new(Rule::Ui6, "only a string object has a text").in_field("text"));
        }
        Some(s) => read_text(s, o, e, new).map_err(|r| r.in_field("text"))?,
        None if new && o.kind == Kind::String => {
            return Err(Refusal::new(Rule::Ui6, "a string object needs its text").in_field("text"));
        }
        None => {}
    }
    Ok(())
}

fn read_state(mut t: Rd, a: &mut Attributes, new: bool) -> Result<(), Refusal> {
    fn put<const N: usize>(t: &mut Rd, a: &mut Attributes, key: &str, at: usize, need: bool) -> Result<bool, Refusal> {
        match t.floats::<N>(key).map_err(|r| Refusal { rule: if matches!(r.rule, Rule::Conv6) { Rule::Ui16 } else { r.rule }, ..r })? {
            Some(v) => {
                for (d, x) in a.words[at..].iter_mut().zip(v) {
                    *d = x.to_bits();
                }
                Ok(true)
            }
            None if need => Err(missing(key)),
            None => Ok(false),
        }
    }
    let colour = |key: &str, n: &[Num]| -> Result<[u32; 4], Refusal> {
        let w: Option<Vec<u32>> = n.iter().map(|n| i32_word(*n)).collect();
        w.and_then(|w| w.try_into().ok())
            .ok_or_else(|| Refusal::new(Rule::Ui16, "four whole numbers (blue, green, red, alpha) were expected").in_field(key))
    };
    match t.numbers("color_bgra").map_err(|r| Refusal { rule: Rule::Ui16, ..r })? {
        Some(n) => a.words[..4].copy_from_slice(&colour("color_bgra", &n)?),
        None if new => return Err(missing("color_bgra")),
        None => {}
    }
    put::<3>(&mut t, a, "pivot", 4, new)?;
    put::<3>(&mut t, a, "position", 7, new)?;
    put::<4>(&mut t, a, "rotation", 10, new)?;
    put::<3>(&mut t, a, "size", 14, new)?;
    if new {
        a.len = 17;
    }
    if put::<4>(&mut t, a, "uv", 17, false)? {
        a.len = a.len.max(21);
    }
    if let Some(c) = t.rows("corner_colors_bgra").map_err(|r| Refusal { rule: Rule::Ui16, ..r })? {
        if a.len < 21 || c.len() != 4 {
            let m = if c.len() == 4 { "needs `uv`" } else { "four colours were expected" };
            return Err(Refusal::new(Rule::Ui5, m).in_field("corner_colors_bgra"));
        }
        for (k, c) in c.iter().enumerate() {
            a.words[21 + k * 4..25 + k * 4].copy_from_slice(&colour("corner_colors_bgra", c)?);
        }
        a.len = 37;
    }
    t.finish()
}

fn read_text(mut t: Rd, o: &mut Object, e: &mut Extra, new: bool) -> Result<(), Refusal> {
    match t.str("text")? {
        Some(s) if s.contains('\0') || s.encode_utf16().count() > 4096 => {
            return Err(Refusal::new(Rule::Conv6, "up to 4,096 characters without a NUL").in_field("text"));
        }
        Some(s) => o.text = s.to_string(),
        None if new => return Err(missing("text")),
        None => {}
    }
    let (hash, label) = (t.hash("label_hash")?, t.str("label")?);
    if let Some(l) = label {
        let own = [ob_formats::formats::hash::bin_hash(l), fe_hash(l)];
        if hash.is_some_and(|h| !own.contains(&h)) {
            return Err(Refusal::new(Rule::Ui10, format!("{l:?} has another hash than `label_hash`")).in_field("label"));
        }
    }
    match hash.or(label.map(ob_formats::formats::hash::bin_hash)) {
        Some(h) => o.label = Some(h),
        None if new => return Err(missing("label_hash")),
        None => {}
    }
    if let Some(v) = t.u32("justify")? {
        o.justify = v;
    }
    if let Some(v) = t.i32("leading")? {
        o.leading = v;
    }
    if let Some(v) = t.u32("wrap_width")? {
        o.max_width = v;
    }
    if let Some(v) = t.u32("sb")? {
        e.sb = v;
    }
    t.finish()
}

fn read_script(mut t: Rd) -> Result<Script, Refusal> {
    let name = read_name(&mut t)?.ok_or_else(|| missing("name_hash"))?;
    let mut s = Script { name, length: 0, flags: 0, chain: None, tracks: Vec::new(), events: Vec::new() };
    script_fields(&mut t, &mut s, true)?;
    for (i, k) in t.tables("track", MAX_TRACKS)?.unwrap_or_default().into_iter().enumerate() {
        s.tracks.push(read_track(k).map_err(|r| r.in_field(&format!("track[{i}]")))?);
    }
    t.finish()?;
    Ok(s)
}

/// The plain fields of a script over what `s` has.
pub(super) fn script_fields(t: &mut Rd, s: &mut Script, new: bool) -> Result<(), Refusal> {
    match t.u32("length_ms")? {
        Some(v) => s.length = v,
        None if new => return Err(missing("length_ms")),
        None => {}
    }
    if let Some(v) = t.u32("flags")? {
        s.flags = v;
    }
    if let Some(v) = t.hash("chain")? {
        s.chain = Some(v);
    }
    if let Some(ev) = t.tables("events", 5461)? {
        s.events.clear();
        for (i, mut e) in ev.into_iter().enumerate() {
            let read = |e: &mut Rd| -> Result<Event, Refusal> {
                Ok(Event {
                    message: e.hash("message")?.ok_or_else(|| missing("message"))?,
                    target: e.i32("target")?.ok_or_else(|| missing("target"))? as u32,
                    time: e.u32("time_ms")?.ok_or_else(|| missing("time_ms"))?,
                })
            };
            let v = read(&mut e).and_then(|v| e.finish().map(|()| v));
            s.events.push(v.map_err(|r| r.in_field(&format!("events[{i}]")))?);
        }
    }
    Ok(())
}

fn read_track(mut t: Rd) -> Result<Track, Refusal> {
    let param = t.int("param", 0, 255)?.ok_or_else(|| missing("param"))? as u8;
    let offset = t.int("target_word", 0, 36)?.ok_or_else(|| missing("target_word"))? as usize;
    let mut k = Track { param, size: 0, interpolation: 1, flags: 0, length: 0, offset, base: Vec::new(), keys: Vec::new() };
    track_fields(&mut t, &mut k, true)?;
    t.finish()?;
    Ok(k)
}

/// The fields of a track (but its key, `param` and `target_word`) over what `k` has.
pub(super) fn track_fields(t: &mut Rd, k: &mut Track, new: bool) -> Result<(), Refusal> {
    let param = k.param;
    let words = |n: &[Num]| -> Option<Vec<u32>> {
        n.iter()
            .map(|n| match param {
                1 | 6 => i32_word(*n),
                2..=5 => to_f32(*n).ok().map(f32::to_bits),
                _ => word_of(*n),
            })
            .collect()
    };
    let wrong = |key: &str| Refusal::new(Rule::Ui7, format!("values of another type than param {param}'s")).in_field(key);
    if let Some(v) = t.int("interpolation", 0, 255)? {
        k.interpolation = v as u8;
    }
    if let Some(v) = t.int("mode", 0, 255)? {
        k.flags = v as u8;
    }
    let length = t.int("length_ms", 0, MAX_LENGTH).map_err(|r| Refusal { rule: Rule::Ui7, ..r })?;
    match length {
        Some(v) => k.length = v as u32,
        None if new => return Err(missing("length_ms")),
        None => {}
    }
    match t.numbers("base")? {
        Some(n) => k.base = words(&n).ok_or_else(|| wrong("base"))?,
        None if new => return Err(missing("base")),
        None => {}
    }
    if !(1..=4).contains(&k.base.len()) {
        return Err(Refusal::new(Rule::Ui7, "one to four values were expected").in_field("base"));
    }
    if let Some(keys) = t.tables("keys", 16_383)? {
        k.keys.clear();
        k.keys.reserve(keys.len());
        for mut e in keys {
            let at = e.u32("time_ms")?.ok_or_else(|| missing("time_ms").in_field("keys"))?;
            let d = e.numbers("delta")?.ok_or_else(|| missing("delta").in_field("keys"))?;
            k.keys.push((at, words(&d).ok_or_else(|| wrong("keys"))?));
            e.finish().map_err(|r| r.in_field("keys"))?;
        }
    }
    if k.keys.iter().any(|d| d.1.len() != k.base.len()) {
        return Err(Refusal::new(Rule::Ui7, "a `delta` needs as many values as `base`").in_field("keys"));
    }
    if (1 + k.base.len()) * 4 * (1 + k.keys.len()) > 65_535 {
        return Err(Refusal::new(Rule::Ui9, "more keys than one record holds").in_field("keys"));
    }
    k.size = k.base.len() as u8 * 4;
    Ok(())
}
