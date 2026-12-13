//! A mod's added cars on the command line (docs/modding/studio.md, "Cars"): `cars show` lists them with their
//! checks, `cars add` makes one from a copy of another car and `cars remove` takes one out, each change one step of
//! the mod's history, as the Studio Cars workspace makes them.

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
    let recs = crate::records::originals(&root, crate::records::CAR).map_err(|e| fail(NO_GAME, e))?;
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
    let mut text: Vec<String> = added.cars.iter().map(|c| format!("{}: copy of {}", c.name, c.copy_of)).collect();
    if text.is_empty() {
        text.push("The mod adds no cars.".into());
    }
    text.extend(checks.iter().map(|k| format!("{} {}: {}", word(k.level), k.car, k.text)));
    let cars_json: Vec<Value> = added.cars.iter().map(|c| json!({ "name": c.name, "copy_of": c.copy_of })).collect();
    let checks_json: Vec<Value> =
        checks.iter().map(|k| json!({ "level": word(k.level), "car": k.car, "text": k.text })).collect();
    Ok(Done { code: OK, doc: json!({ "count": cars_json.len(), "cars": cars_json, "checks": checks_json }), text })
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
    let next = cars::add_copy(&*reg, &now, &name, &from).map_err(|why| fail(USAGE, why.join("; ")))?;
    let doc = json!({ "name": name, "copy_of": from });
    if line.switch("dry-run") {
        return Ok(Done { code: OK, doc, text: vec![format!("Dry run, nothing written: {name} would be made as a copy of {from}")] });
    }
    commit(&mut h, env, &format!("Add car {name}"), &next)?;
    Ok(Done { code: OK, doc, text: vec![format!("Made {name} as a copy of {from}")] })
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
