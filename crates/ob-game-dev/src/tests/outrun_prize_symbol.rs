//! Outrun Prize Symbol (`enh.outrun_prize_symbol`, opt-in, #542; docs/playing/native-deviations.md): the markers of the
//! unique parts offered for outrun wins take the check mark on the minimap and the World Map; the magazine shows'
//! challenges, the photo shoots and every other marker keep their own look.
use crate::*;
use ob_formats::formats::hash::bin_hash;
use ob_menus::frontend::screens::MarkerSkin;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// A stage-2 career with four normal wins and four outrun wins: a magazine show's challenge (STAGE_2_SHOW_1) and an
/// outrun prize's (STAGE_2_VISUAL_1, the unique hoods) are both on offer. The game and the two names.
fn offered(option: bool) -> (Game, u32, u32) {
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("OUTRUNPRIZE");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    assert!(game.settings.enh.parse("enh.outrun_prize_symbol", if option { "1" } else { "0" }));
    game.explore(None).unwrap();
    let data = &game.game_data.career;
    let wins: Vec<usize> = data
        .events
        .iter()
        .filter(|e| e.stage == 2 && e.category == career::Category::Normal && !e.suv)
        .take(4)
        .map(|e| e.index)
        .collect();
    let p = game.profile.as_mut().unwrap();
    p.stage = 2;
    p.completed.extend(wins);
    p.outrun_wins.insert(2, 4);
    // A magazine's photo shoot (marker type 6) waits too.
    p.offered.insert(bin_hash("STAGE_2_DVD_1"));
    (game, bin_hash("STAGE_2_SHOW_1"), bin_hash("STAGE_2_VISUAL_1"))
}

/// Native (option off): every showcase marker has the object's own image. Option on: the outrun prize's marker, and
/// only it, takes the check mark on the minimap and the World Map; the markers, legend groups and GPS targets are the
/// same either way.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn outrun_prize_markers_take_the_check_mark_only_with_the_option() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    let mut seen = Vec::new();
    for option in [false, true] {
        let (game, show, prize) = offered(option);
        let want = |name: u32| if option && name == prize { MarkerSkin::Tick } else { MarkerSkin::Own };
        let entries = game.world_entries();
        let icons = game.map_icons();
        for name in [show, prize, bin_hash("STAGE_2_DVD_1")] {
            let mine: Vec<_> = entries.iter().filter(|e| e.3.is_some_and(|(h, _)| h == name)).collect();
            assert_eq!(mine.len(), 1, "{name:08X} on the minimap");
            assert_eq!((mine[0].0, mine[0].4), ("SHOWCASEINDICATOR_", want(name)), "{name:08X}, option {option}");
            let icon = icons.iter().find(|i| i.target.is_some_and(|t| t.0 == name)).expect("on the World Map");
            assert_eq!((icon.group, icon.skin), (0xD, want(name)), "{name:08X} on the World Map, option {option}");
        }
        let ticks = usize::from(option);
        assert_eq!(entries.iter().filter(|e| e.4 == MarkerSkin::Tick).count(), ticks);
        assert_eq!(icons.iter().filter(|i| i.skin == MarkerSkin::Tick).count(), ticks);
        seen.push((
            entries.iter().map(|e| (e.0, e.3.map(|t| t.0))).collect::<Vec<_>>(),
            icons.iter().map(|i| (i.kind, i.group, i.target.map(|t| t.0))).collect::<Vec<_>>(),
        ));
    }
    assert_eq!(seen[0], seen[1], "the same markers either way, only the look differs");
}

/// The original's table: the challenges for outrun wins are the 8 with a unique part (kinds 1 and 2), the others are
/// the 20 magazine shows (kind 4).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_challenges_for_outrun_wins_are_the_unique_parts() {
    testkit::game();
    let data = career::CareerData::load(&ob_core::game_root()).unwrap();
    let (prizes, shows): (Vec<_>, Vec<_>) = data.mag_triggers.iter().partition(|t| t.outrun_prize());
    assert_eq!((prizes.len(), shows.len()), (8, 20));
    assert!(prizes.iter().all(|t| matches!(t.kind, 1 | 2)) && shows.iter().all(|t| t.kind == 4));
}
