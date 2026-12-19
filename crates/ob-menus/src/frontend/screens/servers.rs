//! The Servers screen (#766): the player's own list of online servers, in the list look of the original's lobby
//! (PC_OL_Lobby, the same package the LAN tab's lobby uses): fifteen rows, a scroll bar and four buttons, here
//! **Add server**, **Remove**, **Refresh** and **Connect**.
//!
//! The columns reuse the lobby's fields: NAME (the server's own name once it answered, else its address), Type
//! (the version mark), Racers (players n/max), Course (the address) and Connection (the answer time). The package's
//! header words are changed to match. **Inferred**: which field carries which column; the original has no server
//! list of this kind (its account login points at a service that is gone).
//!
//! Nothing here opens a socket or reads a file: the game fills the rows and acts on what a key or click asked for.

use super::lan_lobby::{LOBBY_BUTTONS, LOBBY_LABELS, LOBBY_PACKAGE, LOBBY_ROWS, lobby_band, lobby_field};
use super::*;
use crate::frontend::online_text as tx;

/// What Refresh found out about a row (the answer to the one question it asks).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Not asked yet (Refresh was not pressed since the list was opened).
    Unknown,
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
        ServerRow { addr: addr.into(), name: None, players: None, ping_ms: None, mark: Mark::Unknown, cert: None }
    }
}

/// What the focus is on: one of the four buttons, or the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServersFocus {
    Button(usize),
    List,
}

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
    pub focus: ServersFocus,
    pub focus_since: f32,
    pub selected: usize,
    pub top: usize,
    /// A Refresh is running.
    pub refreshing: bool,
    /// A word for the player, shown in the empty list's place.
    pub notice: Option<String>,
}

impl Servers {
    /// The list as the player left it: the focus on Add server (or Connect when servers are listed).
    pub fn new(now: f32, rows: Vec<ServerRow>) -> Servers {
        let focus = ServersFocus::Button(if rows.is_empty() { 0 } else { 3 });
        Servers { opened: now, rows, focus, focus_since: now, selected: 0, top: 0, refreshing: false, notice: None }
    }

    /// The list after an add or remove: the selection stays inside it.
    pub fn set_rows(&mut self, rows: Vec<ServerRow>) {
        self.rows = rows;
        self.selected = self.selected.min(self.rows.len().saturating_sub(1));
        if self.rows.is_empty() && self.focus == ServersFocus::List {
            self.focus = ServersFocus::Button(0);
        }
        self.scroll();
    }

    /// Puts the selection on `addr` (the server just added).
    pub fn select_addr(&mut self, addr: &str) {
        if let Some(i) = self.rows.iter().position(|r| r.addr == addr) {
            self.selected = i;
            self.scroll();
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

    fn scroll(&mut self) {
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + LOBBY_ROWS {
            self.top = self.selected + 1 - LOBBY_ROWS;
        }
        self.top = self.top.min(self.rows.len().saturating_sub(LOBBY_ROWS));
    }

    fn set_focus(&mut self, f: ServersFocus, now: f32) {
        if self.focus != f {
            self.focus = f;
            self.focus_since = now;
        }
    }

    pub fn hover_button(&mut self, i: usize, now: f32) {
        self.set_focus(ServersFocus::Button(i.min(3)), now);
    }

    /// The mouse over a visible row: it is selected; false when no server is there.
    pub fn hover_row(&mut self, visible: usize, now: f32) -> bool {
        let row = self.top + visible;
        if row >= self.rows.len() {
            return false;
        }
        self.selected = row;
        self.set_focus(ServersFocus::List, now);
        true
    }

    pub fn step(&mut self, down: bool, now: f32) {
        if self.rows.is_empty() {
            return;
        }
        self.selected = if down { (self.selected + 1).min(self.rows.len() - 1) } else { self.selected.saturating_sub(1) };
        self.set_focus(ServersFocus::List, now);
        self.scroll();
    }

    /// The selected row, when the list has one.
    pub fn current(&self) -> Option<&ServerRow> {
        self.rows.get(self.selected)
    }

    /// Keys as on the lobby: Left / Right along the buttons, Down into the list, Up from its first row back to the
    /// buttons; Accept presses the focused button or connects to the selected row; Back leaves.
    pub fn key(&mut self, key: Key, now: f32) -> Option<ServersAction> {
        let sel = (!self.rows.is_empty()).then_some(self.selected);
        match (self.focus, key) {
            (_, Key::Back) => return Some(ServersAction::Back),
            (ServersFocus::Button(i), Key::Left) => self.set_focus(ServersFocus::Button(i.saturating_sub(1)), now),
            (ServersFocus::Button(i), Key::Right) => self.set_focus(ServersFocus::Button((i + 1).min(3)), now),
            (ServersFocus::Button(_), Key::Down) if !self.rows.is_empty() => self.set_focus(ServersFocus::List, now),
            (ServersFocus::Button(i), Key::Accept) => {
                return Some(match i {
                    0 => ServersAction::Add,
                    1 => ServersAction::Remove(sel),
                    2 => ServersAction::Refresh,
                    _ => ServersAction::Connect(sel),
                });
            }
            (ServersFocus::List, Key::Up) if self.selected == 0 => self.set_focus(ServersFocus::Button(3), now),
            (ServersFocus::List, Key::Up) => self.step(false, now),
            (ServersFocus::List, Key::Down) => self.step(true, now),
            (ServersFocus::List, Key::LTrigger) => {
                self.selected = self.selected.saturating_sub(LOBBY_ROWS);
                self.scroll();
            }
            (ServersFocus::List, Key::RTrigger) => {
                self.selected = (self.selected + LOBBY_ROWS).min(self.rows.len().saturating_sub(1));
                self.scroll();
            }
            (ServersFocus::List, Key::Accept) if sel.is_some() => return Some(ServersAction::Connect(sel)),
            _ => {}
        }
        None
    }

    /// The version mark's short word (the long words come with a refused Connect).
    fn mark_word(m: &Mark) -> &'static str {
        match m {
            Mark::Unknown | Mark::NoAnswer(_) => tx::get("servers.mark_none"),
            Mark::Fits => tx::get("servers.mark_ok"),
            Mark::Other(_) => tx::get("servers.mark_other"),
        }
    }

    pub fn quads(&self, assets: &Assets, title: &str, now: f32) -> Vec<Quad> {
        let Some(package) = assets.package(LOBBY_PACKAGE) else { return Vec::new() };
        let mut state = ScreenState::default();
        footer(&mut state, package, "Select");
        let t = now - self.opened;
        state.text.insert(0x42AD_B44C, title.to_string());
        // The lobby's two counters (players online, games created): servers listed, players on the ones that answered.
        let players: u32 = self.rows.iter().filter_map(|r| r.players).map(|(p, _)| u32::from(p)).sum();
        let answered = self.rows.iter().any(|r| r.players.is_some());
        state.text.insert(0x0405_9A9C, if answered { players.to_string() } else { String::new() });
        state.text.insert(0x154D_771C, self.rows.len().to_string());
        for (i, key) in [(0, "servers.add"), (1, "servers.remove"), (3, "servers.connect")] {
            state.text.insert(LOBBY_LABELS[i], tx::get(key).to_string());
        }
        for (hash, key) in HEADERS {
            state.text.insert(*hash, tx::get(key).to_string());
        }
        state.chained.extend([0xE0AF_7B8D, 0xE0AF_7B8E, 0xE0AF_7B8F, 0xE0AF_7B90]);
        if let ServersFocus::Button(i) = self.focus {
            state.scripts.insert(LOBBY_BUTTONS[i], (INIT_PULSE, self.focus_since - self.opened));
            state.run(LOBBY_LABELS[i], "Highlight", self.focus_since - self.opened);
        }
        for n in 0..LOBBY_ROWS {
            let lock = fe_hash(&format!("Lock_Icon_{}", n + 1));
            state.hidden.insert(fe_hash(&format!("U2_mini_icon_{}", n + 1)));
            state.hidden.insert(lock);
            state.chained.insert(lobby_band(n));
            let fields = ["text", "type", "racers", "ping", "course"].map(|f| lobby_field(f, n));
            match self.rows.get(self.top + n) {
                Some(r) => {
                    state.text.insert(fields[0], r.name.clone().unwrap_or_else(|| r.addr.clone()));
                    state.text.insert(fields[1], Self::mark_word(&r.mark).to_string());
                    state.text.insert(fields[2], r.players.map_or_else(|| tx::get("servers.unknown").to_string(), |(p, m)| format!("{p}/{m}")));
                    state.text.insert(fields[3], r.ping_ms.map_or_else(|| tx::get("servers.unknown").to_string(), |ms| format!("{ms}ms")));
                    state.text.insert(fields[4], if r.name.is_some() { r.addr.clone() } else { String::new() });
                }
                None => {
                    for f in fields {
                        state.text.insert(f, String::new());
                    }
                }
            }
        }
        if self.rows.is_empty() {
            let lines: [String; 2] = match &self.notice {
                Some(n) => [n.clone(), String::new()],
                None => [tx::get("servers.empty.1").to_string(), tx::get("servers.empty.2").to_string()],
            };
            for (n, line) in lines.into_iter().enumerate() {
                state.text.insert(lobby_field("text", n), line);
            }
        } else if (self.top..self.top + LOBBY_ROWS).contains(&self.selected) {
            let v = self.selected - self.top;
            state.run(lobby_band(v), "Highlight", 0.0);
            state.run(lobby_field("text", v), "Highlight", 0.0);
        }
        scroll_bar_at(&mut state, package, "ScrollBar", false, LOBBY_ROWS, self.rows.len(), self.selected + 1);
        layout(assets, package, &state, t)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(n: usize) -> Vec<ServerRow> {
        (0..n).map(|i| ServerRow::new(format!("10.0.0.{i}:27040"))).collect()
    }

    #[test]
    fn keys_reach_every_button_and_row() {
        let mut s = Servers::new(0.0, Vec::new());
        assert_eq!(s.focus, ServersFocus::Button(0), "an empty list starts on Add server");
        assert_eq!(s.key(Key::Accept, 1.0), Some(ServersAction::Add));
        assert_eq!(s.key(Key::Down, 1.0), None);
        assert_eq!(s.focus, ServersFocus::Button(0), "an empty list takes no focus");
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
        assert_eq!((s.selected, s.top), (19, 5));
        assert_eq!(s.key(Key::Accept, 2.0), Some(ServersAction::Connect(Some(19))));
        s.key(Key::LTrigger, 2.0);
        s.key(Key::LTrigger, 2.0);
        s.key(Key::Up, 2.0);
        assert_eq!(s.focus, ServersFocus::Button(3));
        s.key(Key::Left, 2.0);
        s.key(Key::Left, 2.0);
        assert_eq!(s.key(Key::Accept, 2.0), Some(ServersAction::Remove(Some(0))));
        assert_eq!(s.key(Key::Back, 3.0), Some(ServersAction::Back));
    }

    #[test]
    fn a_listed_server_starts_on_connect_and_removal_keeps_the_selection_inside() {
        let mut s = Servers::new(0.0, rows(3));
        assert_eq!(s.focus, ServersFocus::Button(3));
        s.key(Key::Down, 0.0);
        s.key(Key::Down, 0.0);
        s.key(Key::Down, 0.0);
        assert_eq!(s.selected, 2);
        s.set_rows(rows(1));
        assert_eq!(s.selected, 0);
        s.set_rows(Vec::new());
        assert_eq!(s.focus, ServersFocus::Button(0));
        assert!(!s.hover_row(0, 0.0));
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
