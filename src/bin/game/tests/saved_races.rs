//! Saved races in Quick Race (clone extra, docs/modding/saved-races.md): the mode strip lists a mod's race
//! presets only while one is supplied, the list plays one as a Quick Race, and no path of it touches a
//! career profile.
use super::*;
use crate::flow::race_setup::map_test_tests::sprint_mod;

const NEEDS: &str = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)";

fn strip(game: &Game) -> Vec<Action> {
    let Mode::Menu(Menu::Icons(m, _)) = game.icon_menu(MenuKind::QrMode) else { panic!("the strip") };
    m.options.iter().map(|o| o.action).collect()
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn without_a_preset_the_strip_is_the_originals() {
    let game = Game::new().unwrap();
    assert!(ob_assets::tools::map::saved_races().is_empty());
    assert!(game.saved_races().is_empty());
    let Mode::Menu(Menu::Icons(m, _)) = game.icon_menu(MenuKind::QrMode) else { panic!("the strip") };
    let native: Vec<_> = screens::QR_MODE_MENU.iter().map(|o| (o.icon, o.label, o.action)).collect();
    let got: Vec<_> = m.options.iter().map(|o| (o.icon, o.label, o.action)).collect();
    assert_eq!(got, native, "seven modes, nothing else");
    assert!(m.extra.is_empty());
}

#[test]
#[cfg_attr(any(not(ob_game), not(feature = "dev-harness")), ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)")]
fn a_preset_is_listed_and_played_without_touching_the_career() {
    let _ = NEEDS;
    let mut game = Game::new().unwrap();
    let (race, _) = sprint_mod(&game, "saved-races");
    let mut profile = Profile::new("SAVED_RACES");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    // The totals count loaded races as a native Quick Race does; they are statistics, not progress.
    let career = |p: &Profile| {
        format!(
            "{:?}",
            ((p.cash, p.stage, &p.completed, &p.filed, &p.tried, p.reputation), (&p.sponsors, p.races_entered, &p.stage_rep, &p.stage_done, &p.records))
        )
    };
    let before = career(&profile);
    game.profile = Some(profile);
    // The strip: the seven, then Saved Races.
    let acts = strip(&game);
    assert_eq!(acts.len(), 8);
    assert_eq!(acts[7], Action::SavedRaces);
    game.mode = game.icon_menu(MenuKind::QrMode);
    game.act(Action::SavedRaces, MenuKind::QrMode).unwrap();
    let Mode::Menu(Menu::Icons(m, MenuKind::SavedRaces)) = &game.mode else { panic!("the list") };
    assert_eq!(m.options.len(), 1);
    assert_eq!(m.extra[0][0].1, race.name);
    // Choose it: the car select, its route in the run.
    game.act(Action::SavedRace(0), MenuKind::SavedRaces).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::CarLot(_))));
    assert_eq!(game.sim.map_race.as_ref().map(|r| r.id.as_str()), Some("short"));
    // Back goes to the list, the route stays for the next try; the strip's Back clears it.
    game.menu_key(Key::Back).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::SavedRaces))));
    game.menu_key(Key::Back).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::QrMode))));
    assert!(game.sim.map_race.is_none());
    // Play it.
    game.mode = game.icon_menu(MenuKind::QrMode);
    game.act(Action::SavedRaces, MenuKind::QrMode).unwrap();
    game.act(Action::SavedRace(0), MenuKind::SavedRaces).unwrap();
    game.settings.players[0].ask_transmission = false;
    game.menu_key(Key::Accept).unwrap();
    let Mode::Race(r) = &game.mode else { panic!("on the grid") };
    assert!(r.quick, "a Quick Race");
    assert_eq!(r.route.checkpoints, race.checkpoints, "the preset's own route");
    assert!(game.race_flow.event.is_none(), "no career event entered");
    for _ in 0..120 {
        game.advance(1.0 / 60.0).unwrap();
    }
    assert!(game.race_flow.result.is_none());
    assert_eq!(career(game.profile.as_ref().unwrap()), before, "no career progress written");
    // A plain Quick Race afterwards runs the track's own route.
    game.mode = game.icon_menu(MenuKind::Main);
    game.act(Action::QuickRace, MenuKind::Main).unwrap();
    assert!(game.sim.map_race.is_none());
}

/// Writes the small pack the `qrsaved` shot lists, into the folder named by `SAVED_RACES_FIXTURE_DIR` (a maps folder
/// of a sandboxed data home): `cargo test --features dev-harness -- --ignored saved_race_shot_fixture`.
#[test]
#[cfg_attr(any(not(ob_game), not(feature = "dev-harness")), ignore = "needs NFSU2_ROOT and the dev-harness test sandbox")]
#[ignore = "writes the shot's fixture pack; run by hand with SAVED_RACES_FIXTURE_DIR set"]
fn saved_race_shot_fixture() {
    let dir = std::env::var_os("SAVED_RACES_FIXTURE_DIR").expect("SAVED_RACES_FIXTURE_DIR: the maps folder to write into");
    let game = Game::new().unwrap();
    let (mut race, _) = sprint_mod(&game, "saved-races");
    race.name = "Docks sprint".into();
    let m = ob_map::tools::map::format::MapMod { name: "Saved races fixture".into(), races: vec![race], ..Default::default() };
    let dir = std::path::PathBuf::from(dir);
    ob_map::tools::map::store::save(&dir, "saved-races", &m).unwrap();
    ob_map::tools::map::store::set_enabled(&dir, "saved-races", true).unwrap();
}
