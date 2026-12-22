//! The Game Room's chat (#757): the game's side of the chat box (`screens::RoomChat`). The connection's chat events come
//! in on the simulation tick (`Game::online_net_tick`), whichever screen is up, so a race never loses a line; the room
//! shows them under its player list.
//!
//! - **Typing.** Tab (keyboard), C or the pad's Button1, or a click on the chat area makes the box the focus; typed
//!   letters then go into the line (every key while the box has the focus is text, so none of them moves the room), Enter
//!   sends, Esc leaves the box (the typed text stays). The on-screen keys (#742's `OnScreenKeys` on the chat's rules)
//!   open with Button1 and from the box with Tab or a second click: d-pad moves, Select types, the top button erases, Done
//!   sends, Back closes them. They are part of the chat and do not need the Enhancements page's On-Screen Keys and Paste
//!   (chat exists only with Online on); a paste does (Ctrl+V with that setting on).
//! - **Mute** (Button3 or `.` on another player's row): the host mutes the player for the whole room (the server holds
//!   it, `ClientMsg::ChatMute`); a guest hides the player's lines for itself. The row shows "(muted)". Kick is #750's.
//! - **Safety.** Every line was cleaned by the connection (`ob_net_proto::remote_glyph`) and is cleaned again when it goes
//!   into the box (`screens::chat_safe`): no control character, no `^`, at most 120 characters, 24 for a name.
//! - **Keep chat log** (the launcher's Online page, off by default): with it on, each line shown (and each join and
//!   leave) is appended to this session's file (`ob_net::chat_log`). With it off nothing is written and no folder made.
//! - **Filter chat words** (the launcher's Online page, off by default, #761): the words of the player's own list
//!   (`chat-words.txt` beside the online key, `ob_net::chat_filter`) are drawn as `*` in every player's line. Read on
//!   this computer at the session's first line; nothing is sent.
//! - **Off.** Without chat (the server runs `--no-chat`, or the feature bit is missing) the room has no chat area: the
//!   package's "Chat Here" line is hidden and no key does anything for chat.

use ob_online::net::ChatIn;
use crate::*;
use ob_menus::frontend::screens::{ChatKind, ChatMode, RoomChat, RoomFocus};
use ob_menus::frontend::text_entry::Pressed;
use ob_net_proto::ChatRefusal;
use std::collections::BTreeSet;

/// What the game keeps of the chat for a session.
#[derive(Default)]
pub struct GameChat {
    pub chat: RoomChat,
    /// The players this game hides (a guest's mute), by player number.
    pub hidden: BTreeSet<u32>,
    /// The players the host muted, as the server last said.
    pub muted: Vec<u32>,
    log: Option<ob_net::chat_log::ChatLog>,
    /// The player's own word list (#761), read at the session's first line when "Filter chat words" is on.
    filter: Option<ob_net::chat_filter::WordFilter>,
    /// A room drawn with no session (the shots) shows chat as if the server offered it.
    pub shot: bool,
    /// When the last line of a player, or of one coming or going, came in (the shared world's strip fades out after a while, #761).
    pub(crate) last_line: Option<std::time::Instant>,
    /// The server refused chat as off (an older server's shared world): the strip stays away for the session.
    pub(crate) refused_off: bool,
    /// The shared world's "press G" hint was shown this session.
    pub(crate) hinted: bool,
    /// The player opened the shared world's typing line: the strip needs no hint any more.
    pub(crate) opened: bool,
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Game {
    /// Chat is on in this room: the server offers it and this game took it.
    pub fn lan_room_chat_on(&self) -> bool {
        if matches!(self.mode, Mode::Menu(Menu::ServerLobby(_))) {
            // The Server Lobby's own channel (#774): on while its connection has chat.
            return self.online_play.hub.as_ref().map_or(self.online_play.chat.shot, |h| h.chat_on());
        }
        self.online_play.net.as_ref().map_or(self.online_play.chat.shot, |n| n.chat_on())
    }

    /// A screen with the chat box: the Game Room and the Server Lobby (#774).
    pub(crate) fn chat_screen(&self) -> bool {
        matches!(self.mode, Mode::Menu(Menu::LanRoom(_) | Menu::ServerLobby(_)))
    }

    /// The chat box has the focus (typing).
    pub fn lan_room_chat_focused(&self) -> bool {
        self.chat_screen() && self.lan_room_chat_on() && self.online_play.chat.chat.focused
    }

    pub fn lan_room_chat_mode(&self) -> ChatMode {
        if self.lan_room_chat_on() { self.online_play.chat.chat.mode() } else { ChatMode::Off }
    }

    /// The session ended: nothing of its chat stays, its log is closed.
    pub fn lan_room_chat_reset(&mut self) {
        let shot = self.online_play.chat.shot;
        self.online_play.chat = GameChat { shot, ..GameChat::default() };
    }

    /// A player's words as this game shows them: with "Filter chat words" on, the list's words drawn as `*` (#761,
    /// `ob_net::chat_filter`; on this computer only, nothing is sent).
    pub(crate) fn chat_filtered(&mut self, text: &str) -> String {
        let Some(settings) = self.online_play.settings.as_ref().filter(|s| s.chat_filter) else { return text.to_string() };
        let path = ob_net::chat_filter::list_path(&settings.identity);
        self.online_play.chat.filter.get_or_insert_with(|| ob_net::chat_filter::WordFilter::load(&path)).apply(text)
    }

    /// One line into the box and, with the log on, into the file (the log keeps what the box shows).
    pub fn lan_room_chat_line(&mut self, kind: ChatKind, who: &str, text: &str) {
        let text = if matches!(kind, ChatKind::Say | ChatKind::Mine) { self.chat_filtered(text) } else { text.to_string() };
        let Some(line) = self.online_play.chat.chat.push(kind, who, &text).cloned() else { return };
        if !matches!(kind, ChatKind::Note) {
            self.online_play.chat.last_line = Some(std::time::Instant::now());
        }
        let Some(settings) = self.online_play.settings.as_ref().filter(|s| s.chat_log) else { return };
        if matches!(kind, ChatKind::Note) {
            return;
        }
        let dir = ob_net::chat_log::ChatLog::dir_for(&settings.identity);
        let now = unix_now();
        let log = self.online_play.chat.log.get_or_insert_with(|| ob_net::chat_log::ChatLog::new(dir, now));
        if !log.add(now, &line.who, &line.text) {
            self.online_play.note("The chat log could not be written");
        }
    }

    /// Once per simulation tick: the connection's chat events into the box.
    pub(crate) fn lan_room_chat_take(&mut self) {
        let Some(events) = self.online_play.net.as_mut().map(|n| n.take_chat()) else { return };
        let me = self.online_play.net.as_ref().and_then(|n| n.me);
        self.lan_room_chat_apply(events, me);
    }

    /// Chat events (the room's, or the Server Lobby's) into the box.
    pub fn lan_room_chat_apply(&mut self, events: Vec<ChatIn>, me: Option<u32>) {
        // A shared world without chat has no strip: its players' coming and going is a note there.
        let note = self.online_play.world.as_ref().is_some_and(|v| v.entered) && !self.lan_room_chat_on();
        for e in events {
            match e {
                ChatIn::Join(name) if note => self.online_play.note(format!("{name} joined")),
                ChatIn::Leave(name) if note => self.online_play.note(format!("{name} left")),
                ChatIn::Line { player, name, text } => {
                    if self.online_play.chat.hidden.contains(&player) && Some(player) != me {
                        continue;
                    }
                    let kind = if Some(player) == me { ChatKind::Mine } else { ChatKind::Say };
                    self.lan_room_chat_line(kind, &name, &text);
                }
                ChatIn::Join(name) => self.lan_room_chat_line(ChatKind::Join, "", &format!("{name} joined")),
                ChatIn::Leave(name) => self.lan_room_chat_line(ChatKind::Leave, "", &format!("{name} left")),
                ChatIn::Refused(why) => {
                    if why == ChatRefusal::Off {
                        self.online_play.chat.refused_off = true;
                    }
                    let Some(text) = chat_refusal_words(why) else { continue };
                    self.lan_room_chat_line(ChatKind::Note, "", text);
                }
                ChatIn::Muted(players) => self.online_play.chat.muted = players,
                ChatIn::Note(text) => self.lan_room_chat_line(ChatKind::Note, "", &text),
            }
        }
    }

    /// The player on the room's row `row` (not this game's own player): its number and name.
    fn lan_room_row_player(&self, row: usize) -> Option<(u32, String)> {
        let n = self.online_play.net.as_ref();
        let room = n.and_then(|n| n.room.as_ref()).or_else(|| self.online_play.room_shot.as_ref().map(|(r, _)| r))?;
        let me = n.and_then(|n| n.me).or_else(|| self.online_play.room_shot.as_ref().map(|(_, m)| *m));
        room.players
            .iter()
            .find(|p| usize::from(p.slot) == row && Some(p.id) != me)
            .map(|p| (p.id, p.profile.name.clone()))
    }

    /// Whether a player's chat is muted here (by the host for the room, or hidden by this game).
    pub fn lan_room_chat_muted(&self, id: u32) -> bool {
        self.online_play.chat.muted.contains(&id) || self.online_play.chat.hidden.contains(&id)
    }

    /// Mute / Unmute on a player's row: the host asks the server (the whole room), a guest hides the lines for itself.
    fn lan_room_chat_mute(&mut self, row: usize) {
        let Some((id, _)) = self.lan_room_row_player(row) else { return };
        let on = !self.lan_room_chat_muted(id);
        self.lan_room_chat_mute_player(id, on);
    }

    /// Mute (`on`) or unmute a player: the host asks the server (the whole room), a guest hides the lines for itself.
    /// The chat's Mute key and the Game Room's player options (Mute Chat / Unmute Chat, #750) both come here.
    pub(crate) fn lan_room_chat_mute_player(&mut self, id: u32, on: bool) {
        let name = self.online_play.net.as_ref().map(|n| n.name_of(id)).unwrap_or_default();
        let host = self.online_play.net.as_ref().is_some_and(|n| n.is_host());
        if host && self.online_play.net.as_ref().is_some_and(|n| n.chat_mute(id, on)) {
            // The server's list comes back; the box does not wait for it.
            let list = &mut self.online_play.chat.muted;
            list.retain(|p| *p != id);
            if on {
                list.push(id);
            }
        } else if on {
            self.online_play.chat.hidden.insert(id);
        } else {
            self.online_play.chat.hidden.remove(&id);
            self.online_play.chat.muted.retain(|p| *p != id);
        }
        let text = if on { format!("{name} is muted") } else { format!("{name} is not muted") };
        self.lan_room_chat_line(ChatKind::Note, "", &text);
    }

    /// Sends the typed line.
    fn lan_room_chat_send(&mut self) {
        let Some(text) = self.online_play.chat.chat.take_input() else { return };
        if matches!(self.mode, Mode::Menu(Menu::ServerLobby(_))) {
            if let Some(h) = self.online_play.hub.as_ref() {
                h.chat_send(&text);
            }
        } else if let Some(n) = self.online_play.net.as_ref() {
            n.chat_send(&text);
        } else if self.online_play.chat.shot {
            // A shot's room has no connection: the line comes back as the server would send it.
            self.lan_room_chat_line(ChatKind::Mine, "You", &text);
        }
    }

    /// A key while the room is up and chat is on. True: the chat took it.
    pub fn lan_room_chat_key(&mut self, key: Key) -> bool {
        if !self.lan_room_chat_on() {
            return false;
        }
        let c = &mut self.online_play.chat.chat;
        if c.focused {
            if c.keys_open() {
                match key {
                    Key::Up => c.field.keys.as_mut().expect("up").step(0),
                    Key::Down => c.field.keys.as_mut().expect("up").step(1),
                    Key::Left => c.field.keys.as_mut().expect("up").step(2),
                    Key::Right => c.field.keys.as_mut().expect("up").step(3),
                    Key::Accept => {
                        if c.press_key() == Some(Pressed::Done) {
                            c.field.keys = None;
                            c.focused = false;
                            self.lan_room_chat_send();
                        }
                    }
                    // The keys close, the text stays and the focus goes back to the room.
                    Key::Back => {
                        c.field.keys = None;
                        c.focused = false;
                    }
                    _ => {}
                }
                return true;
            }
            match key {
                Key::Accept if c.field.text.trim().is_empty() => c.focused = false,
                Key::Accept => self.lan_room_chat_send(),
                Key::Back => c.focused = false,
                Key::Up | Key::LTrigger => c.scroll_by(true, 1),
                Key::Down | Key::RTrigger => c.scroll_by(false, 1),
                Key::Button1 => c.toggle_keys(),
                _ => {}
            }
            return true;
        }
        match key {
            // The pad's way in: the on-screen keys at once.
            Key::Button1 => {
                c.focused = true;
                if !c.keys_open() {
                    c.toggle_keys();
                }
                true
            }
            // The Server Lobby's triggers page its list; its chat scrolls with Page Up / Page Down and the wheel.
            Key::LTrigger | Key::RTrigger if matches!(self.mode, Mode::Menu(Menu::ServerLobby(_))) => false,
            Key::LTrigger => {
                c.scroll_by(true, 1);
                true
            }
            Key::RTrigger => {
                c.scroll_by(false, 1);
                true
            }
            // Hide / show the chat of the player on the Server Lobby's selected row (its own mute: no host there).
            Key::Button3 if matches!(self.mode, Mode::Menu(Menu::ServerLobby(_))) => {
                self.hub_chat_toggle_hidden();
                true
            }
            Key::Button3 => {
                let focus = match &self.mode {
                    Mode::Menu(Menu::LanRoom(r)) => r.focus,
                    _ => return false,
                };
                if let RoomFocus::Row(row) = focus {
                    self.lan_room_chat_mute(row);
                }
                true
            }
            _ => false,
        }
    }

    /// Tab on the room: the box takes the focus; with it, the on-screen keys show or hide.
    pub(crate) fn lan_room_chat_tab(&mut self) -> bool {
        if !self.chat_screen() || !self.lan_room_chat_on() {
            return false;
        }
        let c = &mut self.online_play.chat.chat;
        if c.focused {
            c.toggle_keys();
        } else {
            c.focused = true;
        }
        true
    }

    /// Typed text (the keyboard) while the box has the focus; Backspace erases. True: the box took the key (a letter's
    /// own key event must not act on the room).
    pub(crate) fn lan_room_chat_type(&mut self, backspace: bool, text: Option<&str>) -> bool {
        if !self.lan_room_chat_focused() {
            return false;
        }
        let c = &mut self.online_play.chat.chat;
        if backspace {
            c.field.type_char('\u{8}');
            return true;
        }
        let mut any = false;
        for ch in text.unwrap_or("").chars().filter(|&ch| ob_menus::frontend::screens::chat_glyph(ch)) {
            c.field.type_char(ch);
            any = true;
        }
        any
    }

    /// The pad's top button erases while the on-screen keys are up.
    pub fn lan_room_chat_erase(&mut self) {
        self.online_play.chat.chat.field.type_char('\u{8}');
    }

    /// Ctrl+V (the Enhancements page's On-Screen Keys and Paste on).
    pub(crate) fn lan_room_chat_paste(&mut self, clipboard: &str) {
        if self.lan_room_chat_on() {
            let c = &mut self.online_play.chat.chat;
            c.focused = true;
            c.field.paste(clipboard);
        }
    }

    /// The wheel over the room's chat area, or Page Up / Page Down.
    pub(crate) fn lan_room_chat_scroll(&mut self, older: bool, rows: usize) {
        if self.lan_room_chat_on() {
            self.online_play.chat.chat.scroll_by(older, rows);
        }
    }

    /// The room's chat as quads (the room's own pass draws the package).
    pub fn lan_room_chat_quads(&self, now: f32) -> Vec<Quad> {
        if !self.lan_room_chat_on() {
            return Vec::new();
        }
        let (area, rows) = self.chat_area();
        let prompt = matches!(self.mode, Mode::Menu(Menu::ServerLobby(_))).then(|| ob_menus::frontend::online_text::get("hub.chat_here"));
        self.online_play.chat.chat.quads_in(&self.game_data.assets, now, area, rows, prompt)
    }

    /// The box's place on the screen that is up and how many history rows it shows: the Game Room's own, or the Server
    /// Lobby's strip (#774).
    pub fn chat_area(&self) -> ([f32; 4], usize) {
        if matches!(self.mode, Mode::Menu(Menu::ServerLobby(_))) {
            (ob_menus::frontend::screens::HUB_CHAT_AREA, ob_menus::frontend::screens::HUB_CHAT_ROWS)
        } else {
            use ob_menus::frontend::screens::{CHAT_AREA as A, CHAT_ROWS, CHAT_STEP};
            // The join code's line stands where the chat's first row is.
            match self.lan_room_view().join_code {
                Some(_) => ([A[0], A[1] + CHAT_STEP, A[2], A[3]], CHAT_ROWS - 1),
                None => (A, CHAT_ROWS),
            }
        }
    }
}

/// What a refused line says (`None`: nothing, chat is off).
pub(crate) fn chat_refusal_words(why: ChatRefusal) -> Option<&'static str> {
    Some(match why {
        ChatRefusal::TooFast => "Slow down: wait a moment before the next line",
        ChatRefusal::Muted => "The host muted you: nobody sees your lines",
        ChatRefusal::Banned => "This server does not let you chat",
        ChatRefusal::NoKey => "Chat is not ready yet; try again in a moment",
        ChatRefusal::Off => return None,
    })
}

/// What the mouse did to the chat box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatMouse {
    /// Not the chat's: the room takes the mouse.
    Free,
    /// The chat took it.
    Taken,
    /// An on-screen key was clicked (it is the focus now): press it as Select does.
    Press,
}

impl Game {
    /// The mouse on the room with chat on: the wheel over the area scrolls, a click on it gives it the focus (a second
    /// one shows the on-screen keys), a move over a key of the on-screen keys focuses it and a click types it, a click
    /// away from them closes them.
    pub fn lan_room_chat_mouse(&mut self, p: Vec2, pressed: bool, wheel: f32) -> ChatMouse {
        if !self.lan_room_chat_on() {
            return ChatMouse::Free;
        }
        let area = self.chat_area().0;
        let c = &mut self.online_play.chat.chat;
        if wheel != 0.0 && RoomChat::over_in(area, p) {
            c.scroll_by(wheel > 0.0, 1);
            return ChatMouse::Taken;
        }
        if let Some(keys) = c.field.keys.as_mut() {
            return match keys.key_at(p) {
                Some((row, col)) => {
                    keys.row = row;
                    keys.col = col;
                    if pressed { ChatMouse::Press } else { ChatMouse::Taken }
                }
                None if pressed && !keys.over(p) => {
                    c.field.keys = None;
                    c.focused = RoomChat::over_in(area, p);
                    ChatMouse::Taken
                }
                None => ChatMouse::Taken,
            };
        }
        if pressed && RoomChat::over_in(area, p) {
            if c.focused {
                c.toggle_keys();
            }
            c.focused = true;
            return ChatMouse::Taken;
        }
        if pressed && c.focused {
            c.focused = false;
        }
        ChatMouse::Free
    }
}
