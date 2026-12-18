//! What is loaded and drawn from where, as an open file: kind `world-visibility` (docs/modding/asset-format/world.md
//! §3.3). Four chunks of the container `0x80034150` of `TRACKS/<R>.BUN` are `world/<R>/visibility.toml`
//! (`ob.visibility/1.0`): the sections' outlines (`0x34152`), the visible lists (`0x34153`), the sections a track
//! always loads (`0x34154`) and the named loading groups (`0x34155`). The detail limit beside them (`0x34151`) is the
//! `world` kind's, in `region.toml`.
//!
//! Every byte is a field of the text or derived; the item is written only when all four chunks come back byte for
//! byte ([`crate::region_items`]). The game reads it through [`track_visibility`].

use crate::region_items::{self as ri, Last, Part, Raw, RegionKind, missing};
use crate::roads_text::{self as rt, Tab};
use crate::text::{self, toml_string};
use crate::{Refusal, Rule};
use glam::Vec2;
use ob_formats::formats::visibility::{self as original, DRIVABLE_BOUNDARIES, VISIBLE_SECTIONS};
use ob_formats::formats::visibility_data::{DrivableBoundary, Visibility, VisibleSections};
use std::path::Path;

/// The folder of the engine's reader the item is served under ([`ob_core::game_fs::items_of`]).
pub const FOLDER: &str = "world-visibility";
/// What the layer names the item.
pub const REST: &str = "VISIBILITY.TOML";

const CONTAINER: u32 = 0x8003_4150;
/// The sections a track always loads (0x5E5169 finds the record by the track's number).
const TRACK_SECTIONS: u32 = 0x0003_4154;
/// The loading groups (0x5E523C takes the group that holds the section the player is in).
const LOADING_GROUPS: u32 = 0x0003_4155;
const IDS: &[u32] = &[DRIVABLE_BOUNDARIES, VISIBLE_SECTIONS, TRACK_SECTIONS, LOADING_GROUPS];

/// The list link's words on disk; the game overwrites them.
const LINK: u32 = 11;
const LIST: usize = 0xA4;
const TRACK: usize = 0x20;
const GROUP: usize = 0x4C;
/// The sections a visible list, a track's record and a loading group have room for.
pub const LIST_ROOM: usize = 72;
const TRACK_ROOM: usize = 8;
const GROUP_ROOM: usize = 25;
const GROUP_NAME: usize = 16;
const MAX_ROWS: usize = 65536;

pub(crate) static VISIBILITY: RegionKind = RegionKind {
    name: "world-visibility",
    epoch: 9,
    ids: IDS,
    parts: &[Part {
        file: "visibility.toml",
        rest: REST,
        stream: false,
        container: CONTAINER,
        ids: IDS,
        text: |c| Some(to_text(&records(c)?)),
        encode,
        original_model: |c| {
            let body = |id| c.iter().find(|r| r.id == id).map_or(&[][..], |r| r.body);
            let v = original::parse_tables(body(DRIVABLE_BOUNDARIES), body(VISIBLE_SECTIONS));
            v.map_or_else(|e| format!("refused: {e:#}"), |(b, l)| format!("{b:?}\n{l:?}"))
        },
        open_model: |s| {
            let r = parse_text(s)?;
            Ok(format!("{:?}\n{:?}", r.boundaries(), r.visible()))
        },
    }],
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OutlineRec {
    section: u16,
    bbox: [f32; 4],
    inside: [f32; 2],
    points: Vec<[f32; 2]>,
}

/// A list of sections in a record with fixed room; `after` holds what the original left behind the list's end.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Sections {
    list: Vec<u16>,
    after: Vec<u16>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Records {
    outlines: Vec<OutlineRec>,
    lists: Vec<(u32, Sections)>,
    tracks: Vec<(u32, Sections)>,
    groups: Vec<(String, Sections)>,
}

/// `count` sections of the `room` u16 at the start of `b`, and the rest without its trailing zeros.
fn sections_at(b: &[u8], count: usize, room: usize) -> Option<Sections> {
    let all: Vec<u16> = (0..room).map(|i| rt::u16_at(b, 2 * i)).collect();
    let (list, after) = all.split_at_checked(count)?;
    let end = after.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1);
    Some(Sections { list: list.to_vec(), after: after[..end].to_vec() })
}

fn put_sections(s: &Sections, room: usize, o: &mut Vec<u8>) {
    let end = o.len() + 2 * room;
    s.list.iter().chain(&s.after).for_each(|&x| rt::put_u16(o, x));
    o.resize(end, 0);
}

fn linked(r: &[u8]) -> bool {
    (rt::u32_at(r, 0), rt::u32_at(r, 4)) == (LINK, LINK)
}

/// The records of `b`, each `size` bytes; None when the chunk does not end with one.
fn rows<'a, T>(b: &'a [u8], size: usize, one: impl Fn(&'a [u8]) -> Option<T>) -> Option<Vec<T>> {
    b.len().is_multiple_of(size).then(|| b.chunks_exact(size).map(|r| linked(r).then(|| one(r)).flatten()).collect())?
}

fn parse_outlines(mut b: &[u8]) -> Option<Vec<OutlineRec>> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let n = usize::from(rt::u16_at(b.get(..0x24)?, 0xA));
        let (r, rest) = b.split_at_checked(0x24 + 8 * n)?;
        if !linked(r) {
            return None;
        }
        out.push(OutlineRec {
            section: rt::u16_at(r, 8),
            bbox: ri::floats_at(r, 0xC),
            inside: ri::floats_at(r, 0x1C),
            points: (0..n).map(|i| ri::floats_at(r, 0x24 + 8 * i)).collect(),
        });
        b = rest;
    }
    Some(out)
}

fn records(chunks: &[Raw]) -> Option<Records> {
    // One chunk of each id: the engine takes the last of several, an item holds one of each.
    if chunks.len() != IDS.len() {
        return None;
    }
    let body = |id| chunks.iter().find(|c| c.id == id).map(|c| c.body);
    let count = |r: &[u8], at| rt::u32_at(r, at) as usize;
    Some(Records {
        outlines: parse_outlines(body(DRIVABLE_BOUNDARIES)?)?,
        lists: rows(body(VISIBLE_SECTIONS)?, LIST, |r| {
            (rt::u32_at(r, 0xC) == 0).then_some(())?;
            Some((rt::u32_at(r, 8), sections_at(&r[0x14..], count(r, 0x10), LIST_ROOM)?))
        })?,
        tracks: rows(body(TRACK_SECTIONS)?, TRACK, |r| {
            Some((rt::u32_at(r, 8), sections_at(&r[0x10..], count(r, 0xC), TRACK_ROOM)?))
        })?,
        groups: rows(body(LOADING_GROUPS)?, GROUP, |r| {
            let n = usize::from(rt::u16_at(r, 0x18));
            Some((ri::name_at(&r[8..8 + GROUP_NAME])?, sections_at(&r[0x1A..], n, GROUP_ROOM)?))
        })?,
    })
}

fn encode(src: &str, id: u32, k: usize, _at: u64, out: &mut Vec<u8>) -> Result<(), Refusal> {
    static LAST: Last<Records> = Last::new();
    let r = LAST.read(src, parse_text)?;
    if k != 0 {
        return Err(Refusal::new(Rule::Conv5, format!("no second chunk 0x{id:08X}")));
    }
    let mut b = Vec::new();
    let link = |b: &mut Vec<u8>| [LINK, LINK].iter().for_each(|&x| rt::put_u32(b, x));
    match id {
        DRIVABLE_BOUNDARIES => {
            for o in &r.outlines {
                link(&mut b);
                rt::put_u16(&mut b, o.section);
                rt::put_u16(&mut b, o.points.len() as u16);
                ri::put_floats(&mut b, &o.bbox);
                ri::put_floats(&mut b, &o.inside);
                o.points.iter().for_each(|p| ri::put_floats(&mut b, p));
            }
        }
        VISIBLE_SECTIONS => {
            for (section, s) in &r.lists {
                link(&mut b);
                [*section, 0, s.list.len() as u32].iter().for_each(|&x| rt::put_u32(&mut b, x));
                put_sections(s, LIST_ROOM, &mut b);
            }
        }
        TRACK_SECTIONS => {
            for (track, s) in &r.tracks {
                link(&mut b);
                [*track, s.list.len() as u32].iter().for_each(|&x| rt::put_u32(&mut b, x));
                put_sections(s, TRACK_ROOM, &mut b);
            }
        }
        _ => {
            for (name, s) in &r.groups {
                link(&mut b);
                ri::put_name(&mut b, name, GROUP_NAME);
                rt::put_u16(&mut b, s.list.len() as u16);
                put_sections(s, GROUP_ROOM, &mut b);
            }
        }
    }
    ri::put_chunk(id, &b, out);
    Ok(())
}

fn to_text(r: &Records) -> String {
    let mut o = String::new();
    rt::line(&mut o, format_args!("schema = \"ob.visibility/1.0\""));
    // Lists without an entry are written empty: the keys are required.
    for (key, empty) in [
        ("outline", r.outlines.is_empty()),
        ("list", r.lists.is_empty()),
        ("track", r.tracks.is_empty()),
        ("group", r.groups.is_empty()),
    ] {
        if empty {
            rt::line(&mut o, format_args!("{key} = []"));
        }
    }
    for x in &r.outlines {
        o.push_str("\n[[outline]]\n");
        rt::line(&mut o, format_args!("section = {}", x.section));
        rt::line(&mut o, format_args!("bbox = {}", rt::vec(&x.bbox)));
        rt::line(&mut o, format_args!("inside = {}", rt::vec(&x.inside)));
        let points: Vec<String> = x.points.iter().map(rt::vec).collect();
        rt::line(&mut o, format_args!("points = [{}]", points.join(", ")));
    }
    let mut entry = |table: &str, key: &str, value: String, s: &Sections| {
        rt::line(&mut o, format_args!("\n[[{table}]]\n{key} = {value}"));
        rt::line(&mut o, format_args!("sections = {:?}", s.list));
        if !s.after.is_empty() {
            rt::line(&mut o, format_args!("u_after = {:?}", s.after));
        }
    };
    r.lists.iter().for_each(|(n, s)| entry("list", "section", n.to_string(), s));
    r.tracks.iter().for_each(|(n, s)| entry("track", "number", n.to_string(), s));
    r.groups.iter().for_each(|(n, s)| entry("group", "name", toml_string(n), s));
    o
}

/// The section numbers of array `key`, at most `max`; empty without the key.
pub(crate) fn numbers<'a>(t: &mut Tab<'a>, key: &'a str, max: usize) -> Result<Vec<u16>, Refusal> {
    let Some(a) = t.array(key, max)? else { return Ok(Vec::new()) };
    a.iter()
        .map(|v| rt::int_value(v, 0, 65535).map(|x| x as u16).map_err(|m| Refusal::new(Rule::Conv6, m).in_field(key)))
        .collect()
}

fn read_sections<'a>(t: &mut Tab<'a>, what: &str, room: usize) -> Result<Sections, Refusal> {
    if !t.has("sections") {
        return Err(missing(what, "sections"));
    }
    let list = numbers(t, "sections", room)?;
    let after = numbers(t, "u_after", room - list.len())?;
    Ok(Sections { list, after })
}

pub(crate) fn read_points<'a>(t: &mut Tab<'a>, what: &str) -> Result<Vec<[f32; 2]>, Refusal> {
    let a = t.array("points", 65535)?.ok_or_else(|| missing(what, "points"))?;
    a.iter().map(|v| rt::floats_value(v).map_err(|r| r.in_field("points"))).collect()
}

pub(crate) fn parse_text(src: &str) -> Result<Records, Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "visibility", major: 1, minor: 0 }])?;
    let mut tab = Tab::new(&doc, "visibility file");
    tab.str("schema")?;
    if let Some(key) = ["outline", "list", "track", "group"].into_iter().find(|k| !tab.has(k)) {
        return Err(missing("visibility file", key));
    }
    let mut r = Records::default();
    for x in tab.tables("outline", MAX_ROWS)? {
        let mut t = Tab::new(x, "outline");
        r.outlines.push(OutlineRec {
            section: t.int("section", 0, 65535, None)? as u16,
            bbox: t.floats("bbox", None)?,
            inside: t.floats("inside", None)?,
            points: read_points(&mut t, "outline")?,
        });
        t.finish()?;
    }
    for x in tab.tables("list", MAX_ROWS)? {
        let mut t = Tab::new(x, "visible list");
        r.lists.push((ri::u32_field(&mut t, "section", None)?, read_sections(&mut t, "visible list", LIST_ROOM)?));
        t.finish()?;
    }
    for x in tab.tables("track", MAX_ROWS)? {
        let mut t = Tab::new(x, "track");
        r.tracks.push((ri::u32_field(&mut t, "number", None)?, read_sections(&mut t, "track", TRACK_ROOM)?));
        t.finish()?;
    }
    for x in tab.tables("group", MAX_ROWS)? {
        let mut t = Tab::new(x, "loading group");
        let name = ri::name_field(&mut t, "loading group", GROUP_NAME)?;
        r.groups.push((name, read_sections(&mut t, "loading group", GROUP_ROOM)?));
        t.finish()?;
    }
    tab.finish()?;
    Ok(r)
}

impl Records {
    fn boundaries(&self) -> Vec<DrivableBoundary> {
        let one = |o: &OutlineRec| DrivableBoundary {
            section: u32::from(o.section),
            bbox_min: Vec2::new(o.bbox[0], o.bbox[1]),
            bbox_max: Vec2::new(o.bbox[2], o.bbox[3]),
            points: o.points.iter().map(|&p| Vec2::from(p)).collect(),
        };
        self.outlines.iter().map(one).collect()
    }

    fn visible(&self) -> Vec<VisibleSections> {
        let one = |(section, s): &(u32, Sections)| VisibleSections {
            section: *section,
            visible: s.list.iter().map(|&x| u32::from(x)).collect(),
        };
        self.lists.iter().map(one).collect()
    }
}

/// The outlines and visible lists of track file `track` (`TRACKS/<R>.BUN`; `bytes`: the file as the game read it): from
/// the open file when the mounted base set holds it, else parsed from the original's bytes. The detail limit is the
/// file's own word either way.
pub fn track_visibility(track: &Path, bytes: &[u8]) -> Result<Visibility, String> {
    match ri::open(track, FOLDER, REST, parse_text) {
        Some(r) => Ok(Visibility {
            boundaries: r.boundaries(),
            lists: r.visible(),
            detail_limit: original::detail_limit(bytes),
        }),
        None => Visibility::parse(bytes).map_err(|e| format!("{e:#}")),
    }
}

pub mod merge;
#[cfg(test)]
mod tests;
