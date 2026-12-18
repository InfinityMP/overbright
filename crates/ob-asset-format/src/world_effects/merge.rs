//! A mod pack's `horizon.toml`, `emitters.toml` and `effects.toml` of a region over the loaded ones
//! (docs/modding/asset-format/world.md §4.5, docs/modding/world-effects.md). The files look like the open ones and hold
//! only what changes: a horizon fog source is named by its `index`, an emitter by its pack's `section` and its `index`,
//! an effect by its `name`. They work on the engine's own model, so they apply the same over a base set and over the
//! original files.
//!
//! An entry that is wrong is left out alone and the rest of the file still counts; a file that is wrong as a whole
//! (not TOML, another schema, an unknown list) is not used at all.

use super::*;
use crate::layer_ops::{Entry, Op, disabled, expect, op};

/// The entries left out of a file, each with the reason.
pub type LeftOut = Vec<Refusal>;

/// `one` on each of `tables`; a refused entry is named by its place.
fn each<'a>(
    tables: Vec<&'a toml::Table>,
    list: &str,
    what: &str,
    left_out: &mut LeftOut,
    mut one: impl FnMut(&mut Tab<'a>) -> Result<(), Refusal>,
) {
    for (i, t) in tables.into_iter().enumerate() {
        if let Err(r) = one(&mut Tab::new(t, what)) {
            left_out.push(r.in_field(&format!("{list}[{i}]")));
        }
    }
}

/// Puts `value` in the place of entry `at`, or adds it.
fn put<T>(all: &mut Vec<Entry<T>>, at: Option<usize>, value: T, disabled: Option<bool>) {
    match at {
        Some(i) => {
            all[i].on = disabled.map_or(all[i].on, |d| !d);
            all[i].value = value;
        }
        None => all.push(Entry { value, on: disabled != Some(true), added: true }),
    }
}

/// The entry `index` names: required but for an addition, which has none.
fn index_of(t: &mut Tab, op: Op) -> Result<Option<u32>, Refusal> {
    match (op, t.has("index")) {
        (Op::Add, false) => Ok(None),
        (Op::Add, true) => {
            Err(Refusal::new(Rule::Mrg2, "an added entry has no `index` (leave out `op` to change one)").in_field("index"))
        }
        _ => ri::u32_field(t, "index", None).map(Some),
    }
}

fn finite(v: &[f32], key: &str) -> Result<(), Refusal> {
    if v.iter().all(|x| x.is_finite()) {
        return Ok(());
    }
    Err(Refusal::new(Rule::Wld7, format!("`{key}` is not finite")).in_field(key))
}

pub fn horizon(src: &str, all: &mut Vec<Entry<HorizonSource>>) -> Result<LeftOut, Refusal> {
    const W: &str = "horizon fog source";
    let doc = text::parse_toml(src)?;
    let mut tab = start(&doc, "horizon", "horizon fog file", "source")?;
    let list = tab.tables("source", MAX_ROWS)?;
    tab.finish()?;
    let mut out = LeftOut::new();
    each(list, "source", W, &mut out, |t| {
        let op = op(t)?;
        let index = index_of(t, op)?;
        let at = index.and_then(|i| all.iter().position(|e| !e.added && e.value.index == i));
        expect(op, at.is_some(), format_args!("source {}", index.unwrap_or_default()))?;
        let off = disabled(t)?;
        let below = at.filter(|_| op == Op::Merge).map(|i| SourceRec::of(&all[i].value));
        let s = read_source(t, below.as_ref())?;
        if s.kind != HORIZON_TYPE {
            return Err(Refusal::new(Rule::Mrg3, "the game uses sources of type 6 only").in_field("type"));
        }
        finite(&s.colour, "colour")?;
        finite(&s.position, "position")?;
        finite(&[s.start], "start_m")?;
        finite(&[s.full], "full_m")?;
        t.done()?;
        put(all, at, s.engine(index.unwrap_or(u32::MAX)), off);
        Ok(())
    });
    Ok(out)
}

pub fn emitters(src: &str, all: &mut Vec<Entry<Placed>>) -> Result<LeftOut, Refusal> {
    const W: &str = "emitter";
    let doc = text::parse_toml(src)?;
    let mut tab = start(&doc, "emitters", "emitters file", "pack")?;
    let packs = tab.tables("pack", MAX_ROWS)?;
    tab.finish()?;
    let mut out = LeftOut::new();
    for (k, p) in packs.into_iter().enumerate() {
        let mut p = Tab::new(p, "emitter pack");
        let mut head = || {
            let section = ri::u32_field(&mut p, "section", None)?;
            let list = p.tables(W, MAX_ROWS)?;
            p.done().map(|()| (section, list))
        };
        match head() {
            Ok((section, list)) => {
                each(list, &format!("pack[{k}].emitter"), W, &mut out, |t| emitter(t, section, all));
            }
            Err(r) => out.push(r.in_field(&format!("pack[{k}]"))),
        }
    }
    Ok(out)
}

fn emitter(t: &mut Tab, section: u32, all: &mut Vec<Entry<Placed>>) -> Result<(), Refusal> {
    let op = op(t)?;
    let index = index_of(t, op)?;
    let found = |e: &Entry<Placed>| !e.added && e.value.section == section && Some(e.value.index) == index;
    let at = all.iter().position(found);
    expect(op, at.is_some(), format_args!("emitter {} of section {section}", index.unwrap_or_default()))?;
    let off = disabled(t)?;
    // The name is the guard: another edition of the game may have another emitter in this place.
    let own = t.str("name")?.unwrap_or_default();
    let name = match at {
        Some(i) if own.is_empty() || own == all[i].value.name => all[i].value.name.clone(),
        Some(i) => {
            let m = format!("the emitter is {:?}, not {own:?}", all[i].value.name);
            return Err(Refusal::new(Rule::Wld11, m).in_field("name"));
        }
        None => own.to_string(),
    };
    let mut below = at.filter(|_| op == Op::Merge).map(|i| EmitterRec::of(&all[i].value));
    let to = if t.has("position") { Some(t.floats::<3>("position", None)?) } else { None };
    if below.is_none() && to.is_some() && !t.has("transform") {
        // A new emitter by its position alone stands upright; its effect is still required.
        below = Some(EmitterRec {
            name: String::new(),
            description: ri::hash_field(t, "emitter", "effect")?,
            state: 1,
            u_0x28: 0,
            switch: 0,
            transform: Mat4::IDENTITY.to_cols_array(),
        });
    }
    let mut e = read_emitter(t, name, below.as_ref())?;
    if let Some(p) = to {
        e.transform[12..15].copy_from_slice(&p);
    }
    finite(&e.transform, "transform")?;
    t.done()?;
    put(all, at, e.engine(section, index.unwrap_or(u32::MAX)), off);
    Ok(())
}

/// The effects of the region's list: the ones every region has (`GLOBALB.BUN`) and its own. An effect is not
/// disabled (what names it would find none): a `rate` of 0 makes it do nothing.
pub fn effects(src: &str, all: &mut Vec<Description>) -> Result<LeftOut, Refusal> {
    let doc = text::parse_toml(src)?;
    let mut tab = start(&doc, "effects", "effects file", "effect")?;
    let list = tab.tables("effect", MAX_ROWS)?;
    tab.finish()?;
    let mut out = LeftOut::new();
    each(list, "effect", "effect", &mut out, |t| {
        let op = op(t)?;
        let name = read_name(t, "effect", "name", EFFECT_NAME.1)?;
        if disabled(t)?.is_some() {
            return Err(Refusal::new(Rule::Mrg3, "an effect is not disabled: give it `rate = [0.0, 0.0]`").in_field("disabled"));
        }
        // The first of a name is the one the game finds.
        let at = all.iter().position(|d| d.hash == bin_hash(&name));
        expect(op, at.is_some(), format_args!("the effect {name}"))?;
        let below = at.filter(|_| op == Op::Merge).map(|i| EffectRec::of(&all[i]));
        let e = read_effect(t, name, below.as_ref())?;
        let floats = [e.pairs.as_flattened(), &e.colour, &e.size, &e.offset, &e.extent, &e.inherit];
        for f in floats {
            finite(f, "effect")?;
        }
        finite(&[e.spin_range, e.cone, e.range, e.gravity, e.drag, e.max_pixels], "effect")?;
        t.done()?;
        match at {
            Some(i) => all[i] = e.engine(),
            None => all.push(e.engine()),
        }
        Ok(())
    });
    Ok(out)
}

/// The start of a mod's file: an entry as it stands, in the file that changes it.
pub fn horizon_file(all: &[HorizonSource]) -> String {
    let mut o = String::from("schema = \"ob.horizon/1.0\"\n");
    if all.is_empty() {
        o.push_str("source = []\n");
    }
    all.iter().for_each(|s| source_text(&mut o, s.index as usize, &SourceRec::of(s)));
    o
}

pub fn emitters_file(all: &[Placed]) -> String {
    let mut o = String::from("schema = \"ob.emitters/1.0\"\n");
    if all.is_empty() {
        o.push_str("pack = []\n");
    }
    for (i, p) in all.iter().enumerate() {
        if i == 0 || all[i - 1].section != p.section {
            rt::line(&mut o, format_args!("\n[[pack]]\nsection = {}", p.section));
        }
        emitter_text(&mut o, p.index as usize, &EmitterRec::of(p));
    }
    o
}

pub fn effects_file(all: &[Description]) -> String {
    let mut o = String::from("schema = \"ob.effects/1.0\"\n");
    if all.is_empty() {
        o.push_str("effect = []\n");
    }
    for d in all {
        let mut text = String::new();
        effect_text(&mut text, &EffectRec::of(d));
        // What the game does not keep is left out: a changed copy then keeps the file's own.
        text.lines().filter(|l| !l.starts_with("key_sizes") && !l.starts_with("key_spins")).for_each(|l| rt::line(&mut o, format_args!("{l}")));
    }
    o
}
