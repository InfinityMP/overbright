//! The Servers screen (#766): the player's own list of online servers, in the list look of the original's lobby
//! (PC_OL_Lobby, the same package the LAN tab's lobby uses): fifteen rows, a scroll bar and four buttons, here
//! **Add server**, **Remove**, **Refresh** and **Connect**.
//!
//! The columns reuse the lobby's fields: NAME (the server's own name once it answered, else its address), Type
//! (the version mark), Racers (players now), Course (the address) and Connection (the answer time). The package's
//! header words are changed to match. **Inferred**: which field carries which column; the original has no server
//! list of this kind (its account login points at a service that is gone).
//!
//! Nothing here opens a socket or reads a file: the game fills the rows and acts on what a key or click asked for.

use super::list_panel::{ListPanel, PanelKey, PanelRow, PanelView, panel_quads};
use super::*;
use crate::frontend::online_text as tx;

/// What Refresh found out about a row (the answer to the one question it asks).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Not asked yet (Refresh was not pressed since the list was opened).
    Unknown,
    /// Refresh asked it and its answer is still to come.
    Asking,
    /// It speaks this game's online version.
    Fits,
    /// It answered and speaks another version; the words say which side needs the update.
    Other(String),
    /// No usable answer; the words say what was tried.
    NoAnswer(String),
}

/// One listed server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerRow {
    /// `IP:PORT`, the stored form.
    pub addr: String,
    /// The address as the row shows it: `addr` without the default port (the game sets it; `addr` stays the key).
    pub shown: String,
    /// The operator's name for it, from its answer.
    pub name: Option<String>,
    /// Players now and most at once, from its answer.
    pub players: Option<(u16, u16)>,
    /// How long its answer took, ms.
    pub ping_ms: Option<u32>,
    pub mark: Mark,
    /// The server key pinned for it (None: not contacted yet); Connect hands it on.
    pub cert: Option<[u8; 32]>,
}

impl ServerRow {
    pub fn new(addr: impl Into<String>) -> ServerRow {
        let addr = addr.into();
        ServerRow { shown: addr.clone(), addr, name: None, players: None, ping_ms: None, mark: Mark::Unknown, cert: None }
    }
}

/// What the focus is on: one of the four buttons, or the list (the shared panel's focus, #777).
pub use super::list_panel::PanelFocus as ServersFocus;

/// What a key or click asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServersAction {
    Add,
    /// Remove: the selected row, None when the list is empty.
    Remove(Option<usize>),
    Refresh,
    /// Connect (or Accept on a row): the selected row, None when the list is empty.
    Connect(Option<usize>),
    Back,
}

#[derive(Clone, Debug)]
pub struct Servers {
    pub opened: f32,
    pub rows: Vec<ServerRow>,
    /// The focus, selection and window (the shared component of #773/#777); Up from the first row goes to Connect.
    pub panel: ListPanel,
    /// A Refresh is running.
    pub refreshing: bool,
    /// A word for the player, shown in the empty list's place.
    pub notice: Option<String>,
}

impl Servers {
    /// The list as the player left it: the focus on Add server (or Connect when servers are listed).
    pub fn new(now: f32, rows: Vec<ServerRow>) -> Servers {
        let panel = ListPanel::new(if rows.is_empty() { 0 } else { 3 }, 3, now);
        Servers { opened: now, rows, panel, refreshing: false, notice: None }
    }

    /// The list after an add or remove: the selection stays inside it.
    pub fn set_rows(&mut self, rows: Vec<ServerRow>) {
        self.rows = rows;
        if self.rows.is_empty() && self.panel.focus == ServersFocus::List {
            self.panel.focus = ServersFocus::Button(0);
        }
        self.panel.resize(self.rows.len());
    }

    /// Puts the selection on `addr` (the server just added).
    pub fn select_addr(&mut self, addr: &str) {
        if let Some(i) = self.rows.iter().position(|r| r.addr == addr) {
            self.panel.selected = i;
            self.panel.resize(self.rows.len());
        }
    }

    /// A Refresh begins: every row says it is being asked, what the last one found is taken back.
    pub fn asking(&mut self) {
        for r in &mut self.rows {
            (r.players, r.ping_ms, r.mark) = (None, None, Mark::Asking);
        }
    }

    /// A Refresh answer for `addr`.
    pub fn answered(&mut self, addr: &str, name: Option<String>, players: Option<(u16, u16)>, ping_ms: Option<u32>, mark: Mark) {
        if let Some(r) = self.rows.iter_mut().find(|r| r.addr == addr) {
            r.name = name;
            r.players = players;
            r.ping_ms = ping_ms;
            r.mark = mark;
        }
    }

    /// The mouse over a button: it takes the focus.
    pub fn hover_button(&mut self, i: usize, now: f32) {
        self.panel.hover_button(i, now);
    }

    /// The mouse over a visible row: it is selected; false when no server is there.
    pub fn hover_row(&mut self, visible: usize, now: f32) -> bool {
        self.panel.hover_row(visible, self.rows.len(), now)
    }

    pub fn step(&mut self, down: bool, now: f32) {
        self.panel.step(down, self.rows.len(), now);
    }

    /// The selected row, when the list has one.
    pub fn current(&self) -> Option<&ServerRow> {
        self.rows.get(self.panel.selected)
    }

    /// Keys as on the lobby: Left / Right along the buttons, Down into the list, Up from its first row back to the
    /// buttons; Accept presses the focused button or connects to the selected row; Back leaves.
    pub fn key(&mut self, key: Key, now: f32) -> Option<ServersAction> {
        let sel = (!self.rows.is_empty()).then_some(self.panel.selected);
        Some(match self.panel.key(key, self.rows.len(), now)? {
            PanelKey::Back => ServersAction::Back,
            PanelKey::Row(i) => ServersAction::Connect(Some(i)),
            PanelKey::Button(0) => ServersAction::Add,
            PanelKey::Button(1) => ServersAction::Remove(sel),
            PanelKey::Button(2) => ServersAction::Refresh,
            PanelKey::Button(_) => ServersAction::Connect(sel),
        })
    }

    /// The version mark's short word (the long words come with a refused Connect).
    fn mark_word(m: &Mark) -> &'static str {
        match m {
            Mark::Unknown => tx::get("servers.mark_none"),
            Mark::Asking => tx::get("servers.mark_asking"),
            Mark::NoAnswer(_) => tx::get("servers.mark_no_answer"),
            Mark::Fits => tx::get("servers.mark_ok"),
            Mark::Other(_) => tx::get("servers.mark_other"),
        }
    }

    pub fn quads(&self, assets: &Assets, title: &str, now: f32) -> Vec<Quad> {
        // The lobby's two counters (players online, games created): servers listed, players on the ones that answered.
        let players: u32 = self.rows.iter().filter_map(|r| r.players).map(|(p, _)| u32::from(p)).sum();
        let answered = self.rows.iter().any(|r| r.players.is_some());
        let counters = (if answered { players.to_string() } else { String::new() }, self.rows.len().to_string());
        let unknown = || tx::get("servers.unknown").to_string();
        let rows: Vec<PanelRow> = self
            .rows
            .iter()
            .map(|r| PanelRow {
                cells: [
                    r.name.clone().unwrap_or_else(|| r.shown.clone()),
                    Self::mark_word(&r.mark).to_string(),
                    r.players.map_or_else(unknown, players_word),
                    r.ping_ms.map_or_else(unknown, |ms| format!("{ms}ms")),
                    if r.name.is_some() { r.shown.clone() } else { String::new() },
                ],
                lock: None,
            })
            .collect();
        let empty: [String; 2] = match &self.notice {
            Some(n) => [n.clone(), String::new()],
            None => [tx::get("servers.empty.1").to_string(), tx::get("servers.empty.2").to_string()],
        };
        let mut labels: [Option<String>; 4] = [None, None, None, None];
        for (i, key) in [(0, "servers.add"), (1, "servers.remove"), (3, "servers.connect")] {
            labels[i] = Some(tx::get(key).to_string());
        }
        // The package's header words (Type, Racers, Course, Ping) are PANEL_HEADERS in the same order; the rest of
        // HEADERS (the "Games Running:" label) is a plain text.
        let word = |i: usize| Some(tx::get(HEADERS[i].1).to_string());
        let view = PanelView {
            title,
            counters,
            labels,
            headers: [word(0), word(1), word(2), word(3)],
            rows: &rows,
            texts: HEADERS[4..].iter().map(|(h, k)| (*h, tx::get(k).to_string())).collect(),
            empty,
        };
        panel_quads(assets, &self.panel, &view, self.opened, now)
    }
}

/// The lobby's column headers (static text objects of the package: Type 0x5B80B337, Racers 0x8E3E2242, Course 0xAAA423AB, Ping
/// 0x17C1230A, the "Games Running:" label 0xC0224764; **observed** by listing the package's text objects) and the words they
/// carry here. NAME and "Players Online:" stay: the first column is the name, the counter sums the players that answered.
pub const HEADERS: &[(u32, &str)] = &[
    (0x5B80_B337, "servers.col_version"),
    (0x8E3E_2242, "servers.col_players"),
    (0xAAA4_23AB, "servers.col_address"),
    (0x17C1_230A, "servers.col_ping"),
    (0xC022_4764, "servers.listed"),
];

/// The Players column: how many are on the server now. Its limit is no size of a game or of a world to join (a server
/// counts the seats of all its worlds and games together), so it is named only once it is reached.
fn players_word((now, most): (u16, u16)) -> String {
    if now >= most { format!("{now} (full)") } else { now.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(n: usize) -> Vec<ServerRow> {
        (0..n).map(|i| ServerRow::new(format!("10.0.0.{i}:27040"))).collect()
    }

    #[test]
    fn keys_reach_every_button_and_row() {
        let mut s = Servers::new(0.0, Vec::new());
        assert_eq!(s.panel.focus, ServersFocus::Button(0), "an empty list starts on Add server");
        assert_eq!(s.key(Key::Accept, 1.0), Some(ServersAction::Add));
        assert_eq!(s.key(Key::Down, 1.0), None);
        assert_eq!(s.panel.focus, ServersFocus::Button(0), "an empty list takes no focus");
        s.key(Key::Right, 1.0);
        assert_eq!(s.key(Key::Accept, 1.0), Some(ServersAction::Remove(None)));
        s.key(Key::Right, 1.0);
        assert_eq!(s.key(Key::Accept, 1.0), Some(ServersAction::Refresh));
        s.key(Key::Right, 1.0);
        s.key(Key::Right, 1.0);
        assert_eq!(s.key(Key::Accept, 1.0), Some(ServersAction::Connect(None)));
        s.set_rows(rows(20));
        s.key(Key::Down, 2.0);
        for _ in 0..19 {
            s.key(Key::Down, 2.0);
        }
        assert_eq!((s.panel.selected, s.panel.top), (19, 5));
        assert_eq!(s.key(Key::Accept, 2.0), Some(ServersAction::Connect(Some(19))));
        s.key(Key::LTrigger, 2.0);
        s.key(Key::LTrigger, 2.0);
        s.key(Key::Up, 2.0);
        assert_eq!(s.panel.focus, ServersFocus::Button(3));
        s.key(Key::Left, 2.0);
        s.key(Key::Left, 2.0);
        assert_eq!(s.key(Key::Accept, 2.0), Some(ServersAction::Remove(Some(0))));
        assert_eq!(s.key(Key::Back, 3.0), Some(ServersAction::Back));
    }

    #[test]
    fn a_listed_server_starts_on_connect_and_removal_keeps_the_selection_inside() {
        let mut s = Servers::new(0.0, rows(3));
        assert_eq!(s.panel.focus, ServersFocus::Button(3));
        s.key(Key::Down, 0.0);
        s.key(Key::Down, 0.0);
        s.key(Key::Down, 0.0);
        assert_eq!(s.panel.selected, 2);
        s.set_rows(rows(1));
        assert_eq!(s.panel.selected, 0);
        s.set_rows(Vec::new());
        assert_eq!(s.panel.focus, ServersFocus::Button(0));
        assert!(!s.hover_row(0, 0.0));
    }

    /// The Version column tells the four apart: not asked, being asked, no answer, and the answer.
    #[test]
    fn a_row_says_that_it_is_asked_and_that_no_answer_came() {
        let mut s = Servers::new(0.0, rows(2));
        assert_eq!(Servers::mark_word(&s.rows[0].mark), "-");
        s.answered("10.0.0.0:27040", None, Some((1, 8)), Some(4), Mark::Fits);
        s.asking();
        assert!(s.rows.iter().all(|r| r.mark == Mark::Asking && r.players.is_none() && r.ping_ms.is_none()));
        assert_eq!(Servers::mark_word(&s.rows[0].mark), "Asking ...");
        s.answered("10.0.0.1:27040", None, None, None, Mark::NoAnswer("No answer from 10.0.0.1:27040.".into()));
        assert_eq!(Servers::mark_word(&s.rows[1].mark), "No answer");
    }

    #[test]
    fn the_players_column_counts_players_and_names_only_a_full_server() {
        assert_eq!(players_word((0, 320)), "0");
        assert_eq!(players_word((12, 320)), "12");
        assert_eq!(players_word((64, 64)), "64 (full)");
    }

    #[test]
    fn answers_land_on_their_row_only() {
        let mut s = Servers::new(0.0, rows(2));
        s.answered("10.0.0.1:27040", Some("Night".into()), Some((3, 16)), Some(12), Mark::Fits);
        s.answered("9.9.9.9:1", None, None, None, Mark::Fits);
        assert_eq!(s.rows[0].mark, Mark::Unknown);
        assert_eq!(s.rows[1].players, Some((3, 16)));
    }
}
