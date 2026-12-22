//! The Game Room's chat box (#757): the lines said in the room, a typing line and the on-screen keys, drawn in the room's
//! own look under its player list, where the original's package keeps its chat area.
//!
//! **Traced** (PC_OL_GameRoom.fng, dumped from the package): the area is the image 0xA949C6E9 (542 × 95 on the 640 × 480
//! canvas, left 38, top 322: the room's INIT → HIDE chain hides it, nothing in the screen's code shows it) and the
//! string 0x759898CB, "Chat Here" (label 0xA94D67F4, scale 0.6, left 38, y 397), under the list. The original's code
//! was not traced for a chat (the lobby's chat was not exercised under Wine, docs/notes/front-end/lan-online-flow.md,
//! open point 4), so the box's behaviour is **inferred**: the history above the string, the string as the typing line.
//!
//! Every text shown here came from another game. It is cleaned again ([`chat_safe`]): only characters the native font
//! draws, never a control character or the front end's line break `^` (0x51C110 breaks a line at it), a line at most
//! [`CHAT_LINE_CHARS`] characters, a name at most [`NAME_CHARS`], the history at most [`HISTORY`] lines. The game's
//! own filter (`ob_net_proto::remote_glyph`) is the same set; a test in the game binary holds them together.

use glam::Vec2;

use super::*;
use crate::frontend::feng::text::text_quads;
use crate::frontend::text_entry::{Pressed, TextField, TextRules};
use ob_formats::formats::fe_font_data::Font;

/// The most characters of one line (the protocol's `CHAT_CHARS`).
pub const CHAT_LINE_CHARS: usize = 120;
/// The most characters of a name (the launcher's Your name).
pub const NAME_CHARS: usize = 24;
/// The lines the history keeps.
pub const HISTORY: usize = 200;
/// The package's "Chat Here" string, which is the typing line's prompt.
pub const CHAT_HERE: u32 = 0x7598_98CB;
/// The chat area on the 640 × 480 canvas: left, top, right, bottom.
pub const AREA: [f32; 4] = [38.0, 322.0, 580.0, 417.0];
/// The history rows shown above the typing line, and their step.
pub const ROWS: usize = 4;
pub const STEP: f32 = 17.0;
/// The text's scale (the package string's).
const SCALE: f32 = 0.6;

/// What `c` may be in a text drawn here: the characters the native font draws (U+0020 to U+007E, U+00A1 to U+00FF, no
/// soft hyphen), not `^`.
pub fn chat_glyph(c: char) -> bool {
    matches!(c, '\u{20}'..='\u{7E}' | '\u{A1}'..='\u{FF}') && c != '\u{AD}' && c != '^'
}

/// Remote text made safe to draw: every whitespace character a space, every character that is not a [`chat_glyph`]
/// dropped, runs of spaces made one, no space at either end, at most `max` characters.
pub fn chat_safe(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|&c| chat_glyph(c)) {
        if c == ' ' {
            space = !out.is_empty();
            continue;
        }
        if out.chars().count() + usize::from(space) + 1 > max {
            break;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(c);
    }
    out
}

/// What kind of line this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatKind {
    /// Another player's words.
    Say,
    /// This player's own words (they come back from the server).
    Mine,
    Join,
    Leave,
    /// The game's own note (a refused line, a mute).
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatLine {
    pub kind: ChatKind,
    /// The speaker (empty for a join, leave or note).
    pub who: String,
    pub text: String,
}

/// What the room's typing line is doing, for the room's own drawing: no chat at all (the string is hidden), the prompt
/// shown (the package's "Chat Here"), or a line being typed (the string is replaced).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatMode {
    #[default]
    Off,
    Idle,
    Typing,
}

/// The chat box's state: kept by the game for the session, never by the room screen (the room is rebuilt over
/// dialogs and the car select).
#[derive(Clone, Debug)]
pub struct RoomChat {
    pub lines: std::collections::VecDeque<ChatLine>,
    /// Rows scrolled up from the newest.
    pub scroll: usize,
    pub field: TextField,
    /// The box has the focus: typed text goes into the line and the room's keys wait.
    pub focused: bool,
}

impl Default for RoomChat {
    fn default() -> Self {
        RoomChat::new()
    }
}

impl RoomChat {
    pub fn new() -> RoomChat {
        RoomChat { lines: Default::default(), scroll: 0, field: TextField::new(TextRules::CHAT), focused: false }
    }

    /// Adds a line (cleaned; nothing is added when nothing is left). Returns the cleaned line.
    pub fn push(&mut self, kind: ChatKind, who: &str, text: &str) -> Option<&ChatLine> {
        let who = chat_safe(who, NAME_CHARS);
        let text = chat_safe(text, CHAT_LINE_CHARS);
        if text.is_empty() || (matches!(kind, ChatKind::Say | ChatKind::Mine) && who.is_empty()) {
            return None;
        }
        if self.lines.len() >= HISTORY {
            self.lines.pop_front();
        }
        self.lines.push_back(ChatLine { kind, who, text });
        // A reader scrolled up stays where they are as new lines come (one row each at least).
        if self.scroll > 0 {
            self.scroll = (self.scroll + 1).min(HISTORY * 2);
        }
        self.lines.back()
    }

    pub fn typing(&self) -> bool {
        self.focused || self.field.keys.is_some() || !self.field.text.is_empty()
    }

    pub fn mode(&self) -> ChatMode {
        if self.typing() { ChatMode::Typing } else { ChatMode::Idle }
    }

    /// The on-screen keys are up.
    pub fn keys_open(&self) -> bool {
        self.field.keys.is_some()
    }

    /// Shows or hides the on-screen keys.
    pub fn toggle_keys(&mut self) {
        self.field.toggle_keys();
    }

    pub fn press_key(&mut self) -> Option<Pressed> {
        self.field.press_key()
    }

    /// Takes the typed line out (cleaned for sending is the connection's job); `None` when nothing was typed.
    pub fn take_input(&mut self) -> Option<String> {
        let text = std::mem::take(&mut self.field.text);
        self.field.keys = None;
        let text = text.trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    /// The history scrolls `rows` older (true) or newer (false).
    pub fn scroll_by(&mut self, older: bool, rows: usize) {
        self.scroll = if older {
            (self.scroll + rows).min(self.lines.len().saturating_sub(ROWS) * 2)
        } else {
            self.scroll.saturating_sub(rows)
        };
    }

    /// Whether a canvas point is on the chat area.
    pub fn over(p: Vec2) -> bool {
        Self::over_in(AREA, p)
    }

    /// Whether a canvas point is on a chat area of `area` (left, top, right, bottom).
    pub fn over_in(area: [f32; 4], p: Vec2) -> bool {
        p.x >= area[0] && p.x <= area[2] && p.y >= area[1] && p.y <= area[3]
    }

    /// The history as rows no wider than the area: each line's speaker first, then the words, wrapped at spaces (a word
    /// longer than a row is cut where it fills the row).
    fn rows(&self, font: &Font, area: [f32; 4]) -> Vec<Row> {
        let width = (area[2] - area[0] - 16.0) / SCALE;
        let mut out = Vec::new();
        for l in &self.lines {
            let prefix = match l.kind {
                ChatKind::Say | ChatKind::Mine => format!("{}: ", l.who),
                _ => String::new(),
            };
            for (i, text) in wrap_words(font, &l.text, width, font.measure(&prefix)).into_iter().enumerate() {
                out.push(Row { kind: l.kind, prefix: if i == 0 { prefix.clone() } else { String::new() }, text });
            }
        }
        out
    }

    /// The box as quads: a dark panel, the newest rows with their speakers, the typing line while typing and the
    /// on-screen keys while they are up. Nothing is drawn when the font is missing.
    pub fn quads(&self, assets: &Assets, now: f32) -> Vec<Quad> {
        self.quads_in(assets, now, AREA, ROWS, None)
    }

    /// The box in `area` showing `rows` history rows above the typing line (the Game Room's is [`AREA`], 4 rows).
    pub fn quads_in(&self, assets: &Assets, now: f32, area: [f32; 4], rows_shown: usize, prompt: Option<&str>) -> Vec<Quad> {
        let mut out = Vec::new();
        let Some(font) = chat_font(assets) else { return out };
        let flat = |lo: Vec2, hi: Vec2, color: [f32; 4], z: f32| Quad {
            texture: None,
            rect: [lo, hi],
            uv: [Vec2::ZERO, Vec2::ONE],
            color,
            z,
            angle: 0.0,
            place: Place::CENTRE,
        };
        let keys = self.field.keys.as_ref();
        out.push(flat(Vec2::new(area[0], area[1]), Vec2::new(area[2], area[3]), [0.0, 0.0, 0.0, 0.55], 3.0));
        let (x0, mut y) = (area[0] + 8.0, area[1] + 4.0);
        if keys.is_none() {
            let rows = self.rows(font, area);
            let end = rows.len().saturating_sub(self.scroll);
            let start = end.saturating_sub(rows_shown);
            for row in &rows[start..end] {
                let (name_colour, text_colour) = match row.kind {
                    ChatKind::Say => ([0.72, 0.95, 0.2, 1.0], [1.0, 1.0, 1.0, 1.0]),
                    ChatKind::Mine => ([0.95, 0.8, 0.2, 1.0], [1.0, 1.0, 1.0, 1.0]),
                    ChatKind::Join | ChatKind::Leave => ([0.0; 4], [0.62, 0.72, 0.62, 1.0]),
                    ChatKind::Note => ([0.0; 4], [1.0, 0.55, 0.3, 1.0]),
                };
                let mut x = x0;
                if !row.prefix.is_empty() {
                    text_quads(
                        assets,
                        font,
                        &row.prefix,
                        0,
                        Vec2::splat(SCALE),
                        Vec2::new(x, y),
                        name_colour,
                        1.0,
                        &mut out,
                    );
                    x += font.measure(&row.prefix) * SCALE;
                }
                text_quads(assets, font, &row.text, 0, Vec2::splat(SCALE), Vec2::new(x, y), text_colour, 1.0, &mut out);
                y += STEP;
            }
            // Older lines above: a small mark.
            if start > 0 {
                text_quads(
                    assets,
                    font,
                    "...",
                    0,
                    Vec2::splat(SCALE),
                    Vec2::new(area[2] - 30.0, area[1] + 2.0),
                    [0.72, 0.95, 0.2, 1.0],
                    1.0,
                    &mut out,
                );
            }
        }
        // Nothing typed: a prompt where the package has none of its own (the Server Lobby's).
        if let (false, Some(prompt)) = (self.typing(), prompt) {
            text_quads(assets, font, prompt, 0, Vec2::splat(SCALE), Vec2::new(x0, area[3] - 21.0), [0.62, 0.72, 0.62, 1.0], 1.0, &mut out);
        }
        // The typing line (the package's prompt string stands there while nothing is typed).
        if self.typing() {
            let blink = (now * 2.0).fract() < 0.5;
            let shown = format!("{}{}", self.field.text, if blink { "_" } else { " " });
            // The newest end of a long line stays in view.
            let mut start = 0;
            let chars: Vec<char> = shown.chars().collect();
            while font.measure(&chars[start..].iter().collect::<String>()) * SCALE > area[2] - area[0] - 16.0 {
                start += 1;
            }
            let shown: String = chars[start..].iter().collect();
            text_quads(
                assets,
                font,
                &shown,
                0,
                Vec2::splat(SCALE),
                Vec2::new(x0, area[3] - 21.0),
                [1.0, 1.0, 1.0, 1.0],
                1.0,
                &mut out,
            );
        }
        if let Some(k) = keys {
            out.extend(k.quads(assets));
        }
        out
    }
}

/// `text` in rows of at most `width` font pixels, the first row `indent` narrower: words stay whole when they fit a
/// row, a longer word is cut where it fills one. Always at least one row.
fn wrap_words(font: &Font, text: &str, width: f32, indent: f32) -> Vec<String> {
    let mut rows = Vec::new();
    let mut cur = String::new();
    let mut room = (width - indent).max(width * 0.25);
    for word in text.split(' ') {
        let mut word = word;
        loop {
            let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if font.measure(&cand) <= room {
                cur = cand;
                break;
            }
            if !cur.is_empty() {
                rows.push(std::mem::take(&mut cur));
                room = width;
                continue;
            }
            // The word alone is wider than the row: take what fits (at least one character).
            let mut n = 0;
            let mut t = String::new();
            for c in word.chars() {
                t.push(c);
                if font.measure(&t) > room {
                    t.pop();
                    break;
                }
                n += 1;
            }
            let n = n.max(1);
            rows.push(word.chars().take(n).collect());
            room = width;
            word = match word.char_indices().nth(n) {
                Some((i, _)) => &word[i..],
                None => "",
            };
            if word.is_empty() {
                break;
            }
        }
    }
    if !cur.is_empty() || rows.is_empty() {
        rows.push(cur);
    }
    rows
}

/// One drawn row: the speaker's part, then the words.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    kind: ChatKind,
    prefix: String,
    text: String,
}

/// The font of the package's chat string.
fn chat_font(assets: &Assets) -> Option<&Font> {
    let package = assets.package(super::ROOM_PACKAGE)?;
    package
        .object(CHAT_HERE)
        .and_then(|o| package.resources.get(o.resource as usize))
        .and_then(|r| assets.fonts.get(&r.hash))
        .or_else(|| assets.fonts.values().find(|f| f.name.contains("tt21i")))
        .or_else(|| assets.fonts.values().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_text_is_made_safe_to_draw() {
        assert_eq!(chat_safe("a^b", 120), "ab", "the front end's line break never reaches a line");
        assert_eq!(chat_safe("a\u{1b}[31m\u{7}b\nc\t d", 120), "a[31mb c d");
        assert_eq!(chat_safe("  x \u{202e} y\u{ad}z  ", 120), "x yz");
        assert_eq!(chat_safe("é¡ÿ€", 120), "é¡ÿ", "Latin-1 only");
        assert_eq!(chat_safe(&"x".repeat(500), 120).chars().count(), 120);
        assert_eq!(chat_safe("ab cd ef", 5), "ab cd");
        for c in (0..0x300u32).filter_map(char::from_u32) {
            assert!(!chat_glyph(c) || (c != '^' && !c.is_control()), "{c:?}");
        }
    }

    #[test]
    fn the_history_is_capped_and_empty_lines_are_dropped() {
        let mut c = RoomChat::new();
        assert!(c.push(ChatKind::Say, "Ann", "\u{1b}^").is_none());
        assert!(c.push(ChatKind::Say, "", "hi").is_none(), "a line with no speaker");
        for i in 0..HISTORY + 50 {
            c.push(ChatKind::Say, "Ann", &format!("line {i}"));
        }
        assert_eq!(c.lines.len(), HISTORY);
        assert_eq!(c.lines.front().unwrap().text, "line 50");
        let long = c.push(ChatKind::Say, &"N".repeat(80), &"w ".repeat(200)).unwrap();
        assert!(long.who.chars().count() <= NAME_CHARS && long.text.chars().count() <= CHAT_LINE_CHARS);
    }

    #[test]
    fn typing_takes_the_chats_rules_and_the_line_goes_out_trimmed() {
        let mut c = RoomChat::new();
        assert_eq!(c.mode(), ChatMode::Idle);
        for ch in "  hello ^there\u{7}!  ".chars() {
            c.field.type_char(ch);
        }
        assert_eq!(c.mode(), ChatMode::Typing);
        assert_eq!(c.take_input().as_deref(), Some("hello there!"));
        assert_eq!(c.mode(), ChatMode::Idle);
        assert_eq!(c.take_input(), None);
        c.field.paste(&format!("{}\nsecond", "y".repeat(300)));
        assert_eq!(c.field.text.chars().count(), CHAT_LINE_CHARS, "a paste is cut to a line");
    }

    #[test]
    fn scrolling_stays_inside_the_history() {
        let mut c = RoomChat::new();
        for i in 0..10 {
            c.push(ChatKind::Say, "A", &format!("{i}"));
        }
        c.scroll_by(true, 100);
        assert!(c.scroll <= c.lines.len() * 2);
        c.scroll_by(false, 1000);
        assert_eq!(c.scroll, 0);
    }
}
