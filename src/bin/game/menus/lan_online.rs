//! The LAN tab's online actions (#745): Host Game, Join Game, Leave Game, with online play on.
//!
//! With Online off (the default) the LAN tab is the original's UI_PC_LAN_ServerSelect and none of this is reachable.
//! With the launcher's Online switch on, Accept on the finished search opens this dialog over the same screen, in the
//! game's own dialog look. Both actions go through `Game::online_session_start`, the function the launcher's Play
//! reaches through the game's start (`online_session_begin`): one session, either entry. The join code box takes the
//! join/room code rules of `text_entry`; paste and on-screen keys are the "On-Screen Keys and Paste" setting's, as in the
//! profile name box (off: typing only).

use crate::*;
use ob_menus::frontend::text_entry::{Pressed, TextField, TextRules};
use ob_net::session::Room;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LanPage {
    /// Host Game or Join Game.
    Choose,
    /// The join code box.
    Code,
    /// A session is held: Leave Game.
    InGame,
    /// What others can see, before the first Host Game or Join Game of this profile (#746).
    Notice,
}

#[derive(Clone, Debug)]
pub(crate) struct LanOnline {
    pub(crate) opened: f32,
    pub(crate) page: LanPage,
    /// The focused button.
    pub(crate) selected: usize,
    /// The join code page's focus is on the box (typing), not a button.
    pub(crate) in_box: bool,
    pub(crate) field: TextField,
    /// Why the last action did not start, or what to know.
    pub(crate) notice: Option<String>,
    /// The action the first-use notice holds back: Host Game, or Join with the code typed.
    pub(crate) pending: Option<Room>,
}

impl LanOnline {
    pub(crate) fn new(now: f32, page: LanPage) -> LanOnline {
        LanOnline { opened: now, page, selected: 0, in_box: true, field: TextField::new(TextRules::JOIN_CODE), notice: None, pending: None }
    }
}

impl Game {
    /// Accept on the LAN tab with online play on: the actions, or the session already held.
    pub(crate) fn lan_online_open(&mut self, now: f32) -> Mode {
        let held = self.online_session_view().is_some() || self.online_play.net.is_some();
        Mode::Menu(Menu::LanOnline(Box::new(LanOnline::new(now, if held { LanPage::InGame } else { LanPage::Choose }))))
    }

    /// The first-use notice is due: online is on and this profile has not confirmed it (no profile loaded: once a run).
    pub(crate) fn lan_notice_due(&self) -> bool {
        if !self.online_on() || self.online_play.notice_seen {
            return false;
        }
        !ob_menus::frontend::profiles::current_name()
            .is_some_and(|n| ob_net::privacy::seen_in(&ob_assets::mod_packs::sidecar::root(), &n))
    }

    /// The player confirmed the notice: remembered for the profile (a failed write only means it shows again).
    fn lan_notice_confirmed(&mut self) {
        self.online_play.notice_seen = true;
        if let Some(n) = ob_menus::frontend::profiles::current_name()
            && let Err(e) = ob_net::privacy::mark_seen_in(&ob_assets::mod_packs::sidecar::root(), &n)
        {
            log::warn!("online notice: the mark could not be kept: {e}");
        }
    }

    fn lan_notice_back(&mut self) {
        if let Some(l) = self.lan_online_mut() {
            let join = matches!(l.pending.take(), Some(Room::Join(_)));
            l.page = if join { LanPage::Code } else { LanPage::Choose };
            l.selected = 0;
            l.in_box = false;
        }
    }

    /// Host Game, or Join with `code`: held back by the notice the first time.
    fn lan_online_go(&mut self, room: Room) {
        if self.lan_notice_due() {
            if let Some(l) = self.lan_online_mut() {
                l.pending = Some(room);
                l.page = LanPage::Notice;
                l.selected = 0;
            }
            return;
        }
        let join = matches!(room, Room::Join(_));
        let r = self.online_session_start(room);
        let ok = r.is_ok();
        self.lan_online_started(r);
        if join && !ok && let Some(l) = self.lan_online_mut() {
            l.page = LanPage::Code;
            l.in_box = true;
        }
    }

    fn lan_back(&self, now: f32) -> Mode {
        Mode::Menu(Menu::LanServers(now, false))
    }

    /// The dialog a page shows.
    pub(crate) fn lan_online_dialog(&self, l: &LanOnline, now: f32) -> Dialog {
        let (text, buttons): (String, Vec<&str>) = match l.page {
            LanPage::Choose => (
                l.notice.clone().unwrap_or_else(|| "Host a game on this network, or join one with its code.".into()),
                vec!["Host Game", "Join Game"],
            ),
            LanPage::InGame => {
                let mine = self.online_session_is_mine();
                let text = match (&self.online_play.net, self.online_session_view()) {
                    (Some(n), _) if n.code.is_some() => match &n.code {
                        Some(c) => format!("Hosting a game. Players join with {c}"),
                        None => "Hosting a game.".to_string(),
                    },
                    (Some(_), _) => "You joined a game.".to_string(),
                    (None, Some(i)) => i.describe(),
                    (None, None) => "No game is running.".to_string(),
                };
                (l.notice.clone().unwrap_or(text), if mine { vec!["Leave Game", "Back"] } else { vec!["Back"] })
            }
            LanPage::Notice => (ob_net::privacy::WHAT_OTHERS_CAN_SEE.to_string(), vec!["Continue", "Back"]),
            LanPage::Code => {
                let caret = if l.in_box { "_" } else { "" };
                (l.notice.clone().unwrap_or_else(|| format!("Join code: {}{caret}", l.field.text)), vec!["Join", "Back"])
            }
        };
        let mut d = Dialog::new(screens::dialog_package(&self.game_data.assets, &text), &text, &buttons, l.opened);
        d.selected = l.selected.min(buttons.len() - 1);
        let _ = now;
        d
    }

    pub(crate) fn lan_online_quads(&self, l: &LanOnline, now: f32) -> Vec<Quad> {
        let mut quads = screens::lan_servers_quads(&self.game_data.assets, l.opened, now);
        quads.extend(self.lan_online_dialog(l, now).quads(&self.game_data.assets, now));
        if l.page == LanPage::Code
            && let Some(keys) = &l.field.keys
        {
            quads.extend(keys.quads(&self.game_data.assets));
        }
        quads
    }

    pub(crate) fn lan_online_mut_pub(&mut self) -> Option<&mut LanOnline> {
        self.lan_online_mut()
    }

    fn lan_online_mut(&mut self) -> Option<&mut LanOnline> {
        match &mut self.mode {
            Mode::Menu(Menu::LanOnline(l)) => Some(l),
            _ => None,
        }
    }

    /// What a start did: the page that follows.
    fn lan_online_started(&mut self, result: Result<(), crate::online_session::StartError>) {
        let held = self.online_session_is_mine();
        if let Some(l) = self.lan_online_mut() {
            match result {
                Ok(()) => {
                    l.page = LanPage::InGame;
                    l.notice = None;
                    l.selected = 0;
                }
                Err(e) => {
                    l.notice = Some(e.to_string());
                    l.page = if matches!(e, crate::online_session::StartError::Busy(_)) && !held { LanPage::InGame } else { LanPage::Choose };
                    l.selected = 0;
                }
            }
        }
    }

    pub(crate) fn lan_online_key(&mut self, key: Key, now: f32) -> Result<()> {
        let mine = self.online_session_is_mine();
        let Some(l) = self.lan_online_mut() else { return Ok(()) };
        let page = l.page;
        match page {
            LanPage::Choose => match key {
                Key::Left | Key::Up => l.selected = 0,
                Key::Right | Key::Down => l.selected = 1,
                Key::Back => self.mode = self.lan_back(now),
                Key::Accept => {
                    l.notice = None;
                    if l.selected == 0 {
                        self.lan_online_go(Room::Host);
                    } else {
                        l.page = LanPage::Code;
                        l.in_box = true;
                        l.selected = 0;
                    }
                }
                _ => {}
            },
            LanPage::Notice => match key {
                Key::Left | Key::Up => l.selected = 0,
                Key::Right | Key::Down => l.selected = 1,
                // Back goes to where the action was asked for; nothing was started or stored.
                Key::Back => self.lan_notice_back(),
                Key::Accept if l.selected == 1 => self.lan_notice_back(),
                Key::Accept => {
                    let room = l.pending.take();
                    self.lan_notice_confirmed();
                    if let Some(room) = room {
                        self.lan_online_go(room);
                    }
                }
                _ => {}
            },
            LanPage::InGame => {
                match key {
                    Key::Left | Key::Up => l.selected = 0,
                    Key::Right | Key::Down => l.selected = usize::from(mine),
                    Key::Back => self.mode = self.lan_back(now),
                    Key::Accept if mine && l.selected == 0 => {
                        self.online_session_leave();
                        if let Some(l) = self.lan_online_mut() {
                            l.page = LanPage::Choose;
                            l.notice = None;
                        }
                    }
                    Key::Accept => self.mode = self.lan_back(now),
                    _ => {}
                }
            }
            LanPage::Code => {
                // The on-screen keys, when up, take the directions.
                if l.field.keys.is_some() {
                    match key {
                        Key::Up => l.field.keys.as_mut().expect("up").step(0),
                        Key::Down => l.field.keys.as_mut().expect("up").step(1),
                        Key::Left => l.field.keys.as_mut().expect("up").step(2),
                        Key::Right => l.field.keys.as_mut().expect("up").step(3),
                        Key::Accept => {
                            if l.field.press_key() == Some(Pressed::Done) {
                                l.field.keys = None;
                                l.in_box = false;
                                l.selected = 0;
                            }
                        }
                        Key::Back => l.field.keys = None,
                        _ => {}
                    }
                    return Ok(());
                }
                l.notice = None;
                let text_entry = self.settings.enh.pad.text_entry;
                let Some(l) = self.lan_online_mut() else { return Ok(()) };
                match (l.in_box, key) {
                    (_, Key::Back) => {
                        l.page = LanPage::Choose;
                        l.selected = 1;
                    }
                    // In the box: Select shows the keys (the setting on), else goes on to the buttons.
                    (true, Key::Accept) if text_entry => l.field.toggle_keys(),
                    (true, Key::Accept | Key::Down | Key::Right) => {
                        l.in_box = false;
                        l.selected = 0;
                    }
                    (false, Key::Up) | (false, Key::Left) if l.selected == 0 => l.in_box = true,
                    (false, Key::Left | Key::Up) => l.selected = 0,
                    (false, Key::Right | Key::Down) => l.selected = 1,
                    (false, Key::Accept) if l.selected == 1 => {
                        l.page = LanPage::Choose;
                        l.selected = 1;
                    }
                    (false, Key::Accept) => {
                        let code = l.field.text.clone();
                        self.lan_online_go(Room::Join(code));
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Typed text and Backspace on the join code page (any keyboard; the box's rules drop what it does not take).
    pub(crate) fn lan_online_type(&mut self, backspace: bool, text: Option<&str>) {
        let Some(l) = self.lan_online_mut() else { return };
        if l.page != LanPage::Code || !l.in_box {
            return;
        }
        if backspace {
            l.field.type_char('\u{8}');
        } else if let Some(t) = text {
            t.chars().for_each(|c| {
                l.field.type_char(c);
            });
        }
        l.notice = None;
    }

    /// Ctrl+V / Shift+Insert on the join code page (the setting on).
    pub(crate) fn lan_online_paste(&mut self, clipboard: &str) {
        let Some(l) = self.lan_online_mut() else { return };
        if l.page == LanPage::Code {
            l.in_box = true;
            l.field.paste(clipboard);
            l.notice = None;
        }
    }

    /// Tab (the setting on) shows or hides the on-screen keys on the join code page.
    pub(crate) fn lan_online_toggle_keys(&mut self) {
        let Some(l) = self.lan_online_mut() else { return };
        if l.page == LanPage::Code {
            l.in_box = true;
            l.field.toggle_keys();
        }
    }
}
