//! PC_OL_GameRoom, the original's Game Room (title "Created Game Room"), as the LAN tab shows it with online play on
//! (#749): the room's players with their names, cars and Ready marks, the host's Start Race or a guest's Ready, and the
//! game the host set up.
//!
//! **Traced** (SPEED2.EXE):
//! - Constructor 0x4E4320: the race's mode label goes to object 0x23EAE8B9 (Circuit 0x93FDEE74, Sprint 0xDCB9F861,
//!   Drag 0x35102EDF, Drift 0xD7162CFA, URL 0x75F903F4, Street X 0x30DA61E1); the PC package has no such object, so the
//!   original's PC room never shows the mode. The track's name goes to 0x566BF78A, the direction ("Forward" 0x9E4C4648 /
//!   "Reverse" 0x22F254AF) to 0x8039C059, the laps as "%d" to 0x566BF78B or "N/A" (0x7F2F7AD6) for Sprint, Drag and the
//!   other unlapped modes. 0x4162454C is emptied; every `STATUS_n` runs "HIDE"; the top item 0xBA9BA7E3 is focused and
//!   reads "Start Race" (0x9A9F1336) for the host, "Ready" (0xFC00D963) for a guest.
//! - 0x4D1CE0: the room's list is the top button (0xBA9BA7E3 with its group 0xB1000CC7) and six rows (`Player_Name_n`
//!   with the band `High_Light_n`), each run "Highlight" / "UnHighlight".
//! - 0x4D1EA0 fills the rows: a player's name; its `Ready_Indicator_n` runs "Ready" or "Not Ready" by the player's
//!   ready flag (0x8000000); rows up to the game's size past the players read "OPEN SLOT" (0x0F636A00) with the light
//!   and `STATUS_n` hidden; rows past the size are blank and disabled. The host's row (the first) always runs "Ready".
//!   The guest's button reads "Cancel Ready" (0xBBF1F488) while marked ready. The host's Start Race is disabled
//!   (0x5434E0) while fewer players are ready (the host counted) than are in the room.
//! - 0x49EFE0: the button's scripts: host, Start disabled → label "GreyedOut", group "UnHighlight"; focused →
//!   "Highlight"; a ready guest → "Ready"; else "UnHighlight".
//! - 0x4BBA20, the focus moved: on a player's row the right panel shows that player's car (0xB26C37AE) and, in LAN mode
//!   (0x850078 = 0x200), its connection as three "GoodConnection" dots (`Ping_Circle_1..3`, 0x49F400); on the button or
//!   an open slot the car is emptied and the dots go out.
//! - The room's Back (0x4E5557): ignored while this guest is marked ready; the host is asked "Leaving this room now will
//!   end this game session. Are you sure you want to leave?" (0xC304FA53), a guest "Are you sure you want to exit this
//!   game session?" (0xA632EEAD), each with OK and Cancel (Cancel focused, observed, frame 15).
//!
//! **Changed** (the issue's spec, docs/notes/front-end/lan-online-flow.md screen 6): a **Game Mode** row (the string
//! 0xFD81B9F7) above Track; Player Status (the online ranks per mode), Challenge, Ranking Class and the retail-only panel
//! are not shown (they need the original's service); each player's row shows its car after its name, for everybody;
//! the host's row is marked by its arrow (`STATUS_n`, hidden for everybody else); up to eight players, the rows scroll;
//! Accept on the player's own row opens the car select (the original opens Client Options there).
//!
//! **Player options** (#750). Traced: 0x4D2BA0 fills the host's sub-package UI_OLGameRoom_host (0x4D48AF) for a player's
//! row: its title "Host Options" (0x04D88D82, written to "Title", which the package lacks: its `Host_Options` reads the
//! same), then `Host_Option_1..7` with View Track Map (not in a drag), View
//! Car, Send Private Message and Kick Player (0x35AAA91C), and outside LAN mode Feedback; the rows left are blank
//! (" "), `Host_High_Light_n` their bands; 0x4D3060 fills the guest's UI_OLGameRoom_client ("Client Options",
//! 0x36422263) the same way (observed, frame 14: View Track Map, View Car, Send Private Message). Changed, by the
//! issue's spec: the panel holds only what Overbright has: the host's **Kick Player** and a **Mute Chat** / **Unmute
//! Chat** that hides that player's chat on this game only (the original's voice-chat mute rows are for its online
//! service); on the host's own row **Select Car** and **Online Race Mode Options** (0x5D2B0B43, the game's settings
//! through Create Game's screens). A guest's own row opens the car select at once, as before. The panel stands where
//! the game's panel was (the sub-package is drawn over the room with the room's right panel hidden); Back closes it.

use super::*;

/// The package.
pub const ROOM_PACKAGE: &str = "PC_OL_GameRoom";
/// The rows the package has (0x4D1CE0: six).
pub const ROOM_ROWS: usize = 6;
/// The top button's label and its group.
pub const ROOM_BUTTON: u32 = 0xBA9B_A7E3;
pub const ROOM_BUTTON_GROUP: u32 = 0xB100_0CC7;
const TITLE: u32 = 0x42AD_B44C;
const NESTO: u32 = 0x4162_454C;
const COUNTDOWN: u32 = 0xA6F5_2EE0;
/// "Race Countdown: %d".
const COUNTDOWN_TEXT: u32 = 0x9B8C_9D7A;
const START_RACE: u32 = 0x9A9F_1336;
const READY: u32 = 0xFC00_D963;
const CANCEL_READY: u32 = 0xBBF1_F488;
const OPEN_SLOT: u32 = 0x0F63_6A00;
/// "Game Mode".
const GAME_MODE: u32 = 0xFD81_B9F7;
/// The right panel's labels and values (group 0x84CCBB46).
const TRACK_LABEL: u32 = 0x34D3_577A;
const TRACK_VALUE: u32 = 0x566B_F78A;
const DIR_LABEL: u32 = 0x5F47_BCDB;
const DIR_VALUE: u32 = 0x8039_C059;
const LAPS_LABEL: u32 = 0x34D3_579B;
const LAPS_VALUE: u32 = 0x566B_F78B;
const TRACK_BAND: u32 = 0x1B51_02E3;
const CAR_VALUE: u32 = 0xB26C_37AE;
const CONNECTION_LABEL: u32 = 0x22B2_9770;
const CHALLENGE_LABEL: u32 = 0x5E9F_4683;
const CHALLENGE_VALUE: u32 = 0xCC87_8E5B;
const LEVEL_LABEL: u32 = 0xC6B0_B6CC;
const LEVEL_VALUE: u32 = 0x7297_9984;
const STATUS_LABEL: u32 = 0xA77D_067E;
/// Player Status's grid: the frame, the status circle, the mode boxes and icons.
const STATUS_GRID: [u32; 14] = [
    0x2F64_5B62,
    0x3223_A234,
    0x8F8B_9430,
    0x8F8B_9431,
    0x8F8B_9432,
    0x8F8B_9433,
    0x8F8B_9434,
    0x8F8B_9435,
    0x305B_3C4C,
    0xAAF4_92CC,
    0x3BB9_7237,
    0xB2E7_DB52,
    0x32C1_71B9,
    0x9441_F3E8,
];
/// The private room's welcome and the retail-only panel (hidden by the package; kept hidden).
const PRIVATE_GROUP: u32 = 0x5ED5_3566;
const RETAIL_ONLY: u32 = 0xA61B_D578;
const DIRECTION_FORWARD: u32 = 0x9E4C_4648;
const DIRECTION_REVERSE: u32 = 0x22F2_54AF;
const NOT_APPLICABLE: u32 = 0x7F2F_7AD6;

/// A row's name (`Player_Name_n`), band (`High_Light_n`), ready light (`Ready_Indicator_n`) and arrow (`STATUS_n`).
pub fn room_name(row: usize) -> u32 {
    fe_hash(&format!("Player_Name_{}", row + 1))
}
pub fn room_band(row: usize) -> u32 {
    fe_hash(&format!("High_Light_{}", row + 1))
}
pub fn room_light(row: usize) -> u32 {
    fe_hash(&format!("Ready_Indicator_{}", row + 1))
}
pub fn room_arrow(row: usize) -> u32 {
    fe_hash(&format!("STATUS_{}", row + 1))
}
fn ping_circle(n: usize) -> u32 {
    fe_hash(&format!("Ping_Circle_{}", n + 1))
}

/// One player of the room, on its slot's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomSlot {
    /// The player's number in the room.
    pub id: u32,
    pub name: String,
    /// The car's name as the game shows it (empty: not known to this game).
    pub car: String,
    pub ready: bool,
    pub host: bool,
    /// This game's own player.
    pub me: bool,
    /// This game hides the player's chat (its local Mute, #750).
    pub muted: bool,
}

/// What the room shows: built by the game from the room's state each frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomView {
    /// This game hosts the room.
    pub host: bool,
    /// This player's own Ready mark.
    pub ready: bool,
    /// The host's Start can be pressed (every other player is ready, and there is somebody else).
    pub can_start: bool,
    /// Per row (the player's slot), the player on it.
    pub slots: Vec<Option<RoomSlot>>,
    /// The game's size: rows past it are blank.
    pub max_players: u8,
    /// The game's mode, track, direction and laps as the panel shows them.
    pub mode: String,
    pub track: String,
    pub direction: String,
    pub laps: String,
    /// The Start's countdown, whole seconds left (#750 owns its rules).
    pub countdown: Option<u32>,
    /// The chat box (#757, `room_chat`): `Off` hides the package's "Chat Here" line (no chat in this room), `Idle`
    /// leaves it as the package draws it, `Typing` replaces it by the typing line the chat box draws.
    pub chat: super::room_chat::ChatMode,
    /// The join code the server made for a game created on it (#764), shown on the package's spare text line.
    pub join_code: Option<String>,
    /// The server takes chat reports (#761): another player's options end with Report Player.
    pub report: bool,
}

impl RoomView {
    /// The direction's word (the original's strings).
    pub fn direction_word(assets: &Assets, reverse: bool) -> String {
        let h = if reverse { DIRECTION_REVERSE } else { DIRECTION_FORWARD };
        assets.strings.get(h).unwrap_or(if reverse { "Reverse" } else { "Forward" }).to_string()
    }

    /// The laps as the room shows them: the count for a lapped mode, "N/A" for the others.
    pub fn laps_word(assets: &Assets, laps: Option<u8>) -> String {
        match laps {
            Some(n) => n.to_string(),
            None => assets.strings.get(NOT_APPLICABLE).unwrap_or("N/A").to_string(),
        }
    }

    fn rows(&self) -> usize {
        usize::from(self.max_players).max(self.slots.len()).max(ROOM_ROWS)
    }

    /// Rows the focus can take: every row up to the game's size (open slots too, as the original's list).
    fn reachable(&self) -> usize {
        usize::from(self.max_players).max(self.slots.iter().rposition(Option::is_some).map_or(0, |i| i + 1))
    }

    fn slot(&self, row: usize) -> Option<&RoomSlot> {
        self.slots.get(row).and_then(Option::as_ref)
    }
}

/// What the focus is on: the top button, or a row (the player's slot).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomFocus {
    Button,
    Row(usize),
}

/// What a key or click asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomAction {
    /// The host's Start Race.
    Start,
    /// A guest's Ready (true) or Cancel Ready (false).
    Ready(bool),
    /// Accept on the player's own row: the car select.
    Car,
    Back,
    /// The host's Online Race Mode Options: the game's settings again (#750).
    Settings,
    /// The host's Kick Player on a player's row (#750).
    Kick(u32),
    /// The local Mute (true) or Unmute (false) on a player's row (#750).
    Mute(u32, bool),
    /// Report Player on another player's row (#761): the game asks first.
    Report(u32),
}

/// One row of the player options panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomOption {
    Car,
    Settings,
    Kick,
    /// The player's chat is hidden now (the row reads Unmute Chat).
    Mute(bool),
    /// Report Player (#761): only when the server takes reports.
    Report,
}

/// The player options panel (UI_OLGameRoom_host / _client) over the room's right panel, for one player's row.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomOptions {
    /// The row (slot) and the player it was opened for: it closes when that player is not there any more.
    pub row: usize,
    pub player: u32,
    pub items: Vec<RoomOption>,
    pub selected: usize,
    pub since: f32,
}

/// The host's and the guest's options packages.
pub const HOST_OPTIONS_PACKAGE: &str = "UI_OLGameRoom_host";
pub const CLIENT_OPTIONS_PACKAGE: &str = "UI_OLGameRoom_client";
/// The options' rows the packages have (`Host_Option_1..7`).
pub const OPTION_ROWS: usize = 7;
/// "Host Options", "Client Options", "Kick Player", "Online Race Mode Options", "Select Car".
const HOST_OPTIONS: u32 = 0x04D8_8D82;
const CLIENT_OPTIONS: u32 = 0x3642_2263;
const KICK_PLAYER: u32 = 0x35AA_A91C;
const RACE_MODE_OPTIONS: u32 = 0x5D2B_0B43;
const SELECT_CAR: u32 = 0xC0BE_DF15;
/// The room's right panel (Track, Laps, Car, Connection, ...).
const RIGHT_PANEL: u32 = 0x84CC_BB46;

/// An option's text (`Host_Option_n`, 0x4D2BA0's "Host_Option_%d"; the guest's `Client_Option_n`, 0x4D3060's
/// "Client_Option_%d") and band (`Host_High_Light_n` / `Client_High_Light_n`).
pub fn option_text(host: bool, row: usize) -> u32 {
    fe_hash(&format!("{}_Option_{}", if host { "Host" } else { "Client" }, row + 1))
}
pub fn option_band(host: bool, row: usize) -> u32 {
    fe_hash(&format!("{}_High_Light_{}", if host { "Host" } else { "Client" }, row + 1))
}
/// The packages' title objects (`Host_Options`, `Client_Options`). 0x4D2BA0 / 0x4D3060 write their title to an object
/// "Title", which neither package has, so the packages' own words show: the same words, here from the language file.
const HOST_TITLE: u32 = 0x534E_28A8;
const CLIENT_TITLE: u32 = 0xF88B_1F09;

impl RoomOption {
    /// The row's words: the original's strings where it has them, the online text file's for the chat mute.
    pub fn words(self, assets: &Assets) -> String {
        let label = |h: u32, fallback: &str| assets.strings.get(h).unwrap_or(fallback).to_string();
        match self {
            RoomOption::Car => label(SELECT_CAR, "Select Car"),
            RoomOption::Settings => label(RACE_MODE_OPTIONS, "Online Race Mode Options"),
            RoomOption::Kick => label(KICK_PLAYER, "Kick Player"),
            RoomOption::Mute(false) => crate::frontend::online_text::get("room.mute").to_string(),
            RoomOption::Mute(true) => crate::frontend::online_text::get("room.unmute").to_string(),
            RoomOption::Report => crate::frontend::online_text::get("report.row").to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct GameRoom {
    pub opened: f32,
    pub focus: RoomFocus,
    pub focus_since: f32,
    /// The first row shown (rooms of seven and eight scroll).
    pub top: usize,
    /// The lobby the room was entered from, where leaving goes.
    pub lobby: Box<LanLobby>,
    /// The leave question was answered OK: the game leaves the session on its next tick.
    pub leaving: bool,
    /// The player options panel, while open (#750).
    pub options: Option<RoomOptions>,
}

impl GameRoom {
    /// The room as the constructor leaves it: the top button focused (0x4E4320 → 0x52CEB0 on 0xBA9BA7E3).
    pub fn new(lobby: Box<LanLobby>, now: f32) -> GameRoom {
        GameRoom { opened: now, focus: RoomFocus::Button, focus_since: now, top: 0, lobby, leaving: false, options: None }
    }

    fn set_focus(&mut self, f: RoomFocus, now: f32) {
        if self.focus != f {
            self.focus = f;
            self.focus_since = now;
        }
        if let RoomFocus::Row(r) = f {
            if r < self.top {
                self.top = r;
            } else if r >= self.top + ROOM_ROWS {
                self.top = r + 1 - ROOM_ROWS;
            }
        }
    }

    /// The mouse over the button.
    pub fn hover_button(&mut self, now: f32) {
        self.set_focus(RoomFocus::Button, now);
    }

    /// The mouse over a visible row (0-based on screen): it takes the focus; false past the game's size.
    pub fn hover_row(&mut self, view: &RoomView, visible: usize, now: f32) -> bool {
        let row = self.top + visible;
        if row >= view.reachable() {
            return false;
        }
        self.set_focus(RoomFocus::Row(row), now);
        true
    }

    /// The wheel: the rows one up or down.
    pub fn scroll(&mut self, view: &RoomView, down: bool) {
        let most = view.reachable().saturating_sub(ROOM_ROWS);
        self.top = if down { (self.top + 1).min(most) } else { self.top.saturating_sub(1) };
    }

    /// The options panel, when it is open for a player still on its row.
    pub fn open_options(&self, view: &RoomView) -> Option<&RoomOptions> {
        self.options.as_ref().filter(|o| view.slot(o.row).is_some_and(|p| p.id == o.player))
    }

    /// The options a player's row offers this game (`None`: Accept there opens nothing, or the car select at once).
    fn options_for(view: &RoomView, row: usize) -> Option<Vec<RoomOption>> {
        let p = view.slot(row)?;
        let mut items = match (p.me, view.host) {
            (true, true) => return Some(vec![RoomOption::Car, RoomOption::Settings]),
            (true, false) => return None,
            (false, true) => vec![RoomOption::Kick, RoomOption::Mute(p.muted)],
            (false, false) => vec![RoomOption::Mute(p.muted)],
        };
        if view.report {
            items.push(RoomOption::Report);
        }
        Some(items)
    }

    /// The mouse over an option row (0-based): it takes the focus; false past the panel's rows.
    pub fn hover_option(&mut self, view: &RoomView, row: usize, now: f32) -> bool {
        let n = self.open_options(view).map_or(0, |o| o.items.len());
        match self.options.as_mut() {
            Some(o) if row < n => {
                if o.selected != row {
                    o.selected = row;
                    o.since = now;
                }
                true
            }
            _ => false,
        }
    }

    /// A key while the options panel is open: Up / Down move along its rows, Accept takes the row and closes it, Back
    /// closes it.
    fn options_key(&mut self, view: &RoomView, key: Key, now: f32) -> Option<RoomAction> {
        let o = self.open_options(view)?.clone();
        let n = o.items.len();
        let close = |r: &mut GameRoom| {
            r.options = None;
            r.focus_since = now;
        };
        match key {
            Key::Back => close(self),
            Key::Up | Key::Down => {
                let i = if key == Key::Up { (o.selected + n - 1) % n } else { (o.selected + 1) % n };
                self.hover_option(view, i, now);
            }
            Key::Accept => {
                close(self);
                return Some(match o.items[o.selected] {
                    RoomOption::Car => RoomAction::Car,
                    RoomOption::Settings => RoomAction::Settings,
                    RoomOption::Kick => RoomAction::Kick(o.player),
                    RoomOption::Mute(m) => RoomAction::Mute(o.player, !m),
                    RoomOption::Report => RoomAction::Report(o.player),
                });
            }
            _ => {}
        }
        None
    }

    /// A key: Up / Down move along the button and the rows, Accept presses the button, opens the options of a player's row (the
    /// guest's own row: the car select at once), Back asks to leave (closes the options while they are open).
    pub fn key(&mut self, view: &RoomView, key: Key, now: f32) -> Option<RoomAction> {
        if self.open_options(view).is_some() {
            return self.options_key(view, key, now);
        }
        self.options = None;
        let rows = view.reachable();
        if let (RoomFocus::Row(r), Key::Accept) = (self.focus, key)
            && let Some(items) = Self::options_for(view, r)
        {
            let player = view.slot(r).map_or(0, |p| p.id);
            self.options = Some(RoomOptions { row: r, player, items, selected: 0, since: now });
            return None;
        }
        match (self.focus, key) {
            (_, Key::Back) => return Some(RoomAction::Back),
            (RoomFocus::Button, Key::Down) if rows > 0 => self.set_focus(RoomFocus::Row(0), now),
            (RoomFocus::Row(0), Key::Up) => self.set_focus(RoomFocus::Button, now),
            (RoomFocus::Row(r), Key::Up) => self.set_focus(RoomFocus::Row(r - 1), now),
            (RoomFocus::Row(r), Key::Down) if r + 1 < rows => self.set_focus(RoomFocus::Row(r + 1), now),
            (RoomFocus::Button, Key::Accept) if view.host => return view.can_start.then_some(RoomAction::Start),
            (RoomFocus::Button, Key::Accept) => return Some(RoomAction::Ready(!view.ready)),
            (RoomFocus::Row(r), Key::Accept) if view.slot(r).is_some_and(|s| s.me) => return Some(RoomAction::Car),
            _ => {}
        }
        None
    }

    /// The room's quads: the package with the view's rows and game, then the rows' cars and the moved panel rows
    /// (drawn by a second pass of the same package, so they take its own look).
    pub fn quads(&self, assets: &Assets, view: &RoomView, now: f32) -> Vec<Quad> {
        let Some(package) = assets.package(ROOM_PACKAGE) else { return Vec::new() };
        let label = |h: u32, fallback: &str| assets.strings.get(h).unwrap_or(fallback).to_string();
        let t = now - self.opened;
        let since = self.focus_since - self.opened;
        let mut state = ScreenState::default();
        footer(&mut state, package, "Select");
        state.text.insert(TITLE, label(0x0790_1F16, "Created Game Room"));
        state.text.insert(
            NESTO,
            view.join_code
                .as_deref()
                .map(|c| crate::frontend::online_text::fill("internet.code_line", &[("code", c)]))
                .unwrap_or_default(),
        );
        for h in [PRIVATE_GROUP, RETAIL_ONLY, CHALLENGE_LABEL, CHALLENGE_VALUE, LEVEL_LABEL, LEVEL_VALUE, STATUS_LABEL]
        {
            state.hidden.insert(h);
        }
        state.hidden.extend(STATUS_GRID);
        // INIT → HIDE goes on for the button's highlight box and the chat's text area (nothing in the room's code shows
        // them; the chat is #757's).
        state.chained.extend([0xABC0_8912, 0xA949_C6E9]);
        if view.chat != super::room_chat::ChatMode::Idle {
            state.hidden.insert(super::room_chat::CHAT_HERE);
        }
        // The countdown's line, only while one runs.
        match view.countdown {
            Some(s) => {
                let text = label(COUNTDOWN_TEXT, "Race Countdown: %d").replace("%d", &s.to_string());
                state.text.insert(COUNTDOWN, text);
            }
            None => {
                state.hidden.insert(COUNTDOWN);
            }
        }
        // The top button (0x4D1EA0's label, 0x49EFE0's scripts).
        let focused = self.focus == RoomFocus::Button;
        let button = if view.host {
            label(START_RACE, "Start Race")
        } else if view.ready {
            label(CANCEL_READY, "Cancel Ready")
        } else {
            label(READY, "Ready")
        };
        state.text.insert(ROOM_BUTTON, button);
        // The label's script is played so its events reach the group (its Ready turns the button green); the greyed
        // host's group is set too (0x49EFE0 runs "UnHighlight" on 0xB1000CC7).
        let text_script = match (view.host, view.can_start, view.ready, focused) {
            (true, false, _, _) => "GreyedOut",
            (false, _, true, _) => "Ready",
            (_, _, _, true) => "Highlight",
            _ => "UnHighlight",
        };
        state.played.push((ROOM_BUTTON, fe_hash(text_script), since));
        if text_script == "GreyedOut" {
            state.run(ROOM_BUTTON_GROUP, "UnHighlight", since);
        }
        // The game the host set up: Game Mode, Track, Track Direction on the first three rows; Laps in the pass below.
        state.text.insert(TRACK_LABEL, label(GAME_MODE, "Game Mode"));
        state.text.insert(TRACK_VALUE, view.mode.clone());
        state.text.insert(DIR_LABEL, label(0xE117_0A13, "Track"));
        state.text.insert(DIR_VALUE, view.track.clone());
        state.text.insert(LAPS_LABEL, label(0xA88F_FEB4, "Track Direction"));
        state.text.insert(LAPS_VALUE, view.direction.clone());
        // The rows (0x4D1EA0).
        let rows = view.rows();
        for v in 0..ROOM_ROWS {
            let row = self.top + v;
            let (name, light, band) = (room_name(v), room_light(v), room_band(v));
            let lit = self.focus == RoomFocus::Row(row);
            let script = if lit { "Highlight" } else { "UnHighlight" };
            state.played.push((name, fe_hash(script), if lit { since } else { 0.0 }));
            state.run(band, script, if lit { since } else { 0.0 });
            match view.slot(row) {
                Some(p) => {
                    state.text.insert(name, p.name.clone());
                    state.run(light, if p.ready || p.host { "Ready" } else { "Not Ready" }, 0.0);
                    if p.host {
                        state.run(room_arrow(v), "Highlight", 0.0);
                    } else {
                        state.hidden.insert(room_arrow(v));
                    }
                }
                None if row < usize::from(view.max_players) && row < rows => {
                    state.text.insert(name, label(OPEN_SLOT, "OPEN SLOT"));
                    state.hidden.insert(light);
                    state.hidden.insert(room_arrow(v));
                }
                None => {
                    state.text.insert(name, String::new());
                    state.hidden.insert(light);
                    state.hidden.insert(room_arrow(v));
                }
            }
        }
        // 0x4BBA20: the focused player's car and connection; nothing on the button or an open slot.
        let picked = match self.focus {
            RoomFocus::Row(r) => view.slot(r),
            RoomFocus::Button => None,
        };
        state.text.insert(CAR_VALUE, picked.map(|p| p.car.clone()).unwrap_or_default());
        for n in 0..3 {
            match picked {
                Some(_) => state.run(ping_circle(n), "GoodConnection", 0.0),
                None => {
                    state.hidden.insert(ping_circle(n));
                }
            }
        }
        // Connection one row up, where Challenge was.
        state.position.insert(CONNECTION_LABEL, Vec2::new(-141.0, 71.0));
        for n in 0..3 {
            state.position.insert(ping_circle(n), Vec2::new(75.0 + 16.0 * n as f32, 82.0));
        }
        let options = self.open_options(view);
        if options.is_some() {
            state.hidden.insert(RIGHT_PANEL);
        }
        let mut quads = layout(assets, package, &state, t);
        quads.extend(self.second_pass(assets, package, view, options.is_some(), t));
        if let Some(o) = options {
            quads.extend(self.options_quads(assets, view, o, now));
        }
        quads
    }

    /// The player options panel: the host's or the guest's sub-package, its title, the rows (blank past the ones
    /// offered, 0x4D2BA0) and the focused row's band.
    fn options_quads(&self, assets: &Assets, view: &RoomView, o: &RoomOptions, now: f32) -> Vec<Quad> {
        let name = if view.host { HOST_OPTIONS_PACKAGE } else { CLIENT_OPTIONS_PACKAGE };
        let Some(package) = assets.package(name) else { return Vec::new() };
        let label = |h: u32, fallback: &str| assets.strings.get(h).unwrap_or(fallback).to_string();
        let mut state = ScreenState::default();
        let title = if view.host { label(HOST_OPTIONS, "Host Options") } else { label(CLIENT_OPTIONS, "Client Options") };
        state.text.insert(if view.host { HOST_TITLE } else { CLIENT_TITLE }, title);
        let since = o.since - self.opened;
        for i in 0..OPTION_ROWS {
            let (text, band) = (option_text(view.host, i), option_band(view.host, i));
            match o.items.get(i) {
                Some(item) => {
                    state.text.insert(text, item.words(assets));
                    state.shown.insert(text);
                    let lit = i == o.selected;
                    let script = if lit { "Highlight" } else { "UnHighlight" };
                    state.played.push((text, fe_hash(script), if lit { since } else { 0.0 }));
                    state.run(band, script, if lit { since } else { 0.0 });
                }
                None => {
                    state.text.insert(text, " ".to_string());
                    state.hidden.insert(band);
                }
            }
        }
        layout(assets, package, &state, now - self.opened)
    }

    /// The second pass of the package: only the rows' cars (the name objects moved right) and the Laps row (the
    /// Track row's band, label and value moved one row down).
    fn second_pass(
        &self,
        assets: &Assets,
        package: &crate::frontend::feng::Package,
        view: &RoomView,
        options: bool,
        t: f32,
    ) -> Vec<Quad> {
        let mut state = ScreenState::default();
        // With the options panel open the right panel's Laps row goes with the rest of the panel.
        let mut keep: Vec<u32> =
            if options { Vec::new() } else { vec![TRACK_BAND, LAPS_LABEL, LAPS_VALUE, RIGHT_PANEL] };
        for v in 0..ROOM_ROWS {
            let row = self.top + v;
            let name = room_name(v);
            if let Some(p) = view.slot(row) {
                keep.push(name);
                state.text.insert(name, p.car.clone());
                state.position.insert(name, Vec2::new(CAR_X, -105.0 + 30.0 * v as f32));
                let lit = self.focus == RoomFocus::Row(row);
                state.run(name, if lit { "Highlight" } else { "UnHighlight" }, 0.0);
            }
        }
        // Everything else is hidden: the top-level objects not kept, and the panel group's children but the Laps row.
        let by_guid: std::collections::HashMap<u32, u32> = package.objects.iter().map(|o| (o.guid, o.hash)).collect();
        for o in &package.objects {
            let parent = o.parent.and_then(|p| by_guid.get(&p).copied());
            let top = parent.is_none();
            if (top && !keep.contains(&o.hash)) || (parent == Some(0x84CC_BB46) && !keep.contains(&o.hash)) {
                state.hidden.insert(o.hash);
            }
        }
        state.text.insert(LAPS_LABEL, assets.strings.get(0xA1F4_476E).unwrap_or("Laps").to_string());
        state.text.insert(LAPS_VALUE, view.laps.clone());
        state.position.insert(LAPS_LABEL, Vec2::new(-141.0, -42.0));
        state.position.insert(LAPS_VALUE, Vec2::new(114.0, -42.0));
        state.position.insert(TRACK_BAND, Vec2::new(-14.0, -32.0));
        layout(assets, package, &state, t)
    }
}

/// Where a row's car starts (package x; the names start at -251).
const CAR_X: f32 = -150.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn view(n: usize, host: bool) -> RoomView {
        RoomView {
            host,
            slots: (0..n)
                .map(|i| {
                    Some(RoomSlot {
                        id: 10 + i as u32,
                        name: format!("P{i}"),
                        car: "RX-8".into(),
                        ready: false,
                        host: i == 0,
                        me: i == 1,
                        muted: false,
                    })
                })
                .collect(),
            max_players: 8,
            ..RoomView::default()
        }
    }

    #[test]
    fn object_names_hash_as_the_package_has_them() {
        assert_eq!(room_name(0), 0xBD1C_275C);
        assert_eq!(room_name(5), 0xBD1C_2761);
        assert_eq!(room_light(0), 0xB049_3660);
        assert_eq!(room_arrow(0), 0x04B6_E833);
        assert_eq!(room_band(0), 0x949F_4946);
        assert_eq!(ping_circle(0), 0x0FF8_1EAE);
        assert_eq!(fe_hash("Not Ready"), 0xF4E4_5F25);
    }

    /// Keys reach the button and every row up to the game's size; the rows scroll past six; Accept on the own row is
    /// the car select, on another player's row nothing; the guest's button toggles Ready; Back from anywhere.
    #[test]
    fn keys_reach_the_button_and_every_row() {
        let lobby = Box::new(LanLobby::new(0.0));
        let mut r = GameRoom::new(lobby, 0.0);
        let mut v = view(3, false);
        assert_eq!(r.key(&v, Key::Accept, 1.0), Some(RoomAction::Ready(true)));
        v.ready = true;
        assert_eq!(r.key(&v, Key::Accept, 1.0), Some(RoomAction::Ready(false)));
        r.key(&v, Key::Down, 1.0);
        assert_eq!(r.focus, RoomFocus::Row(0));
        assert_eq!(r.key(&v, Key::Accept, 1.0), None, "another player's row opens its options");
        assert_eq!(r.options.as_ref().map(|o| o.items.clone()), Some(vec![RoomOption::Mute(false)]), "a guest's");
        assert_eq!(r.key(&v, Key::Back, 1.0), None, "Back closes the options, not the room");
        assert!(r.options.is_none());
        r.key(&v, Key::Down, 1.0);
        assert_eq!(r.key(&v, Key::Accept, 1.0), Some(RoomAction::Car), "the own row");
        for _ in 0..10 {
            r.key(&v, Key::Down, 1.0);
        }
        assert_eq!((r.focus, r.top), (RoomFocus::Row(7), 2), "eight rows, six shown");
        for _ in 0..10 {
            r.key(&v, Key::Up, 1.0);
        }
        assert_eq!((r.focus, r.top), (RoomFocus::Button, 0));
        assert_eq!(r.key(&v, Key::Back, 1.0), Some(RoomAction::Back));
    }

    #[test]
    fn the_host_starts_only_when_it_can() {
        let mut r = GameRoom::new(Box::new(LanLobby::new(0.0)), 0.0);
        let mut v = view(2, true);
        assert_eq!(r.key(&v, Key::Accept, 1.0), None, "Start Race greyed");
        v.can_start = true;
        assert_eq!(r.key(&v, Key::Accept, 1.0), Some(RoomAction::Start));
        v.max_players = 4;
        assert!(!r.hover_row(&v, 4, 1.0), "past the game's size");
        assert!(r.hover_row(&v, 3, 1.0), "an open slot");
    }

    #[test]
    fn option_objects_hash_as_the_packages_have_them() {
        assert_eq!(option_text(true, 0), 0xBD13_3F65);
        assert_eq!(option_text(true, 6), 0xBD13_3F6B);
        assert_eq!(option_text(false, 0), 0x09EF_01E6);
        assert_eq!(option_text(false, 6), 0x09EF_01EC);
        assert_eq!((fe_hash("Host_Options"), fe_hash("Client_Options")), (HOST_TITLE, CLIENT_TITLE));
        assert!((0..OPTION_ROWS).map(|i| option_band(true, i)).all(|h| (0xDD16_76A3..=0xDD16_76A9).contains(&h)));
        assert!((0..OPTION_ROWS).map(|i| option_band(false, i)).all(|h| (0xDF21_91A4..=0xDF21_91AA).contains(&h)));
    }

    /// The host's options (#750): Kick Player and the chat mute on another player's row, Select Car and the game's
    /// settings on its own; Accept takes a row and closes the panel; a player that leaves closes it.
    #[test]
    fn the_host_kicks_mutes_and_edits_from_the_rows() {
        let mut r = GameRoom::new(Box::new(LanLobby::new(0.0)), 0.0);
        let mut v = view(3, true);
        v.slots[0].as_mut().unwrap().me = true;
        v.slots[1].as_mut().unwrap().me = false;
        r.key(&v, Key::Down, 1.0);
        assert_eq!(r.key(&v, Key::Accept, 1.0), None);
        assert_eq!(r.options.as_ref().unwrap().items, vec![RoomOption::Car, RoomOption::Settings], "own row");
        r.key(&v, Key::Down, 1.0);
        assert_eq!(r.key(&v, Key::Accept, 1.0), Some(RoomAction::Settings));
        assert!(r.options.is_none() && r.focus == RoomFocus::Row(0), "closed, the row keeps the focus");
        r.key(&v, Key::Down, 1.0);
        r.key(&v, Key::Accept, 1.0);
        assert_eq!(r.options.as_ref().unwrap().items, vec![RoomOption::Kick, RoomOption::Mute(false)]);
        assert_eq!(r.key(&v, Key::Accept, 1.0), Some(RoomAction::Kick(11)));
        r.key(&v, Key::Accept, 1.0);
        r.key(&v, Key::Up, 1.0);
        assert_eq!(r.key(&v, Key::Accept, 1.0), Some(RoomAction::Mute(11, true)), "Up wraps to the last row");
        v.slots[1].as_mut().unwrap().muted = true;
        r.key(&v, Key::Accept, 1.0);
        assert_eq!(r.options.as_ref().unwrap().items[1], RoomOption::Mute(true), "reads Unmute Chat");
        // The player leaves: the panel is gone, and the next key is the room's again.
        v.slots[1] = None;
        assert!(r.open_options(&v).is_none());
        assert_eq!(r.key(&v, Key::Back, 1.0), Some(RoomAction::Back));
        assert!(r.options.is_none());
    }
}
