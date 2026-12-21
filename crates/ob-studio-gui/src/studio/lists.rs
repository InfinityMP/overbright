//! The Conflicts and Extensions pages (Ctrl+M, `ob://<mod>/@conflicts`; Ctrl+H, `ob://<mod>/@extensions`;
//! docs/modding/studio.md, "Conflicts" and "Extensions"): two lists of rows walked with ↑ ↓, each row with chips
//! chosen with ← → and taken with Enter, built like the Agents page.
//!
//! * **Conflicts**: what a git merge of the mod's files left ([`ob_studio::vcs_merge`]): for each field both
//!   sides changed, the base, ours and theirs values; Keep ours, Take theirs or Edit (a typed value). Each is one
//!   step of the mod's history, made by the command line's `vcs resolve`.
//! * **Saves** (Ctrl+F, `ob://<mod>/@saves`): [`super::saves`], the save editor, built on the same rows and chips.
//! * **Extensions**: the install dialog (a folder or `.zip`, what it adds and may read and write, listed before
//!   anything is copied), the installed extensions with On/Off and Remove ([`ob_studio::extensions`]; `ext show`,
//!   `ext install`, `ext on`, `ext off`, `ext remove`).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Align2, Rect, Stroke, StrokeKind, pos2, vec2};
use ob_look::lamp::Mark;
use ob_map::tools::map::store;
use ob_studio::extensions::{self, Installed, Plan};
use ob_studio::vcs_merge::{self, Conflict};

use crate::editor::theme::{self, TITLE, font, rgb, tokens};

use super::draw;
use super::cars;
use super::live;
use super::saves;
use super::words;

/// How often the page reads the disk again while it is open, in seconds.
const REREAD: f32 = 1.0;
/// The widest the page's column gets.
const COLUMN_W: f32 = 940.0;

/// Which of the two pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Conflicts,
    Extensions,
    Saves,
    Cars,
    Live,
}

/// The rows the keys and the pad walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// Extensions: the folder or `.zip` to install from (a text field).
    From,
    /// Extensions: show what it adds; with the list up, the Install and Cancel chips.
    Show,
    /// Extensions: an installed one (chips: On or Off, Remove).
    Ext(usize),
    /// Conflicts: one entry (chips: Keep ours, Take theirs, Edit).
    Conflict(usize),
    /// Saves: a row of [`saves`].
    Save(saves::Id),
    /// Cars: a row of [`cars`].
    Car(cars::Id),
    /// Live: a row of [`live`].
    Live(live::Id),
}

type Done = (Mark, String, bool);

/// One thing the page draws, top to bottom.
pub(super) enum Item {
    Head(String),
    /// A row; `tag` is a short label at its right end (Saves: Experimental).
    Row { line: Option<Line>, mark: Mark, name: String, value: String, tag: Option<String> },
    Text { text: String, dim: bool, mark: Option<Mark> },
    Chips(Line),
    /// Live's header strip: one line with the lamp, the name, the value and a button at the right end.
    Bar { line: Option<Line>, mark: Mark, name: String, value: String, button: Option<String> },
    /// A row of boxes (Live's health numbers): label, value and a lamp when the value is a verdict.
    Tiles(Vec<(String, String, Option<Mark>)>),
}

/// The page's state in one window.
pub struct Page {
    maps: PathBuf,
    pub which: Which,
    folder: Option<String>,
    root: PathBuf,
    pub conflicts: Vec<Conflict>,
    pub installed: Vec<Installed>,
    pub focus: usize,
    /// The chip the keys are on in the focused row.
    pub choice: usize,
    /// The text field being typed in: the install source, or a conflict's edited value.
    pub editing: Option<String>,
    pub from: String,
    /// What installing would do, once shown, and the line the install dialog says for it.
    pub plan: Option<Result<Plan, String>>,
    /// Remove was asked once for this installed one; Enter again removes it.
    pub confirm_remove: Option<usize>,
    pub note: Option<(Mark, String)>,
    /// A conflict being decided on a thread of its own (the step may go through Studio's inbox).
    running: Option<Receiver<Done>>,
    /// The mod's own history changed (a conflict was decided): the shell reads the mod again.
    pub changed: bool,
    last_read: f32,
    scroll: f32,
    pub last: Drawn,
    /// The Saves page's state.
    pub saves: saves::State,
    /// The Cars workspace's state.
    pub cars: cars::State,
    /// The Live page's state.
    pub live: live::State,
}

/// What was drawn where (for the tests' clip check).
#[derive(Clone, Debug)]
pub struct Drawn {
    pub rows: Vec<Rect>,
    pub focus: Option<Rect>,
    /// The chips of the rows in view.
    pub chips: Vec<Rect>,
    /// The rows' area, the height of everything on the page and how far it is scrolled (the scroll bar shows when
    /// the page is taller than the area).
    pub body: Rect,
    pub content: f32,
    pub scroll: f32,
    /// Live's tiles in view.
    pub tiles: Vec<Rect>,
}

impl Default for Drawn {
    fn default() -> Drawn {
        Drawn { rows: vec![], focus: None, chips: vec![], body: Rect::NOTHING, content: 0.0, scroll: 0.0, tiles: vec![] }
    }
}

const TILE_H: f32 = 56.0;
const TILE_GAP: f32 = 8.0;
/// The least width of a tile.
const TILE_MIN_W: f32 = 150.0;

/// How many tiles share a row of `width`: as many as fit at their least width, spread evenly over the rows they need
/// (six that fit five go three and three).
fn tile_per_row(n: usize, width: f32) -> usize {
    let fit = (((width + TILE_GAP) / (TILE_MIN_W + TILE_GAP)).floor() as usize).clamp(1, n.max(1));
    n.max(1).div_ceil(n.max(1).div_ceil(fit))
}

fn tile_rows(n: usize, width: f32) -> usize {
    n.div_ceil(tile_per_row(n, width))
}

/// Where a row's chips go, from the row's left edge and top: side by side, on to a further line of 34 points when the
/// next one would pass `width`.
fn chip_places(p: &egui::Painter, names: &[&str], width: f32) -> Vec<Rect> {
    let (mut x, mut y) = (0.0, 2.0);
    names
        .iter()
        .map(|name| {
            let w = (p.layout_no_wrap(name.to_string(), font("body", 14.0), egui::Color32::WHITE).size().x + 28.0).max(104.0);
            if x > 0.0 && x + w > width {
                (x, y) = (0.0, y + 34.0);
            }
            let at = Rect::from_min_size(pos2(x, y), vec2(w, 30.0));
            x += w + 8.0;
            at
        })
        .collect()
}

impl Page {
    pub fn new(maps: PathBuf, which: Which) -> Page {
        Page {
            maps,
            which,
            folder: None,
            root: extensions::default_root(),
            conflicts: vec![],
            installed: vec![],
            focus: 0,
            choice: 0,
            editing: None,
            from: String::new(),
            plan: None,
            confirm_remove: None,
            note: None,
            running: None,
            changed: false,
            last_read: f32::NEG_INFINITY,
            scroll: 0.0,
            last: Drawn::default(),
            saves: saves::State::new(),
            cars: cars::State::new(),
            live: live::State::new(),
        }
    }

    /// Install into and list this folder instead of Studio's own (tests).
    pub fn set_root(&mut self, root: PathBuf) {
        self.root = root;
    }

    fn mod_dir(&self) -> Option<PathBuf> {
        self.folder.as_ref().map(|f| self.maps.join(f))
    }

    /// Read the disk (every visit, and every second while the page is open).
    pub fn load(&mut self, folder: Option<&str>) {
        let other = self.folder.as_deref() != folder;
        self.folder = folder.map(str::to_string);
        match self.which {
            Which::Conflicts => {
                self.conflicts = match &self.folder {
                    Some(f) => vcs_merge::read(&store::editor_dir(&self.maps, f)),
                    None => vec![],
                };
            }
            Which::Extensions => self.installed = extensions::list(&self.root),
            Which::Saves => self.saves.reload(),
            Which::Cars => {}
            Which::Live => self.live.load(),
        }
        if other {
            self.focus = 0;
            self.choice = 0;
            self.editing = None;
            self.plan = None;
            self.confirm_remove = None;
            self.note = None;
            self.scroll = 0.0;
        }
        self.clamp();
    }

    fn clamp(&mut self) {
        self.focus = self.focus.min(self.lines().len().saturating_sub(1));
    }

    /// The rows the keys walk.
    pub fn lines(&self) -> Vec<Line> {
        match self.which {
            Which::Conflicts => (0..self.conflicts.len()).map(Line::Conflict).collect(),
            Which::Extensions => {
                let mut v = vec![Line::From, Line::Show];
                v.extend((0..self.installed.len()).map(Line::Ext));
                v
            }
            Which::Saves => self.saves.lines().into_iter().map(Line::Save).collect(),
            Which::Cars => self.cars.lines().into_iter().map(Line::Car).collect(),
            Which::Live => self.live.lines().into_iter().map(Line::Live).collect(),
        }
    }

    pub fn line(&self) -> Option<Line> {
        self.lines().get(self.focus).copied()
    }

    /// The chips of a row, in order.
    fn chips(&self, l: Line) -> Vec<&'static str> {
        match l {
            Line::From => vec![],
            Line::Show => match &self.plan {
                Some(Ok(_)) => vec![words::t(words::INSTALL), words::t(words::CANCEL)],
                _ => vec![],
            },
            Line::Ext(i) => {
                let on = self.installed.get(i).is_some_and(|e| e.enabled);
                vec![if on { words::t(words::TURN_OFF) } else { words::t(words::TURN_ON) }, words::t(words::REMOVE)]
            }
            Line::Conflict(_) => vec![words::t(words::KEEP_OURS), words::t(words::TAKE_THEIRS), words::t(words::EDIT)],
            Line::Save(id) => self.saves.chips(id),
            Line::Car(id) => self.cars.chips(id),
            Line::Live(id) => self.live.chips(id),
        }
    }

    /// The chips' words as drawn (Live's Undo chip counts down).
    fn chip_labels(&self, l: Line) -> Vec<String> {
        match l {
            Line::Live(id) => self.live.chip_labels(id),
            _ => self.chips(l).into_iter().map(String::from).collect(),
        }
    }

    /// Whether chip `k` of a row is drawn as the main one.
    fn chip_main(&self, l: Line, k: usize) -> bool {
        match l {
            Line::Save(id) => self.saves.chip_main(id, k),
            Line::Car(id) => self.cars.chip_main(id, k),
            Line::Live(id) => self.live.chip_main(id, k),
            Line::Ext(_) => false,
            _ => k == 0,
        }
    }

    pub fn step_focus(&mut self, d: i32) -> bool {
        if self.editing.is_some() {
            return false;
        }
        let before = self.focus;
        self.focus = (self.focus as i32 + d).clamp(0, (self.lines().len() as i32 - 1).max(0)) as usize;
        self.choice = self.default_chip();
        self.confirm_remove = None;
        self.focus != before
    }

    /// The chip a row starts on: the first, or (Saves) the one that is current.
    fn default_chip(&self) -> usize {
        match self.line() {
            Some(Line::Save(id)) => self.saves.default_chip(id),
            Some(Line::Live(id)) => self.live.default_chip(id),
            _ => 0,
        }
    }

    /// ← → on the focused row: the chip.
    pub fn change(&mut self, d: i32) {
        if self.editing.is_some() {
            return;
        }
        if let Some(l) = self.line() {
            let n = self.chips(l).len();
            if n > 0 {
                self.choice = (self.choice as i32 + d).clamp(0, n as i32 - 1) as usize;
                // Live's tab chips walk the tabs as they are reached.
                if l == Line::Live(live::Id::Tab) {
                    self.live.tab = self.choice;
                }
            }
        }
    }

    /// Whether a text field has the typed letters.
    pub fn typing(&self) -> bool {
        self.editing.is_some()
    }

    /// Enter / A on the focused row.
    pub fn activate(&mut self) -> bool {
        let Some(line) = self.line() else { return false };
        let done = self.activate_line(line);
        // Saves: a row that appears above (the Draft row) must not take the focus off the row just used.
        if let Line::Save(_) = line
            && self.saves.want.is_none()
            && let Some(i) = self.lines().iter().position(|l| *l == line)
        {
            self.focus = i;
        }
        done
    }

    fn activate_line(&mut self, line: Line) -> bool {
        if let Some(text) = self.editing.take() {
            match line {
                Line::From => {
                    self.from = text.trim().to_string();
                    self.plan = None;
                }
                Line::Conflict(i) => self.resolve(i, "value", Some(text)),
                Line::Save(id) => self.note = self.saves.commit_text(id, &text),
                Line::Car(id) => self.note = self.cars.commit_text(id, &text),
                _ => {}
            }
            return true;
        }
        match line {
            Line::From => self.editing = Some(self.from.clone()),
            Line::Show => match &self.plan {
                Some(Ok(_)) if self.choice == 0 => self.install(),
                Some(Ok(_)) => self.plan = None,
                _ => self.show(),
            },
            Line::Ext(i) => self.ext(i),
            Line::Conflict(i) => match self.choice {
                0 => self.resolve(i, "ours", None),
                1 => self.resolve(i, "theirs", None),
                _ => self.editing = Some(self.conflicts.get(i).and_then(|c| c.ours.clone()).unwrap_or_default()),
            },
            Line::Save(id) => match self.saves.activate(id, self.choice) {
                saves::Act::Text(seed) => self.editing = Some(seed),
                saves::Act::Note(n) => self.note = n,
            },
            Line::Car(id) => match self.cars.activate(id, self.choice) {
                cars::Act::Text(seed) => self.editing = Some(seed),
                cars::Act::Note(n) => self.note = n,
            },
            Line::Live(id) => {
                let live::Act::Note(n) = self.live.activate(id, self.choice);
                self.note = n;
                // The page changed under the focus (the servers list, a connection): start at the top.
                if std::mem::take(&mut self.live.reset) {
                    self.focus = 0;
                    self.choice = 0;
                    self.scroll = 0.0;
                    return true;
                }
            }
        }
        self.clamp();
        if let Some(id) = self.saves.want.take() {
            self.focus = self.lines().iter().position(|l| *l == Line::Save(id)).unwrap_or(0);
            self.choice = self.default_chip();
        }
        self.choice = self.choice.min(self.chips(self.line().unwrap_or(Line::From)).len().saturating_sub(1));
        true
    }

    /// Esc / B: out of the text field or the open list (true), else nothing of the page's.
    pub fn back(&mut self) -> bool {
        if self.editing.take().is_some() {
            return true;
        }
        if self.plan.take().is_some() {
            return true;
        }
        if self.which == Which::Saves
            && let Some(n) = self.saves.back()
        {
            self.note = n;
            self.focus = 0;
            self.choice = 0;
            return true;
        }
        if self.which == Which::Live && self.live.back() {
            self.focus = 0;
            self.choice = 0;
            self.scroll = 0.0;
            return true;
        }
        self.confirm_remove.take().is_some()
    }

    /// The install dialog for `from`, as if it was typed and shown (a `--shot`).
    pub fn show_install(&mut self, from: &str) {
        self.from = from.to_string();
        self.show();
    }

    fn show(&mut self) {
        if self.from.trim().is_empty() {
            self.note = Some((Mark::Error, words::t(words::SAY_WHAT_TO_INSTALL).into()));
            return;
        }
        let plan = extensions::plan(&self.root, Path::new(self.from.trim()));
        if let Err(e) = &plan {
            self.note = Some((Mark::Error, e.clone()));
        } else {
            self.note = None;
        }
        self.plan = Some(plan);
        self.choice = 0;
    }

    fn install(&mut self) {
        let Some(Ok(plan)) = self.plan.take() else { return };
        self.note = Some(match extensions::install(&self.root, &plan) {
            Ok(i) => {
                self.from.clear();
                (Mark::Ok, format!("{}: {} {}", words::t(words::INSTALLED), i.name, plan.manifest.version))
            }
            Err(e) => (Mark::Error, e),
        });
        self.installed = extensions::list(&self.root);
    }

    fn ext(&mut self, i: usize) {
        let Some(e) = self.installed.get(i).cloned() else { return };
        if self.choice == 0 {
            let on = !e.enabled;
            self.note = Some(match extensions::set_enabled(&self.root, &e.name, on) {
                Ok(()) => (Mark::Ok, format!("{} {}", e.name, if on { words::t(words::IN_GAME_ON_SHORT) } else { words::t(words::OFF) })),
                Err(err) => (Mark::Error, err),
            });
        } else if self.confirm_remove == Some(i) {
            self.confirm_remove = None;
            self.note = Some(match extensions::remove(&self.root, &e.name) {
                Ok(()) => (Mark::Ok, format!("{}: {}", words::t(words::REMOVED), e.name)),
                Err(err) => (Mark::Error, err),
            });
            self.focus = self.focus.saturating_sub(1);
        } else {
            self.confirm_remove = Some(i);
            self.note = Some((Mark::Warn, format!("{} {}", words::t(words::ENTER_AGAIN_TO_REMOVE), e.name)));
        }
        self.installed = extensions::list(&self.root);
        self.clamp();
    }

    /// Decide conflict `i` (`vcs resolve`) on a thread of its own: the step may go through Studio's inbox.
    fn resolve(&mut self, i: usize, pick: &str, value: Option<String>) {
        let (Some(c), Some(dir)) = (self.conflicts.get(i).cloned(), self.mod_dir()) else { return };
        if self.running.is_some() {
            return;
        }
        let pick = pick.to_string();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let d = dir.to_string_lossy().to_string();
            let mut argv = vec!["vcs", "resolve", "--mod", &d, "--doc", &c.doc, "--item", &c.item, "--pick", &pick];
            if !c.field.is_empty() {
                argv.extend(["--field", &c.field]);
            }
            let v = value.unwrap_or_default();
            if pick == "value" {
                argv.extend(["--value", &v]);
            }
            let (code, lines) = ob_studio::cli::run_for_window(&argv);
            let first = lines.first().map(|l| l.trim_start_matches("error: ").to_string()).unwrap_or_default();
            let _ = tx.send(if code == ob_studio::cli::OK { (Mark::Ok, first, true) } else { (Mark::Error, first, false) });
        });
        self.note = Some((Mark::Info, words::t(words::MAKING_THE_EDIT).into()));
        self.running = Some(rx);
    }

    /// Take in the answer of a conflict being decided, if it has come.
    pub fn poll(&mut self) {
        let Some(rx) = &self.running else { return };
        let (mark, text, ok) = match rx.try_recv() {
            Ok(d) => d,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => (Mark::Error, "the step did not finish".into(), false),
        };
        self.running = None;
        self.changed |= ok;
        self.note = Some((mark, text));
        self.last_read = f32::NEG_INFINITY;
    }

    /// Draw the page into the slab's `inner` rect.
    pub fn draw(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool, time: f32) -> bool {
        self.poll();
        if self.which == Which::Live {
            self.live.load();
            self.live.poll();
            if self.live.connected() {
                // The session runs on its own thread: look again for what it brought.
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
            }
            if std::mem::take(&mut self.live.reset) {
                self.focus = 0;
                self.choice = 0;
                self.scroll = 0.0;
            }
            self.clamp();
        }
        if time - self.last_read >= REREAD || time < self.last_read {
            self.last_read = time;
            if self.editing.is_none() {
                let f = self.folder.clone();
                self.load(f.as_deref());
            }
        }
        let mut drawn = Drawn::default();
        let clicked = self.draw_page(ui, inner, focused, time, &mut drawn);
        self.last = drawn;
        clicked
    }

    fn draw_page(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool, time: f32, drawn: &mut Drawn) -> bool {
        let t = tokens();
        let p = ui.painter().clone();
        let title = match self.which {
            Which::Conflicts => words::t(words::CONFLICTS),
            Which::Extensions => words::t(words::EXTENSIONS),
            Which::Saves => words::t(words::SAVES),
            Which::Cars => words::t(words::CARS),
            Which::Live => words::t(words::LIVE),
        };
        let mut clip = p.clone();
        clip.set_clip_rect(inner);
        clip.text(inner.left_top(), Align2::LEFT_TOP, title, font(TITLE, 34.0), rgb(t.lime));
        let body = Rect::from_min_max(pos2(inner.left(), inner.top() + 56.0), inner.max);
        let w = body.width().min(COLUMN_W);
        let left = body.left();
        let row_h = if inner.height() < 560.0 { 32.0 } else { 36.0 };
        let label_w = (w * 0.26).clamp(120.0, 220.0);
        let wrap_w = w - 40.0;
        // The chips start 32 points in and stay clear of the scroll bar.
        let chips_w = w - 44.0;
        let mut items: Vec<Item> = Vec::new();
        match self.which {
            Which::Conflicts => {
                if self.folder.is_none() {
                    items.push(Item::Text { text: words::t(words::CONFLICTS_SHOW_A_MOD_OPEN_ONE).into(), dim: true, mark: None });
                } else {
                    items.push(Item::Text { text: words::t(words::CONFLICTS_NOTE).into(), dim: true, mark: None });
                    if self.conflicts.is_empty() {
                        items.push(Item::Text { text: words::t(words::NO_CONFLICTS).into(), dim: false, mark: Some(Mark::Ok) });
                    }
                }
                for (i, c) in self.conflicts.iter().enumerate() {
                    let l = Line::Conflict(i);
                    let editing_here = self.editing.is_some() && self.line() == Some(l);
                    items.push(Item::Row { line: Some(l), mark: Mark::Warn, name: c.name(), value: String::new(), tag: None });
                    for (label, v) in [(words::BASE, &c.base), (words::OURS, &c.ours), (words::THEIRS, &c.theirs)] {
                        let shown = v.as_deref().unwrap_or(words::t(words::NOT_THERE));
                        items.push(Item::Text { text: format!("{}: {shown}", words::t(label)), dim: true, mark: None });
                    }
                    if !editing_here {
                        items.push(Item::Chips(l));
                    }
                }
            }
            Which::Extensions => {
                items.push(Item::Head(words::t(words::INSTALL_AN_EXTENSION).into()));
                items.push(Item::Text { text: words::t(words::EXTENSIONS_NOTE).into(), dim: true, mark: None });
                let from = if self.from.is_empty() { words::t(words::INSTALL_FROM_HINT).to_string() } else { self.from.clone() };
                items.push(Item::Row { line: Some(Line::From), mark: Mark::Info, name: words::t(words::INSTALL_FROM).into(), value: from, tag: None });
                match &self.plan {
                    Some(Ok(plan)) => {
                        items.push(Item::Row { line: Some(Line::Show), mark: Mark::Warn, name: words::t(words::INSTALL_THIS).into(), value: String::new(), tag: None });
                        items.push(Item::Chips(Line::Show));
                        for l in plan.lines() {
                            items.push(Item::Text { text: l, dim: true, mark: None });
                        }
                    }
                    _ => items.push(Item::Row {
                        line: Some(Line::Show),
                        mark: Mark::Info,
                        name: words::t(words::SHOW_WHAT_IT_ADDS).into(),
                        value: String::new(),
                        tag: None,
                    }),
                }
                items.push(Item::Head(words::t(words::INSTALLED).into()));
                if self.installed.is_empty() {
                    items.push(Item::Text { text: words::t(words::NO_EXTENSIONS).into(), dim: true, mark: None });
                }
                for (i, e) in self.installed.iter().enumerate() {
                    let (mark, value) = match &e.manifest {
                        Ok(m) => (
                            if e.enabled { Mark::Ok } else { Mark::Info },
                            format!(
                                "{} · {} · {}",
                                m.version,
                                Plan::adds(m),
                                if e.enabled { words::t(words::IN_GAME_ON_SHORT) } else { words::t(words::OFF) }
                            ),
                        ),
                        Err(err) => (Mark::Error, err.clone()),
                    };
                    let name = e.manifest.as_ref().map_or_else(|_| e.name.clone(), |m| m.shown().to_string());
                    items.push(Item::Row { line: Some(Line::Ext(i)), mark, name, value, tag: None });
                    items.push(Item::Chips(Line::Ext(i)));
                }
            }
            Which::Saves => items = self.saves.items(),
            Which::Cars => items = self.cars.items(),
            Which::Live => items = self.live.items(),
        }
        if let Some((mark, note)) = &self.note {
            items.push(Item::Text { text: note.clone(), dim: false, mark: Some(*mark) });
        }

        // Heights, then the scroll that keeps the focused row in view.
        let mut y = 0.0;
        let mut placed: Vec<(f32, f32)> = Vec::new();
        for it in &items {
            let h = match it {
                Item::Head(_) => 38.0,
                Item::Row { .. } | Item::Bar { .. } => row_h,
                Item::Text { text, mark, .. } => {
                    let ww = if mark.is_some() { wrap_w - 22.0 } else { wrap_w };
                    p.layout(text.clone(), font("body", 13.0), rgb(t.dim), ww).size().y.max(20.0) + 4.0
                }
                Item::Chips(l) => {
                    let labels = self.chip_labels(*l);
                    let names: Vec<&str> = labels.iter().map(String::as_str).collect();
                    chip_places(&p, &names, chips_w).last().map_or(34.0, |b| b.bottom() + 2.0)
                }
                Item::Tiles(v) => tile_rows(v.len(), w - 12.0) as f32 * (TILE_H + TILE_GAP) + 6.0,
            };
            placed.push((y, h));
            y += h;
        }
        let content = y;
        let focus_line = self.line();
        if ui.rect_contains_pointer(body) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        let focus_at = items.iter().position(|it| matches!(it, Item::Row { line: Some(l), .. } | Item::Bar { line: Some(l), .. } if Some(*l) == focus_line));
        if let Some(i) = focus_at {
            let (a, h) = placed[i];
            // The row's own lines and chips stay with it.
            let tail: f32 = items[i + 1..]
                .iter()
                .zip(&placed[i + 1..])
                .take_while(|(it, _)| !matches!(it, Item::Row { .. } | Item::Bar { .. } | Item::Head(_)))
                .map(|(_, (_, h))| *h)
                .sum();
            if a + h + tail - self.scroll > body.height() {
                self.scroll = (a + h + tail - body.height()).min(a);
            }
            if a - self.scroll < 0.0 {
                self.scroll = a;
            }
        }
        self.scroll = self.scroll.clamp(0.0, (content - body.height()).max(0.0));

        let mut clicked: Option<(Line, Option<usize>)> = None;
        let mut clipper = p.clone();
        clipper.set_clip_rect(body);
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
                Item::Text { text, dim, mark } => {
                    if let Some(m) = mark {
                        draw::lamp(&clipper, pos2(r.left() + 14.0, r.top() + 12.0), 11.0, *m, time);
                    }
                    let col = if *dim { rgb(t.dim) } else { rgb(t.ink) };
                    let g = p.layout(text.clone(), font("body", 13.0), col, wrap_w - if mark.is_some() { 22.0 } else { 0.0 });
                    clipper.galley(pos2(r.left() + 32.0, r.top() + 2.0), g, col);
                }
                Item::Tiles(tiles) => {
                    let per = tile_per_row(tiles.len(), w - 12.0);
                    let tw = (w - 12.0 - TILE_GAP * (per as f32 - 1.0)) / per as f32;
                    for (k, (label, value, mark)) in tiles.iter().enumerate() {
                        let (row, col) = (k / per, k % per);
                        let b = Rect::from_min_size(
                            pos2(r.left() + 6.0 + col as f32 * (tw + TILE_GAP), r.top() + 2.0 + row as f32 * (TILE_H + TILE_GAP)),
                            vec2(tw, TILE_H),
                        );
                        if whole {
                            drawn.tiles.push(b);
                        }
                        clipper.rect_filled(b, 6.0, theme::over(t.button_fill, t.slab.over(t.page)));
                        clipper.rect_stroke(b, 6.0, Stroke::new(1.0, draw::rule()), StrokeKind::Inside);
                        clipper.text(b.left_top() + vec2(10.0, 8.0), Align2::LEFT_TOP, label, font("body", 12.0), rgb(t.dim));
                        let mut tc = clipper.clone();
                        tc.set_clip_rect(b.shrink(2.0).intersect(body));
                        let vx = b.left() + 10.0;
                        tc.text(pos2(vx, b.bottom() - 9.0), Align2::LEFT_BOTTOM, draw::elide(&p, value, font("body", 18.0), tw - 40.0, true), font("body", 18.0), rgb(t.ink));
                        if let Some(m) = mark {
                            draw::lamp(&clipper, pos2(b.right() - 14.0, b.top() + 15.0), 10.0, *m, time);
                        }
                    }
                }
                Item::Chips(l) => {
                    let here = focus_line == Some(*l);
                    let labels = self.chip_labels(*l);
                    let names: Vec<&str> = labels.iter().map(String::as_str).collect();
                    let places = chip_places(&p, &names, chips_w);
                    for (k, (name, at)) in names.into_iter().zip(places).enumerate() {
                        let b = at.translate(vec2(r.left() + 32.0, r.top()));
                        drawn.chips.push(b);
                        let hit = draw::named(ui.interact(b, egui::Id::new(("lists-chip", self.which as u8, format!("{l:?}"), k)), egui::Sense::click()), name);
                        let main = self.chip_main(*l, k);
                        clipper.rect_filled(b, 6.0, if main { rgb(t.play) } else { theme::over(t.button_fill, t.slab.over(t.page)) });
                        clipper.text(b.center(), Align2::CENTER_CENTER, name, font("body", 14.0), if main { rgb(t.on_play) } else { rgb(t.ink) });
                        if here && focused && self.choice == k {
                            clipper.rect_stroke(b.expand(3.0), 8.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
                            drawn.focus = Some(b);
                        }
                        if hit.clicked() {
                            clicked = Some((*l, Some(k)));
                        }
                    }
                    if whole {
                        drawn.rows.push(r);
                    }
                }
                Item::Bar { line, mark, name, value, button } => {
                    if whole {
                        drawn.rows.push(r);
                    }
                    draw::row_head(&clipper, r, *mark, name, 15.0, time);
                    let name_w = p.layout_no_wrap(name.clone(), font("body", 15.0), rgb(t.dim)).size().x;
                    let cell_x = r.left() + (label_w + 40.0).max(32.0 + name_w + 16.0).min(w * 0.6);
                    let btn = button.as_ref().map(|b| {
                        let bw = p.layout_no_wrap(b.clone(), font("body", 14.0), rgb(t.ink)).size().x + 28.0;
                        Rect::from_min_size(pos2(r.right() - bw - 18.0, r.center().y - 15.0), vec2(bw, 30.0))
                    });
                    let room = btn.map_or(r.right() - 6.0, |b| b.left() - 12.0) - cell_x;
                    clipper.text(
                        pos2(cell_x, r.center().y),
                        Align2::LEFT_CENTER,
                        draw::elide(&p, value, font("body", 15.0), room.max(20.0), true),
                        font("body", 15.0),
                        rgb(t.ink),
                    );
                    clipper.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, draw::rule()));
                    if let (Some(b), Some(label), Some(l)) = (btn, button, line) {
                        drawn.chips.push(b);
                        let here = focus_line == Some(*l);
                        let hit = draw::named(
                            ui.interact(b, egui::Id::new(("lists-bar", self.which as u8, format!("{l:?}"))), egui::Sense::click()),
                            label.clone(),
                        );
                        clipper.rect_filled(b, 6.0, rgb(t.play));
                        clipper.text(b.center(), Align2::CENTER_CENTER, label, font("body", 14.0), rgb(t.on_play));
                        if here && focused {
                            clipper.rect_stroke(b.expand(3.0), 8.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
                            drawn.focus = Some(b);
                        }
                        if hit.clicked() {
                            clicked = Some((*l, Some(0)));
                        }
                    }
                }
                Item::Row { line, mark, name, value, tag } => {
                    if whole {
                        drawn.rows.push(r);
                    }
                    let is_focus = *line == focus_line && line.is_some();
                    draw::row_head(&clipper, r, *mark, name, 15.0, time);
                    let name_w = p.layout_no_wrap(name.clone(), font("body", 15.0), rgb(t.dim)).size().x;
                    let cell_x = r.left() + (label_w + 40.0).max(32.0 + name_w + 16.0).min(w * 0.6);
                    let cell = Rect::from_min_max(pos2(cell_x, r.top() + 3.0), r.max - vec2(6.0, 3.0));
                    if is_focus && let Some(text) = self.editing.clone() {
                        let mut text = text;
                        let resp = ui.put(cell, egui::TextEdit::singleline(&mut text).font(font("body", 15.0)));
                        resp.request_focus();
                        self.editing = Some(text);
                    } else {
                        let mut c = clipper.clone();
                        c.set_clip_rect(cell.intersect(body));
                        let tag_w = tag.as_ref().map_or(0.0, |g| p.layout_no_wrap(g.clone(), font("body", 12.0), rgb(t.dim)).size().x + 14.0);
                        let shown = draw::elide(&p, value, font("body", 15.0), (r.right() - cell_x - 6.0 - tag_w).max(20.0), true);
                        c.text(pos2(cell.left(), r.center().y), Align2::LEFT_CENTER, shown, font("body", 15.0), rgb(t.ink));
                        if let Some(g) = tag {
                            c.text(pos2(cell.right(), r.center().y), Align2::RIGHT_CENTER, g, font("body", 12.0), rgb(t.dim));
                        }
                    }
                    clipper.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, draw::rule()));
                    if is_focus && focused && self.chips(line.unwrap_or(Line::From)).is_empty() {
                        clipper.rect_stroke(r.expand2(vec2(2.0, 0.0)), 6.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Inside);
                        drawn.focus = Some(r);
                    } else if is_focus && focused {
                        clipper.rect_stroke(r.expand2(vec2(2.0, 0.0)), 6.0, Stroke::new(1.0, rgb(t.lime)), StrokeKind::Inside);
                    }
                    if let Some(l) = line
                        && draw::named(ui.interact(r.intersect(body), egui::Id::new(("lists-row", self.which as u8, format!("{l:?}"))), egui::Sense::click()), name.clone()).clicked()
                    {
                        clicked = Some((*l, None));
                    }
                }
            }
        }
        // More below or above: the shared scroll bar (the Data grid's).
        draw::v_scrollbar(ui, body, egui::Id::new(("lists-scroll", self.which as u8)), &mut self.scroll, content);
        drawn.body = body;
        drawn.content = content;
        drawn.scroll = self.scroll;
        let mut acted = false;
        if let Some((l, chip)) = clicked
            && self.editing.is_none()
        {
            self.focus = self.lines().iter().position(|x| *x == l).unwrap_or(0);
            if let Some(k) = chip {
                self.choice = k;
            }
            // A row with chips only moves the focus when its row (not a chip) is clicked.
            if chip.is_some() || self.chips(l).is_empty() {
                acted = self.activate();
            }
        }
        acted
    }
}
