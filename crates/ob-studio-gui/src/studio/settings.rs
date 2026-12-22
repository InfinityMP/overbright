//! The Settings page: Studio's own settings, kept for every mod in `studio-settings.toml` (the world view's
//! choice, the window's UI size, high contrast, reduced motion). Each setting is a row of choices; ↑ ↓ move between
//! rows, ← → change the choice, Enter (A) takes the next one. The rows are drawn in two columns, so the page fits
//! the smallest window.

use egui::{Align2, Rect, Stroke, pos2, vec2};

use crate::editor::theme::{TITLE, font, rgb, tokens};
use crate::editor::weak::{self, Pref};

use super::access::{self, UiSize};
use super::draw;
use super::focus;
use super::words;

/// One setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    WorldView,
    UiSize,
    HighContrast,
    ReducedMotion,
    PerfOverlay,
    /// Opens the keys and pads section.
    Keys,
}

pub const ROWS: [Row; 6] =
    [Row::WorldView, Row::UiSize, Row::HighContrast, Row::ReducedMotion, Row::PerfOverlay, Row::Keys];

impl Row {
    pub fn title(self) -> &'static str {
        match self {
            Row::WorldView => words::t(words::WORLD_VIEW),
            Row::UiSize => words::t(words::UI_SIZE),
            Row::HighContrast => words::t(words::HIGH_CONTRAST),
            Row::ReducedMotion => words::t(words::REDUCED_MOTION),
            Row::PerfOverlay => words::t(words::PERF_OVERLAY),
            Row::Keys => words::t(words::KEYS_AND_PADS),
        }
    }

    pub fn line(self) -> &'static str {
        match self {
            Row::WorldView => words::t(words::WORLD_VIEW_LINE),
            Row::UiSize => words::t(words::UI_SIZE_LINE),
            Row::HighContrast => words::t(words::HIGH_CONTRAST_LINE),
            Row::ReducedMotion => words::t(words::REDUCED_MOTION_LINE),
            Row::PerfOverlay => words::t(words::PERF_OVERLAY_LINE),
            Row::Keys => words::t(words::KEYS_AND_PADS_LINE),
        }
    }

    /// The choices, in order.
    pub fn options(self) -> Vec<&'static str> {
        match self {
            Row::WorldView => Pref::ALL.iter().map(|p| p.label()).collect(),
            Row::UiSize => UiSize::ALL.iter().map(|s| s.label()).collect(),
            Row::HighContrast | Row::ReducedMotion | Row::PerfOverlay => vec![words::t(words::OFF), words::t(words::ON)],
            Row::Keys => vec![words::t(words::KEYS_CHANGE)],
        }
    }

    /// The choice in force (an index into [`Row::options`]).
    pub fn current(self) -> usize {
        let a = access::current();
        match self {
            Row::WorldView => Pref::ALL.iter().position(|p| *p == weak::pref()).unwrap_or(0),
            Row::UiSize => UiSize::ALL.iter().position(|s| *s == a.ui_size).unwrap_or(0),
            Row::HighContrast => usize::from(a.high_contrast),
            Row::ReducedMotion => usize::from(a.reduced_motion),
            Row::PerfOverlay => usize::from(a.perf_overlay),
            Row::Keys => 0,
        }
    }
}

/// The player took choice `.1` of row `.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Act(pub Row, pub usize);

/// The page's state: the focused row, and where the rows were drawn.
#[derive(Default)]
pub struct Page {
    pub focus: usize,
    /// Each row's block as last drawn (the layout check reads them).
    pub drawn: Vec<Rect>,
    /// The keys and pads section is open.
    pub in_keys: bool,
    pub keys: super::keys_page::KeysPage,
}

/// A row block's largest and smallest height (the page's height shares out between the rows), the head's height,
/// and the gap between the two columns.
const BLOCK_H: f32 = 140.0;
const BLOCK_MIN: f32 = 100.0;
const HEAD: f32 = 84.0;
const COLUMN_GAP: f32 = 32.0;

impl Page {
    pub fn step_focus(&mut self, d: i32) -> bool {
        if self.in_keys {
            return self.keys.step_row(d);
        }
        let to = (self.focus as i32 + d).clamp(0, ROWS.len() as i32 - 1) as usize;
        let moved = to != self.focus;
        self.focus = to;
        moved
    }

    /// ← → on the focused row: the previous or the next choice (not past the ends).
    pub fn change(&mut self, d: i32) -> Option<Act> {
        if self.in_keys {
            self.keys.step_cell(d);
            return None;
        }
        let row = ROWS[self.focus.min(ROWS.len() - 1)];
        let n = row.options().len() as i32;
        let to = row.current() as i32 + d;
        (0..n).contains(&to).then_some(Act(row, to as usize))
    }

    /// Enter (A) on the focused row: the next choice, round to the first.
    pub fn activate(&mut self) -> Option<Act> {
        if self.in_keys {
            if self.keys.activate() == Some(super::keys_page::Out::Close) {
                self.in_keys = false;
            }
            return None;
        }
        let row = ROWS[self.focus.min(ROWS.len() - 1)];
        Some(Act(row, (row.current() + 1) % row.options().len()))
    }

    /// Esc / B: cancel a waiting key or a clash, then leave the keys section. True when it did something.
    pub fn back(&mut self) -> bool {
        if !self.in_keys {
            return false;
        }
        if !self.keys.back() {
            self.in_keys = false;
        }
        true
    }

    /// A pad button the keys section takes for itself (a button waited for, the clash banner). True when taken.
    pub fn pad(&mut self, b: super::nav::Pad) -> bool {
        if !self.in_keys {
            return false;
        }
        if self.keys.capturing() {
            return self.keys.capture_pad(b);
        }
        if self.keys.banner.is_some() {
            match b {
                super::nav::Pad::Left => _ = self.keys.step_cell(-1),
                super::nav::Pad::Right => _ = self.keys.step_cell(1),
                super::nav::Pad::A => _ = self.keys.activate(),
                super::nav::Pad::B => _ = self.keys.back(),
                _ => {}
            }
            return true;
        }
        false
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool) -> Option<Act> {
        if self.in_keys {
            self.drawn.clear();
            if self.keys.draw(ui, inner, focused) == Some(super::keys_page::Out::Close) {
                self.in_keys = false;
            }
            self.drawn = self.keys.drawn.clone();
            return None;
        }
        let t = tokens();
        let p = ui.painter().clone();
        p.text(
            inner.left_top(),
            Align2::LEFT_TOP,
            super::workspace::Workspace::Settings.name(),
            font(TITLE, 34.0),
            rgb(t.lime),
        );
        p.text(
            inner.left_top() + vec2(0.0, 46.0),
            Align2::LEFT_TOP,
            words::t(words::SETTINGS_PAGE),
            font("body", 14.0),
            rgb(t.dim),
        );
        let col_w = ((inner.width() - COLUMN_GAP) / 2.0).clamp(240.0, 560.0);
        // The window's size at the system's scale, for the UI size it has room for.
        let ctx = ui.ctx();
        let size = ctx.content_rect().size() * ctx.pixels_per_point() / ctx.native_pixels_per_point().unwrap_or(1.0);
        let room = super::layout::room(size.x, size.y);
        let mut act = None;
        self.drawn.clear();
        let per_col = ROWS.len().div_ceil(2) as f32;
        let bh = ((inner.height() - HEAD) / per_col).clamp(BLOCK_MIN, BLOCK_H);
        for (i, row) in ROWS.into_iter().enumerate() {
            let at = pos2(
                inner.left() + (i % 2) as f32 * (col_w + COLUMN_GAP),
                inner.top() + HEAD + (i / 2) as f32 * bh,
            );
            let block = Rect::from_min_size(at, vec2(col_w, bh - 12.0));
            self.drawn.push(block);
            let on = focused && self.focus == i;
            if on {
                focus::fill(&p, block.expand(4.0));
            }
            p.text(at, Align2::LEFT_TOP, row.title(), font("body", 13.0), rgb(t.dim));
            let now = row.current();
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(Rect::from_min_size(at + vec2(0.0, 22.0), vec2(col_w, 40.0))),
                |ui| {
                    ui.horizontal(|ui| {
                        for (k, name) in row.options().into_iter().enumerate() {
                            let mut b = draw::pill(name);
                            if k == now {
                                b = b.stroke(Stroke::new(2.0, rgb(t.lime)));
                            }
                            if ui.add(b).clicked() {
                                act = Some(Act(row, k));
                            }
                        }
                    });
                },
            );
            let line = match access::current().ui_size.factor().filter(|_| row == Row::UiSize) {
                Some(f) if f > room => words::ui_size_room((f * 100.0) as u32, (room * 100.0) as u32),
                _ => row.line().to_string(),
            };
            let g = p.layout(line, font("body", 13.0), rgb(t.dim), col_w);
            p.galley(at + vec2(0.0, 62.0), g, rgb(t.dim));
            if on {
                focus::ring(&p, block.expand(4.0));
            }
        }
        act
    }
}
