//! `saves …`: the Saves page on the command line ([`crate::saves`]). The game's profiles are only read; every
//! change goes into a working copy in Studio's own folder.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::{Done, FAILED, OK, USAGE, args, fail};
use crate::saves::compare::compare;
use crate::saves::copy::{self, Working};
use crate::saves::sets;
use ob_formats::formats::native_save::NativeSave;
use crate::saves::edit::{Change, Draft, Field, Value as FieldValue};
use crate::saves::parts::{Catalogue, parse_slot, resolve};
use crate::saves::view::Place;
use crate::saves::view::{Profile, money, stage_label};

fn arg(line: &args::Line, k: &str) -> String {
    line.args.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn flag(line: &args::Line, k: &str) -> bool {
    line.switch(k) || line.args.get(k).is_some_and(|v| v == &Value::Bool(true))
}

fn profiles(line: &args::Line) -> PathBuf {
    let p = arg(line, "profiles");
    if p.is_empty() { ob_menus::frontend::profiles::root() } else { PathBuf::from(p) }
}

fn dir(line: &args::Line) -> PathBuf {
    let p = arg(line, "folder");
    if p.is_empty() { copy::default_dir() } else { PathBuf::from(p) }
}

/// The game's part tables, from --game or the game folder Overbright knows.
fn catalogue(line: &args::Line) -> Result<Catalogue, Done> {
    let g = arg(line, "game");
    let root = if g.is_empty() { ob_assets::qol::setup::game_root() } else { Some(PathBuf::from(g)) };
    let Some(root) = root else { return Err(fail(FAILED, "the game's part tables are needed: give --game <the game folder>")) };
    Catalogue::load(&root).map_err(|e| fail(FAILED, format!("the game's part tables: {e:#}")))
}

fn working(line: &args::Line) -> Result<Working, Done> {
    let name = arg(line, "name");
    copy::find(&dir(line), &name).ok_or_else(|| fail(FAILED, format!("no working copy of `{name}` (make one with `saves copy --name {name}`)")))
}

pub(super) fn run(name: &str, line: &args::Line) -> Done {
    match name {
        "saves.fields" => {
            let rows = Field::catalogue();
            let mut text: Vec<String> = rows.iter().map(|(k, what, ok)| format!("{k:<22} {what}{}", if *ok { "" } else { " (experimental)" })).collect();
            let doc = rows.iter().map(|(k, w, ok)| json!({ "field": k, "what": w, "verified": ok })).collect::<Vec<_>>();
            text.push("Read only, with the reason:".into());
            text.extend(crate::saves::locked::ALL.iter().map(|l| format!("{:<22} {}: {} ({})", l.key, l.what, l.text, l.why.label())));
            let locked = crate::saves::locked::ALL.iter().map(|l| json!({ "field": l.key, "what": l.what, "why": l.why.label(), "text": l.text })).collect::<Vec<_>>();
            Done { code: OK, text, doc: json!({ "fields": doc, "read_only": locked }) }
        }
        "saves.list" => {
            let (p, d) = (profiles(line), dir(line));
            let mut text = Vec::new();
            let mut docs = Vec::new();
            for o in copy::originals(&p) {
                let has = copy::find(&d, &o.name).is_some();
                match std::fs::read(&o.file).ok().and_then(|b| ob_formats::formats::native_save::NativeSave::parse(&b).ok()) {
                    Some(s) => {
                        let pr = Profile::read(&s);
                        text.push(format!("{} - {} - {}{}", o.name, stage_label(pr.stage), money(pr.cash), if has { " - has a working copy" } else { "" }));
                        docs.push(json!({ "name": o.name, "stage": pr.stage, "cash": pr.cash, "copy": has }));
                    }
                    None => {
                        text.push(format!("{} - does not read", o.name));
                        docs.push(json!({ "name": o.name, "error": "does not read", "copy": has }));
                    }
                }
            }
            if text.is_empty() {
                text.push("No profiles".into());
            }
            Done { code: OK, text, doc: json!({ "profiles": docs }) }
        }
        "saves.copy" => {
            let (p, d) = (profiles(line), dir(line));
            let n = arg(line, "name");
            let Some(o) = copy::originals(&p).into_iter().find(|o| o.name.eq_ignore_ascii_case(&n)) else {
                return fail(FAILED, format!("no profile `{n}`"));
            };
            match copy::make(&d, &p, &o) {
                Ok(c) => Done { code: OK, text: vec![format!("Copy of {} made at {}", c.name, c.file.display())], doc: json!({ "name": c.name, "file": c.file.display().to_string() }) },
                Err(e) => fail(FAILED, e.to_string()),
            }
        }
        "saves.undo" => {
            let c = match working(line) {
                Ok(c) => c,
                Err(d) => return d,
            };
            match copy::undo(&c) {
                Ok(b) => Done { code: OK, text: vec![format!("Back to {}", b.display())], doc: json!({ "restored": b.display().to_string() }) },
                Err(e) => fail(FAILED, e.to_string()),
            }
        }
        "saves.set" => {
            let c = match working(line) {
                Ok(c) => c,
                Err(d) => return d,
            };
            let base = match c.read() {
                Ok(b) => b,
                Err(e) => return fail(FAILED, e.to_string()),
            };
            let (field, value) = (arg(line, "field"), arg(line, "value"));
            let needs = field.contains(".own.") || Field::parse(&field).is_ok_and(Field::needs_parts);
            let parts = if needs {
                match catalogue(line) {
                    Ok(p) => Some(p),
                    Err(d) => return d,
                }
            } else {
                None
            };
            let r = match &parts {
                Some(p) => resolve(&field, &value, &base, p),
                None => Field::parse(&field).and_then(|f| f.parse_value(&value).map(|v| (f, v))),
            };
            let (f, v) = match r {
                Ok(x) => x,
                Err(e) => {
                    if let Some(l) = crate::saves::locked::find(&field) {
                        return fail(USAGE, format!("`{field}` is read only ({}): {}", l.why.label(), l.text));
                    }
                    return fail(USAGE, e.to_string());
                }
            };
            let mut draft = Draft::default();
            if let Err(e) = draft.set_checked(&base, Change { field: f, value: v }, parts.as_ref()) {
                return fail(USAGE, e.to_string());
            }
            let lines = draft.summary(&base);
            let mut text: Vec<String> = lines.iter().map(|l| l.text()).collect();
            let experimental = draft.has_experimental();
            if draft.is_empty() {
                text.push("Nothing to change: the copy already has that value".into());
                return Done { code: OK, text, doc: json!({ "applied": false, "changes": 0 }) };
            }
            let risks = crate::saves::risk::warnings(&base, &draft).unwrap_or_default();
            for w in &risks {
                text.push(format!("Warning: {}", w.text));
            }
            if !flag(line, "yes") {
                text.push("Nothing was written. Give --yes to write it into the copy.".into());
                return Done { code: OK, text, doc: json!({ "applied": false, "changes": lines.len(), "experimental": experimental, "warnings": risks.iter().map(|w| w.text.clone()).collect::<Vec<_>>() }) };
            }
            match copy::apply(&c, &draft) {
                Ok(a) => {
                    text.push(format!("Written to the copy; the earlier state is kept{}", a.backup.as_ref().map_or(String::new(), |b| format!(" at {}", b.display()))));
                    Done { code: OK, text, doc: json!({ "applied": true, "changes": lines.len(), "experimental": experimental, "backup": a.backup.map(|b| b.display().to_string()) }) }
                }
                Err(e) => fail(FAILED, e.to_string()),
            }
        }
        "saves.compare" => compare_cmd(line),
        "saves.duplicate" | "saves.rename" => {
            let c = match working(line) {
                Ok(c) => c,
                Err(d) => return d,
            };
            let (to, d) = (arg(line, "to"), dir(line));
            let r = if name == "saves.rename" { copy::rename(&d, &c, &to) } else { copy::duplicate(&d, &c, &to) };
            match r {
                Ok(n) => Done { code: OK, text: vec![format!("{}: {}", if name == "saves.rename" { "Renamed" } else { "Duplicated" }, n.name)], doc: json!({ "name": n.name, "file": n.file.display().to_string() }) },
                Err(e) => fail(FAILED, e.to_string()),
            }
        }
        "saves.remove" => {
            let c = match working(line) {
                Ok(c) => c,
                Err(d) => return d,
            };
            if !flag(line, "yes") {
                return Done { code: OK, text: vec![format!("Nothing was removed. Give --yes to remove the copy of {} and its {} backups.", c.name, c.backups().len())], doc: json!({ "removed": false }) };
            }
            match copy::remove(&c) {
                Ok(()) => Done { code: OK, text: vec![format!("Removed the copy of {}", c.name)], doc: json!({ "removed": true }) },
                Err(e) => fail(FAILED, e.to_string()),
            }
        }
        "saves.restore" => {
            let c = match working(line) {
                Ok(c) => c,
                Err(d) => return d,
            };
            let Ok(n) = arg(line, "backup").parse::<usize>() else { return fail(USAGE, "--backup is a number counted from 1") };
            match copy::restore(&c, n) {
                Ok(b) => Done { code: OK, text: vec![format!("Back to {}", b.display())], doc: json!({ "restored": b.display().to_string() }) },
                Err(e) => fail(FAILED, e.to_string()),
            }
        }
        "saves.export" => {
            let c = match working(line) {
                Ok(c) => c,
                Err(d) => return d,
            };
            match copy::export(&c, std::path::Path::new(&arg(line, "to")), &profiles(line)) {
                Ok(f) => Done { code: OK, text: vec![format!("Written to {}", f.display())], doc: json!({ "file": f.display().to_string() }) },
                Err(e) => fail(FAILED, e.to_string()),
            }
        }
        "saves.sets" => sets_cmd(line),
        "saves.parts" => parts_cmd(line),
        "saves.cars" => cars_cmd(line),
        _ => show(line),
    }
}

/// `saves parts`: the slots a car of a working copy can change, or one slot's parts, each with whether it is fitted
/// and (career cars) owned, and the owned bit it sets.
fn parts_cmd(line: &args::Line) -> Done {
    let c = match working(line) {
        Ok(c) => c,
        Err(d) => return d,
    };
    let base = match c.read() {
        Ok(b) => b,
        Err(e) => return fail(FAILED, e.to_string()),
    };
    let Some(place) = Place::parse(&arg(line, "car").replace('.', " ")) else { return fail(USAGE, "--car is a place such as `career 1`, `mycar 2`, `ranked 1`") };
    let parts = match catalogue(line) {
        Ok(p) => p,
        Err(d) => return d,
    };
    let car = base.u32(place.record(&base) + ob_formats::formats::native_save::REC_CAR);
    let Some(name) = parts.car(car).map(str::to_string) else { return fail(FAILED, format!("{} holds no car the game knows", place.key())) };
    let fitted = |k: u8| base.u32(place.record(&base) + ob_formats::formats::native_save::REC_PARTS + 4 * usize::from(k));
    let slot = arg(line, "slot");
    if slot.is_empty() {
        let mut text = vec![format!("{} · {name}", place.key())];
        let mut docs = Vec::new();
        for k in parts.slots(car) {
            let now = parts.find(car, k, fitted(k)).map_or_else(|| "none".to_string(), |e| e.name);
            text.push(format!("{k:#04X}  {now}  ({} parts)", parts.parts(car, k).len()));
            docs.push(json!({ "slot": k, "fitted": fitted(k), "parts": parts.parts(car, k).len() }));
        }
        return Done { code: OK, text, doc: json!({ "car": name, "slots": docs }) };
    }
    let Some(k) = parse_slot(&slot) else { return fail(USAGE, "--slot is a part slot, 0 to 0xA9") };
    let career = match place {
        Place::Career(n) => Some(n),
        _ => None,
    };
    let mut text = vec![format!("{} · {name} · slot {k:#04X}", place.key())];
    let mut docs = Vec::new();
    for e in parts.parts(car, k) {
        let bit = career.and_then(|_| parts.owned_bit(car, k, e.hash));
        let owned = match (career, bit) {
            (Some(n), Some((at, mask))) => Some(Field::Owned(n, at as u16, mask).read(&base) == FieldValue::B(true)),
            _ => None,
        };
        let marks = [(fitted(k) == e.hash).then_some("fitted"), owned.and_then(|o| o.then_some("owned"))].into_iter().flatten().collect::<Vec<_>>();
        text.push(format!(
            "{:#010X}  {}  level {}{}{}",
            e.hash,
            e.name,
            e.level,
            bit.map_or(String::new(), |(at, mask)| format!("  bit {at:#X}.{mask:#04X}")),
            if marks.is_empty() { String::new() } else { format!("  ({})", marks.join(", ")) }
        ));
        docs.push(json!({ "hash": e.hash, "name": e.name, "level": e.level, "fitted": fitted(k) == e.hash, "owned": owned, "bit": bit.map(|(a, m)| json!([a, m])) }));
    }
    Done { code: OK, text, doc: json!({ "car": name, "slot": k, "parts": docs }) }
}

fn compare_cmd(line: &args::Line) -> Done {
    let with = arg(line, "with");
    // Any two profiles or copies: `--name A --with B` (each `profile:X`, `copy:X` or a bare name).
    if !matches!(with.as_str(), "" | "profile" | "backup") {
        let (d, p) = (dir(line), profiles(line));
        let (la, a) = match copy::read_side(&d, &p, &arg(line, "name")) {
            Ok(x) => x,
            Err(e) => return fail(FAILED, e.to_string()),
        };
        let (lb, b) = match copy::read_side(&d, &p, &with) {
            Ok(x) => x,
            Err(e) => return fail(FAILED, e.to_string()),
        };
        return compare_report(format!("{la} -> {lb}"), "other", &compare(&a, &b), line);
    }
    let c = match working(line) {
        Ok(c) => c,
        Err(d) => return d,
    };
    let mine = match c.read() {
        Ok(s) => s,
        Err(e) => return fail(FAILED, e.to_string()),
    };
    let with = if with == "backup" { "backup" } else { "profile" };
    let other_path = if with == "profile" { c.origin() } else { c.backups().pop() };
    let Some(other) = other_path.and_then(|p| std::fs::read(p).ok()).and_then(|b| NativeSave::parse(&b).ok()) else {
        return fail(FAILED, if with == "profile" { "the profile this copy came from is not known or no longer there" } else { "this copy has no earlier state yet" });
    };
    // The copy is the "before" against its profile, the earlier state the "before" against the copy.
    let cmp = if with == "profile" { compare(&mine, &other) } else { compare(&other, &mine) };
    compare_report(if with == "profile" { "copy -> profile".to_string() } else { "earlier state -> copy".to_string() }, with, &cmp, line)
}

fn compare_report(head: String, with: &str, cmp: &crate::saves::compare::Comparison, _line: &args::Line) -> Done {
    let mut text = vec![head];
    for d in &cmp.diffs {
        text.push(format!("{}: {} -> {}", d.field.key(), d.field.shown(d.before), d.field.shown(d.after)));
    }
    for (p, x, y) in &cmp.car_changes {
        text.push(format!("{}: car {x:#010X} -> {y:#010X}", p.key()));
    }
    text.push(if cmp.same() { "no difference".into() } else { format!("{} bytes differ in all", cmp.bytes) });
    let diffs: Vec<Value> = cmp.diffs.iter().map(|d| json!({ "field": d.field.key(), "before": d.field.shown(d.before), "after": d.field.shown(d.after) })).collect();
    Done { code: OK, text, doc: json!({ "with": with, "same": cmp.same(), "bytes": cmp.bytes, "diffs": diffs, "unnamed_only": cmp.unnamed() }) }
}

/// `saves cars`: the cars a career slot can be changed to.
fn cars_cmd(line: &args::Line) -> Done {
    let parts = match catalogue(line) {
        Ok(p) => p,
        Err(d) => return d,
    };
    let g = arg(line, "game");
    let root = if g.is_empty() { ob_assets::qol::setup::game_root() } else { Some(PathBuf::from(g)) };
    let shown = root.and_then(|r| copy::car_names(&r)).unwrap_or_default();
    let mut text = Vec::new();
    let mut docs = Vec::new();
    for (h, n) in parts.swappable() {
        let name = shown.get(h).cloned().unwrap_or_else(|| n.clone());
        text.push(format!("{h:#010X}  {n:<12} {name}"));
        docs.push(json!({ "hash": h, "type": n, "name": name }));
    }
    Done { code: OK, text, doc: json!({ "cars": docs }) }
}

fn sets_cmd(line: &args::Line) -> Done {
    let d = dir(line);
    let action = match arg(line, "action").as_str() {
        "" => "list".to_string(),
        a => a.to_string(),
    };
    let name = arg(line, "set");
    let need = |what: &str| fail(USAGE, format!("`saves sets --action {what}` needs --set"));
    match action.as_str() {
        "list" => {
            let all = sets::list(&d);
            let mut text: Vec<String> = all.iter().map(|s| format!("{} - {}", s.name, s.members.join(", "))).collect();
            if text.is_empty() {
                text.push("No sets".into());
            }
            let doc: Vec<Value> = all.iter().map(|s| json!({ "name": s.name, "members": s.members })).collect();
            Done { code: OK, text, doc: json!({ "sets": doc }) }
        }
        "make" => {
            if name.is_empty() {
                return need("make");
            }
            let wanted: Vec<String> = arg(line, "members").split(',').map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect();
            let members: Vec<Working> = copy::copies(&d).into_iter().filter(|c| wanted.is_empty() || wanted.iter().any(|w| w.eq_ignore_ascii_case(&c.name))).collect();
            match sets::make(&d, &name, &members) {
                Ok(s) => Done { code: OK, text: vec![format!("Set {}: {}", s.name, s.members.join(", "))], doc: json!({ "name": s.name, "members": s.members }) },
                Err(e) => fail(FAILED, e.to_string()),
            }
        }
        "export" | "restore" | "remove" => {
            if name.is_empty() {
                return need(&action);
            }
            let Some(set) = sets::find(&d, &name) else { return fail(FAILED, format!("no set `{name}`")) };
            match action.as_str() {
                "export" => match sets::export(&set, std::path::Path::new(&arg(line, "to")), &profiles(line)) {
                    Ok(f) => Done { code: OK, text: vec![format!("Wrote {} profiles", f.len())], doc: json!({ "files": f.iter().map(|p| p.display().to_string()).collect::<Vec<_>>() }) },
                    Err(e) => fail(FAILED, e.to_string()),
                },
                "restore" => match sets::restore(&d, &set, &profiles(line)) {
                    Ok(n) => Done { code: OK, text: vec![format!("{n} working copies are back to the set")], doc: json!({ "restored": n }) },
                    Err(e) => fail(FAILED, e.to_string()),
                },
                _ => {
                    if !flag(line, "yes") {
                        return Done { code: OK, text: vec![format!("Nothing was removed. Give --yes to remove the set {}.", set.name)], doc: json!({ "removed": false }) };
                    }
                    match sets::remove(&set) {
                        Ok(()) => Done { code: OK, text: vec![format!("Removed the set {}", set.name)], doc: json!({ "removed": true }) },
                        Err(e) => fail(FAILED, e.to_string()),
                    }
                }
            }
        }
        o => fail(USAGE, format!("--action is list, make, export, restore or remove, not `{o}`")),
    }
}

fn show(line: &args::Line) -> Done {
    let n = arg(line, "name");
    let (p, d) = (profiles(line), dir(line));
    let copy_file = copy::find(&d, &n).map(|c| c.file);
    let (file, kind) = if flag(line, "profile") || (!flag(line, "copy") && copy_file.is_none()) {
        match copy::originals(&p).into_iter().find(|o| o.name.eq_ignore_ascii_case(&n)) {
            Some(o) => (o.file, "profile"),
            None => return fail(FAILED, format!("no profile `{n}`")),
        }
    } else {
        match copy_file {
            Some(f) => (f, "copy"),
            None => return fail(FAILED, format!("no working copy of `{n}`")),
        }
    };
    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(e) => return fail(FAILED, format!("{}: {e}", file.display())),
    };
    let problems = copy::check(&bytes);
    let Ok(save) = ob_formats::formats::native_save::NativeSave::parse(&bytes) else {
        let text = problems.iter().map(|p| p.text.clone()).collect();
        return Done { code: FAILED, text, doc: json!({ "error": "does not read" }) };
    };
    let pr = Profile::read(&save);
    let mut text = vec![
        format!("{} ({kind}): {} - {} - {} races - difficulty {}", pr.name, stage_label(pr.stage), money(pr.cash), pr.stats.races_entered, pr.settings.difficulty),
        format!("stages completed: {} of 8", pr.stages_done()),
    ];
    let mut cars = Vec::new();
    for c in pr.used_cars() {
        text.push(format!("{}: type {:#010X}, {} parts, {} performance parts, paint {:#X}, vinyls {:?}", c.place.key(), c.type_hash, c.parts.len(), c.fitted, c.paint, c.vinyls));
        cars.push(json!({ "place": c.place.key(), "id": c.id, "type": c.type_hash, "locked": c.locked, "parts": c.parts, "fitted": c.fitted, "paint": c.paint, "vinyls": c.vinyls, "spent": c.spent }));
    }
    text.push(format!("visit table: {} entries, {} visited; cash pickups {}; messages {}", pr.unlocks.visit_entries, pr.unlocks.visited, pr.unlocks.cash_pickups, pr.unlocks.inbox));
    for p in &problems {
        text.push(format!("check on open: {}{}", p.text, if p.error { " (the game cannot load it)" } else { "" }));
    }
    if problems.is_empty() {
        text.push("check on open: nothing found".into());
    }
    let stages: Vec<Value> = pr
        .stages
        .iter()
        .map(|g| json!({ "record": g.index + 1, "completed": g.completed, "wins": [g.normal_wins, g.sponsor_wins, g.url_wins], "outruns": g.outruns, "reputation": g.reputation }))
        .collect();
    let doc = json!({
        "name": pr.name, "source": kind, "stage": pr.stage, "cash": pr.cash,
        "races_entered": pr.stats.races_entered, "drive_time": pr.stats.drive_time,
        "stages": stages, "cars": cars,
        "unlocks": { "visits": pr.unlocks.visits, "visited": pr.unlocks.visited, "cash_pickups": pr.unlocks.cash_pickups, "legend_shown": pr.unlocks.legend_shown, "inbox": pr.unlocks.inbox },
        "settings": { "difficulty": pr.settings.difficulty, "autosave": pr.settings.autosave, "save_prompts": pr.settings.save_prompts, "volumes": pr.settings.volumes },
        "problems": problems.iter().map(|p| json!({ "error": p.error, "text": p.text })).collect::<Vec<_>>(),
    });
    Done { code: OK, text, doc }
}
