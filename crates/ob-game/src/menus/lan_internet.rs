//! Internet games in the LAN tab (#764): what the screens do once the player picks the lobby server's games.
//!
//! Create Game with "Play On: Server" (`lan_create_finish`), Join Game on a server game of the list, and a ten-character
//! join code typed in the code box all end in [`Game::lan_server_go`]: the first-use notice when due, then the one
//! session path (`online_session_start_server`, #745), then the status dialog "Connecting ..." over the lobby until the
//! room's state is in. The Game Room that follows is #749's, the same as for a game on this network. A server that
//! cannot be reached, or refuses, ends in a one-button dialog over the lobby with the words; nothing is made or joined
//! anywhere else instead. See `online_internet` for the connection (the one route to the server).

use crate::menus::lan_online::{LanOnline, LanPage};
use ob_online::internet::{ServerAsk, start_failed_words};
use crate::*;
use ob_menus::frontend::online_text as tx;
use ob_net_proto::game_code::{CODE_CHARS, GameCode};

impl Game {
    /// Starts a server game from the lobby: the first-use notice when it is due, else the session and the status dialog.
    pub(crate) fn lan_server_go(&mut self, lobby: Box<screens::LanLobby>, ask: ServerAsk, now: f32) {
        // A Quick match's words for the status dialog (#776), used by the one start that follows.
        let note = self.online_play.quick_note.take();
        if self.lan_notice_due() {
            let mut o = LanOnline::new(now, LanPage::Notice);
            o.lobby = Some(lobby);
            o.pending_server = Some(ask);
            o.notice = note;
            self.mode = Mode::Menu(Menu::LanOnline(Box::new(o)));
            return;
        }
        // One session at a time (#745): a held one is shown instead.
        if self.online_session_view().is_some() || self.online_play.net.is_some() {
            let mut o = LanOnline::new(now, LanPage::InGame);
            o.lobby = Some(lobby);
            self.mode = Mode::Menu(Menu::LanOnline(Box::new(o)));
            return;
        }
        let create = ask.hosts();
        // From the Server Lobby (#773) the game is made or joined on the lobby's own connection.
        if lobby.hub.is_some()
            && let Some(c) = self.online_play.hub.take().and_then(|mut h| h.take_client())
        {
            ob_online::net::offer_hub_client(c);
        }
        // The players the Server Lobby's Invite picked are asked in once the lobby made on this connection is open.
        if create && lobby.hub.is_some() {
            ob_online::net::offer_hub_invites(std::mem::take(&mut self.online_play.pending_invite));
        }
        // What the box said in the Server Lobby does not follow the player into the game's room.
        if lobby.hub.is_some() {
            self.lan_room_chat_reset();
        }
        let started = self.online_session_start_server(ask);
        ob_online::net::drop_hub_offer();
        ob_online::net::offer_hub_invites(Vec::new());
        // A game made on the server stages its setup with the request itself (`CreateGame`): nothing waits for the room.
        match started {
            Ok(()) => {
                let mut o = LanOnline::new(now, LanPage::Server);
                o.lobby = Some(lobby);
                o.server_create = create;
                o.quick = note.is_some();
                o.notice = note;
                self.mode = Mode::Menu(Menu::LanOnline(Box::new(o)));
            }
            Err(e) => {
                let words = if note.is_some() { tx::fill("hub.quick_failed", &[("why", &e.to_string())]) } else { e.to_string() };
                self.lan_server_failed(lobby, &words)
            }
        }
    }

    /// The one-button dialog over the lobby with the reason a server game did not start.
    fn lan_server_failed(&mut self, lobby: Box<screens::LanLobby>, why: &str) {
        let now = self.now();
        let back = self.lobby_screen(lobby, now);
        self.mode = self.lan_create_refused(why, back);
    }

    /// Once per front-end tick while the status dialog is up: the room's state opens the Game Room; a connection that
    /// ended says why over the lobby.
    pub(crate) fn lan_server_tick(&mut self) {
        let Mode::Menu(Menu::LanOnline(o)) = &self.mode else { return };
        let (lobby, create, quick) = (o.lobby.clone(), o.server_create, o.quick);
        let Some(lobby) = lobby else { return };
        let Some(net) = self.online_play.net.as_ref() else {
            let now = self.now();
            self.mode = self.lobby_screen(lobby, now);
            return;
        };
        if let ob_online::net::Link::Closed(why) = &net.link {
            let mut words = start_failed_words(create, net.refused, why);
            // A friend's lobby that could not be joined says whose it was (#774).
            if let Some(friend) = self.online_play.friend.take()
                && net.refused
            {
                let key = match net.refuse_kind {
                    Some(ob_online::net::RefuseKind::Gone) => Some("friend.gone"),
                    Some(ob_online::net::RefuseKind::Full) => Some("friend.full"),
                    Some(ob_online::net::RefuseKind::Locked) => Some("friend.locked"),
                    None => None,
                };
                if let Some(key) = key {
                    words = ob_menus::frontend::online_text::fill(key, &[("name", &friend)]);
                }
            }
            if quick {
                words = tx::fill("hub.quick_failed", &[("why", &words)]);
            }
            self.online_session_leave();
            self.lan_server_failed(lobby, &words);
            return;
        }
        if net.me.is_some() && net.room.is_some() {
            self.online_play.friend = None;
            let now = self.now();
            self.lan_room_open(lobby, now);
        }
    }

    /// Cancel on the status dialog: the session is given up, the lobby is back.
    pub(crate) fn lan_server_cancel(&mut self, now: f32) {
        self.online_session_leave();
        self.mode = self.lan_back(now);
    }

    /// Accept on the code box with a game's join code in it (ten characters, with or without the dash): joined on the
    /// lobby server. True when the text was one (taken, or told why not); false: some other code, the box goes on.
    pub(crate) fn lan_game_code_typed(&mut self, now: f32) -> bool {
        let Mode::Menu(Menu::LanOnline(o)) = &self.mode else { return false };
        let typed = o.field.text.clone();
        let chars = typed.chars().filter(|c| *c != '-' && !c.is_whitespace()).count();
        if chars != CODE_CHARS {
            return false;
        }
        let lobby = o.lobby.clone();
        let words = match GameCode::parse(&typed) {
            Ok(code) if self.lan_server_offered() => {
                if let Some(lobby) = lobby {
                    self.lan_server_go(lobby, ServerAsk::Code(code), now);
                    return true;
                }
                None
            }
            Ok(_) => Some(tx::get("internet.no_server").to_string()),
            Err(e) => Some(format!("{e}.")),
        };
        if let (Some(w), Mode::Menu(Menu::LanOnline(o))) = (words, &mut self.mode) {
            o.notice = Some(w);
            o.in_box = true;
        }
        true
    }
}
