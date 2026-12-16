//! The system clipboard for the windows' text fields (Studio and the map editor): it goes through
//! `ob_menus::diag::clipboard` (native on Linux, the system's own tools as a fallback); egui-winit is built
//! without its clipboard feature, so inside the program it keeps only a private clipboard and this module joins it to
//! the system's: a paste shortcut first reads the system clipboard into it, and what the window copies is also put on
//! the system clipboard. A machine whose clipboard cannot be reached keeps working as before (copy and paste inside the window).

use winit::event::{ElementState, WindowEvent};
use std::sync::atomic::{AtomicU8, Ordering};
use winit::keyboard::{Key, NamedKey};

/// Is this window event the paste shortcut (Ctrl+V, Cmd+V, Shift+Insert)?
pub fn is_paste(event: &WindowEvent, mods: egui::Modifiers) -> bool {
    let WindowEvent::KeyboardInput { event, .. } = event else { return false };
    if event.state != ElementState::Pressed {
        return false;
    }
    match &event.logical_key {
        Key::Character(c) => mods.command && !mods.alt && !mods.shift && c.eq_ignore_ascii_case("v"),
        Key::Named(NamedKey::Paste) => true,
        Key::Named(NamedKey::Insert) => mods.shift && !mods.command && !mods.alt,
        _ => false,
    }
}

/// The modifier keys as the window's last `ModifiersChanged` said (bit 0 Ctrl or Cmd, bit 1 Shift, bit 2 Alt).
static MODS: AtomicU8 = AtomicU8::new(0);

fn mods() -> egui::Modifiers {
    let m = MODS.load(Ordering::Relaxed);
    egui::Modifiers { command: m & 1 != 0, ctrl: m & 1 != 0, shift: m & 2 != 0, alt: m & 4 != 0, ..Default::default() }
}

/// Before the event goes to egui: a paste shortcut reads the system clipboard first.
pub fn before_event(state: &mut egui_winit::State, event: &WindowEvent) {
    if let WindowEvent::ModifiersChanged(m) = event {
        let s = m.state();
        MODS.store(
            u8::from(s.control_key() || s.super_key() && cfg!(target_os = "macos"))
                | u8::from(s.shift_key()) << 1
                | u8::from(s.alt_key()) << 2,
            Ordering::Relaxed,
        );
    }
    if is_paste(event, mods())
        && let Some(text) = ob_menus::diag::clipboard::paste_text()
    {
        state.set_clipboard_text(text);
    }
}

/// The text a frame asked to copy (the last one), if any.
pub fn copied(platform: &egui::PlatformOutput) -> Option<String> {
    platform.commands.iter().rev().find_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    })
}

/// After the frame: what it copied goes to the system clipboard too (on a thread: the tools can take a moment).
pub fn after_frame(platform: &egui::PlatformOutput) {
    if let Some(text) = copied(platform) {
        let _ = std::thread::Builder::new().name("clipboard".into()).spawn(move || {
            if let Err(e) = ob_menus::diag::clipboard::copy_text(&text) {
                log::debug!("clipboard: {e}");
            }
        });
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_copied_text_of_a_frame_is_the_one_for_the_system() {
        let mut p = egui::PlatformOutput::default();
        assert_eq!(copied(&p), None);
        p.commands.push(egui::OutputCommand::CopyText("first".into()));
        p.commands.push(egui::OutputCommand::OpenUrl(egui::OpenUrl::same_tab("x")));
        p.commands.push(egui::OutputCommand::CopyText("second".into()));
        assert_eq!(copied(&p).as_deref(), Some("second"));
    }

    #[test]
    fn other_events_are_not_a_paste() {
        let m = egui::Modifiers::COMMAND;
        assert!(!is_paste(&WindowEvent::Focused(true), m));
    }
}
