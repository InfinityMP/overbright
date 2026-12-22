//! `hud export` on the real game: the native HUD as a starting layout, which reads back as no change at all (needs
//! the player's game files).

use ob_studio::cli;

mod testkit {
    #![allow(dead_code)]
    ob_testkit::bind!();
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_native_hud_exports_as_a_layout_that_changes_nothing() {
    let mut env = cli::Env::system();
    env.game = Some(testkit::game_root().into());
    let dir = ob_testkit::temp_dir(format!("ob-hud-export-{}", std::process::id()));
    let file = dir.join("frontend/ui/hud-layout.toml");
    let argv = |to: &str| -> Vec<String> { ["hud", "export", "--to", to].map(String::from).to_vec() };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = cli::run(&argv(&file.to_string_lossy()), &env, &mut out, &mut err);
    assert_eq!(code, cli::OK, "{}", String::from_utf8_lossy(&err));
    let text = std::fs::read_to_string(&file).unwrap();
    let (layout, bad) = ob_assets::hud_layout::parse(&text).unwrap();
    assert!(bad.is_empty(), "{bad:?}");
    for name in ob_assets::hud_layout::HUD_PACKAGES {
        let p = layout.of(name).unwrap_or_else(|| panic!("{name} missing"));
        assert!(p.len() > 5 && p.values().all(ob_assets::hud_layout::Adjust::is_identity), "{name}");
    }
    // A file that is there is never written over.
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(cli::run(&argv(&file.to_string_lossy()), &env, &mut out, &mut err), cli::FAILED);
    let _ = std::fs::remove_dir_all(&dir);
}
