//! The Live page's **Add a server** dialog: a name and one of three ways in (this machine's socket, ssh, an operator
//! key), made the way the Strings dialogs are. What it keeps is the name and the way, never a password or a key's
//! bytes (`live_servers`). The key way can be filled in and is refused with its reason until the key way exists.
//!
//! Keys and pad: Tab / ↓ and Shift+Tab / ↑ (D-pad) move between the controls; ← → (D-pad) pick the way; Enter / A takes
//! the focused one (in a field: Add); Esc / B cancels.

use egui::{Align2, Color32, CornerRadius, Rect, RichText, Stroke, StrokeKind, UiBuilder, pos2, vec2};
use ob_look::lamp::Mark;

use crate::editor::theme::{self, TITLE, font, rgb, tokens};

use super::draw;
use super::live::WayKind;
use super::live_servers::{How, Server, problem};
use super::words;

/// The dialog's controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Way,
    /// A text field: 0 is the name, then the way's own.
    Field(usize),
    Add,
    Cancel,
}

/// What the dialog asks of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Add(Server),
    Cancel,
}

#[derive(Clone, Debug)]
pub struct Dialog {
    pub way: WayKind,
    /// The typed text of every field of every way: the name, then three (a way uses the first of them or more).
    pub texts: [String; 4],
    pub focus: usize,
    pub tried: bool,
    pub failed: Option<String>,
    existing: Vec<Server>,
}

const WAYS: [WayKind; 3] = [WayKind::Local, WayKind::Ssh, WayKind::Key];

impl Dialog {
    /// The way is the one the person chose on the page, so the keys start on the name.
    pub fn new(way: WayKind, existing: Vec<Server>) -> Dialog {
        let mut d = Dialog { way, texts: Default::default(), focus: 1, tried: false, failed: None, existing };
        if way == WayKind::Local {
            d.texts[0] = words::t(words::LIVE_WAY_LOCAL).into();
        }
        d
    }

    /// The fields of the way: caption, hint, and the most characters.
    pub fn fields(&self) -> Vec<(&'static str, &'static str, usize)> {
        let t = words::t;
        let mut v = vec![(t(words::NAME), t(words::LIVE_SERVER_NAME_HINT), super::live_servers::NAME_MAX)];
        match self.way {
            WayKind::Local => v.push((t(words::LIVE_SOCKET_PATH), t(words::LIVE_SOCKET_HINT), 200)),
            WayKind::Ssh => {
                v.push((t(words::LIVE_SSH_TARGET), t(words::LIVE_SSH_HINT), 120));
                v.push((t(words::LIVE_SSH_SOCKET), t(words::LIVE_SSH_SOCKET_HINT), 200));
            }
            WayKind::Key => {
                v.push((t(words::ADDRESS), t(words::LIVE_KEY_ADDRESS_HINT), 120));
                v.push((t(words::LIVE_KEY_PIN), t(words::LIVE_KEY_PIN_HINT), 80));
                v.push((t(words::LIVE_KEY_FILE), "", 200));
            }
        }
        v
    }

    pub fn parts(&self) -> Vec<Part> {
        let mut v = vec![Part::Way];
        v.extend((0..self.fields().len()).map(Part::Field));
        v.extend([Part::Add, Part::Cancel]);
        v
    }

    pub fn part(&self) -> Part {
        let p = self.parts();
        p[self.focus.min(p.len() - 1)]
    }

    pub fn step(&mut self, d: i32) {
        let n = self.parts().len() as i32;
        self.focus = (self.focus as i32 + d).rem_euclid(n) as usize;
    }

    /// ← → on the way: the next or previous (wraps). False when the focus is not on it.
    pub fn pick(&mut self, d: i32) -> bool {
        if self.part() != Part::Way {
            return false;
        }
        let i = WAYS.iter().position(|w| *w == self.way).unwrap_or(0) as i32;
        self.way = WAYS[(i + d).rem_euclid(3) as usize];
        true
    }

    fn how(&self) -> How {
        let t = &self.texts;
        match self.way {
            WayKind::Local => How::Socket(t[1].trim().into()),
            WayKind::Ssh => How::Ssh { target: t[1].trim().into(), socket: t[2].trim().into() },
            WayKind::Key => How::Key { address: t[1].trim().into(), pin: t[2].trim().into(), file: t[3].trim().into() },
        }
    }

    /// What would be saved, or why not.
    pub fn check(&self) -> Result<Server, String> {
        let how = self.how();
        match problem(&self.texts[0], &how, &self.existing) {
            Some(why) => Err(why),
            None => Ok(Server { name: self.texts[0].trim().into(), how }),
        }
    }

    pub fn activate(&mut self) -> Option<Ask> {
        match self.part() {
            Part::Cancel => Some(Ask::Cancel),
            Part::Way => {
                self.pick(1);
                None
            }
            _ => self.try_add(),
        }
    }

    pub fn try_add(&mut self) -> Option<Ask> {
        self.tried = true;
        self.failed = None;
        self.check().ok().map(Ask::Add)
    }

    fn way_name(w: WayKind) -> &'static str {
        words::t(match w {
            WayKind::Local => words::LIVE_WAY_LOCAL,
            WayKind::Ssh => words::LIVE_WAY_SSH,
            WayKind::Key => words::LIVE_WAY_KEY,
        })
    }

    /// Draw it over `screen`: a card in the middle, the window dimmed.
    pub fn draw(&mut self, ui: &mut egui::Ui, screen: Rect, focused: bool) -> Option<Ask> {
        let t = tokens();
        let mut ask = None;
        let check = self.check();
        let fields = self.fields();
        let area = egui::Area::new(egui::Id::unique("studio.live-form"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .fade_in(false)
            .interactable(true);
        area.show(ui.ctx(), |ui| {
            let p = ui.painter().clone();
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(150));
            let _ = draw::named(
                ui.interact(screen, egui::Id::unique("studio.live-form.scrim"), egui::Sense::click()),
                words::t(words::LIVE_ADD_TITLE),
            );
            let w = (screen.width() - 48.0).min(600.0);
            let field_w = w - 48.0;
            // Title and line, the way, the fields, the check, the buttons.
            let h = 60.0 + 26.0 + 70.0 + fields.len() as f32 * 70.0 + 46.0 + 56.0;
            let card = Rect::from_center_size(screen.center(), vec2(w, h.min(screen.height() - 8.0)));
            let under = t.dialog;
            p.rect_filled(card, 8.0, rgb(under));
            p.rect_filled(
                Rect::from_min_size(card.min, vec2(4.0, card.height())),
                CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 },
                rgb(t.lime),
            );
            p.text(card.left_top() + vec2(24.0, 30.0), Align2::LEFT_CENTER, words::t(words::LIVE_ADD_TITLE), font(TITLE, 22.0), rgb(t.ink));
            let mut clip = p.clone();
            clip.set_clip_rect(Rect::from_min_max(card.left_top() + vec2(24.0, 44.0), pos2(card.right() - 16.0, card.top() + 70.0)));
            clip.text(card.left_top() + vec2(24.0, 56.0), Align2::LEFT_CENTER, words::t(words::LIVE_ADD_LINE), font("body", 14.0), rgb(t.dim));
            let mut y = card.top() + 76.0;
            let mut focus = self.focus;
            // The way: chips, each a click; ← → on the row.
            p.text(pos2(card.left() + 24.0, y + 8.0), Align2::LEFT_CENTER, words::t(words::LIVE_WAY), font("body", 14.0), rgb(t.dim));
            let mut x = 0.0;
            for w_kind in WAYS {
                let name = Self::way_name(w_kind);
                let cw = p.layout_no_wrap(name.to_string(), draw::label_font(14.0), rgb(t.ink)).size().x + 24.0;
                let r = Rect::from_min_size(pos2(card.left() + 24.0 + x, y + 20.0), vec2(cw, 30.0));
                x += cw + 6.0;
                let on = w_kind == self.way;
                let ring = on && focus == 0 && focused;
                if ring {
                    p.rect_filled(r, 4.0, rgb(t.lime));
                } else if on {
                    p.rect_filled(r, 4.0, theme::over(t.pressed, under));
                }
                p.text(r.center(), Align2::CENTER_CENTER, name, draw::label_font(14.0), rgb(if ring { t.on_play } else if on { t.lime } else { t.ink }));
                if draw::named(ui.interact(r, egui::Id::unique(("studio.live-form.way", w_kind as u8)), egui::Sense::click()), name).clicked() {
                    self.way = w_kind;
                    focus = 0;
                }
            }
            y += 70.0;
            let parts = self.parts();
            let mut texts = std::mem::take(&mut self.texts);
            for (i, (caption, hint, limit)) in fields.iter().enumerate() {
                p.text(pos2(card.left() + 24.0, y + 8.0), Align2::LEFT_CENTER, *caption, font("body", 14.0), rgb(t.dim));
                let r = Rect::from_min_size(pos2(card.left() + 24.0, y + 20.0), vec2(field_w, 36.0));
                p.rect_filled(r, 4.0, theme::over(t.field, under));
                p.rect_stroke(r, 4.0, Stroke::new(1.0, theme::over(t.field_edge, under)), StrokeKind::Inside);
                let te = egui::TextEdit::singleline(&mut texts[i])
                    .frame(egui::Frame::NONE)
                    .font(font("body", 15.0))
                    .char_limit(*limit)
                    .hint_text(RichText::new(*hint).color(rgb(t.placeholder)));
                let resp = ui.put(r.shrink2(vec2(10.0, 6.0)), te);
                let at = parts.iter().position(|x| *x == Part::Field(i)).unwrap_or(0);
                if resp.gained_focus() || resp.clicked() {
                    focus = at;
                }
                if focus == at && !resp.has_focus() {
                    resp.request_focus();
                }
                if focus == at && focused {
                    p.rect_stroke(r.expand(2.0), 6.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
                }
                y += 70.0;
            }
            self.texts = texts;
            self.focus = focus;
            let (mark, line) = match (&check, &self.failed) {
                (_, Some(f)) => (Mark::Error, f.clone()),
                (Ok(_), None) => (Mark::Ok, words::live_saved_at(&super::live_servers::Store::standard_path_words())),
                (Err(e), None) if !self.tried && self.texts[0].trim().is_empty() => (Mark::Info, e.clone()),
                (Err(e), None) => (Mark::Error, e.clone()),
            };
            draw::lamp(&p, pos2(card.left() + 34.0, y + 12.0), 11.0, mark, 0.0);
            let mut clip = p.clone();
            clip.set_clip_rect(Rect::from_min_max(pos2(card.left() + 48.0, y), pos2(card.right() - 16.0, y + 26.0)));
            clip.text(pos2(card.left() + 48.0, y + 12.0), Align2::LEFT_CENTER, line, font("body", 14.0), rgb(t.ink));
            y += 46.0;
            let buttons = Rect::from_min_size(pos2(card.left() + 24.0, y), vec2(field_w, 40.0));
            ui.scope_builder(UiBuilder::new().max_rect(buttons), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().button_padding = vec2(18.0, 8.0);
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let c = ui.add_enabled(check.is_ok(), theme::main_action(words::t(words::ADD)).min_size(vec2(0.0, 36.0)));
                    let x = ui.add(draw::pill(ob_look::words::t(ob_look::words::CANCEL)));
                    for (part, resp) in [(Part::Add, &c), (Part::Cancel, &x)] {
                        if self.part() == part && focused {
                            p.rect_stroke(resp.rect.expand(3.0), 8.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
                        }
                    }
                    if c.clicked() {
                        self.focus = self.parts().iter().position(|x| *x == Part::Add).unwrap_or(0);
                        ask = self.try_add();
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
