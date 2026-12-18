//! `media list|add|check|remove|restore|export`: the sounds and movies in open formats a mod brings ([`crate::media_files`]), as the
//! Browser's Media chip has them.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{Done, Env, FAILED, OK, USAGE, args, fail, game_root};
use crate::media_files::{self as mf, Item, Named};

fn text<'a>(line: &'a args::Line, key: &str) -> &'a str {
    line.args.get(key).and_then(Value::as_str).unwrap_or_default().trim()
}

fn opt<'a>(line: &'a args::Line, key: &str) -> Option<&'a str> {
    Some(text(line, key)).filter(|t| !t.is_empty())
}

fn json_of(i: &Item) -> Value {
    json!({
        "kind": i.place.kind(), "place": i.place.describe(), "file": i.rel, "bytes": i.bytes,
        "what": i.what, "problem": i.problem,
    })
}

fn line_of(i: &Item) -> String {
    match &i.problem {
        None => format!("{} · {} · {}", i.place.describe(), i.rel, i.what),
        Some(p) => format!("{} · {} · does not play: {p}", i.place.describe(), i.rel),
    }
}

fn game(line: &args::Line, env: &Env) -> Option<PathBuf> {
    game_root(line, env).ok()
}

pub(super) fn run(name: &str, line: &args::Line, env: &Env, mod_dir: &Path) -> Done {
    let root = game(line, env);
    match name {
        "media.list" | "media.check" => {
            let words: Vec<String> = text(line, "text").to_lowercase().split_whitespace().map(str::to_string).collect();
            let all = mf::list(mod_dir, root.as_deref());
            let hits: Vec<&Item> = all.iter().filter(|i| words.iter().all(|w| line_of(i).to_lowercase().contains(w.as_str()))).collect();
            let bad = hits.iter().filter(|i| i.problem.is_some()).count();
            let mut out: Vec<String> = hits.iter().map(|i| line_of(i)).collect();
            out.push(format!(
                "{} media file{}{}{}",
                hits.len(),
                if hits.len() == 1 { "" } else { "s" },
                if bad > 0 { format!(", {bad} that the game would not use") } else { String::new() },
                if root.is_none() { " (no game folder: the places are not checked against the game)" } else { "" },
            ));
            let fails = name == "media.check" && bad > 0;
            Done {
                code: if fails { FAILED } else { OK },
                text: out,
                doc: json!({ "files": hits.iter().map(|i| json_of(i)).collect::<Vec<_>>(), "problems": bad, "checked_against_game": root.is_some() }),
            }
        }
        "media.add" => {
            let file = PathBuf::from(text(line, "file"));
            let named = Named {
                kind: text(line, "kind"),
                bank: text(line, "bank"),
                slot: opt(line, "slot"),
                entry: opt(line, "entry"),
                record: opt(line, "record"),
                name: text(line, "name"),
            };
            let place = match mf::place_of(&named) {
                Ok(p) => p,
                Err(e) => return fail(if e.usage { USAGE } else { FAILED }, e.why),
            };
            let audio = opt(line, "audio").map(PathBuf::from);
            match mf::add(mod_dir, root.as_deref(), &file, audio.as_deref(), &place) {
                Ok(a) => {
                    let mut out = vec![format!("{} → {} ({})", a.place.describe(), a.files.join(", "), a.what)];
                    if !a.checked {
                        out.push("note: no game folder was given, so the place was not checked against the game".into());
                    }
                    for r in &a.replaced {
                        out.push(format!("note: the mod also has {r}; take it out, only one file plays for a place"));
                    }
                    Done { code: OK, text: out, doc: json!({ "place": a.place.describe(), "files": a.files, "what": a.what, "also_in_mod": a.replaced, "checked_against_game": a.checked }) }
                }
                Err(e) => fail(if e.usage { USAGE } else { FAILED }, e.why),
            }
        }
        "media.remove" => {
            let Some(file) = opt(line, "file") else { return fail(USAGE, "--file is needed: the file as media list names it (audio/sounds/FE/FE_MB/3.wav)") };
            match mf::remove(mod_dir, file) {
                Ok(m) => Done {
                    code: OK,
                    text: vec![format!("{} taken out of the mod ({}); media restore puts it back", m.place, m.files.join(", "))],
                    doc: json!({ "place": m.place, "files": m.files }),
                },
                Err(e) => fail(if e.usage { USAGE } else { FAILED }, e.why),
            }
        }
        "media.restore" => match mf::restore(mod_dir) {
            Ok(m) => Done { code: OK, text: vec![format!("put back: {}", m.files.join(", "))], doc: json!({ "files": m.files }) },
            Err(e) => fail(if e.usage { USAGE } else { FAILED }, e.why),
        },
        "media.export" => {
            let Some(to) = opt(line, "to") else { return fail(USAGE, "--to is needed: the folder to write the files into") };
            match mf::export(mod_dir, root.as_deref(), Path::new(to)) {
                Ok(files) => Done {
                    code: OK,
                    text: vec![format!("{} media file{} written to {to}", files.len(), if files.len() == 1 { "" } else { "s" })],
                    doc: json!({ "files": files, "to": to }),
                },
                Err(e) => fail(FAILED, e),
            }
        }
        other => fail(USAGE, format!("`{other}` is not a media command")),
    }
}
