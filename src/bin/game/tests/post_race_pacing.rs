//! docs/original/uncapped-fps.md, "Draw clocks": the post-race screens over
//! a race's ending scene (a 1/30 s scene tick) draw at the display's rate.
//! Their layout time moved only with the ticks, so Event Results and Post
//! Race drew at 30 fps (60 at most on every other screen) while the
//! original with its frame rate unlocked draws them at the refresh rate.
//! The screens' state stays on the ticks: the same at every rate.
use super::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// A Quick Race finished, its ending scene behind Post Race.
fn post_race() -> Game {
    let mut game = Game::new().unwrap();
    game.quick.tracks = game.quick_track_select(screens::QrMode::Circuit, 0.0);
    let event = game.quick_event(screens::QrMode::Circuit);
    game.quick.car = Some("240SX".into());
    game.start_race(event, true, false).unwrap();
    for _ in 0..40 {
        if matches!(&game.mode, Mode::Race(r) if r.timing.clock > 1.0) {
            break;
        }
        game.step_for(0.5).unwrap();
    }
    let Mode::Race(race) = &mut game.mode else { panic!("a race") };
    let outcome = race.finish(60.0);
    let _ = game.finish_race(outcome);
    while matches!(game.mode, Mode::Menu(Menu::Results(..) | Menu::Reward(_))) {
        game.menu_key(Key::Accept).unwrap();
        game.step_for(0.25).unwrap();
    }
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::PostRace))));
    assert!(game.scene_frame_cap(), "the ending scene on its 1/30 s ticks behind Post Race");
    game.pacing.clock = None;
    game
}

/// Per drawn frame at `hz` over `secs` after a scroll to the next option,
/// drawn with the frame's layout time (`Game::fe_draw_ms`) and, for the
/// comparison, with the tick's (`Game::now`, as before): each one's time and
/// whether the menu's quads differ from the frame before.
fn frames(game: &mut Game, hz: f32, secs: f32) -> [Vec<(f32, bool)>; 2] {
    game.menu_key(Key::Right).unwrap();
    let mut last = [String::new(), String::new()];
    let mut out = [Vec::new(), Vec::new()];
    for _ in 0..(secs * hz).round() as usize {
        let alpha = game.advance(1.0 / hz).unwrap();
        for (i, now) in [game.fe_draw_ms(alpha), game.now()].into_iter().enumerate() {
            let quads = format!("{:?}", game.menu_quads(now));
            out[i].push((now, quads != last[i]));
            last[i] = quads;
        }
    }
    out
}

/// Post Race over the ending scene at 60 / 144 / 200 Hz: the drawn layout
/// time never runs back and never behind the tick's; above the scene's 30
/// ticks a second every frame draws a newer time, and while the icon strip
/// scrolls every frame draws a new layout (the tick's time alone: one in
/// two at 60 Hz, about one in five at 144).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn post_race_draws_at_the_display_rate() {
    testkit::game();
    for hz in [60.0f32, 144.0, 200.0] {
        let mut game = post_race();
        let [new, old] = frames(&mut game, hz, 0.25);
        let moved = |v: &[(f32, bool)]| v.windows(2).filter(|w| w[1].0 > w[0].0).count();
        let changed = |v: &[(f32, bool)]| v.iter().skip(1).filter(|f| f.1).count();
        let n = new.len() - 1;
        eprintln!(
            "{hz} Hz Post Race: drawn time moved in {} / {n} frames (tick's time {}), layout changed in {} (tick's time {})",
            moved(&new),
            moved(&old),
            changed(&new),
            changed(&old)
        );
        for w in new.windows(2) {
            assert!(w[1].0 >= w[0].0, "{hz} Hz: the drawn time ran back");
        }
        assert!(new.iter().zip(&old).all(|(a, b)| a.0 >= b.0), "{hz} Hz: behind the tick");
        assert_eq!(moved(&new), n, "{hz} Hz: a frame drew the time of the one before");
        // The scroll's ease (0x574E40) runs past these frames: each one moves it.
        assert!(changed(&new) * 10 >= n * 9, "{hz} Hz: {} of {n} frames drew a new layout", changed(&new));
        assert!(changed(&old) * 10 <= n * 6, "{hz} Hz: the tick's time alone redrew {} of {n}", changed(&old));
    }
}
