//! The Import dialog (the Mod page's Import row, File ▸ Import…, Ctrl+Shift+I): a file from another tool, the
//! verdict list for it (the lines of the checks list: a lamp and a sentence each) and Import, which brings it into
//! the open mod through [`ob_studio::import`]. Nothing is written before Import, and an error among the verdicts
//! keeps Import off.
//!
//! Keys and pad: Tab / ↓ and Shift+Tab / ↑ (D-pad) move between File, Import and Cancel; Enter / A takes the
//! focused one (in the field: Import); Esc / B cancels.

use std::path::{Path, PathBuf};

use egui::{Align2, Color32, CornerRadius, Rect, RichText, Stroke, StrokeKind, UiBuilder, pos2, vec2};
use ob_look::lamp::Mark;
use ob_studio::import::{self, Verdict};
use ob_studio::session::Level;

use crate::editor::theme::{self, TITLE, font, rgb, tokens};

use super::draw;
use super::words;

/// The dialog's controls, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    File,
    Import,
    Cancel,
}

impl Part {
    pub const ALL: [Part; 3] = [Part::File, Part::Import, Part::Cancel];
}

/// What the dialog asks of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Import(PathBuf),
    Cancel,
}

/// The lamp of a verdict.
pub fn mark(l: Level) -> Mark {
    match l {
        Level::Info => Mark::Ok,
        Level::Warning => Mark::Warn,
        Level::Error => Mark::Error,
    }
}

/// The most verdicts the card lists (the rest are said in a count); fewer when the window is short.
pub const SHOWN: usize = 12;

/// Height of one verdict row for `lines` wrapped text lines.
fn row_height(lines: f32) -> f32 {
    (lines * 19.0 + 9.0).max(28.0)
}

/// The verdicts in the order the card lists them: what stops the import, then what is taken, then what is not.
pub fn listed(verdicts: &[Verdict], failed: Option<&Verdict>) -> Vec<Verdict> {
    let mut v: Vec<Verdict> = failed.into_iter().chain(verdicts.iter()).cloned().collect();
    v.sort_by_key(|x| match x.level {
        Level::Error => 0,
        Level::Info => 1,
        Level::Warning if !x.text.starts_with(words::IMPORT_NOT_TAKEN) => 2,
        Level::Warning => 3,
    });
    v
}

/// The open dialog.
#[derive(Clone, Debug, Default)]
pub struct Dialog {
    /// The file to bring in, as typed.
    pub path: String,
    pub focus: usize,
    /// Why the last Import did not bring the file in (the disk's reasons; the rest show as verdicts).
    pub failed: Option<String>,
    /// The importer that reads the file and what it found, read again only when the path changes.
    checked: Option<(String, Option<&'static str>, Vec<Verdict>)>,
}

impl Dialog {
    pub fn new() -> Dialog {
        Dialog::default()
    }

    pub fn part(&self) -> Part {
        Part::ALL[self.focus.min(Part::ALL.len() - 1)]
    }

    pub fn step(&mut self, d: i32) {
        let n = Part::ALL.len() as i32;
        self.focus = (self.focus as i32 + d).rem_euclid(n) as usize;
    }

    /// The importer's name and the verdicts for the typed path, in the mod in `mod_dir`.
    pub fn check(&mut self, mod_dir: &Path) -> (Option<&'static str>, Vec<Verdict>) {
        let key = self.path.trim().to_string();
        if let Some((k, n, v)) = &self.checked
            && *k == key
        {
            return (*n, v.clone());
        }
        let (n, v) = import::inspect(Path::new(&key), mod_dir);
        self.checked = Some((key, n, v.clone()));
        (n, v)
    }

    /// Forget what was read (the mod changed on disk).
    pub fn forget(&mut self) {
        self.checked = None;
    }

    /// Enter / A: what the focused control does.
    pub fn activate(&mut self, mod_dir: &Path) -> Option<Ask> {
        match self.part() {
            Part::Cancel => Some(Ask::Cancel),
            _ => self.try_import(mod_dir),
        }
    }

    /// Import: the file to bring in, or nothing (the verdicts say why).
    pub fn try_import(&mut self, mod_dir: &Path) -> Option<Ask> {
        self.failed = None;
        let (r, v) = self.check(mod_dir);
        (r.is_some() && import::importable(&v)).then(|| Ask::Import(PathBuf::from(self.path.trim())))
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, screen: Rect, mod_dir: &Path, focused: bool) -> Option<Ask> {
        let t = tokens();
        let mut ask = None;
        let (reader, verdicts) = self.check(mod_dir);
        let area = egui::Area::new(egui::Id::unique("studio.import"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .fade_in(false)
            .interactable(true);
        area.show(ui.ctx(), |ui| {
            let p = ui.painter().clone();
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(150));
            let _ = draw::named(ui.interact(screen, egui::Id::unique("studio.import.scrim"), egui::Sense::click()), words::IMPORT_TITLE);
            let w = (screen.width() - 48.0).min(600.0);
            let field_w = w - 48.0;
            let fail = self.failed.clone().map(|f| Verdict::new(Level::Error, f));
            let shown = listed(&verdicts, fail.as_ref());
            // Every verdict wraps at the card's width; rows are listed while the window has the height, the rest is counted.
            let text_w = w - 24.0 - 28.0 - 24.0;
            let galleys: Vec<_> = shown
                .iter()
                .map(|v| ui.painter().layout(v.text.clone(), font("body", 14.0), rgb(t.ink), text_w))
                .collect();
            // Title and line, the file, "Read as", the buttons.
            let fixed = 62.0 + 24.0 + 64.0 + 30.0 + 12.0 + 56.0;
            let room = screen.height() - 16.0 - fixed;
            let mut heights = Vec::new();
            let mut used = 0.0;
            for g in galleys.iter().take(SHOWN) {
                let hh = row_height(g.rows.len() as f32);
                let more_row = if heights.len() + 1 < shown.len() { 28.0 } else { 0.0 };
                if used + hh + more_row > room && !heights.is_empty() {
                    break;
                }
                heights.push(hh);
                used += hh;
            }
            let hidden = shown.len() - heights.len();
            let rows_h = used + if hidden > 0 { 28.0 } else { 0.0 };
            let h = fixed + rows_h;
            let card = Rect::from_center_size(screen.center(), vec2(w, h.min(screen.height() - 16.0)));
            let under = t.dialog;
            p.rect_filled(card, 8.0, rgb(under));
            p.rect_filled(
                Rect::from_min_size(card.min, vec2(4.0, card.height())),
                CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 },
                rgb(t.lime),
            );
            p.text(card.left_top() + vec2(24.0, 32.0), Align2::LEFT_CENTER, words::t(words::IMPORT_TITLE), font(TITLE, 22.0), rgb(t.ink));
            p.text(
                card.left_top() + vec2(24.0, 62.0),
                Align2::LEFT_CENTER,
                words::t(words::IMPORT_LINE),
                font("body", 14.0),
                rgb(t.dim),
            );
            let mut y = card.top() + 86.0;
            p.text(pos2(card.left() + 24.0, y + 8.0), Align2::LEFT_CENTER, words::t(words::FILE), font("body", 14.0), rgb(t.dim));
            let r = Rect::from_min_size(pos2(card.left() + 24.0, y + 20.0), vec2(field_w, 36.0));
            p.rect_filled(r, 4.0, theme::over(t.field, under));
            p.rect_stroke(r, 4.0, Stroke::new(1.0, theme::over(t.field_edge, under)), StrokeKind::Inside);
            let te = egui::TextEdit::singleline(&mut self.path)
                .frame(egui::Frame::NONE)
                .font(font("body", 15.0))
                .hint_text(RichText::new(words::t(words::IMPORT_FILE_HINT)).color(rgb(t.placeholder)));
            let resp = ui.put(r.shrink2(vec2(10.0, 6.0)), te);
            if resp.gained_focus() || resp.clicked() {
                self.focus = 0;
            }
            if self.focus == 0 && !resp.has_focus() {
                resp.request_focus();
            }
            if self.focus == 0 && focused {
                p.rect_stroke(r.expand(2.0), 6.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
            }
            y += 64.0;
            let read = match reader {
                Some(n) => format!("{} {}", words::t(words::IMPORT_READ_AS), words::t(n)),
                None => String::new(),
            };
            p.text(pos2(card.left() + 24.0, y + 8.0), Align2::LEFT_CENTER, read, font("body", 14.0), rgb(t.dim));
            y += 30.0;
            // The verdict list: the checks list's own lamps.
            let time = ui.input(|i| i.time) as f32;
            let mut clip = p.clone();
            clip.set_clip_rect(Rect::from_min_max(pos2(card.left() + 8.0, y), pos2(card.right() - 8.0, card.bottom())));
            let mut ry = y;
            for ((v, g), hh) in shown.iter().zip(galleys).zip(&heights) {
                let cy = ry + 14.0;
                draw::lamp(&clip, pos2(card.left() + 34.0, cy), 10.0, mark(v.level), time);
                clip.galley(pos2(card.left() + 52.0, ry + 4.0), g, rgb(t.ink));
                ry += hh;
            }
            if hidden > 0 {
                let more = format!("{} +{}", words::t(words::IMPORT_MORE), hidden);
                clip.text(pos2(card.left() + 52.0, ry + 14.0), Align2::LEFT_CENTER, more, font("body", 14.0), rgb(t.dim));
            }
            y += rows_h + 12.0;
            let buttons = Rect::from_min_size(pos2(card.left() + 24.0, y), vec2(field_w, 40.0));
            ui.scope_builder(UiBuilder::new().max_rect(buttons), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().button_padding = vec2(18.0, 8.0);
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let ok = reader.is_some() && import::importable(&verdicts);
                    let c = ui.add_enabled(ok, theme::main_action(words::t(words::IMPORT_TITLE)).min_size(vec2(0.0, 36.0)));
                    let x = ui.add(draw::pill(ob_look::words::t(ob_look::words::CANCEL)));
                    for (part, resp) in [(Part::Import, &c), (Part::Cancel, &x)] {
                        if self.part() == part && focused {
                            p.rect_stroke(resp.rect.expand(3.0), 8.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
                        }
                    }
                    if c.clicked() {
                        self.focus = 1;
                        ask = self.try_import(mod_dir);
                    }
                    if x.clicked() {
                        ask = Some(Ask::Cancel);
                    }
                });
            });
        });
        ask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_lists_errors_then_what_is_taken_then_what_is_not() {
        let v = vec![
            Verdict::new(Level::Warning, "Not taken: a"),
            Verdict::new(Level::Info, "Takes 1"),
            Verdict::new(Level::Warning, "Not taken: b"),
            Verdict::new(Level::Info, "Reads 2"),
            Verdict::new(Level::Warning, "A clash"),
        ];
        let failed = Verdict::new(Level::Error, "disk");
        let l = listed(&v, Some(&failed));
        let texts: Vec<&str> = l.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["disk", "Takes 1", "Reads 2", "A clash", "Not taken: a", "Not taken: b"]);
    }
}
