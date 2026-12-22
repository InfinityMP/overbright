//! A held direction's repeat in the front end (FEngine_ProcessPad 0x54D4C0;
//! the model is `ob_menus::frontend::dir_repeat`).

use crate::*;

impl Game {
    /// One tick of the held-direction repeat, after the tick's key events
    /// and the controllers' frame (0x558C10 polls the FE pads once an
    /// iteration): the arrows held on the keyboard and the d-pad's menu
    /// directions held on the controllers (FENG_PAD_UP..RIGHT, rows 14–17)
    /// count the tick's package ms; a repeat goes to the screen as the
    /// direction's press. The counters run in every mode (0x558C10 polls in
    /// a race too); the repeat reaches the menus and the replay, where the
    /// controllers' presses go (`pad_frame`).
    pub(crate) fn fe_repeat(&mut self) {
        use ob_sim::pad::act::{MENU_DOWN, MENU_LEFT, MENU_RIGHT, MENU_UP};
        const ARROWS: [KeyCode; 4] = [KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::ArrowLeft, KeyCode::ArrowRight];
        let pad = self.platform.pads.held();
        let held: [bool; 4] = std::array::from_fn(|i| {
            self.platform.keys.contains(&ARROWS[i])
                || self.menu_wasd_held(ARROWS[i])
                || pad & (1u64 << [MENU_UP, MENU_DOWN, MENU_LEFT, MENU_RIGHT][i]) != 0
        });
        let ms = ob_core::game_clock::package_ms(self.pacing.clocks.dt);
        let Some(dir) = self.platform.dir_repeat.step(held, ms) else {
            return;
        };
        let fe =
            matches!(&self.mode, Mode::Menu(_)) || matches!(&self.mode, Mode::Race(r) if r.replay.playback.is_some());
        // The Controls screen's capture reads a new press, not a held key.
        let capturing = matches!(&self.mode, Mode::Menu(Menu::Controls(c)) if c.capturing);
        if !fe || capturing || self.photo.is_some() || self.free_camera.is_some() {
            return;
        }
        let mut exit = false;
        if let Err(e) = self.key(ARROWS[dir], &mut || exit = true) {
            eprintln!("{e:#}");
        }
        self.platform.exit_requested |= exit;
    }
}
