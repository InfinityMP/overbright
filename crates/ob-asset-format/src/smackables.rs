//! The knock-over props as open files: kind `smackables` (docs/modding/asset-format/world.md §3.4.5, §3.5).
//!
//! | Original chunks (file) | Item | Schema |
//! |---|---|---|
//! | `0x34026` prop kinds, `0x34107` scenery links, `0x34108` scenery groups of `TRACKS/<R>.BUN` | `world/<R>/smackables.toml` | `ob.smackables/1.0` |
//! | every `0x34027` prop pack of `TRACKS/STREAM<R>.BUN` | `world/<R>/props.toml` | `ob.props/1.0` |
//!
//! Every byte is a field of the text or derived (counts, list links, the alignment fill, a group's entry size); an
//! item is written only when all of its file's chunks come back byte for byte ([`crate::region_items`]). The game
//! reads them through [`track_props`] and [`OpenProps`]: the open items when the mounted base set holds them and the
//! file was not replaced in the game folder, else the original's bytes.

use crate::region_items::{self as ri, Last, Part, Raw, RegionKind, hex32, missing};
use crate::roads_text::{self as rt, Tab};
use crate::text;
use crate::{Refusal, Rule};
use glam::{Mat3, Mat4, Vec3};
use ob_formats::formats::bundle::{self, Chunk};
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::smackable::{parse_infos, parse_instances, parse_scenery_groups, parse_scenery_links};
use ob_formats::formats::smackable_data::{
    MATERIALS, OBJECT_INFOS, OBJECT_INSTANCES, ObjectInfo, ObjectInstance, SCENERY_GROUPS, SCENERY_LINKS, SceneryGroup,
    SceneryLink,
};
use std::collections::HashMap;
use std::path::Path;

/// The folder of the engine's reader the items are served under ([`ob_core::game_fs::items_of`]).
pub const FOLDER: &str = "smackables";
/// What the layer names the items: the upper-case file names.
pub const TRACK_REST: &str = "SMACKABLES.TOML";
pub const PROPS_REST: &str = "PROPS.TOML";

const KIND: usize = 0x100;
const PROP: usize = 0x70;
const KIND_NAME: usize = 24;
const GROUP_NAME: usize = 32;
/// The most records a text may hold (a link and a prop are named by a u16).
const MAX_ROWS: usize = 65536;
const ONE: u32 = 0x3F80_0000;

pub(crate) static SMACKABLES: RegionKind = RegionKind {
    name: "smackables",
    epoch: 7,
    ids: &[OBJECT_INFOS, OBJECT_INSTANCES, SCENERY_LINKS, SCENERY_GROUPS],
    parts: &[
        Part {
            file: "smackables.toml",
            rest: TRACK_REST,
            stream: false,
            container: 0,
            ids: &[OBJECT_INFOS, SCENERY_LINKS, SCENERY_GROUPS],
            text: track_text_of,
            encode: encode_track,
            original_model: |c| {
                let mut t = TrackProps::default();
                c.iter().for_each(|r| t.add(r.chunk()));
                format!("{t:?}")
            },
            open_model: |s| Ok(format!("{:?}", parse_track_text(s)?.engine())),
        },
        Part {
            file: "props.toml",
            rest: PROPS_REST,
            stream: true,
            container: 0,
            ids: &[OBJECT_INSTANCES],
            text: |c| Some(props_text(&c.iter().map(parse_pack).collect::<Option<Vec<_>>>()?)),
            encode: encode_props,
            original_model: |c| format!("{:?}", c.iter().map(|r| parse_instances(r.chunk())).collect::<Vec<_>>()),
            open_model: |s| Ok(format!("{:?}", parse_props_text(s)?.iter().map(PackRec::engine).collect::<Vec<_>>())),
        },
    ],
};

// ============================================================================================================
// The track file: prop kinds, scenery links, scenery groups
// ============================================================================================================

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KindRec {
    name: String,
    mass: f32,
    inertia: [f32; 16],
    yaw_factor: f32,
    key: u32,
    u_0x84: u32,
    effects: u32,
    u_0x8c: u32,
    linked: [u32; 4],
    centre_of_mass: [f32; 3],
    u_0xc0: u32,
    break_impulse: f32,
    restitution: f32,
    u_0xd4: u32,
    material: u32,
    friction: f32,
    u_0xf0: [u8; 16],
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LinkRec {
    scenery: i16,
    index: i16,
    instance_flags: u16,
    kind: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GroupRec {
    name: String,
    hash: u32,
    on: u32,
    members: Vec<u16>,
    /// The 0 or 2 bytes up to the 4-byte end.
    tail: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TrackRec {
    kinds: Vec<KindRec>,
    links: Vec<LinkRec>,
    groups: Vec<GroupRec>,
}

fn parse_kind(r: &[u8]) -> Option<KindRec> {
    let pads =
        [(0, 8), (0x74, 0x80), (0x90, 0xA0), (0xBC, 0xC0), (0xC8, 0xCC), (0xD0, 0xD4), (0xD8, 0xDC), (0xE4, 0xF0)];
    if pads.iter().any(|&(a, b)| !ri::zero(&r[a..b])) || (0..3).any(|i| rt::u32_at(r, 0x24 + 4 * i) != ONE) {
        return None;
    }
    Some(KindRec {
        name: ri::name_at(&r[8..8 + KIND_NAME])?,
        mass: rt::f32_at(r, 0x20),
        inertia: ri::floats_at(r, 0x30),
        yaw_factor: rt::f32_at(r, 0x70),
        key: rt::u32_at(r, 0x80),
        u_0x84: rt::u32_at(r, 0x84),
        effects: rt::u32_at(r, 0x88),
        u_0x8c: rt::u32_at(r, 0x8C),
        linked: std::array::from_fn(|i| rt::u32_at(r, 0xA0 + 4 * i)),
        centre_of_mass: ri::floats_at(r, 0xB0),
        u_0xc0: rt::u32_at(r, 0xC0),
        break_impulse: rt::f32_at(r, 0xC4),
        restitution: rt::f32_at(r, 0xCC),
        u_0xd4: rt::u32_at(r, 0xD4),
        material: rt::u32_at(r, 0xDC),
        friction: rt::f32_at(r, 0xE0),
        u_0xf0: r[0xF0..0x100].try_into().ok()?,
    })
}

fn put_kind(k: &KindRec, o: &mut Vec<u8>) {
    let pad = |o: &mut Vec<u8>, n: usize| o.resize(o.len() + n, 0);
    pad(o, 8);
    ri::put_name(o, &k.name, KIND_NAME);
    ri::put_floats(o, &[k.mass, 1.0, 1.0, 1.0]);
    ri::put_floats(o, &k.inertia);
    rt::put_f32(o, k.yaw_factor);
    pad(o, 12);
    [k.key, k.u_0x84, k.effects, k.u_0x8c].iter().for_each(|&x| rt::put_u32(o, x));
    pad(o, 16);
    k.linked.iter().for_each(|&x| rt::put_u32(o, x));
    ri::put_floats(o, &k.centre_of_mass);
    pad(o, 4);
    rt::put_u32(o, k.u_0xc0);
    rt::put_f32(o, k.break_impulse);
    pad(o, 4);
    rt::put_f32(o, k.restitution);
    pad(o, 4);
    rt::put_u32(o, k.u_0xd4);
    pad(o, 4);
    rt::put_u32(o, k.material);
    rt::put_f32(o, k.friction);
    pad(o, 12);
    o.extend_from_slice(&k.u_0xf0);
}

fn parse_groups(b: &[u8]) -> Option<Vec<GroupRec>> {
    let (mut v, mut at) = (Vec::new(), 0);
    while at < b.len() {
        let h = b.get(at..at + 0x34)?;
        let count = rt::u32_at(h, 0x30) as usize;
        if count > MAX_ROWS || (rt::u32_at(h, 0), rt::u32_at(h, 4)) != (11, 11) {
            return None;
        }
        let size = (count * 2 + 0x37) & !3;
        let r = b.get(at..at + size)?;
        v.push(GroupRec {
            name: ri::name_at(&h[8..8 + GROUP_NAME])?,
            hash: rt::u32_at(h, 0x28),
            on: rt::u32_at(h, 0x2C),
            members: (0..count).map(|i| rt::u16_at(r, 0x34 + 2 * i)).collect(),
            tail: r[0x34 + 2 * count..].to_vec(),
        });
        at += size;
    }
    Some(v)
}

fn put_group(g: &GroupRec, o: &mut Vec<u8>) {
    rt::put_u32(o, 11);
    rt::put_u32(o, 11);
    ri::put_name(o, &g.name, GROUP_NAME);
    rt::put_u32(o, g.hash);
    rt::put_u32(o, g.on);
    rt::put_u32(o, g.members.len() as u32);
    g.members.iter().for_each(|&m| rt::put_u16(o, m));
    o.extend_from_slice(&g.tail);
}

/// The track file's three chunks, each exactly once.
fn track_text_of(chunks: &[Raw]) -> Option<String> {
    let one = |id: u32| {
        let mut f = chunks.iter().filter(|c| c.id == id);
        f.next().filter(|_| f.next().is_none())
    };
    let (kinds, links, groups) = (one(OBJECT_INFOS)?.aligned()?, one(SCENERY_LINKS)?.body, one(SCENERY_GROUPS)?.body);
    if kinds.len() % KIND != 0 || links.len() % 8 != 0 || links.chunks_exact(8).any(|r| r[7] != 0) {
        return None;
    }
    let rec = TrackRec {
        kinds: kinds.chunks_exact(KIND).map(parse_kind).collect::<Option<_>>()?,
        links: links
            .chunks_exact(8)
            .map(|r| LinkRec {
                scenery: rt::u16_at(r, 0) as i16,
                index: rt::u16_at(r, 2) as i16,
                instance_flags: rt::u16_at(r, 4),
                kind: r[6],
            })
            .collect(),
        groups: parse_groups(groups)?,
    };
    Some(track_text(&rec))
}

fn encode_track(src: &str, id: u32, k: usize, at: u64, out: &mut Vec<u8>) -> Result<(), Refusal> {
    static LAST: Last<TrackRec> = Last::new();
    let t = LAST.read(src, parse_track_text)?;
    if k != 0 {
        return Err(Refusal::new(Rule::Conv6, format!("the file holds one chunk 0x{id:08X}, not a number {k}")));
    }
    let mut b = Vec::new();
    match id {
        OBJECT_INFOS => {
            t.kinds.iter().for_each(|x| put_kind(x, &mut b));
            ri::put_aligned(id, at, &b, out);
        }
        SCENERY_LINKS => {
            for l in &t.links {
                rt::put_u16(&mut b, l.scenery as u16);
                rt::put_u16(&mut b, l.index as u16);
                rt::put_u16(&mut b, l.instance_flags);
                b.extend_from_slice(&[l.kind, 0]);
            }
            ri::put_chunk(id, &b, out);
        }
        _ => {
            t.groups.iter().for_each(|x| put_group(x, &mut b));
            ri::put_chunk(id, &b, out);
        }
    }
    Ok(())
}

/// The hash as one of `names` when it is the hash of one, else as `0x…`.
fn named<'a>(h: u32, names: impl IntoIterator<Item = &'a str>) -> String {
    let plain = |n: &str| !n.starts_with("0x") && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    match names.into_iter().find(|n| bin_hash(n) == h && plain(n)) {
        Some(n) => text::toml_string(n),
        None => hex32(h),
    }
}

fn track_text(t: &TrackRec) -> String {
    let mut o = String::new();
    rt::line(&mut o, format_args!("schema = \"ob.smackables/1.0\""));
    o.push_str("link = [\n");
    for l in &t.links {
        rt::line(
            &mut o,
            format_args!(
                "  {{ scenery = {}, index = {}, instance_flags = 0x{:04X}, kind = {} }},",
                l.scenery, l.index, l.instance_flags, l.kind
            ),
        );
    }
    o.push_str("]\n");
    // Lists without an entry are written empty: the keys are required.
    if t.kinds.is_empty() {
        o.push_str("kind = []\n");
    }
    if t.groups.is_empty() {
        o.push_str("group = []\n");
    }
    for k in &t.kinds {
        o.push_str("\n[[kind]]\n");
        rt::line(&mut o, format_args!("name = {}", text::toml_string(&k.name)));
        if k.key != bin_hash(&k.name) {
            rt::line(&mut o, format_args!("key = {}", hex32(k.key)));
        }
        rt::line(&mut o, format_args!("mass_tonne = {}", rt::f(k.mass)));
        rt::line(&mut o, format_args!("inertia = {}", rt::vec(&k.inertia)));
        if k.yaw_factor.to_bits() != ONE {
            rt::line(&mut o, format_args!("yaw_factor = {}", rt::f(k.yaw_factor)));
        }
        rt::line(&mut o, format_args!("centre_of_mass = {}", rt::vec(&k.centre_of_mass)));
        rt::line(&mut o, format_args!("break_impulse = {}", rt::f(k.break_impulse)));
        rt::line(&mut o, format_args!("restitution = {}", rt::f(k.restitution)));
        rt::line(&mut o, format_args!("friction = {}", rt::f(k.friction)));
        rt::line(&mut o, format_args!("material = {}", named(k.material, MATERIALS)));
        if k.effects != 0 {
            rt::line(&mut o, format_args!("effects = {}", hex32(k.effects)));
        }
        if k.linked != [0; 4] {
            let l: Vec<String> = k.linked.iter().map(|&h| named(h, t.kinds.iter().map(|x| x.name.as_str()))).collect();
            rt::line(&mut o, format_args!("linked = [{}]", l.join(", ")));
        }
        for (key, v) in [("u_0x84", k.u_0x84), ("u_0x8c", k.u_0x8c), ("u_0xc0", k.u_0xc0)] {
            if v != 0 {
                rt::line(&mut o, format_args!("{key} = 0x{v:08X}"));
            }
        }
        if k.u_0xd4 != 0 {
            rt::line(&mut o, format_args!("u_0xd4 = {}", hex32(k.u_0xd4)));
        }
        if k.u_0xf0 != [0; 16] {
            rt::line(&mut o, format_args!("u_0xf0 = \"hex:{}\"", crate::import::hex(&k.u_0xf0)));
        }
    }
    for g in &t.groups {
        o.push_str("\n[[group]]\n");
        rt::line(&mut o, format_args!("name = {}", text::toml_string(&g.name)));
        if g.hash != bin_hash(&g.name) {
            rt::line(&mut o, format_args!("hash = {}", hex32(g.hash)));
        }
        if g.on != 0 {
            rt::line(&mut o, format_args!("on = {}", g.on));
        }
        let m: Vec<String> = g.members.iter().map(u16::to_string).collect();
        rt::line(&mut o, format_args!("members = [{}]", m.join(", ")));
        if !ri::zero(&g.tail) {
            rt::line(&mut o, format_args!("u_tail = \"hex:{}\"", crate::import::hex(&g.tail)));
        }
    }
    o
}

fn parse_kind_table(k: &toml::Table) -> Result<KindRec, Refusal> {
    let mut t = Tab::new(k, "prop kind");
    let name = ri::name_field(&mut t, "prop kind", KIND_NAME)?;
    let r = KindRec {
        key: t.name("key")?.unwrap_or_else(|| bin_hash(&name)),
        name,
        mass: t.f32("mass_tonne", None)?,
        inertia: t.floats("inertia", None)?,
        yaw_factor: t.f32("yaw_factor", Some(1.0))?,
        u_0x84: ri::u32_field(&mut t, "u_0x84", Some(0))?,
        effects: t.name("effects")?.unwrap_or(0),
        u_0x8c: ri::u32_field(&mut t, "u_0x8c", Some(0))?,
        linked: if t.has("linked") { ri::hashes_field(&mut t, "prop kind", "linked")? } else { [0; 4] },
        centre_of_mass: t.floats("centre_of_mass", None)?,
        u_0xc0: ri::u32_field(&mut t, "u_0xc0", Some(0))?,
        break_impulse: t.f32("break_impulse", None)?,
        restitution: t.f32("restitution", None)?,
        u_0xd4: t.name("u_0xd4")?.unwrap_or(0),
        material: ri::hash_field(&mut t, "prop kind", "material")?,
        friction: t.f32("friction", None)?,
        u_0xf0: t.hex("u_0xf0", 16)?.and_then(|b| b.try_into().ok()).unwrap_or([0; 16]),
    };
    t.finish()?;
    Ok(r)
}

pub(crate) fn parse_track_text(src: &str) -> Result<TrackRec, Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "smackables", major: 1, minor: 0 }])?;
    let mut tab = Tab::new(&doc, "smackables file");
    tab.str("schema")?;
    if let Some(key) = ["link", "kind", "group"].into_iter().find(|k| !tab.has(k)) {
        return Err(missing("smackables file", key));
    }
    let mut rec = TrackRec::default();
    for l in tab.tables("link", MAX_ROWS)? {
        let mut t = Tab::new(l, "scenery link");
        rec.links.push(LinkRec {
            scenery: t.int("scenery", -32768, 32767, None)? as i16,
            index: t.int("index", -32768, 32767, None)? as i16,
            instance_flags: t.int("instance_flags", 0, 65535, None)? as u16,
            kind: t.int("kind", 0, 255, None)? as u8,
        });
        t.finish()?;
    }
    for k in tab.tables("kind", MAX_ROWS)? {
        rec.kinds.push(parse_kind_table(k)?);
    }
    for g in tab.tables("group", MAX_ROWS)? {
        let mut t = Tab::new(g, "scenery group");
        let name = ri::name_field(&mut t, "scenery group", GROUP_NAME)?;
        let hash = t.name("hash")?.unwrap_or_else(|| bin_hash(&name));
        let on = ri::u32_field(&mut t, "on", Some(0))?;
        let members = t
            .array("members", MAX_ROWS)?
            .ok_or_else(|| missing("scenery group", "members"))?
            .iter()
            .map(|v| rt::int_value(v, 0, 65535).map(|x| x as u16))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|m| Refusal::new(Rule::Conv6, format!("scenery group: {m}")).in_field("members"))?;
        let n = ((members.len() * 2 + 0x37) & !3) - 0x34 - 2 * members.len();
        let tail = t.hex("u_tail", n)?.unwrap_or_else(|| vec![0; n]);
        t.finish()?;
        rec.groups.push(GroupRec { name, hash, on, members, tail });
    }
    tab.finish()?;
    Ok(rec)
}

/// What the game takes from the track file: the prop kinds, the scenery links and the scenery groups.
#[derive(Clone, Debug, Default)]
pub struct TrackProps {
    pub infos: Vec<ObjectInfo>,
    pub links: Vec<SceneryLink>,
    pub groups: Vec<SceneryGroup>,
}

impl TrackProps {
    /// The original's chunk as the engine reads it (a later link or group table replaces an earlier one).
    fn add(&mut self, c: Chunk) {
        match c.id {
            OBJECT_INFOS => self.infos.extend(parse_infos(c)),
            SCENERY_LINKS => self.links = parse_scenery_links(c),
            SCENERY_GROUPS => self.groups = parse_scenery_groups(c),
            _ => {}
        }
    }
}

impl TrackRec {
    fn engine(&self) -> TrackProps {
        let info = |k: &KindRec| {
            let i = &k.inertia;
            ObjectInfo {
                name: k.name.clone(),
                key: k.key,
                mass: k.mass,
                inertia: Mat3::from_cols_array(&[i[0], i[1], i[2], i[4], i[5], i[6], i[8], i[9], i[10]]),
                centre_of_mass: Vec3::from(k.centre_of_mass),
                life: f32::from_bits(k.u_0xc0),
                break_impulse: k.break_impulse,
                // The engine's clamps (0x5B1550), as the parser applies them.
                restitution: k.restitution.min(0.005),
                friction: k.friction.max(0.3),
                material: MATERIALS.iter().position(|m| bin_hash(m) == k.material).unwrap_or(0),
                effects: k.effects,
            }
        };
        let link = |l: &LinkRec| SceneryLink {
            section: l.scenery,
            instance: l.index,
            flags: l.instance_flags as u8,
            kind: l.kind,
            instance_flags: l.instance_flags,
        };
        let group = |g: &GroupRec| SceneryGroup {
            name: g.name.clone(),
            hash: g.hash,
            on: g.on != 0,
            members: g.members.clone(),
        };
        TrackProps {
            infos: self.kinds.iter().map(info).collect(),
            links: self.links.iter().map(link).collect(),
            groups: self.groups.iter().map(group).collect(),
        }
    }
}

// ============================================================================================================
// The stream file: the prop packs
// ============================================================================================================

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PropRec {
    kind: u32,
    link: u16,
    solid: u32,
    bbox_min: [f32; 3],
    bbox_max: [f32; 3],
    transform: [f32; 16],
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PackRec {
    section: i16,
    first_bit: i16,
    props: Vec<PropRec>,
}

fn parse_pack(c: &Raw) -> Option<PackRec> {
    let b = c.aligned()?;
    let (h, rows) = (b.get(..0x10)?, b.get(0x10..)?);
    let count = usize::from(rt::u16_at(h, 0xC));
    if (rt::u32_at(h, 0), rt::u32_at(h, 4), rt::u16_at(h, 0xE)) != (11, 11, 0) || rows.len() != PROP * count {
        return None;
    }
    let prop = |r: &[u8]| {
        [(6, 8), (0xC, 0x10), (0x1C, 0x20), (0x2C, 0x30)].iter().all(|&(a, b)| ri::zero(&r[a..b])).then(|| PropRec {
            kind: rt::u32_at(r, 0),
            link: rt::u16_at(r, 4),
            solid: rt::u32_at(r, 8),
            bbox_min: ri::floats_at(r, 0x10),
            bbox_max: ri::floats_at(r, 0x20),
            transform: ri::floats_at(r, 0x30),
        })
    };
    Some(PackRec {
        section: rt::u16_at(h, 8) as i16,
        first_bit: rt::u16_at(h, 0xA) as i16,
        props: rows.chunks_exact(PROP).map(prop).collect::<Option<_>>()?,
    })
}

fn encode_props(src: &str, id: u32, k: usize, at: u64, out: &mut Vec<u8>) -> Result<(), Refusal> {
    static LAST: Last<Vec<PackRec>> = Last::new();
    let packs = LAST.read(src, parse_props_text)?;
    let p = packs.get(k).ok_or_else(|| Refusal::new(Rule::Conv5, format!("no pack {k}")).in_field("pack"))?;
    let mut b = Vec::with_capacity(0x10 + PROP * p.props.len());
    rt::put_u32(&mut b, 11);
    rt::put_u32(&mut b, 11);
    rt::put_u16(&mut b, p.section as u16);
    rt::put_u16(&mut b, p.first_bit as u16);
    rt::put_u32(&mut b, p.props.len() as u32);
    for x in &p.props {
        rt::put_u32(&mut b, x.kind);
        rt::put_u32(&mut b, u32::from(x.link));
        rt::put_u32(&mut b, x.solid);
        rt::put_u32(&mut b, 0);
        ri::put_floats(&mut b, &x.bbox_min);
        rt::put_u32(&mut b, 0);
        ri::put_floats(&mut b, &x.bbox_max);
        rt::put_u32(&mut b, 0);
        ri::put_floats(&mut b, &x.transform);
    }
    ri::put_aligned(id, at, &b, out);
    Ok(())
}

fn props_text(packs: &[PackRec]) -> String {
    let mut o = String::new();
    rt::line(&mut o, format_args!("schema = \"ob.props/1.0\""));
    for p in packs {
        o.push_str("\n[[pack]]\n");
        rt::line(&mut o, format_args!("section = {}", p.section));
        rt::line(&mut o, format_args!("first_bit = {}", p.first_bit));
        for x in &p.props {
            o.push_str("\n[[pack.prop]]\n");
            rt::line(&mut o, format_args!("kind = {}", hex32(x.kind)));
            rt::line(&mut o, format_args!("link = {}", x.link));
            rt::line(&mut o, format_args!("solid = {}", hex32(x.solid)));
            rt::line(&mut o, format_args!("bbox_min = {}", rt::vec(&x.bbox_min)));
            rt::line(&mut o, format_args!("bbox_max = {}", rt::vec(&x.bbox_max)));
            rt::line(&mut o, format_args!("transform = {}", rt::vec(&x.transform)));
        }
    }
    o
}

pub(crate) fn parse_props_text(src: &str) -> Result<Vec<PackRec>, Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "props", major: 1, minor: 0 }])?;
    let mut tab = Tab::new(&doc, "props file");
    tab.str("schema")?;
    let mut out = Vec::new();
    for p in tab.tables("pack", MAX_ROWS)? {
        let mut t = Tab::new(p, "prop pack");
        let section = t.int("section", -32768, 32767, None)? as i16;
        let first_bit = t.int("first_bit", -32768, 32767, None)? as i16;
        let mut props = Vec::new();
        for x in t.tables("prop", MAX_ROWS - 1)? {
            let mut t = Tab::new(x, "prop");
            props.push(PropRec {
                kind: ri::hash_field(&mut t, "prop", "kind")?,
                link: t.int("link", 0, 65535, None)? as u16,
                solid: ri::hash_field(&mut t, "prop", "solid")?,
                bbox_min: t.floats("bbox_min", None)?,
                bbox_max: t.floats("bbox_max", None)?,
                transform: t.floats("transform", None)?,
            });
            t.finish()?;
        }
        t.finish()?;
        out.push(PackRec { section, first_bit, props });
    }
    tab.finish()?;
    Ok(out)
}

impl PackRec {
    /// What [`parse_instances`] makes of the chunk.
    fn engine(&self) -> Vec<ObjectInstance> {
        let one = |p: &PropRec| ObjectInstance {
            info_key: p.kind,
            scenery: p.link,
            bbox_min: Vec3::from(p.bbox_min),
            bbox_max: Vec3::from(p.bbox_max),
            transform: Mat4::from_cols_array(&p.transform),
        };
        self.props.iter().map(one).collect()
    }
}

// ============================================================================================================
// The game's reader
// ============================================================================================================

/// The prop kinds, scenery links and scenery groups of track file `track` (`TRACKS/<R>.BUN`; `bytes`: the file as the
/// game read it): from the open file when the mounted base set holds it, else parsed from the original's bytes.
pub fn track_props(track: &Path, bytes: &[u8]) -> TrackProps {
    if let Some(t) = ri::open(track, FOLDER, TRACK_REST, parse_track_text) {
        return t.engine();
    }
    let mut t = TrackProps::default();
    bundle::walk(bundle::chunks(bytes, 0), &mut |c| t.add(c));
    t
}

/// The prop packs of a stream file as the game reads them: the open packs by the body offset (`Chunk::offset`) of the
/// chunk they replace, or nothing (the original's chunks are parsed).
#[derive(Default)]
pub struct OpenProps(HashMap<usize, Vec<ObjectInstance>>);

impl OpenProps {
    /// The open packs of `stream` (`bytes`: the file as the game read it); empty when the set holds none or the item
    /// does not match the file's packs.
    pub fn of(stream: &Path, bytes: &[u8]) -> OpenProps {
        let Some(packs) = ri::open(stream, FOLDER, PROPS_REST, parse_props_text) else { return OpenProps::default() };
        let chunks = ri::chunks_of(bytes, &[OBJECT_INSTANCES]);
        if chunks.len() != packs.len() {
            log::warn!(
                "{}: the open props file does not match the file's prop packs; the original is read",
                stream.display()
            );
            return OpenProps::default();
        }
        OpenProps(chunks.iter().map(|c| c.at as usize + 8).zip(packs.iter().map(PackRec::engine)).collect())
    }

    /// The props of `chunk` (a `0x34027` chunk of the stream file).
    pub fn instances(&self, chunk: Chunk) -> Vec<ObjectInstance> {
        self.0.get(&chunk.offset).cloned().unwrap_or_else(|| parse_instances(chunk))
    }
}

#[cfg(test)]
mod tests;
