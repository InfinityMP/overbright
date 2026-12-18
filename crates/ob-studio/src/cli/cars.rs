//! A mod's added cars on the command line (docs/modding/studio.md, "Cars"): `cars show` lists them with their
//! checks, `cars add` makes one from a copy of another car and `cars remove` takes one out, each change one step of
//! the mod's history, as the Studio Cars workspace makes them. `cars part add` and `cars part remove` do the same for the
//! mod's add-on parts (`cars/parts.toml`, [`crate::cars::parts`]), and `cars show` lists them.

use std::sync::Arc;

use serde_json::{Value, json};

use super::{Done, Env, FAILED, Mod, NO_GAME, OK, USAGE, args, fail, game_root};
use crate::cars::{self, CarRegistry, StubRegistry};
use crate::history::{History, Outcome, disk};
use crate::session::Level;

pub(super) fn run(name: &str, line: &args::Line, env: &Env, m: &Mod) -> Done {
    let r = match name {
        "cars.show" => show(line, env, m),
        "cars.add" => add(line, env, m),
        "cars.unlock" => unlock(line, env, m),
        "cars.part.add" => part_add(line, env, m),
        "cars.part.remove" => part_remove(line, env, m),
        _ => remove(line, env, m),
    };
    match r {
        Ok(d) | Err(d) => d,
    }
}

fn open(m: &Mod, author: Option<&str>) -> Result<History, Done> {
    let docs = crate::mod_docs(&m.dir);
    match author {
        Some(a) => History::open(&m.dir, &m.edir, &docs, a, Arc::new(disk::Real)),
        None => History::open_read(&m.dir, &m.edir, &docs, Arc::new(disk::Real)),
    }
    .map_err(|e| fail(FAILED, format!("{}: {e}", m.dir.display())))
}

/// The game's car names (the car records, in type-index order).
fn bases(line: &args::Line, env: &Env) -> Result<Vec<String>, Done> {
    let root = game_root(line, env)?;
    let recs = (env.records)(&root, crate::records::CAR).map_err(|e| fail(NO_GAME, e))?;
    Ok(recs.iter().map(|r| ob_asset_format::records::record_name(crate::records::CAR, r)).collect())
}

/// The registry for the mod's list `added`: the game's own, with the other packs' cars; the stand-in that knows the
/// naming rules only when the game's data cannot be read.
fn registry(line: &args::Line, env: &Env, m: &Mod, added: &cars::Added) -> Result<Box<dyn CarRegistry>, Done> {
    let root = game_root(line, env)?;
    match cars::PackRegistry::open(&root, added.write().as_deref(), Some(&m.dir)) {
        Ok(r) => Ok(Box::new(r)),
        Err(_) => Ok(Box::new(StubRegistry::new(bases(line, env)?, added.clone()))),
    }
}

fn list_of(h: &History) -> Result<cars::Added, Done> {
    cars::read(h.doc(cars::FILE)).map_err(|e| fail(FAILED, format!("{} does not read: {e}", cars::FILE)))
}

fn word(l: Level) -> &'static str {
    match l {
        Level::Error => "error",
        Level::Warning => "warning",
        Level::Info => "info",
    }
}

fn show(line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    let added = list_of(&open(m, None)?)?;
    let reg = registry(line, env, m, &added)?;
    let checks = cars::all_checks(&*reg);
    let mut text: Vec<String> = added.cars.iter().map(|c| format!("{}: copy of {}{}", c.name, c.copy_of, c.unlock.as_deref().map_or(String::new(), |u| format!(", unlocked by {u}")))).collect();
    if text.is_empty() {
        text.push("The mod adds no cars.".into());
    }
    text.extend(checks.iter().map(|k| format!("{} {}: {}", word(k.level), k.car, k.text)));
    let parts = part_list(&open(m, None)?, &added, line, env)?;
    text.extend(parts.iter().map(|p| format!("part {}: {} slot {}{}{}", p.0.name, p.0.car, p.0.slot, p.0.level.map_or(String::new(), |l| format!(" level {l}")), p.1.as_ref().map_or(String::new(), |b| format!(" (problem: {b})")))));
    let parts_json: Vec<Value> = parts.iter().map(|(p, bad)| json!({ "name": p.name, "car": p.car, "slot": p.slot, "level": p.level, "problem": bad })).collect();
    let cars_json: Vec<Value> = added.cars.iter().map(|c| json!({ "name": c.name, "copy_of": c.copy_of, "unlock": c.unlock })).collect();
    let checks_json: Vec<Value> =
        checks.iter().map(|k| json!({ "level": word(k.level), "car": k.car, "text": k.text })).collect();
    Ok(Done { code: OK, doc: json!({ "count": cars_json.len(), "cars": cars_json, "checks": checks_json, "parts": parts_json }), text })
}

fn text_arg<'a>(line: &'a args::Line, key: &str) -> Result<&'a str, Done> {
    line.args
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| fail(USAGE, format!("--{key}: give a car name")))
}

fn commit(h: &mut History, env: &Env, label: &str, now: &cars::Added) -> Result<(), Done> {
    let docs = std::collections::BTreeMap::from([(cars::FILE.to_string(), now.write())]);
    match h.commit(&env.author.borrow(), label, docs) {
        Ok(Outcome::Made(_)) => {}
        Ok(o) => return Err(fail(FAILED, format!("not changed: {o:?}"))),
        Err(e) => return Err(fail(FAILED, format!("{e:#}"))),
    }
    h.save().map_err(|e| fail(FAILED, format!("{e:#}")))
}

fn add(line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    let name = cars::tidy(text_arg(line, "name")?);
    let from = cars::tidy(text_arg(line, "from")?);
    let mut h = if line.switch("dry-run") { open(m, None)? } else { open(m, Some(&env.author.borrow()))? };
    let now = list_of(&h)?;
    let reg = registry(line, env, m, &now)?;
    let mut next = cars::add_copy(&*reg, &now, &name, &from).map_err(|why| fail(USAGE, why.join("; ")))?;
    let event = line.args.get("unlock").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    if event.is_some() {
        let events = game_events(line, env);
        next = cars::set_unlock(&next, &name, event, &events).map_err(|why| fail(USAGE, format!("--unlock: {why}")))?;
    }
    let unlock = next.get(&name).and_then(|c| c.unlock.clone());
    let doc = json!({ "name": name, "copy_of": from, "unlock": unlock });
    if line.switch("dry-run") {
        return Ok(Done { code: OK, doc, text: vec![format!("Dry run, nothing written: {name} would be made as a copy of {from}")] });
    }
    commit(&mut h, env, &format!("Add car {name}"), &next)?;
    let note = unlock.map_or(String::new(), |u| format!(", offered in the car lot once {u} is won"));
    Ok(Done { code: OK, doc, text: vec![format!("Made {name} as a copy of {from}{note}")] })
}

/// The career's event names, when the game's data reads (else none: any name is taken as typed).
fn game_events(line: &args::Line, env: &Env) -> Vec<String> {
    game_root(line, env).ok().and_then(|r| cars::career_events(&r).ok()).unwrap_or_default()
}

/// `cars unlock`: the career event whose win offers an added car in the car lot, or (no `--event`) the car offered
/// from the start again.
fn unlock(line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    let name = cars::tidy(text_arg(line, "name")?);
    let event = line.args.get("event").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let mut h = if line.switch("dry-run") { open(m, None)? } else { open(m, Some(&env.author.borrow()))? };
    let now = list_of(&h)?;
    let next = cars::set_unlock(&now, &name, event, &game_events(line, env)).map_err(|why| fail(USAGE, why))?;
    let unlock = next.get(&name).and_then(|c| c.unlock.clone());
    let doc = json!({ "name": name, "unlock": unlock });
    let what = match &unlock {
        Some(u) => format!("{name} is offered in the car lot once the event {u} is won"),
        None => format!("{name} is offered in the car lot from the start"),
    };
    if line.switch("dry-run") {
        return Ok(Done { code: OK, doc, text: vec![format!("Dry run, nothing written: {what}")] });
    }
    if next == now {
        return Ok(Done { code: OK, doc, text: vec![format!("Nothing changed: {what}")] });
    }
    commit(&mut h, env, &format!("Set the unlock of car {name}"), &next)?;
    Ok(Done { code: OK, doc, text: vec![what] })
}

fn remove(line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    let name = cars::tidy(text_arg(line, "name")?);
    let mut h = if line.switch("dry-run") { open(m, None)? } else { open(m, Some(&env.author.borrow()))? };
    let now = list_of(&h)?;
    let Some((next, gone)) = cars::remove(&now, &name) else {
        return Err(fail(USAGE, format!("--name: the mod adds no car {name}")));
    };
    let doc = json!({ "removed": gone });
    if line.switch("dry-run") {
        return Ok(Done { code: OK, doc, text: vec![format!("Dry run, nothing written: would remove {}", gone.join(", "))] });
    }
    commit(&mut h, env, &format!("Remove car {name}"), &next)?;
    Ok(Done { code: OK, doc, text: vec![format!("Removed {}", gone.join(", "))] })
}

/// The names a part may be for: the game's cars and the mod's own.
fn part_cars(line: &args::Line, env: &Env, added: &cars::Added) -> Result<Vec<String>, Done> {
    let mut v = bases(line, env)?;
    v.extend(added.cars.iter().map(|c| c.name.clone()));
    Ok(v)
}

/// The mod's parts as declared, each with what is wrong with it (the loader's check).
fn part_list(h: &History, added: &cars::Added, line: &args::Line, env: &Env) -> Result<Vec<(ob_assets::car::addon_parts::NewPart, Option<String>)>, Done> {
    let Some(text) = h.doc(cars::parts::FILE) else { return Ok(vec![]) };
    let parts = ob_assets::car::addon_parts::read_declarations(text, "this mod")
        .map_err(|e| fail(FAILED, format!("{} does not read: {e}", cars::parts::FILE)))?;
    let names = part_cars(line, env, added).unwrap_or_default();
    let bad = ob_assets::car::addon_parts::check(&parts, &names);
    Ok(parts.into_iter().zip(bad).collect())
}

fn commit_parts(h: &mut History, env: &Env, label: &str, now: Option<String>) -> Result<(), Done> {
    let docs = std::collections::BTreeMap::from([(cars::parts::FILE.to_string(), now)]);
    match h.commit(&env.author.borrow(), label, docs) {
        Ok(Outcome::Made(_)) => {}
        Ok(o) => return Err(fail(FAILED, format!("not changed: {o:?}"))),
        Err(e) => return Err(fail(FAILED, format!("{e:#}"))),
    }
    h.save().map_err(|e| fail(FAILED, format!("{e:#}")))
}

fn num_arg(line: &args::Line, key: &str) -> Result<Option<u8>, Done> {
    match line.args.get(key) {
        None => Ok(None),
        Some(v) => v.as_u64().and_then(|n| u8::try_from(n).ok()).map(Some).ok_or_else(|| fail(USAGE, format!("--{key}: give a number"))),
    }
}

fn part_add(line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    let spec = cars::parts::Spec {
        car: text_arg(line, "car")?.trim().to_string(),
        slot: num_arg(line, "slot")?.ok_or_else(|| fail(USAGE, "--slot: give the slot"))?,
        name: text_arg(line, "name")?.trim().to_string(),
        copy_of: text_arg(line, "copy_of")?.trim().to_string(),
        level: num_arg(line, "level")?,
    };
    let mut h = if line.switch("dry-run") { open(m, None)? } else { open(m, Some(&env.author.borrow()))? };
    let added = list_of(&h)?;
    let names = part_cars(line, env, &added)?;
    let next = cars::parts::add(h.doc(cars::parts::FILE), &spec, &names).map_err(|why| fail(USAGE, why.join("; ")))?;
    let doc = json!({ "name": spec.name, "car": spec.car, "slot": spec.slot, "copy_of": spec.copy_of, "level": spec.level });
    if line.switch("dry-run") {
        return Ok(Done { code: OK, doc, text: vec![format!("Dry run, nothing written: {} would be added for {}", spec.name, spec.car)] });
    }
    commit_parts(&mut h, env, &format!("Add part {}", spec.name), Some(next))?;
    Ok(Done { code: OK, doc, text: vec![format!("Added the part {} for {} (slot {})", spec.name, spec.car, spec.slot)] })
}

fn part_remove(line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    let name = text_arg(line, "name")?.trim().to_string();
    let mut h = if line.switch("dry-run") { open(m, None)? } else { open(m, Some(&env.author.borrow()))? };
    let Some((next, gone)) = h.doc(cars::parts::FILE).and_then(|t| cars::parts::remove(t, &name)) else {
        return Err(fail(USAGE, format!("--name: the mod adds no part {name}")));
    };
    let doc = json!({ "removed": gone.name, "car": gone.car, "slot": gone.slot });
    if line.switch("dry-run") {
        return Ok(Done { code: OK, doc, text: vec![format!("Dry run, nothing written: would remove the part {}", gone.name)] });
    }
    commit_parts(&mut h, env, &format!("Remove part {name}"), next)?;
    Ok(Done { code: OK, doc, text: vec![format!("Removed the part {}", gone.name)] })
}
