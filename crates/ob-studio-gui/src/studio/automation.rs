//! The Automation page (Ctrl+U, `ob://<mod>/@automation`; docs/modding/studio-automation.md): the external tools, the
//! templates (New ▸ From template), the forms (the form editor) and the check rules a mod or Studio's own folder
//! declares, and the history's steps as command lines (Copy as script line, Run again, a pasted line).
//!
//! The page lists what [`ob_studio::automation`] reads and does nothing itself: every button runs the command line's
//! command (`tools run`, `templates apply`, `forms apply`, `script run`) on a thread of its own, through Studio's
//! inbox when the window holds the mod, so the window and the command line cannot differ. A tool runs only after
//! Enter on it, twice: the first Enter shows what it may read and change.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Align2, Rect, Stroke, StrokeKind, pos2, vec2};
use ob_look::lamp::Mark;
use ob_map::tools::map::format::{CustomRace, MapMod};
use ob_map::tools::map::store;
use ob_studio::automation::forms::{self, Field, Form, Ty};
use ob_studio::automation::rules::{self, Rule};
use ob_studio::automation::templates::Template;
use ob_studio::automation::tools::{On, Output, Tool};
use ob_studio::automation::{Loaded, Roots, script};
use ob_studio::history::{History, disk};
use serde_json::{Value, json};

use crate::editor::theme::{self, TITLE, font, rgb, tokens};

use super::draw;
use super::home;
use super::words;

/// How often the page reads the mod's files again while it is open, in seconds.
const REREAD: f32 = 3.0;
/// The widest the page's column gets.
const COLUMN_W: f32 = 940.0;
/// How many of the history's last steps are listed.
const STEPS_SHOWN: usize = 8;
/// How many lines of the last run are kept.
const RUN_LINES: usize = 14;

/// The rows the keys and the pad walk (the page's list).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// The selection a tool on a selection works on (a text).
    Selection,
    Tool(usize),
    Template(usize),
    /// A form: with a race (form, race) the form editor edits it, else the form is tried.
    Form(usize, Option<usize>),
    RunRules,
    /// A step of the history: Copy as script line or Run again (← →).
    Step(usize),
    /// The command line to run (a text).
    Pasted,
    RunPasted,
}

/// What a form editor makes of its values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// A new thing from the template.
    Template(String),
    /// A race changed by the form.
    Race { form: String, race: String },
    /// Only the checks: the values go nowhere.
    Try,
}

/// The form editor: a template's, or a form's, fields with their values.
#[derive(Clone, Debug)]
pub struct Edit {
    pub title: String,
    pub what: What,
    pub fields: Vec<Field>,
    pub values: BTreeMap<String, Value>,
    /// The checks as last read: a problem of each field that has one.
    pub problems: BTreeMap<String, String>,
}

impl Edit {
    fn new(title: &str, what: What, fields: Vec<Field>, values: BTreeMap<String, Value>) -> Edit {
        let mut e = Edit { title: title.into(), what, fields, values, problems: BTreeMap::new() };
        e.check();
        e
    }

    /// Read the form's checks again for the values.
    pub fn check(&mut self) {
        self.problems = match forms::resolve(&self.fields, &self.values) {
            Ok(_) => BTreeMap::new(),
            Err(p) => p.into_iter().map(|p| (p.key, p.why)).collect(),
        };
    }

    /// The slot of the button after the fields.
    pub fn button(&self) -> usize {
        self.fields.len()
    }

    fn shown(&self, f: &Field) -> String {
        forms::shown(self.values.get(&f.key).unwrap_or(&Value::Null))
    }

    /// ← → on field `i`: the next or previous choice, a yes or no, or a number a step on.
    fn step(&mut self, i: usize, d: i32) {
        let Some(f) = self.fields.get(i).cloned() else { return };
        let cur = self.values.get(&f.key).cloned().unwrap_or_else(|| f.default_value());
        let next = match f.ty {
            Ty::Bool => json!(!cur.as_bool().unwrap_or(false)),
            Ty::Choice => {
                let at = f.options.iter().position(|o| Some(o.as_str()) == cur.as_str()).unwrap_or(0) as i32;
                json!(f.options[(at + d).rem_euclid(f.options.len().max(1) as i32) as usize])
            }
            Ty::Int => json!(cur.as_i64().unwrap_or(0) + i64::from(d)),
            Ty::Float => {
                let span = f.max.unwrap_or(100.0) - f.min.unwrap_or(0.0);
                let step = if span <= 20.0 { 0.5 } else { 1.0 };
                json!(cur.as_f64().unwrap_or(0.0) + step * f64::from(d))
            }
            Ty::Text => return,
        };
        // A number stays inside its limits (the form says where; a step does not leave them).
        let next = match (&next, f.min, f.max) {
            (v, lo, hi) if v.is_number() => {
                let x = v.as_f64().unwrap_or(0.0).clamp(lo.unwrap_or(f64::MIN), hi.unwrap_or(f64::MAX));
                if f.ty == Ty::Int { json!(x as i64) } else { json!(x) }
            }
            _ => next,
        };
        self.values.insert(f.key, next);
        self.check();
    }
}

/// What the shell does for the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Put this text on the clipboard.
    Copy(String),
    /// Run this command (its words, without `--mod`); `what` names it for the page's note.
    Run { argv: Vec<String>, what: String },
    /// Run the check rules now and list what they find.
    Rules,
}

/// One step of the history as the page lists it.
#[derive(Clone, Debug)]
pub struct StepRow {
    pub seq: u64,
    pub label: String,
    /// The words of the command that makes the same edit (None: it was made in a panel of the window).
    pub line: Option<Vec<String>>,
}

/// What the page shows of a mod.
#[derive(Clone, Debug)]
pub struct Data {
    pub folder: String,
    pub dir: PathBuf,
    pub tools: Loaded<Tool>,
    pub templates: Loaded<Template>,
    pub forms: Loaded<Form>,
    pub rules: Loaded<Rule>,
    pub races: Vec<CustomRace>,
    /// The last steps, newest first.
    pub steps: Vec<StepRow>,
}

/// What was drawn where (for the tests' clip check).
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    pub rows: Vec<Rect>,
    pub focus: Option<Rect>,
}

type Ran = (i32, Vec<String>);

/// The page's state in one window.
pub struct Page {
    maps: PathBuf,
    /// Studio's own folder (the files every mod may use).
    pub studio: PathBuf,
    pub data: Option<Data>,
    pub focus: usize,
    /// 0 Copy as script line, 1 Run again: what Enter does on a step.
    pub choice: usize,
    /// The form editor, when it is open.
    pub edit: Option<Edit>,
    /// The focus the list had when the form editor opened.
    list_focus: usize,
    /// The text being typed into the focused row (the selection, the pasted line, a field).
    pub typing: Option<String>,
    pub selection: String,
    pub pasted: String,
    /// The tool Enter was pressed on once (a second Enter runs it).
    pub armed: Option<String>,
    pub note: Option<(Mark, String)>,
    /// The last run's words, or the rules' findings.
    pub output: Vec<(Mark, String)>,
    running: Option<(String, u64, Receiver<Ran>)>,
    /// The mod's history changed (a step was made): the shell reads the mod again.
    pub changed: bool,
    last_read: f32,
    scroll: f32,
    pub last: Drawn,
}

fn tool_may(t: &Tool) -> String {
    let writes = if t.writes.is_empty() {
        words::t(words::TOOL_CHANGES_NOTHING).to_string()
    } else {
        format!("{} {}", words::t(words::TOOL_MAY_CHANGE), t.writes.join(", "))
    };
    let on = if t.on == On::Selection { format!(" · {}", words::t(words::TOOL_ON_THE_SELECTION)) } else { String::new() };
    format!("{} {} · {writes}{on} · {}", words::t(words::TOOL_READS), t.reads.join(", "), t.origin.word())
}

impl Page {
    pub fn new(maps: PathBuf) -> Page {
        Page {
            maps,
            studio: Roots::own_folder(),
            data: None,
            focus: 0,
            choice: 0,
            edit: None,
            list_focus: 0,
            typing: None,
            selection: String::new(),
            pasted: String::new(),
            armed: None,
            note: None,
            output: Vec::new(),
            running: None,
            changed: false,
            last_read: f32::NEG_INFINITY,
            scroll: 0.0,
            last: Drawn::default(),
        }
    }

    fn roots(&self, dir: &std::path::Path) -> Roots {
        Roots { mod_dir: Some(dir.to_path_buf()), studio: Some(self.studio.clone()) }
    }

    /// Read the mod's files and history (every visit, and every few seconds while the page is open).
    pub fn load(&mut self, folder: Option<&str>) {
        let Some(folder) = folder else {
            self.data = None;
            self.edit = None;
            return;
        };
        let other = self.data.as_ref().is_none_or(|d| d.folder != folder);
        let dir = self.maps.join(folder);
        let edir = store::editor_dir(&self.maps, folder);
        let roots = self.roots(&dir);
        let templates = ob_studio::automation::templates::load(&roots);
        let forms = forms::load(&roots);
        let h = History::open_read(&dir, &edir, &ob_studio::mod_docs(&dir), Arc::new(disk::Real)).ok();
        let races = h
            .as_ref()
            .and_then(|h| h.doc(store::FILE))
            .and_then(|t| MapMod::parse(t).ok())
            .map(|m| m.races)
            .unwrap_or_default();
        let lines = script::read(&edir);
        let steps = h
            .as_ref()
            .map(|h| {
                h.steps()
                    .iter()
                    .rev()
                    .take(STEPS_SHOWN)
                    .map(|s| StepRow { seq: s.seq, label: s.label.clone(), line: lines.get(&s.seq).cloned() })
                    .collect()
            })
            .unwrap_or_default();
        if other {
            self.focus = 0;
            self.choice = 0;
            self.edit = None;
            self.typing = None;
            self.armed = None;
            self.note = None;
            self.output.clear();
            self.scroll = 0.0;
        }
        self.data = Some(Data {
            folder: folder.into(),
            dir: dir.clone(),
            tools: ob_studio::automation::tools::load(&roots),
            templates,
            forms,
            rules: rules::load(&roots),
            races,
            steps,
        });
        self.clamp();
    }

    fn dir(&self) -> Option<PathBuf> {
        self.data.as_ref().map(|d| d.dir.clone())
    }

    fn clamp(&mut self) {
        let n = self.slots();
        self.focus = self.focus.min(n.saturating_sub(1));
    }

    /// The rows the keys walk in the list.
    pub fn lines(&self) -> Vec<Line> {
        let Some(d) = &self.data else { return Vec::new() };
        let mut v = Vec::new();
        if d.tools.items.iter().any(|t| t.on == On::Selection) {
            v.push(Line::Selection);
        }
        v.extend((0..d.tools.items.len()).map(Line::Tool));
        v.extend((0..d.templates.items.len()).map(Line::Template));
        for (i, f) in d.forms.items.iter().enumerate() {
            if f.record == "race" {
                v.extend((0..d.races.len()).map(|j| Line::Form(i, Some(j))));
            } else {
                v.push(Line::Form(i, None));
            }
        }
        v.push(Line::RunRules);
        v.extend((0..d.steps.len()).map(Line::Step));
        v.push(Line::Pasted);
        v.push(Line::RunPasted);
        v
    }

    /// How many rows the keys walk now (the list's, or the form editor's fields and button).
    pub fn slots(&self) -> usize {
        match &self.edit {
            Some(e) => e.fields.len() + 1,
            None => self.lines().len(),
        }
    }

    pub fn line(&self) -> Option<Line> {
        self.lines().get(self.focus).copied()
    }

    /// A command is being run on its thread.
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn is_typing(&self) -> bool {
        self.typing.is_some()
    }

    pub fn step_focus(&mut self, d: i32) -> bool {
        if self.typing.is_some() {
            return false;
        }
        let before = self.focus;
        self.focus = (self.focus as i32 + d).clamp(0, (self.slots() as i32 - 1).max(0)) as usize;
        self.choice = 0;
        self.armed = None;
        self.focus != before
    }

    /// ← → on the focused row: a field's value, or Copy and Run again on a step.
    pub fn change(&mut self, d: i32) -> Option<Act> {
        if self.typing.is_some() {
            return None;
        }
        let focus = self.focus;
        if let Some(e) = &mut self.edit {
            e.step(focus, d);
            return None;
        }
        if matches!(self.line(), Some(Line::Step(_))) {
            self.choice = (self.choice as i32 + d).clamp(0, 1) as usize;
        }
        None
    }

    /// Enter / A on the focused row.
    pub fn activate(&mut self) -> Option<Act> {
        if self.edit.is_some() {
            return self.activate_edit();
        }
        if let Some(text) = self.typing.take() {
            match self.line() {
                Some(Line::Selection) => self.selection = text.trim().to_string(),
                _ => self.pasted = text.trim().to_string(),
            }
            return None;
        }
        let line = self.line()?;
        let d = self.data.clone()?;
        match line {
            Line::Selection => {
                self.typing = Some(self.selection.clone());
                None
            }
            Line::Pasted => {
                self.typing = Some(self.pasted.clone());
                None
            }
            Line::Tool(i) => {
                let t = d.tools.items.get(i)?;
                if t.on == On::Selection && self.selection.is_empty() {
                    self.note = Some((Mark::Warn, words::t(words::TOOL_NEEDS_A_SELECTION).to_string()));
                    return None;
                }
                if self.armed.as_deref() != Some(&t.id) {
                    self.armed = Some(t.id.clone());
                    return None;
                }
                self.armed = None;
                let mut argv = vec!["tools".to_string(), "run".into(), "--tool".into(), t.id.clone()];
                if t.on == On::Selection {
                    argv.extend(["--selection".into(), self.selection.clone()]);
                }
                Some(Act::Run { argv, what: t.name.clone() })
            }
            Line::Template(i) => {
                let t = d.templates.items.get(i)?;
                self.open_edit(Edit::new(&t.title, What::Template(t.id.clone()), t.fields.clone(), forms::defaults(&t.fields)));
                None
            }
            Line::Form(i, race) => {
                let f = d.forms.items.get(i)?;
                let (what, values) = match race.and_then(|j| d.races.get(j)) {
                    Some(r) => {
                        let all = ob_studio::cli::automation::race_form_values(&MapMod { races: vec![r.clone()], ..MapMod::default() }, &r.id)
                            .unwrap_or_default();
                        let mine: BTreeMap<String, Value> =
                            all.into_iter().filter(|(k, _)| f.fields.iter().any(|x| &x.key == k)).collect();
                        let mut v = forms::defaults(&f.fields);
                        v.extend(mine);
                        (What::Race { form: f.id.clone(), race: r.id.clone() }, v)
                    }
                    None => (What::Try, forms::defaults(&f.fields)),
                };
                let title = match &what {
                    What::Race { race, .. } => format!("{} · {race}", f.title),
                    _ => f.title.clone(),
                };
                self.open_edit(Edit::new(&title, what, f.fields.clone(), values));
                None
            }
            Line::RunRules => Some(Act::Rules),
            Line::Step(i) => {
                let s = d.steps.get(i)?;
                let Some(words) = &s.line else {
                    self.note = Some((Mark::Info, words::t(words::NO_SCRIPT_LINE).to_string()));
                    return None;
                };
                Some(if self.choice == 0 {
                    Act::Copy(script::display(words, &d.dir))
                } else {
                    Act::Run { argv: words.clone(), what: s.label.clone() }
                })
            }
            Line::RunPasted => {
                if self.pasted.trim().is_empty() {
                    self.typing = Some(String::new());
                    self.focus = self.lines().iter().position(|l| *l == Line::Pasted).unwrap_or(self.focus);
                    return None;
                }
                Some(Act::Run {
                    argv: vec!["script".to_string(), "run".into(), "--line".into(), self.pasted.clone()],
                    what: words::t(words::RUN_A_PASTED_LINE).to_string(),
                })
            }
        }
    }

    fn open_edit(&mut self, e: Edit) {
        self.list_focus = self.focus;
        self.edit = Some(e);
        self.focus = 0;
        self.note = None;
    }

    fn activate_edit(&mut self) -> Option<Act> {
        let focus = self.focus;
        let typed = self.typing.take();
        let e = self.edit.as_mut()?;
        if focus == e.button() {
            let values = serde_json::to_value(&e.values).unwrap_or_default().to_string();
            return match e.what.clone() {
                What::Template(id) => Some(Act::Run {
                    argv: vec!["templates".to_string(), "apply".into(), "--template".into(), id, "--values".into(), values],
                    what: e.title.clone(),
                }),
                What::Race { form, race } => Some(Act::Run {
                    argv: vec!["forms".to_string(), "apply".into(), "--form".into(), form, "--record".into(), race, "--values".into(), values],
                    what: e.title.clone(),
                }),
                What::Try => {
                    let mark = if e.problems.is_empty() { Mark::Ok } else { Mark::Warn };
                    let text = if e.problems.is_empty() { words::t(words::THESE_VALUES_ARE_GOOD).to_string() } else { e.problems.values().cloned().collect::<Vec<_>>().join("; ") };
                    self.note = Some((mark, text));
                    None
                }
            };
        }
        let f = e.fields.get(focus)?.clone();
        match (f.ty, typed) {
            (Ty::Bool | Ty::Choice, _) => e.step(focus, 1),
            (_, Some(text)) => match f.parse(&text) {
                Ok(v) => {
                    e.values.insert(f.key.clone(), v);
                    e.check();
                }
                Err(why) => {
                    self.note = Some((Mark::Warn, why));
                    self.typing = Some(text);
                }
            },
            (_, None) => {
                self.typing = Some(e.shown(&f));
            }
        }
        None
    }

    /// Esc / B: out of a text, then out of the form editor (true); else nothing of the page's.
    pub fn back(&mut self) -> bool {
        if self.typing.take().is_some() {
            return true;
        }
        if self.edit.take().is_some() {
            self.focus = self.list_focus;
            self.note = None;
            self.clamp();
            return true;
        }
        if self.armed.take().is_some() {
            return true;
        }
        false
    }

    /// Do what an [`Act`] asks that does not need the window (Copy is the shell's: the clipboard is the window's).
    pub fn act(&mut self, a: &Act) {
        match a {
            Act::Copy(_) => {}
            Act::Run { argv, what } => self.start(argv.clone(), what.clone()),
            Act::Rules => self.run_rules(),
        }
        self.last_read = f32::NEG_INFINITY;
    }

    fn start(&mut self, argv: Vec<String>, what: String) {
        let Some(dir) = self.dir() else { return };
        if self.running.is_some() {
            return;
        }
        let studio = self.studio.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut env = ob_studio::cli::Env::system();
            env.studio = studio;
            let mut argv = argv;
            argv.extend(["--mod".to_string(), dir.to_string_lossy().into_owned(), "--wait".into(), "60".into()]);
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let code = ob_studio::cli::run(&argv, &env, &mut out, &mut err);
            let lines = String::from_utf8_lossy(&out)
                .lines()
                .chain(String::from_utf8_lossy(&err).lines())
                .map(str::to_string)
                .collect();
            let _ = tx.send((code, lines));
        });
        self.note = Some((Mark::Info, format!("{what}…")));
        let seq = self.data.as_ref().and_then(|d| d.steps.first()).map_or(0, |s| s.seq);
        self.running = Some((what, seq, rx));
    }

    /// Run the check rules on the mod as it is now.
    fn run_rules(&mut self) {
        let Some(d) = self.data.clone() else { return };
        let h = History::open_read(&d.dir, &store::editor_dir(&self.maps, &d.folder), &ob_studio::mod_docs(&d.dir), Arc::new(disk::Real)).ok();
        let Some(h) = h else { return };
        let Some(map) = h.doc(store::FILE).and_then(|t| MapMod::parse(t).ok()) else { return };
        let docs = |n: &str| h.doc(n).map(str::to_string);
        let found = rules::checks_of(&self.roots(&d.dir), &rules::Inputs { map: &map, doc: &docs });
        self.output = found
            .iter()
            .map(|c| {
                let mark = if c.ok {
                    Mark::Ok
                } else if c.level == ob_studio::session::Level::Error {
                    Mark::Error
                } else {
                    Mark::Warn
                };
                (mark, c.text.clone())
            })
            .take(RUN_LINES)
            .collect();
        let bad = found.iter().filter(|c| !c.ok).count();
        self.note = Some((if bad == 0 { Mark::Ok } else { Mark::Warn }, home::plural(bad, "finding", "findings")));
    }

    /// Take in the answer of a command being run, if it has come.
    pub fn poll(&mut self) {
        let Some((what, seq, rx)) = &self.running else { return };
        let (code, lines) = match rx.try_recv() {
            Ok(d) => d,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => (1, vec![]),
        };
        let (what, before) = (what.clone(), *seq);
        self.running = None;
        // A step was made when the history has a newer one than the page last listed.
        let folder = self.data.as_ref().map(|d| d.folder.clone());
        self.load(folder.as_deref());
        let made = self.data.as_ref().and_then(|d| d.steps.first()).is_some_and(|s| s.seq > before);
        if made {
            self.changed = true;
            if self.edit.take().is_some() {
                self.focus = self.list_focus;
            }
        }
        self.note = Some(match code {
            0 => (Mark::Ok, lines.first().cloned().unwrap_or_else(|| what.clone())),
            _ => (Mark::Warn, lines.first().cloned().unwrap_or_else(|| what.clone())),
        });
        self.output = lines.into_iter().take(RUN_LINES).map(|l| (if code == 0 { Mark::Info } else { Mark::Warn }, l)).collect();
        self.last_read = f32::NEG_INFINITY;
    }

    /// Draw the page into the slab's `inner` rect; the act the user asked for.
    pub fn draw(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool, time: f32) -> Option<Act> {
        self.poll();
        if self.edit.is_none() && self.typing.is_none() && (time - self.last_read >= REREAD || time < self.last_read) {
            let folder = self.data.as_ref().map(|d| d.folder.clone());
            self.last_read = time;
            self.load(folder.as_deref());
        }
        let mut drawn = Drawn::default();
        let act = self.draw_page(ui, inner, focused, time, &mut drawn);
        self.last = drawn;
        act
    }

    fn draw_page(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool, time: f32, drawn: &mut Drawn) -> Option<Act> {
        let t = tokens();
        let p = ui.painter().clone();
        let mut clip = p.clone();
        clip.set_clip_rect(inner);
        clip.text(inner.left_top(), Align2::LEFT_TOP, words::t(words::AUTOMATION), font(TITLE, 34.0), rgb(t.lime));
        let Some(d) = self.data.clone() else {
            let g = p.layout(words::t(words::AUTOMATION_SHOW_A_MOD_OPEN_ONE).to_string(), font("body", 16.0), rgb(t.dim), inner.width());
            p.galley(inner.left_top() + vec2(0.0, 58.0), g, rgb(t.dim));
            return None;
        };
        let body = Rect::from_min_max(pos2(inner.left(), inner.top() + 56.0), inner.max);
        let w = body.width().min(COLUMN_W);
        let left = body.left();
        let row_h = if inner.height() < 560.0 { 32.0 } else { 36.0 };
        let label_w = (w * 0.30).clamp(130.0, 260.0);

        enum Item {
            Head(String),
            /// A row: `slot` is its place in the keys' walk; `value` is shown unless the row is being typed in.
            Row { slot: Option<usize>, mark: Mark, name: String, value: String, text: bool },
            Text { text: String, size: f32, dim: bool, mark: Option<Mark> },
            Chips(usize),
        }
        let mut items: Vec<Item> = Vec::new();
        let list = self.lines();
        let slot_of = |l: Line| list.iter().position(|x| *x == l);
        match &self.edit {
            Some(e) => {
                items.push(Item::Head(e.title.clone()));
                items.push(Item::Text { text: words::t(words::KEYS_FORM_LINE).into(), size: 13.0, dim: true, mark: None });
                for (i, f) in e.fields.iter().enumerate() {
                    let shown = e.shown(f);
                    let bad = e.problems.get(&f.key);
                    items.push(Item::Row {
                        slot: Some(i),
                        mark: if bad.is_some() { Mark::Warn } else { Mark::Ok },
                        name: f.title().to_string(),
                        value: match f.ty {
                            Ty::Bool | Ty::Choice => format!("‹ {shown} ›"),
                            _ => shown,
                        },
                        text: matches!(f.ty, Ty::Text | Ty::Int | Ty::Float),
                    });
                    if let Some(why) = bad {
                        items.push(Item::Text { text: why.clone(), size: 13.0, dim: false, mark: Some(Mark::Warn) });
                    } else if !f.help.is_empty() {
                        items.push(Item::Text { text: f.help.clone(), size: 13.0, dim: true, mark: None });
                    }
                }
                let make = match e.what {
                    What::Template(_) => words::t(words::MAKE_IT),
                    What::Race { .. } => words::t(words::APPLY),
                    What::Try => words::t(words::APPLY),
                };
                items.push(Item::Row {
                    slot: Some(e.button()),
                    mark: if e.problems.is_empty() { Mark::Info } else { Mark::Warn },
                    name: make.to_string(),
                    value: String::new(),
                    text: false,
                });
            }
            None => {
                if list.contains(&Line::Selection) {
                    items.push(Item::Row {
                        slot: slot_of(Line::Selection),
                        mark: Mark::Info,
                        name: words::t(words::SELECTION).into(),
                        value: if self.selection.is_empty() { words::t(words::SELECTION_HINT).to_string() } else { self.selection.clone() },
                        text: true,
                    });
                }
                items.push(Item::Head(words::t(words::TOOLS).into()));
                if d.tools.items.is_empty() {
                    items.push(Item::Text { text: words::t(words::NO_TOOLS).into(), size: 14.0, dim: true, mark: None });
                }
                for (i, tool) in d.tools.items.iter().enumerate() {
                    items.push(Item::Row {
                        slot: slot_of(Line::Tool(i)),
                        mark: if tool.output == Output::Step { Mark::Warn } else { Mark::Info },
                        name: tool.name.clone(),
                        value: tool_may(tool),
                        text: false,
                    });
                    if self.armed.as_deref() == Some(&tool.id) {
                        items.push(Item::Text { text: tool.command_line(), size: 13.0, dim: false, mark: None });
                        items.push(Item::Text {
                            text: format!("{} {}", words::t(words::TOOL_RUNS_AS_YOU), words::t(words::TOOL_ENTER_AGAIN)),
                            size: 13.0,
                            dim: false,
                            mark: Some(Mark::Warn),
                        });
                    } else if !tool.summary.is_empty() {
                        items.push(Item::Text { text: tool.summary.clone(), size: 13.0, dim: true, mark: None });
                    }
                }
                for u in &d.tools.unread {
                    items.push(Item::Text { text: format!("{}: {}", u.file, u.why), size: 13.0, dim: false, mark: Some(Mark::Warn) });
                }
                items.push(Item::Head(words::t(words::NEW_FROM_TEMPLATE).into()));
                if d.templates.items.is_empty() {
                    items.push(Item::Text { text: words::t(words::NO_TEMPLATES).into(), size: 14.0, dim: true, mark: None });
                }
                for (i, tpl) in d.templates.items.iter().enumerate() {
                    let asks: Vec<&str> = tpl.fields.iter().map(Field::title).collect();
                    items.push(Item::Row {
                        slot: slot_of(Line::Template(i)),
                        mark: Mark::Info,
                        name: tpl.title.clone(),
                        value: format!("{} · {}", tpl.origin.word(), asks.join(", ")),
                        text: false,
                    });
                    if !tpl.summary.is_empty() {
                        items.push(Item::Text { text: tpl.summary.clone(), size: 13.0, dim: true, mark: None });
                    }
                }
                for u in &d.templates.unread {
                    items.push(Item::Text { text: format!("{}: {}", u.file, u.why), size: 13.0, dim: false, mark: Some(Mark::Warn) });
                }
                items.push(Item::Head(words::t(words::FORMS).into()));
                for (i, f) in d.forms.items.iter().enumerate() {
                    if f.record == "race" {
                        if d.races.is_empty() {
                            items.push(Item::Text { text: format!("{}: {}", f.title, words::t(words::NO_RACE_TO_EDIT)), size: 14.0, dim: true, mark: None });
                        }
                        for (j, r) in d.races.iter().enumerate() {
                            items.push(Item::Row {
                                slot: slot_of(Line::Form(i, Some(j))),
                                mark: Mark::Info,
                                name: format!("{} · {}", f.title, r.name),
                                value: format!("{} · {}", f.origin.word(), words::t(words::EDIT_WITH_THE_FORM)),
                                text: false,
                            });
                        }
                    } else {
                        items.push(Item::Row {
                            slot: slot_of(Line::Form(i, None)),
                            mark: Mark::Info,
                            name: f.title.clone(),
                            value: format!("{} · {}", f.origin.word(), words::t(words::TRY_THE_FORM)),
                            text: false,
                        });
                    }
                }
                items.push(Item::Head(words::t(words::CHECK_RULES).into()));
                if d.rules.items.is_empty() {
                    items.push(Item::Text { text: words::t(words::NO_RULES).into(), size: 14.0, dim: true, mark: None });
                }
                for r in &d.rules.items {
                    items.push(Item::Text {
                        text: format!("{} · {} · {}", r.title, rules::level_word(r.level), r.origin.word()),
                        size: 13.0,
                        dim: true,
                        mark: None,
                    });
                }
                for u in &d.rules.unread {
                    items.push(Item::Text { text: format!("{}: {}", u.file, u.why), size: 13.0, dim: false, mark: Some(Mark::Warn) });
                }
                items.push(Item::Row {
                    slot: slot_of(Line::RunRules),
                    mark: Mark::Info,
                    name: words::t(words::RUN_THE_RULES).into(),
                    value: words::t(words::RUN_THE_RULES_VALUE).into(),
                    text: false,
                });
                items.push(Item::Head(words::t(words::SCRIPT_LINES).into()));
                if d.steps.is_empty() {
                    items.push(Item::Text { text: words::t(words::NO_STEPS).into(), size: 14.0, dim: true, mark: None });
                }
                for (i, s) in d.steps.iter().enumerate() {
                    items.push(Item::Row {
                        slot: slot_of(Line::Step(i)),
                        mark: if s.line.is_some() { Mark::Info } else { Mark::Warn },
                        name: format!("{} {}", words::t(words::STEP), s.seq),
                        value: s.label.clone(),
                        text: false,
                    });
                    if s.line.is_some() {
                        items.push(Item::Chips(i));
                    } else {
                        items.push(Item::Text { text: words::t(words::NO_SCRIPT_LINE).into(), size: 13.0, dim: true, mark: None });
                    }
                }
                items.push(Item::Row {
                    slot: slot_of(Line::Pasted),
                    mark: Mark::Info,
                    name: words::t(words::RUN_A_PASTED_LINE).into(),
                    value: if self.pasted.is_empty() { words::t(words::PASTED_LINE_HINT).to_string() } else { self.pasted.clone() },
                    text: true,
                });
                items.push(Item::Row {
                    slot: slot_of(Line::RunPasted),
                    mark: Mark::Info,
                    name: words::t(words::RUN_THE_LINE).into(),
                    value: words::t(words::RUN_THE_LINE_VALUE).into(),
                    text: false,
                });
            }
        }
        if let Some((mark, note)) = &self.note {
            items.push(Item::Text { text: note.clone(), size: 14.0, dim: false, mark: Some(*mark) });
        }
        if !self.output.is_empty() {
            items.push(Item::Head(words::t(words::THE_LAST_RUN).into()));
            for (m, l) in &self.output {
                items.push(Item::Text { text: l.clone(), size: 13.0, dim: false, mark: Some(*m) });
            }
        }

        // Heights.
        let wrap_w = w - 40.0;
        let mut y = 0.0;
        let mut placed: Vec<(f32, f32)> = Vec::new();
        for it in &items {
            let h = match it {
                Item::Head(_) => 38.0,
                Item::Row { .. } => row_h,
                Item::Text { text, size, mark, .. } => {
                    let ww = if mark.is_some() { wrap_w - 22.0 } else { wrap_w };
                    p.layout(text.clone(), font("body", *size), rgb(t.dim), ww).size().y.max(20.0) + 4.0
                }
                Item::Chips(_) => 34.0,
            };
            placed.push((y, h));
            y += h;
        }
        let content = y;
        let focus = self.focus;
        let focus_at = items.iter().position(|it| matches!(it, Item::Row { slot: Some(s), .. } if *s == focus));
        if ui.rect_contains_pointer(body) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        if let Some(i) = focus_at {
            let (a, h) = placed[i];
            let extra = if matches!(self.line(), Some(Line::Step(_))) && self.edit.is_none() { 34.0 } else { 0.0 };
            if a + h + extra - self.scroll > body.height() {
                self.scroll = a + h + extra - body.height();
            }
            if a - self.scroll < 0.0 {
                self.scroll = a;
            }
        }
        self.scroll = self.scroll.clamp(0.0, (content - body.height()).max(0.0));

        // Draw.
        let mut act = None;
        let mut clicked: Option<usize> = None;
        let mut clipper = p.clone();
        clipper.set_clip_rect(body);
        let step_here = if self.edit.is_none() { self.line() } else { None };
        for (it, (a, h)) in items.iter().zip(&placed) {
            let r = Rect::from_min_size(pos2(left, body.top() + a - self.scroll), vec2(w, *h));
            if r.bottom() < body.top() || r.top() > body.bottom() {
                continue;
            }
            let whole = r.top() >= body.top() - 0.5 && r.bottom() <= body.bottom() + 0.5;
            match it {
                Item::Head(name) => {
                    clipper.text(pos2(r.left(), r.bottom() - 8.0), Align2::LEFT_BOTTOM, name, font("body", 12.0), rgb(t.dim));
                }
                Item::Text { text, size, dim, mark } => {
                    if let Some(m) = mark {
                        draw::lamp(&clipper, pos2(r.left() + 14.0, r.top() + 12.0), 11.0, *m, time);
                    }
                    let col = if *dim { rgb(t.dim) } else { rgb(t.ink) };
                    let g = p.layout(text.clone(), font("body", *size), col, wrap_w - if mark.is_some() { 22.0 } else { 0.0 });
                    clipper.galley(pos2(r.left() + 32.0, r.top() + 2.0), g, col);
                }
                Item::Chips(i) => {
                    let here = matches!(step_here, Some(Line::Step(j)) if j == *i);
                    let mut x = r.left() + 32.0;
                    for (k, name) in [words::t(words::COPY_AS_SCRIPT_LINE), words::t(words::RUN_AGAIN)].into_iter().enumerate() {
                        let bw = if k == 0 { 190.0 } else { 120.0 };
                        let b = Rect::from_min_size(pos2(x, r.top() + 2.0), vec2(bw, 30.0));
                        x += bw + 8.0;
                        let hit = draw::named(ui.interact(b, egui::Id::new(("automation-chip", *i, k)), egui::Sense::click()), name);
                        clipper.rect_filled(b, 6.0, if k == 0 { rgb(t.play) } else { theme::over(t.button_fill, t.slab.over(t.page)) });
                        clipper.text(b.center(), Align2::CENTER_CENTER, name, font("body", 14.0), if k == 0 { rgb(t.on_play) } else { rgb(t.ink) });
                        if here && focused && self.choice == k {
                            clipper.rect_stroke(b.expand(3.0), 8.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
                            drawn.focus = Some(b);
                        }
                        if hit.clicked() {
                            self.focus = slot_of(Line::Step(*i)).unwrap_or(0);
                            self.choice = k;
                            act = self.activate();
                        }
                    }
                    if whole {
                        drawn.rows.push(r);
                    }
                }
                Item::Row { slot, mark, name, value, text } => {
                    if whole {
                        drawn.rows.push(r);
                    }
                    let is_focus = *slot == Some(self.focus);
                    draw::row_head(&clipper, r, *mark, name, 15.0, time);
                    let cell_x = r.left() + (label_w + 40.0).max(32.0 + p.layout_no_wrap(name.clone(), font("body", 15.0), rgb(t.dim)).size().x + 16.0).min(w * 0.6);
                    if is_focus && *text && self.typing.is_some() {
                        let cell = Rect::from_min_max(pos2(cell_x, r.top() + 3.0), r.max - vec2(6.0, 3.0));
                        let mut s = self.typing.clone().unwrap_or_default();
                        let resp = ui.put(cell, egui::TextEdit::singleline(&mut s).font(font("body", 15.0)));
                        resp.request_focus();
                        self.typing = Some(s);
                    } else {
                        let shown = draw::elide(&p, value, font("body", 15.0), (r.right() - cell_x - 6.0).max(20.0), true);
                        clipper.text(pos2(cell_x, r.center().y), Align2::LEFT_CENTER, shown, font("body", 15.0), rgb(t.ink));
                    }
                    clipper.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, draw::rule()));
                    if is_focus && focused {
                        clipper.rect_stroke(r.expand2(vec2(2.0, 0.0)), 6.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Inside);
                        drawn.focus = Some(r);
                    }
                    if let Some(s) = slot
                        && draw::named(
                            ui.interact(r.intersect(body), egui::Id::new(("automation-row", *s, name.clone())), egui::Sense::click()),
                            format!("{name} {value}"),
                        )
                        .clicked()
                    {
                        clicked = Some(*s);
                    }
                }
            }
        }
        if let Some(s) = clicked
            && self.typing.is_none()
        {
            self.focus = s;
            self.choice = 0;
            act = act.or_else(|| self.activate());
        }
        act
    }
}
