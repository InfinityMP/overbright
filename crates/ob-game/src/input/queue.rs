//! The window's key and mouse events on ticks.
//!
//! The original polls its input once per main-loop iteration, after the
//! frame clock (0x43BE20 → 0x57EAE0) and before the world update (0x5809D0
//! at 0x5811D0's step 13; measured under Wine: "the order
//! inside one main-loop iteration"). The clone's window delivers events
//! between drawn frames; they are queued here in their arrival order, each
//! with the tick it is due at, and applied at the start of that tick
//! (`Game::update`, before anything of the tick runs), so what a key or a
//! click does depends only on the tick, never on where in a drawn frame
//! it arrived or how fast the display runs.
//!
//! **The due tick** ([`due_tick`]): an event belongs to the tick whose
//! real-time window holds its arrival (tick k covers [k·T, (k+1)·T) of
//! the tick clock's accumulated time). At a steady 60 Hz that is the next
//! tick the next drawn frame runs — the original's "polled at the frame
//! start", no added latency. At 30 Hz a frame runs two ticks: an event that
//! came in the first half of the frame applies before the first of them,
//! one from the second half before the second (as at 60 Hz). At 120 / 200
//! Hz a frame often runs no tick: the event waits for the next one.
//!
//! **The injection point** ([`Game::input_at`]): the window path and the
//! developer harness both queue through it; the harness names the tick.

use std::collections::VecDeque;

use glam::Vec2;
use ob_core::frame_clock::Rate;
use winit::keyboard::KeyCode;

use crate::*;

/// One input event as the tick applies it.
#[derive(Clone, Debug, PartialEq)]
pub enum InputEvent {
    /// A key pressed (`repeat`: the system's auto-repeat, which only types
    /// text; `text`: the characters it typed, for the name editor and the
    /// splash screen's cheat input).
    KeyDown { code: KeyCode, text: Option<String>, repeat: bool },
    /// A key let go.
    KeyUp(KeyCode),
    /// The cursor at a window point (target pixels).
    CursorMoved(Vec2),
    /// The clicking button (`clicking_button`) pressed (true) or let go.
    Button(bool),
    /// The wheel, in lines (> 0 away from the player).
    Wheel(f32),
    /// The middle button pressed (true) or let go.
    Middle(bool),
    /// The window's Alt modifier as the system reports it (winit's
    /// `ModifiersChanged`): Alt+Enter reads it, not the held keys.
    Alt(bool),
    /// The window gained (true) or lost the keyboard focus: every held key
    /// and the Alt modifier are let go. A key let go while another window
    /// had the focus (Alt-Tab's Alt) sends no release to this one.
    Focus(bool),
}

impl InputEvent {
    /// A key's press as the harness sends it (no text, not a repeat; the
    /// harness unit's flows move onto [`Game::input_at`] with it).
    #[allow(dead_code)]
    pub fn press(code: KeyCode) -> InputEvent {
        InputEvent::KeyDown { code, text: None, repeat: false }
    }
}

/// The queued events, in arrival order, each with its due tick.
#[derive(Clone, Debug, Default)]
pub struct InputQueue {
    events: VecDeque<(u64, InputEvent)>,
}

impl InputQueue {
    /// `event` to be applied at the start of tick `tick` (or of the first
    /// tick after it, when that one has run already).
    pub fn push(&mut self, tick: u64, event: InputEvent) {
        self.events.push_back((tick, event));
    }

    /// The events due at the start of tick `tick`, in the order they were
    /// queued; the later ones stay.
    pub fn take_due(&mut self, tick: u64) -> Vec<InputEvent> {
        if self.events.iter().all(|(t, _)| *t > tick) {
            return Vec::new();
        }
        let (due, later): (VecDeque<_>, VecDeque<_>) = self.events.drain(..).partition(|(t, _)| *t <= tick);
        self.events = later;
        due.into_iter().map(|(_, e)| e).collect()
    }

    #[cfg(feature = "test-hooks")]
    pub fn len(&self) -> usize {
        self.events.len()
    }
}

/// The tick an event arriving now is due at: `next` is the next tick to
/// run, `acc` the tick clock's accumulator after the last drawn frame
/// (`TickClock::acc`, units of 1/36 000 s), `since` the units from that
/// frame's start to the arrival, `rate` the rate the ticks run at. The
/// whole periods that had passed by the arrival are ticks before it, at
/// most a frame's cap of them: when the frame then drops the time beyond
/// its cap (a stall), the event goes with the next frame's first tick.
pub fn due_tick(next: u64, acc: i64, since: i64, rate: Rate) -> u64 {
    let passed = (acc + since.max(0)).max(0) / rate.period;
    next + passed.min(i64::from(rate.cap)) as u64
}

impl Game {
    /// **The injection point** (window and harness): `event` applied at the
    /// start of tick `tick` (`GameClock::tick`, the index of the update it
    /// goes before; a tick already run means the next one).
    pub fn input_at(&mut self, tick: u64, event: InputEvent) {
        self.platform.input.push(tick, event);
    }

    /// A window event arriving now: queued for the tick whose real time
    /// holds its arrival ([`due_tick`]).
    pub(crate) fn input_now(&mut self, event: InputEvent) {
        let since = Instant::now().saturating_duration_since(self.pacing.last);
        let since = i64::try_from(since.as_nanos() * 9 / 250_000).unwrap_or(i64::MAX);
        let rate = if self.scene_frame_cap() { ob_core::frame_clock::SCENE } else { ob_core::frame_clock::RACE };
        let tick = due_tick(self.pacing.clocks.tick, self.pacing.cadence.acc, since, rate);
        self.input_at(tick, event);
    }

    /// The start of a tick: the events due at it, applied in their order
    /// (`Game::update`, first).
    pub(crate) fn apply_input_queue(&mut self) {
        for event in self.platform.input.take_due(self.pacing.clocks.tick) {
            self.apply_input(event);
        }
    }

    /// One queued event (what the window's handler once did on arrival,
    /// before input moved onto ticks).
    fn apply_input(&mut self, event: InputEvent) {
        match event {
            InputEvent::KeyDown { code, text, repeat } => self.key_down(code, text.as_deref(), repeat),
            InputEvent::KeyUp(code) => {
                self.platform.keys.remove(&code);
                self.key_released(code);
            }
            InputEvent::Alt(on) => self.platform.alt = on,
            InputEvent::Focus(_) => self.release_all_keys(),
            InputEvent::CursorMoved(_) | InputEvent::Button(_) | InputEvent::Wheel(_) | InputEvent::Middle(_) => {
                // The texture editor's panel takes its clicks and wheel.
                if crate::enh::texed::mouse(self, &event) {
                    return;
                }
                let now = self.now();
                // A move's real-time stamp (0x50B492 stores 0x8651A8 in
                // 0x83A9CC when the cursor is not where it was drawn).
                let moved = matches!(event, InputEvent::CursorMoved(p) if self.platform.mouse.at != Some(p));
                crate::input::mouse::apply_mouse(&mut self.platform.mouse, &mut self.platform.mouse_state, &event, now);
                if moved {
                    self.platform.mouse.moved_real = self.real_now();
                }
            }
        }
    }

    /// The focus changed: every held key let go (as its release would),
    /// the Alt modifier and the support hotkey's Ctrl cleared.
    pub(crate) fn release_all_keys(&mut self) {
        let held: Vec<KeyCode> = self.platform.keys.drain().collect();
        for code in held {
            self.key_released(code);
        }
        self.platform.alt = false;
        crate::shell::support::modifiers(false);
    }

    /// A key pressed: the typed text to the screens that take it, the key
    /// itself (not its auto-repeats) to the game, then held.
    pub fn key_down(&mut self, code: KeyCode, text: Option<&str>, repeat: bool) {
        // Alt+Enter toggles the Screen Mode anywhere (clone option). Only
        // the keyboard's Enter with the system's Alt modifier: a
        // controller's Select (which presses Enter on the menus, `pad_frame`)
        // never goes through here.
        if !repeat && matches!(code, KeyCode::Enter | KeyCode::NumpadEnter) && self.platform.alt {
            self.settings.fullscreen = !self.settings.fullscreen;
            let _ = self.settings.save();
            self.platform.keys.insert(code);
            return;
        }
        // The texture editor (`--editor` only; docs/modding/texture-editor.md).
        if crate::enh::texed::key(code, text, repeat) {
            return;
        }
        ob_settings::pad::extras::set_prompt(None);
        // The shared world's chat strip (#761): G opens its typing line; while open every key is text and none
        // reaches the car (nothing is held for it).
        if self.world_chat_key(code, text, repeat) {
            return;
        }
        // The Game Room's chat box (#757): Tab focuses it, typed text goes into its line while it has the focus (the
        // letters' own key events must not act on the room), Ctrl+V pastes with On-Screen Keys and Paste on, Page Up /
        // Down scroll the history.
        if self.chat_screen() {
            let held = |a: KeyCode, b: KeyCode| self.platform.keys.contains(&a) || self.platform.keys.contains(&b);
            let paste = (code == KeyCode::KeyV && held(KeyCode::ControlLeft, KeyCode::ControlRight))
                || (code == KeyCode::Insert && held(KeyCode::ShiftLeft, KeyCode::ShiftRight));
            if paste && self.settings.enh.pad.text_entry && !repeat && self.lan_room_chat_on() {
                if let Some(t) = clipboard_text() {
                    self.lan_room_chat_paste(&t);
                }
                self.platform.keys.insert(code);
                return;
            }
            if (code == KeyCode::PageUp || code == KeyCode::PageDown) && self.lan_room_chat_on() {
                self.lan_room_chat_scroll(code == KeyCode::PageUp, 3);
                self.platform.keys.insert(code);
                return;
            }
            if code == KeyCode::Tab && !repeat && self.lan_room_chat_tab() {
                self.platform.keys.insert(code);
                return;
            }
            let took = if code == KeyCode::Backspace { self.lan_room_chat_type(true, None) } else { text.is_some_and(|t| self.lan_room_chat_type(false, Some(t))) };
            if took {
                self.platform.keys.insert(code);
                return;
            }
        }
        // MC_Main's name editor takes the typed text (0x551280); Backspace
        // edits there.
        if let Mode::Menu(Menu::McMain(m)) = &mut self.mode
            && m.step == McStep::Name
        {
            // On-Screen Keys and Paste (opt-in): Tab shows or hides the keys, Ctrl+V and Shift+Insert paste.
            if self.settings.enh.pad.text_entry && !repeat {
                let held = |a: KeyCode, b: KeyCode| self.platform.keys.contains(&a) || self.platform.keys.contains(&b);
                let paste = (code == KeyCode::KeyV && held(KeyCode::ControlLeft, KeyCode::ControlRight))
                    || (code == KeyCode::Insert && held(KeyCode::ShiftLeft, KeyCode::ShiftRight));
                if code == KeyCode::Tab {
                    m.toggle_osk();
                    self.platform.keys.insert(code);
                    return;
                }
                if paste {
                    if let Some(t) = clipboard_text() {
                        m.paste(&t);
                    }
                    self.platform.keys.insert(code);
                    return;
                }
            }
            if code == KeyCode::Backspace {
                m.char('\u{8}');
                return;
            }
            if let Some(text) = text {
                text.chars().for_each(|c| m.char(c));
            }
        }
        // The LAN tab's join code box (online play on): typed text, and with On-Screen Keys and Paste on, Tab and paste.
        if matches!(self.mode, Mode::Menu(Menu::LanOnline(_))) {
            if self.settings.enh.pad.text_entry && !repeat {
                let held = |a: KeyCode, b: KeyCode| self.platform.keys.contains(&a) || self.platform.keys.contains(&b);
                let paste = (code == KeyCode::KeyV && held(KeyCode::ControlLeft, KeyCode::ControlRight))
                    || (code == KeyCode::Insert && held(KeyCode::ShiftLeft, KeyCode::ShiftRight));
                if code == KeyCode::Tab {
                    self.lan_online_toggle_keys();
                    self.platform.keys.insert(code);
                    return;
                }
                if paste {
                    if let Some(t) = clipboard_text() {
                        self.lan_online_paste(&t);
                    }
                    self.platform.keys.insert(code);
                    return;
                }
            }
            if code == KeyCode::Backspace {
                self.lan_online_type(true, None);
                return;
            }
            self.lan_online_type(false, text);
        }
        // UG_LS_Splash: WM_CHAR (0x5CCD7B) goes to the cheat codes' input
        // (0x55DBE0 → 0x57B8C0).
        if matches!(self.mode, Mode::Menu(Menu::Splash(_)))
            && let Some(text) = text
        {
            text.chars().for_each(|c| self.cheat_char(c));
        }
        if !repeat && let Err(e) = self.key(code, &mut || {}) {
            eprintln!("{e:#}");
            self.mode = self.dialog(&format!("{e}"), self.icon_menu(MenuKind::Main));
        }
        self.platform.keys.insert(code);
    }
}

/// The clipboard's text for a paste (the tests put theirs in `TEST_CLIPBOARD`: no test reads the player's).
fn clipboard_text() -> Option<String> {
    #[cfg(feature = "test-hooks")]
    if crate::dev_hooks::unit_tests() {
        return TEST_CLIPBOARD.with(|c| c.borrow().clone());
    }
    ob_menus::diag::clipboard::paste_text()
}

#[cfg(feature = "test-hooks")]
thread_local! {
    pub static TEST_CLIPBOARD: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}
