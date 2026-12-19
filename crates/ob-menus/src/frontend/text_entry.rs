//! Text entry for the front end's text boxes: what a box accepts ([`TextRules`]), what a paste leaves of the
//! clipboard's text, and the on-screen keys a pad or the mouse types with ([`OnScreenKeys`]). The original's
//! name box (MC_Main, 0x551280) takes typed letters and digits only, seven of them; its rules are
//! [`TextRules::NAME`], and the extras here (paste, on-screen keys) are opt-in, the Enhancements page's
//! On-Screen Keys and Paste (`enh.pad_text_entry`). The online screens' game name, address and join code use
//! the other rules with the same keys.

use glam::Vec2;

use super::{Assets, Place, Quad};
use super::feng::text::text_quads;

/// The characters a box takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    /// Letters and digits (the original's kind 6, 0x4FF310).
    Name,
    /// A game's name: letters, digits, space and `- _ . '`.
    Game,
    /// A host name or address with a port: letters, digits and `. : - _ [ ] %`.
    Address,
    /// A join or room code: letters, digits and the dash.
    Code,
    /// A chat line: what the native font draws (#757), never `^`.
    Chat,
}

/// What a box takes: the characters and how many.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRules {
    pub charset: Charset,
    pub max: usize,
}

impl TextRules {
    /// The native name box: seven letters and digits (0x5564A0 → 0x4FF3B0 +0x20C).
    pub const NAME: TextRules = TextRules { charset: Charset::Name, max: 7 };
    /// The online game's name (the launcher's Your name takes 24).
    pub const GAME_NAME: TextRules = TextRules { charset: Charset::Game, max: 24 };
    /// A server address, with a port.
    pub const ADDRESS: TextRules = TextRules { charset: Charset::Address, max: 64 };
    /// A join code or a room code (with its dashes).
    pub const JOIN_CODE: TextRules = TextRules { charset: Charset::Code, max: 40 };
    /// A chat line in the Game Room: up to 120 characters of what the native font draws.
    pub const CHAT: TextRules = TextRules { charset: Charset::Chat, max: 120 };

    /// Whether a typed character is taken.
    pub fn accepts(&self, c: char) -> bool {
        c.is_ascii_alphanumeric()
            || match self.charset {
                Charset::Chat => super::screens::chat_glyph(c),
                Charset::Name => false,
                Charset::Game => matches!(c, ' ' | '-' | '_' | '.' | '\''),
                Charset::Address => matches!(c, '.' | ':' | '-' | '_' | '[' | ']' | '%'),
                Charset::Code => c == '-',
            }
    }

    /// What a paste adds to a box holding `len` characters: the clipboard's first non-empty line, trimmed (a
    /// code: all of it with its spaces and line breaks dropped, as the launcher's code box reads it), the
    /// characters the box does not take dropped, and no more than the room left.
    pub fn paste(&self, text: &str, len: usize) -> String {
        let room = self.max.saturating_sub(len);
        let text = text.trim_start_matches('\u{feff}');
        let source: String = if self.charset == Charset::Code {
            text.chars().filter(|c| !c.is_whitespace()).collect()
        } else {
            text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string()
        };
        source.chars().filter(|&c| self.accepts(c)).take(room).collect()
    }
}

/// What a key of the on-screen keys does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Char(char),
    /// Upper or lower case letters.
    Shift,
    Space,
    Erase,
    /// Finish: the box is accepted as if Enter were pressed.
    Done,
}

/// The on-screen keys: a grid of letters and digits, the box's extra characters, and a row of Shift, Space (when
/// the box takes one), Erase and Done. Moved by the d-pad, the arrow keys or the mouse; a key types its character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnScreenKeys {
    rules: TextRules,
    pub upper: bool,
    /// The focused key's row and its place in the row.
    pub row: usize,
    pub col: usize,
}

/// One key as drawn: its box on the 640 × 480 canvas (pixels from the top left), its label and its action.
#[derive(Clone, Debug, PartialEq)]
pub struct KeySlot {
    pub lo: Vec2,
    pub size: Vec2,
    pub label: String,
    pub action: KeyAction,
}

/// The keys' size and spacing, and the panel's place (canvas pixels).
const KEY_W: f32 = 34.0;
const KEY_H: f32 = 24.0;
const GAP: f32 = 4.0;
const CELLS: usize = 9;
const PANEL_TOP: f32 = 250.0;
const PAD: f32 = 8.0;

impl OnScreenKeys {
    pub fn new(rules: TextRules) -> OnScreenKeys {
        // The name box's own text is upper case ("NAME", the d-pad extra's A–Z).
        OnScreenKeys { rules, upper: rules.charset == Charset::Name, row: 0, col: 0 }
    }

    /// The rows of keys: the letters and digits nine to a row, the extra characters, the actions.
    pub fn rows(&self) -> Vec<Vec<KeySlot>> {
        let letters = |c: char| if self.upper { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() };
        let mut chars: Vec<char> = ('a'..='z').map(letters).chain('0'..='9').collect();
        let extra: &str = match self.rules.charset {
            Charset::Name => "",
            Charset::Game => "-_.'",
            Charset::Address => ".:-_[]%",
            Charset::Code => "-",
            Charset::Chat => ".,!?'-",
        };
        chars.extend(extra.chars());
        let cell = KEY_W + GAP;
        let mut rows: Vec<Vec<KeySlot>> = Vec::new();
        for (i, line) in chars.chunks(CELLS).enumerate() {
            let x0 = (640.0 - (line.len() as f32 * cell - GAP)) * 0.5;
            let y = PANEL_TOP + PAD + i as f32 * (KEY_H + GAP);
            rows.push(
                line.iter()
                    .enumerate()
                    .map(|(k, &c)| KeySlot { lo: Vec2::new(x0 + k as f32 * cell, y), size: Vec2::new(KEY_W, KEY_H), label: c.to_string(), action: KeyAction::Char(c) })
                    .collect(),
            );
        }
        let mut actions = vec![(if self.upper { "abc" } else { "ABC" }, KeyAction::Shift)];
        if self.rules.accepts(' ') {
            actions.push(("Space", KeyAction::Space));
        }
        actions.push(("Erase", KeyAction::Erase));
        actions.push(("Done", KeyAction::Done));
        let w = 2.0 * KEY_W + GAP;
        let x0 = (640.0 - (actions.len() as f32 * (w + GAP) - GAP)) * 0.5;
        let y = PANEL_TOP + PAD + rows.len() as f32 * (KEY_H + GAP);
        rows.push(
            actions
                .into_iter()
                .enumerate()
                .map(|(k, (label, action))| KeySlot { lo: Vec2::new(x0 + k as f32 * (w + GAP), y), size: Vec2::new(w, KEY_H), label: label.into(), action })
                .collect(),
        );
        rows
    }

    /// The panel's box on the canvas (lo, size).
    pub fn panel(&self) -> (Vec2, Vec2) {
        let rows = self.rows().len() as f32;
        let w = CELLS as f32 * (KEY_W + GAP) - GAP + 2.0 * PAD;
        (Vec2::new((640.0 - w) * 0.5, PANEL_TOP), Vec2::new(w, rows * (KEY_H + GAP) - GAP + 2.0 * PAD))
    }

    /// The focused key's action.
    pub fn focused(&self) -> KeyAction {
        let rows = self.rows();
        let row = &rows[self.row.min(rows.len() - 1)];
        row[self.col.min(row.len() - 1)].action
    }

    /// Moves the focus one key: `dir` 0 up, 1 down, 2 left, 3 right. Left and right wrap in a row, up and down
    /// wrap through the rows and land on the key nearest across.
    pub fn step(&mut self, dir: usize) {
        let rows = self.rows();
        self.row = self.row.min(rows.len() - 1);
        self.col = self.col.min(rows[self.row].len() - 1);
        match dir {
            2 | 3 => {
                let n = rows[self.row].len();
                self.col = if dir == 2 { (self.col + n - 1) % n } else { (self.col + 1) % n };
            }
            _ => {
                let centre = |s: &KeySlot| s.lo.x + s.size.x * 0.5;
                let from = centre(&rows[self.row][self.col]);
                self.row = if dir == 0 { (self.row + rows.len() - 1) % rows.len() } else { (self.row + 1) % rows.len() };
                self.col = (0..rows[self.row].len())
                    .min_by(|&a, &b| (centre(&rows[self.row][a]) - from).abs().total_cmp(&(centre(&rows[self.row][b]) - from).abs()))
                    .unwrap_or(0);
            }
        }
    }

    /// The key under a canvas point (pixels from the top left), if any.
    pub fn key_at(&self, p: Vec2) -> Option<(usize, usize)> {
        self.rows().iter().enumerate().find_map(|(r, row)| {
            row.iter().position(|s| p.x >= s.lo.x && p.x <= s.lo.x + s.size.x && p.y >= s.lo.y && p.y <= s.lo.y + s.size.y).map(|c| (r, c))
        })
    }

    /// Whether a canvas point is on the panel.
    pub fn over(&self, p: Vec2) -> bool {
        let (lo, size) = self.panel();
        p.x >= lo.x && p.x <= lo.x + size.x && p.y >= lo.y && p.y <= lo.y + size.y
    }

    /// Presses the focused key: Shift flips the case here, the rest is the key's own.
    pub fn press(&mut self) -> KeyAction {
        let a = self.focused();
        if a == KeyAction::Shift {
            self.upper = !self.upper;
        }
        a
    }

    /// The keys as quads: a dark panel, a box a key, the focused one lit, the labels centred.
    pub fn quads(&self, assets: &Assets) -> Vec<Quad> {
        let mut out = Vec::new();
        let flat = |lo: Vec2, size: Vec2, color: [f32; 4], z: f32| Quad {
            texture: None,
            rect: [lo, lo + size],
            uv: [Vec2::ZERO, Vec2::ONE],
            color,
            z,
            angle: 0.0,
            place: Place::CENTRE,
        };
        let (plo, psize) = self.panel();
        out.push(flat(plo, psize, [0.0, 0.0, 0.0, 0.72], 3.0));
        let font = assets.fonts.values().find(|f| f.name.contains("tt21i"));
        for (r, row) in self.rows().iter().enumerate() {
            for (c, s) in row.iter().enumerate() {
                let on = r == self.row && c == self.col;
                out.push(flat(s.lo, s.size, if on { [0.95, 0.72, 0.1, 0.95] } else { [0.18, 0.2, 0.28, 0.85] }, 2.0));
                if let Some(font) = font {
                    let colour = if on { [0.0, 0.0, 0.0, 1.0] } else { [1.0, 1.0, 1.0, 1.0] };
                    // The label is centred on the key, a little above the middle of its box for the glyphs' own offset.
                    let at = s.lo + Vec2::new(s.size.x * 0.5, s.size.y * 0.5 - 7.0);
                    text_quads(assets, font, &s.label, 1, Vec2::splat(0.5), at, colour, 1.0, &mut out);
                }
            }
        }
        out
    }
}

/// A text box that is not the native name box (the online screens'): its text under its rules, with the on-screen
/// keys. The native name box (`McMain`) has its own flow and takes the same pieces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextField {
    pub rules: TextRules,
    pub text: String,
    pub keys: Option<OnScreenKeys>,
}

/// What a press on the on-screen keys did to a [`TextField`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Edited,
    /// Done: the field is accepted.
    Done,
}

impl TextField {
    pub fn new(rules: TextRules) -> TextField {
        TextField { rules, text: String::new(), keys: None }
    }

    /// A typed character; false when the box does not take it or is full.
    pub fn type_char(&mut self, c: char) -> bool {
        if c == '\u{8}' {
            return self.text.pop().is_some();
        }
        if self.rules.accepts(c) && self.text.chars().count() < self.rules.max {
            self.text.push(c);
            return true;
        }
        false
    }

    /// Ctrl+V: what the clipboard leaves is appended. Returns how many characters were added.
    pub fn paste(&mut self, clipboard: &str) -> usize {
        let add = self.rules.paste(clipboard, self.text.chars().count());
        self.text.push_str(&add);
        add.chars().count()
    }

    /// Opens or closes the on-screen keys.
    pub fn toggle_keys(&mut self) {
        self.keys = match self.keys {
            Some(_) => None,
            None => Some(OnScreenKeys::new(self.rules)),
        };
    }

    /// Presses the focused on-screen key.
    pub fn press_key(&mut self) -> Option<Pressed> {
        let action = self.keys.as_mut()?.press();
        Some(match action {
            KeyAction::Char(c) => {
                self.type_char(c);
                Pressed::Edited
            }
            KeyAction::Space => {
                self.type_char(' ');
                Pressed::Edited
            }
            KeyAction::Erase => {
                self.type_char('\u{8}');
                Pressed::Edited
            }
            KeyAction::Shift => Pressed::Edited,
            KeyAction::Done => Pressed::Done,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [TextRules; 4] = [TextRules::NAME, TextRules::GAME_NAME, TextRules::ADDRESS, TextRules::JOIN_CODE];

    #[test]
    fn the_native_rules_are_the_originals() {
        let r = TextRules::NAME;
        assert_eq!(r.max, 7);
        assert!("aZ09".chars().all(|c| r.accepts(c)));
        assert!(" -_.:é\u{16}".chars().all(|c| !r.accepts(c)));
    }

    /// `^` is the front end's line break in drawn text (0x51C110). The original's entry filter (0x4FF310) takes no `^`
    /// in any kind (traced), and none of our boxes does either, typed, pasted or with the on-screen keys: a name
    /// typed here never breaks a line where it is drawn.
    #[test]
    fn no_box_takes_the_native_line_break() {
        for r in [TextRules::NAME, TextRules::GAME_NAME, TextRules::ADDRESS, TextRules::JOIN_CODE] {
            assert!(!r.accepts('^'), "{r:?}");
            assert_eq!(r.paste("a^b", 0).contains('^'), false, "{r:?}");
            assert!(OnScreenKeys::new(r).rows().iter().flatten().all(|k| k.action != KeyAction::Char('^')), "{r:?}");
        }
    }

    #[test]
    fn paste_keeps_what_each_box_takes() {
        assert_eq!(TextRules::NAME.paste("  Ray Z-1 \r\nsecond", 0), "RayZ1");
        assert_eq!(TextRules::NAME.paste("ABCDEFGHIJ", 3), "ABCD", "no more than the room left");
        assert_eq!(TextRules::NAME.paste("ABC", 7), "");
        assert_eq!(TextRules::GAME_NAME.paste("\n\n  Night Race  \nx", 0), "Night Race");
        assert_eq!(TextRules::ADDRESS.paste(" [::1]:27020\n", 0), "[::1]:27020");
        assert_eq!(TextRules::ADDRESS.paste("host.example:27020 <script>", 0), "host.example:27020script", "spaces split nothing: one line, bad characters dropped");
        assert_eq!(TextRules::JOIN_CODE.paste("k7q2-9xmb\r\n rt47-ab \n", 0), "k7q2-9xmbrt47-ab");
        assert_eq!(TextRules::JOIN_CODE.paste("", 0), "");
    }

    #[test]
    fn every_box_types_pastes_and_erases() {
        for rules in ALL {
            let mut f = TextField::new(rules);
            assert!(f.type_char('a') && f.type_char('7'));
            assert!(!f.type_char('\u{16}') && !f.type_char('\t'));
            assert_eq!(f.text, "a7");
            assert_eq!(f.paste("Zz9"), 3);
            assert_eq!(f.text, "a7Zz9");
            let long = "x".repeat(200);
            f.paste(&long);
            assert_eq!(f.text.chars().count(), rules.max);
            assert!(!f.type_char('q'), "full");
            assert!(f.type_char('\u{8}'));
            assert_eq!(f.text.chars().count(), rules.max - 1);
        }
    }

    #[test]
    fn every_box_types_with_the_on_screen_keys() {
        for rules in ALL {
            let mut f = TextField::new(rules);
            f.toggle_keys();
            // Walk the whole grid: every key's action does what its label says.
            let mut seen = Vec::new();
            for _ in 0..f.keys.as_ref().unwrap().rows().len() {
                let n = f.keys.as_ref().unwrap().rows()[f.keys.as_ref().unwrap().row].len();
                for _ in 0..n {
                    let before = f.text.clone();
                    let a = f.keys.as_ref().unwrap().focused();
                    match f.press_key().unwrap() {
                        Pressed::Done => assert_eq!(a, KeyAction::Done),
                        Pressed::Edited => {
                            if let KeyAction::Char(c) = a {
                                assert!(rules.accepts(c), "{c:?} is a key but the box does not take it");
                                assert_eq!(f.text, format!("{before}{c}"));
                                seen.push(c);
                            }
                        }
                    }
                    f.keys.as_mut().unwrap().step(3);
                    if f.text.chars().count() >= rules.max - 1 {
                        f.text.clear();
                    }
                }
                f.keys.as_mut().unwrap().step(1);
            }
            // Every letter in both cases' set, every digit and the box's extras are reachable (the case the keys
            // were in); the rest by Shift.
            assert!(('0'..='9').all(|d| seen.contains(&d)));
            assert!(seen.len() >= 36);
        }
    }

    #[test]
    fn the_focus_moves_in_every_direction_and_wraps() {
        let mut k = OnScreenKeys::new(TextRules::NAME);
        assert_eq!((k.row, k.col), (0, 0));
        k.step(2);
        assert_eq!((k.row, k.col), (0, 8), "left wraps");
        k.step(3);
        assert_eq!((k.row, k.col), (0, 0));
        k.step(0);
        assert_eq!(k.row, k.rows().len() - 1, "up wraps to the action row");
        assert_eq!(k.focused(), KeyAction::Shift);
        k.step(1);
        assert_eq!(k.row, 0, "down wraps to the first row");
        // The action row's Done sits under the right of the grid.
        k.row = k.rows().len() - 1;
        k.col = 0;
        k.step(2);
        assert_eq!(k.focused(), KeyAction::Done);
        k.step(1);
        assert_eq!(k.row, 0);
        assert!(k.col >= 6, "Done is under the grid's right: {}", k.col);
    }

    #[test]
    fn the_mouse_finds_each_key_at_its_centre_and_nothing_outside() {
        for rules in ALL {
            let k = OnScreenKeys::new(rules);
            for (r, row) in k.rows().iter().enumerate() {
                for (c, s) in row.iter().enumerate() {
                    assert_eq!(k.key_at(s.lo + s.size * 0.5), Some((r, c)));
                    assert!(k.over(s.lo + s.size * 0.5));
                    assert!(s.lo.x >= 0.0 && s.lo.y >= 0.0 && s.lo.x + s.size.x <= 640.0 && s.lo.y + s.size.y <= 480.0);
                }
            }
            assert_eq!(k.key_at(Vec2::new(2.0, 2.0)), None);
            assert!(!k.over(Vec2::new(2.0, 2.0)));
            let (lo, size) = k.panel();
            assert!(lo.y + size.y <= 440.0, "{}: the panel stays above the help bar", lo.y + size.y);
        }
    }

    #[test]
    fn shift_flips_the_case_and_space_exists_where_the_box_takes_one() {
        let mut k = OnScreenKeys::new(TextRules::NAME);
        assert_eq!(k.rows()[0][0].action, KeyAction::Char('A'));
        k.row = k.rows().len() - 1;
        assert_eq!(k.press(), KeyAction::Shift);
        assert_eq!(k.rows()[0][0].action, KeyAction::Char('a'));
        let has_space = |r: TextRules| OnScreenKeys::new(r).rows().last().unwrap().iter().any(|s| s.action == KeyAction::Space);
        assert!(has_space(TextRules::GAME_NAME) && !has_space(TextRules::NAME) && !has_space(TextRules::ADDRESS));
    }
}
