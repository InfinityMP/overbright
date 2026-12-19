//! A list in the original's LAN server screen (UI_PC_LAN_ServerSelect): a title, a heading, and up to fifteen rows of a
//! text and a short word on the right. The LAN screen itself stays empty (`lan_servers_quads`); Infinity's lobbies,
//! friends and records fill this one (docs/playing/infinity.md). A longer list scrolls as the Time Trials board does.
use super::*;

const PACKAGE: &str = "UI_PC_LAN_ServerSelect";

/// What a key did on the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKey {
    Pick(usize),
    Back,
}

#[derive(Clone, Debug)]
pub struct ServerList {
    pub title: String,
    pub heading: String,
    /// The columns' names.
    pub columns: [String; 2],
    pub rows: Vec<[String; 2]>,
    pub selected: usize,
    /// The window's top row.
    pub top: usize,
    pub opened: f32,
}

impl ServerList {
    pub const ROWS: usize = 15;

    /// Puts new rows in, with `selected` in the window.
    pub fn fill(&mut self, rows: Vec<[String; 2]>, selected: usize) {
        self.rows = rows;
        self.selected = selected.min(self.rows.len().saturating_sub(1));
        self.top = self.top.min(self.rows.len().saturating_sub(Self::ROWS));
        self.scroll();
    }

    fn scroll(&mut self) {
        self.top = self.top.min(self.selected).max((self.selected + 1).saturating_sub(Self::ROWS));
    }

    /// Up / Down step a row, the shoulders a page; no wrap.
    pub fn key(&mut self, key: Key) -> Option<ListKey> {
        let last = self.rows.len().saturating_sub(1);
        match key {
            Key::Up => self.selected = self.selected.saturating_sub(1),
            Key::Down => self.selected = (self.selected + 1).min(last),
            Key::LTrigger => self.selected = self.selected.saturating_sub(Self::ROWS),
            Key::RTrigger => self.selected = (self.selected + Self::ROWS).min(last),
            Key::Accept if !self.rows.is_empty() => return Some(ListKey::Pick(self.selected)),
            Key::Back => return Some(ListKey::Back),
            _ => {}
        }
        self.scroll();
        None
    }

    /// The row drawn at window row `n` (from 0): its objects' names, for the mouse.
    pub fn objects(n: usize) -> [u32; 3] {
        ["scroll_text_", "scroll_racers_", "High_Light_"].map(|o| fe_hash(&format!("{o}{}", n + 1)))
    }

    pub fn quads(&self, assets: &Assets, now: f32) -> Vec<Quad> {
        let Some(package) = assets.package(PACKAGE) else { return Vec::new() };
        let mut state = ScreenState::default();
        footer(&mut state, package, "Select");
        // The authored words of the screen's four labels.
        for o in &package.objects {
            let word = match o.text.trim() {
                "LAN" => &self.title,
                "LAN Server Select" => &self.heading,
                "NAME" | "Name" => &self.columns[0],
                "Racers" | "RACERS" => &self.columns[1],
                _ => continue,
            };
            state.text.insert(o.hash, word.clone());
        }
        for n in 0..Self::ROWS {
            let [text, side, band] = Self::objects(n);
            match self.rows.get(self.top + n) {
                Some(r) => {
                    state.text.insert(text, r[0].clone());
                    state.text.insert(side, r[1].clone());
                }
                None => {
                    state.hidden.insert(text);
                    state.hidden.insert(side);
                }
            }
            if self.top + n != self.selected || self.rows.is_empty() {
                state.hidden.insert(band);
            } else {
                for o in [text, side, band] {
                    state.run(o, "Highlight", 0.0);
                }
            }
        }
        scroll_bar_at(&mut state, package, "ScrollBar", false, Self::ROWS, self.rows.len(), self.top + 1);
        layout(assets, package, &state, now - self.opened)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_follows_the_selection() {
        let mut l = ServerList {
            title: String::new(),
            heading: String::new(),
            columns: Default::default(),
            rows: Vec::new(),
            selected: 0,
            top: 0,
            opened: 0.0,
        };
        assert_eq!(l.key(Key::Accept), None);
        let rows = |n: usize| (0..n).map(|i| [i.to_string(), String::new()]).collect::<Vec<_>>();
        l.fill(rows(40), 0);
        l.key(Key::RTrigger);
        assert_eq!((l.selected, l.top), (15, 1));
        l.key(Key::Up);
        assert_eq!((l.selected, l.top, l.key(Key::Accept)), (14, 1, Some(ListKey::Pick(14))));
        l.fill(rows(3), 14);
        assert_eq!((l.selected, l.top), (2, 0));
    }
}
