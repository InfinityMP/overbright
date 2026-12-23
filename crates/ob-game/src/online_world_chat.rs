//! The shared world's chat strip (#761): typed chat with the players of the world instance, drawn under the online
//! HUD's lines at the top left (`online_hud`), in its font, size and colours, so it fits the online text already there.
//!
//! - **Showing.** The session's chat (`GameChat`, the same box the Game Room keeps, #757) gives the strip its newest
//!   [`ROWS`] rows. It shows while there are lines and fades out [`SHOWN`] after the last one; it stays while typing.
//!   The words go through the same cleaning as the room's and the player's own word filter (`chat_filtered`).
//! - **Coming and going.** "Name joined" and "Name left" are lines of the strip (not in a crowd, `Net::on_world`).
//! - **Typing.** `G` (a key no control row uses by default; if the player bound it to a control it stays that
//!   control's and the strip opens with nothing) opens the typing line. While it is open every key is text: the car's
//!   held keys are let go, so the car rolls on with no input; Enter sends (or closes when nothing is typed), Esc closes
//!   (the typed text stays), Backspace erases, Page Up / Page Down scroll. A pad keeps driving the whole time.
//! - **Off.** Nothing here runs unless the player is in a server's shared world with chat on both sides. A server whose
//!   world refuses chat (an older one) hides the strip for the session. With online off none of it is reachable.
//!
//! **Inferred** (the original has no shared free roam and no in-drive chat): the whole strip, its key and its place.

use crate::*;
use ob_menus::frontend::online_text as tx;
use ob_menus::frontend::screens::{ChatKind, chat_glyph};
use std::time::Duration;
use winit::keyboard::KeyCode;

/// The strip's rows.
pub(crate) const ROWS: usize = 3;
/// How long the strip stays after the last line.
pub(crate) const SHOWN: Duration = Duration::from_secs(15);
/// The key that opens the typing line.
pub(crate) const CHAT_KEY: KeyCode = KeyCode::KeyG;
/// Characters of a strip row (a longer line wraps at a space).
pub const ROW_CHARS: usize = 64;

impl Game {
    /// In a server's shared world, driving, with chat on both sides.
    /// The shots draw it with no session (`online_world_chat`).
    pub fn world_chat_on(&self) -> bool {
        let session = self.online_play.world.as_ref().is_some_and(|v| v.entered)
            && self.online_play.net.as_ref().is_some_and(|n| n.chat_on());
        matches!(self.mode, Mode::Explore) && (session || self.online_play.chat.shot) && !self.online_play.chat.refused_off
    }

    /// The typing line is open.
    pub fn world_chat_typing(&self) -> bool {
        self.world_chat_on() && self.online_play.chat.chat.focused
    }

    /// The strip's key opens it: the player bound it to no control.
    fn world_chat_key_free(&self) -> bool {
        let bound = crate::input::key_name(CHAT_KEY);
        !bound.is_some_and(|n| self.settings.keys.iter().any(|r| r.iter().any(|k| k == n)))
    }

    /// Once per simulation tick in the world: the "press G" hint the first time chat is there.
    pub(crate) fn world_chat_tick(&mut self) {
        if self.world_chat_on() && !self.online_play.chat.hinted && self.world_chat_key_free() {
            self.online_play.chat.hinted = true;
            self.online_play.note(tx::get("world.chat_hint"));
        }
        if self.online_play.chat.refused_off && self.online_play.chat.chat.focused {
            self.online_play.chat.chat.focused = false;
            self.online_play.note(tx::get("world.chat_off"));
        }
    }

    /// A key in the world. True: the strip took it (it must not reach the car or the game).
    pub fn world_chat_key(&mut self, code: KeyCode, text: Option<&str>, repeat: bool) -> bool {
        if !self.world_chat_on() {
            return false;
        }
        if !self.online_play.chat.chat.focused {
            if code == CHAT_KEY && !repeat && self.world_chat_key_free() {
                self.release_all_keys();
                self.online_play.chat.chat.focused = true;
                self.online_play.chat.opened = true;
                self.online_play.chat.chat.scroll = 0;
                return true;
            }
            return false;
        }
        let c = &mut self.online_play.chat.chat;
        match code {
            KeyCode::Enter | KeyCode::NumpadEnter if !repeat => {
                c.focused = false;
                if let Some(line) = c.take_input()
                    && let Some(n) = self.online_play.net.as_ref()
                {
                    n.chat_send(&line);
                }
            }
            KeyCode::Escape if !repeat => c.focused = false,
            KeyCode::Backspace => {
                c.field.type_char('\u{8}');
            }
            KeyCode::PageUp => c.scroll_by(true, 1),
            KeyCode::PageDown => c.scroll_by(false, 1),
            _ => {
                for ch in text.unwrap_or("").chars().filter(|&ch| chat_glyph(ch)) {
                    let _ = c.field.type_char(ch);
                }
            }
        }
        true
    }

    /// The strip's rows as (text, colour), oldest first: nothing when it is not shown.
    pub fn world_chat_rows(&self) -> Vec<(String, [f32; 4])> {
        if !self.world_chat_on() {
            return Vec::new();
        }
        let g = &self.online_play.chat;
        let typing = g.chat.focused;
        let fresh = g.last_line.is_some_and(|t| t.elapsed() < SHOWN);
        if !typing && !fresh {
            return Vec::new();
        }
        const NAME: [f32; 4] = [0.75, 0.95, 0.3, 0.95];
        const MINE: [f32; 4] = [0.95, 0.8, 0.2, 0.95];
        const TEXT: [f32; 4] = [1.0, 1.0, 1.0, 0.9];
        const NOTE: [f32; 4] = [1.0, 0.55, 0.3, 0.95];
        const HINT: [f32; 4] = [1.0, 1.0, 1.0, 0.6];
        let mut rows: Vec<(String, [f32; 4])> = Vec::new();
        for l in &g.chat.lines {
            let (text, colour) = match l.kind {
                ChatKind::Say => (format!("{}: {}", l.who, l.text), TEXT),
                ChatKind::Mine => (format!("{}: {}", l.who, l.text), MINE),
                ChatKind::Note => (l.text.clone(), NOTE),
                ChatKind::Join | ChatKind::Leave => (l.text.clone(), NAME),
            };
            rows.extend(wrap(&text, ROW_CHARS).into_iter().map(|t| (t, colour)));
        }
        let end = rows.len().saturating_sub(g.chat.scroll);
        let start = end.saturating_sub(ROWS);
        let mut out: Vec<_> = rows[start..end].to_vec();
        if typing {
            let blink = (self.now() / 500.0) as u64 % 2 == 0;
            let typed = format!("{} {}{}", tx::get("world.chat_prompt"), g.chat.field.text, if blink { "_" } else { " " });
            // The newest end of a long line stays in view.
            let n = typed.chars().count();
            let shown: String = typed.chars().skip(n.saturating_sub(ROW_CHARS + 8)).collect();
            out.push((shown, NAME));
        } else if !g.opened && self.world_chat_key_free() {
            // Until the player has used it once, the strip says how to answer.
            out.push((tx::get("world.chat_hint").to_string(), HINT));
        }
        out
    }

    /// A line typed in the world for the shots and tests (the connection's own path is `world_chat_key`'s).
    #[cfg(feature = "dev-harness")]
    pub fn world_chat_shot_line(&mut self, kind: ChatKind, who: &str, text: &str) {
        self.lan_room_chat_line(kind, who, text);
    }
}

/// `text` in rows of at most `max` characters, broken at spaces (a longer word is cut).
pub fn wrap(text: &str, max: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ') {
        let mut word: String = word.to_string();
        while word.chars().count() > max {
            if !cur.is_empty() {
                rows.push(std::mem::take(&mut cur));
            }
            rows.push(word.chars().take(max).collect());
            word = word.chars().skip(max).collect();
        }
        let len = cur.chars().count() + usize::from(!cur.is_empty()) + word.chars().count();
        if len > max && !cur.is_empty() {
            rows.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(&word);
    }
    if !cur.is_empty() || rows.is_empty() {
        rows.push(cur);
    }
    rows
}
