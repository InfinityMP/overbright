//! The Game Room (#749): PC_OL_GameRoom (`screens::GameRoom`) for a lobby game this game hosts or joined, with online
//! play on.
//!
//! Create Game's host and a join from the lobby (from the list or by Join code) open the room as soon as the session
//! starts; the rows fill when the room's state comes in. Everything shown comes from the room state the server keeps
//! (`Net::room`): the players on their slots' rows with their names, cars (named by the receiver's own car list; a car
//! number this game lacks shows no name) and Ready marks, the host marked, and the game the host set up (mode, track,
//! direction, laps). The host's Start Race calls the lobby's one start entry (`Game::online_lobby_start`, #751); a
//! guest's Ready / Cancel Ready sends its own mark (`Game::online_lobby_ready`).
//!
//! The car: Accept on the player's own row opens Quick Race's car select (UI_QRCarSelect) with the stock cars only
//! (the filter "Stock Cars", its triggers and Customize off); a pick or Back returns to the room, and a pick is told to
//! the room (`ClientMsg::SetProfile`), so every player's row shows it. A lobby race runs that car as a stock car: no My
//! Cars record, no career car, nothing of a profile is written by a lobby race.
//!
//! Leaving (Back, with the original's questions, 0x4E5557): the session ends and the lobby opens again. A session that
//! ends by itself (the host gone, the connection lost) also returns to the lobby, with the reason over it.
//!
//! The chat under the player list is `menus::room_chat` (#757); with chat off the package's "Chat Here" line is hidden.
//!
//! Host controls and Mute (#750): Accept on a player's row opens the player options (the original's Host
//! Options / Client Options panel, `screens::RoomOptions`). The host's Kick Player takes that player out of the room for
//! the room's life (`ClientMsg::Kick`); the kicked game ends its session and shows the original's "The host has
//! removed you from the game." (0x7D162708, OK) over the lobby, as 0x4D2984 does. Mute Chat / Unmute Chat is the chat's
//! one mute (`Game::lan_room_chat_mute`, #757): the host's mutes the player for the whole room through the server, a
//! guest's hides that player's lines on its own game only. On the host's own row: Select
//! Car, and Online Race Mode Options, which runs Create Game's screens again from the name box with the game as it
//! is, and stages the edited game (`ClientMsg::StageSetup`: a changed race takes every ready mark back) when Continue
//! on the options passes the same checks; Back on the name box returns to the room unchanged. Not while the Start's
//! countdown runs (the host would be in a menu when the race loads, and sit it out). The Start's countdown is the
//! lobby's (`Game::online_lobby_tick`): released on the simulation's 1/60 s ticks.

use crate::*;
use ob_menus::frontend::screens::{GameRoom, RoomAction, RoomSlot, RoomView};
use ob_net_proto::LobbyState;

/// "Leaving this room now will end this game session. Are you sure you want to leave?" (the host, 0x4E5583) and "Are
/// you sure you want to exit this game session?" (a guest, 0x4E55B5).
const LEAVE_HOST: u32 = 0xC304_FA53;
const LEAVE_GUEST: u32 = 0xA632_EEAD;
/// The car select's "Stock Cars" filter.
const STOCK: u32 = 1;
/// "The host has removed you from the game." (0x4D2984).
const KICKED: u32 = 0x7D16_2708;

impl Game {
    /// The room opens over the lobby it was entered from (a session has just started): the lobby's screens count as
    /// free roam for the room from now on (#751), and the car is set to a stock car.
    pub fn lan_room_open(&mut self, lobby: Box<screens::LanLobby>, now: f32) {
        self.online_play.kicked = false;
        self.lan_room_stock_car();
        self.online_lobby_enter();
        self.mode = Mode::Menu(Menu::LanRoom(Box::new(GameRoom::new(lobby, now))));
    }

    /// The lobby's car: the one picked before when it is a stock car, else the first stock car; no parts (a stock car
    /// races as the dealer has it). The room is told.
    fn lan_room_stock_car(&mut self) {
        let stock = self.qr_cars(STOCK);
        let keep = self.quick.car.as_ref().filter(|c| stock.iter().any(|s| &&s.name == c)).cloned();
        let car = keep.or_else(|| stock.first().map(|c| c.name.clone()));
        self.quick.parts = None;
        if let Some(car) = car {
            self.lan_room_set_car(car);
        }
    }

    fn lan_room_set_car(&mut self, car: String) {
        let index = self.game_data.car_types.iter().position(|t| t.name == car);
        self.quick.car = Some(car);
        // A stock car: no parts from an earlier Quick Race customization.
        self.quick.parts = None;
        if let (Some(i), Some(n)) = (index, self.online_play.net.as_mut()) {
            n.set_car(i as u16);
        }
    }

    /// A car number from the room as this game names it (empty when this game has no such car).
    fn lan_room_car_name(&self, car: u16) -> String {
        self.game_data
            .car_types
            .get(usize::from(car))
            .map(|t| self.game_data.assets.strings.label(&format!("CAR_NAME_{}", t.name)))
            .unwrap_or_default()
    }

    /// What the room shows now, from the room's state (a shot's fixed room when no session is up).
    pub fn lan_room_view(&self) -> RoomView {
        match self.online_play.net.as_ref() {
            Some(n) => {
                let mut view = match n.room.as_ref() {
                    Some(room) => self.lan_room_view_of(room, n.me),
                    None => RoomView { host: n.is_host(), ..RoomView::default() },
                };
                // The code the server made for a game this player created on it (#764): shown to be read out.
                // A game hosted here: the room code its guests need, open or not.
                view.join_code = n.code.clone().filter(|_| n.on_server).or_else(|| n.room_code());
                view.report = n.reports_on();
                view
            }
            None => match self.online_play.room_shot.as_ref() {
                Some((room, me)) => {
                    let mut view = self.lan_room_view_of(room, Some(*me));
                    view.join_code = self.online_play.room_shot_code.clone();
                    // A shot's room shows Report as a server that takes reports would, when the shot asks (#761).
                    view.report = self.online_play.report_shot;
                    view
                }
                None => RoomView::default(),
            },
        }
    }

    /// The room's view of a room state, for the player `me`.
    pub fn lan_room_view_of(&self, room: &ob_net_proto::RoomState, me: Option<u32>) -> RoomView {
        let assets = &self.game_data.assets;
        let host = me == Some(room.host);
        let mut view = RoomView { host, ..RoomView::default() };
        let rows = room.players.iter().map(|p| usize::from(p.slot) + 1).max().unwrap_or(0);
        view.slots = vec![None; rows];
        for p in &room.players {
            let ready = matches!(p.state, LobbyState::Ready);
            if Some(p.id) == me {
                view.ready = ready;
            }
            let muted = self.lan_room_chat_muted(p.id);
            view.slots[usize::from(p.slot)] = Some(RoomSlot {
                id: p.id,
                muted,
                name: p.profile.name.clone(),
                car: self.lan_room_car_name(p.profile.car),
                ready,
                host: p.id == room.host,
                me: Some(p.id) == me,
            });
        }
        // The server's Start rule: every other player ready, and somebody else there.
        let others: Vec<_> = room.players.iter().filter(|p| p.id != room.host).collect();
        view.can_start = host && !others.is_empty() && others.iter().all(|p| p.state == LobbyState::Ready);
        if let Some(lobby) = room.lobby.as_ref() {
            let s = &lobby.setup;
            view.max_players = s.max_players;
            let mode = crate::menus::lan_lobby::lobby_mode(s.race.mode);
            view.mode = assets.strings.get(mode.label()).unwrap_or("").to_string();
            view.track = u16::try_from(s.race.track)
                .ok()
                .filter(|t| self.game_data.career.tracks.contains_key(t))
                .map(|t| ob_menus::frontend::quick_race::track_name(assets, &self.game_data.career, t, false))
                .unwrap_or_default();
            let reverse = s.race.options & ob_net_proto::race_options::REVERSE != 0;
            view.direction = RoomView::direction_word(assets, reverse);
            view.laps = RoomView::laps_word(assets, s.race.mode.lapped().then_some(s.race.laps));
        } else {
            view.max_players = ob_net_proto::limits::MAX_ROOM_PLAYERS as u8;
        }
        view.chat = self.lan_room_chat_mode();
        // A player the chat hides or the host muted is marked on its row.
        for p in &room.players {
            if self.lan_room_chat_muted(p.id) && Some(p.id) != me {
                if let Some(Some(slot)) = view.slots.get_mut(usize::from(p.slot)) {
                    slot.name = format!("{} (muted)", slot.name);
                }
            }
        }
        view.countdown = self.online_lobby_countdown().filter(|c| !c.released).map(|c| c.seconds());
        view
    }

    pub fn lan_room_key(&mut self, key: Key, now: f32) -> Result<()> {
        // The chat box (#757) first: it has the focus while typing, and takes Mute, the triggers and its own button.
        if self.lan_room_chat_key(key) {
            return Ok(());
        }
        let view = self.lan_room_view();
        let Mode::Menu(Menu::LanRoom(r)) = &mut self.mode else { return Ok(()) };
        let Some(action) = r.key(&view, key, now) else { return Ok(()) };
        match action {
            RoomAction::Start => self.online_lobby_start(),
            RoomAction::Ready(ready) => self.online_lobby_ready(ready),
            RoomAction::Car => self.lan_room_car_select(),
            // 0x4E5557: a guest marked ready cannot leave (Cancel Ready first).
            RoomAction::Back if !view.host && view.ready => {}
            RoomAction::Back if self.infinity_holds_room() => self.infinity_room_back(),
            RoomAction::Back => self.lan_room_leave_question(view.host, now),
            RoomAction::Settings if view.host && view.countdown.is_none() => self.lan_room_settings(now),
            RoomAction::Settings => {}
            RoomAction::Kick(player) => {
                if let Some(n) = self.online_play.net.as_ref() {
                    n.kick(player);
                }
            }
            RoomAction::Mute(player, muted) => self.lan_room_chat_mute_player(player, muted),
            // Report Player (#761): the question over the room, which both answers return to.
            RoomAction::Report(player) if self.report_on_session() => {
                let Mode::Menu(Menu::LanRoom(r)) = &self.mode else { return Ok(()) };
                let back = Mode::Menu(Menu::LanRoom(r.clone()));
                let name = self.online_play.net.as_ref().map(|n| n.name_of(player)).unwrap_or_default();
                self.online_report_ask(player, &name, crate::online_report::ReportVia::Session, back);
            }
            RoomAction::Report(_) => {}
        }
        Ok(())
    }

    /// The leave question over the room: OK leaves, Cancel (focused) stays.
    fn lan_room_leave_question(&mut self, host: bool, now: f32) {
        let Mode::Menu(Menu::LanRoom(r)) = &self.mode else { return };
        let stay = (**r).clone();
        let mut leave = stay.clone();
        leave.leaving = true;
        let text = if host {
            self.label(LEAVE_HOST, "This ends the game session for everybody. Leave the room?")
        } else {
            self.label(LEAVE_GUEST, "Are you sure you want to exit this game session?")
        };
        let (ok, cancel) = (self.label(0x0639, "OK"), self.label(0x5413_89E5, "Cancel"));
        let mut d = Dialog::new(screens::dialog_package(&self.game_data.assets, &text), &text, &[&ok, &cancel], now);
        d.selected = 1;
        let outcomes = vec![Mode::Menu(Menu::LanRoom(Box::new(leave))), Mode::Menu(Menu::LanRoom(Box::new(stay)))];
        self.mode = crate::menus::dialogs::dialog_over(Mode::Menu(Menu::Dialog(d, outcomes)), true, None);
    }

    /// Once per front-end tick on the room: a confirmed leave ends the session; a session that ended by itself
    /// returns to the lobby with its reason.
    pub fn lan_room_tick(&mut self) {
        // An Infinity lobby's end is seen and said by infinity::flow.
        if self.infinity_holds_room() {
            return;
        }
        let Mode::Menu(Menu::LanRoom(r)) = &self.mode else { return };
        let (leaving, lobby) = (r.leaving, r.lobby.clone());
        // A connection that ended (the kick's Removed, a server that stopped) ends the session as no connection does.
        let closed = self.online_play.net.as_ref().is_some_and(|n| matches!(n.link, ob_online::net::Link::Closed(_)));
        let gone = closed || self.online_play.net.is_none();
        if !leaving && !gone {
            return;
        }
        // A refusal on the way in stays a note on the list (a wrong code, a full room); a version mismatch and a
        // connection that was up and ended get a dialog of their own (#754).
        let why = self.online_play.net.as_ref().and_then(|n| match &n.link {
            ob_online::net::Link::Closed(w) => Some((w.clone(), n.me.is_some())).filter(|_| !self.online_play.kicked),
            _ => None,
        });
        let failure = why.and_then(|(w, was_in)| {
            if let Some(words) = ob_net_proto::version_words_in(&w) {
                Some(crate::menus::lan_failure::LanFailure::Version(words.to_string()))
            } else {
                was_in.then_some(crate::menus::lan_failure::LanFailure::Lost)
            }
        });
        if leaving || closed {
            self.online_session_leave();
        }
        self.online_lobby_exit();
        let kicked = std::mem::take(&mut self.online_play.kicked);
        let notice = if gone && !kicked && failure.is_none() { self.online_play.notice().map(str::to_string) } else { None };
        let now = self.now();
        let mut lobby = lobby;
        lobby.opened = now;
        if lobby.hub.is_some() {
            // From the Server Lobby (#773): back to it, connecting afresh, the reason on its list.
            self.mode = self.lobby_screen(lobby, now);
            if let (Some(n), Mode::Menu(Menu::ServerLobby(l))) = (notice, &mut self.mode) {
                l.notice = Some(n);
            }
        } else {
            self.mode = Mode::Menu(Menu::LanLobby(lobby));
            self.lan_lobby_refresh();
            // After the refresh, which clears the lobby's notice: the reason stays on the list.
            if let (Some(n), Mode::Menu(Menu::LanLobby(l))) = (notice, &mut self.mode) {
                l.notice = Some(n);
            }
        }
        if kicked {
            let back = std::mem::replace(&mut self.mode, Mode::Explore);
            self.mode = self.lan_room_kicked_dialog(back);
        } else if let Some(f) = failure {
            let back = std::mem::replace(&mut self.mode, Mode::Explore);
            self.mode = self.lan_failure_dialog(&f, back);
        }
    }

    /// 0x4D2984: the kicked game's one-button dialog (OK) with the original's words, over `back` (the lobby).
    /// The lobby stays drawn under it (**inferred**: the original shows it over the room, then leaves for the lobby).
    pub fn lan_room_kicked_dialog(&self, back: Mode) -> Mode {
        let text = self.label(KICKED, ob_online::net::KICKED_WORDS);
        let mut mode = self.lan_create_refused(&text, back);
        if let Mode::Menu(Menu::Dialog(d, outcomes)) = &mut mode
            && matches!(outcomes.first(), Some(Mode::Menu(Menu::LanLobby(_) | Menu::ServerLobby(_))))
        {
            d.under = Some(0);
        }
        mode
    }

    /// The host's Online Race Mode Options (#750): Create Game's screens again, from the name box, with the game's
    /// name, access and size as the room has them; the track, mode, direction and laps start where the host's own
    /// Create Game left them (the Quick Race records it set). The room waits under them.
    fn lan_room_settings(&mut self, now: f32) {
        let Mode::Menu(Menu::LanRoom(r)) = &self.mode else { return };
        let room = r.clone();
        let Some(setup) = self.online_play.net.as_ref().and_then(|n| n.lobby()).map(|l| l.setup.clone()) else { return };
        let rows = ob_menus::frontend::screens::qr_options::LobbyRows {
            by_code: setup.access == ob_net_proto::Access::Code,
            max_players: setup.max_players,
            ..Default::default()
        };
        let lobby = room.lobby.clone();
        self.online_play.create =
            Some(crate::menus::lan_create::CreateGame { name: setup.name, rows, lobby: lobby.clone(), room: Some(room) });
        self.lan_create_name(lobby, now);
    }

    /// Once per front-end tick while the host edits the game: a session that ended under Create Game's screens goes to
    /// the lobby as the room would.
    pub(crate) fn lan_room_edit_tick(&mut self) {
        if self.online_play.net.is_some() || !self.lan_room_editing() {
            return;
        }
        let Some(c) = self.online_play.create.take() else { return };
        self.online_play.picking = false;
        let Some(mut room) = c.room else { return };
        room.opened = self.now();
        self.mode = Mode::Menu(Menu::LanRoom(room));
        self.lan_room_tick();
    }

    /// Whether Create Game's screens are up for the room's own game (the host's Online Race Mode Options).
    pub(crate) fn lan_room_editing(&self) -> bool {
        self.online_play.create.as_ref().is_some_and(|c| c.room.is_some())
    }

    /// Accept on the own row: Quick Race's car select with the stock cars, its pick or Back returning to the room.
    fn lan_room_car_select(&mut self) {
        let Mode::Menu(Menu::LanRoom(r)) = &self.mode else { return };
        self.online_play.room_car = Some(r.clone());
        let mut lot = match self.quick_car_select_filtered(None, STOCK) {
            Mode::Menu(Menu::CarLot(lot)) => lot,
            other => {
                self.mode = other;
                return;
            }
        };
        lot.title = self.label(0xC0BE_DF15, "Select Car");
        self.mode = Mode::Menu(Menu::CarLot(lot));
    }

    /// The car select opened from the room: Back or a pick returns there (`None`: not the room's select). The
    /// triggers and Customize do nothing (stock cars only).
    pub(crate) fn lan_room_car_key(&mut self, key: Key, now: f32) -> Option<Result<()>> {
        self.online_play.room_car.as_ref()?;
        let Mode::Menu(Menu::CarLot(lot)) = &mut self.mode else { return None };
        let picked = match key {
            Key::Back => None,
            Key::LTrigger | Key::RTrigger | Key::Button1 => return Some(Ok(())),
            _ => match lot.key(key, now) {
                Some(i) => Some(lot.cars[i].name.clone()),
                None => return Some(Ok(())),
            },
        };
        let mut room = self.online_play.room_car.take().expect("checked");
        if let Some(car) = picked {
            self.lan_room_set_car(car);
        }
        room.opened = now;
        room.focus_since = now;
        self.mode = Mode::Menu(Menu::LanRoom(room));
        Some(Ok(()))
    }
}
