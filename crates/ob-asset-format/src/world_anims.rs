//! The world animations' entities and instances as open files: kind `world-anims` (docs/modding/asset-format/world.md
//! §3.6). Every `0x37080` (entity) and `0x37090` (instance) chunk of `TRACKS/<R>.BUN` is one record of
//! `world/<R>/anims.toml` (`ob.world-anims/1.0`), in file order per list; a region without any has no file. The
//! animations they name are the track file's banks (`0xE34010`, the `anim-banks` kind: [`crate::anim`]).
//!
//! Every byte is a field of the text or derived; the item is written only when all of the file's chunks come back
//! byte for byte ([`crate::region_items`]). The game reads it through [`world_animations`].

use crate::region_items::{self as ri, Last, Part, Raw, RegionKind, hex32, hex32s, missing};
use crate::roads_text::{self as rt, Tab};
use crate::text;
use crate::{Refusal, Rule};
use glam::Mat4;
use ob_formats::formats::bundle;
use ob_formats::formats::world_anim_data::{BANK, ENTITY, Entity, INSTANCE, Instance, WorldAnimations};
use std::path::Path;

/// The folder of the engine's reader the item is served under ([`ob_core::game_fs::items_of`]).
pub const FOLDER: &str = "world-anims";
/// What the layer names the item.
pub const REST: &str = "ANIMS.TOML";

const MAX_ROWS: usize = 65536;
/// The constant at instance +0x3E.
const INSTANCE_CONST: u16 = 0x6969;

pub(crate) static WORLD_ANIMS: RegionKind = RegionKind {
    name: "world-anims",
    epoch: 7,
    ids: &[ENTITY, INSTANCE],
    parts: &[Part {
        file: "anims.toml",
        rest: REST,
        stream: false,
        container: 0,
        ids: &[ENTITY, INSTANCE],
        text: text_of,
        encode,
        original_model: |c| {
            let mut w = WorldAnimations::default();
            c.iter().for_each(|r| w.add(r.chunk()));
            format!("{:?}\n{:?}", w.entities, w.instances)
        },
        open_model: |s| {
            let a = parse_text(s)?;
            Ok(format!("{:?}\n{:?}", a.engine_entities(), a.engine_instances()))
        },
    }],
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EntityRec {
    hash: u32,
    parent: u32,
    solid: u32,
    tree: u32,
    animation: u32,
    u_0x28: u32,
    rest: [f32; 16],
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct InstanceRec {
    id: u32,
    tree: u32,
    u_0x08: u32,
    flags: u32,
    speed: f32,
    delay: [f32; 2],
    range: [u16; 2],
    keys: [u32; 2],
    range_flag: u32,
    window: [u8; 4],
    hold: u16,
    transform: [f32; 16],
    bbox_min: [f32; 3],
    bbox_max: [f32; 3],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Anims {
    entities: Vec<EntityRec>,
    instances: Vec<InstanceRec>,
}

fn parse_entity(c: &Raw) -> Option<EntityRec> {
    let r = c.aligned().filter(|r| r.len() == 0x70)?;
    (rt::u32_at(r, 0) == 11 && ri::zero(&r[0x10..0x20]) && ri::zero(&r[0x2C..0x30])).then(|| EntityRec {
        hash: rt::u32_at(r, 4),
        parent: rt::u32_at(r, 8),
        solid: rt::u32_at(r, 0xC),
        tree: rt::u32_at(r, 0x20),
        animation: rt::u32_at(r, 0x24),
        u_0x28: rt::u32_at(r, 0x28),
        rest: ri::floats_at(r, 0x30),
    })
}

fn parse_instance(c: &Raw) -> Option<InstanceRec> {
    let r = c.aligned().filter(|r| r.len() == 0xA0)?;
    let pads = [(0x28, 0x30), (0x34, 0x38), (0x8C, 0x90), (0x9C, 0xA0)];
    if pads.iter().any(|&(a, b)| !ri::zero(&r[a..b])) || rt::u16_at(r, 0x3E) != INSTANCE_CONST {
        return None;
    }
    Some(InstanceRec {
        id: rt::u32_at(r, 0),
        tree: rt::u32_at(r, 4),
        u_0x08: rt::u32_at(r, 8),
        flags: rt::u32_at(r, 0xC),
        speed: rt::f32_at(r, 0x10),
        delay: ri::floats_at(r, 0x14),
        range: [rt::u16_at(r, 0x1C), rt::u16_at(r, 0x1E)],
        keys: [rt::u32_at(r, 0x20), rt::u32_at(r, 0x24)],
        range_flag: rt::u32_at(r, 0x30),
        window: [r[0x38], r[0x39], r[0x3A], r[0x3B]],
        hold: rt::u16_at(r, 0x3C),
        transform: ri::floats_at(r, 0x40),
        bbox_min: ri::floats_at(r, 0x80),
        bbox_max: ri::floats_at(r, 0x90),
    })
}

fn text_of(chunks: &[Raw]) -> Option<String> {
    let mut a = Anims::default();
    for c in chunks {
        match c.id {
            ENTITY => a.entities.push(parse_entity(c)?),
            _ => a.instances.push(parse_instance(c)?),
        }
    }
    Some(to_text(&a))
}

fn encode(src: &str, id: u32, k: usize, at: u64, out: &mut Vec<u8>) -> Result<(), Refusal> {
    static LAST: Last<Anims> = Last::new();
    let a = LAST.read(src, parse_text)?;
    let mut b = Vec::with_capacity(0xA0);
    let none = |key: &str| Refusal::new(Rule::Conv5, format!("no {key} {k}")).in_field(key);
    if id == ENTITY {
        let e = a.entities.get(k).ok_or_else(|| none("entity"))?;
        [11, e.hash, e.parent, e.solid, 0, 0, 0, 0, e.tree, e.animation, e.u_0x28, 0]
            .iter()
            .for_each(|&x| rt::put_u32(&mut b, x));
        ri::put_floats(&mut b, &e.rest);
    } else {
        let i = a.instances.get(k).ok_or_else(|| none("instance"))?;
        [i.id, i.tree, i.u_0x08, i.flags].iter().for_each(|&x| rt::put_u32(&mut b, x));
        ri::put_floats(&mut b, &[i.speed, i.delay[0], i.delay[1]]);
        i.range.iter().for_each(|&x| rt::put_u16(&mut b, x));
        [i.keys[0], i.keys[1], 0, 0, i.range_flag, 0].iter().for_each(|&x| rt::put_u32(&mut b, x));
        b.extend_from_slice(&i.window);
        rt::put_u16(&mut b, i.hold);
        rt::put_u16(&mut b, INSTANCE_CONST);
        ri::put_floats(&mut b, &i.transform);
        ri::put_floats(&mut b, &i.bbox_min);
        rt::put_u32(&mut b, 0);
        ri::put_floats(&mut b, &i.bbox_max);
        rt::put_u32(&mut b, 0);
    }
    ri::put_aligned(id, at, &b, out);
    Ok(())
}

fn to_text(a: &Anims) -> String {
    let mut o = String::new();
    rt::line(&mut o, format_args!("schema = \"ob.world-anims/1.0\""));
    // Lists without an entry are written empty: the keys are required.
    if a.entities.is_empty() {
        o.push_str("entity = []\n");
    }
    if a.instances.is_empty() {
        o.push_str("instance = []\n");
    }
    for e in &a.entities {
        o.push_str("\n[[entity]]\n");
        for (key, h) in
            [("hash", e.hash), ("parent", e.parent), ("solid", e.solid), ("tree", e.tree), ("animation", e.animation)]
        {
            rt::line(&mut o, format_args!("{key} = {}", hex32(h)));
        }
        if e.u_0x28 != 0 {
            rt::line(&mut o, format_args!("u_0x28 = 0x{:08X}", e.u_0x28));
        }
        rt::line(&mut o, format_args!("rest = {}", rt::vec(&e.rest)));
    }
    for i in &a.instances {
        o.push_str("\n[[instance]]\n");
        rt::line(&mut o, format_args!("id = {}", i.id));
        rt::line(&mut o, format_args!("tree = {}", hex32(i.tree)));
        if i.u_0x08 != 0 {
            rt::line(&mut o, format_args!("u_0x08 = {}", i.u_0x08));
        }
        rt::line(&mut o, format_args!("flags = 0x{:X}", i.flags));
        rt::line(&mut o, format_args!("speed = {}", rt::f(i.speed)));
        rt::line(&mut o, format_args!("delay_s = {}", rt::vec(&i.delay)));
        rt::line(&mut o, format_args!("range = {:?}", i.range));
        rt::line(&mut o, format_args!("keys = {}", hex32s(&i.keys)));
        if i.range_flag != 0 {
            rt::line(&mut o, format_args!("range_flag = {}", i.range_flag));
        }
        rt::line(&mut o, format_args!("window = {:?}", i.window));
        rt::line(&mut o, format_args!("hold = {}", i.hold));
        rt::line(&mut o, format_args!("transform = {}", rt::vec(&i.transform)));
        rt::line(&mut o, format_args!("bbox_min = {}", rt::vec(&i.bbox_min)));
        rt::line(&mut o, format_args!("bbox_max = {}", rt::vec(&i.bbox_max)));
    }
    o
}

pub(crate) fn parse_text(src: &str) -> Result<Anims, Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "world-anims", major: 1, minor: 0 }])?;
    let mut tab = Tab::new(&doc, "anims file");
    tab.str("schema")?;
    if let Some(key) = ["entity", "instance"].into_iter().find(|k| !tab.has(k)) {
        return Err(missing("anims file", key));
    }
    let mut a = Anims::default();
    for e in tab.tables("entity", MAX_ROWS)? {
        let mut t = Tab::new(e, "entity");
        a.entities.push(EntityRec {
            hash: ri::hash_field(&mut t, "entity", "hash")?,
            parent: ri::hash_field(&mut t, "entity", "parent")?,
            solid: ri::hash_field(&mut t, "entity", "solid")?,
            tree: ri::hash_field(&mut t, "entity", "tree")?,
            animation: ri::hash_field(&mut t, "entity", "animation")?,
            u_0x28: ri::u32_field(&mut t, "u_0x28", Some(0))?,
            rest: t.floats("rest", None)?,
        });
        t.finish()?;
    }
    for i in tab.tables("instance", MAX_ROWS)? {
        let mut t = Tab::new(i, "instance");
        a.instances.push(InstanceRec {
            id: ri::u32_field(&mut t, "id", None)?,
            tree: ri::hash_field(&mut t, "instance", "tree")?,
            u_0x08: ri::u32_field(&mut t, "u_0x08", Some(0))?,
            flags: ri::u32_field(&mut t, "flags", None)?,
            speed: t.f32("speed", None)?,
            delay: t.floats("delay_s", None)?,
            range: t.ints("range", 0, 65535, None)?.map(|v| v as u16),
            keys: ri::hashes_field(&mut t, "instance", "keys")?,
            range_flag: ri::u32_field(&mut t, "range_flag", Some(0))?,
            window: t.ints("window", 0, 255, None)?.map(|v| v as u8),
            hold: t.int("hold", 0, 65535, None)? as u16,
            transform: t.floats("transform", None)?,
            bbox_min: t.floats("bbox_min", None)?,
            bbox_max: t.floats("bbox_max", None)?,
        });
        t.finish()?;
    }
    tab.finish()?;
    Ok(a)
}

impl Anims {
    fn engine_entities(&self) -> Vec<Entity> {
        let one = |e: &EntityRec| Entity {
            hash: e.hash,
            parent: e.parent,
            solid: e.solid,
            tree: e.tree,
            animation: e.animation,
            rest: Mat4::from_cols_array(&e.rest),
        };
        self.entities.iter().map(one).collect()
    }

    fn engine_instances(&self) -> Vec<Instance> {
        let one = |i: &InstanceRec| Instance {
            id: i.id,
            tree: i.tree,
            // 0x43A72C, as the parser applies it.
            flags: i.flags | if i.range_flag != 0 { 0x40 } else { 0 },
            keys: i.keys,
            transform: Mat4::from_cols_array(&i.transform),
            speed: i.speed,
            delay: i.delay,
            range: i.range,
            window: i.window,
            hold: i.hold,
        };
        self.instances.iter().map(one).collect()
    }
}

/// The world animations of track file `track` (`TRACKS/<R>.BUN`; `bytes`: the file as the game read it): the entities,
/// the instances and the animations from the open files when the mounted base set holds them, else from the original's
/// bytes.
pub fn world_animations(track: &Path, bytes: &[u8]) -> WorldAnimations {
    let banks = crate::anim::Objects::open(track);
    let mut w = WorldAnimations::default();
    bundle::chunks(bytes, 0).filter(|c| c.id != BANK || banks.is_none()).for_each(|c| w.add(c));
    if let Some(b) = banks {
        w.add_channels(b.channels(&|_| true));
    }
    if let Some(a) = ri::open(track, FOLDER, REST, parse_text) {
        w.entities = a.engine_entities();
        w.instances = a.engine_instances();
    }
    w
}

#[cfg(test)]
mod tests;
