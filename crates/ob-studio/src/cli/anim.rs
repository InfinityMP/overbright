//! The animation and text files on the command line (docs/modding/animation.md, docs/modding/translations.md):
//! `anim list` names what the game animates, `anim export` writes a channel or a scene file to start a mod's from,
//! `anim check` says what the game takes of the mod's, and `strings files` gives the credits and save texts.

use std::path::Path;

use ob_asset_format::anim::keys;
use ob_assets::mod_packs::{anims, text_files};
use serde_json::{Value, json};

use super::{CHECKS, Done, Env, FAILED, Mod, NO_GAME, OK, USAGE, args, fail, game_root};

fn arg<'a>(line: &'a args::Line, k: &str) -> Option<&'a str> {
    line.args.get(k).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// The text of a file, printed or written to `--to` (never over a file).
fn give(line: &args::Line, what: &str, text: String) -> Result<Done, Done> {
    let Some(to) = arg(line, "to") else {
        let lines = text.lines().map(str::to_string).collect();
        return Ok(Done { code: OK, doc: json!({ "name": what, "file": text }), text: lines });
    };
    let path = Path::new(to);
    if path.exists() {
        return Err(fail(FAILED, format!("{to} exists already; the export never writes over a file")));
    }
    if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d).map_err(|e| fail(FAILED, format!("{}: {e}", d.display())))?;
    }
    std::fs::write(path, &text).map_err(|e| fail(FAILED, format!("{to}: {e}")))?;
    Ok(Done { code: OK, doc: json!({ "name": what, "to": to }), text: vec![format!("{to}: {what}")] })
}

/// The unit as the game's files spell it.
fn unit_of(root: &Path, unit: &str) -> Result<String, Done> {
    let units = anims::units(root);
    let found = units.iter().find(|u| u.eq_ignore_ascii_case(unit)).cloned();
    found.ok_or_else(|| fail(USAGE, format!("--unit: the game animates nothing named {unit}; `anim list` names them")))
}

pub(super) fn list(line: &args::Line, env: &Env) -> Done {
    list_of(line, env).unwrap_or_else(|d| d)
}

fn list_of(line: &args::Line, env: &Env) -> Result<Done, Done> {
    let root = game_root(line, env)?;
    let Some(unit) = arg(line, "unit") else {
        let units = anims::units(&root);
        return Ok(Done { code: OK, doc: json!({ "count": units.len(), "units": units }), text: units });
    };
    let unit = unit_of(&root, unit)?;
    let o = anims::original(&root, &unit).map_err(|e| fail(NO_GAME, e))?;
    let mut text: Vec<String> = o.files.iter().map(|f| f.0.clone()).collect();
    text.extend(o.channels.iter().map(|(n, k)| format!("{n}: {} frames of {} values", k.frames, k.width)));
    text.extend(o.undecoded.iter().map(|n| format!("{n}: cannot be changed (this version does not read it)")));
    let channels: Vec<Value> =
        o.channels.iter().map(|(n, k)| json!({ "name": n, "frames": k.frames, "width": k.width, "slots": k.slots })).collect();
    let files: Vec<&String> = o.files.iter().map(|f| &f.0).collect();
    let doc = json!({ "unit": unit, "files": files, "channels": channels, "not_read": o.undecoded });
    Ok(Done { code: OK, doc, text })
}

pub(super) fn export(line: &args::Line, env: &Env) -> Done {
    export_of(line, env).unwrap_or_else(|d| d)
}

fn export_of(line: &args::Line, env: &Env) -> Result<Done, Done> {
    let root = game_root(line, env)?;
    let unit = unit_of(&root, arg(line, "unit").unwrap_or_default())?;
    let o = anims::original(&root, &unit).map_err(|e| fail(NO_GAME, e))?;
    match (arg(line, "channel"), arg(line, "file")) {
        (Some(c), None) => {
            let found = o.channels.iter().find(|x| x.0 == c).cloned();
            let found = found.ok_or_else(|| fail(USAGE, format!("--channel: {unit} has no channel {c} that can be changed")))?;
            give(line, c, keys::write(&[found]))
        }
        (None, Some(f)) => {
            let found = o.files.into_iter().find(|x| x.0.rsplit('/').next() == Some(f) || x.0.ends_with(&format!(".{f}")));
            let (name, text) = found.ok_or_else(|| fail(USAGE, format!("--file: {unit} has no file {f}; `anim list` names them")))?;
            give(line, &name, text)
        }
        _ => Err(fail(USAGE, "give one of --channel and --file".to_string())),
    }
}

pub(super) fn check(line: &args::Line, env: &Env, m: &Mod) -> Done {
    let root = match game_root(line, env) {
        Ok(r) => r,
        Err(d) => return d,
    };
    let mut items = Vec::new();
    let mut text = Vec::new();
    let mut bad = false;
    let mut add = |file: String, used: usize, refused: Vec<String>| {
        text.push(format!("{file}: {}", if used > 0 { "used" } else { "not used" }));
        text.extend(refused.iter().map(|r| format!("  {r}")));
        bad |= !refused.is_empty();
        items.push(json!({ "file": file, "used": used, "refused": refused }));
    };
    for c in anims::check_mod(&root, &m.dir) {
        add(c.file, c.used, c.refused);
    }
    for (file, lines) in text_files::check_mod(&m.dir) {
        match lines {
            Ok(n) => add(file, n, Vec::new()),
            Err(why) => add(file, 0, vec![why]),
        }
    }
    if items.is_empty() {
        text.push("The mod changes no animation, scene, credits or save text.".into());
    }
    Done { code: if bad { CHECKS } else { OK }, doc: json!({ "count": items.len(), "items": items }), text }
}

/// `strings files`: the credits and save-text files, or one of them.
pub(super) fn texts(line: &args::Line, env: &Env) -> Done {
    let give_one = || -> Result<Done, Done> {
        let root = game_root(line, env)?;
        let all = text_files::originals(&root);
        let Some(file) = arg(line, "file") else {
            if arg(line, "to").is_some() {
                return Err(fail(USAGE, "--to needs --file".to_string()));
            }
            let names: Vec<String> = all.into_iter().map(|f| f.0).collect();
            return Ok(Done { code: OK, doc: json!({ "count": names.len(), "files": names }), text: names });
        };
        let found = all.into_iter().find(|f| f.0 == file);
        let (name, text) = found.ok_or_else(|| fail(USAGE, format!("--file: the game has no {file}; `strings files` names them")))?;
        give(line, &name, text)
    };
    give_one().unwrap_or_else(|d| d)
}
