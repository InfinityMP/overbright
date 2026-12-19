//! The front-end mouse of MC_Main's questions and messages and the dialogs:
//! one handler per screen, called by `Game::fe_mouse` (cut from it;
//! statement order unchanged).

use super::MouseCtx;
use crate::{Game, Menu, Mode};
use ob_menus::frontend::screens;
use ob_core::input::Key;

impl Game {
    // MC_Main's Yes / No (the profile questions): as the dialogs
    // (**observed** under Wine: a move over a button focuses it, a
    // click answers it). MC_Main's handler 0x4FB8F0 has no mouse
    // prov: open game.mouse.fe_mouse-5
    // case of its own; where the original takes it is **open**.
    pub(super) fn mouse_mc_main(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        let Mode::Menu(Menu::McMain(mc)) = &self.mode else { return Ok(()) };
        let selected = mc.selected;
        let over = screens::MC_MAIN_GROUPS[..2].iter().position(|&g| c.drawn("MC_Main", g));
        if let Some(i) = over {
            if i != selected
                && let Mode::Menu(Menu::McMain(mc)) = &mut self.mode
            {
                mc.selected = i;
            }
            if c.m.pressed {
                return self.mouse_key(Key::Accept);
            }
        }
        Ok(())
    }

    // MC_Main's name editor with On-Screen Keys and Paste on (opt-in; off, the editor has no mouse, as the
    // original's): a click on the editor opens the keys, a move over a key focuses it, a click types it, a
    // click away from them closes them.
    pub(super) fn mouse_mc_name(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        let p = c.canvas() + glam::Vec2::new(320.0, 240.0);
        let Mode::Menu(Menu::McMain(mc)) = &mut self.mode else { return Ok(()) };
        let Some(osk) = mc.osk.as_mut() else {
            if c.m.pressed {
                mc.toggle_osk();
            }
            return Ok(());
        };
        match osk.key_at(p) {
            Some((row, col)) => {
                osk.row = row;
                osk.col = col;
                if c.m.pressed {
                    return self.mouse_key(Key::Accept);
                }
            }
            None if c.m.pressed && !osk.over(p) => mc.osk = None,
            None => {}
        }
        Ok(())
    }

    // MC_Main's messages (one button in the middle slot, two the
    // left and right): likewise.
    pub(super) fn mouse_mc_message(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        let Mode::Menu(Menu::McMessage(mc, _)) = &self.mode else { return Ok(()) };
        let selected = mc.selected;
        let slots: &[usize] = if mc.buttons.len() == 1 { &[2] } else { &[0, 1] };
        let over = slots.iter().position(|&k| c.drawn("MC_Main", screens::MC_MAIN_GROUPS[k]));
        if let Some(i) = over {
            if i != selected
                && let Mode::Menu(Menu::McMessage(mc, _)) = &mut self.mode
            {
                mc.selected = i;
            }
            if c.m.pressed {
                return self.mouse_key(Key::Accept);
            }
        }
        Ok(())
    }

    // The dialogs: a move over a button focuses it, a click accepts
    // it (**observed** under Wine on the profile and quit questions;
    // the dialog class's own handler is not traced).
    pub(super) fn mouse_dialog(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        let Mode::Menu(Menu::Dialog(d, _)) = &self.mode else { return Ok(()) };
        let (package, groups, selected) = (d.package, d.button_groups(), d.selected);
        let over = groups.iter().position(|&g| c.drawn(package, g));
        if let Some(i) = over {
            if i != selected
                && let Mode::Menu(Menu::Dialog(d, _)) = &mut self.mode
            {
                d.selected = i;
            }
            if c.m.pressed {
                return self.mouse_key(Key::Accept);
            }
        }
        Ok(())
    }
}

impl Game {
    /// The mouse on the LAN tab's dialog: a move over a button focuses it, a click accepts it; on the join code page a
    /// click opens the on-screen keys (the setting on), a move over a key focuses it, a click types it, a click away from
    /// them closes them.
    pub(super) fn mouse_lan_online(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        let p = c.canvas() + glam::Vec2::new(320.0, 240.0);
        let text_entry = self.settings.enh.pad.text_entry;
        let Mode::Menu(Menu::LanOnline(l)) = &self.mode else { return Ok(()) };
        let page = l.page;
        let name = page == crate::menus::lan_online::LanPage::Name;
        if matches!(page, crate::menus::lan_online::LanPage::Code | crate::menus::lan_online::LanPage::Name)
            && let Some(keys) = &l.field.keys
        {
            let at = keys.key_at(p);
            let over = keys.over(p);
            let Some(l) = self.lan_online_mut_pub() else { return Ok(()) };
            match at {
                Some((row, col)) => {
                    let k = l.field.keys.as_mut().expect("up");
                    k.row = row;
                    k.col = col;
                    if c.m.pressed {
                        return self.mouse_key(Key::Accept);
                    }
                }
                None if c.m.pressed && !over => l.field.keys = None,
                None => {}
            }
            return Ok(());
        }
        // Create Game's name box (#748): no buttons of its own (the help bar's Back and Continue take clicks); a click
        // shows the on-screen keys, as on the profile name box.
        if name {
            if c.m.pressed && text_entry {
                self.lan_online_toggle_keys();
            }
            return Ok(());
        }
        let d = self.lan_online_dialog(l, 0.0);
        let (package, groups) = (d.package, d.button_groups());
        let over = groups.iter().position(|&g| c.drawn(package, g));
        match over {
            Some(i) => {
                let Some(l) = self.lan_online_mut_pub() else { return Ok(()) };
                l.selected = i;
                l.in_box = false;
                if c.m.pressed {
                    return self.mouse_key(Key::Accept);
                }
            }
            None if c.m.pressed && page == crate::menus::lan_online::LanPage::Code && text_entry => self.lan_online_toggle_keys(),
            None => {}
        }
        Ok(())
    }
}
