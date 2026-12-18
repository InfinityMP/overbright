//! The channels a mod pack writes (`<unit>/anim/<stem>.banks.toml`, animation.md §3.3, §4.1): plain keys for a channel
//! of the game by its name, a new channel, or a channel switched off.

use crate::region_items::missing;
use crate::roads_text::{Tab, int_value, u32_at};
use crate::text::{self, Supported, toml_string};
use crate::{Refusal, Rule};
use ob_formats::formats::channel_data::Channel;
use ob_formats::formats::part_anim_data::Keys;

/// The most values one file may give (`ANI.4`, the decoder's own limit).
const MAX_VALUES: usize = 4_194_304;
const MAX_OBJECTS: usize = 4096;
/// The most values of one key (the game's own crowds have 168).
const MAX_WIDTH: usize = 1024;

/// A channel's keys, one a frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Authored {
    pub slots: Vec<u16>,
    /// The channel's frame count: the last key holds from its own frame on.
    pub frames: u16,
    pub width: usize,
    pub values: Vec<f32>,
}

/// What a pack does with a channel.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Replace(Authored),
    Add(Authored),
    Off,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelChange {
    pub name: String,
    pub change: Change,
}

/// What a consumer's channel is made of.
pub trait FromKeys {
    fn from_keys(k: &Authored) -> Self;
}

impl FromKeys for Channel {
    fn from_keys(k: &Authored) -> Channel {
        let mut frames: Vec<Vec<f32>> = k.values.chunks_exact(k.width).map(<[f32]>::to_vec).collect();
        if let Some(last) = frames.last().cloned() {
            frames.resize(usize::from(k.frames), last);
        }
        Channel { kinds: Vec::new(), slots: k.slots.clone(), frame_count: usize::from(k.frames), frames }
    }
}

impl FromKeys for Keys {
    fn from_keys(k: &Authored) -> Keys {
        Keys { width: k.width as u32, values: k.values.clone(), frames: k.frames }
    }
}

/// Whether `name` may name a channel: 1 to 127 printable ASCII characters without spaces.
pub fn valid_name(name: &str) -> bool {
    (1..=127).contains(&name.len()) && name.bytes().all(|b| (0x21..0x7F).contains(&b))
}

/// The changes of a pack's bank file, and the channels left out with the reason. `read` gives the bytes of a file next
/// to it (`values = { file = … }`).
pub fn parse_changes(
    src: &str,
    read: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<(Vec<ChannelChange>, Vec<Refusal>), Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[Supported { kind: "anim-banks", major: 1, minor: 0 }])?;
    let mut t = Tab::new(&doc, "bank file");
    t.str("schema")?;
    t.str("source")?;
    if !t.has("object") {
        return Err(missing("bank file", "object"));
    }
    let (mut out, mut bad) = (Vec::new(), Vec::new());
    let mut values = 0;
    for o in t.tables("object", MAX_OBJECTS)? {
        let mut o = Tab::new(o, "object");
        let (kind, encoding) = (o.str("kind")?, o.str("encoding")?);
        if (kind, encoding) != (Some("bank"), Some("keys")) {
            return Err(Refusal::new(Rule::Mrg3, "a pack's object is a bank written as keys").in_field("encoding"));
        }
        for c in o.tables("channel", MAX_OBJECTS)? {
            match channel(c, read, &mut values) {
                Ok(c) if out.iter().any(|x: &ChannelChange| x.name == c.name) => {
                    bad.push(Refusal::new(Rule::Conv6, format!("channel {}: in the file twice", c.name)));
                }
                Ok(c) => out.push(c),
                Err(mut r) => {
                    let name = c.get("name").and_then(|n| n.as_str()).unwrap_or("without a name");
                    r.message = format!("channel {name}: {}", r.message);
                    bad.push(r);
                }
            }
        }
        o.finish()?;
    }
    t.finish()?;
    Ok((out, bad))
}

fn channel(
    c: &toml::Table,
    read: &dyn Fn(&str) -> Option<Vec<u8>>,
    total: &mut usize,
) -> Result<ChannelChange, Refusal> {
    let mut t = Tab::new(c, "channel");
    let name = t.str("name")?.ok_or_else(|| missing("channel", "name"))?.to_string();
    if !valid_name(&name) {
        return Err(Refusal::new(Rule::Ani4, "a name is 1 to 127 printable characters without spaces"));
    }
    let (op, off) = (t.str("op")?, t.bool("disabled", false)?);
    if off {
        t.finish()?;
        return Ok(ChannelChange { name, change: Change::Off });
    }
    let bad = |why: &str| Refusal::new(Rule::Ani3, why.to_string());
    let slots = t.array("slots", MAX_WIDTH)?.ok_or_else(|| missing("channel", "slots"))?;
    let slots = slots.iter().map(|v| int_value(v, 0, 65535).map(|v| v as u16)).collect::<Result<Vec<_>, _>>();
    let slots = slots.map_err(|m| Refusal::new(Rule::Conv6, m).in_field("slots"))?;
    let width = t.int("width", 1, MAX_WIDTH as i64, Some(slots.len() as i64))? as usize;
    if width != slots.len() || width == 0 {
        return Err(bad("`slots` has one entry for each value of a key (1 to 1,024)"));
    }
    let values = match (t.array("rows", 65535)?, t.table("values")?) {
        (Some(rows), None) => {
            let mut v = Vec::with_capacity(rows.len() * width);
            for r in rows {
                let r = r.as_array().filter(|r| r.len() == width);
                let r = r.ok_or_else(|| bad("every row holds one value for each of `slots`").in_field("rows"))?;
                for x in r {
                    v.push(crate::float::read_f32(x, crate::roads_text::ANY)?);
                }
            }
            v
        }
        (None, Some(d)) => array(d, read)?,
        _ => return Err(bad("the keys are given once, as `rows` or as `values`")),
    };
    if values.is_empty() || !values.len().is_multiple_of(width) || values.len() / width > 65535 {
        return Err(bad("the values are not whole keys"));
    }
    if values.iter().any(|v| !v.is_finite()) {
        return Err(bad("a value is not a number"));
    }
    let frames = t.int("frames", 1, 65535, Some((values.len() / width) as i64))? as u16;
    // What the consumer holds: the keys, and the last one repeated to the channel's length.
    *total += values.len().max(width * usize::from(frames));
    if *total > MAX_VALUES {
        return Err(Refusal::new(Rule::Ani4, format!("the file gives more than {MAX_VALUES} values")));
    }
    let keys = Authored { slots, frames, width, values };
    t.finish()?;
    let change = match op {
        Some("replace") => Change::Replace(keys),
        Some("add") => Change::Add(keys),
        _ => return Err(Refusal::new(Rule::Mrg3, "`op` is \"replace\" or \"add\"").in_field("op")),
    };
    Ok(ChannelChange { name, change })
}

/// The floats an array descriptor (conventions.md §4.4) of layout `anim_f32` names.
fn array(d: &toml::Table, read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Vec<f32>, Refusal> {
    let mut d = Tab::new(d, "values");
    let file = d.str("file")?.ok_or_else(|| missing("values", "file"))?;
    let offset = d.int("offset", 0, 1 << 32, Some(0))? as usize;
    let count = d.int("count", 1, MAX_VALUES as i64, None)? as usize;
    let layout = d.str("layout")?;
    let digest = d.str("digest")?;
    d.finish()?;
    let bad = |why: String| Refusal::new(Rule::Ani3, why).in_field("values");
    if layout != Some("anim_f32") {
        return Err(bad("the layout is `anim_f32`".into()));
    }
    if crate::names::logical_path(file, false).is_err() || !offset.is_multiple_of(4) {
        return Err(bad(format!("{file:?} at {offset} is not a file of the pack at a multiple of 4")));
    }
    let bytes = read(file).ok_or_else(|| bad(format!("{file} does not read")))?;
    if digest.is_some_and(|d| d != crate::digest::Alg::Xxh3_128.of(&bytes).to_string()) {
        return Err(bad(format!("{file} is not the file `digest` names")));
    }
    let run = offset.checked_add(count * 4).and_then(|end| bytes.get(offset..end));
    let run = run.ok_or_else(|| bad(format!("{file} ends before {count} values at {offset}")))?;
    Ok(run.chunks_exact(4).map(|c| f32::from_bits(u32_at(c, 0))).collect())
}

/// Puts a pack's changes over `list`, a unit's channels in the order the consumer goes through them: a replaced
/// channel takes the place of the one of its name (of each, should two banks have it), a new one comes last, one
/// switched off is gone. `undecoded` names the channels of the banks the game's decoder does not read. Returns the
/// changes that could not be made.
pub fn apply<T: FromKeys>(
    list: &mut Vec<(String, T)>,
    changes: &[ChannelChange],
    undecoded: &dyn Fn(&str) -> bool,
) -> Vec<Refusal> {
    let mut bad = Vec::new();
    for c in changes {
        let there = list.iter().any(|x| x.0 == c.name);
        match &c.change {
            Change::Add(_) if there => {
                bad.push(Refusal::new(Rule::Mrg2, format!("channel {}: the game has it, use \"replace\"", c.name)));
            }
            Change::Add(k) => list.push((c.name.clone(), T::from_keys(k))),
            _ if !there => {
                let (rule, why) = if undecoded(&c.name) {
                    (Rule::Ani8, "this version does not read the bank it is in")
                } else {
                    (Rule::Mrg1, "there is no such channel")
                };
                bad.push(Refusal::new(rule, format!("channel {}: {why}", c.name)));
            }
            Change::Replace(k) => {
                list.iter_mut().filter(|x| x.0 == c.name).for_each(|x| x.1 = T::from_keys(k));
            }
            Change::Off => list.retain(|x| x.0 != c.name),
        }
    }
    bad
}

/// A bank file that replaces `name` with `keys`, to start a mod from.
pub fn write(channels: &[(String, Authored)]) -> String {
    let mut o = String::from("schema = \"ob.anim-banks/1.0\"\n\n[[object]]\nkind = \"bank\"\nencoding = \"keys\"\n");
    for (name, k) in channels {
        o.push_str(&format!(
            "\n[[object.channel]]\nname = {}\nop = \"replace\"\nslots = {:?}\nframes = {}\nrows = [\n",
            toml_string(name),
            k.slots,
            k.frames
        ));
        for r in k.values.chunks_exact(k.width.max(1)) {
            let r: Vec<String> = r.iter().map(|v| crate::roads_text::f(*v)).collect();
            o.push_str(&format!("  [{}],\n", r.join(", ")));
        }
        o.push_str("]\n");
    }
    o
}

impl Authored {
    /// A decoded channel as keys.
    pub fn of_channel(c: &Channel) -> Authored {
        let width = c.frames.first().map_or(0, Vec::len);
        Authored { slots: c.slots.clone(), frames: c.frames.len() as u16, width, values: c.frames.concat() }
    }

    /// A part animation's channel as keys (a rotation writes slots 16 to 19, a translation 20 to 22, as the world's
    /// banks number them).
    pub fn of_keys(k: &Keys) -> Authored {
        let first = if k.width == 4 { 16 } else { 20 };
        Authored {
            slots: (first..first + k.width as u16).collect(),
            frames: k.frames,
            width: k.width as usize,
            values: k.values.clone(),
        }
    }
}
