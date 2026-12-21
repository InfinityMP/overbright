//! The left and right Shift, Ctrl and Alt keys as keys of their own.
//!
//! The original reads the keyboard through DirectInput's buffered events
//! (0x5C1850: GetDeviceData, each event with its own key's action), so the
//! two keys of a pair never touch each other. Windows' window messages
//! treat a pair as one key (winit passes them on; observed on Windows in
//! winit issues 3610 and 3611):
//!
//! - the second key's press comes as a **repeat** of the first;
//! - with both Shifts down, the first one let go sends **no release**: the
//!   game would hold it until it is pressed and let go again.
//!
//! So on Windows ([`Pairs::windows`]) a Shift's presses and releases are
//! the raw keyboard's (WM_INPUT, winit's `DeviceEvent::Key`), which has
//! every key's own; its window messages are left out, as the two kinds can
//! arrive in either order. While no raw input comes (a program that took it
//! over), the window's messages count again. A "repeat" of any pair key
//! that is not down while its partner is, is its press. X11 and Wayland
//! report every key by itself: there the window's events pass unchanged.

use winit::keyboard::KeyCode;

use super::InputEvent;

/// The pairs: a key's partner is its index with the last bit flipped.
const KEYS: [KeyCode; 6] = [
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::ControlLeft,
    KeyCode::ControlRight,
    KeyCode::AltLeft,
    KeyCode::AltRight,
];

/// A key event for the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    Press { repeat: bool },
    Release,
}

impl Edge {
    /// The queue's event of `code`; `text` what a press typed.
    pub(crate) fn event(self, code: KeyCode, text: Option<String>) -> InputEvent {
        match self {
            Edge::Press { repeat } => InputEvent::KeyDown { code, text, repeat },
            Edge::Release => InputEvent::KeyUp(code),
        }
    }
}

/// Which of the pair keys are down, and which source speaks for Shift.
#[derive(Clone, Debug)]
pub(crate) struct Pairs {
    /// Windows' rules; elsewhere every event passes as it is.
    windows: bool,
    down: [bool; 6],
    /// Raw keyboard events come: they speak for the Shift keys.
    raw: bool,
    /// The Shift window events (no repeats) since the last raw event.
    unanswered: u8,
}

impl Default for Pairs {
    fn default() -> Self {
        Pairs::new(cfg!(windows))
    }
}

impl Pairs {
    pub(crate) fn new(windows: bool) -> Pairs {
        Pairs { windows, down: [false; 6], raw: false, unanswered: 0 }
    }

    /// A key event of the window: what it is for the game, if anything.
    pub(crate) fn window(&mut self, code: KeyCode, edge: Edge) -> Option<Edge> {
        let Some(i) = KEYS.iter().position(|&k| k == code).filter(|_| self.windows) else {
            return Some(edge);
        };
        if self.raw && i < 2 {
            // A press and a release with no raw event around them: the raw
            // input is gone, so the window speaks again.
            if edge != (Edge::Press { repeat: true }) {
                self.unanswered += 1;
            }
            if self.unanswered <= 2 {
                return None;
            }
            self.raw = false;
        }
        let edge = match edge {
            Edge::Press { repeat: true } if !self.down[i] && self.down[i ^ 1] => Edge::Press { repeat: false },
            e => e,
        };
        self.down[i] = edge != Edge::Release;
        Some(edge)
    }

    /// A raw keyboard event (it tells no repeats): what it is for the
    /// game, if anything (the Shift keys' on Windows).
    pub(crate) fn raw(&mut self, code: KeyCode, pressed: bool) -> Option<Edge> {
        if !self.windows {
            return None;
        }
        self.raw = true;
        self.unanswered = 0;
        let i = KEYS[..2].iter().position(|&k| k == code)?;
        let was = std::mem::replace(&mut self.down[i], pressed);
        match pressed {
            true => Some(Edge::Press { repeat: was }),
            false => was.then_some(Edge::Release),
        }
    }

    /// The system's made-up press of a key that was down as the window got
    /// the focus: its later events are repeats, not a press.
    pub(crate) fn already_down(&mut self, code: KeyCode) {
        if let Some(i) = KEYS.iter().position(|&k| k == code) {
            self.down[i] = true;
        }
    }

    /// The window lost the focus: every key is let go.
    pub(crate) fn clear(&mut self) {
        self.down = [false; 6];
        self.unanswered = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyCode::{AltLeft, AltRight, ControlLeft, ControlRight, ShiftLeft, ShiftRight};

    const PRESS: Edge = Edge::Press { repeat: false };
    const REPEAT: Edge = Edge::Press { repeat: true };

    /// Away from Windows every event passes as it is and the raw ones are
    /// left out (the window's would come twice).
    #[test]
    fn other_systems_pass_every_event_unchanged() {
        let mut p = Pairs::new(false);
        for code in [ShiftLeft, ShiftRight, ControlRight, AltLeft, KeyCode::KeyA] {
            for e in [PRESS, REPEAT, Edge::Release, REPEAT] {
                assert_eq!(p.raw(code, e != Edge::Release), None);
                assert_eq!(p.window(code, e), Some(e));
            }
        }
    }

    /// Brake (Right Shift) held, gear down (Left Shift) pressed, in both
    /// release orders, with the window messages Windows sends (the second
    /// press a repeat, no release of the first key let go) before or after
    /// the raw ones: each key's press and release come once, and nothing
    /// stays down.
    #[test]
    fn both_shifts_press_and_release_once_each() {
        for first_up in [ShiftRight, ShiftLeft] {
            let second_up = if first_up == ShiftRight { ShiftLeft } else { ShiftRight };
            for raw_first in [true, false] {
                let mut p = Pairs::new(true);
                p.raw(KeyCode::Enter, true);
                let mut got = Vec::new();
                for (code, pressed, window) in [
                    (ShiftRight, true, Some(PRESS)),
                    (ShiftRight, true, Some(REPEAT)),
                    (ShiftLeft, true, Some(REPEAT)),
                    (ShiftLeft, true, Some(REPEAT)),
                    (first_up, false, None),
                    (second_up, false, Some(Edge::Release)),
                ] {
                    if raw_first {
                        got.extend(p.raw(code, pressed).map(|e| (code, e)));
                    }
                    if let Some(e) = window {
                        assert_eq!(p.window(code, e), None, "the raw events speak");
                    }
                    if !raw_first {
                        got.extend(p.raw(code, pressed).map(|e| (code, e)));
                    }
                }
                got.retain(|g| g.1 != REPEAT);
                let want =
                    [(ShiftRight, PRESS), (ShiftLeft, PRESS), (first_up, Edge::Release), (second_up, Edge::Release)];
                assert_eq!(got, want);
                assert_eq!(p.down, [false; 6]);
            }
        }
    }

    /// The second key of a pair comes as a repeat in the window's messages:
    /// its press (Ctrl, Alt, and Shift without raw input); a real repeat
    /// stays one, as does the repeat of a key down since before the focus.
    #[test]
    fn a_repeat_next_to_its_held_partner_is_a_press() {
        for (a, b) in [(ControlLeft, ControlRight), (AltRight, AltLeft), (ShiftLeft, ShiftRight)] {
            let mut p = Pairs::new(true);
            assert_eq!(p.window(a, PRESS), Some(PRESS));
            assert_eq!(p.window(a, REPEAT), Some(REPEAT));
            assert_eq!(p.window(b, REPEAT), Some(PRESS));
            assert_eq!(p.window(b, REPEAT), Some(REPEAT));
            assert_eq!(p.window(b, Edge::Release), Some(Edge::Release));
            assert_eq!(p.window(b, REPEAT), Some(PRESS));
            p.clear();
            assert_eq!(p.window(b, REPEAT), Some(REPEAT), "its partner is not down");
            p.clear();
            p.already_down(a);
            p.already_down(b);
            assert_eq!(p.window(b, REPEAT), Some(REPEAT));
        }
        let mut p = Pairs::new(true);
        p.already_down(ShiftLeft);
        assert_eq!(p.raw(ShiftLeft, true), Some(REPEAT));
        assert_eq!(p.raw(ShiftLeft, false), Some(Edge::Release));
        assert_eq!(p.raw(ShiftLeft, false), None);
    }

    /// Raw input that stops coming: after one unanswered tap the window's
    /// messages count again, until the next raw event.
    #[test]
    fn the_window_speaks_again_without_raw_input() {
        let mut p = Pairs::new(true);
        assert_eq!(p.raw(ShiftLeft, true), Some(PRESS));
        assert_eq!(p.window(ShiftLeft, PRESS), None);
        assert_eq!(p.raw(ShiftLeft, false), Some(Edge::Release));
        assert_eq!(p.window(ShiftLeft, Edge::Release), None);
        for e in [PRESS, Edge::Release] {
            p.window(ShiftLeft, e);
        }
        assert_eq!(p.window(ShiftLeft, PRESS), Some(PRESS));
        assert_eq!(p.window(ShiftLeft, REPEAT), Some(REPEAT));
        assert_eq!(p.window(ShiftLeft, Edge::Release), Some(Edge::Release));
        assert_eq!(p.raw(ShiftLeft, true), Some(PRESS));
        assert_eq!(p.window(ShiftLeft, PRESS), None);
    }
}
