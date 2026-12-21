//! Hood View Shift Volume (`enh.hood_shift_volume`, opt-in, not native; docs/playing/native-deviations.md).
use crate::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// The player car's FX_SHIFTING_01 bumper flag in free roam for camera settings 0–4: natively the
/// bumper view (0) only; with the option on, the hood view (1) too and no other.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_option_gives_the_hood_view_the_bumper_views_shift_flag() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("HOOD_SHIFT_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.explore(None).unwrap();
    let flags = |game: &mut Game, option: bool| -> Vec<bool> {
        assert!(game.settings.enh.parse("enh.hood_shift_volume", if option { "1" } else { "0" }));
        (0..5u8)
            .map(|c| {
                game.settings.players[0].camera = c;
                game.car_sfx_input().unwrap().bumper_cam
            })
            .collect()
    };
    assert_eq!(flags(&mut game, false), [true, false, false, false, false], "native");
    assert_eq!(flags(&mut game, true), [true, true, false, false, false], "option on");
}
