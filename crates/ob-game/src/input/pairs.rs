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
pub enum Edge {
    Press { repeat: bool },
    Release,
}

impl Edge {
    /// The queue's event of `code`; `text` what a press typed.
    pub fn event(self, code: KeyCode, text: Option<String>) -> InputEvent {
        match self {
            Edge::Press { repeat } => InputEvent::KeyDown { code, text, repeat },
            Edge::Release => InputEvent::KeyUp(code),
        }
    }
}

/// Which of the pair keys are down, and which source speaks for Shift.
#[derive(Clone, Debug)]
pub struct Pairs {
    /// Windows' rules; elsewhere every event passes as it is.
    windows: bool,
    pub down: [bool; 6],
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
    pub fn new(windows: bool) -> Pairs {
        Pairs { windows, down: [false; 6], raw: false, unanswered: 0 }
    }

    /// A key event of the window: what it is for the game, if anything.
    pub fn window(&mut self, code: KeyCode, edge: Edge) -> Option<Edge> {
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
    pub fn raw(&mut self, code: KeyCode, pressed: bool) -> Option<Edge> {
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
    pub fn already_down(&mut self, code: KeyCode) {
        if let Some(i) = KEYS.iter().position(|&k| k == code) {
            self.down[i] = true;
        }
    }

    /// The window lost the focus: every key is let go.
    pub fn clear(&mut self) {
        self.down = [false; 6];
        self.unanswered = 0;
    }
}
