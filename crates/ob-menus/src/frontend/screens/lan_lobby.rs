//! PC_OL_Lobby, the original's own LAN lobby (class UI_OLLobbyRoom: factory 0x4FA990, constructor 0x4F1150), as the
//! LAN tab shows it with online play on (#747): the games found on this network, Create Game, Join Game, Refresh and
//! Join code.
//!
//! **Traced** (SPEED2.EXE):
//! - 0x4F1150: in LAN mode (0x850078 = 0x200) the title (0x42ADB44C, authored "Online Lobby", label "Game Session
//!   Lobby") reads LAN_LOBBY (0xE50258B1, "LAN Lobby"); the two counters (0x04059A9C players, 0x154D771C games) start
//!   empty; the focus starts on Create Game (0x52CEB0 with 0x626EB826); the four buttons are
//!   `UI_PC_Generic_Button_sm_1..4` with the labels Create Game, Join Game, Refresh, Filter; the scroll bar is
//!   `ScrollBar` (arrows 0x444969FD / 0x444969FE).
//! - 0x4E3ED0: fifteen row slots, each `scroll_text_n`, `scroll_type_n`, `scroll_racers_n`, `scroll_ping_n`,
//!   `scroll_course_n` and the band `High_Light_n` ("Highlight" / "UnHighlight").
//! - 0x4D1380 fills a game's row: its name; its type by the mode's label (Circuit 0x93FDEE74, Sprint 0xDCB9F861, Drag
//!   0x35102EDF, Drift 0xD7162CFA, Street X 0x30DA61E1, URL 0x75F903F4); racers "%d/%d"; ping "%dms"; the course by
//!   the track's name. Rows past the games are blank, their `Lock_Icon_n` hidden and `U2_mini_icon_n` hidden; the
//!   selected row's band runs "Highlight".
//! - 0x4BAFD0: each row's `Lock_Icon_n` runs "locked" for a game with a password, "unlocked" otherwise; then the scroll
//!   bar (0x538090) for the list's length.
//!
//! **Changed** (the issue's spec, documented in docs/notes/front-end/lan-online-flow.md): the fourth button (Filter in
//! the original) is **Join code**; a racing game reads "Racing" in the Racers column (an open game its "n/m"); an empty
//! list says what to do in its first two rows; the lock marks a game that needs its join code.
//! **Inferred**: the buttons' focus look: the focused button runs "Init_Pulse" (the hover pulse, observed under Wine on
//! the hovered Refresh, frame 06) and its label "Highlight".

use super::*;
use crate::frontend::online_text as tx;

/// The rows the list shows at once (0x4E3ED0: fifteen slots).
pub const LOBBY_ROWS: usize = 15;
/// The package.
pub const LOBBY_PACKAGE: &str = "PC_OL_Lobby";
/// The buttons' labels (Create Game, Join Game, Refresh, Filter → Join code) and their images
/// (`UI_PC_Generic_Button_sm_1..4`), left to right.
pub const LOBBY_LABELS: [u32; 4] = [0x626E_B826, 0xD4D9_D042, 0x14B7_6941, 0x68CF_7B18];
pub const LOBBY_BUTTONS: [u32; 4] = [0x69BA_0835, 0x69BA_0836, 0x69BA_0837, 0x69BA_0838];
/// The scroll bar's arrows (up, down).
pub const LOBBY_ARROWS: [u32; 2] = [0x4449_69FD, 0x4449_69FE];
const TITLE: u32 = 0x42AD_B44C;
const LAN_LOBBY: u32 = 0xE502_58B1;
const PLAYERS: u32 = 0x0405_9A9C;
const GAMES: u32 = 0x154D_771C;

/// A lobby row's field object (`scroll_<field>_<n>`, n from 1).
pub fn lobby_field(field: &str, row: usize) -> u32 {
    fe_hash(&format!("scroll_{field}_{}", row + 1))
}

/// A row's band (`High_Light_<n>`).
pub fn lobby_band(row: usize) -> u32 {
    fe_hash(&format!("High_Light_{}", row + 1))
}

/// The mode's label in the Type column (0x4D1380's flags → labels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyMode {
    Circuit,
    Sprint,
    Drag,
    Drift,
    StreetX,
    Url,
}

impl LobbyMode {
    pub fn label(self) -> u32 {
        match self {
            LobbyMode::Circuit => fe_ids::QR_MODE_CIRCUIT_LABEL,
            LobbyMode::Sprint => fe_ids::QR_MODE_SPRINT_LABEL,
            LobbyMode::Drag => fe_ids::QR_MODE_DRAG_LABEL,
            LobbyMode::Drift => fe_ids::QR_MODE_DRIFT_LABEL,
            LobbyMode::StreetX => fe_ids::QR_MODE_STREET_X_LABEL,
            LobbyMode::Url => 0x75F9_03F4,
        }
    }
}

/// One game in the list, as found: nothing about its players but how many there are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbyRow {
    /// The game's name (checked by the receiver: native glyphs only, capped).
    pub name: String,
    pub mode: LobbyMode,
    pub racers: u8,
    pub max_players: u8,
    /// The track's name in this game's own data.
    pub course: String,
    /// How long its answer took, ms (None: not measured).
    pub ping_ms: Option<u32>,
    /// Joining needs the game's join code.
    pub locked: bool,
    /// Its race is counting down or running.
    pub racing: bool,
    /// Where its host answered from (what Join Game connects to).
    pub addr: Option<std::net::SocketAddr>,
    /// A game of the lobby server (#764): its number on the server (what Join Game asks for); no `addr`.
    pub game: Option<u32>,
}

/// What the focus is on: one of the four buttons, or the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyFocus {
    Button(usize),
    List,
}

/// What a key or click asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyAction {
    Create,
    /// Join Game (or Accept on a row): the selected row, None when the list is empty.
    Join(Option<usize>),
    Refresh,
    JoinCode,
    Back,
}

#[derive(Clone, Debug)]
pub struct LanLobby {
    pub opened: f32,
    pub rows: Vec<LobbyRow>,
    pub focus: LobbyFocus,
    /// When the focus last moved (ms, the screens' clock): the focused button's pulse runs from then.
    pub focus_since: f32,
    pub selected: usize,
    /// The list's first visible row.
    pub top: usize,
    /// The search is running.
    pub searching: bool,
    /// Why the last search did not run, or a word for the player (shown in the empty list's place).
    pub notice: Option<String>,
    /// The Server Lobby (#773) this lobby stands in for while Create lobby's or Join's screens and dialogs run over
    /// it: they carry a `LanLobby` as the screen Back returns to, and a lobby with this set returns to the Server
    /// Lobby instead. `None` on the LAN tab.
    pub hub: Option<Box<super::ServerLobby>>,
}

impl LanLobby {
    /// The lobby as the constructor leaves it: empty, focus on Create Game; the first search running.
    pub fn new(now: f32) -> LanLobby {
        LanLobby {
            opened: now,
            rows: Vec::new(),
            focus: LobbyFocus::Button(0),
            focus_since: now,
            selected: 0,
            top: 0,
            searching: true,
            notice: None,
            hub: None,
        }
    }

    /// A finished search's games; the selection stays on the same row number where it can.
    pub fn found(&mut self, rows: Vec<LobbyRow>) {
        self.rows = rows;
        self.searching = false;
        self.notice = None;
        self.selected = self.selected.min(self.rows.len().saturating_sub(1));
        if self.rows.is_empty() && self.focus == LobbyFocus::List {
            self.focus = LobbyFocus::Button(0);
        }
        self.scroll();
    }

    fn scroll(&mut self) {
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + LOBBY_ROWS {
            self.top = self.selected + 1 - LOBBY_ROWS;
        }
        self.top = self.top.min(self.rows.len().saturating_sub(LOBBY_ROWS));
    }

    fn set_focus(&mut self, f: LobbyFocus, now: f32) {
        if self.focus != f {
            self.focus = f;
            self.focus_since = now;
        }
    }

    /// The mouse over a button: it takes the focus.
    pub fn hover_button(&mut self, i: usize, now: f32) {
        self.set_focus(LobbyFocus::Button(i.min(3)), now);
    }

    /// The mouse over a visible row (0-based on screen): it is selected; false when no game is there.
    pub fn hover_row(&mut self, visible: usize, now: f32) -> bool {
        let row = self.top + visible;
        if row >= self.rows.len() {
            return false;
        }
        self.selected = row;
        self.set_focus(LobbyFocus::List, now);
        true
    }

    /// The wheel or the bar's arrows: the selection one row up or down (the list takes the focus).
    pub fn step(&mut self, down: bool, now: f32) {
        if self.rows.is_empty() {
            return;
        }
        self.selected =
            if down { (self.selected + 1).min(self.rows.len() - 1) } else { self.selected.saturating_sub(1) };
        self.set_focus(LobbyFocus::List, now);
        self.scroll();
    }

    /// A key: Left / Right move along the buttons, Down goes into the list (when it has games) and Up from its first
    /// row back to the buttons; Accept presses the focused button or joins the selected row; Back leaves.
    pub fn key(&mut self, key: Key, now: f32) -> Option<LobbyAction> {
        match (self.focus, key) {
            (_, Key::Back) => return Some(LobbyAction::Back),
            (LobbyFocus::Button(i), Key::Left) => self.set_focus(LobbyFocus::Button(i.saturating_sub(1)), now),
            (LobbyFocus::Button(i), Key::Right) => self.set_focus(LobbyFocus::Button((i + 1).min(3)), now),
            (LobbyFocus::Button(_), Key::Down) if !self.rows.is_empty() => self.set_focus(LobbyFocus::List, now),
            (LobbyFocus::Button(i), Key::Accept) => {
                return Some(match i {
                    0 => LobbyAction::Create,
                    1 => LobbyAction::Join((!self.rows.is_empty()).then_some(self.selected)),
                    2 => LobbyAction::Refresh,
                    _ => LobbyAction::JoinCode,
                });
            }
            (LobbyFocus::List, Key::Up) if self.selected == 0 => self.set_focus(LobbyFocus::Button(1), now),
            (LobbyFocus::List, Key::Up) => self.step(false, now),
            (LobbyFocus::List, Key::Down) => self.step(true, now),
            (LobbyFocus::List, Key::LTrigger) => {
                self.selected = self.selected.saturating_sub(LOBBY_ROWS);
                self.scroll();
            }
            (LobbyFocus::List, Key::RTrigger) => {
                self.selected = (self.selected + LOBBY_ROWS).min(self.rows.len().saturating_sub(1));
                self.scroll();
            }
            (LobbyFocus::List, Key::Accept) if !self.rows.is_empty() => {
                return Some(LobbyAction::Join(Some(self.selected)));
            }
            _ => {}
        }
        None
    }

    pub fn quads(&self, assets: &Assets, now: f32) -> Vec<Quad> {
        let Some(package) = assets.package(LOBBY_PACKAGE) else { return Vec::new() };
        let label = |h: u32| assets.strings.get(h).unwrap_or("").to_string();
        let mut state = ScreenState::default();
        footer(&mut state, package, "Select");
        let t = now - self.opened;
        // 0x4F1150: the title in LAN mode, the counters.
        state.text.insert(TITLE, label(LAN_LOBBY));
        let players: u32 = self.rows.iter().map(|r| u32::from(r.racers)).sum();
        let (p, g) = if self.searching {
            (String::new(), String::new())
        } else {
            (players.to_string(), self.rows.len().to_string())
        };
        state.text.insert(PLAYERS, p);
        state.text.insert(GAMES, g);
        // The fourth button: Join code (Filter in the original).
        state.text.insert(LOBBY_LABELS[3], tx::get("lobby.join_code").to_string());
        // The buttons' glows (UI_PC_Generic_Button_Glow_sm) stay at INIT → HIDE (none under Wine, frame 06).
        state.chained.extend([0xE0AF_7B8D, 0xE0AF_7B8E, 0xE0AF_7B8F, 0xE0AF_7B90]);
        if let LobbyFocus::Button(i) = self.focus {
            state.scripts.insert(LOBBY_BUTTONS[i], (INIT_PULSE, self.focus_since - self.opened));
            state.run(LOBBY_LABELS[i], "Highlight", self.focus_since - self.opened);
        }
        // The rows (0x4D1380): a game's fields, blanks past them; Lock_Icon runs locked / unlocked (0x4BAFD0).
        for n in 0..LOBBY_ROWS {
            let lock = fe_hash(&format!("Lock_Icon_{}", n + 1));
            state.hidden.insert(fe_hash(&format!("U2_mini_icon_{}", n + 1)));
            state.chained.insert(lobby_band(n));
            let fields = ["text", "type", "racers", "ping", "course"].map(|f| lobby_field(f, n));
            match self.rows.get(self.top + n) {
                Some(r) => {
                    state.text.insert(fields[0], r.name.clone());
                    state.text.insert(fields[1], label(r.mode.label()));
                    let racers = if r.racing {
                        tx::get("lobby.racing").to_string()
                    } else {
                        format!("{}/{}", r.racers, r.max_players)
                    };
                    state.text.insert(fields[2], racers);
                    let ping =
                        r.ping_ms.map_or_else(|| tx::get("lobby.ping_unknown").to_string(), |ms| format!("{ms}ms"));
                    state.text.insert(fields[3], ping);
                    state.text.insert(fields[4], r.course.clone());
                    state.played.push((lock, fe_hash(if r.locked { "locked" } else { "unlocked" }), 0.0));
                }
                None => {
                    for f in fields {
                        state.text.insert(f, String::new());
                    }
                    state.hidden.insert(lock);
                }
            }
        }
        // An empty list says what to do (or that the search runs) in its first two rows.
        if self.rows.is_empty() {
            let lines: [String; 2] = match (&self.notice, self.searching) {
                (Some(n), _) => [n.clone(), String::new()],
                (None, true) => [tx::get("lobby.searching").to_string(), String::new()],
                (None, false) => [tx::get("lobby.empty.1").to_string(), tx::get("lobby.empty.2").to_string()],
            };
            for (n, line) in lines.into_iter().enumerate() {
                state.text.insert(lobby_field("text", n), line);
            }
        } else if (self.top..self.top + LOBBY_ROWS).contains(&self.selected) {
            // The selected row's band and text "Highlight" (0x4D1380 → 0x51EE90).
            let v = self.selected - self.top;
            state.run(lobby_band(v), "Highlight", 0.0);
            state.run(lobby_field("text", v), "Highlight", 0.0);
        }
        // 0x4BAFD0 → 0x538090: the scroll bar for the list's length.
        scroll_bar_at(&mut state, package, "ScrollBar", false, LOBBY_ROWS, self.rows.len(), self.selected + 1);
        layout(assets, package, &state, t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(i: usize) -> LobbyRow {
        LobbyRow {
            name: format!("G{i}"),
            mode: LobbyMode::Circuit,
            racers: 1,
            max_players: 4,
            course: "Track".into(),
            ping_ms: Some(1),
            locked: false,
            racing: false,
            addr: None,
            game: None,
        }
    }

    #[test]
    fn row_names_hash_as_the_package_has_them() {
        assert_eq!(lobby_field("text", 0), 0x5993_1102);
        assert_eq!(lobby_field("text", 14), 0x8BF5_3177);
        assert_eq!(lobby_field("type", 0), 0x5AF8_583F);
        assert_eq!(lobby_field("racers", 0), 0xCC1C_741D);
        assert_eq!(lobby_field("ping", 0), 0x5081_1D6B);
        assert_eq!(lobby_field("course", 0), 0x54D8_B82E);
        assert_eq!(lobby_band(0), 0x949F_4946);
        assert_eq!(lobby_band(14), 0x2888_723B);
        assert_eq!(fe_hash("Lock_Icon_1"), 0x99BE_61C0);
        assert_eq!(fe_hash("UI_PC_Generic_Button_sm_1"), LOBBY_BUTTONS[0]);
        assert_eq!(fe_hash("ScrollBar_Arrow_1"), LOBBY_ARROWS[0]);
    }

    /// Every button and every row is reached by keys alone; Back leaves from anywhere.
    #[test]
    fn keys_reach_every_button_and_row() {
        let mut l = LanLobby::new(0.0);
        assert_eq!(l.focus, LobbyFocus::Button(0), "the constructor focuses Create Game");
        assert_eq!(l.key(Key::Accept, 1.0), Some(LobbyAction::Create));
        assert_eq!(l.key(Key::Down, 1.0), None);
        assert_eq!(l.focus, LobbyFocus::Button(0), "an empty list takes no focus");
        l.key(Key::Right, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(LobbyAction::Join(None)));
        l.key(Key::Right, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(LobbyAction::Refresh));
        l.key(Key::Right, 1.0);
        l.key(Key::Right, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(LobbyAction::JoinCode));
        l.found((0..20).map(row).collect());
        l.key(Key::Down, 2.0);
        assert_eq!(l.focus, LobbyFocus::List);
        for _ in 0..19 {
            l.key(Key::Down, 2.0);
        }
        assert_eq!((l.selected, l.top), (19, 5), "the window follows the selection");
        assert_eq!(l.key(Key::Accept, 2.0), Some(LobbyAction::Join(Some(19))));
        l.key(Key::LTrigger, 2.0);
        l.key(Key::LTrigger, 2.0);
        assert_eq!(l.selected, 0);
        l.key(Key::Up, 2.0);
        assert_eq!(l.focus, LobbyFocus::Button(1), "up from the first row: Join Game");
        assert_eq!(l.key(Key::Accept, 3.0), Some(LobbyAction::Join(Some(0))));
        assert_eq!(l.key(Key::Back, 3.0), Some(LobbyAction::Back));
    }

    #[test]
    fn a_shorter_list_keeps_the_selection_in_it() {
        let mut l = LanLobby::new(0.0);
        l.found((0..20).map(row).collect());
        l.key(Key::Down, 0.0);
        for _ in 0..19 {
            l.key(Key::Down, 0.0);
        }
        l.found((0..3).map(row).collect());
        assert_eq!((l.selected, l.top), (2, 0));
        l.found(Vec::new());
        assert_eq!(l.focus, LobbyFocus::Button(0));
        assert!(l.hover_row(0, 0.0) == false, "no game under the mouse");
    }
}
