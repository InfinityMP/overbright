//! W A S D in Menus (`enh.menu_wasd`, off = the original: the arrow keys only).
//!
//! The original's front-end keyboard map has the arrows for the four directions (`input::dispatch`); W, A, S
//! and D do nothing there. With the option on, the four letters are the arrows' twins on the menus and the
//! replay controls: same press, same held-direction repeat (`input::fe_repeat`, the package clock, so the same
//! at any frame rate).
//!
//! They stay letters wherever a letter means something else:
//! - in a text box (the profile name, the LAN name / address / join code boxes, a focused chat line): typing;
//! - on the title screen (the cheat codes' input);
//! - while a Controls page capture waits for a key (the capture binds the letter);
//! - while driving, in free roam, in photo mode or the free camera: the driving keys.
//!
//! A letter held from outside the menus (the throttle held when Pause opens) does not repeat into the menu:
//! only a press that the menu took counts as held ([`Platform::menu_wasd`]).

use crate::*;

/// The arrow a letter stands for.
pub(crate) fn twin(code: KeyCode) -> Option<KeyCode> {
    match code {
        KeyCode::KeyW => Some(KeyCode::ArrowUp),
        KeyCode::KeyS => Some(KeyCode::ArrowDown),
        KeyCode::KeyA => Some(KeyCode::ArrowLeft),
        KeyCode::KeyD => Some(KeyCode::ArrowRight),
        _ => None,
    }
}

impl Game {
    /// Whether a letter would be typed right now: a text box has the keyboard.
    pub(crate) fn typing_in_menu(&self) -> bool {
        use crate::menus::lan_online::LanPage;
        match &self.mode {
            Mode::Menu(Menu::McMain(m)) => m.step == McStep::Name,
            Mode::Menu(Menu::LanOnline(l)) => {
                matches!(l.page, LanPage::Name | LanPage::Address) || (l.page == LanPage::Code && l.in_box)
            }
            Mode::Menu(Menu::Splash(_)) => true,
            Mode::Menu(Menu::Controls(c)) => c.capturing,
            _ => self.lan_room_chat_focused(),
        }
    }

    /// The arrow `code` stands for on a menu screen with the option on and no text box up, else `code` itself.
    /// A taken letter is remembered as held (`fe_repeat` repeats it).
    pub(crate) fn menu_wasd_key(&mut self, code: KeyCode) -> KeyCode {
        let Some(arrow) = twin(code) else { return code };
        let screen =
            matches!(&self.mode, Mode::Menu(_)) || matches!(&self.mode, Mode::Race(r) if r.replay.playback.is_some());
        if !self.settings.enh.pad.menu_wasd
            || !screen
            || self.typing_in_menu()
            || self.photo.is_some()
            || self.free_camera.is_some()
        {
            return code;
        }
        self.platform.menu_wasd.insert(code);
        arrow
    }

    /// The arrows a taken W A S D is holding, for the repeat.
    pub(crate) fn menu_wasd_held(&self, arrow: KeyCode) -> bool {
        self.settings.enh.pad.menu_wasd
            && self.platform.menu_wasd.iter().any(|k| twin(*k) == Some(arrow) && self.platform.keys.contains(k))
    }
}
