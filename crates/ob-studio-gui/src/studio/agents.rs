//! The Agents page (Ctrl+J, `ob://<mod>/@agents`; docs/modding/studio.md, "Agents"): what an AI agent may do on the
//! open mod, the command that connects one, what a connected agent did this session (each tool call, its result
//! and the history step it made), a Stop button, and the suggestions its edits arrive as, which you accept or
//! reject one by one. It reads and writes what the MCP server and the command line do ([`ob_studio::mcp`],
//! `agents show`, `agents stop`, `agents mode`, `suggestions accept`, `suggestions reject`): the mod's editor folder.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Align2, Rect, Stroke, StrokeKind, pos2, vec2};
use ob_look::lamp::Mark;
use ob_studio::mcp::connect::{self, Connection};
use ob_studio::mcp::session::{self, Control, Entry, Latest};
use ob_studio::mcp::suggest::{self, Suggestion};
use ob_studio::mcp::Mode;

use crate::editor::theme::{self, TITLE, font, rgb, tokens};
use ob_map::tools::map::store;

use super::draw;
use super::home;
use super::words;

/// How often the page reads the mod's editor folder again while it is open, in seconds.
const REREAD: f32 = 1.0;
/// The widest the page's column gets.
const COLUMN_W: f32 = 940.0;

/// The rows the keys and the pad walk, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// What agents may do: read only, suggest edits, edit directly.
    May,
    CopyCommand,
    CopyJson,
    /// Stop agents / let them work again.
    Stop,
    /// A suggestion: Accept or Reject (← →), Enter does it.
    Suggestion(usize),
    /// A call or decision that made a history step (`i`: its place in the list shown): Enter shows what the step
    /// changed, on the Changes page.
    Call(usize),
}

/// How many of the latest connection's calls the page lists.
const SHOWN: usize = 40;

/// What the shell does for the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// The mode was chosen: write it as the limit on running agents.
    Limit(Mode),
    /// Put this text on the clipboard.
    Copy(String),
    /// Stop (true) or let agents work again (false).
    Stop(bool),
    Accept(String),
    Reject(String),
    /// Go to this address (the Changes page at the step: the highlight of what an agent's call changed).
    Go(String),
}

/// What the page shows of a mod, read from its editor folder.
#[derive(Clone, Debug, Default)]
pub struct Data {
    pub folder: String,
    pub latest: Latest,
    pub suggestions: Vec<Suggestion>,
    pub control: Control,
}

/// What was drawn where (for the tests' clip check).
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    pub rows: Vec<Rect>,
    pub focus: Option<Rect>,
}

type Done = Result<Suggestion, String>;

/// The page's state in one window.
pub struct Page {
    maps: PathBuf,
    pub data: Option<Data>,
    pub focus: usize,
    /// The mode the page offers: the command it shows, and the limit it has put on running agents.
    pub mode: Mode,
    /// 0 Accept, 1 Reject: what Enter does on a suggestion row.
    pub choice: usize,
    pub note: Option<(Mark, String)>,
    /// A suggestion being made on a thread of its own (the edit may go through Studio's inbox).
    running: Option<(String, Receiver<Done>)>,
    /// The mod's own history changed (an accepted suggestion): the shell reads the mod again.
    pub changed: bool,
    last_read: f32,
    scroll: f32,
    /// Drawn in a dock's tab: no page title, the column fills the body (set by the shell for the call).
    pub dock: bool,
    pub last: Drawn,
}

impl Page {
    pub fn new(maps: PathBuf) -> Page {
        Page {
            maps,
            data: None,
            focus: 0,
            mode: Mode::ReadOnly,
            choice: 0,
            note: None,
            running: None,
            changed: false,
            last_read: f32::NEG_INFINITY,
            scroll: 0.0,
            dock: false,
            last: Drawn::default(),
        }
    }

    fn dir(&self) -> Option<PathBuf> {
        self.data.as_ref().map(|d| self.maps.join(&d.folder))
    }

    /// Read the mod's editor folder (every visit, and every second while the page is open).
    pub fn load(&mut self, folder: Option<&str>) {
        let Some(folder) = folder else {
            self.data = None;
            return;
        };
        let other = self.data.as_ref().is_none_or(|d| d.folder != folder);
        let edir = store::editor_dir(&self.maps, folder);
        let control = session::read_control(&edir);
        let latest = session::latest(&session::read(&edir));
        let suggestions: Vec<Suggestion> = suggest::list(&edir).into_iter().filter(Suggestion::pending).collect();
        if other {
            self.focus = 0;
            self.choice = 0;
            self.note = None;
            self.scroll = 0.0;
            // The limit the user set before, else read only: the command offered starts as careful as can be.
            self.mode = control.mode().unwrap_or(Mode::ReadOnly);
        }
        self.data = Some(Data { folder: folder.into(), latest, suggestions, control });
        self.clamp();
    }

    fn clamp(&mut self) {
        self.focus = self.focus.min(self.lines().len().saturating_sub(1));
    }

    /// The rows the keys walk.
    pub fn lines(&self) -> Vec<Line> {
        let n = self.data.as_ref().map_or(0, |d| d.suggestions.len());
        let mut v = vec![Line::May, Line::CopyCommand, Line::CopyJson, Line::Stop];
        v.extend((0..n).map(Line::Suggestion));
        if let Some(d) = &self.data {
            v.extend(d.latest.lines.iter().rev().take(SHOWN).enumerate().filter(|(_, e)| made_step(e).is_some()).map(|(i, _)| Line::Call(i)));
        }
        v
    }

    pub fn line(&self) -> Line {
        self.lines()[self.focus.min(self.lines().len() - 1)]
    }

    pub fn step_focus(&mut self, d: i32) -> bool {
        let before = self.focus;
        self.focus = (self.focus as i32 + d).clamp(0, self.lines().len() as i32 - 1) as usize;
        self.choice = 0;
        self.focus != before
    }

    /// The connection for the open mod in the mode the page offers.
    pub fn connection(&self) -> Option<Connection> {
        let dir = self.dir()?;
        let exe = std::env::current_exe().ok();
        Some(Connection { program: connect::program_near(exe.as_deref()), mod_dir: dir, mode: self.mode })
    }

    fn next_mode(&self, d: i32) -> Mode {
        let i = Mode::ALL.iter().position(|m| *m == self.mode).unwrap_or(0) as i32;
        Mode::ALL[(i + d).rem_euclid(Mode::ALL.len() as i32) as usize]
    }

    /// ← → on the focused row: the mode, or Accept and Reject.
    pub fn change(&mut self, d: i32) -> Option<Act> {
        match self.line() {
            Line::May => {
                self.mode = self.next_mode(d);
                Some(Act::Limit(self.mode))
            }
            Line::Suggestion(_) => {
                self.choice = (self.choice as i32 + d).clamp(0, 1) as usize;
                None
            }
            _ => None,
        }
    }

    /// Enter / A on the focused row.
    pub fn activate(&mut self) -> Option<Act> {
        let data = self.data.as_ref()?;
        match self.line() {
            Line::May => {
                self.mode = self.next_mode(1);
                Some(Act::Limit(self.mode))
            }
            Line::CopyCommand => self.connection().map(|c| Act::Copy(c.command())),
            Line::CopyJson => self.connection().map(|c| Act::Copy(c.config())),
            Line::Stop => Some(Act::Stop(!data.control.stopped)),
            Line::Call(i) => {
                let step = made_step(data.latest.lines.iter().rev().take(SHOWN).nth(i)?)?;
                Some(Act::Go(format!("ob://{}/@changes?step={step}", data.folder)))
            }
            Line::Suggestion(i) => {
                let id = data.suggestions.get(i)?.id.clone();
                Some(if self.choice == 0 { Act::Accept(id) } else { Act::Reject(id) })
            }
        }
    }

    /// Esc / B: nothing of the page's.
    pub fn back(&mut self) -> bool {
        false
    }

    /// Do what an [`Act`] asks that does not need the window: the limit, stop, accept and reject. (Copy is the
    /// shell's: the clipboard is the window's.)
    pub fn act(&mut self, a: &Act) {
        let Some(folder) = self.data.as_ref().map(|d| d.folder.clone()) else { return };
        let edir = store::editor_dir(&self.maps, &folder);
        match a {
            Act::Limit(m) => {
                let mut c = session::read_control(&edir);
                c.mode = Some(m.word().into());
                self.note = Some(match session::write_control(&edir, &c) {
                    Ok(()) => (Mark::Ok, limit_line(*m)),
                    Err(e) => (Mark::Error, e),
                });
            }
            Act::Stop(stop) => {
                let mut c = session::read_control(&edir);
                c.stopped = *stop;
                self.note = Some(match session::write_control(&edir, &c) {
                    Ok(()) => (if *stop { Mark::Warn } else { Mark::Ok }, if *stop { words::t(words::AGENTS_ARE_STOPPED) } else { words::t(words::LET_AGENTS_WORK_AGAIN) }.to_string()),
                    Err(e) => (Mark::Error, e),
                });
            }
            Act::Reject(id) => {
                self.note = Some(match suggest::reject(&edir, id) {
                    Ok(s) => (Mark::Info, format!("{}: {}", words::t(words::NOT_MADE), s.label)),
                    Err(e) => (Mark::Error, e),
                });
            }
            Act::Accept(id) => self.accept(id),
            Act::Copy(_) | Act::Go(_) => {}
        }
        self.last_read = f32::NEG_INFINITY;
    }

    fn accept(&mut self, id: &str) {
        let Some(dir) = self.dir() else { return };
        if self.running.is_some() {
            return;
        }
        let id = id.to_string();
        let (tx, rx) = channel();
        let want = id.clone();
        std::thread::spawn(move || {
            let env = ob_studio::cli::Env::system();
            let _ = tx.send(suggest::accept(&env, &dir, &want).map(|(s, _)| s));
        });
        self.note = Some((Mark::Info, words::t(words::MAKING_THE_EDIT).into()));
        self.running = Some((id, rx));
    }

    /// A suggestion is being made (on a thread of its own).
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Take in the answer of a suggestion being made, if it has come.
    pub fn poll(&mut self) {
        let Some((_, rx)) = &self.running else { return };
        let done = match rx.try_recv() {
            Ok(d) => d,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("the edit did not finish".into()),
        };
        self.running = None;
        self.note = Some(match done {
            Ok(s) if s.status == "accepted" => {
                self.changed = true;
                (Mark::Ok, format!("{}: step {}", s.label, s.step.unwrap_or_default()))
            }
            Ok(s) => (Mark::Warn, format!("{}: {}", words::t(words::NOT_MADE), s.why)),
            Err(e) => (Mark::Error, e),
        });
        self.last_read = f32::NEG_INFINITY;
    }

    /// Draw the page into the slab's `inner` rect; the act the user asked for.
    pub fn draw(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool, time: f32) -> Option<Act> {
        self.poll();
        if time - self.last_read >= REREAD || time < self.last_read {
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
        let head = if self.dock { 0.0 } else { 56.0 };
        if !self.dock {
            clip.text(inner.left_top(), Align2::LEFT_TOP, words::t(words::AGENTS), font(TITLE, 34.0), rgb(t.lime));
        }
        let Some(d) = self.data.clone() else {
            let g = p.layout(words::t(words::AGENTS_SHOW_A_MOD_OPEN_ONE).to_string(), font("body", 16.0), rgb(t.dim), inner.width());
            p.galley(inner.left_top() + vec2(0.0, if self.dock { 4.0 } else { 58.0 }), g, rgb(t.dim));
            return None;
        };
        let body = Rect::from_min_max(pos2(inner.left(), inner.top() + head), inner.max);
        let w = body.width().min(COLUMN_W);
        let left = body.left();
        let row_h = if inner.height() < 560.0 { 32.0 } else { 36.0 };
        let label_w = (w * 0.26).clamp(120.0, 220.0);
        let lines = self.lines();
        let focus_line = self.line();
        let conn = self.connection();

        // One pass lays the page out, top to bottom, at scroll 0; a second draws it moved by the scroll.
        enum Item {
            Head(&'static str),
            Row { line: Option<Line>, mark: Mark, name: String, value: String },
            Text { text: String, size: f32, dim: bool, mark: Option<Mark> },
            Panel(String),
            Call { line: Option<Line>, mark: Mark, text: String, step: Option<u64> },
            Chips(usize),
        }
        let mut items: Vec<Item> = Vec::new();
        let mode_name = match self.mode {
            Mode::ReadOnly => words::t(words::MODE_READ_ONLY),
            Mode::Suggest => words::t(words::MODE_SUGGEST),
            Mode::Write => words::t(words::MODE_WRITE),
        };
        let mode_line = match self.mode {
            Mode::ReadOnly => words::t(words::MODE_READ_ONLY_LINE),
            Mode::Suggest => words::t(words::MODE_SUGGEST_LINE),
            Mode::Write => words::t(words::MODE_WRITE_LINE),
        };
        items.push(Item::Row {
            line: Some(Line::May),
            mark: if self.mode == Mode::Write { Mark::Warn } else { Mark::Ok },
            name: words::t(words::AGENTS_MAY).into(),
            value: format!("‹ {mode_name} ›"),
        });
        items.push(Item::Text { text: mode_line.into(), size: 13.0, dim: true, mark: None });
        items.push(Item::Text { text: words::t(words::AGENT_RIGHTS_NOTE).into(), size: 13.0, dim: true, mark: None });
        items.push(Item::Head(words::t(words::CONNECT_AN_AGENT)));
        items.push(Item::Text { text: words::t(words::CONNECT_LINE).into(), size: 13.0, dim: true, mark: None });
        if let Some(c) = &conn {
            items.push(Item::Panel(c.command()));
        }
        items.push(Item::Row { line: Some(Line::CopyCommand), mark: Mark::Info, name: words::t(words::COPY_COMMAND).into(), value: String::new() });
        items.push(Item::Row { line: Some(Line::CopyJson), mark: Mark::Info, name: words::t(words::COPY_AS_JSON).into(), value: String::new() });
        items.push(Item::Row {
            line: Some(Line::Stop),
            mark: if d.control.stopped { Mark::Warn } else { Mark::Info },
            name: if d.control.stopped { words::t(words::LET_AGENTS_WORK_AGAIN) } else { words::t(words::STOP_AGENTS) }.into(),
            value: if d.control.stopped { words::t(words::AGENTS_ARE_STOPPED) } else { words::t(words::STOP_AGENTS_LINE) }.into(),
        });
        if let Some((mark, note)) = &self.note {
            items.push(Item::Text { text: note.clone(), size: 14.0, dim: false, mark: Some(*mark) });
        }
        items.push(Item::Head(words::t(words::SUGGESTIONS)));
        if d.suggestions.is_empty() {
            items.push(Item::Text { text: words::t(words::NO_SUGGESTIONS_WAITING).into(), size: 14.0, dim: true, mark: None });
        }
        for (i, s) in d.suggestions.iter().enumerate() {
            let failed = s.status == "failed";
            items.push(Item::Row {
                line: Some(Line::Suggestion(i)),
                mark: if failed { Mark::Warn } else { Mark::Info },
                name: s.label.clone(),
                value: format!("{} · {}", s.agent, home::plural(s.items.len(), "change", "changes")),
            });
            items.push(Item::Chips(i));
            for it in s.items.iter().take(3) {
                let what = format!("{} {}", it["change"].as_str().unwrap_or_default(), it["item"].as_str().unwrap_or_default());
                items.push(Item::Text { text: what, size: 13.0, dim: true, mark: None });
            }
            if failed {
                items.push(Item::Text { text: s.why.clone(), size: 13.0, dim: false, mark: Some(Mark::Warn) });
            }
        }
        items.push(Item::Head(words::t(words::THIS_SESSION)));
        match &d.latest.session {
            None => items.push(Item::Text { text: words::t(words::NO_AGENT_YET).into(), size: 14.0, dim: true, mark: None }),
            Some(s) => {
                let mut line = format!("{} · {}", s.agent, s.mode);
                if d.latest.earlier > 0 {
                    line.push_str(&format!(" · {}", home::plural(d.latest.earlier, "earlier session", "earlier sessions")));
                }
                items.push(Item::Text { text: line, size: 14.0, dim: false, mark: Some(Mark::Info) });
            }
        }
        for (i, e) in d.latest.lines.iter().rev().take(SHOWN).enumerate() {
            items.push(Item::Call { line: made_step(e).map(|_| Line::Call(i)), mark: if e.ok { Mark::Ok } else { Mark::Error }, text: call_line(e), step: e.step });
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
                Item::Panel(text) => p.layout(text.clone(), font("body", 13.0), rgb(t.ink), wrap_w - 24.0).size().y + 20.0,
                Item::Call { .. } => 26.0,
                Item::Chips(_) => 34.0,
            };
            placed.push((y, h));
            y += h + if matches!(it, Item::Panel(_)) { 8.0 } else { 0.0 };
        }
        let content = y;
        // Keep the focused row in view; the wheel scrolls.
        let focus_at = items.iter().position(|it| matches!(it, Item::Row { line: Some(l), .. } | Item::Call { line: Some(l), .. } if *l == focus_line));
        if ui.rect_contains_pointer(body) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        if let Some(i) = focus_at {
            let (a, h) = placed[i];
            let extra = if matches!(focus_line, Line::Suggestion(_)) { 34.0 } else { 0.0 };
            if a + h + extra - self.scroll > body.height() {
                self.scroll = a + h + extra - body.height();
            }
            if a - self.scroll < 0.0 {
                self.scroll = a;
            }
        }
        self.scroll = self.scroll.clamp(0.0, (content - body.height()).max(0.0));
        let _ = lines;

        // Draw.
        let mut act = None;
        let mut clicked: Option<Line> = None;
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
                    clipper.text(pos2(r.left(), r.bottom() - 8.0), Align2::LEFT_BOTTOM, *name, font("body", 12.0), rgb(t.dim));
                }
                Item::Text { text, size, dim, mark } => {
                    let x = if let Some(m) = mark {
                        draw::lamp(&clipper, pos2(r.left() + 14.0, r.top() + 12.0), 11.0, *m, time);
                        r.left() + 32.0
                    } else {
                        r.left() + 32.0
                    };
                    let col = if *dim { rgb(t.dim) } else { rgb(t.ink) };
                    let g = p.layout(text.clone(), font("body", *size), col, wrap_w - if mark.is_some() { 22.0 } else { 0.0 });
                    clipper.galley(pos2(x, r.top() + 2.0), g, col);
                }
                Item::Panel(text) => {
                    let card = Rect::from_min_size(pos2(r.left() + 32.0, r.top()), vec2(w - 32.0, r.height()));
                    clipper.rect_filled(card, 6.0, theme::over(t.panel, t.slab.over(t.page)));
                    let g = p.layout(text.clone(), font("body", 13.0), rgb(t.ink), card.width() - 24.0);
                    clipper.galley(card.left_top() + vec2(12.0, 10.0), g, rgb(t.ink));
                }
                Item::Call { line, mark, text, step } => {
                    draw::lamp(&clipper, pos2(r.left() + 14.0, r.center().y), 9.0, *mark, time);
                    let mut c = clipper.clone();
                    c.set_clip_rect(Rect::from_min_max(pos2(r.left() + 32.0, r.top()), pos2(r.right() - 150.0, r.bottom())).intersect(body));
                    let shown = draw::elide(&p, text, font("body", 13.0), w - 200.0, false);
                    c.text(pos2(r.left() + 32.0, r.center().y), Align2::LEFT_CENTER, shown, font("body", 13.0), rgb(t.ink));
                    if let Some(n) = step {
                        let label = if line.is_some() {
                            format!("{} · {} {n}", words::t(words::SHOW), words::t(words::STEP))
                        } else {
                            format!("{} {n}", words::t(words::STEP))
                        };
                        clipper.text(pos2(r.right() - 6.0, r.center().y), Align2::RIGHT_CENTER, label, font("body", 13.0), rgb(t.dim));
                    }
                    if whole {
                        drawn.rows.push(r);
                    }
                    if let Some(l) = line {
                        if *l == focus_line && focused {
                            clipper.rect_stroke(r.expand2(vec2(2.0, 0.0)), 6.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Inside);
                            drawn.focus = Some(r);
                        }
                        if ui.interact(r.intersect(body), egui::Id::new(("agents-call", call_id(*l))), egui::Sense::click()).clicked() {
                            clicked = Some(*l);
                        }
                    }
                }
                Item::Chips(i) => {
                    // Accept and Reject for suggestion `i`: the chosen one is ringed while the row has the keys.
                    let here = matches!(focus_line, Line::Suggestion(j) if j == *i);
                    let mut x = r.left() + 32.0;
                    for (k, name) in [words::t(words::ACCEPT), words::t(words::REJECT)].into_iter().enumerate() {
                        let b = Rect::from_min_size(pos2(x, r.top() + 2.0), vec2(104.0, 30.0));
                        x += 112.0;
                        let hit = ui.interact(b, egui::Id::new(("agents-chip", *i, k)), egui::Sense::click());
                        clipper.rect_filled(b, 6.0, if k == 0 { rgb(t.play) } else { theme::over(t.button_fill, t.slab.over(t.page)) });
                        clipper.text(b.center(), Align2::CENTER_CENTER, name, font("body", 14.0), if k == 0 { rgb(t.on_play) } else { rgb(t.ink) });
                        if here && focused && self.choice == k {
                            clipper.rect_stroke(b.expand(3.0), 8.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
                            drawn.focus = Some(b);
                        }
                        if hit.clicked() {
                            if let Some(s) = d.suggestions.get(*i) {
                                self.focus = lines.iter().position(|l| *l == Line::Suggestion(*i)).unwrap_or(0);
                                self.choice = k;
                                act = Some(if k == 0 { Act::Accept(s.id.clone()) } else { Act::Reject(s.id.clone()) });
                            }
                        }
                    }
                    if whole {
                        drawn.rows.push(r);
                    }
                }
                Item::Row { line, mark, name, value } => {
                    if whole {
                        drawn.rows.push(r);
                    }
                    let is_focus = *line == Some(focus_line);
                    draw::row_head(&clipper, r, *mark, name, 15.0, time);
                    let cell_x = r.left() + (label_w + 40.0).max(32.0 + p.layout_no_wrap(name.clone(), font("body", 15.0), rgb(t.dim)).size().x + 16.0).min(w * 0.6);
                    let shown = draw::elide(&p, value, font("body", 15.0), (r.right() - cell_x - 6.0).max(20.0), true);
                    clipper.text(pos2(cell_x, r.center().y), Align2::LEFT_CENTER, shown, font("body", 15.0), rgb(t.ink));
                    clipper.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, draw::rule()));
                    if is_focus && focused && !matches!(focus_line, Line::Suggestion(_)) {
                        clipper.rect_stroke(r.expand2(vec2(2.0, 0.0)), 6.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Inside);
                        drawn.focus = Some(r);
                    }
                    if let Some(l) = line
                        && ui.interact(r.intersect(body), egui::Id::new(("agents-row", name.clone())), egui::Sense::click()).clicked()
                        && !matches!(l, Line::Suggestion(_))
                    {
                        clicked = Some(*l);
                    }
                }
            }
        }
        if let Some(l) = clicked {
            self.focus = self.lines().iter().position(|x| *x == l).unwrap_or(0);
            act = act.or_else(|| self.activate());
        }
        act
    }
}

/// The history step a journal line made: an edit's, or an accepted suggestion's (a read also carries the step the
/// history was at, but changed nothing).
fn made_step(e: &Entry) -> Option<u64> {
    use ob_studio::registry::CommandKind;
    let edit = e.kind == "decision"
        || ob_studio::mcp::tools::command_of_tool(&e.tool).is_some_and(|c| c.kind == CommandKind::Edit);
    if edit { e.step } else { None }
}

fn call_id(l: Line) -> usize {
    if let Line::Call(i) = l { i } else { usize::MAX }
}

/// What the Agents may row said, as the note under it.
fn limit_line(m: Mode) -> String {
    match m {
        Mode::ReadOnly => words::t(words::MODE_READ_ONLY_LINE),
        Mode::Suggest => words::t(words::MODE_SUGGEST_LINE),
        Mode::Write => words::t(words::MODE_WRITE_LINE),
    }
    .to_string()
}

/// One journal line as the session list shows it: the tool, then what came of it.
fn call_line(e: &Entry) -> String {
    match e.kind.as_str() {
        "decision" => format!("{} {}", capital(&e.outcome), e.label),
        _ => {
            let tool = e.tool.replace('_', " ");
            if e.result.is_empty() { tool } else { format!("{tool} · {}", e.result) }
        }
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

/// The mod's folder as the page keeps it (tests).
pub fn editor_of(maps: &Path, folder: &str) -> PathBuf {
    store::editor_dir(maps, folder)
}
