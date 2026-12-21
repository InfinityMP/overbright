//! `recomplauncher.json` (the file every release carries for RecompLauncher, docs/playing/recomplauncher.md): valid, and its game
//! settings in step with what Overbright really has. The one setting is the game language, which the game takes as
//! `--language <name>`; the file states nothing else (no `config`, `dumps` or `check`: see the doc).

use ob_settings::qol::language::{language_support, valid_language_name, Support};
use serde_json::Value;

fn file() -> Value {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../recomplauncher.json")).unwrap();
    serde_json::from_str(&text).expect("recomplauncher.json is valid JSON")
}

#[test]
fn language_setting_matches_the_languages_the_game_supports() {
    let f = file();
    assert_eq!(f["format"], 1);
    let settings = f["settings"].as_array().expect("settings");
    assert_eq!(settings.len(), 1, "the only game setting Overbright can state is the language");
    let s = &settings[0];
    assert_eq!(s["id"], "language");
    assert_eq!(s["in"], "args");
    let choices = s["choices"].as_array().unwrap();
    // The first choice adds nothing: the launcher's own choice (language.txt) stays in force.
    assert_eq!(choices[0]["args"].as_array().unwrap().len(), 0);
    let mut names = Vec::new();
    for c in &choices[1..] {
        let args: Vec<&str> = c["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
        assert_eq!(args.len(), 2, "{c}");
        assert_eq!(args[0], "--language");
        assert!(valid_language_name(args[1]), "{}", args[1]);
        assert_eq!(c["label"], args[1], "the label is the language's name");
        assert_eq!(language_support(args[1]), Support::Yes, "{} is offered but the engine cannot show it", args[1]);
        names.push(args[1].to_ascii_lowercase());
    }
    // Every language the engine can show is offered, once (the list the launcher's Game language row accepts).
    let mut want: Vec<String> =
        ["English", "French", "German", "Italian", "Spanish", "Dutch", "Swedish", "Danish"].map(|n| n.to_ascii_lowercase()).into();
    want.sort();
    names.sort();
    assert_eq!(names, want);
    // The game's flag is spelled as the file spells it.
    let cli = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/ob-game/src/shell/cli.rs")).unwrap();
    assert!(cli.contains("LANGUAGE_FLAG: &str = \"--language\""));
}

#[test]
fn nothing_is_stated_that_overbright_cannot_stand_behind() {
    let f = file();
    // options.txt is `key value`, which RecompLauncher's toml / ini / json editing cannot write: no `config`.
    assert!(f.get("config").is_none(), "options.txt is not a toml, ini or json file");
    // The game folder is checked by the launcher, not by a hash list or an id (the doc says why).
    for i in f["inputs"].as_array().unwrap() {
        assert!(i.get("check").is_none() && i.get("dumps").is_none(), "{i}");
    }
    // Every setting choice uses only what the file knows how to pass on.
    for s in f["settings"].as_array().unwrap() {
        assert!(s["id"].is_string() && s["label"].is_string() && s["choices"].is_array());
    }
}

/// The Infinity Launcher tells this fork's package from upstream's by `repo`: both have the same version names.
#[test]
fn the_package_names_the_fork_it_comes_from() {
    assert_eq!(file()["repo"], "InfinityMP/overbright");
    assert_eq!(ob_launcher::launcher::update_check::REPO, "InfinityMP/overbright", "updates come from the same place");
}
