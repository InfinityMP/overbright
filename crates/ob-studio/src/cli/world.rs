//! The places and districts of free roam on the command line (docs/modding/map-editor.md, "Places", "Districts"):
//! `places show|move|reset` and `districts show|name|move|insert|delete|reset`, the same edits the World view makes,
//! each one step of the mod's history (`records/place.toml`, `records/district.toml`). Corners are counted from 1, as
//! the window counts them.

use glam::Vec2;
use serde_json::{Value, json};

use super::data::{open_for, record_inputs, write_step};
use super::{Done, Env, FAILED, Mod, USAGE, args, fail};
use crate::data::CellEdit;
use crate::districts::{self, District};
use crate::places;
use crate::records::{DISTRICT, PLACE};
use ob_asset_format::records as rec;

pub(super) fn run(name: &str, line: &args::Line, env: &Env, m: &Mod) -> Done {
    let r = match name.split_once('.') {
        Some(("places", what)) => place(what, line, env, m),
        Some((_, what)) => district(what, line, env, m),
        None => Err(fail(USAGE, format!("`{name}` is no command"))),
    };
    match r {
        Ok(d) | Err(d) => d,
    }
}

/// `world files`: what a region has of the files `mod_packs::world_files` reads, or one entry as the file a mod changes
/// it with.
pub(super) fn files(line: &args::Line, env: &Env) -> Result<Done, Done> {
    use ob_assets::mod_packs::world_files;
    let root = super::game_root(line, env)?;
    let region = line.flag("region").unwrap_or("L4RA").trim().to_ascii_uppercase();
    let found = world_files::original(&root, &region).map_err(|e| fail(super::NO_GAME, format!("the region {region}: {e}")))?;
    let (file, item, to) = (text(line, "file").trim_end_matches(".toml"), text(line, "item"), text(line, "to"));
    if file.is_empty() {
        if !item.is_empty() || !to.is_empty() {
            return Err(fail(USAGE, "--item and --to need --file"));
        }
        let of = |f: &str| (f.trim_end_matches(".toml").to_string(), found.list(f).len());
        let counts: Vec<(String, usize)> = world_files::FILES.iter().map(|f| of(f)).collect();
        let lines = counts.iter().map(|(f, n)| format!("{f:<11} {n}")).collect();
        let doc: serde_json::Map<String, Value> = counts.into_iter().map(|(f, n)| (f, json!(n))).collect();
        return Ok(Done { code: super::OK, text: lines, doc: json!({ "region": region, "files": doc }) });
    }
    let name = format!("{file}.toml");
    if !world_files::FILES.contains(&name.as_str()) {
        return Err(fail(USAGE, format!("--file: {file:?} is not horizon, emitters, effects or visibility")));
    }
    if item.is_empty() && to.is_empty() {
        let list = found.list(&name);
        let lines = list.iter().map(|(k, t)| format!("{k:<8} {t}")).collect();
        let items: Vec<Value> = list.iter().map(|(k, t)| json!({ "item": k, "text": t })).collect();
        return Ok(Done { code: super::OK, text: lines, doc: json!({ "region": region, "file": file, "items": items }) });
    }
    let out = found
        .file(&name, Some(item).filter(|i| !i.is_empty()))
        .ok_or_else(|| fail(USAGE, format!("--item: {region} has no {item} in {name} (leave --item out for the list)")))?;
    if to.is_empty() {
        let lines = out.lines().map(str::to_string).collect();
        return Ok(Done { code: super::OK, text: lines, doc: json!({ "region": region, "file": out }) });
    }
    super::write_new(to, &out)?;
    Ok(Done { code: super::OK, text: vec![format!("{to}: {region} {file}")], doc: json!({ "region": region, "to": to }) })
}

fn text<'a>(line: &'a args::Line, key: &str) -> &'a str {
    line.args.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn number(line: &args::Line, key: &str) -> Option<f64> {
    line.args.get(key).and_then(Value::as_f64)
}

fn bad(why: String) -> Done {
    let mut d = fail(FAILED, why.clone());
    d.doc["error"]["reason"] = json!("bad_value");
    d.doc["error"]["detail"] = json!(why);
    d
}

fn unknown(flag: &str, name: &str, all: &[String]) -> Done {
    let mut why = format!("--{flag}: no {flag} `{name}` (see `{flag}s show`)");
    if let Some(n) = crate::browse::did_you_mean(name, all.iter().map(String::as_str)) {
        why.push_str(&format!(". Did you mean `{n}`?"));
    }
    let mut d = fail(USAGE, why);
    d.doc["error"]["reason"] = json!("bad_row");
    d
}

// ---- districts -----------------------------------------------------------------------------------------------------

fn district_json(d: &District, was: &District) -> Value {
    json!({
        "district": d.record, "name": d.name, "named": d.known, "area_m2": d.area,
        "middle": [d.centre.x, d.centre.y], "edited": d != was,
        "corners": d.outline.iter().map(|p| json!([p.x, p.y])).collect::<Vec<_>>(),
    })
}

fn district(what: &str, line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    let show = what == "show";
    let dry = show || line.switch("dry-run");
    let mut h = open_for(m, dry)?;
    let (file, originals) = record_inputs(line, env, &h, DISTRICT)?;
    let all: Vec<District> = originals.iter().map(|r| District::of_record(r)).collect();
    let names: Vec<String> = all.iter().map(|d| d.record.clone()).collect();
    let wanted = text(line, "district").trim().replace(' ', "_");
    if show && wanted.is_empty() {
        let now: Vec<District> = all.iter().map(|d| d.with(&file)).collect();
        let lines = now.iter().zip(&all).map(|(d, was)| {
            let name = if d.name == d.record { String::new() } else { format!(" · shows {}", d.name) };
            let edited = if was.edited(&file) { " · yours" } else { "" };
            format!("{:<18} {:>2} corners · {:.2} km²{name}{edited}", d.record, d.outline.len(), d.area / 1e6)
        });
        let docs: Vec<Value> = now.iter().zip(&all).map(|(d, was)| district_json(d, was)).collect();
        return Ok(Done { code: super::OK, text: lines.collect(), doc: json!({ "districts": docs }) });
    }
    let d = all
        .iter()
        .find(|d| d.record.eq_ignore_ascii_case(&wanted))
        .ok_or_else(|| unknown("district", &wanted, &names))?;
    if show {
        let now = d.with(&file);
        let mut text =
            vec![format!("{} · shows {} · {:.2} km²", d.record, now.name, now.area / 1e6), now.effect().into()];
        text.extend(
            now.outline.iter().enumerate().map(|(k, p)| format!("  corner {:>2}: {:.2}, {:.2}", k + 1, p.x, p.y)),
        );
        return Ok(Done { code: super::OK, text, doc: json!({ "districts": [district_json(&now, d)] }) });
    }
    let n = number(line, "corner").unwrap_or(0.0) as usize;
    let corner = || n.checked_sub(1).ok_or_else(|| bad("--corner: corners are counted from 1".into()));
    let at = number(line, "x").zip(number(line, "y")).map(|(x, y)| Vec2::new(x as f32, y as f32));
    let (done, label) = match what {
        "name" => (d.plan_name(&file, text(line, "name")), format!("name {}", text(line, "name").to_uppercase())),
        "move" => {
            let to = at.ok_or_else(|| fail(USAGE, "--x and --y are needed: where the corner goes"))?;
            (d.plan_move(&file, corner()?, to), format!("corner {n}"))
        }
        "insert" => (d.plan_insert(&file, corner()?, at), format!("a corner after {n}")),
        "delete" => (d.plan_remove(&file, corner()?), format!("without corner {n}")),
        _ => (Ok(d.plan_reset(&file)), "back to the game's".to_string()),
    };
    let file = done.map_err(bad)?;
    let mut done = write_step(&mut h, dry, &districts::step_label(d, &label), &file, &originals, &[])?;
    let found: Vec<String> = districts::checks(&all, &file).into_iter().filter(|c| !c.ok).map(|c| c.text).collect();
    done.text.extend(found.iter().map(|t| format!("  check: {t}")));
    done.doc["checks"] = json!(found);
    Ok(done)
}

// ---- places --------------------------------------------------------------------------------------------------------

fn place(what: &str, line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    let show = what == "show";
    let dry = show || line.switch("dry-run");
    let mut h = open_for(m, dry)?;
    let (file, originals) = record_inputs(line, env, &h, PLACE)?;
    let names: Vec<String> = originals.iter().map(|r| rec::record_name(PLACE, r)).collect();
    let value = |r: &[u8], name: &str, key: &str| {
        let was = rec::read(rec::field(PLACE, key).expect("a place field"), r);
        (file.get(name, key).map_or(was, |e| e.value), was)
    };
    let wanted = text(line, "place").to_string();
    if show {
        let (mut lines, mut docs) = (vec![], vec![]);
        for (r, name) in originals.iter().zip(&names) {
            if !wanted.is_empty() && !name.to_ascii_uppercase().contains(&wanted.to_ascii_uppercase()) {
                continue;
            }
            let mut doc = json!({ "place": name, "edited": file.entries.iter().any(|e| e.record == *name) });
            for f in places::FIELDS {
                doc[f.key] = json!(value(r, name, f.key).0);
            }
            let ((x, x0), (y, y0)) = (value(r, name, "x"), value(r, name, "y"));
            let by =
                if (x, y) == (x0, y0) { String::new() } else { format!(" · moved by {:.2}, {:.2}", x - x0, y - y0) };
            lines.push(format!("{name:<20} {x:.2}, {y:.2}{by}"));
            docs.push(doc);
        }
        if docs.is_empty() {
            return Err(unknown("place", &wanted, &names));
        }
        return Ok(Done { code: super::OK, text: lines, doc: json!({ "places": docs }) });
    }
    let Some(i) = names.iter().position(|n| n.eq_ignore_ascii_case(&wanted)) else {
        return Err(unknown("place", &wanted, &names));
    };
    let name = &names[i];
    let mut out = file.clone();
    let mut edits = Vec::new();
    let label = if what == "reset" {
        out.entries.retain(|e| e.record != *name);
        format!("Move {name} back")
    } else {
        for f in places::FIELDS {
            let Some(v) = number(line, &f.key.replace('.', "-")) else { continue };
            out.set(name, f.key, v, Some(value(&originals[i], name, f.key).1)).map_err(|r| bad(r.message))?;
            edits.push(CellEdit { key: crate::records::key_of(PLACE, name), field: f.key, text: v.to_string() });
        }
        if edits.is_empty() {
            return Err(fail(USAGE, "nothing to change: give --x, --y, --z, --heading or a GPS offset"));
        }
        format!("Move {name}")
    };
    write_step(&mut h, dry, &label, &out, &originals, &edits)
}
