//! `anim list`, `anim export`, `anim check` and `strings files` on the real game: what they print is what a mod starts from,
//! and the check names what the game would not take (needs the player's game files).

use ob_studio::cli;

mod testkit {
    #![allow(dead_code)]
    ob_testkit::bind!();
}

fn run(root: &str, words: &[&str]) -> (i32, String, String) {
    let argv: Vec<String> = words.iter().chain(&["--game", root]).map(|w| w.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = cli::run(&argv, &cli::Env::system(), &mut out, &mut err);
    (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_exported_file_is_one_the_game_takes_back() {
    let root = testkit::game_root().display().to_string();
    let s = ob_testkit::Scratch::new("anim-live");
    let dir = s.path().join("my-mod");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(ob_map::tools::map::store::FILE), "obmap 1\nname \"Mine\"\n").unwrap();
    let m = dir.display().to_string();
    let (code, units, err) = run(&root, &["anim", "list"]);
    assert_eq!(code, cli::OK, "{err}");
    for u in ["global", "world/L4RA", "cars/240SX", "scenes/ShopEnter1"] {
        assert!(units.lines().any(|l| l == u), "{u}: {units}");
    }
    let (code, one, err) = run(&root, &["anim", "list", "--unit", "scenes/shopenter1"]);
    assert_eq!(code, cli::OK, "{err}");
    assert!(one.contains("ZPM_Car1_t") && one.contains("scenes/ShopEnter1/events.toml"), "{one}");

    let to = |rel: &str| dir.join(rel).display().to_string();
    let path = to("scenes/ShopEnter1/anim/path.banks.toml");
    let export = ["anim", "export", "--unit", "scenes/ShopEnter1", "--channel", "ZPM_Car1_t", "--to", &path];
    assert_eq!(run(&root, &export).0, cli::OK);
    assert_ne!(run(&root, &export).0, cli::OK, "never over a file");
    let memcard = to("text/english/memcard.toml");
    let (code, _, err) = run(&root, &["strings", "files", "--file", "text/english/memcard.toml", "--to", &memcard]);
    assert_eq!(code, cli::OK, "{err}");
    let (code, events, _) = run(&root, &["anim", "export", "--unit", "scenes/ShopEnter1", "--file", "events.toml"]);
    assert!(code == cli::OK && events.contains("DOOR_POSITION"), "{events}");
    for (unit, file) in [("cars/240SX", "pivots.toml"), ("global", "scene-table.toml"), ("scenes/ShopEnter1", "scene.toml")] {
        let (code, text, err) = run(&root, &["anim", "export", "--unit", unit, "--file", file]);
        assert!(code == cli::OK && text.starts_with("schema = \"ob."), "{unit} {file}: {err}");
    }
    let (code, checked, err) = run(&root, &["anim", "check", "--mod", &m]);
    assert_eq!(code, cli::OK, "{checked}{err}");
    assert_eq!(checked.lines().filter(|l| l.ends_with(": used")).count(), 2, "{checked}");

    let event = "schema = \"ob.scene-events/1.0\"\nevent = [{ index = 900, frame = 1 }]\n";
    std::fs::write(to("scenes/ShopEnter1/events.toml"), event).unwrap();
    let (code, checked, _) = run(&root, &["anim", "check", "--mod", &m]);
    assert_eq!(code, cli::CHECKS, "{checked}");
    assert!(checked.contains("events.toml: not used"), "{checked}");

    assert_eq!(run(&root, &["anim", "list", "--unit", "cars/NOSUCH"]).0, cli::USAGE);
    assert_eq!(run(&root, &["anim", "export", "--unit", "global"]).0, cli::USAGE);
    assert_eq!(run(&root, &["strings", "files", "--file", "text/klingon/memcard.toml"]).0, cli::USAGE);
}
