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

use super::server_lobby::{HubGame, QuickChoice, quick_choice};
use super::list_panel::{ListPanel, PanelKey, PanelRow, PanelView, panel_quads};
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
const LAN_LOBBY: u32 = 0xE502_58B1;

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
    /// The Quick Race mode that races this lobby mode.
    pub fn qr_mode(self) -> QrMode {
        match self {
            LobbyMode::Circuit => QrMode::Circuit,
            LobbyMode::Sprint => QrMode::Sprint,
            LobbyMode::Drag => QrMode::Drag,
            LobbyMode::Drift => QrMode::Drift,
            LobbyMode::StreetX => QrMode::StreetX,
            LobbyMode::Url => QrMode::Url,
        }
    }

    /// The lobby mode of a Quick Race mode (none for Free Run).
    pub fn from_qr(m: QrMode) -> Option<LobbyMode> {
        Some(match m {
            QrMode::Circuit => LobbyMode::Circuit,
            QrMode::Sprint => LobbyMode::Sprint,
            QrMode::Drag => LobbyMode::Drag,
            QrMode::Drift => LobbyMode::Drift,
            QrMode::StreetX => LobbyMode::StreetX,
            QrMode::Url => LobbyMode::Url,
            QrMode::FreeRun => return None,
        })
    }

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

/// What the focus is on: one of the four buttons, or the list (the shared panel's focus, #777).
pub use super::list_panel::PanelFocus as LobbyFocus;

/// What a key or click asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyAction {
    Create,
    /// Join Game on a row the player chose (or Accept on a row): the row.
    Join(Option<usize>),
    /// Join Game with no row chosen (#777): the best game found, or a new one ([`lan_quick_choice`]).
    QuickMatch,
    Refresh,
    JoinCode,
    Back,
}

#[derive(Clone, Debug)]
pub struct LanLobby {
    pub opened: f32,
    pub rows: Vec<LobbyRow>,
    /// The focus, selection and window of the list with its four buttons (the shared component of #773/#777); Up from
    /// the first row goes to Join Game.
    pub panel: ListPanel,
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
            panel: ListPanel::new(0, 1, now),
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
        // An emptied list gives the focus back to Create Game (the panel's own fallback is Join Game, where Up from
        // the first row goes).
        if self.rows.is_empty() && self.panel.focus == LobbyFocus::List {
            self.panel.focus = LobbyFocus::Button(0);
        }
        self.panel.resize(self.rows.len());
    }

    /// The mouse over a button: it takes the focus.
    pub fn hover_button(&mut self, i: usize, now: f32) {
        self.panel.hover_button(i, now);
    }

    /// The mouse over a visible row (0-based on screen): it is selected; false when no game is there.
    pub fn hover_row(&mut self, visible: usize, now: f32) -> bool {
        self.panel.hover_row(visible, self.rows.len(), now)
    }

    /// The wheel or the bar's arrows: the selection one row up or down (the list takes the focus).
    pub fn step(&mut self, down: bool, now: f32) {
        self.panel.step(down, self.rows.len(), now);
    }

    /// A key: Left / Right move along the buttons, Down goes into the list (when it has games) and Up from its first
    /// row back to the buttons; Accept presses the focused button or joins the selected row; Back leaves.
    pub fn key(&mut self, key: Key, now: f32) -> Option<LobbyAction> {
        Some(match self.panel.key(key, self.rows.len(), now)? {
            PanelKey::Back => LobbyAction::Back,
            PanelKey::Row(i) => LobbyAction::Join(Some(i)),
            PanelKey::Button(0) => LobbyAction::Create,
            // No row chosen yet: the button is Quick match; once the focus has been in the list it joins the chosen row
            // (the Server Lobby's rule, #776).
            PanelKey::Button(1) => match self.rows.get(self.panel.selected).filter(|_| self.panel.visited) {
                Some(_) => LobbyAction::Join(Some(self.panel.selected)),
                None => LobbyAction::QuickMatch,
            },
            PanelKey::Button(2) => LobbyAction::Refresh,
            PanelKey::Button(_) => LobbyAction::JoinCode,
        })
    }

    pub fn quads(&self, assets: &Assets, now: f32) -> Vec<Quad> {
        let label = |h: u32| assets.strings.get(h).unwrap_or("").to_string();
        let players: u32 = self.rows.iter().map(|r| u32::from(r.racers)).sum();
        // 0x4F1150: the title in LAN mode, the counters (empty while the search runs).
        let counters = if self.searching {
            (String::new(), String::new())
        } else {
            (players.to_string(), self.rows.len().to_string())
        };
        let rows: Vec<PanelRow> = self
            .rows
            .iter()
            .map(|r| {
                let racers = if r.racing {
                    tx::get("lobby.racing").to_string()
                } else {
                    format!("{}/{}", r.racers, r.max_players)
                };
                let ping = r.ping_ms.map_or_else(|| tx::get("lobby.ping_unknown").to_string(), |ms| format!("{ms}ms"));
                PanelRow {
                    cells: [r.name.clone(), label(r.mode.label()), racers, ping, r.course.clone()],
                    lock: Some(r.locked),
                }
            })
            .collect();
        // An empty list says what to do (or that the search runs) in its first two rows.
        let empty: [String; 2] = match (&self.notice, self.searching) {
            (Some(n), _) => [n.clone(), String::new()],
            (None, true) => [tx::get("lobby.searching").to_string(), String::new()],
            (None, false) => [tx::get("lobby.empty.1").to_string(), tx::get("lobby.empty.2").to_string()],
        };
        let view = PanelView {
            title: &label(LAN_LOBBY),
            counters,
            // The fourth button: Join code (Filter in the original).
            labels: [
                None,
                (!self.panel.visited).then(|| tx::get("hub.quick").to_string()),
                None,
                Some(tx::get("lobby.join_code").to_string()),
            ],
            headers: [None, None, None, None],
            rows: &rows,
            texts: Vec::new(),
            empty,
        };
        panel_quads(assets, &self.panel, &view, self.opened, now)
    }
}

/// The best game found on this network for a Quick match (#777), by the Server Lobby's rules ([`quick_choice`], #776): a
/// free slot, no code needed, not started, the mode of the last choice; the fullest first, then the one found first (a
/// found game has no age, so its place in the list stands for its number). `Join(i)` is the row's index; with none that
/// fits the answer is to make one.
pub fn lan_quick_choice(rows: &[LobbyRow], last: Option<LobbyMode>) -> QuickChoice {
    let games: Vec<HubGame> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| HubGame {
            id: i as u32,
            name: r.name.clone(),
            mode: r.mode,
            racers: r.racers,
            max_players: r.max_players,
            course: r.course.clone(),
            locked: r.locked,
            racing: r.racing,
        })
        .collect();
    quick_choice(&games, last)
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
        assert_eq!(l.panel.focus, LobbyFocus::Button(0), "the constructor focuses Create Game");
        assert_eq!(l.key(Key::Accept, 1.0), Some(LobbyAction::Create));
        assert_eq!(l.key(Key::Down, 1.0), None);
        assert_eq!(l.panel.focus, LobbyFocus::Button(0), "an empty list takes no focus");
        l.key(Key::Right, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(LobbyAction::QuickMatch), "no game chosen: Quick match");
        l.key(Key::Right, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(LobbyAction::Refresh));
        l.key(Key::Right, 1.0);
        l.key(Key::Right, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(LobbyAction::JoinCode));
        l.found((0..20).map(row).collect());
        l.key(Key::Down, 2.0);
        assert_eq!(l.panel.focus, LobbyFocus::List);
        for _ in 0..19 {
            l.key(Key::Down, 2.0);
        }
        assert_eq!((l.panel.selected, l.panel.top), (19, 5), "the window follows the selection");
        assert_eq!(l.key(Key::Accept, 2.0), Some(LobbyAction::Join(Some(19))));
        l.key(Key::LTrigger, 2.0);
        l.key(Key::LTrigger, 2.0);
        assert_eq!(l.panel.selected, 0);
        l.key(Key::Up, 2.0);
        assert_eq!(l.panel.focus, LobbyFocus::Button(1), "up from the first row: Join Game");
        assert_eq!(l.key(Key::Accept, 3.0), Some(LobbyAction::Join(Some(0))));
        assert_eq!(l.key(Key::Back, 3.0), Some(LobbyAction::Back));
    }

    #[test]
    fn join_game_is_quick_match_until_a_row_was_chosen() {
        let mut l = LanLobby::new(0.0);
        l.found((0..3).map(row).collect());
        l.key(Key::Right, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(LobbyAction::QuickMatch), "games listed, none chosen");
        l.key(Key::Down, 1.0);
        l.key(Key::Up, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(LobbyAction::Join(Some(0))), "a row was chosen");
        l.found(Vec::new());
        assert!(!l.panel.visited, "an emptied list forgets the choice");
    }

    #[test]
    fn lan_quick_match_follows_the_server_lobbys_rules() {
        let g = |i: usize, mode, racers, max| LobbyRow { mode, racers, max_players: max, ..row(i) };
        let rows = vec![
            LobbyRow { locked: true, ..g(0, LobbyMode::Circuit, 3, 4) },
            LobbyRow { racing: true, ..g(1, LobbyMode::Circuit, 3, 4) },
            g(2, LobbyMode::Circuit, 4, 4),
            g(3, LobbyMode::Circuit, 2, 4),
            g(4, LobbyMode::Circuit, 3, 8),
            g(5, LobbyMode::Sprint, 3, 8),
        ];
        assert_eq!(lan_quick_choice(&rows, Some(LobbyMode::Circuit)), QuickChoice::Join(4), "fullest that fits, locked, started and full never");
        assert_eq!(lan_quick_choice(&rows, Some(LobbyMode::Sprint)), QuickChoice::Join(5), "the last mode decides");
        assert_eq!(lan_quick_choice(&rows, None), QuickChoice::Join(4), "the same fullness: the one found first");
        assert_eq!(lan_quick_choice(&rows, Some(LobbyMode::Drag)), QuickChoice::Create, "none of that mode: make one");
        assert_eq!(lan_quick_choice(&[], None), QuickChoice::Create, "no game found: make one");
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
        assert_eq!((l.panel.selected, l.panel.top), (2, 0));
        l.found(Vec::new());
        assert_eq!(l.panel.focus, LobbyFocus::Button(0));
        assert!(l.hover_row(0, 0.0) == false, "no game under the mouse");
    }
}
