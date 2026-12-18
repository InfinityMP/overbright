//! The Data workspace on the command line: `data kinds` and `data show` read the grid's table
//! ([`crate::data::Grid`]), `data set` writes one cell as the same edit the grid makes ([`crate::data::op_for`])
//! through the ordinary edit path, so it is one undo step with a request, a diff and a dry run like any edit.

use serde_json::{Value, json};

use super::{AUTHOR, Done, Env, FAILED, Mod, NO_GAME, OK, USAGE, args, diff, fail, open_read};
use crate::history::{History, Outcome, disk};
use std::sync::Arc;
use crate::changes::From;
use crate::data::{self, Column, EXPERIMENTAL_NOTE, Grid, KINDS, RECORD_KINDS, TEXT_KINDS};
use crate::records;
use ob_asset_format::records as rec;

pub(super) fn run(name: &str, line: &args::Line, env: &Env, m: &Mod) -> Done {
    match open_read(m) {
        Ok((h, map)) => match name {
            "data.kinds" => kinds(line, env, m, &h, &map, &m.folder),
            _ => show(line, env, m, &h, &map, &m.folder),
        },
        Err(d) => d,
    }
}

/// The `--game` folder or the one the program knows.
fn game(line: &args::Line, env: &Env) -> Option<std::path::PathBuf> {
    line.flag("game").filter(|g| !g.is_empty()).map(std::path::PathBuf::from).or_else(|| env.game.clone())
}

/// The mod's overlay of the `kind` records and the game's original records.
pub(super) fn record_inputs(line: &args::Line, env: &Env, h: &History, kind: &str) -> Result<(rec::File, Vec<Vec<u8>>), Done> {
    let root = game(line, env).ok_or_else(|| {
        fail(NO_GAME, "the game folder is not known: give --game <folder>, set NFSU2_ROOT, or choose it once in the launcher")
    })?;
    let originals =
        (env.records)(&root, kind).map_err(|e| fail(NO_GAME, format!("the game's {kind} records do not load: {e}")))?;
    let originals = records::with_added_cars(kind, &originals, h.doc(crate::cars::FILE));
    let file = records::file_of(kind);
    let mine =
        records::read(kind, h.doc(file).unwrap_or_default()).map_err(|e| fail(FAILED, format!("{file} does not read: {e}")))?;
    Ok((mine, originals))
}

fn record_grid(line: &args::Line, env: &Env, h: &History, kind: &str) -> Result<Grid, Done> {
    let (mine, originals) = record_inputs(line, env, h, kind)?;
    let rows = records::rows(&originals, &mine, &rec::Stack::new());
    let kind = records::kind(kind).unwrap_or(records::CAR);
    Grid::from_rows(kind, &rows).ok_or_else(|| fail(FAILED, format!("no {kind} rows")))
}

fn from_word(f: &From) -> String {
    match f {
        From::Original => "original".into(),
        From::Yours => "yours".into(),
        From::Other(n) => format!("mod {n}"),
    }
}

fn ty_word(c: &Column) -> &'static str {
    match c.ty {
        data::Ty::Text => "text",
        data::Ty::Int { .. } => "int",
        data::Ty::Bool => "bool",
        data::Ty::Enum(_) => "enum",
        data::Ty::Vec3 => "vec3",
        data::Ty::Degrees => "degrees",
        data::Ty::Float { .. } => "float",
        data::Ty::Count(_) => "count",
    }
}

/// What the command line calls a value whose reaction to an unusual value was not traced (the save editor's word).
const EXPERIMENTAL: &str = "experimental";

fn column_json(c: &Column) -> Value {
    let mut v = json!({ "field": c.field, "label": c.label, "type": ty_word(c), "editable": c.editable });
    if c.experimental {
        v["experimental"] = json!(true);
    }
    v
}

fn kinds(line: &args::Line, env: &Env, m: &Mod, h: &History, map: &ob_map::tools::map::format::MapMod, pack: &str) -> Done {
    let list: Vec<Value> = data::all_kinds()
        .iter()
        .map(|k| {
            let rows = if TEXT_KINDS.contains(k) {
                super::strings::grid(line, env, m, h).map_or(0, |g| g.counts().0)
            } else if RECORD_KINDS.contains(k) {
                record_grid(line, env, h, k).map_or(0, |g| g.counts().0)
            } else {
                Grid::build(map, pack, k).map_or(0, |g| g.counts().0)
            };
            json!({ "kind": k, "rows": rows, "columns": data::columns(k).iter().map(column_json).collect::<Vec<_>>() })
        })
        .collect();
    let text = list
        .iter()
        .map(|k| {
            let cols: Vec<String> = k["columns"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| {
                    let f = c["field"].as_str()?;
                    Some(if c["experimental"] == true { format!("{f} ({})", EXPERIMENTAL) } else { f.to_string() })
                })
                .collect();
            format!("{:<10} {:>5} rows  {}", k["kind"].as_str().unwrap_or(""), k["rows"], cols.join(", "))
        })
        .collect();
    Done { code: OK, text, doc: json!({ "kinds": list }) }
}

/// The grid `--kind` names, narrowed by `--search`, `--filter` and `--sort` (what `data show` and `data export` use).
fn view(
    line: &args::Line,
    env: &Env,
    m: &Mod,
    h: &History,
    map: &ob_map::tools::map::format::MapMod,
    pack: &str,
) -> Result<Grid, Done> {
    let text = |k: &str| line.args.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let kind = text("kind");
    let built = if TEXT_KINDS.contains(&kind.as_str()) {
        Some(super::strings::grid(line, env, m, h)?)
    } else if RECORD_KINDS.contains(&kind.as_str()) { Some(record_grid(line, env, h, &kind)?) } else { Grid::build(map, pack, &kind) };
    let Some(mut g) = built else {
        let mut m = format!("--kind: no kind `{kind}`: use {}", data::all_kinds().join(" or "));
        if let Some(n) = crate::browse::did_you_mean(&kind, data::all_kinds()) {
            m.push_str(&format!(". Did you mean `{n}`?"));
        }
        let mut d = fail(USAGE, m);
        d.doc["error"]["reason"] = json!("bad_kind");
        return Err(d);
    };
    let columns = text("columns");
    if !columns.is_empty() {
        let words: Vec<&str> = columns.split(',').map(str::trim).filter(|w| !w.is_empty()).collect();
        let known = |w: &str| g.columns.iter().any(|c| c.field.eq_ignore_ascii_case(w) || c.label.eq_ignore_ascii_case(w));
        if let Some(w) = words.iter().find(|w| !known(w)) {
            let names: Vec<&str> = g.columns.iter().map(|c| c.field).collect();
            let mut d = fail(USAGE, format!("--columns: no column `{w}`: use {}", names.join(", ")));
            d.doc["error"]["reason"] = json!("bad_column");
            return Err(d);
        }
        g.keep_columns(&words);
    }
    let column = |word: &str| {
        g.columns.iter().position(|c| c.field.eq_ignore_ascii_case(word) || c.label.eq_ignore_ascii_case(word))
    };
    let bad_column = |word: &str, flag: &str| {
        let names: Vec<&str> = g.columns.iter().map(|c| c.field).collect();
        let mut d = fail(USAGE, format!("--{flag}: no column `{word}`: use {}", names.join(", ")));
        d.doc["error"]["reason"] = json!("bad_column");
        d
    };
    let search = text("search");
    let filter = text("filter");
    let sort = text("sort");
    let mut filters = Vec::new();
    if !filter.is_empty() {
        let Some((c, t)) = filter.split_once('=') else {
            return Err(fail(USAGE, "--filter: expected `column=text`"));
        };
        match column(c.trim()) {
            Some(i) => filters.push((i, t.to_string())),
            None => return Err(bad_column(c.trim(), "filter")),
        }
    }
    let sort_col = if sort.is_empty() {
        None
    } else {
        match column(&sort) {
            Some(i) => Some(i),
            None => return Err(bad_column(&sort, "sort")),
        }
    };
    g.set_search(&search);
    for (c, t) in &filters {
        g.set_filter(*c, t);
    }
    if let Some(c) = sort_col {
        g.sort_by(c);
        if line.args.get("desc").and_then(Value::as_bool).unwrap_or(false) {
            g.sort_by(c);
        }
    }
    Ok(g)
}

fn show(line: &args::Line, env: &Env, m: &Mod, h: &History, map: &ob_map::tools::map::format::MapMod, pack: &str) -> Done {
    let g = match view(line, env, m, h, map, pack) {
        Ok(g) => g,
        Err(d) => return d,
    };
    let (all, shown) = g.counts();
    let kind = g.kind;
    let mut rows = Vec::new();
    let mut lines = Vec::new();
    for i in 0..shown {
        let key = g.key(i).unwrap_or_default().to_string();
        let mut cells = serde_json::Map::new();
        let mut parts = Vec::new();
        for (c, col) in g.columns.iter().enumerate() {
            let Some(cell) = g.cell(i, c) else { continue };
            parts.push(cell.text.clone());
            cells.insert(
                col.field.to_string(),
                json!({ "text": cell.text, "from": from_word(&cell.from), "yours": cell.yours, "original": cell.original }),
            );
        }
        lines.push(format!("{key}  {}", parts.join(" | ")));
        rows.push(json!({ "key": key, "cells": cells }));
    }
    if rows.is_empty() {
        lines.push(format!("No {kind} rows{}", if all > 0 { " match" } else { "" }));
    }
    let experimental: Vec<&Column> = g.columns.iter().filter(|c| c.experimental).collect();
    if !experimental.is_empty() {
        let names: Vec<&str> = experimental.iter().map(|c| c.field).collect();
        lines.push(format!("{EXPERIMENTAL}: {} ({EXPERIMENTAL_NOTE})", names.join(", ")));
    }
    Done {
        code: OK,
        text: lines,
        doc: json!({
            "kind": g.kind, "total": all, "count": shown,
            "columns": g.columns.iter().map(column_json).collect::<Vec<_>>(), "rows": rows,
        }),
    }
}

/// The edit `data set` runs: the grid's op for the cell, as the request JSON the edit path takes.
pub(super) fn request(
    line: &args::Line,
    map: &ob_map::tools::map::format::MapMod,
    pack: &str,
) -> Result<Value, Done> {
    let t = |k: &str| line.args.get(k).and_then(Value::as_str).unwrap_or_default();
    if !KINDS.contains(&t("kind")) {
        let mut d = fail(USAGE, format!("--kind: no kind `{}`: use {}", t("kind"), KINDS.join(" or ")));
        d.doc["error"]["reason"] = json!("bad_kind");
        return Err(d);
    }
    if line.command.is_some_and(|c| c.name == "data.import") {
        return import_request(line, map, pack);
    }
    let op = data::op_for(map, pack, t("kind"), t("row"), t("field"), t("value")).map_err(|e| {
        let mut d = fail(FAILED, e.clone());
        d.doc["error"]["reason"] = json!("bad_value");
        d.doc["error"]["detail"] = json!(e);
        d
    })?;
    serde_json::to_value(&op).map_err(|e| fail(FAILED, e.to_string()))
}

/// `data export`: the table as `data show` narrows it, written as a CSV file to `--to` (never into the game's folder).
pub(super) fn export(line: &args::Line, env: &super::Env, m: &Mod) -> Done {
    let (h, map) = match open_read(m) {
        Ok(x) => x,
        Err(d) => return d,
    };
    let Some(to) = line.args.get("to").and_then(Value::as_str).filter(|t| !t.is_empty()) else {
        return fail(USAGE, "--to is needed: the CSV file to write");
    };
    let g = match view(line, env, m, &h, &map, &m.folder) {
        Ok(g) => g,
        Err(d) => return d,
    };
    let game = line.flag("game").filter(|g| !g.is_empty()).map(std::path::PathBuf::from).or_else(|| env.game.clone());
    match data::export_file(&g, std::path::Path::new(to), game.as_deref()) {
        Ok(()) => {
            let (all, shown) = g.counts();
            Done {
                code: OK,
                text: vec![format!("{to} written: {shown} of {all} {} rows", g.kind)],
                doc: json!({ "kind": g.kind, "file": to, "total": all, "count": shown }),
            }
        }
        Err(e) => fail(FAILED, e),
    }
}

/// The request `data import` runs: the cells of the CSV file `--from` that differ from the grid, as one group.
fn import_request(line: &args::Line, map: &ob_map::tools::map::format::MapMod, pack: &str) -> Result<Value, Done> {
    let t = |k: &str| line.args.get(k).and_then(Value::as_str).unwrap_or_default();
    let bad = |e: String| {
        let mut d = fail(FAILED, e.clone());
        d.doc["error"]["reason"] = json!("bad_value");
        d.doc["error"]["detail"] = json!(e);
        d
    };
    let Some(g) = Grid::build(map, pack, t("kind")) else {
        let mut d = fail(USAGE, format!("--kind: no kind `{}`: use {}", t("kind"), KINDS.join(" or ")));
        d.doc["error"]["reason"] = json!("bad_kind");
        return Err(d);
    };
    let text = data::read_file(std::path::Path::new(t("from"))).map_err(|e| fail(FAILED, e))?;
    let edits = g.import(&text).map_err(|r| bad(data::refusals_sentence(&r)))?;
    let ops = data::plan(map, pack, g.kind, &edits).map_err(|r| bad(data::refusals_sentence(&r)))?;
    let label = format!("Import {} cells", edits.len());
    serde_json::to_value(&ob_map::tools::map::ops::Op::Group { label, ops }).map_err(|e| fail(FAILED, e.to_string()))
}

/// Whether `data set` / `data import` name a record kind (their edits go to the mod's overlay file).
pub(super) fn is_record_edit(line: &args::Line) -> bool {
    line.args.get("kind").and_then(Value::as_str).is_some_and(|k| RECORD_KINDS.contains(&k))
}

/// `data set` / `data import` on a record kind: the cells go into the mod's overlay file (`records/<kind>.toml`) as one
/// step of the mod's history, every cell checked against its field's range (all or none).
pub(super) fn edit_records(line: &args::Line, env: &Env, m: &Mod) -> Done {
    match try_edit_records(line, env, m) {
        Ok(d) | Err(d) => d,
    }
}

fn try_edit_records(line: &args::Line, env: &Env, m: &Mod) -> Result<Done, Done> {
    let t = |k: &str| line.args.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let bad = |e: String| {
        let mut d = fail(FAILED, e.clone());
        d.doc["error"]["reason"] = json!("bad_value");
        d.doc["error"]["detail"] = json!(e);
        d
    };
    let dry = line.switch("dry-run");
    let mut h = open_for(m, dry)?;
    let cmd = line.command.map_or("", |c| c.name);
    let dyno = cmd.starts_with("dyno.");
    let kind = if dyno { records::CAR } else { records::kind(&t("kind")).unwrap_or(records::CAR) };
    let (mine, originals) = record_inputs(line, env, &h, kind)?;
    let rows = records::rows(&originals, &mine, &rec::Stack::new());
    let g = Grid::from_rows(kind, &rows).ok_or_else(|| fail(FAILED, format!("no {kind} rows")))?;
    let edits = if cmd == "dyno.beyond" {
        Vec::new()
    } else if dyno {
        let car = t("car");
        if crate::dyno::find(&originals, &car).is_none() {
            let mut d = fail(USAGE, format!("--car: no car `{car}` (see `data show --kind car`)"));
            d.doc["error"]["reason"] = json!("bad_row");
            return Err(d);
        }
        let Some(f) = crate::dyno::handles().into_iter().find(|h| h.key == t("field")).and_then(|h| rec::field(kind, &h.key)) else {
            let mut d = fail(USAGE, format!("--field: `{}` is not a value of the dyno (see `dyno show`)", t("field")));
            d.doc["error"]["reason"] = json!("bad_column");
            return Err(d);
        };
        vec![data::CellEdit { key: format!("car:{car}"), field: f.key.as_str(), text: t("value") }]
    } else if cmd == "data.import" {
        let text = data::read_file(std::path::Path::new(&t("from"))).map_err(|e| fail(FAILED, e))?;
        g.import(&text).map_err(|r| bad(data::refusals_sentence(&r)))?
    } else {
        let col = g.columns.iter().find(|c| c.field == t("field")).ok_or_else(|| {
            let mut d = fail(USAGE, format!("--field: no column `{}` (see `data show --kind {kind}`)", t("field")));
            d.doc["error"]["reason"] = json!("bad_column");
            d
        })?;
        vec![data::CellEdit { key: t("row"), field: col.field, text: t("value") }]
    };
    if dyno && cmd == "dyno.set" {
        crate::dyno::within(&mine, &originals, &edits).map_err(|r| bad(data::refusals_sentence(&r)))?;
    }
    let file = if cmd == "dyno.beyond" {
        match t("state").as_str() {
            "on" => crate::dyno::set_beyond(&mine, true),
            "off" => crate::dyno::set_beyond(&mine, false),
            other => return Err(fail(USAGE, format!("--state: `{other}` is not on or off"))),
        }
    } else {
        records::plan(&mine, &originals, &edits).map_err(|r| bad(data::refusals_sentence(&r)))?
    };
    let label = if cmd == "dyno.beyond" {
        format!("Beyond the original's limits {}", t("state"))
    } else if cmd == "data.import" {
        format!("Import {} cells", edits.len())
    } else {
        records::label(kind, &edits)
    };
    write_step(&mut h, dry, &label, &file, &originals, &edits)
}

/// The mod's history as an edit of its overlay files needs it: read only for a dry run.
pub(super) fn open_for(m: &Mod, dry: bool) -> Result<History, Done> {
    let docs = crate::mod_docs(&m.dir);
    if dry {
        History::open_read(&m.dir, &m.edir, &docs, Arc::new(disk::Real))
    } else {
        History::open(&m.dir, &m.edir, &docs, AUTHOR, Arc::new(disk::Real))
    }
    .map_err(|e| fail(FAILED, format!("{}: {e}", m.dir.display())))
}

/// The overlay `file` as one step named `label` of the mod's history (a dry run says what it would change): the step's
/// items, its diff, what the file's values are worth a warning for, and which of `edits` are experimental.
pub(super) fn write_step(
    h: &mut History,
    dry: bool,
    label: &str,
    file: &rec::File,
    originals: &[Vec<u8>],
    edits: &[data::CellEdit],
) -> Result<Done, Done> {
    let kind = file.kind.as_str();
    let file_name = records::file_of(kind);
    let before = h.doc(file_name).unwrap_or_default().to_string();
    let after = records::write(file);
    let warnings = rec::warnings(file, originals);
    let mut doc = json!({ "label": label, "warnings": warnings });
    // A career value whose reaction to an unusual value was not traced: said on its own line, not as a warning.
    let experimental: Vec<(&str, &str)> = edits
        .iter()
        .filter_map(|e| data::untraced(kind, e.field).map(|why| (e.field, why)))
        .collect();
    if !experimental.is_empty() {
        doc["experimental"] = json!(experimental.iter().map(|(f, why)| json!({ "field": f, "why": why })).collect::<Vec<_>>());
    }
    let experimental_lines = experimental.iter().map(|(f, why)| format!("  {EXPERIMENTAL}: {f}: {why}"));
    if after == before {
        doc["outcome"] = json!("unchanged");
        return Ok(Done { code: OK, doc, text: vec![format!("Nothing to change: {label}")] });
    }
    let items = diff::items(file_name, &before, &after);
    let lines = diff::lines(&before, &after, 2);
    doc["diff"] = json!({ "items": items, "lines": lines });
    let mut text: Vec<String> = items
        .iter()
        .map(|i| format!("  {} {}", i["change"].as_str().unwrap_or(""), i["item"].as_str().unwrap_or("")))
        .collect();
    text.extend(warnings.iter().map(|w| format!("  warning: {w}")));
    text.extend(experimental_lines);
    if dry {
        doc["outcome"] = json!("dry_run");
        text.insert(0, format!("Dry run, nothing written. {label} would change {} item(s):", items.len()));
        return Ok(Done { code: OK, doc, text });
    }
    if !h.writable() {
        let holder = match h.read_only_by() {
            Some(Some(o)) => format!("{} (process {})", o.program, o.pid),
            _ => "another program".to_string(),
        };
        let mut d = fail(super::BUSY, format!("{holder} has the mod open; nothing was changed"));
        d.doc["held_by"] = json!(holder);
        return Err(d);
    }
    let docs = std::collections::BTreeMap::from([(file_name.to_string(), Some(after))]);
    let seq = match h.transact(AUTHOR, label, None, &docs, None) {
        Ok(Outcome::Made(seq)) => seq,
        Ok(Outcome::Unchanged) => h.seq(),
        Ok(Outcome::Refused(why)) => return Err(fail(FAILED, format!("refused: {why}"))),
        Ok(o) => return Err(fail(FAILED, format!("not made: {o:?}"))),
        Err(e) => return Err(fail(FAILED, e.to_string())),
    };
    h.save().map_err(|e| fail(FAILED, format!("not saved: {e}")))?;
    doc["outcome"] = json!("made");
    doc["via"] = json!("file");
    doc["step"] = json!(seq);
    text.insert(0, format!("Made step {seq}: {label}"));
    Ok(Done { code: OK, doc, text })
}
