//! #679: the trunk audio lists keep the FE car's trunk open while they step
//! through layouts and components (Wine, the finished-career save's RX-7:
//! the hatch stays up on every step and the parts swap in place).
use super::*;
use crate::garage::scene::TEST_BUILD_DELAY_MS;
use ob_assets::part_anim::State;
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// The trunk channel (1) as the garage scene stands.
fn trunk(game: &Game) -> State {
    game.render.garage.as_ref().expect("the garage scene").channels.state(1)
}

/// The FE car's installed parts as shown.
fn shown(game: &Game) -> Option<std::collections::BTreeMap<u8, u32>> {
    game.render.garage.as_ref().and_then(|g| g.car.as_ref()).map(|c| c.1.clone())
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn trunk_layout_steps_keep_the_trunk_open() {
    testkit::game();
    TEST_BUILD_DELAY_MS.set(None);
    for hz in [30u32, 60, 120, 200] {
        let mut game = Game::new().unwrap();
        let mut p = Profile::new("TRUNK");
        p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
        // Every trunk layout owned, so the list has some to step through.
        p.owned.extend(game.game_data.parts.parts_for("PEUGOT", 0x22).into_iter().map(|x| (0x22u8, x.hash)));
        game.profile = Some(p);
        game.settings.autosave = false;
        game.settings.save_prompts = false;
        game.mode = game.trunk_audio();
        let Mode::Menu(Menu::Parts(b)) = &game.mode else { panic!("the trunk layout list") };
        assert!(b.categories[0].parts.len() > 1, "{hz} Hz: layouts to step through");
        for _ in 0..(3 * hz) {
            game.advance(1.0 / hz as f32).unwrap();
        }
        assert_eq!(trunk(&game), State::Open, "{hz} Hz: the list opens the trunk");
        for step in 0..2 {
            let before = shown(&game);
            game.menu_key(Key::Down).unwrap();
            for _ in 0..(2 * hz) {
                game.advance(1.0 / hz as f32).unwrap();
                assert_eq!(trunk(&game), State::Open, "{hz} Hz, step {step}: the trunk stays open");
            }
            assert_ne!(shown(&game), before, "{hz} Hz, step {step}: the stepped layout is on show");
        }
    }
}
