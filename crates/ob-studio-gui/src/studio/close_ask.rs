//! What is typed and not kept yet (docs/modding/studio.md, "Typed text"). A field of the Mod page and a cell of the
//! Data page are kept as Enter keeps them when the page is left, another mod is opened or the window closes. Text
//! that is not Studio's to take by itself (a refused value, a name in a dialog, a reason for an online server, a
//! save's draft) keeps the window open: it asks, naming where the text is.
//!
//! Keys and pad: ← → (D-pad) or Tab choose, Enter / A takes the ringed button, Esc / B goes back to the text.

use egui::{Align2, Color32, CornerRadius, Rect, Stroke, StrokeKind, UiBuilder, pos2, vec2};
use ob_look::legends::InputKind;

use super::workspace::Workspace;
use super::{Studio, draw, words};
use crate::editor::theme::{self, TITLE, font, rgb, tokens};

/// The question before the window closes with text that is not kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// Where the text is, a line each.
    pub places: Vec<String>,
    /// The page of the first (None: a dialog, which is open over any page).
    page: Option<Workspace>,
    /// Close anyway is the focused button.
    pub close: bool,
}

impl Studio {
    /// Keep what is typed on the Mod and Data pages, as Enter does. False when a value was refused: its field is
    /// still open, with the text.
    pub fn keep_typed(&mut self) -> bool {
        if self.mod_page.editing.is_some()
            && let Some(a) = self.mod_page.activate()
        {
            self.mod_act(a);
        }
        if self.data.editing.is_some() {
            let ask = self.data.activate();
            self.data_ask(ask);
        }
        self.mod_page.editing.is_none() && self.data.editing.is_none()
    }

    /// Before a frame: a page left with a field open has its text kept; a refusal is said where the window is now,
    /// and the text waits on its page.
    pub(super) fn keep_left_pages(&mut self) {
        let left = (self.mod_page.editing.is_some() && self.nav.workspace != Workspace::Mod)
            || (self.data.editing.is_some() && self.nav.workspace != Workspace::Data);
        if !left {
            self.typed_waits = false;
            return;
        }
        if self.typed_waits {
            return;
        }
        if !self.keep_typed() {
            self.typed_waits = true;
            let why = match self.data.editing {
                Some(_) => self.data.note.clone(),
                None => self.mod_page.note.as_ref().map(|n| n.1.clone()),
            };
            self.verdict = why.map(|w| format!("{w} · {}", words::t(words::TEXT_WAITS)));
        }
    }

    /// What is typed or drafted and would be lost with the window, a line each, and the first one's page.
    fn unkept(&self) -> (Vec<String>, Option<Workspace>) {
        let mut v = vec![];
        let mut page = None;
        for (on, w) in [
            (self.mod_page.editing.is_some(), Workspace::Mod),
            (self.data.editing.is_some(), Workspace::Data),
            (self.cars.typing(), Workspace::Cars),
            (self.saves.typing(), Workspace::Saves),
            (self.conflicts.typing(), Workspace::Conflicts),
            (self.extensions.typing(), Workspace::Extensions),
            (self.live.typing(), Workspace::Live),
            (self.automation.is_typing(), Workspace::Automation),
            (self.bench.typing(), Workspace::Bench),
        ] {
            if on {
                page = page.or(Some(w));
                v.push(words::typed_on(w.name()));
            }
        }
        if self.saves.saves.has_draft() {
            page = page.or(Some(Workspace::Saves));
            v.push(words::t(words::UNKEPT_DRAFT).into());
        }
        let mut dialog = |word: &'static str, texts: &[&str]| {
            if texts.iter().any(|t| !t.trim().is_empty()) {
                v.push(words::typed_on(words::t(word)));
            }
        };
        if let Some(d) = &self.new_mod {
            dialog(words::NEW_MOD, &[&d.name]);
        }
        if let Some(d) = &self.strings_form {
            let texts: Vec<&str> = std::iter::once(d.name.as_str()).chain(d.texts.iter().map(String::as_str)).collect();
            dialog(words::DATA, &texts);
        }
        if let Some(d) = &self.live_form {
            dialog(words::LIVE, &d.texts.each_ref().map(String::as_str));
        }
        (v, page)
    }

    /// Before the window closes: true when nothing typed would be lost. Else the question is up.
    pub(super) fn may_close(&mut self) -> bool {
        if self.close_anyway {
            return true;
        }
        self.keep_typed();
        let (places, page) = self.unkept();
        if places.is_empty() {
            return true;
        }
        if self.close_ask.is_none() {
            self.close_ask = Some(Ask { places, page, close: false });
        }
        false
    }

    /// The question answered.
    fn close_answer(&mut self, close: bool) {
        let Some(a) = self.close_ask.take() else { return };
        if close {
            self.close_anyway = true;
            self.quit = self.close_requested();
            self.close_anyway = false;
        } else if let Some(w) = a.page.filter(|w| *w != self.nav.workspace) {
            self.workspace(w);
        }
    }

    /// The question has every key; the window behind it gets none.
    pub(super) fn close_ask_keys(&mut self, raw: &mut egui::RawInput) {
        let mut keys = vec![];
        raw.events.retain(|e| match e {
            egui::Event::Key { key, pressed, .. } => {
                if *pressed {
                    keys.push(*key);
                }
                false
            }
            egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Cut | egui::Event::Copy => false,
            _ => true,
        });
        for k in keys {
            self.nav.input = InputKind::Keyboard;
            self.close_ask_key(k);
        }
    }

    /// One key (or a pad's button as its key).
    pub(super) fn close_ask_key(&mut self, k: egui::Key) {
        let Some(a) = self.close_ask.as_mut() else { return };
        match k {
            egui::Key::ArrowLeft | egui::Key::ArrowRight | egui::Key::Tab => a.close = !a.close,
            egui::Key::Enter => {
                let close = a.close;
                self.close_answer(close);
            }
            egui::Key::Escape => self.close_answer(false),
            _ => {}
        }
    }

    /// Draw the question over the window.
    pub(super) fn close_ask_draw(&mut self, ui: &mut egui::Ui, screen: Rect) {
        let Some(a) = self.close_ask.clone() else { return };
        let t = tokens();
        let focused = self.nav.legend();
        let mut answer = None;
        egui::Area::new(egui::Id::unique("studio.close-ask"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .fade_in(false)
            .interactable(true)
            .show(ui.ctx(), |ui| {
                let p = ui.painter().clone();
                p.rect_filled(screen, 0.0, Color32::from_black_alpha(150));
                let title = words::t(words::CLOSE_ASK);
                let _ = draw::named(
                    ui.interact(screen, egui::Id::unique("studio.close-ask.scrim"), egui::Sense::click()),
                    title,
                );
                let w = (screen.width() - 48.0).min(560.0);
                let lines = p.layout(a.places.join("\n"), font("body", 15.0), rgb(t.ink), w - 48.0);
                let h = (60.0 + lines.size().y + 24.0 + 56.0).min(screen.height() - 16.0);
                let card = Rect::from_center_size(screen.center(), vec2(w, h));
                p.rect_filled(card, 8.0, rgb(t.dialog));
                p.rect_filled(
                    Rect::from_min_size(card.min, vec2(4.0, card.height())),
                    CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 },
                    rgb(t.warn),
                );
                p.text(card.left_top() + vec2(24.0, 30.0), Align2::LEFT_CENTER, title, font(TITLE, 22.0), rgb(t.ink));
                let clip = p.with_clip_rect(card.shrink(8.0));
                clip.galley(pos2(card.left() + 24.0, card.top() + 56.0), lines, rgb(t.ink));
                let buttons = Rect::from_min_size(pos2(card.left() + 24.0, card.bottom() - 52.0), vec2(w - 48.0, 40.0));
                ui.scope_builder(UiBuilder::new().max_rect(buttons), |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().button_padding = vec2(18.0, 8.0);
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let keep = ui.add(theme::main_action(words::t(words::KEEP_EDITING)).min_size(vec2(0.0, 36.0)));
                        let close = ui.add(draw::pill(words::t(words::CLOSE_ANYWAY)));
                        for (is, r) in [(false, &keep), (true, &close)] {
                            if focused && a.close == is {
                                let ring = Stroke::new(2.0, rgb(t.lime));
                                p.rect_stroke(r.rect.expand(3.0), 8.0, ring, StrokeKind::Outside);
                            }
                            if r.clicked() {
                                answer = Some(is);
                            }
                        }
                    });
                });
            });
        if let Some(close) = answer {
            self.close_answer(close);
        }
    }
}
