//! The game's strings from mod packs (docs/modding/translations.md, docs/modding/asset-format/text.md §3.8): a pack
//! may replace or add strings of a language, by the hash of the label (or the label's name), and may add a language.
//!
//! * `text/<language>/strings.toml` (`ob.strings/1.0`): per language, the strings the pack changes. The packs are read
//!   weakest first and the stronger pack's text wins; the original's table is the base.
//! * `text/<language>/language.toml` (`ob.language/1.0`): a language the game folder does not have. Its table starts
//!   from the English one (a string it does not give reads English, §3.8 step 2), its fonts and glyph pages are the
//!   English file's plus the pack's own UI fonts (`text/<language>/fonts/`, [`super::ui_art`]).
//!
//! No pack, or no such file: nothing changes. A file that does not read is left out whole, an entry that is wrong
//! alone; each is logged once with the pack, the file and the reason, and the original's text stays.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use ob_asset_format::strings::{self as fmt, Table};

use crate::frontend::feng::strings::Strings;

/// The key of a language as pack folders spell it: lower case.
pub fn key_of(language: &str) -> String {
    language.to_ascii_lowercase()
}

/// A pack's strings file for the language `key`.
pub fn file_of(root: &Path, key: &str) -> PathBuf {
    root.join("text").join(key).join("strings.toml")
}

/// A pack's language manifest for `key`.
pub fn language_file_of(root: &Path, key: &str) -> PathBuf {
    root.join("text").join(key).join("language.toml")
}

static PACKS: RwLock<Vec<(String, PathBuf)>> = RwLock::new(Vec::new());

/// Mounts the packs (weakest first, as `mod_packs::mount` has them).
pub fn mount(roots: &[(String, PathBuf)]) {
    *PACKS.write().unwrap_or_else(|e| e.into_inner()) = roots.to_vec();
}

fn packs() -> Vec<(String, PathBuf)> {
    super::with_test_mod(PACKS.read().unwrap_or_else(|e| e.into_inner()).clone())
}

/// One pack's table for `key`: None when the pack has no such file or it does not read (logged once).
pub fn read_pack(pack: &str, root: &Path, key: &str) -> Option<Table> {
    let path = file_of(root, key);
    let meta = std::fs::metadata(&path).ok()?;
    let why_not = |why: String| {
        super::ui_art::warn_once(
            format!("strings:{}:{why}", path.display()),
            format_args!("mod pack {pack}: text/{key}/strings.toml is not used: {why}; the original's strings stay"),
        );
        None
    };
    if !meta.is_file() || meta.len() > fmt::MAX_BYTES {
        return why_not(format!("not a file or larger than {} bytes", fmt::MAX_BYTES));
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => return why_not(e.to_string()),
    };
    match fmt::parse(&text) {
        Ok((t, bad)) => {
            for (which, why) in bad {
                super::ui_art::warn_once(
                    format!("strings:{}:{which}:{why}", path.display()),
                    format_args!(
                        "mod pack {pack}: text/{key}/strings.toml {which} is not used: {why}; the original's text stays"
                    ),
                );
            }
            Some(t)
        }
        Err(why) => why_not(why),
    }
}

/// The mounted packs' tables for `key`, weakest first: (pack id, table).
pub fn layers(key: &str) -> Vec<(String, Table)> {
    packs().into_iter().filter_map(|(id, root)| read_pack(&id, &root, key).map(|t| (id, t))).collect()
}

/// A language a pack adds (the game folder has no file of that name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub key: String,
    /// The name players read (`language.toml`).
    pub name: String,
    pub pack: String,
}

/// The languages the mounted packs add to `game_languages` (the names of the game folder's language files, any
/// case): a `text/<key>/language.toml` of role `player` whose key no game file has. The stronger pack's manifest of a
/// key counts. Sorted by key.
pub fn added_languages(game_languages: &[String]) -> Vec<Added> {
    let mut by_key: HashMap<String, Added> = HashMap::new();
    for (pack, root) in packs() {
        let Ok(rd) = ob_core::dir_order::read_dir(root.join("text")) else { continue };
        for e in rd.flatten() {
            let key = e.file_name().to_string_lossy().into_owned();
            if !fmt::valid_language_key(&key) || game_languages.iter().any(|g| g.eq_ignore_ascii_case(&key)) {
                continue;
            }
            let file = language_file_of(&root, &key);
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            match fmt::parse_language(&text) {
                Ok(l) if l.role == "player" => {
                    by_key.insert(key.clone(), Added { key, name: l.name, pack: pack.clone() });
                }
                Ok(_) => {}
                Err(why) => super::ui_art::warn_once(
                    format!("language:{}:{why}", file.display()),
                    format_args!(
                        "mod pack {pack}: text/{key}/language.toml is not used: {why}; the language is not offered"
                    ),
                ),
            }
        }
    }
    let mut v: Vec<Added> = by_key.into_values().collect();
    v.sort_by(|a, b| a.key.cmp(&b.key));
    v
}

/// The name a language is listed by: its manifest's name when that is the key in other case (`Klingon` for
/// `klingon`), else the key capitalised. Letters and digits only, as a language name in a path must be.
pub fn list_name(a: &Added) -> String {
    if a.name.eq_ignore_ascii_case(&a.key) && a.name.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return a.name.clone();
    }
    let mut c = a.key.chars();
    c.next().map_or_else(String::new, |f| std::iter::once(f.to_ascii_uppercase()).chain(c).collect())
}

/// Puts the packs' strings over `strings`, the table of the game's text file for `language`. A language no game file
/// has starts from the English table the caller loaded. The weakest pack first, so the strongest wins; the English
/// strings a pack adds reach another language that lacks the key (§3.8 step 2).
pub fn apply(strings: &mut Strings, language: &str, game_has_it: bool) {
    let key = key_of(language);
    let english = layers("english");
    let own = if key == "english" { Vec::new() } else { layers(&key) };
    if key != "english" {
        // Keys of English that this language's table lacks: a language a pack adds has none of its own, an imported
        // one has them all, so only a key a pack added is lacking.
        for (_, t) in &english {
            for e in &t.entries {
                if !game_has_it || !strings.map.contains_key(&e.hash) {
                    strings.map.entry(e.hash).or_insert_with(|| e.text.clone());
                }
            }
        }
        if !game_has_it {
            // The English pack overrides sit on the English base the caller loaded.
            for (_, t) in &english {
                for e in &t.entries {
                    strings.map.insert(e.hash, e.text.clone());
                }
            }
        }
    }
    let layers = if key == "english" { english } else { own };
    for (_, t) in &layers {
        for e in &t.entries {
            strings.map.insert(e.hash, e.text.clone());
        }
    }
}

#[cfg(test)]
mod tests;
