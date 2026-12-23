//! The LAN tab's online actions (#745): Host Game, Join Game, Leave Game, with online play on.
//!
//! With Online off (the default) the LAN tab is the original's UI_PC_LAN_ServerSelect and none of this is reachable.
//! With the launcher's Online switch on, Accept on the finished search opens this dialog over the same screen, in the
//! game's own dialog look. Both actions go through `Game::online_session_start`, the function the launcher's Play
//! reaches through the game's start (`online_session_begin`): one session, either entry. The join code box takes the
//! join/room code rules of `text_entry`; paste and on-screen keys are the "On-Screen Keys and Paste" setting's, as in the
//! profile name box (off: typing only).

use crate::*;
use ob_menus::frontend::online_text as tx;
use ob_menus::frontend::text_entry::{Pressed, TextField, TextRules};
use ob_net::session::Room;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LanPage {
    /// Host Game or Join Game.
    Choose,
    /// The join code box.
    Code,
    /// A session is held: Leave Game.
    InGame,
    /// What others can see, before the first Host Game or Join Game of this profile (#746).
    Notice,
    /// Create Game's name box (#748): UI_PC_LAN, its label "Game name".
    Name,
    /// The Servers screen's Add server box (#766): UI_PC_LAN, its label "Server address".
    Address,
    /// The Servers screen's Remove question (#766).
    Remove,
    /// Connecting to the lobby server for a created or joined game (#764): the status dialog, Cancel leaves.
    Server,
}

#[derive(Clone, Debug)]
pub struct LanOnline {
    pub opened: f32,
    pub page: LanPage,
    /// The focused button.
    pub(crate) selected: usize,
    /// The join code page's focus is on the box (typing), not a button.
    pub(crate) in_box: bool,
    pub field: TextField,
    /// Why the last action did not start, or what to know.
    pub notice: Option<String>,
    /// The action the first-use notice holds back: Host Game, or Join with the code typed.
    pub pending: Option<Room>,
    /// The lobby this dialog stands over (#747; None: the original's server list, the #745 entry), and where Back
    /// returns.
    pub lobby: Option<Box<screens::LanLobby>>,
    /// The lobby game Join Game picked: where its host answered from, and its name. The code typed proves the host.
    pub target: Option<(std::net::SocketAddr, String)>,
    /// Create Game asked for this host: its lobby game is set up once the room names this game the host.
    pub create: bool,
    /// The lobby game Create Game's screens set up (#748); None: the lobby's default game.
    pub setup: Option<ob_net_proto::LobbySetup>,
    /// The Servers list this box or question stands over (#766).
    pub servers: Option<Box<screens::Servers>>,
    /// The server game the first-use notice holds back (#764), started on Continue.
    pub(crate) pending_server: Option<ob_online::internet::ServerAsk>,
    /// The server game being made (not joined) while the status dialog is up: its failure says no game was made elsewhere.
    pub(crate) server_create: bool,
    /// The server game is a Quick match's (#776): its failure says so.
    pub quick: bool,
}

impl LanOnline {
    pub fn new(now: f32, page: LanPage) -> LanOnline {
        LanOnline {
            opened: now,
            page,
            selected: 0,
            in_box: true,
            field: TextField::new(TextRules::JOIN_CODE),
            notice: None,
            lobby: None,
            target: None,
            create: false,
            setup: None,
            pending: None,
            servers: None,
            pending_server: None,
            server_create: false,
            quick: false,
        }
    }
}

/// Why a typed join code did not work, as the box says it: a sentence, and for a typo what to do about it.
fn code_problem(why: &str) -> String {
    format!("{}.", ob_net::status::plain_reason(why).replace(" (its check failed)", ": compare it with the one the host sees"))
}

impl Game {
    /// Accept on the LAN tab with online play on: the actions, or the session already held.
    pub fn lan_online_open(&mut self, now: f32) -> Mode {
        let held = self.online_session_view().is_some() || self.online_play.net.is_some();
        Mode::Menu(Menu::LanOnline(Box::new(LanOnline::new(now, if held { LanPage::InGame } else { LanPage::Choose }))))
    }

    /// The first-use notice is due: online is on and this profile has not confirmed it (no profile loaded: once a run).
    pub fn lan_notice_due(&self) -> bool {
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
        // A server game held back by the notice (#764): back to the lobby it was asked from; nothing was started.
        if let Mode::Menu(Menu::LanOnline(l)) = &self.mode
            && l.pending_server.is_some()
            && l.lobby.is_some()
        {
            self.mode = self.lan_back(0.0);
            return;
        }
        // The lobby's Create Game: back to the lobby (the dialog's own Choose page is not where it was asked).
        if let Mode::Menu(Menu::LanOnline(l)) = &self.mode
            && l.create
            && l.lobby.is_some()
            && matches!(l.pending, Some(Room::Host))
        {
            self.mode = self.lan_back(0.0);
            return;
        }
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
        // Create Game's host: its lobby game is staged once the room names this game the host.
        if ok && !join && self.lan_online_mut().is_some_and(|l| l.create) {
            let chosen = self.lan_online_mut().and_then(|l| l.setup.clone());
            self.online_play.lobby_setup = chosen.or_else(|| self.lan_default_lobby());
        }
        self.lan_online_started(r);
        if join && !ok && let Some(l) = self.lan_online_mut() {
            l.page = LanPage::Code;
            l.in_box = true;
        }
    }

    /// Back from the dialog: to the lobby it stands over, else the server list.
    pub(crate) fn lan_back(&self, now: f32) -> Mode {
        match &self.mode {
            Mode::Menu(Menu::LanOnline(l)) if l.servers.is_some() => Mode::Menu(Menu::Servers(l.servers.clone().expect("checked"))),
            Mode::Menu(Menu::LanOnline(l)) if l.lobby.is_some() => {
                self.lobby_screen(l.lobby.clone().expect("checked"), now)
            }
            _ => Mode::Menu(Menu::LanServers(now, false)),
        }
    }

    /// Host Game (or the lobby's Create Game): held back by the first-use notice the first time, like a join.
    pub(crate) fn lan_online_host(&mut self) {
        self.lan_online_go(Room::Host);
    }

    /// The join code typed, as the session takes it: for a game picked in the lobby, the code's secret with the
    /// address the game answered from; else the code as typed (a room code finds its host on the network).
    fn lan_join_room(l: &LanOnline) -> Room {
        let typed = l.field.text.clone();
        if let Some((addr, _)) = l.target
            && let Ok(ob_net::JoinTarget::Room(rc)) = ob_net::JoinTarget::parse(&typed)
        {
            return Room::Join(ob_net::JoinCode::with_secret(addr, rc.secret).to_text());
        }
        Room::Join(typed)
    }

    /// Join on the join code page: from the box, from the on-screen keys' Done or from the button. A game's join code
    /// (ten characters, #762) goes to the lobby server (#764), any other to its host.
    fn lan_code_join(&mut self, now: f32) {
        if self.lan_game_code_typed(now) {
            return;
        }
        let Some(l) = self.lan_online_mut() else { return };
        let room = Self::lan_join_room(l);
        self.lan_online_go(room);
    }

    /// The dialog a page shows.
    pub fn lan_online_dialog(&self, l: &LanOnline, now: f32) -> Dialog {
        let (text, buttons): (String, Vec<&str>) = match l.page {
            LanPage::Choose => (
                l.notice.clone().unwrap_or_else(|| tx::get("dialog.choose").into()),
                vec![tx::get("dialog.host"), tx::get("dialog.join")],
            ),
            LanPage::InGame => {
                let mine = self.online_session_is_mine();
                let text = match (&self.online_play.net, self.online_session_view()) {
                    (Some(n), _) if n.code.is_some() => match &n.code {
                        Some(c) => tx::fill("dialog.hosting_code", &[("code", c)]),
                        None => tx::get("dialog.hosting").to_string(),
                    },
                    (Some(_), _) => tx::get("dialog.joined").to_string(),
                    (None, Some(i)) => i.describe(),
                    (None, None) => tx::get("dialog.no_game").to_string(),
                };
                (
                    l.notice.clone().unwrap_or(text),
                    if mine { vec![tx::get("dialog.leave"), tx::get("dialog.back")] } else { vec![tx::get("dialog.back")] },
                )
            }
            LanPage::Notice => (ob_net::privacy::WHAT_OTHERS_CAN_SEE.to_string(), vec!["Continue", "Back"]),
            LanPage::Server => (l.notice.clone().unwrap_or_else(|| tx::get("internet.connecting").to_string()), vec![tx::get("internet.cancel")]),
            // Drawn as UI_PC_LAN (`lan_create_name_quads`); a dialog only for the mouse's buttons (none).
            LanPage::Name | LanPage::Address => (l.notice.clone().unwrap_or_default(), vec![tx::get("dialog.back")]),
            LanPage::Remove => (self.servers_remove_text(l), vec![tx::get("servers.remove_yes"), tx::get("dialog.back")]),
            LanPage::Code => {
                let caret = if l.in_box { "_" } else { "" };
                let code = format!("{}{caret}", l.field.text);
                let text = match &l.target {
                    Some((_, name)) => tx::fill("dialog.code_for", &[("name", name), ("code", &code)]),
                    None => tx::fill("dialog.code", &[("code", &code)]),
                };
                // Why it did not work stands over the code, which stays in view to be put right.
                let text = l.notice.as_ref().map_or(text.clone(), |why| format!("{}^{text}", code_problem(why)));
                (text, vec![tx::get("dialog.join_button"), tx::get("dialog.back")])
            }
        };
        let mut d = Dialog::new(screens::dialog_package(&self.game_data.assets, &text), &text, &buttons, l.opened);
        d.selected = l.selected.min(buttons.len() - 1);
        let _ = now;
        d
    }

    pub(crate) fn lan_online_quads(&self, l: &LanOnline, now: f32) -> Vec<Quad> {
        if l.page == LanPage::Name {
            return self.lan_create_name_quads(l, now);
        }
        if l.page == LanPage::Address {
            return self.servers_address_quads(l, now);
        }
        let mut quads = match (&l.lobby, &l.servers) {
            (_, Some(s)) => self.servers_quads(s, now),
            (Some(lobby), _) => lobby.quads(&self.game_data.assets, now),
            (None, None) => screens::lan_servers_quads(&self.game_data.assets, l.opened, now),
        };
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
        // From the lobby (#747/#748): a started session opens its Game Room (#749).
        if result.is_ok()
            && let Some(lobby) = self.lan_online_mut().and_then(|l| l.lobby.clone())
        {
            let now = self.now();
            self.lan_room_open(lobby, now);
            return;
        }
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
                        self.lan_online_host();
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
                Key::Accept if l.pending_server.is_some() => {
                    let ask = l.pending_server.take().expect("checked");
                    let lobby = l.lobby.clone();
                    // A Quick match's words (#776) waited with the game on this page.
                    let note = l.notice.take();
                    self.lan_notice_confirmed();
                    self.online_play.quick_note = note;
                    match lobby {
                        Some(lobby) => self.lan_server_go(lobby, ask, now),
                        None => self.mode = self.lan_back(now),
                    }
                }
                Key::Accept => {
                    let room = l.pending.take();
                    // The lobby's Create Game (#748): the notice comes before its screens; the name box follows.
                    let naming = l.create && l.setup.is_none() && matches!(room, Some(Room::Host));
                    let lobby = l.lobby.clone();
                    self.lan_notice_confirmed();
                    match (naming, lobby) {
                        (true, Some(lobby)) => self.lan_create_name(lobby, now),
                        _ => {
                            if let Some(room) = room {
                                self.lan_online_go(room);
                            }
                        }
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
            LanPage::Name => self.lan_name_key(key, now),
            LanPage::Address | LanPage::Remove => self.servers_page_key(key, now),
            // The status dialog's one button: Back or Cancel gives the session up and returns to the lobby.
            LanPage::Server => {
                if matches!(key, Key::Back | Key::Accept) {
                    self.lan_server_cancel(now);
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
                                l.notice = None;
                                if l.field.text.trim().is_empty() {
                                    l.in_box = false;
                                    l.selected = 0;
                                } else {
                                    self.lan_code_join(now);
                                }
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
                    // Over the lobby the box was opened from the lobby (Join Game, Join code): Back returns there.
                    (_, Key::Back) if l.lobby.is_some() => self.mode = self.lan_back(now),
                    (_, Key::Back) => {
                        l.page = LanPage::Choose;
                        l.selected = 1;
                    }
                    // In the box: Accept joins with what is typed, as the other boxes' does. With nothing typed it shows
                    // the keys (the setting on), else goes on to the buttons.
                    (true, Key::Accept) if !l.field.text.trim().is_empty() => self.lan_code_join(now),
                    (true, Key::Accept) if text_entry => l.field.toggle_keys(),
                    (true, Key::Accept | Key::Down | Key::Right) => {
                        l.in_box = false;
                        l.selected = 0;
                    }
                    (false, Key::Up) | (false, Key::Left) if l.selected == 0 => l.in_box = true,
                    (false, Key::Left | Key::Up) => l.selected = 0,
                    (false, Key::Right | Key::Down) => l.selected = 1,
                    (false, Key::Accept) if l.selected == 1 && l.lobby.is_some() => self.mode = self.lan_back(now),
                    (false, Key::Accept) if l.selected == 1 => {
                        l.page = LanPage::Choose;
                        l.selected = 1;
                    }
                    (false, Key::Accept) => self.lan_code_join(now),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Typed text and Backspace on the join code page (any keyboard; the box's rules drop what it does not take).
    pub fn lan_online_type(&mut self, backspace: bool, text: Option<&str>) {
        let Some(l) = self.lan_online_mut() else { return };
        let name = matches!(l.page, LanPage::Name | LanPage::Address);
        if (l.page != LanPage::Code || !l.in_box) && !name {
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
    pub fn lan_online_paste(&mut self, clipboard: &str) {
        let Some(l) = self.lan_online_mut() else { return };
        if matches!(l.page, LanPage::Code | LanPage::Name | LanPage::Address) {
            l.in_box = true;
            l.field.paste(clipboard);
            l.notice = None;
        }
    }

    /// Tab (the setting on) shows or hides the on-screen keys on the join code page.
    pub(crate) fn lan_online_toggle_keys(&mut self) {
        let Some(l) = self.lan_online_mut() else { return };
        if matches!(l.page, LanPage::Code | LanPage::Name | LanPage::Address) {
            l.in_box = true;
            l.field.toggle_keys();
        }
    }

    /// Create Game's name box (#748), as the profile name box takes keys (#742): typing edits, Select / Enter goes on,
    /// Back returns to the lobby; with On-Screen Keys and Paste on, Tab, the pad's Select or a click shows the keys, whose
    /// Done goes on as Enter does.
    fn lan_name_key(&mut self, key: Key, now: f32) {
        let Some(l) = self.lan_online_mut() else { return };
        if let Some(keys) = l.field.keys.as_mut() {
            match key {
                Key::Up => keys.step(0),
                Key::Down => keys.step(1),
                Key::Left => keys.step(2),
                Key::Right => keys.step(3),
                Key::Accept => {
                    l.notice = None;
                    if l.field.press_key() == Some(Pressed::Done) {
                        l.field.keys = None;
                        self.lan_create_named(now);
                    }
                }
                Key::Back => l.field.keys = None,
                _ => {}
            }
            return;
        }
        match key {
            Key::Back => {
                let room = self.online_play.create.take().and_then(|c| c.room);
                self.online_play.picking = false;
                self.mode = match room {
                    // The host's edit of its room's game (#750): back to the room, nothing changed.
                    Some(mut room) => {
                        room.opened = now;
                        room.focus_since = now;
                        Mode::Menu(Menu::LanRoom(room))
                    }
                    None => self.lan_back(now),
                };
            }
            Key::Accept => self.lan_create_named(now),
            _ => {}
        }
    }
}
