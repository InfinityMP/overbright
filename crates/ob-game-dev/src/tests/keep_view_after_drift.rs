//! Keep View After Drift (`enh.keep_view_after_drift`, opt-in, a fix of the original, #1077;
//! docs/playing/native-deviations.md).
use crate::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// Player 1's camera setting through the game's own paths: the Hood view, a Quick Race of `mode`
/// (its set-up, `start_race`), then free roam (`explore`, the set-up 0x4FF160).
fn views(mode: screens::QrMode, option: bool) -> (u8, u8) {
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("DRIFT_VIEW_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    assert!(game.settings.enh.parse("enh.keep_view_after_drift", if option { "1" } else { "0" }));
    game.settings.players[0].camera = 1;
    game.quick.tracks = game.quick_track_select(mode, 0.0);
    let event = game.quick_event(mode);
    game.quick.car = Some("350Z".into());
    game.start_race(event, true, false).unwrap();
    let in_race = game.settings.players[0].camera;
    game.explore(None).unwrap();
    (in_race, game.settings.players[0].camera)
}

/// Native (option off): a drift race puts Super Far (4) on and free roam comes back in Far (3), not the Hood
/// view the player had (seen under Wine: 0x83AA74 1 → 4 in the drift race → 3 at the next set-up). A circuit,
/// sprint or drag race leaves the view alone. Option on: the Hood view comes back after the drift race; the
/// other race types are unchanged.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn free_roam_after_a_drift_race_is_far_natively_and_the_view_before_with_the_option() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    use screens::QrMode::{Circuit, Drag, Drift, Sprint};
    assert_eq!(views(Drift, false), (4, 3), "native drift");
    assert_eq!(views(Drift, true), (4, 1), "option on: the view before");
    for mode in [Circuit, Sprint, Drag] {
        assert_eq!(views(mode, false), (1, 1), "native {mode:?}");
        assert_eq!(views(mode, true), (1, 1), "option on {mode:?}");
    }
}
