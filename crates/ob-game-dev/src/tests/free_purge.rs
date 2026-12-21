//! Free Nitrous Purge (`enh.free_purge`, opt-in, not native; docs/playing/native-deviations.md).
use crate::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// Free roam on the Peugeot with a 5 s tank, the Nitrous key (Left Alt) held `secs` with the gas
/// `gas` (Up arrow) at the display rate `fps`; the tank after. Returns (tank, shot still running).
fn hold(option: bool, gas: bool, secs: f32, fps: u32) -> (ob_assets::nitrous::Tank, f32) {
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("FREE_PURGE_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.explore(None).unwrap();
    assert!(game.settings.enh.parse("enh.free_purge", if option { "1" } else { "0" }));
    game.settings.apply_enhancements();
    game.sim.drive.as_mut().unwrap().state.nitrous = Some(ob_assets::nitrous::Tank::new(5.0, 1));
    let dt = 1.0 / fps as f32;
    // The key goes down on the first frame; the car stands still.
    game.platform.keys.clear();
    game.platform.keys.insert(KeyCode::AltLeft);
    if gas {
        game.platform.keys.insert(KeyCode::ArrowUp);
    }
    let mut top_speed = 0.0f32;
    for _ in 0..(secs * fps as f32).round() as u32 {
        game.step_for(dt).unwrap();
        top_speed = top_speed.max(game.sim.drive.as_ref().unwrap().state.speed().abs());
    }
    let tank = game.sim.drive.as_ref().unwrap().state.nitrous.unwrap();
    (tank, top_speed)
}

/// Option on, the gas released: a held Nitrous key purges and the tank stays full at every display
/// rate; the shot keeps running. Option off (native): the tank drains by the clock at every rate
/// (3 s of 5). Gas pressed from standing: drains with the option on, too (no free power).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_released_gas_purge_leaves_the_tank_untouched() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    let mut off = Vec::new();
    for fps in [30, 60, 120, 200] {
        let (native, _) = hold(false, false, 3.0, fps);
        assert!(native.running.is_some_and(|t| (t - 3.0).abs() < 0.1), "{fps} fps native: the shot drains: {native:?}");
        off.push(native.running);
        let (free, _) = hold(true, false, 3.0, fps);
        // The shot's start scores SPRAY SHOW (+100 points: a small refill, native), which only adds.
        assert!(free.left >= 20000 && free.left <= 20000 + 1400, "{fps} fps: the tank is untouched: {free:?}");
        assert_eq!(free.running, Some(0.0), "{fps} fps: the shot's clock stood still: {free:?}");
        // Gas pressed: never free (the car is under 5 mph at first, then over it).
        let (gassed, speed) = hold(true, true, 1.5, fps);
        assert!(speed > 1.0, "{fps} fps: the car moved ({speed})");
        assert!(gassed.running.is_some_and(|t| t > 1.0), "{fps} fps: gas pressed drains: {gassed:?}");
    }
    // The native drain is the same at every rate (the 60 Hz tick pattern).
    assert!(off.iter().all(|t| (t.unwrap() - 3.0).abs() < 0.02), "native drain differs by rate: {off:?}");
}
