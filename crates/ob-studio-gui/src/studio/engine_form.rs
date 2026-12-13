//! The Browser's Engine sounds dialogs (docs/modding/studio.md, "Engine sounds"): **Use for a car** (an engine
//! recording given to any car type of the game, at every engine level or one) and **Add a recording** (a GIN file
//! brought into the mod, a new name or one of the game's). Made the way the Import dialog is, and written through the
//! same code as `engine assign` and `engine add` ([`ob_studio::engine_sounds`]).
//!
//! Keys and pad: Tab / ↓ and Shift+Tab / ↑ (D-pad) move between the controls; ← → (D-pad) step the car in Use for a car
//! and the engine levels; Enter / A takes the focused one (in a field: Use or Add); Esc / B cancels. Ctrl+Shift+U and
//! Ctrl+Shift+A open the dialogs on the Engine sounds list; the pad opens them from the X menu.

use std::path::PathBuf;

use egui::{Align2, Color32, CornerRadius, Rect, RichText, Stroke, StrokeKind, UiBuilder, pos2, vec2};
use ob_look::lamp::Mark;
use ob_studio::engine_sounds as es;

use crate::editor::theme::{self, TITLE, font, rgb, tokens};

use super::draw;
use super::words;

/// What the dialog does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Give the recording named to a car type.
    Use { recording: String },
    /// Bring a GIN file into the mod.
    Add,
}

/// The dialog's controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Use: the car (a field with step chips). Add: the file.
    First,
    /// Use: the engine levels. Add: the name.
    Second,
    Go,
    Cancel,
}

impl Part {
    const ALL: [Part; 4] = [Part::First, Part::Second, Part::Go, Part::Cancel];
}

/// What the dialog asks of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Give `car` the recording at the levels (as typed to `engine assign --levels`: empty is every level).
    Use {
        recording: String,
        car: String,
        levels: String,
    },
    /// Add the GIN file under the name (empty: the file's name).
    Add {
        file: PathBuf,
        name: String,
    },
    Cancel,
}

/// The open dialog.
#[derive(Clone, Debug)]
pub struct Dialog {
    pub mode: Mode,
    /// Use: the car typed. Add: the file typed.
    pub first: String,
    /// Add: the name typed.
    pub second: String,
    /// Use: the choice of levels (0 every level, then 1 to 4 for level 0 to 3).
    pub levels: usize,
    pub focus: usize,
    /// Go was tried: a refusal shows even for nothing typed.
    pub tried: bool,
    /// Why the last Go did not write.
    pub failed: Option<String>,
    /// The game's car types.
    cars: Vec<String>,
    /// Add: the file's check, read again only when the typed file or name changes.
    read: Option<((String, String), Result<String, String>)>,
}

impl Dialog {
    /// Use `recording` for a car: `car` is the one it starts on (the Bench's).
    pub fn use_for_car(recording: String, cars: Vec<String>, car: Option<&str>) -> Dialog {
        Dialog { first: car.unwrap_or_default().to_string(), ..Dialog::new(Mode::Use { recording }, cars) }
    }

    pub fn add_recording() -> Dialog {
        Dialog::new(Mode::Add, vec![])
    }

    fn new(mode: Mode, cars: Vec<String>) -> Dialog {
        Dialog {
            mode,
            first: String::new(),
            second: String::new(),
            levels: 0,
            focus: 0,
            tried: false,
            failed: None,
            cars,
            read: None,
        }
    }

    pub fn part(&self) -> Part {
        Part::ALL[self.focus.min(Part::ALL.len() - 1)]
    }

    /// Tab / arrows / D-pad: the next or previous control (wraps).
    pub fn step(&mut self, d: i32) {
        self.focus = (self.focus as i32 + d).rem_euclid(Part::ALL.len() as i32) as usize;
    }

    /// ← → : the car (the D-pad, or the chips) or the levels; false where the focus has nothing to step.
    pub fn pick(&mut self, d: i32) -> bool {
        match (&self.mode, self.part()) {
            (Mode::Use { .. }, Part::First) => self.step_car(d),
            (Mode::Use { .. }, Part::Second) => {
                self.levels = (self.levels as i32 + d).rem_euclid(5) as usize;
                true
            }
            _ => false,
        }
    }

    /// The car typed, or (nothing typed) the first, stepped by `d` through the game's cars.
    pub fn step_car(&mut self, d: i32) -> bool {
        if self.cars.is_empty() {
            return false;
        }
        let n = self.cars.len() as i32;
        let at = self.cars.iter().position(|c| c.eq_ignore_ascii_case(self.first.trim()));
        let i = match at {
            Some(i) => (i as i32 + d).rem_euclid(n),
            None if d < 0 => n - 1,
            None => 0,
        };
        self.first = self.cars[i as usize].clone();
        true
    }

    /// The levels as `engine assign --levels` takes them.
    fn levels_text(&self) -> String {
        if self.levels == 0 { String::new() } else { (self.levels - 1).to_string() }
    }

    /// What would be written, or why not.
    pub fn check(&mut self) -> Result<(Ask, String), String> {
        match self.mode.clone() {
            Mode::Use { recording } => {
                let car = self.first.trim();
                if car.is_empty() {
                    return Err(words::t(words::ENGINE_TYPE_A_CAR).into());
                }
                let Some(found) = self.cars.iter().find(|c| c.eq_ignore_ascii_case(car)).cloned() else {
                    return Err(words::engine_no_car(car));
                };
                let line = words::engine_use_goes(&found, &recording, &words::engine_levels_choice(self.levels));
                Ok((Ask::Use { recording, car: found, levels: self.levels_text() }, line))
            }
            Mode::Add => {
                let file = self.first.trim().to_string();
                if file.is_empty() {
                    return Err(words::t(words::ENGINE_TYPE_A_FILE).into());
                }
                let key = (file.clone(), self.second.trim().to_string());
                if self.read.as_ref().is_none_or(|(k, _)| *k != key) {
                    let name = Some(key.1.as_str()).filter(|n| !n.is_empty());
                    let r = es::check_file(std::path::Path::new(&file), name);
                    self.read = Some((key.clone(), r));
                }
                match self.read.as_ref().map(|(_, r)| r.clone()) {
                    Some(Ok(line)) => Ok((Ask::Add { file: PathBuf::from(file), name: key.1 }, line)),
                    Some(Err(e)) => Err(e),
                    None => Err(String::new()),
                }
            }
        }
    }

    /// Enter / A: what the focused control does.
    pub fn activate(&mut self) -> Option<Ask> {
        match self.part() {
            Part::Cancel => Some(Ask::Cancel),
            Part::Second if matches!(self.mode, Mode::Use { .. }) => {
                self.pick(1);
                None
            }
            _ => self.try_go(),
        }
    }

    /// Use or Add: what to write, or nothing (the refusal shows).
    pub fn try_go(&mut self) -> Option<Ask> {
        self.tried = true;
        self.failed = None;
        self.check().ok().map(|c| c.0)
    }

    /// Forget what was read (the mod changed on disk).
    pub fn forget(&mut self) {
        self.read = None;
    }

    fn title(&self) -> &'static str {
        match self.mode {
            Mode::Use { .. } => words::t(words::ENGINE_USE_TITLE),
            Mode::Add => words::t(words::ENGINE_ADD_TITLE),
        }
    }

    /// Draw it over `screen` (a card in the middle, the window dimmed). `focused`: a key or a pad is used, so the
    /// focused control is ringed.
    pub fn draw(&mut self, ui: &mut egui::Ui, screen: Rect, focused: bool) -> Option<Ask> {
        let t = tokens();
        let mut ask = None;
        let check = self.check();
        let using = matches!(self.mode, Mode::Use { .. });
        let area = egui::Area::new(egui::Id::unique("studio.engine-form"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .fade_in(false)
            .interactable(true);
        area.show(ui.ctx(), |ui| {
            let p = ui.painter().clone();
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(150));
            let _ = draw::named(
                ui.interact(screen, egui::Id::unique("studio.engine-form.scrim"), egui::Sense::click()),
                self.title(),
            );
            let w = (screen.width() - 48.0).min(600.0);
            let field_w = w - 48.0;
            // Title and line, the two controls, the check, the buttons.
            let h = (60.0_f32 + 26.0 + 70.0 + 70.0 + 46.0 + 56.0).min(screen.height() - 16.0);
            let card = Rect::from_center_size(screen.center(), vec2(w, h));
            let under = t.dialog;
            p.rect_filled(card, 8.0, rgb(under));
            p.rect_filled(
                Rect::from_min_size(card.min, vec2(4.0, card.height())),
                CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 },
                rgb(t.lime),
            );
            p.text(
                card.left_top() + vec2(24.0, 32.0),
                Align2::LEFT_CENTER,
                self.title(),
                font(TITLE, 22.0),
                rgb(t.ink),
            );
            let line = if using { words::t(words::ENGINE_USE_LINE) } else { words::t(words::ENGINE_ADD_LINE) };
            let mut clip = p.clone();
            clip.set_clip_rect(Rect::from_min_max(
                card.left_top() + vec2(24.0, 48.0),
                pos2(card.right() - 16.0, card.top() + 76.0),
            ));
            clip.text(card.left_top() + vec2(24.0, 62.0), Align2::LEFT_CENTER, line, font("body", 14.0), rgb(t.dim));
            let mut y = card.top() + 86.0;
            // One field: its caption above, the box (`chips` of its width kept free on the right), the ring when it
            // has the keys.
            let mut field = |ui: &mut egui::Ui,
                             y: f32,
                             i: usize,
                             caption: &str,
                             text: &mut String,
                             hint: &str,
                             chips: f32,
                             focus: &mut usize| {
                p.text(pos2(card.left() + 24.0, y + 8.0), Align2::LEFT_CENTER, caption, font("body", 14.0), rgb(t.dim));
                let r = Rect::from_min_size(pos2(card.left() + 24.0, y + 20.0), vec2(field_w - chips, 36.0));
                p.rect_filled(r, 4.0, theme::over(t.field, under));
                p.rect_stroke(r, 4.0, Stroke::new(1.0, theme::over(t.field_edge, under)), StrokeKind::Inside);
                let te = egui::TextEdit::singleline(text)
                    .frame(egui::Frame::NONE)
                    .font(font("body", 15.0))
                    .hint_text(RichText::new(hint).color(rgb(t.placeholder)));
                let resp = ui.put(r.shrink2(vec2(10.0, 6.0)), te);
                if resp.gained_focus() || resp.clicked() {
                    *focus = i;
                }
                if *focus == i && !resp.has_focus() {
                    resp.request_focus();
                }
                if *focus == i && focused {
                    p.rect_stroke(r.expand(2.0), 6.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
                }
                r
            };
            let mut focus = self.focus;
            let mut first = std::mem::take(&mut self.first);
            if using {
                let r = field(
                    ui,
                    y,
                    0,
                    words::t(words::SAVES_CAR),
                    &mut first,
                    words::t(words::ENGINE_CAR_HINT),
                    84.0,
                    &mut focus,
                );
                // Step the car: two chips right of the field.
                let mut d = 0;
                for (k, glyph) in ["‹", "›"].into_iter().enumerate() {
                    let c = Rect::from_min_size(pos2(r.right() + 6.0 + k as f32 * 38.0, r.top()), vec2(32.0, 36.0));
                    p.rect_filled(c, 4.0, theme::over(t.field, under));
                    p.text(c.center(), Align2::CENTER_CENTER, glyph, draw::label_font(18.0), rgb(t.ink));
                    let resp = draw::named(
                        ui.interact(c, egui::Id::unique(("studio.engine-form.car", k)), egui::Sense::click()),
                        if k == 0 { words::t(words::SAVES_PREVIOUS) } else { words::t(words::SAVES_NEXT) },
                    );
                    if resp.clicked() {
                        d = if k == 0 { -1 } else { 1 };
                        focus = 0;
                    }
                }
                self.first = first;
                if d != 0 {
                    self.step_car(d);
                }
                y += 70.0;
                // The levels: one chip that says them, a click or ← → steps.
                p.text(
                    pos2(card.left() + 24.0, y + 8.0),
                    Align2::LEFT_CENTER,
                    words::t(words::ENGINE_LEVELS),
                    font("body", 14.0),
                    rgb(t.dim),
                );
                let c = Rect::from_min_size(pos2(card.left() + 24.0, y + 20.0), vec2(field_w, 36.0));
                p.rect_filled(c, 4.0, theme::over(t.field, under));
                p.text(
                    c.left_center() + vec2(12.0, 0.0),
                    Align2::LEFT_CENTER,
                    words::engine_levels_choice(self.levels),
                    draw::label_font(15.0),
                    rgb(t.lime),
                );
                p.text(
                    c.right_center() - vec2(12.0, 0.0),
                    Align2::RIGHT_CENTER,
                    words::t(words::ENGINE_STEP_KEYS),
                    font("body", 12.0),
                    rgb(t.dim),
                );
                if focus == 1 && focused {
                    p.rect_stroke(c.expand(2.0), 6.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
                }
                let resp = draw::named(
                    ui.interact(c, egui::Id::unique("studio.engine-form.levels"), egui::Sense::click()),
                    words::engine_levels_choice(self.levels),
                );
                if resp.clicked() {
                    focus = 1;
                    self.levels = (self.levels + 1) % 5;
                }
            } else {
                field(
                    ui,
                    y,
                    0,
                    words::t(words::ENGINE_FILE),
                    &mut first,
                    words::t(words::ENGINE_FILE_HINT),
                    0.0,
                    &mut focus,
                );
                self.first = first;
                y += 70.0;
                let mut second = std::mem::take(&mut self.second);
                field(ui, y, 1, words::t(words::NAME), &mut second, words::t(words::ENGINE_NAME_HINT), 0.0, &mut focus);
                self.second = second;
            }
            y += 70.0;
            self.focus = focus;
            // The check: what is written, or why not (nothing typed yet is only said after Go).
            let (mark, line) = match (&check, &self.failed) {
                (_, Some(f)) => (Mark::Error, f.clone()),
                (Ok((_, line)), None) => (Mark::Ok, line.clone()),
                (Err(e), None) if !self.tried && self.first.trim().is_empty() => (Mark::Info, e.clone()),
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
                    let go = if using { words::ENGINE_USE_BUTTON } else { words::ADD };
                    let c = ui.add_enabled(check.is_ok(), theme::main_action(words::t(go)).min_size(vec2(0.0, 36.0)));
                    let x = ui.add(draw::pill(ob_look::words::t(ob_look::words::CANCEL)));
                    for (part, resp) in [(Part::Go, &c), (Part::Cancel, &x)] {
                        if self.part() == part && focused {
                            p.rect_stroke(
                                resp.rect.expand(3.0),
                                8.0,
                                Stroke::new(2.0, rgb(t.lime)),
                                StrokeKind::Outside,
                            );
                        }
                    }
                    if c.clicked() {
                        self.focus = 2;
                        ask = self.try_go();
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

    fn cars() -> Vec<String> {
        ["350Z", "RX7", "TAXI"].map(String::from).to_vec()
    }

    #[test]
    fn use_for_a_car_steps_the_car_and_the_levels_and_names_what_it_writes() {
        let mut d = Dialog::use_for_car("GIN_Hummer".into(), cars(), None);
        assert!(d.check().is_err());
        assert!(d.pick(1));
        assert_eq!(d.first, "350Z");
        d.pick(1);
        d.pick(-1);
        d.pick(-1);
        assert_eq!(d.first, "TAXI", "steps wrap round");
        d.first = "rx7".into();
        assert!(d.check().is_ok());
        d.first = "NOPE".into();
        assert!(d.check().is_err());
        d.first = "rx7".into();
        d.focus = 1;
        d.pick(1);
        d.pick(1);
        let (ask, _) = d.check().unwrap();
        assert_eq!(ask, Ask::Use { recording: "GIN_Hummer".into(), car: "RX7".into(), levels: "1".into() });
        d.focus = 2;
        assert!(d.activate().is_some());
        d.focus = 3;
        assert_eq!(d.activate(), Some(Ask::Cancel));
    }

    #[test]
    fn add_a_recording_reads_the_file_before_it_writes() {
        let mut d = Dialog::add_recording();
        assert!(d.check().is_err());
        d.first = "/nonexistent/x.gin".into();
        assert!(d.check().is_err());
        assert!(!d.pick(1), "the file and name fields have nothing to step");
    }
}
