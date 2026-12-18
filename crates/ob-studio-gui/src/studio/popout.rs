//! Pop-out docks and the shading mode (docs/modding/studio.md, "Windows and shading"): Studio's side of the extra
//! windows. A dock popped out is drawn in its own window ([`Studio::popout_frame`]), the window it left shows a note
//! with a Dock back button; keys and pad buttons that reach a pop-out are read here. The program opens, moves and
//! closes the windows from [`Studio::windows`] and reports where they stand ([`Studio::popout_placed`]).

use egui::{Align2, Rect, Stroke, pos2, vec2};

use super::draw;
use super::nav::{Area, Pad};
use super::shell::{BottomTab, Studio};
use super::windows::{Dock as Pop, Placement, Shade};
use super::words;
use super::workspace::Workspace;
use crate::editor::theme::{SEMI, font, rgb, tokens};
use ob_look::legends::InputKind;

/// The header row of a pop-out: its name and the Dock back button.
const HEADER_H: f32 = 36.0;

impl Studio {
    // --- shading ---------------------------------------------------------------------------------------------

    /// The shading mode of the view the window shows now.
    pub fn shade(&self) -> Shade {
        self.windows.shade(self.nav.workspace)
    }

    /// Choose the shading mode of the current workspace's 3D view (kept per view, saved with the windows).
    pub fn set_shade(&mut self, s: Shade) {
        let ws = self.nav.workspace;
        if super::windows::SHADED_VIEWS.contains(&ws) && self.windows.shade(ws) != s {
            self.windows.set_shade(ws, s);
            self.windows_dirty = true;
        }
    }

    /// F8: the next shading mode.
    pub fn next_shade(&mut self) {
        let n = self.shade().next();
        self.set_shade(n);
    }

    /// Hand the view's renderer the mode of the workspace shown (before each frame).
    pub(super) fn apply_shade(&mut self) {
        let code = self.shade().code();
        if let Some(h) = self.editor.as_mut() {
            h.app.panels.viewport.set_shade(code);
        }
    }

    /// The View menu's Shading items.
    pub(super) fn shading_menu(&mut self, ui: &mut egui::Ui) {
        let can = super::windows::SHADED_VIEWS.contains(&self.nav.workspace) && self.editing();
        ui.add_enabled_ui(can, |ui| {
            ui.menu_button(words::t(words::SHADING), |ui| {
                let now = self.shade();
                for s in Shade::ALL {
                    let sc = if s == Shade::Game { words::F8 } else { "" };
                    if ui.add(egui::Button::selectable(now == s, s.name()).shortcut_text(sc)).clicked() {
                        self.set_shade(s);
                        ui.close();
                    }
                }
            });
        });
    }

    // --- pop-outs --------------------------------------------------------------------------------------------

    pub fn popped(&self, d: Pop) -> bool {
        self.windows.is_open(d)
    }

    pub fn pop_out(&mut self, d: Pop) {
        if self.windows.pop_out(d) {
            self.windows_dirty = true;
        }
    }

    pub fn dock_back(&mut self, d: Pop) {
        if self.windows.dock_back(d) {
            self.windows_dirty = true;
        }
    }

    /// Tell egui every pop-out's window is still wanted (a window not named in the main pass's frame is forgotten,
    /// with its focus and scroll positions).
    pub(super) fn declare_popouts(&self, ctx: &egui::Context) {
        for d in self.windows.open.iter().copied() {
            ctx.show_viewport_deferred(d.viewport_id(), egui::ViewportBuilder::default().with_title(d.name()), |_, _| {});
        }
    }

    /// The dock the focus is in, when it is one that can pop out.
    pub fn focused_dock(&self) -> Option<Pop> {
        let editing = self.editing();
        match self.nav.area {
            Area::View if editing => Some(Pop::View),
            Area::Left if editing && self.nav.workspace == Workspace::Runs => Some(Pop::Runs),
            Area::Bottom if self.bottom_tab == BottomTab::Log => Some(Pop::Log),
            Area::Right if self.dock_tab() == super::focus::RightTab::Browser => Some(Pop::Browser),
            _ => None,
        }
    }

    /// Ctrl+Shift+P: the focused dock out into its own window.
    pub fn pop_out_focused(&mut self) {
        if let Some(d) = self.focused_dock() {
            self.pop_out(d);
        }
    }

    /// The program reports where pop-out `d` stands (its outer position and inner size in physical pixels, the
    /// monitor it is on). True when that is news (the file wants saving).
    pub fn popout_placed(&mut self, d: Pop, p: Placement) -> bool {
        let news = self.windows.place(d, p);
        self.windows_dirty |= news;
        news
    }

    /// The note a window shows where a popped-out dock was, with its Dock back button.
    pub(super) fn popped_note(&mut self, ui: &mut egui::Ui, r: Rect, d: Pop) {
        let t = tokens();
        let p = ui.painter().with_clip_rect(r);
        p.text(
            r.center() - vec2(0.0, 22.0),
            Align2::CENTER_CENTER,
            format!("{}: {}", d.name(), words::t(words::IN_OWN_WINDOW)),
            draw::label_font(15.0),
            rgb(t.dim),
        );
        let b = Rect::from_center_size(r.center() + vec2(0.0, 16.0), vec2(150.0, 28.0));
        if ui.put(b, crate::editor::theme::main_action(words::t(words::DOCK_BACK))).clicked() {
            self.dock_back(d);
        }
    }

    // --- the pop-out's own window ----------------------------------------------------------------------------

    /// A pad button pressed while pop-out `d` has the focus. B docks it back; the others reach it as the keys a
    /// keyboard has there (↑ ↓ ← → Enter, PgUp PgDn). True when the window wants a frame.
    pub fn popout_pad(&mut self, d: Pop, b: Pad, kind: InputKind) -> bool {
        self.nav.input = kind;
        if b == Pad::B {
            self.dock_back(d);
            return true;
        }
        self.pop_pad.push(b);
        true
    }

    /// The keys of a pop-out's frame: the pad's buttons as keys, then Esc (not while typing, and not in the view,
    /// where the editor keeps it) and Ctrl+Shift+P dock it back. True when it was asked to dock back.
    fn popout_take_keys(&mut self, d: Pop, raw: &mut egui::RawInput) -> bool {
        let mods = egui::Modifiers::NONE;
        for b in std::mem::take(&mut self.pop_pad) {
            let key = match b {
                Pad::Up => egui::Key::ArrowUp,
                Pad::Down => egui::Key::ArrowDown,
                Pad::Left => egui::Key::ArrowLeft,
                Pad::Right => egui::Key::ArrowRight,
                Pad::A => egui::Key::Enter,
                Pad::LB => egui::Key::PageUp,
                Pad::RB => egui::Key::PageDown,
                _ => continue,
            };
            for pressed in [true, false] {
                raw.events.push(egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: mods });
            }
        }
        let typing = self.ctx.egui_wants_keyboard_input();
        let mut back = false;
        let mut steps = vec![];
        let mut runs_key = None;
        raw.events.retain(|e| match e {
            egui::Event::Key { key, pressed: true, modifiers, .. } if super::bindings::hit("pop_out", *key, modifiers) => {
                back = true;
                false
            }
            egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } if !typing && d != Pop::View => {
                back = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if d == Pop::Runs && !typing && !modifiers.command && !modifiers.alt =>
            {
                match key {
                    egui::Key::ArrowUp => steps.push(-1),
                    egui::Key::ArrowDown => steps.push(1),
                    egui::Key::Enter => runs_key = Some(*key),
                    _ => match super::bindings::runs_action(*key, modifiers) {
                        Some(canonical) => runs_key = Some(canonical),
                        None => return true,
                    },
                }
                false
            }
            _ => true,
        });
        if runs_key.is_some() && self.runs.row_focused(&self.ctx) {
            self.runs.key = runs_key;
        }
        for s in steps {
            self.runs.step(&self.ctx, s);
        }
        back
    }

    /// One frame of pop-out `d`'s window: its name and Dock back, then the dock's own content. Its texture changes
    /// are kept for the next paint, as the window's are. The second value is true when it asked to dock back.
    pub fn popout_frame(&mut self, d: Pop, mut raw: egui::RawInput) -> (egui::FullOutput, bool) {
        self.sync_editor();
        self.apply_shade();
        let mut back = self.popout_take_keys(d, &mut raw);
        let ctx = self.ctx.clone();
        let mut full = ctx.run_ui(raw, |ui| back |= self.popout_ui(ui, d));
        self.textures.0.append(std::mem::take(&mut full.textures_delta));
        if back {
            self.dock_back(d);
        }
        (full, back)
    }

    fn popout_ui(&mut self, ui: &mut egui::Ui, d: Pop) -> bool {
        let t = tokens();
        let screen = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(screen, 0.0, draw::page_fill());
        let head = Rect::from_min_size(screen.min, vec2(screen.width(), HEADER_H));
        p.rect_filled(head, 0.0, draw::panel_fill());
        p.line_segment([head.left_bottom(), head.right_bottom()], Stroke::new(1.0, draw::rule()));
        p.text(
            pos2(head.left() + 12.0, head.center().y),
            Align2::LEFT_CENTER,
            d.name(),
            font(SEMI, 15.0),
            rgb(t.ink),
        );
        let mut back = false;
        let b = Rect::from_center_size(pos2(head.right() - 84.0, head.center().y), vec2(150.0, 26.0));
        if ui.put(b, crate::editor::theme::main_action(words::t(words::DOCK_BACK))).clicked() {
            back = true;
        }
        let body = Rect::from_min_max(pos2(screen.left() + 12.0, head.bottom() + 4.0), screen.max - vec2(12.0, 6.0));
        let editing = self.editing();
        match d {
            Pop::Runs => self.runs_left(ui, body),
            Pop::Log if editing => self.editor_bottom(ui, body, super::world::EditorBody::Log),
            Pop::Log => {
                p.text(body.left_top(), Align2::LEFT_TOP, words::t(words::NOTHING_LOGGED), draw::label_font(15.0), rgb(t.dim));
            }
            Pop::Browser => self.browser_draw(ui, body, false, true),
            Pop::View if editing => {
                let ctx = ui.ctx().clone();
                if let Some(app) = self.editor_app() {
                    app.begin_frame(&ctx);
                }
                self.editor_view_in(ui, screen.with_min_y(head.bottom()), None);
                if let Some(app) = self.editor_app() {
                    app.end_frame(&ctx);
                }
            }
            Pop::View => {
                p.text(body.center(), Align2::CENTER_CENTER, words::t(words::VIEW_PLACEHOLDER), draw::label_font(15.0), rgb(t.dim));
            }
        }
        back
    }
}
