//! Drift Stability Off (`enh.drift_stability_off`, opt-in, not native; docs/playing/native-deviations.md, #554).
use crate::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

fn new_game(option: bool, player_off: bool) -> Game {
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("DRIFT_STAB_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    assert!(game.settings.enh.parse("enh.drift_stability_off", if option { "1" } else { "0" }));
    game.settings.players[0].stability_off = player_off;
    game
}

/// A Quick Race of `mode` started through the game's own set-up; the car's Stability Control flag after.
fn race(game: &mut Game, mode: screens::QrMode) -> bool {
    game.quick.tracks = game.quick_track_select(mode, 0.0);
    let event = game.quick_event(mode);
    game.quick.car = Some("350Z".into());
    game.start_race(event, true, false).unwrap();
    game.sim.drive.as_ref().unwrap().state.stability_off
}

/// Native (option off): the car takes the player's option in every event. Option on: Off in a drift event
/// whatever the option says, the player's own in every other event and in free roam afterwards; the saved
/// option is never written.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_drift_event_switches_stability_off_and_the_players_setting_comes_back() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    use screens::QrMode::{Circuit, Drift};
    for player_off in [false, true] {
        let mut native = new_game(false, player_off);
        assert_eq!(race(&mut native, Drift), player_off, "native drift, player off {player_off}");
        let mut game = new_game(true, player_off);
        assert!(race(&mut game, Drift), "option on: Off in the drift event (player off {player_off})");
        assert_eq!(game.settings.players[0].stability_off, player_off, "the option is never written");
        // A retry (a second set-up) and the pause's Player options row.
        assert!(race(&mut game, Drift), "retry");
        game.settings.players[0].stability_off = !player_off;
        game.apply_stability();
        assert!(
            game.sim.drive.as_ref().unwrap().state.stability_off,
            "a change in the pause keeps the drift event Off"
        );
        game.settings.players[0].stability_off = player_off;
        // Other events and free roam take the player's own.
        assert_eq!(race(&mut game, Circuit), player_off, "circuit, player off {player_off}");
        assert!(race(&mut game, Drift));
        game.explore(None).unwrap();
        assert_eq!(game.sim.drive.as_ref().unwrap().state.stability_off, player_off, "free roam after the drift event");
        assert_eq!(game.settings.players[0].stability_off, player_off);
    }
}

/// The world ticks are the same at every display rate with the option on: the car after 2 s of gas on the
/// drift grid is where it is at 60 fps (as natively: the option changes a flag, not the stepping).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_drift_physics_is_the_same_at_30_60_120_and_200_fps() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    let run = |option: bool, fps: u32| {
        let mut game = new_game(option, false);
        race(&mut game, screens::QrMode::Drift);
        let d = game.sim.drive.as_mut().unwrap();
        d.state.held = false;
        game.platform.keys.clear();
        game.platform.keys.insert(KeyCode::ArrowUp);
        for _ in 0..(2 * fps) {
            game.step_for(1.0 / fps as f32).unwrap();
        }
        let d = game.sim.drive.as_ref().unwrap();
        (d.state.position, d.state.speed())
    };
    for option in [false, true] {
        let base = run(option, 60);
        for fps in [30, 120, 200] {
            let (p, v) = run(option, fps);
            assert!(
                (p - base.0).length() < 0.05 && (v - base.1).abs() < 0.05,
                "option {option} {fps} fps: {p:?} {v} vs {base:?}"
            );
        }
    }
}
