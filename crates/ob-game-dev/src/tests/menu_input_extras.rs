//! #243 / #540: the opt-in Right Stick in Menus and W A S D in Menus. Off (the default) they do nothing, as
//! the original; on, they step the menus exactly as the left stick and the arrow keys do, on the same ticks at
//! any display rate, and never in a text box or while driving.

use super::*;

/// The main menu with `drive` run for each frame at `hz`, from 10 ticks after it came up: the ticks (from the
/// start) after whose frame the selection had moved.
fn moves(hz: f32, setup: impl FnOnce(&mut Game), mut drive: impl FnMut(&mut Game, u64, u64)) -> Vec<u64> {
    crate::tests::testkit::game();
    let mut game = Game::new().unwrap();
    setup(&mut game);
    game.mode = game.icon_menu(MenuKind::Main);
    game.advance_for(0.5).unwrap();
    let selected = |g: &Game| match &g.mode {
        Mode::Menu(Menu::Icons(m, MenuKind::Main)) => m.selected,
        _ => panic!("{hz} Hz: the main menu"),
    };
    let (start, base) = (selected(&game), game.pacing.clocks.tick + 10);
    let (mut out, mut last) = (Vec::new(), start);
    while game.pacing.clocks.tick < base + 90 {
        let before = game.pacing.clocks.tick;
        drive(&mut game, before, base);
        game.advance(1.0 / hz).unwrap();
        let now = selected(&game);
        if now != last {
            out.push(game.pacing.clocks.tick - base - 1);
            last = now;
        }
    }
    out
}

const PAD: &str = "0 connect 1 045e 0b12\n";

/// An axis of the scripted pad held from tick `base` for 60 ticks.
fn stick(axes: &'static [(usize, f32)]) -> impl FnMut(&mut Game, u64, u64) {
    move |g, before, base| {
        let on = before >= base && before < base + 60;
        for &(i, v) in axes {
            g.platform.pads.devices[0].inputs.sticks[i] = if on { v } else { 0.0 };
        }
    }
}

fn pad_game(on: bool, layout: u8) -> impl FnOnce(&mut Game) {
    move |g| {
        g.platform.pads = ob_pad::pad::host::Host::scripted(PAD);
        g.settings.enh.pad.layout = layout;
        g.settings.enh.pad.menu_right_stick = on;
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_right_stick_steps_the_menus_like_the_left_one_and_only_when_on() {
    ob_game::test_isolation::exclusive();
    for layout in [ob_settings::pad::extras::LAYOUT_ORIGINAL, ob_settings::pad::extras::LAYOUT_MODERN] {
        // The right stick right (index 2), the left stick right (index 0).
        let left = moves(60.0, pad_game(false, layout), stick(&[(0, 1.0)]));
        assert!(!left.is_empty(), "the left stick steps (layout {layout})");
        assert!(
            moves(60.0, pad_game(false, layout), stick(&[(2, 1.0)])).is_empty(),
            "off: the right stick does nothing"
        );
        for hz in [30.0f32, 60.0, 120.0, 200.0] {
            let right = moves(hz, pad_game(true, layout), stick(&[(2, 1.0)]));
            assert_eq!(right.len(), left.len(), "{hz} Hz, layout {layout}: as many steps as the left stick");
            // Both sticks pushed the same way: one stream, never doubled.
            let both = moves(hz, pad_game(true, layout), stick(&[(0, 1.0), (2, 1.0)]));
            assert_eq!(both.len(), left.len(), "{hz} Hz, layout {layout}: both sticks, no double step");
            // The left one pushed right, the right one left: the left wins.
            let fight = moves(hz, pad_game(true, layout), stick(&[(0, 1.0), (2, -1.0)]));
            assert_eq!(fight.len(), left.len(), "{hz} Hz, layout {layout}: the left stick wins");
        }
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn wasd_steps_the_menus_like_the_arrows_and_only_when_on() {
    ob_game::test_isolation::exclusive();
    let held = |code: KeyCode| {
        move |g: &mut Game, before: u64, base: u64| {
            if before == base {
                g.input_at(before, InputEvent::KeyDown { code, text: Some("d".into()), repeat: false });
                g.input_at(before + 30, InputEvent::KeyUp(code));
            }
        }
    };
    let off = |_: &mut Game| {};
    let on = |g: &mut Game| g.settings.enh.pad.menu_wasd = true;
    let arrows = moves(60.0, off, held(KeyCode::ArrowRight));
    assert_eq!(arrows.len(), 4, "the arrows' press and repeats: {arrows:?}");
    assert!(moves(60.0, off, held(KeyCode::KeyD)).is_empty(), "off: D does nothing in a menu");
    for (letter, arrow) in [
        (KeyCode::KeyD, KeyCode::ArrowRight),
        (KeyCode::KeyA, KeyCode::ArrowLeft),
        (KeyCode::KeyS, KeyCode::ArrowDown),
        (KeyCode::KeyW, KeyCode::ArrowUp),
    ] {
        for hz in [30.0f32, 60.0, 120.0, 200.0] {
            let a = moves(hz, off, held(arrow));
            let l = moves(hz, on, held(letter));
            assert_eq!(l, a, "{hz} Hz, {letter:?}: the arrow's steps and repeats");
            if letter == KeyCode::KeyD {
                assert!(l.len() >= 3, "{hz} Hz: D steps and repeats: {l:?}");
            }
            assert_eq!(l.is_empty(), a.is_empty(), "{hz} Hz, {letter:?}");
        }
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn wasd_still_types_and_drives() {
    ob_game::test_isolation::exclusive();
    crate::tests::testkit::game();
    let mut game = Game::new().unwrap();
    game.settings.enh.pad.menu_wasd = true;
    game.advance_for(0.2).unwrap();
    // The profile name box: W A S D are letters.
    let mut m = McMain::new(false, 0.0);
    m.step = McStep::Name;
    game.mode = Mode::Menu(Menu::McMain(m));
    for (code, t) in [(KeyCode::KeyW, "w"), (KeyCode::KeyA, "a"), (KeyCode::KeyS, "s"), (KeyCode::KeyD, "d")] {
        game.key_down(code, Some(t), false);
    }
    match &game.mode {
        Mode::Menu(Menu::McMain(m)) => {
            assert!(m.name.eq_ignore_ascii_case("wasd") && m.step == McStep::Name, "typed {:?}", m.name)
        }
        _ => panic!("still the name box"),
    }
    assert!(game.platform.menu_wasd.is_empty(), "nothing taken as a direction");
    // Driving: the letters are not arrows (no screen, nothing held as a menu key).
    game.mode = Mode::Explore;
    game.key_down(KeyCode::KeyW, Some("w"), false);
    assert!(game.platform.menu_wasd.is_empty());
    // A letter held into a menu does not repeat there.
    game.mode = game.icon_menu(MenuKind::Main);
    let start = match &game.mode {
        Mode::Menu(Menu::Icons(m, _)) => m.selected,
        _ => unreachable!(),
    };
    for _ in 0..120 {
        game.advance_for(1.0 / 60.0).unwrap();
    }
    assert!(
        matches!(&game.mode, Mode::Menu(Menu::Icons(m, _)) if m.selected == start),
        "W held from outside: no repeat"
    );
}
