//! A mod pack's menu files over the loaded ones (docs/modding/asset-format/ui.md §4, docs/modding/menus.md): a file
//! `frontend/ui/packages/<NAME>.toml` changes single elements of the package of that name, a font file single fields
//! and glyphs of the font. They work on the engine's own model, so they apply the same over a base set and over the
//! original files.
//!
//! An entry changes the element it names (`op = "merge"`, the default), defines a new one (`"add"`) or takes an
//! existing one's place (`"replace"`). An entry that is wrong is left out alone and the rest of the file still counts;
//! a file that is wrong as a whole (not TOML, another schema, a package the game does not have) is not used at all.

use super::font::{self, FontDoc, glyph_code, glyph_fields};
use super::package::{self, Extra, check_object, check_schema, object_fields, read_name, read_node, read_resource, script_fields, track_fields};
use super::tree::{self, Rd, missing};
use crate::names::format_hash32;
use crate::{Refusal, Rule};
use ob_formats::formats::fe_font_data::{Font, Glyph};
use ob_formats::formats::feng_data::{Kind, MessageNode, Object, Package, Script, Track};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Merge,
    Add,
    Replace,
}

fn op(t: &mut Rd) -> Result<Op, Refusal> {
    match t.str("op")? {
        None | Some("merge") => Ok(Op::Merge),
        Some("add") => Ok(Op::Add),
        Some("replace") => Ok(Op::Replace),
        Some(o) => Err(Refusal::new(Rule::Conv6, format!("{o:?} is not merge, add or replace")).in_field("op")),
    }
}

/// Whether the key an entry names must exist (MRG.1 / MRG.4) or must not (MRG.2).
fn expect(op: Op, found: bool, what: impl std::fmt::Display) -> Result<(), Refusal> {
    match (op, found) {
        (Op::Add, true) => Err(Refusal::new(Rule::Mrg2, format!("{what} exists already (leave out `op` to change it)"))),
        (Op::Merge | Op::Replace, false) => Err(Refusal::new(Rule::Mrg1, format!("{what} does not exist"))),
        _ => Ok(()),
    }
}

/// What a pack's file does.
#[derive(Clone, Debug, PartialEq)]
pub enum Applied<T> {
    /// The package or font with the file's changes, and the entries left out with the reason.
    Changed(T, Vec<Refusal>),
    /// The file's package or font is new.
    Added(T),
}

/// The text's package over `below` (the package of the file's name, as the layers below give it).
pub fn package(src: &str, name: &str, below: Option<&Package>) -> Result<Applied<Package>, Refusal> {
    let doc = tree::parse(src)?;
    let mut r = Rd::new(&doc.root, &doc.nums);
    check_schema(&mut r, "fe-package", package::MINOR)?;
    let own = r.str("name")?.ok_or_else(|| missing("name"))?;
    if package::stem(own).is_none_or(|s| !s.eq_ignore_ascii_case(name)) {
        return Err(Refusal::new(Rule::Ui1, format!("the file {name}.toml needs the name \"{name}.fng\"")).in_field("name"));
    }
    let op = op(&mut r)?;
    expect(op, below.is_some(), format_args!("the menu package {name}"))?;
    match (op, below) {
        (Op::Merge, Some(b)) => {
            let (p, left_out) = merge_package(&mut r, b)?;
            r.finish()?;
            Ok(Applied::Changed(p, left_out))
        }
        (Op::Replace, Some(b)) => {
            // The stored name stays the one the engine looks the package up by.
            let p = package::read(&doc)?;
            Ok(Applied::Changed(Package { name: b.name.clone(), ..p.package }, Vec::new()))
        }
        _ => Ok(Applied::Added(package::read(&doc)?.package)),
    }
}

fn merge_package(r: &mut Rd, below: &Package) -> Result<(Package, Vec<Refusal>), Refusal> {
    let mut p = below.clone();
    let mut bad = Vec::new();
    // What only the stored file has: read, so a changed copy of a whole file is taken, and of no effect.
    r.str("path")?;
    r.u32("u_0x0c")?;
    r.numbers("targ")?;
    package::read_responses(r, "package_responses")?;
    for (i, mut t) in r.tables("resource", 4096)?.unwrap_or_default().into_iter().enumerate() {
        let at = |r: Refusal| r.in_field(&format!("resource[{i}]"));
        match t.str("op").and_then(|_| read_resource(&mut t, false)).and_then(|v| t.finish().map(|()| v)) {
            // A picture or font the package asks for already keeps its place.
            Ok(v) if p.resources.iter().any(|o| o.name.eq_ignore_ascii_case(&v.name)) => {}
            Ok(v) => p.resources.push(v),
            Err(r) => bad.push(at(r)),
        }
    }
    let mut seen: Vec<u32> = Vec::new();
    for t in r.tables("object", package::MAX_OBJECTS)?.unwrap_or_default() {
        match merge_object(t, &mut p, &mut seen) {
            Ok(()) => {}
            Err((id, r)) => bad.push(r.in_field(&id.map_or("object".to_string(), |id| format!("object[id = {id}]")))),
        }
    }
    p.buttons = vec![package::buttons(&p.objects)];
    Ok((p, bad))
}

fn merge_object(mut t: Rd, p: &mut Package, seen: &mut Vec<u32>) -> Result<(), (Option<u32>, Refusal)> {
    let id = t.u32("id").and_then(|v| v.ok_or_else(|| missing("id"))).map_err(|r| (None, r))?;
    let go = || -> Result<(), Refusal> {
        if seen.contains(&id) {
            return Err(Refusal::new(Rule::Ui2, "a second entry for this object"));
        }
        seen.push(id);
        let op = op(&mut t)?;
        let at = p.objects.iter().position(|o| o.guid == id);
        expect(op, at.is_some(), format_args!("the object {id}"))?;
        let new = op != Op::Merge;
        let mut o = match (new, at) {
            (false, Some(i)) => p.objects[i].clone(),
            _ => package::blank(id),
        };
        match read_name(&mut t)? {
            Some(h) if new => o.hash = h,
            Some(h) if h != o.hash => {
                let m = format!("the object {id} is {}, not {}", format_hash32(o.hash), format_hash32(h));
                return Err(Refusal::new(Rule::Ui10, m).in_field("name_hash"));
            }
            None if new => return Err(missing("name_hash")),
            _ => {}
        }
        if let Some(d) = t.bool("disabled")? {
            o.disabled = d;
        }
        object_fields(&mut t, &mut o, &mut Extra::default(), &p.resources, new)?;
        merge_responses(&mut t, &mut o.messages)?;
        for (i, s) in t.tables("script", 1024)?.unwrap_or_default().into_iter().enumerate() {
            merge_script(s, &mut o, new).map_err(|r| r.in_field(&format!("script[{i}]")))?;
        }
        t.finish()?;
        // A parent must stand before its object: a group of the game, or one added earlier.
        let before = at.unwrap_or(p.objects.len());
        let group = |id: u32| p.objects[..before].iter().find(|o| o.guid == id).map(|o| o.kind == Kind::Group);
        check_object(&o, p.resources.len(), group)?;
        if o.kind != Kind::Group && at.is_some() && p.objects.iter().any(|c| c.parent == Some(id)) {
            return Err(Refusal::new(Rule::Ui3, "other objects hang from this group: it must stay one").in_field("kind"));
        }
        match at {
            Some(i) => p.objects[i] = o,
            None => p.objects.push(o),
        }
        Ok(())
    };
    go().map_err(|r| (Some(id), r))
}

/// The answers to messages: one named by its message takes the place of the object's, any other is added;
/// `disabled = true` takes it away.
fn merge_responses(t: &mut Rd, nodes: &mut Vec<MessageNode>) -> Result<(), Refusal> {
    for (i, mut n) in t.tables("responses", 4096)?.unwrap_or_default().into_iter().enumerate() {
        let mut go = || -> Result<(), Refusal> {
            n.str("op")?;
            let m = n.hash("message")?.ok_or_else(|| missing("message"))?;
            let at = nodes.iter().position(|o| o.message == m);
            if n.bool("disabled")? == Some(true) {
                n.rows("entries")?;
                at.map(|i| nodes.remove(i));
            } else {
                let node = read_node(&mut n)?;
                match at {
                    Some(i) => nodes[i] = node,
                    None => nodes.push(node),
                }
            }
            Ok(())
        };
        go().and_then(|()| n.finish()).map_err(|r| r.in_field(&format!("responses[{i}]")))?;
    }
    Ok(())
}

fn merge_script(mut t: Rd, o: &mut Object, new: bool) -> Result<(), Refusal> {
    let name = read_name(&mut t)?.ok_or_else(|| missing("name_hash"))?;
    let op = if new { Op::Add } else { op(&mut t)? };
    let at = o.scripts.iter().position(|s| s.name == name);
    expect(op, at.is_some(), format_args!("the script {}", format_hash32(name)))?;
    if t.bool("disabled")? == Some(true) {
        // The object has no such script: starting it does nothing.
        at.map(|i| o.scripts.remove(i));
        return Ok(());
    }
    let fresh = op != Op::Merge;
    let mut s = match at {
        Some(i) if !fresh => o.scripts[i].clone(),
        _ => Script { name, length: 0, flags: 0, chain: None, tracks: Vec::new(), events: Vec::new() },
    };
    script_fields(&mut t, &mut s, fresh)?;
    for (i, k) in t.tables("track", 1024)?.unwrap_or_default().into_iter().enumerate() {
        merge_track(k, &mut s, fresh).map_err(|r| r.in_field(&format!("track[{i}]")))?;
    }
    t.finish()?;
    match at {
        Some(i) => o.scripts[i] = s,
        None => o.scripts.push(s),
    }
    Ok(())
}

fn merge_track(mut t: Rd, s: &mut Script, new: bool) -> Result<(), Refusal> {
    let param = t.int("param", 0, 255)?.ok_or_else(|| missing("param"))? as u8;
    let offset = t.int("target_word", 0, 36)?.ok_or_else(|| missing("target_word"))? as usize;
    let op = if new { Op::Add } else { op(&mut t)? };
    let at = s.tracks.iter().position(|k| k.param == param && k.offset == offset);
    if !new {
        expect(op, at.is_some(), format_args!("the track of word {offset}"))?;
    }
    if t.bool("disabled")? == Some(true) {
        at.map(|i| s.tracks.remove(i));
        return Ok(());
    }
    let fresh = op != Op::Merge;
    let mut k = match at {
        Some(i) if !fresh => s.tracks[i].clone(),
        _ => Track { param, size: 0, interpolation: 1, flags: 0, length: 0, offset, base: Vec::new(), keys: Vec::new() },
    };
    track_fields(&mut t, &mut k, fresh)?;
    t.finish()?;
    match at {
        Some(i) if !new => s.tracks[i] = k,
        _ => s.tracks.push(k),
    }
    Ok(())
}

// ---- fonts ------------------------------------------------------------------------------------------------------

/// Whether the engine can draw with `f`.
pub fn check_font(f: &Font) -> Result<(), String> {
    if f.glyphs.is_empty() {
        return Err("no glyphs".into());
    }
    if !(f.line_height > 0.0 && f.line_height <= 512.0) {
        return Err(format!("line height {} is out of range", f.line_height));
    }
    if !f.texture_size.iter().all(|s| s.is_finite() && *s >= 1.0 && *s <= 16384.0) {
        return Err("the glyph page size is out of range".into());
    }
    Ok(())
}

/// The text's font over `below` (the font of the file's name, as the layers below give it).
pub fn font(src: &str, name: &str, below: Option<&Font>) -> Result<Applied<Font>, Refusal> {
    let doc = tree::parse(src)?;
    let mut r = Rd::new(&doc.root, &doc.nums);
    check_schema(&mut r, "font", 0)?;
    let own = r.str("name")?.ok_or_else(|| missing("name"))?;
    if !own.eq_ignore_ascii_case(name) {
        return Err(Refusal::new(Rule::Ui1, format!("the file {name}.toml needs the name {name:?}")).in_field("name"));
    }
    let op = op(&mut r)?;
    expect(op, below.is_some(), format_args!("the font {name}"))?;
    let usable = |f: Font| check_font(&f).map(|()| f).map_err(|m| Refusal::new(Rule::Ui11, m));
    let (Op::Merge, Some(b)) = (op, below) else {
        let f = usable(FontDoc::parse(src)?.engine().map_err(|m| Refusal::new(Rule::Ui11, m))?)?;
        return Ok(if below.is_some() { Applied::Changed(f, Vec::new()) } else { Applied::Added(f) });
    };
    let mut f = b.clone();
    let mut bad = Vec::new();
    for k in ["source", "texture_source"] {
        r.strings(k)?;
    }
    for k in ["flags", "u_0x04", "u_0x08", "u_0x10", "u_0x12", "u_0x20", "u_0x28", "u_0x30", "u_0x34", "u_0x48"] {
        r.u32(k)?;
    }
    for k in ["u_0x2c", "u_0x38", "u_0x3c"] {
        r.f32(k)?;
    }
    r.numbers("u_0x4c")?;
    r.str("tail")?;
    if let Some(t) = r.str("texture")? {
        if !font::is_name(t) {
            return Err(Refusal::new(Rule::Ui11, "not a texture name").in_field("texture"));
        }
        f.texture = t.to_string();
    }
    if let Some(h) = r.i32("line_height_px")? {
        f.line_height = h as f32;
    }
    for (d, k) in f.texture_size.iter_mut().zip(["inv_texture_width", "inv_texture_height"]) {
        if let Some(v) = r.f32(k)? {
            *d = if v > 0.0 { 1.0 / v } else { 256.0 };
        }
    }
    for (i, t) in r.tables("glyph", 65_535)?.unwrap_or_default().into_iter().enumerate() {
        if let Err(r) = merge_glyph(t, &mut f) {
            bad.push(r.in_field(&format!("glyph[{i}]")));
        }
    }
    r.finish()?;
    Ok(Applied::Changed(usable(f)?, bad))
}

fn merge_glyph(mut t: Rd, f: &mut Font) -> Result<(), Refusal> {
    let code = glyph_code(&mut t)?;
    let op = op(&mut t)?;
    let old = f.glyphs.get(&u32::from(code));
    expect(op, old.is_some(), format_args!("the character 0x{code:04X}"))?;
    if t.bool("disabled")? == Some(true) {
        f.glyphs.remove(&u32::from(code));
        return Ok(());
    }
    let mut g = font::Glyph { code, ..Default::default() };
    if let (Op::Merge, Some(o)) = (op, old) {
        g = font::Glyph {
            code,
            width: o.width as u8,
            height: o.height as u8,
            x: o.x as u16,
            y: o.y as u16,
            x_offset: o.x_offset as i8,
            y_offset: o.y_offset as i8,
            advance: o.advance as i16,
            kerning: o.kerning.iter().map(|(c, a)| (*c, *a as i8)).collect(),
        };
    }
    glyph_fields(&mut t, &mut g, op != Op::Merge)?;
    t.finish()?;
    f.glyphs.insert(
        u32::from(code),
        Glyph {
            width: f32::from(g.width),
            height: f32::from(g.height),
            x: f32::from(g.x),
            y: f32::from(g.y),
            x_offset: f32::from(g.x_offset),
            y_offset: f32::from(g.y_offset),
            advance: f32::from(g.advance),
            kerning: g.kerning.iter().map(|(c, a)| (*c, f32::from(*a))).collect(),
        },
    );
    Ok(())
}
