//! The manual gearbox through the player's real input paths: a bound key's
//! press queued as the window queues it (`Game::input_at` → `Game::key`)
//! and a controller button read by `Game::pad_frame`, in free roam. The
//! original's shift handlers belong to the human input (0x407FC0 /
//! 0x4080B0, registered by its constructor at 0x41E19F…0x41E1F2 for events
//! 0x9B / 0x9D and 0x9C / 0x9E), so they shift wherever the player drives;
//! the automatic gearbox ignores them (mode 0 / 2 never reaches the
//! request).
use super::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

use ob_assets::handling::NEUTRAL;
use ob_pad::pad::host::Btn;

const FIRST: usize = NEUTRAL + 1;

/// Free roam in a fresh career, the Transmission option as given.
fn free_roam(manual: bool) -> Game {
    let mut game = Game::new().unwrap();
    game.settings.players[0].manual = manual;
    let mut profile = Profile::new("MANUAL_GEARS_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.explore(None).unwrap();
    assert!(matches!(game.mode, Mode::Explore));
    game
}

fn gear(game: &Game) -> usize {
    game.sim.drive.as_ref().and_then(|d| d.state.drivetrain.as_ref()).map_or(usize::MAX, |t| t.gear)
}

fn ticks(game: &mut Game, n: usize) {
    for _ in 0..n {
        game.advance(1.0 / 60.0).unwrap();
    }
}

/// A key pressed and released as the window delivers it, then a second
/// for the gearbox to finish the change.
fn tap(game: &mut Game, code: KeyCode) {
    let tick = game.pacing.clocks.tick;
    game.input_at(tick, InputEvent::press(code));
    game.input_at(tick + 3, InputEvent::KeyUp(code));
    ticks(game, 60);
}

/// A controller button pressed for three ticks, then a second.
fn press_button(game: &mut Game, b: Btn) {
    game.platform.pads.devices[0].inputs.buttons[b as usize] = true;
    ticks(game, 3);
    game.platform.pads.devices[0].inputs.buttons[b as usize] = false;
    ticks(game, 57);
}

/// Transmission Manual in free roam: the car stands in first gear, the
/// default Shift Up / Shift Down keys (Left Shift / Left Ctrl) and keys
/// rebound on the Controls page step the gear as the original's handlers
/// do: first → neutral, never past neutral into reverse (observed under
/// Wine: 1st → N → N → 1st).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn free_roam_manual_shifts_on_the_keyboard() {
    testkit::game();
    let mut game = free_roam(true);
    assert!(game.sim.drive.as_ref().unwrap().state.manual, "the Transmission option reaches the car");
    ticks(&mut game, 30);
    assert_eq!(gear(&game), FIRST, "a manual car starts free roam in first gear");
    let steps = [
        (KeyCode::ShiftLeft, FIRST + 1),
        (KeyCode::ShiftLeft, FIRST + 2),
        (KeyCode::ControlLeft, FIRST + 1),
        (KeyCode::ControlLeft, FIRST),
        (KeyCode::ControlLeft, NEUTRAL),
        (KeyCode::ControlLeft, NEUTRAL),
        (KeyCode::ShiftLeft, FIRST),
    ];
    for (n, (key, want)) in steps.into_iter().enumerate() {
        tap(&mut game, key);
        assert_eq!(gear(&game), want, "step {n}: {key:?}");
    }
    // Rebound on the Controls page (Shift Up E, Shift Down Q).
    game.settings.bind(options::action::SHIFT_UP, 0, "E");
    game.settings.bind(options::action::SHIFT_DOWN, 0, "Q");
    tap(&mut game, KeyCode::KeyE);
    assert_eq!(gear(&game), FIRST + 1, "the rebound Shift Up key");
    tap(&mut game, KeyCode::KeyQ);
    assert_eq!(gear(&game), FIRST, "the rebound Shift Down key");
}

/// An ABNT2 keyboard's "/" (beside Right Shift, the key US keyboards lack)
/// bound to the handbrake on the Controls page, and its ";" to Nitrous:
/// each works on its own, is shown as the keyboard prints it (the game's
/// font has the letters) and comes back from options.txt; a binding saved
/// before ("/" on the US place, the keyboard's ";") works as it did.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_abnt2_slash_key_binds_and_handbrakes() {
    testkit::game();
    use options::action::{HANDBRAKE, NITROUS, THROTTLE};
    let mut game = free_roam(true);
    let held = |game: &mut Game, code: KeyCode| {
        game.platform.keys.insert(code);
        let held = game.held_actions();
        game.platform.keys.clear();
        held
    };
    game.settings.bind(HANDBRAKE, 1, "/");
    assert_eq!(held(&mut game, KeyCode::Slash), 1 << ob_sim::pad::act::EBRAKE, "a saved binding");
    assert_eq!(held(&mut game, KeyCode::IntlRo), 0);
    let typed = |c: &str| winit::keyboard::Key::Character(c.into());
    for (row, column, code, print) in [
        (HANDBRAKE, 0, KeyCode::IntlRo, "/"),
        (NITROUS, 0, KeyCode::Slash, ";"),
        (THROTTLE, 1, KeyCode::Semicolon, "ç"),
    ] {
        // As the window's handler does with a press.
        learn(&mut game.platform.key_labels, code, &typed(print));
        let mut c = screens::ControlsScreen::new(0.0);
        (c.selected, c.column, c.capturing) = (row, column, true);
        game.mode = Mode::Menu(Menu::Controls(c));
        game.key(code, &mut || {}).unwrap();
        assert!(matches!(&game.mode, Mode::Menu(Menu::Controls(c)) if !c.capturing));
    }
    assert_eq!(held(&mut game, KeyCode::IntlRo), 1 << ob_sim::pad::act::EBRAKE);
    assert_eq!(held(&mut game, KeyCode::Slash), 1 << ob_sim::pad::act::NITROUS);
    let saved = options::Settings::from_text(&game.settings.options_text());
    assert_eq!((&saved.keys, &saved.key_labels), (&game.settings.keys, &game.settings.key_labels));
    if cfg!(not(windows)) {
        // As in the next session, before a key is pressed.
        game.platform.key_labels.clear();
        let (cells, _) = game.controls_cells(&screens::ControlsScreen::new(0.0));
        assert_eq!((&*cells[HANDBRAKE][0], &*cells[NITROUS][0], &*cells[THROTTLE][1]), ("/", ";", "Ç"));
    }
    let assets = &game.game_data.assets;
    let package = assets.package("UI_Options_PC_Controller").unwrap();
    // The first row's primary cell.
    let cell = package.object(0x044F_9B52).unwrap();
    let font = assets.font_for(&package.resources[cell.resource as usize].name).unwrap();
    for c in "Ç´~`ºÄÖÜß".chars() {
        assert!(font.glyphs.contains_key(&(c as u32)), "{c}");
    }
}

/// Brake on Right Shift and Shift Down on Left Shift, with the events
/// Windows sends while both are down (the second press a "repeat", no
/// release of the first key let go; `input::pairs`): the brake holds until
/// Right Shift is let go and no longer, and the pedal and the gear go tick
/// for tick as with two letter keys, in both release orders and at 30, 60,
/// 120 and 200 frames a second.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn brake_and_shift_down_on_the_two_shift_keys() {
    testkit::game();
    use crate::input::{Edge, Pairs};
    use KeyCode::{ShiftLeft, ShiftRight};
    let run = |hz: f64, brake_up: u64, gear_up: u64, shifts: bool| {
        let mut game = free_roam(true);
        game.settings.bind(options::action::SHIFT_DOWN, 0, "Left Shift");
        game.settings.bind(options::action::SHIFT_DOWN, 1, "Q");
        game.settings.bind(options::action::BRAKE, 0, "Right Shift");
        game.settings.bind(options::action::BRAKE, 1, "X");
        ticks(&mut game, 30);
        let start = game.pacing.clocks.tick;
        let mut pairs = Pairs::new(true);
        pairs.raw(KeyCode::Enter, false);
        let mut keys = vec![
            (4, ShiftRight, Some(Edge::Press { repeat: false })),
            (10, ShiftLeft, Some(Edge::Press { repeat: true })),
            // Windows tells only the last release.
            (brake_up, ShiftRight, (brake_up > gear_up).then_some(Edge::Release)),
            (gear_up, ShiftLeft, (gear_up > brake_up).then_some(Edge::Release)),
        ];
        keys.sort_by_key(|k| k.0);
        for (tick, code, window) in keys {
            if !shifts {
                let key = if code == ShiftLeft { KeyCode::KeyQ } else { KeyCode::KeyX };
                let e = if tick <= 10 { InputEvent::press(key) } else { InputEvent::KeyUp(key) };
                game.input_at(start + tick, e);
                continue;
            }
            let raw = pairs.raw(code, tick <= 10);
            let window = window.and_then(|e| pairs.window(code, e));
            for e in raw.into_iter().chain(window) {
                game.input_at(start + tick, e.event(code, None));
            }
        }
        let mut by_tick = std::collections::BTreeMap::new();
        while game.pacing.clocks.tick < start + 100 {
            game.advance(1.0 / hz as f32).unwrap();
            let braking = game.held_actions() & (1 << ob_sim::pad::act::BRAKE) != 0;
            by_tick.insert(game.pacing.clocks.tick - start, (braking, game.controls().brake > 0.0, gear(&game)));
        }
        by_tick
    };
    for (brake_up, gear_up) in [(40, 60), (60, 40)] {
        let at60 = run(60.0, brake_up, gear_up, true);
        for (&tick, &(braking, pedal, _)) in &at60 {
            assert_eq!((braking, pedal), ((5..=brake_up).contains(&tick), (5..=brake_up).contains(&tick)), "tick {tick}");
        }
        assert_eq!(at60[&10].2, FIRST);
        assert_ne!(at60[&20].2, FIRST, "Left Shift shifted down");
        assert_eq!(at60, run(60.0, brake_up, gear_up, false), "as with two letter keys");
        for hz in [30.0, 120.0, 200.0] {
            for (tick, s) in run(hz, brake_up, gear_up, true) {
                assert!(at60.get(&tick).is_none_or(|w| *w == s), "{hz} fps, tick {tick}: {s:?}");
            }
        }
    }
}

/// A manual car rolling in second on a Quick Race sprint, driven from the
/// tick this returns with (the free roam start has no room to roll).
fn rolling_in_second() -> (Box<Game>, u64) {
    let mut game = super::rivals_ahead::career_at(1, 0);
    game.settings.players[0].manual = true;
    game.drop_drive();
    game.mode = game.icon_menu(MenuKind::Main);
    game.quick.tracks = game.quick_track_select(screens::QrMode::Sprint, 0.0);
    let e = game.quick_event(screens::QrMode::Sprint);
    game.quick.car = Some("PEUGOT".into());
    game.start_race(e, true, false).unwrap();
    ticks(&mut game, 600);
    let start = game.pacing.clocks.tick;
    hold(&mut game, start, 150, KeyCode::ArrowUp);
    hold(&mut game, start + 90, 3, KeyCode::ShiftLeft);
    (game, start + 152)
}

/// A key pressed at `tick` and let go `len` ticks later.
fn hold(game: &mut Game, tick: u64, len: u64, code: KeyCode) {
    game.input_at(tick, InputEvent::press(code));
    game.input_at(tick + len, InputEvent::KeyUp(code));
}

/// The gear, the target gear and the pedals' reverse request.
fn gearbox(game: &Game) -> (usize, usize, bool) {
    let s = &game.sim.drive.as_ref().unwrap().state;
    let d = s.drivetrain.as_ref().unwrap();
    (d.gear, d.target_gear, s.reverse_requested)
}

/// Shift Down into first with the brake down, and the brake let go just
/// after it became reverse, while the car is still in first: the gearbox
/// goes through reverse back to first and the gas drives forward, as
/// observed in the original (request 2 with gear 2 and target 0, then gear
/// 0, then gear and target 2). It stayed in reverse until the brake was
/// pressed again, as the request for first came once, while the car was
/// still in first. The same at 30, 60, 120 and 200 frames a second.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn braking_into_first_never_stays_in_reverse() {
    testkit::game();
    // The brake let go at `up`, or (None) as soon as it is reverse in first.
    let run = |hz: f64, up: Option<u64>| {
        let (mut game, brake) = rolling_in_second();
        game.input_at(brake, InputEvent::press(KeyCode::ArrowDown));
        hold(&mut game, brake + 10, 3, KeyCode::ControlLeft);
        let mut up = up.map(|u| brake + u);
        if let Some(u) = up {
            game.input_at(u, InputEvent::KeyUp(KeyCode::ArrowDown));
            hold(&mut game, u + 60, 100, KeyCode::ArrowUp);
        }
        let mut by_tick = std::collections::BTreeMap::new();
        while game.pacing.clocks.tick < up.unwrap_or(brake) + 170 {
            game.advance(1.0 / hz as f32).unwrap();
            let tick = game.pacing.clocks.tick;
            if up.is_none() && gearbox(&game) == (FIRST, 0, true) {
                game.input_at(tick, InputEvent::KeyUp(KeyCode::ArrowDown));
                hold(&mut game, tick + 60, 100, KeyCode::ArrowUp);
                up = Some(tick);
            }
            let speed = game.sim.drive.as_ref().unwrap().state.speed();
            by_tick.insert(tick.saturating_sub(brake), (gearbox(&game), speed.to_bits()));
        }
        (up.expect("the brake became reverse in first") - brake, by_tick)
    };
    let (up, at60) = run(60.0, None);
    assert!(at60.range(up + 1..).any(|(_, s)| s.0.0 == 0), "reverse went in after the brake was let go");
    let (last, speed) = *at60.values().last().unwrap();
    assert_eq!(last, (FIRST, FIRST, false));
    assert!(f32::from_bits(speed) > 1.0, "the gas drives forward: {}", f32::from_bits(speed));
    for hz in [30.0, 120.0, 200.0] {
        for (tick, s) in run(hz, Some(up)).1 {
            assert!(at60.get(&tick).is_none_or(|w| *w == s), "{hz} fps, tick {tick}: {s:?}");
        }
    }
}

/// Shift Up while a down-shift is under way counts: second to first and
/// back to second, as observed in the original (request 3 with gear 3 and
/// target 2, then gear 2 and target 3). It was lost, as the car was still
/// in the gear asked for.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_shift_back_during_a_change_counts() {
    testkit::game();
    let (mut game, start) = rolling_in_second();
    hold(&mut game, start, 2, KeyCode::ControlLeft);
    hold(&mut game, start + 3, 2, KeyCode::ShiftLeft);
    let mut seen = Vec::new();
    while game.pacing.clocks.tick < start + 90 {
        ticks(&mut game, 1);
        let (gear, target, _) = gearbox(&game);
        if game.pacing.clocks.tick > start && seen.last() != Some(&(gear, target)) {
            seen.push((gear, target));
        }
    }
    let second = FIRST + 1;
    assert_eq!(seen, [(second, FIRST), (FIRST, FIRST), (FIRST, second), (second, second)]);
}

/// The same through a controller (Modern layout: R1 Shift Up, L1 Shift
/// Down), read by the pad frame.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn free_roam_manual_shifts_on_a_controller() {
    testkit::game();
    let mut game = free_roam(true);
    game.platform.pads = ob_pad::pad::host::Host::scripted("0 connect 1 045e 0b12\n");
    ticks(&mut game, 30);
    assert_eq!(game.platform.pads.devices.len(), 1);
    assert_eq!(gear(&game), FIRST);
    press_button(&mut game, Btn::R1);
    assert_eq!(gear(&game), FIRST + 1, "R1 shifts up");
    press_button(&mut game, Btn::R1);
    assert_eq!(gear(&game), FIRST + 2, "R1 shifts up");
    press_button(&mut game, Btn::L1);
    assert_eq!(gear(&game), FIRST + 1, "L1 shifts down");
}

/// Transmission Automatic: the shift keys change nothing; the run with
/// them pressed equals the run without, gear, target gear and engine
/// speed, tick by tick, under the gas.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn free_roam_automatic_ignores_the_shift_keys() {
    testkit::game();
    let run = |shifts: bool| {
        let mut game = free_roam(false);
        assert!(!game.sim.drive.as_ref().unwrap().state.manual);
        game.platform.keys.insert(KeyCode::ArrowUp);
        let mut trace = Vec::new();
        for n in 0..360 {
            if shifts && n % 40 == 10 {
                let code = if n % 80 == 10 { KeyCode::ControlLeft } else { KeyCode::ShiftLeft };
                let tick = game.pacing.clocks.tick;
                game.input_at(tick, InputEvent::press(code));
                game.input_at(tick + 2, InputEvent::KeyUp(code));
            }
            game.advance(1.0 / 60.0).unwrap();
            let t = game
                .sim
                .drive
                .as_ref()
                .unwrap()
                .state
                .drivetrain
                .as_ref()
                .map(|t| (t.gear, t.target_gear, t.rpm().to_bits()));
            trace.push(t);
        }
        trace
    };
    let (plain, shifted) = (run(false), run(true));
    assert!(plain.iter().flatten().all(|t| t.0 >= NEUTRAL), "the automatic gearbox drives forward");
    assert_eq!(plain, shifted);
}

/// Report #349 (shifting felt late at a high frame rate): a shift press
/// and its release inside one tick, queued as the window queues them, is
/// taken by that very tick at 30, 60, 120, 170 and 200 drawn frames per
/// second: the gearbox's target gear changes in the tick the press is
/// due at, never a tick later, and never not at all. The run then goes
/// on tick for tick as at 60 fps.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_quick_shift_lands_on_its_tick_at_every_frame_rate() {
    testkit::game();
    let target = |game: &Game| {
        game.sim.drive.as_ref().and_then(|d| d.state.drivetrain.as_ref()).map(|t| (t.gear, t.target_gear))
    };
    let run = |hz: f64| {
        let mut game = free_roam(true);
        ticks(&mut game, 30);
        let due = game.pacing.clocks.tick + 7;
        game.input_at(due, InputEvent::press(KeyCode::ShiftLeft));
        game.input_at(due, InputEvent::KeyUp(KeyCode::ShiftLeft));
        // Drawn frames at `hz`: the state after each tick, by tick.
        let mut by_tick = std::collections::BTreeMap::new();
        while game.pacing.clocks.tick < due + 40 {
            game.advance(1.0 / hz as f32).unwrap();
            by_tick.insert(game.pacing.clocks.tick, target(&game));
        }
        (due, by_tick)
    };
    let (due60, at60) = run(60.0);
    let before = at60[&due60];
    let after = at60[&(due60 + 1)];
    assert_ne!(before, after, "the press shifts in its tick: {before:?} -> {after:?}");
    for hz in [30.0, 120.0, 170.0, 200.0] {
        let (due, at) = run(hz);
        assert_eq!(due, due60, "{hz} fps");
        // Every tick a frame ended on agrees with 60 fps (30 fps: every other).
        let first = *at60.keys().next().unwrap();
        for (tick, s) in at.iter().filter(|(t, _)| (first..=due + 40).contains(*t)) {
            assert_eq!(Some(s), at60.get(tick), "{hz} fps, tick {tick}");
        }
        assert!(at.contains_key(&(due + 1)) || hz < 60.0, "{hz} fps");
    }
}

/// The right stick held at `y` (up +) for three ticks, centred, then a
/// second.
fn push_stick(game: &mut Game, y: f32) {
    game.platform.pads.devices[0].inputs.sticks[3] = y;
    ticks(game, 3);
    game.platform.pads.devices[0].inputs.sticks[3] = 0.0;
    ticks(game, 57);
}

/// Right Stick Shifting (Controller extra): off, the right stick does not
/// shift (as the original: it binds axes to the pedals and steering only);
/// on, a push up shifts up and a pull down shifts down, once per push,
/// with either layout.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn right_stick_shifting_is_opt_in() {
    testkit::game();
    for layout in [ob_settings::pad::extras::LAYOUT_ORIGINAL, ob_settings::pad::extras::LAYOUT_MODERN] {
        let mut game = free_roam(true);
        game.settings.enh.pad.layout = layout;
        game.platform.pads = ob_pad::pad::host::Host::scripted("0 connect 1 045e 0b12\n");
        ticks(&mut game, 30);
        assert_eq!(gear(&game), FIRST);
        push_stick(&mut game, 1.0);
        push_stick(&mut game, -1.0);
        assert_eq!(gear(&game), FIRST, "off: the right stick does not shift (layout {layout})");
        game.settings.enh.pad.stick_shift = true;
        push_stick(&mut game, 1.0);
        assert_eq!(gear(&game), FIRST + 1, "up shifts up (layout {layout})");
        push_stick(&mut game, 0.8);
        assert_eq!(gear(&game), FIRST + 2, "up shifts up (layout {layout})");
        push_stick(&mut game, -0.9);
        assert_eq!(gear(&game), FIRST + 1, "down shifts down (layout {layout})");
        // Held past the threshold: one shift, not one per tick.
        game.platform.pads.devices[0].inputs.sticks[3] = -1.0;
        ticks(&mut game, 90);
        game.platform.pads.devices[0].inputs.sticks[3] = 0.0;
        ticks(&mut game, 30);
        assert_eq!(gear(&game), FIRST, "a held stick shifts once (layout {layout})");
    }
}

/// Right Stick Shifting at 30, 60, 144 and 200 drawn frames per second: a
/// push held from a tick on shifts in the same tick, and the run goes on
/// tick for tick as at 60 fps.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn right_stick_shifting_is_the_same_at_every_frame_rate() {
    testkit::game();
    let target = |game: &Game| {
        game.sim.drive.as_ref().and_then(|d| d.state.drivetrain.as_ref()).map(|t| (t.gear, t.target_gear))
    };
    let run = |hz: f64| {
        let mut game = free_roam(true);
        game.settings.enh.pad.stick_shift = true;
        game.platform.pads = ob_pad::pad::host::Host::scripted("0 connect 1 045e 0b12\n");
        ticks(&mut game, 30);
        let start = game.pacing.clocks.tick;
        // Up from tick start + 8 for 4 ticks, down from + 40 for 4 (even ticks:
        // a 30 fps frame starts on each).
        let mut by_tick = std::collections::BTreeMap::new();
        while game.pacing.clocks.tick < start + 80 {
            let k = game.pacing.clocks.tick - start;
            let y = match k {
                8..12 => 1.0,
                40..44 => -1.0,
                _ => 0.0,
            };
            game.platform.pads.devices[0].inputs.sticks[3] = y;
            game.advance(1.0 / hz as f32).unwrap();
            by_tick.insert(game.pacing.clocks.tick - start, target(&game));
        }
        by_tick
    };
    let at60 = run(60.0);
    let changes = |m: &std::collections::BTreeMap<u64, _>| m.iter().zip(m.iter().skip(1)).filter(|(a, b)| a.1 != b.1).count();
    assert!(changes(&at60) >= 2, "two shifts at 60 fps: {at60:?}");
    for hz in [30.0, 144.0, 200.0] {
        let at = run(hz);
        for (tick, s) in &at {
            if let Some(want) = at60.get(tick) {
                assert_eq!(s, want, "{hz} fps, tick {tick}");
            }
        }
    }
}

/// #536: one controller seen as two devices (an Xbox pad under two ids)
/// whose reports come a few ms apart: one press is one gear, at 30, 60, 144
/// and 200 fps.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn one_press_on_a_pad_seen_twice_shifts_once() {
    testkit::game();
    for fps in [30.0f32, 60.0, 144.0, 200.0] {
        let mut game = free_roam(true);
        ticks(&mut game, 30);
        assert_eq!(gear(&game), FIRST);
        let t0 = game.seconds();
        let mut script = String::from("0 connect 1 045e 02ff\n0 connect 2 045e 0b12\n");
        // Up, up, down: a second apart, the copy a little later each time.
        for (k, (b, lag)) in [("r1", 0.008f32), ("r1", 0.016), ("l1", 0.004)].into_iter().enumerate() {
            let at = t0 + 0.2 + k as f32;
            for (pad, t) in [(1, at), (2, at + lag)] {
                script += &format!("{t} button {pad} {b} 1\n{} button {pad} {b} 0\n", t + 0.1);
            }
        }
        game.platform.pads = ob_pad::pad::host::Host::scripted(&script);
        for (k, want) in [FIRST + 1, FIRST + 2, FIRST + 1].into_iter().enumerate() {
            while game.seconds() < t0 + 1.1 + k as f32 {
                game.advance(1.0 / fps).unwrap();
            }
            assert_eq!(game.platform.pads.devices.len(), 2);
            assert_eq!(gear(&game), want, "{fps} fps, press {k}");
        }
    }
}
