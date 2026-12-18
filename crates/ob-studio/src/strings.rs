//! The game's strings as Data rows (docs/modding/translations.md, docs/modding/studio.md "Strings"): one row per
//! string of a language, with the original's text, this mod's and another mod's above it. A mod's texts are a file per
//! language in its folder (`text/<language>/strings.toml`, a document of the mod's history, so every edit is an undo
//! step); the rows say for each text whether it is the original's, yours or another mod's, as the other kinds do
//! ([`crate::changes`], [`crate::records`]).
//!
//! * [`originals`]: the game's own strings of a language, with their label names.
//! * [`rows`]: the Changes-view rows, from the originals, this mod's file and the mods above it.
//! * [`plan`]: cells as typed into the file: all of them checked, or every refusal.
//! * [`lines`] / [`export`] / [`import`]: the translators' tables (CSV and PO).
//! * [`items`] / [`join`] / [`check`]: a file as the history's items (one per string).

use std::path::Path;

use ob_asset_format::strings::{self as fmt, Entry, Imported, Line, Table};

use crate::changes::{From, Row, Value};
use crate::data::{CellEdit, Refusal};

/// The kind's name in the Data grid.
pub const KIND: &str = "strings";

/// A row's key: `strings:0x881F8EFA`.
pub fn key_of(hash: u32) -> String {
    format!("{KIND}:{}", fmt::hash_word(hash))
}

/// The hash a row key names: `strings:0x…`, or `strings:LABEL_NAME` (a label, which may be a string the mod adds).
pub fn hash_of_key(key: &str) -> Option<u32> {
    let k = key.strip_prefix(KIND).and_then(|k| k.strip_prefix(':')).unwrap_or(key).trim();
    fmt::parse_hash(k)
        .filter(|_| k.starts_with("0x") || k.starts_with("0X"))
        .or_else(|| fmt::valid_label(k).then(|| ob_formats::formats::hash::bin_hash(k)))
}

/// The history document of `language` (any case): `text/<language>/strings.toml`.
pub fn file_of(language: &str) -> String {
    format!("text/{}/strings.toml", language.to_ascii_lowercase())
}

/// The language a document is the strings file of.
pub fn language_of_file(doc: &str) -> Option<&str> {
    let k = doc.strip_prefix("text/")?.strip_suffix("/strings.toml")?;
    fmt::valid_language_key(k).then_some(k)
}

/// The languages the strings can be written in for the mod in `dir`: the game's and the packs' (as the game lists
/// them), and those this mod adds, enabled or not.
pub fn known_languages(root: &Path, dir: &Path) -> Vec<String> {
    let mut known = ob_assets::qol::setup::installed_languages(root);
    if known.is_empty() {
        known.push(ob_assets::game_assets::DEFAULT_LANGUAGE.to_string());
    }
    if let Ok(rd) = std::fs::read_dir(dir.join("text")) {
        for e in rd.flatten() {
            let k = e.file_name().to_string_lossy().into_owned();
            let file = dir.join("text").join(&k).join("language.toml");
            if std::fs::read_to_string(&file)
                .ok()
                .is_some_and(|t| fmt::parse_language(&t).is_ok_and(|l| l.role == "player"))
                && !known.iter().any(|g| g.eq_ignore_ascii_case(&k))
            {
                known.push(k);
            }
        }
    }
    known
}

/// A language a mod adds: its name, its key and the manifest document (`text/<key>/language.toml`) with its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewLanguage {
    pub name: String,
    pub key: String,
    pub file: String,
    pub text: String,
}

/// Why a language cannot be added: the name is not one (`usage`), or the mod has it already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageRefusal {
    pub usage: bool,
    pub why: String,
}

/// The manifest of the language `name` the mod in `dir` would add (its strings come from English until the mod
/// translates them), or why it cannot: a name is letters, digits and `_` starting with a letter, the game must not
/// have the language already (`game_languages`: its files'), and the mod must not have added it before. Both the
/// command line (`strings addlanguage`) and Studio's Add language make the language this way.
pub fn new_language(name: &str, game_languages: &[String], dir: &Path) -> Result<NewLanguage, LanguageRefusal> {
    let name = name.trim().to_string();
    let key = name.to_ascii_lowercase();
    let refuse = |usage: bool, why: String| LanguageRefusal { usage, why };
    if !fmt::valid_language_key(&key)
        || name.len() > 32
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(refuse(true, "a language name is letters, digits and _, starting with a letter (Klingon)".into()));
    }
    if game_languages.iter().any(|g| g.eq_ignore_ascii_case(&name)) {
        return Err(refuse(
            true,
            format!("the game already has {name}; change its strings with `data set --kind strings`"),
        ));
    }
    let file = format!("text/{key}/language.toml");
    if dir.join(&file).is_file() {
        return Err(refuse(false, format!("{file} exists already; the mod has this language")));
    }
    let text = fmt::render_language(&name);
    Ok(NewLanguage { name, key, file, text })
}

/// The languages whose strings file a mod folder has or may have: the game's own and those a pack of the folder adds.
pub fn docs_of(dir: &Path) -> Vec<String> {
    let mut keys: Vec<String> = ["english", "french", "german", "italian", "spanish", "dutch", "swedish", "danish"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    if let Ok(rd) = std::fs::read_dir(dir.join("text")) {
        for e in rd.flatten() {
            let k = e.file_name().to_string_lossy().into_owned();
            if fmt::valid_language_key(&k) && !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    keys.iter().flat_map(|k| [file_of(k), format!("text/{k}/language.toml")]).collect()
}

/// One of the game's strings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Original {
    pub hash: u32,
    /// The label's name (from `Labels.bin`), when the game has it.
    pub label: Option<String>,
    pub text: String,
}

/// The game's strings of `language` as its files hold them (no pack): the language's own table, or English for a
/// language a pack adds. Sorted by label, then hash.
pub fn originals(root: &Path, language: &str) -> Result<Vec<Original>, String> {
    use ob_assets::frontend::feng::strings::Strings;
    let source = ob_assets::qol::setup::text_source(root, language);
    let read = |file: &str| Strings::load(root, file).map_err(|e| format!("{e:#}"));
    let table = read(&ob_assets::game_assets::text_file_of(&source))?;
    let labels = read("LANGUAGES/Labels.bin").ok();
    let mut v: Vec<Original> = table
        .map
        .into_iter()
        .map(|(hash, text)| {
            let label = labels
                .as_ref()
                .and_then(|l| l.get(hash))
                .filter(|n| fmt::valid_label(n) && fmt::label_matches(n, hash))
                .map(str::to_string);
            Original { hash, label, text }
        })
        .collect();
    v.sort_by(|a, b| (a.label.as_deref().unwrap_or("~"), a.hash).cmp(&(b.label.as_deref().unwrap_or("~"), b.hash)));
    Ok(v)
}

fn text_value(s: &str) -> toml::Value {
    toml::Value::String(s.to_string())
}

/// The rows of `language`: for every string the original's text, this mod's (`mine`) and the winner of the packs
/// above this one (`above`, weakest first). A string the mod adds (no original) is a row of its own.
pub fn rows(originals: &[Original], mine: &Table, above: &[(String, Table)]) -> Vec<Row> {
    let top = |hash: u32| above.iter().rev().find_map(|(p, t)| t.get(hash).map(|e| (p.clone(), e.text.clone())));
    let row = |hash: u32, label: Option<&str>, original: Option<&str>, added: bool| {
        let yours = mine.get(hash).map(|e| e.text.clone());
        let (from, game) = match (top(hash), &yours) {
            (Some((p, t)), _) => (From::Other(p), Some(t)),
            (None, Some(t)) => (From::Yours, Some(t.clone())),
            (None, None) => (From::Original, original.map(str::to_string)),
        };
        let label =
            label.map(str::to_string).or_else(|| mine.get(hash).and_then(|e| e.label.clone())).unwrap_or_default();
        Row {
            kind: KIND,
            key: key_of(hash),
            added,
            values: vec![
                Value {
                    field: "label".into(),
                    from: From::Original,
                    game: Some(text_value(&label)),
                    yours: None,
                    original: Some(text_value(&label)),
                },
                Value {
                    field: "text".into(),
                    from,
                    game: game.as_deref().map(text_value),
                    yours: yours.as_deref().map(text_value),
                    original: original.map(text_value),
                },
            ],
        }
    };
    let mut out: Vec<Row> = originals.iter().map(|o| row(o.hash, o.label.as_deref(), Some(&o.text), false)).collect();
    let known: std::collections::HashSet<u32> = originals.iter().map(|o| o.hash).collect();
    for e in mine.entries.iter().filter(|e| !known.contains(&e.hash)) {
        out.push(row(e.hash, e.label.as_deref(), None, true));
    }
    out
}

/// `edits` (cells as typed) applied to `file`: all of them checked, or every refusal. A text equal to the original's
/// removes the entry (the file then says nothing about it). A key that is a label the game does not have adds a string
/// of that name.
pub fn plan(file: &Table, originals: &[Original], edits: &[CellEdit]) -> Result<Table, Vec<Refusal>> {
    let mut out = file.clone();
    let mut bad = Vec::new();
    for e in edits {
        let refuse = |why: String| Refusal { row: e.key.clone(), column: "Text".into(), why };
        if e.field != "text" {
            bad.push(refuse(format!("{} cannot be changed here", e.field)));
            continue;
        }
        let Some(hash) = hash_of_key(&e.key) else {
            bad.push(refuse("is not a string: use 0x and the hash, or the label's name".into()));
            continue;
        };
        if let Some(why) = fmt::text_problem(&e.text) {
            bad.push(refuse(why));
            continue;
        }
        match originals.iter().find(|o| o.hash == hash) {
            Some(o) if o.text == e.text => {
                out.remove(hash);
            }
            Some(o) => out.set(hash, o.label.as_deref(), &e.text),
            None => {
                let name = e.key.strip_prefix(KIND).and_then(|k| k.strip_prefix(':')).unwrap_or(&e.key);
                let known = out.get(hash).and_then(|x| x.label.clone());
                match (fmt::valid_label(name) && fmt::label_matches(name, hash))
                    .then(|| name.to_string())
                    .or(known.clone())
                {
                    None if out.get(hash).is_none() => {
                        bad.push(refuse("the game has no such string: name it by its label to add one".into()))
                    }
                    label => out.set(hash, label.as_deref(), &e.text),
                }
            }
        }
    }
    if bad.is_empty() { Ok(out) } else { Err(bad) }
}

/// The history step's name for `edits`.
pub fn label(language: &str, edits: &[CellEdit]) -> String {
    match edits {
        [e] => format!("{language} {}", e.key.strip_prefix("strings:").unwrap_or(&e.key)),
        more => format!("{} {language} strings", more.len()),
    }
}

/// The file read from its text (an empty or absent file is an empty table). A file that does not read is an error;
/// an entry that is wrong is left out (the game's reader does the same).
pub fn read(text: &str) -> Result<Table, String> {
    if text.trim().is_empty() {
        return Ok(Table::default());
    }
    fmt::parse(text).map(|(t, _)| t)
}

/// The file as the history writes it.
pub fn write(table: &Table) -> String {
    if table.entries.is_empty() { String::new() } else { fmt::render(table) }
}

/// The history's items of a strings file: one per string (`string:0x…`), so two writers who changed different strings
/// both keep their change.
pub fn items(text: &str) -> Option<Vec<(String, String)>> {
    let t = fmt::parse(text).ok().map(|x| x.0).or_else(|| text.trim().is_empty().then(Table::default))?;
    Some(
        t.entries
            .iter()
            .map(|e| (format!("string:{}", fmt::hash_word(e.hash)), serde_json::json!([e.label, e.text]).to_string()))
            .collect(),
    )
}

/// The file made of `items` (as [`items`] gives them).
pub fn join(items: &[(String, String)]) -> Option<String> {
    let mut t = Table::default();
    for (k, v) in items {
        let hash = fmt::parse_hash(k.strip_prefix("string:")?)?;
        let (label, text): (Option<String>, String) = serde_json::from_str(v).ok()?;
        t.entries.push(Entry { hash, label, text });
    }
    Some(write(&t))
}

/// Whether `text` reads as a strings file.
pub fn check(text: &str) -> Result<(), String> {
    if text.trim().is_empty() { Ok(()) } else { fmt::parse(text).map(|_| ()) }
}

/// The lines of a translator's table: every original string, or only those the mod gives (`changed`), with the
/// original's text for reference and this mod's text (empty when it gives none).
pub fn lines(originals: &[Original], mine: &Table, changed: bool) -> Vec<Line> {
    let mut v: Vec<Line> = originals
        .iter()
        .filter(|o| !changed || mine.get(o.hash).is_some())
        .map(|o| Line {
            hash: o.hash,
            label: o.label.clone(),
            original: o.text.clone(),
            text: mine.get(o.hash).map(|e| e.text.clone()).unwrap_or_default(),
        })
        .collect();
    let known: std::collections::HashSet<u32> = originals.iter().map(|o| o.hash).collect();
    v.extend(mine.entries.iter().filter(|e| !known.contains(&e.hash)).map(|e| Line {
        hash: e.hash,
        label: e.label.clone(),
        original: String::new(),
        text: e.text.clone(),
    }));
    v
}

/// The table file's format, from its name (`.po` is PO, anything else CSV).
pub fn is_po(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("po") || e.eq_ignore_ascii_case("pot"))
}

/// A translator's table as text: PO for a `.po` file, CSV otherwise.
pub fn export(lines: &[Line], language: &str, as_po: bool) -> String {
    if as_po { fmt::po_write(lines, language) } else { fmt::csv_write(lines, ',') }
}

/// The strings of a translator's table (PO or CSV by `as_po`).
pub fn import(text: &str, as_po: bool, keep_empty: bool) -> Result<Imported, String> {
    if as_po { fmt::po_read(text, keep_empty) } else { fmt::csv_read(text, keep_empty) }
}

/// `table` with the strings of `got` put in: all checked against the game's strings (a hash the game lacks needs its
/// label), as the same cell edits `data set` makes.
pub fn edits_of(got: &Imported, file: &Table, originals: &[Original]) -> Vec<CellEdit> {
    got.entries
        .iter()
        .filter(|e| {
            let now = file
                .get(e.hash)
                .map(|x| x.text.as_str())
                .or_else(|| originals.iter().find(|o| o.hash == e.hash).map(|o| o.text.as_str()));
            now != Some(e.text.as_str())
        })
        .map(|e| CellEdit {
            key: match (&e.label, originals.iter().any(|o| o.hash == e.hash)) {
                (Some(l), false) => format!("{KIND}:{l}"),
                _ => key_of(e.hash),
            },
            field: "text",
            text: e.text.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests;
