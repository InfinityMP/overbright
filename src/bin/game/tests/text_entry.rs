//! The native name box's text entry (docs/playing/text-entry.md): off (the default) it is the original's editor, which
//! takes typed letters and digits only; with On-Screen Keys and Paste on, Ctrl+V / Shift+Insert paste, Tab, a pad's
//! Select or a click shows on-screen keys, and the keys type through the pad, the keyboard and the mouse.
use super::*;
use crate::input::TEST_CLIPBOARD;
use ob_menus::frontend::text_entry::{KeyAction, OnScreenKeys, TextRules};
use ob_pad::pad::host::Btn;

fn ticks(game: &mut Game, n: usize) {
    for _ in 0..n {
        game.advance(1.0 / 60.0).unwrap();
    }
}

/// A game with a pad, standing on MC_Main's name editor ("NAME" in it).
fn name_box(text_entry: bool) -> Game {
    let mut game = Game::new().unwrap();
    game.settings.enh.pad.text_entry = text_entry;
    let mut profile = Profile::new("TEXT_ENTRY_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.explore(None).unwrap();
    game.platform.pads = ob_pad::pad::host::Host::scripted("0 connect 1 045e 0b12\n");
    ticks(&mut game, 3);
    let mut m = screens::McMain::new(false, 0.0);
    m.selected = 0;
    m.key(Key::Accept, 0.0);
    assert_eq!(m.step, McStep::Name);
    game.mode = Mode::Menu(Menu::McMain(m));
    game
}

fn mc(game: &Game) -> &screens::McMain {
    match &game.mode {
        Mode::Menu(Menu::McMain(m)) => m,
        _ => panic!("MC_Main is not up"),
    }
}

fn type_text(game: &mut Game, text: &str) {
    for c in text.chars() {
        let s = c.to_string();
        game.key_down(KeyCode::KeyA, Some(&s), false);
    }
}

fn press(game: &mut Game, b: Btn) {
    game.platform.pads.devices[0].inputs.buttons[b as usize] = true;
    ticks(game, 1);
    game.platform.pads.devices[0].inputs.buttons[b as usize] = false;
    ticks(game, 2);
}

/// A click at a canvas point (pixels from the top left of the 640 × 480 canvas).
fn click(game: &mut Game, canvas: glam::Vec2) {
    let f = game.ui_frame().expect("a frame");
    let p = glam::Vec2::new(f.origin.0 + canvas.x * f.scale.0, f.origin.1 + canvas.y * f.scale.1);
    game.mouse_frame(p, true, 0.0).unwrap();
}

fn click_key(game: &mut Game, want: KeyAction) {
    let k = OnScreenKeys::new(TextRules::NAME);
    let _ = k;
    let osk = mc(game).osk.clone().expect("the keys are up");
    let s = osk.rows().into_iter().flatten().find(|s| s.action == want).expect("the key");
    click(game, s.lo + s.size * 0.5);
}

fn hold(game: &mut Game, code: KeyCode, on: bool) {
    if on {
        game.platform.keys.insert(code);
    } else {
        game.platform.keys.remove(&code);
    }
}

/// Off (the default): the editor is the original's. Ctrl+V, Shift+Insert, Tab, a pad's Select and a click do nothing
/// to it; typing letters and digits is as ever.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn off_the_name_box_is_the_originals() {
    let mut game = name_box(false);
    TEST_CLIPBOARD.with(|c| *c.borrow_mut() = Some("ZZZ".into()));
    hold(&mut game, KeyCode::ControlLeft, true);
    game.key_down(KeyCode::KeyV, None, false);
    hold(&mut game, KeyCode::ControlLeft, false);
    hold(&mut game, KeyCode::ShiftLeft, true);
    game.key_down(KeyCode::Insert, None, false);
    hold(&mut game, KeyCode::ShiftLeft, false);
    game.key_down(KeyCode::Tab, None, false);
    press(&mut game, Btn::South);
    click(&mut game, glam::Vec2::new(320.0, 240.0));
    assert_eq!(mc(&game).name, "NAME");
    assert!(mc(&game).osk.is_none(), "no keys");
    // The first Enter is ignored (0x5512B9) as ever; the control character Ctrl+V sends is not a letter.
    type_text(&mut game, "\u{16}");
    assert_eq!(mc(&game).name, "NAME");
    type_text(&mut game, "xyz9");
    assert_eq!(mc(&game).name, "NAMExyz", "letters and digits, seven in all");
}

/// On: every input types and pastes into the name box.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_name_box_takes_the_keyboard_paste_the_pad_and_the_mouse() {
    let mut game = name_box(true);
    // Keyboard: erase "NAME", type.
    for _ in 0..4 {
        game.key_down(KeyCode::Backspace, None, false);
    }
    assert_eq!(mc(&game).name, "");
    type_text(&mut game, "r-a y");
    assert_eq!(mc(&game).name, "ray", "only letters and digits");
    // Paste: Ctrl+V, then Shift+Insert; what the box does not take is dropped, and no more than seven stay.
    TEST_CLIPBOARD.with(|c| *c.borrow_mut() = Some("  9z!!\r\nsecond line".into()));
    hold(&mut game, KeyCode::ControlLeft, true);
    game.key_down(KeyCode::KeyV, None, false);
    hold(&mut game, KeyCode::ControlLeft, false);
    assert_eq!(mc(&game).name, "ray9z");
    TEST_CLIPBOARD.with(|c| *c.borrow_mut() = Some("ABCDEF".into()));
    hold(&mut game, KeyCode::ShiftRight, true);
    game.key_down(KeyCode::Insert, None, false);
    hold(&mut game, KeyCode::ShiftRight, false);
    assert_eq!(mc(&game).name, "ray9zAB");
    // Tab shows the keys, the keyboard's arrows move and Enter types, Back hides.
    game.key_down(KeyCode::Tab, None, false);
    assert!(mc(&game).osk.is_some());
    let mut m = match std::mem::replace(&mut game.mode, Mode::Explore) {
        Mode::Menu(Menu::McMain(m)) => m,
        _ => unreachable!(),
    };
    m.name.clear();
    game.mode = Mode::Menu(Menu::McMain(m));
    game.key(KeyCode::ArrowRight, &mut || {}).unwrap();
    game.key(KeyCode::ArrowDown, &mut || {}).unwrap();
    game.key(KeyCode::Enter, &mut || {}).unwrap();
    assert_eq!(mc(&game).name, "K", "right and down from A is K, upper case");
    game.key(KeyCode::Escape, &mut || {}).unwrap();
    assert!(mc(&game).osk.is_none(), "Escape hides the keys, not the editor");
    assert!(matches!(&game.mode, Mode::Menu(Menu::McMain(m)) if m.step == McStep::Name));
    // Pad: Select shows the keys, the d-pad moves, Select types, the top button erases, Back hides.
    press(&mut game, Btn::South);
    assert!(mc(&game).osk.is_some(), "Select shows the keys");
    press(&mut game, Btn::Right);
    press(&mut game, Btn::South);
    assert_eq!(mc(&game).name, "KB");
    press(&mut game, Btn::North);
    assert_eq!(mc(&game).name, "K", "the top button erases");
    press(&mut game, Btn::East);
    assert!(mc(&game).osk.is_none(), "Back hides the keys");
    // Mouse: a click shows them, a click types, Shift flips the case, a click away hides them.
    click(&mut game, glam::Vec2::new(320.0, 150.0));
    assert!(mc(&game).osk.is_some(), "a click on the editor shows the keys");
    let a = mc(&game).osk.clone().unwrap().rows()[0][0].clone();
    click(&mut game, a.lo + a.size * 0.5);
    assert_eq!(mc(&game).name, "KA");
    click_key(&mut game, KeyAction::Shift);
    let a = mc(&game).osk.clone().unwrap().rows()[0][0].clone();
    click(&mut game, a.lo + a.size * 0.5);
    assert_eq!(mc(&game).name, "KAa");
    click_key(&mut game, KeyAction::Erase);
    assert_eq!(mc(&game).name, "KA");
    click(&mut game, glam::Vec2::new(10.0, 10.0));
    assert!(mc(&game).osk.is_none(), "a click away hides the keys");
    // Done by the mouse names the profile: the save question comes.
    click(&mut game, glam::Vec2::new(320.0, 150.0));
    click_key(&mut game, KeyAction::Done);
    assert!(matches!(&game.mode, Mode::Menu(Menu::McMain(m)) if m.step == McStep::Confirm && m.name == "KA"), "Done accepts the name");
}
