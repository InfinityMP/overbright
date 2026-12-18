//! docs/modding/studio.md against the code: its "Keyboard and pad" table is the key table ([`KEYS`]) both ways, and
//! every chord the page names (Ctrl+K, Shift+F6, F5, ...) is one Studio's table or the map editor's table has.

use super::nav::KEYS;
use crate::editor::menu::KEYS as EDITOR_KEYS;

fn doc() -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/modding/studio.md");
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The cells of the table's "Keys" column: (pad cell, keys cell, does cell).
fn table_rows(doc: &str) -> Vec<(String, String, String)> {
    let at = doc.find("\n## Keyboard and pad\n").expect("a Keyboard and pad section");
    let rest = &doc[at + 1..];
    let end = rest[3..].find("\n## ").map_or(rest.len(), |e| e + 3);
    rest[..end]
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Pad") && !l.starts_with("|---"))
        .map(|l| {
            let c: Vec<&str> = l.trim_matches('|').split(" | ").map(str::trim).collect();
            assert_eq!(c.len(), 3, "a key table row with three cells: {l}");
            (c[0].to_string(), c[1].to_string(), c[2].to_string())
        })
        .collect()
}

/// A comma inside a chord (`Ctrl+,`) must not split the list.
const COMMA: &str = "Ctrl+COMMA";

/// The chords of a keys cell: split on `/`, `;` and `, `, without parentheses.
fn chords(cell: &str) -> Vec<String> {
    let mut s = cell.replace("Ctrl+,", COMMA);
    while let (Some(a), Some(b)) = (s.find('('), s.find(')')) {
        s.replace_range(a..=b, "");
    }
    s.split(['/', ';', ',']).map(|c| c.trim().to_string()).filter(|c| !c.is_empty() && c != "–").collect()
}

/// Where the page and the table word the same key differently.
fn alias(c: &str) -> &str {
    match c {
        "Right mouse button + WASD" => "RMB + WASD",
        "Menu key" => "Menu key",
        other => other,
    }
}

#[test]
fn studio_key_table_matches_the_doc_both_ways() {
    let doc = doc();
    let rows = table_rows(&doc);
    assert!(rows.len() >= 10, "the table has its rows");
    let doc_keys: Vec<String> = rows.iter().flat_map(|r| chords(&r.1)).map(|c| alias(&c).to_string()).collect();
    let mut code_keys = Vec::new();
    for k in KEYS.iter() {
        for c in chords(k.keys) {
            assert!(doc_keys.contains(&c), "the key table has `{c}` ({}), the Keyboard and pad table does not", k.word);
            code_keys.push(c);
        }
    }
    for c in &doc_keys {
        assert!(code_keys.contains(c), "the Keyboard and pad table names `{c}`, which the key table does not have");
    }
}

/// Chords written in the page's prose: `Ctrl+K`, `Shift+F6`, `Alt+←`, a lone `F5`.
fn prose_chords(doc: &str) -> Vec<String> {
    let mut out = Vec::new();
    let words = doc.split(|c: char| c.is_whitespace() || "(),;:`".contains(c) && c != '+');
    for w in words {
        let w = w.trim_matches(|c: char| ".*|".contains(c));
        let has_mod = ["Ctrl+", "Alt+", "Shift+"].iter().any(|m| w.starts_with(m));
        let fkey = w.len() >= 2
            && w.len() <= 3
            && w.starts_with('F')
            && w[1..].chars().all(|c| c.is_ascii_digit())
            && w[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n));
        if has_mod && w.len() > 4 || fkey {
            out.push(w.to_string());
        }
    }
    out
}

#[test]
fn every_chord_the_studio_page_names_exists_in_the_code() {
    let doc = doc();
    let mut known = String::new();
    for k in KEYS.iter() {
        known.push_str(k.keys);
        known.push('\n');
    }
    for b in EDITOR_KEYS {
        known.push_str(b.keys);
        known.push('\n');
    }
    // Keys only a page handles: Changes' multi-select (Shift+↓) and Runs' rename (F2) and Browser's export (Ctrl+E), area export (Ctrl+Shift+E) and bring back (Ctrl+I) and watch edits (Ctrl+Shift+W), in `shell.rs`.
    known.push_str("Shift+↓ F2 Shift+Tab Ctrl+E Ctrl+Shift+E Ctrl+I Ctrl+Shift+W");
    // The Data page's selection, copy and paste (`shell.rs`).
    known.push_str(" Shift+↑ Shift+← Shift+→ Ctrl+A Ctrl+C Ctrl+V");
    // The Strings tab's Add language and Add string (`shell.rs`, `keymap::LOCAL`).
    known.push_str(" Ctrl+Shift+L Ctrl+Shift+N");
    // World's Streaming tab (`shell.rs`, `keymap::LOCAL`).
    known.push_str(" Ctrl+Shift+J");
    // Engine sounds' Use for a car and Add a recording (`shell.rs`, `keymap::LOCAL`).
    known.push_str(" Ctrl+Shift+U Ctrl+Shift+A");
    // The Mod media chip's Add a file, Take out and Put back (`shell.rs`, `keymap::LOCAL`).
    known.push_str(" Ctrl+Shift+M Ctrl+Shift+T Ctrl+Shift+R");
    // Copy, cut and paste in every text field (`clip.rs`).
    known.push_str(" Ctrl+X Shift+Insert");
    // Looks' Repaint from blank and Pick in the 3D view (`shell.rs`).
    known.push_str(" Ctrl+B Ctrl+P Ctrl+R Ctrl+T"); // and its swap sides and slider / side by side (`looks::CTRL_KEYS`)
    for c in prose_chords(&doc) {
        if c.ends_with("number")
            || (c.len() == 6 && c.starts_with("Ctrl+") && c.ends_with(|d: char| d.is_ascii_digit()))
        {
            continue; // the rail's numbers, in the table as Ctrl+1 … Ctrl+0
        }
        let c = c.trim_end_matches(['.', '→']).to_string();
        let ok = known.contains(&c) || known.contains(c.trim_end_matches(['←', '→']));
        assert!(ok, "studio.md names the key `{c}`, which no key table has");
    }
}

/// The `overbright-studio` usage block of studio.md (the first code block).
fn usage(doc: &str) -> &str {
    let a = doc.find("```\noverbright-studio").expect("the usage block");
    let b = doc[a + 3..].find("```").expect("the end of the usage block");
    &doc[a..a + 3 + b]
}

#[test]
fn every_studio_flag_and_workspace_is_in_the_usage_block_both_ways() {
    let doc = doc();
    let usage = usage(&doc);
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bin/overbright-studio.rs");
    let src = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    // The flags the argument loop matches: `"--name" =>`.
    let mut flags = Vec::new();
    for l in src.lines() {
        let l = l.trim_start();
        if let Some(rest) = l.strip_prefix("\"--") {
            if let Some(end) = rest.find("\" =>") {
                flags.push(format!("--{}", &rest[..end]));
            }
        }
    }
    assert!(flags.len() >= 25, "read {} flags (the parser lost its place)", flags.len());
    for f in &flags {
        assert!(usage.contains(f.as_str()), "overbright-studio accepts `{f}`, the usage block of studio.md does not show it");
    }
    for w in usage.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).filter(|w| w.starts_with("--")) {
        assert!(flags.iter().any(|f| f == w), "the usage block shows `{w}`, which overbright-studio does not accept");
    }
    use super::workspace::Workspace;
    let line = usage.lines().find(|l| l.contains("--workspace")).expect("the --workspace line");
    for w in Workspace::ALL.into_iter().chain(Workspace::PAGES) {
        let n = w.name().to_ascii_lowercase();
        assert!(line.contains(&n), "the --workspace list does not name `{n}`");
    }
}

/// The page says how the keys are set and where they are kept, and every Settings row is in its table.
#[test]
fn the_settings_section_for_keys_and_pads_is_documented() {
    let doc = doc();
    assert!(doc.contains("Settings ▸ Keys and pads"));
    assert!(doc.contains("`[keys]` and `[pads]`"));
    assert!(doc.contains("| Keys and pads | Change… |"));
    // The map editor's commands and the page commands' pad buttons are in the section, and the docs say where the
    // keys as set show up.
    let flat = doc.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(!flat.contains("not rebindable yet"));
    for what in ["the map editor's (the tools", "A page's command can have a pad button too", "Help ▸ Controls, the legend row"] {
        assert!(flat.contains(what), "studio.md says: {what}");
    }
    for c in crate::studio::keymap::EDITOR {
        assert!(doc_mentions_editor_command(&flat, c.id), "{} is described in the section", c.id);
    }
    let editor_doc = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/modding/map-editor.md")).unwrap();
    assert!(editor_doc.contains("Settings ▸ Keys and pads") && editor_doc.contains("show the keys as set"));
}

/// The section's words for each editor command (its list of what can change).
fn doc_mentions_editor_command(doc: &str, id: &str) -> bool {
    let words: &[&str] = match id {
        "editor.frame" => &["Frame the selection"],
        "editor.top" | "editor.fit" => &["the top view and its fit"],
        "editor.hide" | "editor.isolate" | "editor.show_all" => &["Hide, Isolate and Show all"],
        "editor.collision" => &["the collision layer"],
        "editor.places" => &["the places layer"],
        "editor.snap" => &["the snap mode"],
        "editor.wall" | "editor.ground" => &["Draw wall and Draw ground"],
        "editor.drop" => &["Drop to the ground"],
        "editor.delete" => &["Delete"],
        "editor.prev_checkpoint" | "editor.next_checkpoint" => &["the previous and next checkpoint"],
        "editor.play" => &["Play / pause"],
        _ => &[],
    };
    !words.is_empty() && words.iter().all(|w| doc.contains(w))
}
