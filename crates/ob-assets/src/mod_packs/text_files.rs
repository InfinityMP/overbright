//! The credits and the save messages from mod packs (docs/modding/translations.md): a pack's
//! `text/<language>/credits/<FILE>.toml` gives the lines of the Credits screen, its `text/<language>/memcard.toml` the
//! texts of the save dialogs. The strongest pack's file takes the original's place whole; one that does not read is
//! left out with one log line.

use std::path::Path;

use ob_asset_format::Refusal;
use ob_asset_format::text_files as fmt;

fn from_packs(game_path: &str, parse: fn(&str) -> Result<Vec<String>, Refusal>) -> Option<Vec<String>> {
    let item = fmt::item_of(game_path)?;
    for (pack, root) in super::overlay_roots().into_iter().rev() {
        let path = root.join(&item);
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        match parse(&text) {
            Ok(t) => return Some(t),
            Err(why) => super::ui_art::warn_once(
                format!("text:{}:{why}", path.display()),
                format_args!("mod pack {pack}: {item} is not used: {why}; the original's text stays"),
            ),
        }
    }
    None
}

/// Every credits and save-text file of the game as the file a mod changes it with: (path in a mod's folder, text).
pub fn originals(root: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for dir in ["CREDITS", "memcard"] {
        let Ok(rd) = ob_core::dir_order::read_dir(ob_core::game_fs::path(root, dir)) else { continue };
        let mut names: Vec<String> = rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
        names.sort();
        for n in names {
            let game_path = format!("{dir}/{n}");
            let text = fmt::file_text(&ob_core::game_fs::path(root, &game_path), &game_path);
            out.extend(fmt::item_of(&game_path).zip(text));
        }
    }
    out
}

/// The credits and save-text files of the mod folder `dir`: (path in the folder, its lines or why it is not used).
pub fn check_mod(dir: &Path) -> Vec<(String, Result<usize, String>)> {
    type Read = fn(&str) -> Result<Vec<String>, Refusal>;
    let mut out = Vec::new();
    let names = |d: &Path| -> Vec<String> {
        let Ok(rd) = ob_core::dir_order::read_dir(d) else { return Vec::new() };
        let mut v: Vec<String> = rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
        v.sort();
        v
    };
    for l in names(&dir.join("text")) {
        let credits = names(&dir.join("text").join(&l).join("credits")).into_iter().filter(|n| n.ends_with(".toml"));
        let files = credits.map(|n| (format!("text/{l}/credits/{n}"), fmt::parse_credits as Read));
        for (file, parse) in files.chain([(format!("text/{l}/memcard.toml"), fmt::parse_memcard as Read)]) {
            let path = dir.join(&file);
            if !path.is_file() {
                continue;
            }
            let read = std::fs::read_to_string(&path).map_err(|e| e.to_string());
            let lines = read.and_then(|t| parse(&t).map(|l| l.len()).map_err(|r| r.to_string()));
            out.push((file, lines));
        }
    }
    out
}

/// The lines of the credits file `game_path` (`CREDITS/UK_ENGLISH.TXT`).
pub fn credits(root: &Path, game_path: &str) -> Vec<String> {
    from_packs(game_path, fmt::parse_credits).unwrap_or_else(|| fmt::credits(&ob_core::game_fs::path(root, game_path)))
}

/// The save library's texts of the file `game_path` (`memcard/LOCALE_ENGLISH.loc`), by index.
pub fn memcard(root: &Path, game_path: &str) -> Vec<String> {
    from_packs(game_path, fmt::parse_memcard).unwrap_or_else(|| fmt::memcard(&ob_core::game_fs::path(root, game_path)))
}
