//! The Difference tab (Runs): where the run shown and the run compared with it part ways
//! (`ob_studio::runs::difference`): the first tick where any record differs, and each value that differs there, the
//! run shown on the left and the second run on the right. Under it, two world state files compared field by field,
//! which names the part of the world a run file's state hash only says differs.

use egui::vec2;

use super::panel::{Shared, ghost_colour};
use crate::editor::overlay::colour;
use crate::editor::state::{EditorState, Panel};
use crate::editor::theme::{self, LABEL, font};
use crate::studio::words;
use ob_studio::runs::difference::{self, Change, RunDifference, StateDifference};

/// What the tab drew last (the layout and content checks).
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    pub headline: String,
    /// The table's rows: part, field and the two values, joined by ` | `.
    pub rows: Vec<String>,
    /// Where the report's headline and table are.
    pub rects: Vec<egui::Rect>,
}

/// What the Difference tab drew in the last frame.
pub fn drawn(ctx: &egui::Context) -> Drawn {
    ctx.data(|d| d.get_temp::<Drawn>(egui::Id::new("runs.difference"))).unwrap_or_default()
}

/// The tab: the report read once for the pair of runs.
pub struct DifferenceTab {
    sim: Shared,
    /// The runs the report is of (shown, compared, how many ticks each holds) and the report.
    read: Option<((String, String, usize, usize), RunDifference)>,
    /// The two state files' paths as typed.
    pub states: (String, String),
    /// The last state comparison: its words, or what went wrong.
    pub result: Option<Result<StateDifference, String>>,
}

impl DifferenceTab {
    pub fn new(sim: Shared) -> DifferenceTab {
        DifferenceTab { sim, read: None, states: (String::new(), String::new()), result: None }
    }

    /// The report of the runs shown and compared, read again when either changes.
    pub fn report(&mut self) -> Option<&RunDifference> {
        let sim = self.sim.borrow();
        let g = sim.ghost.as_ref()?;
        let key = (sim.shown.clone(), sim.ghost_name.clone(), sim.rec.frames.len(), g.frames.len());
        if self.read.as_ref().is_none_or(|r| r.0 != key) {
            self.read = Some((key, difference::runs(&sim.rec, g)));
        }
        self.read.as_ref().map(|r| &r.1)
    }
}

/// The report's first line in the window's words.
pub fn headline(d: &RunDifference) -> String {
    let at = |t: u64| match d.time {
        Some(s) => format!("tick {t} ({s:.2} s)"),
        None => format!("tick {t}"),
    };
    match (d.tick, d.hash_tick) {
        (None, None) => format!("{} {}", words::t(words::DIFF_NONE), d.hashes_compared),
        (Some(t), _) => format!("{} {}", words::t(words::DIFF_PART_AT), at(t)),
        (None, Some(h)) => format!("{} {}", words::t(words::DIFF_HASH_ONLY), at(h)),
    }
}

impl Panel for DifferenceTab {
    fn ui(&mut self, s: &mut EditorState, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().id_salt("runs.difference").auto_shrink([false, false]).show(ui, |ui| {
            self.runs_part(ui);
            ui.add_space(8.0);
            ui.separator();
            self.states_part(s, ui);
        });
    }
}

impl DifferenceTab {
    fn runs_part(&mut self, ui: &mut egui::Ui) {
        let (shown, ghost) = {
            let s = self.sim.borrow();
            (s.shown.clone(), s.ghost_name.clone())
        };
        if shown.is_empty() {
            ui.weak(words::t(words::DIFF_NO_RUN));
            return;
        }
        if ghost.is_empty() {
            ui.weak(words::t(words::DIFF_NO_SECOND));
            return;
        }
        let Some(d) = self.report().cloned() else { return };
        let mut go = None;
        let mut seen = Drawn { headline: headline(&d), ..Default::default() };
        let top = ui.horizontal_wrapped(|ui| {
            let col = if d.same() { colour::SELECT } else { colour::WARN };
            ui.label(egui::RichText::new(headline(&d)).font(font("body", 15.0)).strong().color(col));
            if let Some(time) = d.time
                && ui.button(words::t(words::DIFF_GO_TO)).on_hover_text(words::t(words::DIFF_GO_TO_HOVER)).clicked()
            {
                go = Some(time);
            }
        });
        seen.rects.push(top.response.rect);
        if !d.changes.is_empty() {
            seen.rects.push(changes_table(ui, "runs.difference.table", &d.changes, &shown, &ghost));
            seen.rows = d.changes.iter().map(|c| format!("{} | {} | {} | {}", c.part, c.field, c.a, c.b)).collect();
            if d.more > 0 {
                ui.label(
                    egui::RichText::new(format!("{} {}", words::t(words::DIFF_MORE_AT_TICK), d.more))
                        .font(font("body", 13.0))
                        .color(theme::dim()),
                );
            }
        }
        for line in notes(&d) {
            ui.label(egui::RichText::new(line).font(font("body", 13.0)).color(theme::dim()));
        }
        ui.ctx().data_mut(|x| x.insert_temp(egui::Id::new("runs.difference"), seen));
        if let Some(t) = go {
            let mut s = self.sim.borrow_mut();
            let s = &mut *s;
            s.play.seek(&s.rec, t);
        }
    }

    fn states_part(&mut self, _s: &mut EditorState, ui: &mut egui::Ui) {
        ui.strong(words::t(words::DIFF_STATE_FILES));
        ui.label(
            egui::RichText::new(words::t(words::DIFF_STATE_FILES_HOW)).font(font("body", 13.0)).color(theme::dim()),
        );
        let mut compare = false;
        ui.horizontal_wrapped(|ui| {
            for (text, hint) in [(&mut self.states.0, words::DIFF_STATE_A), (&mut self.states.1, words::DIFF_STATE_B)] {
                ui.add(
                    egui::TextEdit::singleline(text)
                        .hint_text(words::t(hint))
                        .desired_width(ui.available_width().min(320.0))
                        .font(font("body", 14.0)),
                );
            }
            let ready = !self.states.0.trim().is_empty() && !self.states.1.trim().is_empty();
            if ui.add_enabled(ready, egui::Button::new(words::t(words::COMPARE))).clicked() {
                compare = true;
            }
        });
        if compare {
            let p = |t: &str| std::path::PathBuf::from(t.trim());
            self.result = Some(difference::states(&p(&self.states.0), &p(&self.states.1)));
        }
        match &self.result {
            None => {}
            Some(Err(e)) => {
                ui.colored_label(colour::ERROR, e);
            }
            Some(Ok(d)) if d.total == 0 => {
                ui.label(
                    egui::RichText::new(words::t(words::DIFF_STATES_SAME))
                        .font(font("body", 15.0))
                        .strong()
                        .color(colour::SELECT),
                );
            }
            Some(Ok(d)) => {
                ui.label(
                    egui::RichText::new(format!("{} {}", words::t(words::DIFF_FIELDS_DIFFER), d.total))
                        .font(font("body", 15.0))
                        .strong()
                        .color(colour::WARN),
                );
                changes_table(
                    ui,
                    "runs.difference.states",
                    &d.changes,
                    words::t(words::DIFF_FIRST_FILE),
                    words::t(words::DIFF_SECOND_FILE),
                );
                if d.total > d.changes.len() {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} {}",
                            words::t(words::DIFF_MORE_FIELDS),
                            d.total - d.changes.len()
                        ))
                        .font(font("body", 13.0))
                        .color(theme::dim()),
                    );
                }
            }
        }
    }
}

/// What the report says besides the values: the state hash and where it differs, the runs' lengths.
pub fn notes(d: &RunDifference) -> Vec<String> {
    let mut out = Vec::new();
    if let (Some(t), Some(h)) = (d.tick, d.hash_tick) {
        out.push(if h < t {
            format!("{} {h}. {}", words::t(words::DIFF_HASH_EARLIER), words::t(words::DIFF_HASH_EARLIER_WHY))
        } else {
            format!("{} {h}", words::t(words::DIFF_HASH_FIRST))
        });
    }
    if d.hidden() {
        out.push(format!("{} {}", words::t(words::DIFF_HASH_WINDOW), d.hash_every));
    }
    if d.hash_tick.is_some() {
        out.push(words::t(words::DIFF_SEE_STATE_FILES).to_string());
    }
    if let (Some(x), Some(y)) = d.last
        && x != y
    {
        out.push(format!("{} {x} / {y}", words::t(words::DIFF_TICKS_HELD)));
    }
    out
}

/// The values that differ: the part, the field and the two values, the second column in the compared run's colour.
fn changes_table(ui: &mut egui::Ui, id: &str, changes: &[Change], a: &str, b: &str) -> egui::Rect {
    egui::Grid::new(id)
        .num_columns(4)
        .spacing(vec2(14.0, 3.0))
        .striped(true)
        .show(ui, |ui| {
            let head = |ui: &mut egui::Ui, t: &str, c: egui::Color32| {
                ui.label(egui::RichText::new(t).font(font(LABEL, 13.0)).color(c));
            };
            head(ui, words::t(words::DIFF_PART), theme::dim());
            head(ui, words::t(words::DIFF_FIELD), theme::dim());
            head(ui, a, colour::SELECT);
            head(ui, b, ghost_colour());
            ui.end_row();
            for c in changes {
                ui.label(egui::RichText::new(&c.part).font(font("body", 13.0)));
                ui.label(egui::RichText::new(&c.field).font(font("body", 13.0)));
                ui.monospace(&c.a);
                ui.monospace(&c.b);
                ui.end_row();
            }
        })
        .response
        .rect
}
