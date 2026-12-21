//! #422: a held direction repeats in the menus as in the original
//! (FEngine_ProcessPad 0x54D4C0: the press, 320 package ms later, then
//! every 120; `ob_menus::frontend::dir_repeat`), the keyboard's arrows
//! and the d-pad alike, on the same ticks at any display rate.

use super::*;
use ob_pad::pad::host::Btn;

/// How the direction is held.
#[derive(Clone, Copy, Debug)]
enum Hold {
    Key,
    Pad,
}

/// The main menu with Right held for `held` ticks from 10 ticks after it
/// came up, drawn at `hz`: the ticks (from the press) after whose frame the
/// selection had moved, with the tick count before that frame (the move
/// lies in between).
fn moves(hz: f32, hold: Hold, held: u64) -> Vec<(u64, u64)> {
    crate::tests::testkit::game();
    let mut game = Game::new().unwrap();
    if matches!(hold, Hold::Pad) {
        game.platform.pads = ob_pad::pad::host::Host::scripted("0 connect 1 045e 0b12\n");
    }
    game.mode = game.icon_menu(MenuKind::Main);
    game.advance_for(0.5).unwrap();
    let selected = |g: &Game| match &g.mode {
        Mode::Menu(Menu::Icons(m, MenuKind::Main)) => m.selected,
        _ => panic!("{hz} Hz: the main menu"),
    };
    let start = selected(&game);
    let press = game.pacing.clocks.tick + 10;
    if matches!(hold, Hold::Key) {
        game.input_at(press, InputEvent::press(KeyCode::ArrowRight));
        game.input_at(press + held, InputEvent::KeyUp(KeyCode::ArrowRight));
    }
    let (mut out, mut last) = (Vec::new(), start);
    while game.pacing.clocks.tick < press + held + 40 {
        let before = game.pacing.clocks.tick;
        if let Hold::Pad = hold {
            // The pads are polled at each tick; a frame's ticks all see the
            // state set before it: held from the frame whose first tick is
            // the press's.
            let on = before >= press && before < press + held;
            game.platform.pads.devices[0].inputs.buttons[Btn::Right as usize] = on;
        }
        game.advance(1.0 / hz).unwrap();
        let now = selected(&game);
        if now != last {
            assert_eq!(now, last + 1, "{hz} Hz: one step at a time");
            out.push((before.saturating_sub(press), game.pacing.clocks.tick - press));
            last = now;
        }
    }
    out
}

/// The tick each move happened on at 60 Hz (one tick a frame).
fn ticks(m: &[(u64, u64)]) -> Vec<u64> {
    m.iter().map(|&(_, after)| after - 1).collect()
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_held_arrow_repeats_at_the_originals_times_at_any_rate() {
    ob_game::test_isolation::exclusive();
    let at60 = moves(60.0, Hold::Key, 30);
    let t = ticks(&at60);
    eprintln!("60 Hz: moves on ticks {t:?}");
    // The press, the first repeat 320 package ms later (16 or 17 ticks of
    // 20 / 19 / 20 ms), then every 120 (6 or 7).
    assert_eq!(t[0], 0, "the press moves at once");
    assert!(t[1] == 16 || t[1] == 17, "first repeat on tick {}", t[1]);
    for w in t[1..].windows(2) {
        assert!(w[1] - w[0] == 6 || w[1] - w[0] == 7, "repeat gap {:?}", w);
    }
    // The ticks' package ms here (20, 19, 20, …) put them on 17, 23, 29;
    // let go at 30: no more moves.
    assert_eq!(t, vec![0, 17, 23, 29], "30 ticks held");
    for hz in [30.0f32, 144.0, 200.0] {
        let m = moves(hz, Hold::Key, 30);
        assert_eq!(m.len(), at60.len(), "{hz} Hz: as many moves");
        for (i, (&(before, after), &tick)) in m.iter().zip(t.iter()).enumerate() {
            assert!(
                before <= tick && tick < after,
                "{hz} Hz, move {i}: tick {tick} not in this frame's ticks {before}..{after}"
            );
        }
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_held_d_pad_repeats_like_the_arrows() {
    ob_game::test_isolation::exclusive();
    let key = ticks(&moves(60.0, Hold::Key, 30));
    let pad = ticks(&moves(60.0, Hold::Pad, 30));
    // The pad is held from its press tick's frame (the frame's first tick
    // at 60 Hz: the same tick as the key's press).
    assert_eq!(pad, key, "the d-pad repeats on the arrows' ticks");
    let at144 = moves(144.0, Hold::Pad, 30);
    assert_eq!(at144.len(), key.len(), "144 Hz: as many moves");
}

/// #536: one controller seen as two devices whose reports come a few ms
/// apart: a tap of the d-pad or the stick moves the selection one step, at
/// 30, 60, 144 and 200 fps.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn one_tap_on_a_pad_seen_twice_moves_once() {
    ob_game::test_isolation::exclusive();
    crate::tests::testkit::game();
    for fps in [30.0f32, 60.0, 144.0, 200.0] {
        let mut game = Game::new().unwrap();
        game.mode = game.icon_menu(MenuKind::Main);
        game.advance_for(0.5).unwrap();
        let t0 = game.seconds();
        let mut script = String::from("0 connect 1 045e 02ff\n0 connect 2 045e 0b12\n");
        for (k, (input, lag)) in
            [("button right", 0.008f32), ("axis lx", 0.016), ("button right", 0.016)].into_iter().enumerate()
        {
            let (kind, name) = input.split_once(' ').unwrap();
            let at = t0 + 0.2 + 0.5 * k as f32;
            for (pad, t) in [(1, at), (2, at + lag)] {
                script += &format!("{t} {kind} {pad} {name} 1\n{} {kind} {pad} {name} 0\n", t + 0.1);
            }
        }
        game.platform.pads = ob_pad::pad::host::Host::scripted(&script);
        let selected = |g: &Game| match &g.mode {
            Mode::Menu(Menu::Icons(m, MenuKind::Main)) => m.selected,
            _ => panic!("{fps} fps: the main menu"),
        };
        let start = selected(&game);
        for k in 0..3 {
            while game.seconds() < t0 + 0.6 + 0.5 * k as f32 {
                game.advance(1.0 / fps).unwrap();
            }
            assert_eq!(selected(&game), start + k + 1, "{fps} fps, tap {k}");
        }
    }
}
