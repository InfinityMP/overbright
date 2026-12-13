//! Controls in Pause Menu (Controller extra, off = native): a race's pause
//! options (UI_PauseOptionsMain) list Controls after Player and open the
//! Controls page over the paused race; a binding changed there is the
//! game's at once and kept in the settings. The original's 0x4C3000 builds
//! the four categories only (docs/playing/controller-support.md).
use super::rivals_ahead::career_at;
use super::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

use ob_assets::handling::NEUTRAL;

/// A Quick Race sprint in a manual car, past its countdown (standing:
/// nothing pressed).
fn racing(pause_controls: bool) -> Box<Game> {
    let mut game = career_at(1, 0);
    game.settings.enh.pad.pause_controls = pause_controls;
    game.settings.players[0].manual = true;
    game.drop_drive();
    game.mode = game.icon_menu(MenuKind::Main);
    game.quick.tracks = game.quick_track_select(screens::QrMode::Sprint, 0.0);
    let e = game.quick_event(screens::QrMode::Sprint);
    game.quick.car = Some("PEUGOT".into());
    game.start_race(e, true, false).unwrap();
    assert!(matches!(game.mode, Mode::Race(_)), "racing ({})", flow_mode(&game.mode));
    for _ in 0..600 {
        game.advance(1.0 / 60.0).unwrap();
    }
    game
}

/// The race's pause, as its key opens it, then its Options.
fn pause_options(game: &mut Game) {
    let Mode::Race(r) = std::mem::replace(&mut game.mode, Mode::Explore) else { panic!("not racing") };
    game.sim.paused_race = Some(r);
    game.mode = game.icon_menu(MenuKind::RacePause);
    game.act(Action::Options, MenuKind::RacePause).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::PauseOptions(true)))), "{}", flow_mode(&game.mode));
}

fn actions(game: &Game) -> Vec<Action> {
    let Mode::Menu(Menu::Icons(m, _)) = &game.mode else { panic!("not an icon menu ({})", flow_mode(&game.mode)) };
    m.options.iter().map(|o| o.action).collect()
}

fn gear(game: &Game) -> usize {
    game.sim.drive.as_ref().and_then(|d| d.state.drivetrain.as_ref()).map_or(usize::MAX, |t| t.gear)
}

fn press(game: &mut Game, code: KeyCode) {
    game.key(code, &mut || {}).unwrap();
}

/// Off (the default): the pause's options are the original's four, and
/// free roam never offers Controls.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn off_keeps_the_four_pause_options() {
    testkit::game();
    assert!(!ob_settings::pad::extras::PadOptions::default().pause_controls);
    let mut game = racing(false);
    pause_options(&mut game);
    assert_eq!(actions(&game), screens::PAUSE_OPTIONS_MENU.map(|o| o.action).to_vec());
}

/// The Explore Mode pause's options, as its keys open them.
fn explore_pause_options(game: &mut Game) {
    game.mode = game.icon_menu(MenuKind::ExplorePause);
    game.act(Action::Options, MenuKind::ExplorePause).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::PauseOptions(false)))), "{}", flow_mode(&game.mode));
}

/// Explore Mode, option off: the four native options, no Controls.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn explore_off_keeps_the_four_pause_options() {
    testkit::game();
    let mut game = career_at(1, 0);
    assert!(!game.settings.enh.pad.pause_controls);
    explore_pause_options(&mut game);
    assert_eq!(actions(&game), screens::PAUSE_OPTIONS_MENU.map(|o| o.action).to_vec());
    // Off, the Controls action opens nothing.
    let before = flow_mode(&game.mode);
    game.act(Action::PauseSetting(4), MenuKind::PauseOptions(false)).unwrap();
    assert_eq!(flow_mode(&game.mode), before);
}

/// Explore Mode, option on: Controls after Player; the page over the paused
/// free roam; Back to the pause's options, Back again to the pause; and
/// nothing advances (world counter, sim clock) while the page is open, at
/// any frame rate.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn explore_on_opens_controls_and_freezes_the_world() {
    testkit::game();
    for fps in [30.0f32, 60.0, 120.0, 200.0] {
        let mut game = career_at(1, 0);
        game.settings.enh.pad.pause_controls = true;
        for _ in 0..30 {
            game.advance(1.0 / 60.0).unwrap();
        }
        explore_pause_options(&mut game);
        let acts = actions(&game);
        assert_eq!(acts.len(), 5);
        assert_eq!(acts[4], Action::PauseSetting(4));
        assert_eq!(acts[..4], screens::PAUSE_OPTIONS_MENU.map(|o| o.action));
        game.act(Action::PauseSetting(4), MenuKind::PauseOptions(false)).unwrap();
        let Mode::Menu(Menu::Controls(c)) = &game.mode else { panic!("not Controls ({})", flow_mode(&game.mode)) };
        assert_eq!(c.pause, Some(false));
        assert!(crate::render::frame::world_under(&game.mode, true));
        let (counter, sim) = (game.pacing.clocks.world_counter, game.pacing.clocks.sim_clock);
        for _ in 0..(fps as usize * 2) {
            game.advance(1.0 / fps).unwrap();
        }
        assert_eq!((game.pacing.clocks.world_counter, game.pacing.clocks.sim_clock), (counter, sim), "frozen at {fps} fps");
        assert!(matches!(game.mode, Mode::Menu(Menu::Controls(_))));
        press(&mut game, KeyCode::Escape);
        assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::PauseOptions(false)))), "{}", flow_mode(&game.mode));
        press(&mut game, KeyCode::Escape);
        assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::ExplorePause))), "{}", flow_mode(&game.mode));
    }
}

/// On: Controls after Player; the page over the paused race (the race
/// drawn under it, no garage); Shift Up rebound to E there; Back to the
/// pause's options; resumed, E shifts on the next tick, and the binding
/// is in the settings.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn on_opens_controls_over_the_paused_race() {
    testkit::game();
    let mut game = racing(true);
    pause_options(&mut game);
    let acts = actions(&game);
    assert_eq!(acts.len(), 5);
    assert_eq!(acts[4], Action::PauseSetting(4));
    assert_eq!(acts[..4], screens::PAUSE_OPTIONS_MENU.map(|o| o.action));
    game.act(Action::PauseSetting(4), MenuKind::PauseOptions(true)).unwrap();
    let Mode::Menu(Menu::Controls(c)) = &mut game.mode else {
        panic!("not the Controls page ({})", flow_mode(&game.mode))
    };
    assert_eq!(c.pause, Some(true));
    assert!(crate::render::frame::world_under(&game.mode, true), "the paused race stays drawn under the page");
    assert!(game.sim.paused_race.is_some());
    // Shift Up (row 4), primary column; Enter starts the capture, E binds.
    let row = screens::CONTROL_ROWS.iter().position(|r| r.1 == ob_sim::pad::act::SHIFT_UP).unwrap();
    for _ in 0..row {
        press(&mut game, KeyCode::ArrowDown);
    }
    press(&mut game, KeyCode::Enter);
    assert!(matches!(&game.mode, Mode::Menu(Menu::Controls(c)) if c.capturing && c.selected == row));
    press(&mut game, KeyCode::KeyE);
    assert!(matches!(&game.mode, Mode::Menu(Menu::Controls(c)) if !c.capturing && c.bound));
    assert_eq!(game.settings.keys[row][0], "E");
    // The settings file keeps it (it is written as the original's
    // Controls page writes it).
    let saved = options::Settings::load();
    assert_eq!(saved.keys[row][0], "E", "saved");
    press(&mut game, KeyCode::Escape);
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::PauseOptions(true)))), "{}", flow_mode(&game.mode));
    press(&mut game, KeyCode::Escape);
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::RacePause))), "{}", flow_mode(&game.mode));
    game.act(Action::ResumeRace, MenuKind::RacePause).unwrap();
    assert!(matches!(game.mode, Mode::Race(_)), "{}", flow_mode(&game.mode));
    let before = gear(&game);
    assert!(before >= NEUTRAL && before != usize::MAX, "a manual car: {before}");
    let tick = game.pacing.clocks.tick;
    game.input_at(tick, InputEvent::press(KeyCode::KeyE));
    game.input_at(tick + 3, InputEvent::KeyUp(KeyCode::KeyE));
    for _ in 0..60 {
        game.advance(1.0 / 60.0).unwrap();
    }
    assert_eq!(gear(&game), before + 1, "the new Shift Up key shifts");
}
