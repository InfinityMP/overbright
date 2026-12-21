//! The list-and-panel component of the lobby look (#773): the rows, the four buttons above them, the scroll bar and the
//! two counters of PC_OL_Lobby (the package the LAN tab's lobby and the Servers screen draw), as one piece with its own
//! focus, selection, scrolling, keys and mouse hooks, and one function that draws it.
//!
//! The Server Lobby (`server_lobby.rs`) is built on it. The LAN lobby (`lan_lobby.rs`) and the Servers screen
//! (`servers.rs`) keep their own copies of the same logic from before this existed; #777 puts the LAN tab on this
//! component, which is a change of their fields and of the call in `quads` (the rows become [`PanelRow`]s, the headers
//! and counters a [`PanelView`]), nothing in the package or the look.
//!
//! **Traced** (SPEED2.EXE, see `lan_lobby.rs`): fifteen row slots with five fields each, the band, the lock, the four
//! buttons, the scroll bar. **Inferred**: the focus look and the keys (Left / Right along the buttons, Down into the
//! list, Up from its first row back to a button) are the LAN lobby's.

use super::lan_lobby::{LOBBY_BUTTONS, LOBBY_LABELS, LOBBY_PACKAGE, LOBBY_ROWS, lobby_band, lobby_field};
use super::*;

/// "Players Online:" and "Games Created:" counters of the package.
const COUNTER_PLAYERS: u32 = 0x0405_9A9C;
const COUNTER_GAMES: u32 = 0x154D_771C;
/// The column headers of the package (Type, Racers, Course, Ping), in field order after the name.
pub const PANEL_HEADERS: [u32; 4] = [0x5B80_B337, 0x8E3E_2242, 0xAAA4_23AB, 0x17C1_230A];
/// The sort-arrow images (`U2_PC_LIST_ARROW`) of PC_OL_Lobby by the header they sit beside: NAME, Racers, Course,
/// Connection (read off the package at runtime with `FENG_DEBUG`; the Type column has none, so index 0 is NAME's).
const SORT_ARROWS: [u32; 4] = [0x31E6_2B1A, 0xBBB3_F6AC, 0x9979_A2D5, 0x3EF6_6D74];
const BUTTONS: usize = 4;

/// What the focus is on: one of the four buttons, or the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelFocus {
    Button(usize),
    List,
}

/// What a key asked for beyond moving the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelKey {
    /// Accept on a button.
    Button(usize),
    /// Accept on a row (the selected one).
    Row(usize),
    Back,
}

/// The focus, selection and window of one list with four buttons above it.
#[derive(Clone, Debug)]
pub struct ListPanel {
    pub focus: PanelFocus,
    /// When the focus last moved (ms, the screens' clock): the focused button's pulse runs from then.
    pub focus_since: f32,
    pub selected: usize,
    /// The first visible row.
    pub top: usize,
    /// The button Up from the first row goes to.
    pub up_to: usize,
    /// The focus has been on a row of the list since it was last shown or emptied (the player chose a row).
    pub visited: bool,
}

impl ListPanel {
    pub fn new(first: usize, up_to: usize, now: f32) -> ListPanel {
        ListPanel { focus: PanelFocus::Button(first.min(BUTTONS - 1)), focus_since: now, selected: 0, top: 0, up_to: up_to.min(BUTTONS - 1), visited: false }
    }

    /// The list changed to `len` rows: the selection stays inside it, an empty list gives the focus back.
    pub fn resize(&mut self, len: usize) {
        self.selected = self.selected.min(len.saturating_sub(1));
        if len == 0 {
            self.visited = false;
            if self.focus == PanelFocus::List {
                self.focus = PanelFocus::Button(self.up_to);
            }
        }
        self.scroll(len);
    }

    /// Back to the top (another list is shown).
    pub fn reset(&mut self, len: usize) {
        self.visited = false;
        self.selected = 0;
        self.top = 0;
        self.resize(len);
    }

    fn scroll(&mut self, len: usize) {
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + LOBBY_ROWS {
            self.top = self.selected + 1 - LOBBY_ROWS;
        }
        self.top = self.top.min(len.saturating_sub(LOBBY_ROWS));
    }

    fn set_focus(&mut self, f: PanelFocus, now: f32) {
        if f == PanelFocus::List {
            self.visited = true;
        }
        if self.focus != f {
            self.focus = f;
            self.focus_since = now;
        }
    }

    /// The mouse over a button: it takes the focus.
    pub fn hover_button(&mut self, i: usize, now: f32) {
        self.set_focus(PanelFocus::Button(i.min(BUTTONS - 1)), now);
    }

    /// The mouse over a visible row (0-based on screen): selected; false when no row is there.
    pub fn hover_row(&mut self, visible: usize, len: usize, now: f32) -> bool {
        let row = self.top + visible;
        if row >= len {
            return false;
        }
        self.selected = row;
        self.set_focus(PanelFocus::List, now);
        true
    }

    /// The wheel or the bar's arrows: one row up or down (the list takes the focus).
    pub fn step(&mut self, down: bool, len: usize, now: f32) {
        if len == 0 {
            return;
        }
        self.selected = if down { (self.selected + 1).min(len - 1) } else { self.selected.saturating_sub(1) };
        self.set_focus(PanelFocus::List, now);
        self.scroll(len);
    }

    /// A key over a list of `len` rows. `Some` when it pressed a button, took a row or left.
    pub fn key(&mut self, key: Key, len: usize, now: f32) -> Option<PanelKey> {
        match (self.focus, key) {
            (_, Key::Back) => return Some(PanelKey::Back),
            (PanelFocus::Button(i), Key::Left) => self.set_focus(PanelFocus::Button(i.saturating_sub(1)), now),
            (PanelFocus::Button(i), Key::Right) => self.set_focus(PanelFocus::Button((i + 1).min(BUTTONS - 1)), now),
            (PanelFocus::Button(_), Key::Down) if len > 0 => self.set_focus(PanelFocus::List, now),
            (PanelFocus::Button(i), Key::Accept) => return Some(PanelKey::Button(i)),
            (PanelFocus::List, Key::Up) if self.selected == 0 => self.set_focus(PanelFocus::Button(self.up_to), now),
            (PanelFocus::List, Key::Up) => self.step(false, len, now),
            (PanelFocus::List, Key::Down) => self.step(true, len, now),
            (PanelFocus::List, Key::LTrigger) => {
                self.selected = self.selected.saturating_sub(LOBBY_ROWS);
                self.scroll(len);
            }
            (PanelFocus::List, Key::RTrigger) => {
                self.selected = (self.selected + LOBBY_ROWS).min(len.saturating_sub(1));
                self.scroll(len);
            }
            (PanelFocus::List, Key::Accept) if len > 0 => return Some(PanelKey::Row(self.selected)),
            _ => {}
        }
        None
    }
}

/// One row: the five fields (name, then the package's Type, Racers, Ping and Course fields, in that order) and the lock.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelRow {
    /// name, type, racers, ping, course.
    pub cells: [String; 5],
    /// `Some(true)` locked, `Some(false)` unlocked, `None` no lock drawn.
    pub lock: Option<bool>,
}

/// Everything a drawing of the panel needs besides the panel itself.
pub struct PanelView<'a> {
    pub title: &'a str,
    /// The two counters (empty: blank).
    pub counters: (String, String),
    /// Button labels; `None` keeps the package's.
    pub labels: [Option<String>; 4],
    /// Column header words ([`PANEL_HEADERS`]); `None` keeps the package's (the game's language), `Some("")` blanks one.
    pub headers: [Option<String>; 4],
    pub rows: &'a [PanelRow],
    /// Other static texts of the package to set (the "Games Running:" label of the Servers screen).
    pub texts: Vec<(u32, String)>,
    /// What an empty list says in its first two rows.
    pub empty: [String; 2],
}

/// Draws the panel in the lobby's package.
pub fn panel_quads(assets: &Assets, panel: &ListPanel, view: &PanelView, opened: f32, now: f32) -> Vec<Quad> {
    let Some(package) = assets.package(LOBBY_PACKAGE) else { return Vec::new() };
    let mut state = ScreenState::default();
    footer(&mut state, package, "Select");
    let t = now - opened;
    state.text.insert(0x42AD_B44C, view.title.to_string());
    state.text.insert(COUNTER_PLAYERS, view.counters.0.clone());
    state.text.insert(COUNTER_GAMES, view.counters.1.clone());
    for (i, l) in view.labels.iter().enumerate() {
        if let Some(l) = l {
            state.text.insert(LOBBY_LABELS[i], l.clone());
        }
    }
    // A header left blank carries no sort arrow either (the package's own arrows are image objects beside NAME, Racers,
    // Course and Connection; Type has none).
    for (i, (h, w)) in PANEL_HEADERS.iter().zip(&view.headers).enumerate() {
        if let Some(w) = w {
            state.text.insert(*h, w.clone());
            if w.is_empty() && i > 0 {
                state.hidden.insert(SORT_ARROWS[i]);
            }
        }
    }
    for (h, w) in &view.texts {
        state.text.insert(*h, w.clone());
    }
    state.chained.extend([0xE0AF_7B8D, 0xE0AF_7B8E, 0xE0AF_7B8F, 0xE0AF_7B90]);
    if let PanelFocus::Button(i) = panel.focus {
        state.scripts.insert(LOBBY_BUTTONS[i], (INIT_PULSE, panel.focus_since - opened));
        state.run(LOBBY_LABELS[i], "Highlight", panel.focus_since - opened);
    }
    for n in 0..LOBBY_ROWS {
        let lock = fe_hash(&format!("Lock_Icon_{}", n + 1));
        state.hidden.insert(fe_hash(&format!("U2_mini_icon_{}", n + 1)));
        state.chained.insert(lobby_band(n));
        let fields = ["text", "type", "racers", "ping", "course"].map(|f| lobby_field(f, n));
        match view.rows.get(panel.top + n) {
            Some(r) => {
                for (f, c) in fields.iter().zip(&r.cells) {
                    state.text.insert(*f, c.clone());
                }
                match r.lock {
                    Some(l) => state.played.push((lock, fe_hash(if l { "locked" } else { "unlocked" }), 0.0)),
                    None => {
                        state.hidden.insert(lock);
                    }
                }
            }
            None => {
                for f in fields {
                    state.text.insert(f, String::new());
                }
                state.hidden.insert(lock);
            }
        }
    }
    if view.rows.is_empty() {
        for (n, line) in view.empty.iter().enumerate() {
            state.text.insert(lobby_field("text", n), line.clone());
        }
    } else if (panel.top..panel.top + LOBBY_ROWS).contains(&panel.selected) {
        let v = panel.selected - panel.top;
        state.run(lobby_band(v), "Highlight", 0.0);
        state.run(lobby_field("text", v), "Highlight", 0.0);
    }
    scroll_bar_at(&mut state, package, "ScrollBar", false, LOBBY_ROWS, view.rows.len(), panel.selected + 1);
    layout(assets, package, &state, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_reach_every_button_and_row() {
        let mut p = ListPanel::new(0, 1, 0.0);
        assert_eq!(p.key(Key::Accept, 0, 1.0), Some(PanelKey::Button(0)));
        assert_eq!(p.key(Key::Down, 0, 1.0), None);
        assert_eq!(p.focus, PanelFocus::Button(0), "an empty list takes no focus");
        for i in 1..4 {
            p.key(Key::Right, 0, 1.0);
            assert_eq!(p.key(Key::Accept, 0, 1.0), Some(PanelKey::Button(i)));
        }
        p.key(Key::Right, 20, 1.0);
        assert_eq!(p.focus, PanelFocus::Button(3), "the strip stops at its end");
        p.key(Key::Down, 20, 2.0);
        for _ in 0..19 {
            p.key(Key::Down, 20, 2.0);
        }
        assert_eq!((p.selected, p.top), (19, 5), "the window follows the selection");
        assert_eq!(p.key(Key::Accept, 20, 2.0), Some(PanelKey::Row(19)));
        p.key(Key::LTrigger, 20, 2.0);
        p.key(Key::LTrigger, 20, 2.0);
        assert_eq!(p.selected, 0);
        p.key(Key::Up, 20, 2.0);
        assert_eq!(p.focus, PanelFocus::Button(1), "up from the first row: the chosen button");
        assert_eq!(p.key(Key::Back, 20, 3.0), Some(PanelKey::Back));
    }

    #[test]
    fn a_shorter_list_keeps_the_selection_in_it() {
        let mut p = ListPanel::new(0, 1, 0.0);
        p.key(Key::Down, 20, 0.0);
        p.focus = PanelFocus::List;
        for _ in 0..19 {
            p.step(true, 20, 0.0);
        }
        p.resize(3);
        assert_eq!((p.selected, p.top), (2, 0));
        p.resize(0);
        assert_eq!(p.focus, PanelFocus::Button(1));
        assert!(!p.hover_row(0, 0, 0.0), "no row under the mouse");
        p.step(true, 0, 0.0);
    }
}
