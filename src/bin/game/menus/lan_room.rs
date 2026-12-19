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

use crate::*;
use ob_menus::frontend::screens::{GameRoom, RoomAction, RoomSlot, RoomView};
use ob_net_proto::LobbyState;

/// "Leaving this room now will end this game session. Are you sure you want to leave?" (the host, 0x4E5583) and "Are
/// you sure you want to exit this game session?" (a guest, 0x4E55B5).
const LEAVE_HOST: u32 = 0xC304_FA53;
const LEAVE_GUEST: u32 = 0xA632_EEAD;
/// The car select's "Stock Cars" filter.
const STOCK: u32 = 1;

impl Game {
    /// The room opens over the lobby it was entered from (a session has just started): the lobby's screens count as
    /// free roam for the room from now on (#751), and the car is set to a stock car.
    pub(crate) fn lan_room_open(&mut self, lobby: Box<screens::LanLobby>, now: f32) {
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
    pub(crate) fn lan_room_view(&self) -> RoomView {
        match self.online_play.net.as_ref() {
            Some(n) => match n.room.as_ref() {
                Some(room) => self.lan_room_view_of(room, n.me),
                None => RoomView { host: n.is_host(), ..RoomView::default() },
            },
            None => match self.online_play.room_shot.as_ref() {
                Some((room, me)) => self.lan_room_view_of(room, Some(*me)),
                None => RoomView::default(),
            },
        }
    }

    /// The room's view of a room state, for the player `me`.
    pub(crate) fn lan_room_view_of(&self, room: &ob_net_proto::RoomState, me: Option<u32>) -> RoomView {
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
            view.slots[usize::from(p.slot)] = Some(RoomSlot {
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

    pub(crate) fn lan_room_key(&mut self, key: Key, now: f32) -> Result<()> {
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
            RoomAction::Back => self.lan_room_leave_question(view.host, now),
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
            self.label(LEAVE_HOST, "Leaving this room now will end this game session. Are you sure you want to leave?")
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
    pub(crate) fn lan_room_tick(&mut self) {
        let Mode::Menu(Menu::LanRoom(r)) = &self.mode else { return };
        let (leaving, lobby) = (r.leaving, r.lobby.clone());
        let gone = self.online_play.net.is_none();
        if !leaving && !gone {
            return;
        }
        if leaving {
            self.online_session_leave();
        }
        self.online_lobby_exit();
        let notice = if gone { self.online_play.notice().map(str::to_string) } else { None };
        let now = self.now();
        let mut lobby = lobby;
        lobby.opened = now;
        if let Some(n) = notice {
            lobby.notice = Some(n);
        }
        self.mode = Mode::Menu(Menu::LanLobby(lobby));
        self.lan_lobby_refresh();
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
