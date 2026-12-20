//! The Time Trials board (#734): a trial's best verified times, one row each (place, name, how the run was checked and
//! its time), in the post-race results screen (UI_PostRaceResults): the game's own table of places, names and times with
//! its column headings and the highlighted row. A clone extra: the original has no online boards; the screen borrows
//! the look. The results screen shows six rows, so a longer board scrolls (a sticky window, no wrap) and the title
//! says which rows are up; the selected row is the highlighted one.

use super::*;

/// What a key did on the board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardKey {
    /// Accept on a row: its ghost.
    Pick(usize),
    /// Back: out of the board.
    Back,
}

/// A board row as drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardText {
    pub place: String,
    /// The name, with `(you)` after the player's own.
    pub name: String,
    /// How the server checked the run ("verified", "witnessed").
    pub checked: String,
    pub time: String,
}

/// Which of the original's screens draws the board.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BoardLook {
    /// The post-race results table (Quick Race's Time Trials, #734).
    #[default]
    Results,
    /// The Online tab's rankings screen (UI_OLRankings_Overall, #780), with the label that says the board is this
    /// server's only.
    Rankings,
}

#[derive(Clone, Debug)]
pub struct TrialBoard {
    pub look: BoardLook,
    /// The line under the table (the rankings look): what the board is and is not.
    pub label: String,
    /// The trial's title.
    pub title: String,
    pub rows: Vec<BoardText>,
    pub selected: usize,
    /// The window's top row.
    pub top: usize,
    pub opened: f32,
}

impl TrialBoard {
    /// The rows visible at once (the results screen's six).
    pub const ROWS: usize = 6;
    /// The rankings screen's ten rows (RANK_TEXT_1..10).
    pub const RANKING_ROWS: usize = 10;

    /// The rows the table shows at once.
    pub fn window(&self) -> usize {
        match self.look {
            BoardLook::Results => Self::ROWS,
            BoardLook::Rankings => Self::RANKING_ROWS,
        }
    }

    /// The board in the Online tab's rankings look, with its label.
    pub fn rankings(mut self, label: String) -> TrialBoard {
        self.look = BoardLook::Rankings;
        self.label = label;
        self.top = 0;
        self.scroll();
        self
    }

    /// The board with `selected` (the player's own row, say) in the window.
    pub fn new(title: String, rows: Vec<BoardText>, selected: usize, now: f32) -> TrialBoard {
        let selected = selected.min(rows.len().saturating_sub(1));
        let mut b = TrialBoard { look: BoardLook::Results, label: String::new(), title, rows, selected, top: 0, opened: now };
        b.scroll();
        b
    }

    /// The window follows the selection: it moves one row only when the selection leaves it.
    fn scroll(&mut self) {
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + self.window() {
            self.top = self.selected + 1 - self.window();
        }
    }

    /// Selects `row` (the mouse); false when there is no such row.
    pub fn select(&mut self, row: usize) -> bool {
        if row >= self.rows.len() {
            return false;
        }
        self.selected = row;
        self.scroll();
        true
    }

    /// Up / Down step a row, the shoulders a page; no wrap. Accept picks the row, Back leaves.
    pub fn key(&mut self, key: Key) -> Option<BoardKey> {
        let last = self.rows.len().saturating_sub(1);
        match key {
            Key::Up => self.selected = self.selected.saturating_sub(1),
            Key::Down => self.selected = (self.selected + 1).min(last),
            Key::LTrigger => self.selected = self.selected.saturating_sub(self.window()),
            Key::RTrigger => self.selected = (self.selected + self.window()).min(last),
            Key::Accept if !self.rows.is_empty() && self.look == BoardLook::Results => {
                return Some(BoardKey::Pick(self.selected));
            }
            Key::Back => return Some(BoardKey::Back),
            _ => {}
        }
        self.scroll();
        None
    }

    /// The title, with the rows up when the board is longer than the window.
    pub fn heading(&self) -> String {
        let n = self.rows.len();
        if n <= self.window() {
            return self.title.clone();
        }
        format!("{}  ({}-{} of {n})", self.title, self.top + 1, (self.top + self.window()).min(n))
    }

    pub fn quads(&self, assets: &Assets, now: f32) -> Vec<Quad> {
        if self.look == BoardLook::Rankings {
            return self.ranking_quads(assets, now);
        }
        let Some(package) = assets.package("UI_PostRaceResults") else { return Vec::new() };
        let mut state = ScreenState::default();
        footer(&mut state, package, "Select");
        // The screen's title (the string authored "Event Results").
        for o in package.objects.iter().filter(|o| o.text.trim() == "Event Results") {
            state.text.insert(o.hash, self.heading());
        }
        let label = |h: u32, fallback: &str| assets.strings.get(h).unwrap_or(fallback).to_string();
        // The columns: the results' Name, Car (here how the run was checked) and Finish Time.
        state.text.insert(fe_hash("HEADER_TEXT_2"), "Checked".to_string());
        state.text.insert(fe_ids::HEADER_TEXT_3, label(0xC97A_2D22, "Finish Time"));
        for n in 1..=Self::ROWS {
            let field = |f: &str| fe_hash(&format!("{f}_DATA_{n}"));
            match self.rows.get(self.top + n - 1) {
                Some(r) => {
                    state.text.insert(field("RANKING"), r.place.clone());
                    state.shown.insert(field("RANKING"));
                    state.text.insert(field("PLAYER"), r.name.clone());
                    state.text.insert(field("CAR"), r.checked.clone());
                    state.text.insert(field("TIME"), r.time.clone());
                }
                None => {
                    for f in ["RANKING", "PLAYER", "CAR", "TIME", "PLAYER_POINT"] {
                        state.hidden.insert(field(f));
                    }
                }
            }
        }
        // As the results screen draws its own row: the backings start hidden and the highlight shows one.
        state.chained.extend((0..Self::ROWS as u32).map(|n| 0x949F_4946u32 + n));
        if (self.top..self.top + Self::ROWS).contains(&self.selected) {
            state.run(fe_hash(&format!("RANKING_DATA_{}", self.selected - self.top + 1)), "HIGHLIGHT", 0.0);
        }
        state.hidden.insert(0x9B8C_9D7A);
        state.hidden.insert(0xC18C_12FD);
        state.hidden.insert(fe_hash("OverTime"));
        state.hidden.insert(0x1F10_5857);
        state.chained.insert(0x8D7E_0C53);
        layout(assets, package, &state, now - self.opened)
    }
}
