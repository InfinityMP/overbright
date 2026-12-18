//! `hud packages` and `hud fonts --format toml` on the real game: what they print is what a mod starts from (needs the
//! player's game files).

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
fn a_package_and_one_of_its_objects_are_printed_as_the_file_a_mod_starts_from() {
    let root = testkit::game_root().display().to_string();
    let (code, names, err) = run(&root, &["hud", "packages"]);
    assert_eq!(code, cli::OK, "{err}");
    assert!(names.lines().any(|l| l.trim_end_matches(".fng").trim() == "HUD_SingleRace"), "{names}");

    let (code, whole, err) = run(&root, &["hud", "packages", "--package", "HUD_SingleRace"]);
    assert_eq!(code, cli::OK, "{err}");
    ob_asset_format::ui::readable("frontend/ui/packages/HUD_SingleRace.toml", &whole).unwrap();
    let id = whole.lines().find_map(|l| l.strip_prefix("id = ")).expect("an object's id").trim().to_string();

    let (code, one, err) = run(&root, &["hud", "packages", "--package", "HUD_SingleRace", "--object", &id]);
    assert_eq!(code, cli::OK, "{err}");
    ob_asset_format::ui::readable("frontend/ui/packages/HUD_SingleRace.toml", &one).unwrap();
    assert_eq!(one.lines().filter(|l| l.trim() == "[[object]]").count(), 1);
    assert!(one.len() < whole.len() / 4);

    // Written once, never over a file.
    let to = std::env::temp_dir().join(format!("ob-menus-live-{}.toml", std::process::id()));
    let words = ["hud", "packages", "--package", "HUD_SingleRace", "--object", &id, "--to", to.to_str().unwrap()];
    assert_eq!(run(&root, &words).0, cli::OK);
    assert_eq!(std::fs::read_to_string(&to).unwrap().trim_end(), one.trim_end());
    assert_ne!(run(&root, &words).0, cli::OK);
    std::fs::remove_file(&to).unwrap();

    assert_eq!(run(&root, &["hud", "packages", "--package", "NO_SUCH"]).0, cli::USAGE);
    assert_eq!(run(&root, &["hud", "packages", "--object", "1"]).0, cli::USAGE);
}
