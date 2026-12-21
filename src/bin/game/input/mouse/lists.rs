//! The front-end mouse of MC_List and UI_SMS_Mailbox: one handler per screen,
//! called by `Game::fe_mouse` (cut from it; statement order
//! unchanged).

use super::{LT_ARROW, MouseCtx, RT_ARROW};
use crate::{Game, Menu, Mode};
use ob_formats::formats::hash::fe_hash;
use ob_core::input::Key;

impl Game {
    // MC_List (0x4E8FC0 → 0x54EB90, +0xA4 / +0xA8 = 0): a move over
    // a row selects it, the wheel steps; a click does nothing.
    pub(super) fn mouse_mc_list(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        let Mode::Menu(Menu::McList(l)) = &self.mode else { return Ok(()) };
        use ob_menus::frontend::screens::mc_list;
        let top = l.top;
        let n = l.names.len();
        let row = (0..mc_list::ROWS)
            .filter(|&r| top + r < n)
            .find(|&r| c.drawn("MC_List", mc_list::BACKING + r as u32) || c.drawn("MC_List", mc_list::NAME + r as u32));
        if let Some(r) = row {
            if c.wheel.is_some() {
                return self.mouse_key(if c.m.wheel < 0.0 { Key::Down } else { Key::Up });
            }
            if let Mode::Menu(Menu::McList(l)) = &mut self.mode {
                l.selected = top + r;
            }
        }
        Ok(())
    }

    // The Time Trials board (a clone extra in the results screen): a move over a row selects it, a click on the
    // selected row picks it (its ghost), the wheel steps.
    pub(super) fn mouse_trial_board(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        let Mode::Menu(Menu::TrialBoard(b)) = &self.mode else { return Ok(()) };
        let (top, selected, n) = (b.top, b.selected, b.rows.len());
        let rankings = b.look == ob_menus::frontend::screens::BoardLook::Rankings;
        let row = (0..b.window()).filter(|&r| top + r < n).find(|&r| {
            if rankings {
                // The rankings screen's rows (#780): the rank and the name of each.
                return ["RANK_TEXT", "RANK_NAME"].iter().any(|f| c.drawn("UI_OLRankings_Overall", fe_hash(&format!("{f}_{}", r + 1))));
            }
            ["RANKING", "PLAYER", "CAR", "TIME"].iter().any(|f| c.drawn("UI_PostRaceResults", fe_hash(&format!("{f}_DATA_{}", r + 1))))
                || c.drawn("UI_PostRaceResults", 0x949F_4946 + r as u32)
        });
        let Some(r) = row else { return Ok(()) };
        if c.wheel.is_some() {
            return self.mouse_key(if c.m.wheel < 0.0 { Key::Down } else { Key::Up });
        }
        if c.m.pressed && top + r == selected {
            return self.mouse_key(Key::Accept);
        }
        if let Mode::Menu(Menu::TrialBoard(b)) = &mut self.mode {
            b.select(top + r);
        }
        Ok(())
    }

    // Infinity's list (a clone extra in the LAN screen): as the Time Trials board.
    pub(super) fn mouse_infinity_list(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        use ob_menus::frontend::screens::ServerList;
        let Mode::Menu(Menu::InfinityList(l)) = &mut self.mode else { return Ok(()) };
        let (top, n) = (l.top, l.rows.len());
        let on = |r: &usize| ServerList::objects(*r).iter().any(|o| c.drawn("UI_PC_LAN_ServerSelect", *o));
        let Some(r) = (0..ServerList::ROWS).filter(|&r| top + r < n).find(on) else { return Ok(()) };
        if c.wheel.is_some() {
            return self.mouse_key(if c.m.wheel < 0.0 { Key::Down } else { Key::Up });
        }
        if c.m.pressed && top + r == l.selected {
            return self.mouse_key(Key::Accept);
        }
        l.selected = top + r;
        Ok(())
    }

    // UI_SMS_Mailbox (0x4CCC10): its rows are an icon scroller with
    // +0xA4 = Select, +0xA8 = 1: a click on another row selects
    // it, on the selected one opens it; the wheel steps inside the
    // list's box. The mailbox arrows (PC_LTrigger_Icon /
    // PC_RTrigger_Icon) step the mailbox (**observed** under Wine;
    // prov: open game.mouse.fe_mouse-4
    // the code that does it is **open**).
    pub(super) fn mouse_sms(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        let Mode::Menu(Menu::SmsMailbox(mb)) = &self.mode else { return Ok(()) };
        use ob_menus::frontend::sms::mailbox_objects;
        let (top, selected, n) = (mb.top, mb.selected, mb.rows.len());
        let package = "UI_SMS_Mailbox";
        if c.m.pressed {
            if c.hit(package, LT_ARROW) {
                return self.mouse_key(Key::LTrigger);
            }
            if c.hit(package, RT_ARROW) {
                return self.mouse_key(Key::RTrigger);
            }
        }
        if c.wheel.is_some() && c.hit(package, fe_hash("scrollerina_area")) {
            return self.mouse_key(if c.m.wheel < 0.0 { Key::Down } else { Key::Up });
        }
        if c.m.pressed {
            let row = (0..mailbox_objects::ROWS)
                .filter(|&r| top + r < n)
                .find(|&r| c.drawn(package, fe_hash(&format!("HIGH_LIGHT_{}", r + 1))));
            if let Some(r) = row {
                if top + r == selected {
                    return self.mouse_key(Key::Accept);
                }
                if let Mode::Menu(Menu::SmsMailbox(mb)) = &mut self.mode {
                    mb.selected = top + r;
                    mb.moved = c.now;
                }
            }
        }
        Ok(())
    }
}

impl Game {
    /// PC_OL_Lobby (#747): a move over a button focuses it and a click presses it; a move over a game's row selects it,
    /// a click on the selected row joins it; the wheel and the scroll bar's arrows step the list.
    pub(super) fn mouse_lan_lobby(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        use ob_menus::frontend::screens::{LOBBY_ARROWS, LOBBY_BUTTONS, LOBBY_LABELS, LOBBY_PACKAGE as P, LOBBY_ROWS, LobbyFocus, lobby_band, lobby_field};
        let now = self.now();
        let Mode::Menu(Menu::LanLobby(l)) = &mut self.mode else { return Ok(()) };
        if let Some(i) = (0..4).find(|&i| c.drawn(P, LOBBY_BUTTONS[i]) || c.drawn(P, LOBBY_LABELS[i])) {
            l.hover_button(i, now);
            if c.m.pressed {
                return self.mouse_key(Key::Accept);
            }
            return Ok(());
        }
        if c.m.pressed && let Some(a) = (0..2).find(|&a| c.drawn(P, LOBBY_ARROWS[a])) {
            l.step(a == 1, now);
            return Ok(());
        }
        let row = (0..LOBBY_ROWS).find(|&r| c.hit(P, lobby_band(r)) || c.drawn(P, lobby_field("text", r)));
        let Some(r) = row else { return Ok(()) };
        if c.wheel.is_some() {
            l.step(c.m.wheel < 0.0, now);
            return Ok(());
        }
        let was = (l.panel.focus, l.panel.selected);
        if l.hover_row(r, now) && c.m.pressed && was == (LobbyFocus::List, l.panel.selected) {
            return self.mouse_key(Key::Accept);
        }
        Ok(())
    }

    /// The Servers screen (#766), as the lobby by the mouse: a move over a button focuses it and a click presses it; a
    /// move over a row selects it, a click on the selected row connects; the wheel and the bar's arrows step the list.
    pub(super) fn mouse_servers(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        use ob_menus::frontend::screens::{LOBBY_ARROWS, LOBBY_BUTTONS, LOBBY_LABELS, LOBBY_PACKAGE as P, LOBBY_ROWS, ServersFocus, lobby_band, lobby_field};
        let now = self.now();
        let Mode::Menu(Menu::Servers(l)) = &mut self.mode else { return Ok(()) };
        if let Some(i) = (0..4).find(|&i| c.drawn(P, LOBBY_BUTTONS[i]) || c.drawn(P, LOBBY_LABELS[i])) {
            l.hover_button(i, now);
            if c.m.pressed {
                return self.mouse_key(Key::Accept);
            }
            return Ok(());
        }
        if c.m.pressed && let Some(a) = (0..2).find(|&a| c.drawn(P, LOBBY_ARROWS[a])) {
            l.step(a == 1, now);
            return Ok(());
        }
        let row = (0..LOBBY_ROWS).find(|&r| c.hit(P, lobby_band(r)) || c.drawn(P, lobby_field("text", r)));
        let Some(r) = row else { return Ok(()) };
        if c.wheel.is_some() {
            l.step(c.m.wheel < 0.0, now);
            return Ok(());
        }
        let was = (l.panel.focus, l.panel.selected);
        if l.hover_row(r, now) && c.m.pressed && was == (ServersFocus::List, l.panel.selected) {
            return self.mouse_key(Key::Accept);
        }
        Ok(())
    }

    /// The Server Lobby (#773), as the lobby by the mouse: a move over a button focuses it and a click presses it; a
    /// move over a row selects it, a click on the selected row takes it (a lobby: joins); the wheel and the bar's
    /// arrows step the list.
    pub(super) fn mouse_server_lobby(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        use ob_menus::frontend::screens::{LOBBY_ARROWS, LOBBY_BUTTONS, LOBBY_LABELS, LOBBY_PACKAGE as P, LOBBY_ROWS, PanelFocus, lobby_band, lobby_field};
        let now = self.now();
        // The chat box (#774) first, as the Game Room's.
        {
            use crate::menus::room_chat::ChatMouse;
            let p = c.canvas() + glam::Vec2::new(320.0, 240.0);
            match self.lan_room_chat_mouse(p, c.m.pressed, c.m.wheel) {
                ChatMouse::Taken => return Ok(()),
                ChatMouse::Press => return self.mouse_key(Key::Accept),
                ChatMouse::Free => {}
            }
        }
        let Mode::Menu(Menu::ServerLobby(l)) = &mut self.mode else { return Ok(()) };
        let len = l.len();
        if let Some(i) = (0..4).find(|&i| c.drawn(P, LOBBY_BUTTONS[i]) || c.drawn(P, LOBBY_LABELS[i])) {
            l.panel.hover_button(i, now);
            if c.m.pressed {
                return self.mouse_key(Key::Accept);
            }
            return Ok(());
        }
        if c.m.pressed && let Some(a) = (0..2).find(|&a| c.drawn(P, LOBBY_ARROWS[a])) {
            l.panel.step(a == 1, len, now);
            return Ok(());
        }
        let row = (0..LOBBY_ROWS).find(|&r| c.hit(P, lobby_band(r)) || c.drawn(P, lobby_field("text", r)));
        let Some(r) = row else { return Ok(()) };
        if c.wheel.is_some() {
            l.panel.step(c.m.wheel < 0.0, len, now);
            return Ok(());
        }
        let was = (l.panel.focus, l.panel.selected);
        if l.panel.hover_row(r, len, now) && c.m.pressed && was == (PanelFocus::List, l.panel.selected) {
            return self.mouse_key(Key::Accept);
        }
        Ok(())
    }

    /// PC_OL_GameRoom by the mouse: a move over the button or a row focuses it, a click presses it (a click on a
    /// focused row as Accept); the wheel over the rows scrolls them.
    pub(super) fn mouse_lan_room(&mut self, c: &MouseCtx) -> anyhow::Result<()> {
        use ob_menus::frontend::screens::{ROOM_BUTTON, ROOM_BUTTON_GROUP, ROOM_PACKAGE as P, ROOM_ROWS, RoomFocus, room_band, room_name};
        let now = self.now();
        let view = self.lan_room_view();
        // The chat box (#757) first.
        {
            use crate::menus::room_chat::ChatMouse;
            let p = c.canvas() + glam::Vec2::new(320.0, 240.0);
            match self.lan_room_chat_mouse(p, c.m.pressed, c.m.wheel) {
                ChatMouse::Taken => return Ok(()),
                ChatMouse::Press => return self.mouse_key(Key::Accept),
                ChatMouse::Free => {}
            }
        }
        let Mode::Menu(Menu::LanRoom(r)) = &mut self.mode else { return Ok(()) };
        // The player options panel (#750) takes the mouse while it is open: a move over a row focuses it, a click on
        // the focused row takes it.
        if let Some(o) = r.open_options(&view) {
            use ob_menus::frontend::screens::{CLIENT_OPTIONS_PACKAGE, HOST_OPTIONS_PACKAGE, option_band, option_text};
            let pk = if view.host { HOST_OPTIONS_PACKAGE } else { CLIENT_OPTIONS_PACKAGE };
            let (n, was) = (o.items.len(), o.selected);
            let h = view.host;
            if let Some(i) = (0..n).find(|&i| c.hit(pk, option_band(h, i)) || c.drawn(pk, option_text(h, i))) {
                r.hover_option(&view, i, now);
                if c.m.pressed && was == i {
                    return self.mouse_key(Key::Accept);
                }
            }
            return Ok(());
        }
        if c.drawn(P, ROOM_BUTTON_GROUP) || c.drawn(P, ROOM_BUTTON) {
            r.hover_button(now);
            if c.m.pressed {
                return self.mouse_key(Key::Accept);
            }
            return Ok(());
        }
        let Some(v) = (0..ROOM_ROWS).find(|&v| c.hit(P, room_band(v)) || c.drawn(P, room_name(v))) else { return Ok(()) };
        if c.wheel.is_some() {
            r.scroll(&view, c.m.wheel < 0.0);
            return Ok(());
        }
        let was = r.focus;
        if r.hover_row(&view, v, now) && c.m.pressed && was == RoomFocus::Row(r.top + v) {
            return self.mouse_key(Key::Accept);
        }
        Ok(())
    }
}
