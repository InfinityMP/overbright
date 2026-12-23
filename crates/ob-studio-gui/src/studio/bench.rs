//! The Bench workspace (docs/modding/studio.md, "Bench"; `ob://<mod>/@bench`, Ctrl+8): one car on a turntable, its launch
//! test, the dyno, and two cars side by side with what changed in play.
//!
//! The numbers are the game's own ([`ob_studio::bench`]): the garage's standing start, the car's record with the mod's
//! overlay on it, held to the range the game's own cars use unless the mod opted in. The pictures are the game's own car models
//! drawn by the stage ([`super::bench_stage`]); the record's body box and wheels are an overlay (Show dimensions).
//!
//! The focus runs over the rows on the left, as the HUD page's does: the view and the car (← → change them), then the
//! rows of the view. Enter / A opens or runs the row; on the Dyno's *Edit the values* it goes inside, where ↑ ↓ change
//! the focused value, ← → choose one and Enter types one (the Data page's Dyno keys); Esc / B goes back.

use std::path::PathBuf;
use std::sync::Arc;

mod find;
mod job;
mod runs;

use egui::{Align2, Color32, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use glam::{Mat4, Vec3};
use ob_asset_format::records::{self as rec, File};
use ob_core::draw::camera::Camera;
use ob_studio::bench::{self, Car, Launch, Playback, Row, Tone, Version};

use super::bench_stage::{Picture, Want};
use super::data::Ask;
use super::{dyno, words};
use crate::editor::theme::{LABEL, SEMI, TITLE, font, rgb, tokens};

const ROW_H: f32 = 26.0;
/// Seconds of the launch shown per second of the window's time (the figures never depend on it).
const PLAY_SPEED: f64 = 3.0;
/// Radians a second the turntable turns.
const TURN_RATE: f32 = 0.6;
/// Radians one key press turns it.
pub const TURN_STEP: f32 = std::f32::consts::PI / 12.0;

/// What the page shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Turntable,
    Launch,
    Dyno,
    Compare,
    /// Two recorded runs side by side.
    Runs,
    /// Find the broken mod of the stack.
    Find,
}

pub const VIEWS: [View; 6] = [View::Turntable, View::Launch, View::Dyno, View::Compare, View::Runs, View::Find];

impl View {
    /// The view shows a car (it needs the game's car records).
    pub fn of_cars(self) -> bool {
        !matches!(self, View::Runs | View::Find)
    }
}

impl View {
    pub fn name(self) -> &'static str {
        words::t(words::BENCH_VIEWS[VIEWS.iter().position(|v| *v == self).unwrap_or(0)])
    }

    /// The word the shot flag and the address use.
    pub fn word(self) -> &'static str {
        match self {
            View::Turntable => "turntable",
            View::Launch => "launch",
            View::Dyno => "dyno",
            View::Compare => "compare",
            View::Runs => "runs",
            View::Find => "find",
        }
    }

    pub fn from_word(w: &str) -> Option<View> {
        VIEWS.into_iter().find(|v| v.word() == w)
    }
}

/// What a row on the left does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Head {
    View,
    Car,
    Turn,
    Zoom,
    Dims,
    Run,
    Edit,
    With,
    RunA,
    RunB,
    Prove,
    Problem,
    FindRun,
    Find,
}

pub const MIN_ZOOM: f32 = 0.4;
pub const MAX_ZOOM: f32 = 4.0;
/// The camera's field of view (vertical, radians): narrow, as the garage's.
const FOV: f32 = 0.5;

/// What the window gives the page for a frame.
pub struct Source<'a> {
    /// The game's car records (None: the game folder is not known).
    pub originals: Option<Arc<Vec<Vec<u8>>>>,
    /// The mod's car overlay file as its history holds it now (None: no mod open or none yet).
    pub text: Option<&'a str>,
    /// The mod's `cars/added.toml` likewise: its added cars are cars of the Bench too.
    pub added: Option<&'a str>,
    pub has_mod: bool,
    /// Where the runs, the mods and the game are (the Runs and Find views).
    pub env: Env,
}

/// What the Runs and Find views read from the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Env {
    /// The open mod's runs folder (None: no mod open).
    pub runs_dir: Option<PathBuf>,
    /// The player's mods folder.
    pub mods_dir: PathBuf,
    /// The game's program and its files.
    pub exe: PathBuf,
    pub game_root: Option<PathBuf>,
}

/// What a view asks the window to start (it makes the mod's run copy the game plays on, then calls [`Page::begin`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Prove,
    Find,
}

impl Default for Source<'_> {
    fn default() -> Self {
        Source { originals: None, text: None, added: None, has_mod: false, env: Env::default() }
    }
}
/// What was drawn where (tests and the shot check).
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    pub rows: Vec<Rect>,
    pub main: Option<Rect>,
    pub chart: Option<Rect>,
    /// The turntable's or the compare panes' pictures.
    pub hulls: Vec<Rect>,
    pub table: Vec<Rect>,
    pub strip: Option<Rect>,
}

/// The cars of the view: the focused car as the game and the mod have it, and what it is compared with.
struct Pair {
    original: Car,
    modded: Car,
    other: Option<Car>,
    launch: Option<(Launch, Launch)>,
}

pub struct Page {
    pub view: View,
    pub focus: usize,
    /// The Dyno's own rows have the keys.
    pub inside: bool,
    /// The car shown (a record name) and the one it is compared with (None: its original).
    pub car: Option<String>,
    pub other: Option<String>,
    pub spin: bool,
    pub angle: f32,
    /// The camera's raise over the ground (radians) and the zoom factor: dragged and scrolled on the picture, or by the rows.
    pub pitch: f32,
    pub zoom: f32,
    /// The car's body box and wheels are drawn over it.
    pub dims: bool,
    /// The pictures this frame wants, and the ones the stage drew last.
    pub wants: Vec<Want>,
    pub pictures: [Option<Picture>; 2],
    /// Which pictures the last frame showed (a shot waits until the wanted ones are).
    pub shown: [bool; 2],
    /// The launch being played; None shows the whole of it.
    play: Option<Playback>,
    play_start: Option<f64>,
    /// The window's time at the last frame.
    clock: f64,
    pub dyno: dyno::State,
    pub editing: Option<String>,
    pub note: Option<String>,
    fed: Option<(usize, String)>,
    originals: Option<Arc<Vec<Vec<u8>>>>,
    mine: File,
    /// The mod's added cars.
    added: ob_studio::cars::Added,
    pair: Option<Pair>,
    built_for: Option<(String, Option<String>, usize, String, View)>,
    has_mod: bool,
    scroll: f32,
    pub last: Drawn,
    pub env: Env,
    pub runs: runs::State,
    pub find: find::State,
    /// What the page asks the window to start.
    pub start: Option<Start>,
}

impl Default for Page {
    fn default() -> Self {
        Page::new()
    }
}

/// `v` turned `d` places through `n`, round the ends.
fn step_in(v: usize, d: i32, n: usize) -> usize {
    if n == 0 { 0 } else { (v as i32 + d).rem_euclid(n as i32) as usize }
}

impl Page {
    pub fn new() -> Page {
        Page {
            view: View::Turntable,
            focus: 0,
            inside: false,
            car: None,
            other: None,
            spin: !super::access::reduced_motion(),
            angle: 0.6,
            pitch: 0.28,
            zoom: 1.0,
            dims: false,
            wants: Vec::new(),
            pictures: [None, None],
            shown: [false, false],
            play: None,
            play_start: None,
            clock: 0.0,
            dyno: dyno::State::default(),
            editing: None,
            note: None,
            fed: None,
            originals: None,
            mine: File::new(rec::CAR),
            added: Default::default(),
            pair: None,
            built_for: None,
            has_mod: false,
            scroll: 0.0,
            last: Drawn::default(),
            env: Env::default(),
            runs: runs::State::default(),
            find: find::State::default(),
            start: None,
        }
    }

    fn names(&self) -> Vec<String> {
        self.originals.as_ref().map(|o| bench::names(o)).unwrap_or_default()
    }

    /// The rows on the left, by what each does.
    fn heads(&self) -> Vec<Head> {
        match self.view {
            View::Turntable => vec![Head::View, Head::Car, Head::Turn, Head::Zoom, Head::Dims],
            View::Launch => vec![Head::View, Head::Car, Head::Run],
            View::Dyno => vec![Head::View, Head::Car, Head::Edit],
            View::Compare => vec![Head::View, Head::Car, Head::With, Head::Dims],
            View::Runs => vec![Head::View, Head::RunA, Head::RunB, Head::Prove],
            View::Find if self.find.needs_run() => vec![Head::View, Head::Problem, Head::FindRun, Head::Find],
            View::Find => vec![Head::View, Head::Problem, Head::Find],
        }
    }

    /// The rows the focus runs over.
    pub fn lines(&self) -> usize {
        self.heads().len()
            + match self.view {
                View::Compare => self.compare_rows().len(),
                View::Runs => self.runs.table_len(),
                _ => 0,
            }
    }

    fn compare_rows(&self) -> Vec<Row> {
        self.pair.as_ref().map(|p| self.rows_of(p)).unwrap_or_default()
    }

    fn rows_of(&self, p: &Pair) -> Vec<Row> {
        let (a, b) = self.sides(p);
        bench::rows(&bench::figures(a), &bench::figures(b))
    }

    /// A and B of the compare view: the original and the mod's car, or the mod's car and another.
    fn sides<'a>(&self, p: &'a Pair) -> (&'a Car, &'a Car) {
        match &p.other {
            Some(o) => (&p.modded, o),
            None => (&p.original, &p.modded),
        }
    }

    /// How many pictures the view shows (the turntable's one, compare's two, none elsewhere).
    pub fn wanted_slots(&self) -> usize {
        match self.view {
            View::Turntable => 1,
            View::Compare => 2,
            _ => 0,
        }
    }

    pub fn typing(&self) -> bool {
        self.editing.is_some()
    }

    pub fn step_focus(&mut self, d: i32) -> bool {
        let j = self.focus as i32 + d;
        if j < 0 || j >= self.lines() as i32 {
            return false;
        }
        self.focus = j as usize;
        true
    }

    pub fn focus_row(&mut self, i: usize) {
        self.focus = i.min(self.lines().saturating_sub(1));
    }

    /// ↑ ↓: a row up or down, or inside the Dyno one step of the focused value.
    pub fn vertical(&mut self, d: i32, big: bool) -> Option<Ask> {
        if self.inside {
            self.dyno.coarse = big;
            return match self.dyno.nudge(-d) {
                Ok(a) => Some(a),
                Err(e) => {
                    self.note = Some(e);
                    None
                }
            };
        }
        self.step_focus(d);
        None
    }

    /// ← →: the row's choice, or inside the Dyno the value before or after.
    pub fn horizontal(&mut self, d: i32, big: bool) -> Option<Ask> {
        let _ = big;
        if self.inside {
            self.dyno.move_focus(d);
            self.car = self.dyno.car.clone();
            return None;
        }
        if self.focus < 2 {
            self.note = None;
        }
        let Some(&head) = self.heads().get(self.focus) else { return None };
        match head {
            Head::View => {
                self.view = VIEWS[step_in(VIEWS.iter().position(|v| *v == self.view).unwrap_or(0), d, VIEWS.len())]
            }
            Head::Car => self.step_car(d),
            Head::Turn => {
                self.angle += d as f32 * TURN_STEP;
                self.spin = false;
            }
            Head::Zoom => self.zoom = (self.zoom * if d > 0 { 1.25 } else { 0.8 }).clamp(MIN_ZOOM, MAX_ZOOM),
            Head::Dims => self.dims = !self.dims,
            Head::With => self.step_other(d),
            Head::RunA => self.runs.step(true, d),
            Head::RunB => self.runs.step(false, d),
            Head::Problem => self.find.step_problem(d),
            Head::FindRun => self.find.step_run(d, &self.runs.list),
            Head::Run | Head::Edit | Head::Prove | Head::Find => {}
        }
        self.focus = self.focus.min(self.lines().saturating_sub(1));
        None
    }

    pub fn step_car(&mut self, d: i32) {
        let names = self.names();
        if names.is_empty() {
            return;
        }
        let at = self.car.as_ref().and_then(|c| names.iter().position(|n| n == c)).unwrap_or(0);
        self.car = Some(names[step_in(at, d, names.len())].clone());
        self.play = None;
    }

    /// The car compared with: its own original, then the game's cars in order.
    fn step_other(&mut self, d: i32) {
        let names = self.names();
        let at = self.other.as_ref().and_then(|c| names.iter().position(|n| n == c)).map_or(0, |i| i + 1);
        let to = step_in(at, d, names.len() + 1);
        self.other = if to == 0 { None } else { Some(names[to - 1].clone()) };
    }

    /// Enter / A on the focused row.
    pub fn activate(&mut self) -> Option<Ask> {
        if self.inside {
            if let Some(text) = self.editing.take() {
                return match self.dyno.typed(&text) {
                    Ok(a) => Some(a),
                    Err(e) => {
                        self.note = Some(e);
                        self.editing = Some(text);
                        None
                    }
                };
            }
            self.editing = self.dyno.text_of_focused();
            return None;
        }
        let Some(&head) = self.heads().get(self.focus) else { return None };
        match head {
            Head::View | Head::Car | Head::With | Head::Dims | Head::RunA | Head::RunB | Head::Problem | Head::FindRun => {
                self.horizontal(1, false);
            }
            Head::Prove => {
                if self.runs.job.is_some() {
                    self.runs.cancel();
                } else {
                    self.start = Some(Start::Prove);
                }
            }
            Head::Find => {
                if self.find.job.is_some() {
                    self.find.cancel();
                } else {
                    self.start = Some(Start::Find);
                }
            }
            Head::Turn => self.spin = !self.spin,
            Head::Zoom => self.zoom = 1.0,
            Head::Run => self.run(),
            Head::Edit => {
                if self.dyno.sheet.is_some() {
                    self.inside = true;
                    self.note = Some(words::t(words::DYNO_KEYS).into());
                }
            }
        }
        None
    }

    /// Esc / B: stop typing, then leave the Dyno's values. False when nothing was open.
    pub fn back(&mut self) -> bool {
        if self.editing.take().is_some() {
            return true;
        }
        if self.runs.job.is_some() || self.find.job.is_some() {
            self.runs.cancel();
            self.find.cancel();
            return true;
        }
        std::mem::replace(&mut self.inside, false)
    }

    /// Starts the launch test over (the key and the row).
    pub fn run(&mut self) {
        self.view = View::Launch;
        self.play = Some(Playback::default());
        // From the last frame drawn: the key came in between it and the next.
        self.play_start = Some(self.clock);
    }

    /// The launch test is on its way (a window keeps drawing).
    pub fn running(&self) -> bool {
        self.play.is_some()
            && self
                .pair
                .as_ref()
                .and_then(|p| p.launch.as_ref())
                .is_some_and(|l| !self.play.as_ref().is_some_and(|p| p.finished(&l.0) && p.finished(&l.1)))
    }

    /// Steps of the launch shown while it plays (None: all of it).
    pub fn steps_shown(&self) -> Option<usize> {
        self.play.as_ref().map(|p| p.steps())
    }

    /// Plays the launch to its end at once (the shot).
    pub fn finish(&mut self) {
        self.play = None;
        self.play_start = None;
    }

    /// The key of the view's own test: the rate check of two runs, or the search for the broken mod (a key while one runs
    /// stops it).
    pub fn go_key(&mut self, what: Start) {
        self.view = if what == Start::Prove { View::Runs } else { View::Find };
        self.focus = self.focus.min(self.lines().saturating_sub(1));
        let running = if what == Start::Prove { self.runs.job.is_some() } else { self.find.job.is_some() };
        if running {
            self.runs.cancel();
            self.find.cancel();
        } else {
            self.start = Some(what);
        }
    }

    /// What the page asked the window to start (taken once).
    pub fn take_start(&mut self) -> Option<Start> {
        self.start.take()
    }

    pub fn turn_key(&mut self) {
        self.spin = !self.spin;
    }

    /// The game's records and the mod's overlay again, when they changed; the cars rebuilt when anything they come from did.
    fn refresh(&mut self, src: &Source) {
        let ptr = src.originals.as_ref().map_or(0, |a| Arc::as_ptr(a) as usize);
        let text = format!("{}\0{}", src.text.unwrap_or_default(), src.added.unwrap_or_default());
        self.has_mod = src.has_mod;
        if self.fed.as_ref() != Some(&(ptr, text.clone())) {
            self.fed = Some((ptr, text.clone()));
            self.originals = match src.added {
                Some(_) => src.originals.as_ref().map(|o| Arc::new(ob_studio::records::with_added_cars(rec::CAR, o, src.added))),
                None => src.originals.clone(),
            };
            self.added = ob_studio::cars::read(src.added).unwrap_or_default();
            self.mine = ob_studio::records::read(rec::CAR, src.text.unwrap_or_default()).unwrap_or_else(|_| File::new(rec::CAR));
            self.dyno.feed(self.originals.clone(), self.mine.clone());
            self.built_for = None;
        }
        let names = self.names();
        if self.car.as_ref().is_none_or(|c| !names.contains(c)) {
            self.car = names.first().cloned();
        }
        if self.other.as_ref().is_some_and(|c| !names.contains(c)) {
            self.other = None;
        }
        if self.dyno.car != self.car && self.dyno.sheet.is_some() && self.view == View::Dyno {
            if let Some(c) = self.car.clone() {
                self.dyno.open(&c);
            }
        }
        let key = (
            self.car.clone().unwrap_or_default(),
            self.other.clone(),
            ptr,
            text,
            if self.view == View::Launch { View::Launch } else { View::Turntable },
        );
        if self.built_for.as_ref() == Some(&key) {
            return;
        }
        self.built_for = Some(key);
        self.pair = (|| {
            let o = self.originals.as_ref()?;
            let name = self.car.as_deref()?;
            let original = bench::car_of(o, &self.mine, &self.added, name, Version::Original)?;
            let modded = bench::car_of(o, &self.mine, &self.added, name, Version::Mod)?;
            let other = self.other.as_deref().and_then(|n| bench::car_of(o, &self.mine, &self.added, n, Version::Mod));
            let launch = (self.view == View::Launch).then(|| (bench::launch(&original), bench::launch(&modded)));
            Some(Pair { original, modded, other, launch })
        })();
    }

    pub fn crumb(&self) -> Option<String> {
        if !self.view.of_cars() {
            return Some(self.view.name().to_string());
        }
        let car = self.car.as_deref()?;
        Some(format!("{} {car}", self.view.name()))
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool, src: Source) -> Option<Ask> {
        let t = tokens();
        let p = ui.painter().clone();
        let mut clip = p.clone();
        clip.set_clip_rect(inner);
        let mut drawn = Drawn::default();
        self.wants.clear();
        self.shown = [false, false];
        let tg = clip.layout_no_wrap(words::t(words::BENCH).into(), font(TITLE, 24.0), rgb(t.lime));
        let tw = tg.size().x;
        clip.galley(pos2(inner.left(), inner.top() + 14.0 - tg.size().y / 2.0), tg, rgb(t.lime));
        let line = |s: &str| {
            clip.text(pos2(inner.left(), inner.top() + 60.0), Align2::LEFT_TOP, s, font("body", 15.0), rgb(t.dim));
        };
        self.has_mod = src.has_mod;
        self.env = src.env.clone();
        if self.view.of_cars() {
            if src.originals.is_none() {
                line(words::t(words::BENCH_NEEDS_GAME));
                self.last = drawn;
                return None;
            }
            self.refresh(&src);
            if self.car.is_none() {
                line(words::t(words::BENCH_NO_CARS));
                self.last = drawn;
                return None;
            }
        } else {
            self.runs.refresh(&self.env, ui.input(|i| i.time));
            self.find.refresh(&self.env, ui.input(|i| i.time));
        }
        let sub = bench_sub(self);
        clip.text(
            pos2(inner.left() + tw + 16.0, inner.top() + 14.0),
            Align2::LEFT_CENTER,
            sub,
            font("body", 14.0),
            rgb(t.dim),
        );
        let body = Rect::from_min_max(pos2(inner.left(), inner.top() + 40.0), inner.max);
        let left_w = 250.0_f32.min(body.width() * 0.34);
        let left = Rect::from_min_size(body.min, vec2(left_w, body.height()));
        let main = Rect::from_min_max(pos2(left.right() + 16.0, body.top()), body.max);
        drawn.main = Some(main);
        let mut ask = None;
        self.rows(ui, left, focused, &mut drawn);
        // The turntable turns with the window's time and the launch plays on it; neither changes a figure.
        let dt = f64::from(ui.input(|i| i.unstable_dt));
        if self.spin && !self.inside {
            // A long stall must not throw the car round: the turn is clamped, the launch's time is not.
            self.angle = (self.angle + TURN_RATE * dt.min(0.25) as f32).rem_euclid(std::f32::consts::TAU);
            ui.ctx().request_repaint();
        }
        // The launch is shown for the time since it was started on the window's own clock, not for a sum of frames.
        let now = ui.input(|i| i.time);
        self.clock = now;
        if let Some(pb) = &mut self.play {
            let start = *self.play_start.get_or_insert(now);
            pb.set((now - start) * PLAY_SPEED);
        }
        if self.running() || self.runs.job.is_some() || self.find.job.is_some() {
            ui.ctx().request_repaint();
        }
        self.runs.poll();
        self.find.poll();
        match self.view {
            View::Turntable => self.turntable(ui, main, &mut drawn),
            View::Launch => self.launch_view(ui, main, &mut drawn),
            View::Dyno => ask = self.dyno_view(ui, main, focused),
            View::Compare => self.compare_view(ui, main, &mut drawn),
            View::Runs => self.runs_view(ui, main, &mut drawn),
            View::Find => self.find_view(ui, main, &mut drawn),
        }
        self.last = drawn;
        ask
    }

    fn row_bar(&self, p: &egui::Painter, r: Rect, on: bool, focused: bool) {
        let t = tokens();
        if on {
            p.rect_filled(r, 4.0, rgb(t.sel));
            if focused {
                p.rect_stroke(r.expand(1.0), 5.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
            }
        }
    }

    fn head_rows(&self) -> Vec<(String, bool)> {
        let car = self.car.clone().unwrap_or_default();
        let on = |b: bool| words::t(if b { words::BENCH_ON } else { words::BENCH_OFF });
        self.heads()
            .into_iter()
            .map(|h| match h {
                Head::View => (format!("{}: {}", words::t(words::BENCH_VIEW), self.view.name()), true),
                Head::Car => (format!("{}: {car}", words::t(words::BENCH_CAR)), true),
                Head::Turn => (
                    format!(
                        "{}: {}",
                        words::t(words::BENCH_TURN),
                        words::t(if self.spin { words::BENCH_TURNING } else { words::BENCH_HELD_STILL })
                    ),
                    true,
                ),
                Head::Zoom => (format!("{}: {:.0}%", words::t(words::BENCH_ZOOM), self.zoom * 100.0), true),
                Head::Dims => (format!("{}: {}", words::t(words::BENCH_DIMENSIONS), on(self.dims)), true),
                Head::Run => (
                    words::t(if self.play.is_some() { words::BENCH_RUN_AGAIN } else { words::BENCH_RUN }).to_string(),
                    false,
                ),
                Head::Edit => (words::t(words::BENCH_EDIT_VALUES).to_string(), false),
                Head::RunA => (format!("{}: {}", words::t(words::BENCH_RUN_A), self.runs.name(true)), true),
                Head::RunB => (format!("{}: {}", words::t(words::BENCH_RUN_B), self.runs.name(false)), true),
                Head::Prove => (
                    words::t(if self.runs.job.is_some() { words::BENCH_PROVE_STOP } else { words::BENCH_PROVE }).into(),
                    false,
                ),
                Head::Problem => (format!("{}: {}", words::t(words::BENCH_PROBLEM), self.find.problem_name()), true),
                Head::FindRun => (format!("{}: {}", words::t(words::BENCH_FIND_RUN), self.find.run_name()), true),
                Head::Find => (
                    words::t(if self.find.job.is_some() { words::BENCH_FIND_STOP } else { words::BENCH_FIND }).into(),
                    false,
                ),
                Head::With => (
                    format!(
                        "{}: {}",
                        words::t(words::BENCH_COMPARE_WITH),
                        self.other.clone().unwrap_or_else(|| words::t(words::BENCH_ITS_ORIGINAL).to_string())
                    ),
                    true,
                ),
            })
            .collect()
    }

    fn rows(&mut self, ui: &mut egui::Ui, area: Rect, focused: bool, drawn: &mut Drawn) {
        let t = tokens();
        let p = ui.painter().clone();
        let mut clip = p.clone();
        clip.set_clip_rect(area);
        let mut y = area.top();
        for (i, (text, arrows)) in self.head_rows().iter().enumerate() {
            let r = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), ROW_H));
            let resp = ui.interact(r, ui.id().with(("bench-row", i)), egui::Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text.clone()));
            if resp.clicked() {
                self.focus = i;
                self.inside = false;
                self.activate();
            }
            self.row_bar(&clip, r, self.focus == i, focused && !self.inside);
            clip.text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, text, font("body", 14.0), rgb(t.ink));
            if *arrows {
                clip.text(
                    pos2(r.right() - 8.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    words::TEXT,
                    font("body", 12.0),
                    rgb(t.dim),
                );
            }
            drawn.rows.push(r);
            y += ROW_H;
        }
        y += 10.0;
        let hint = if self.inside { words::DYNO_KEYS } else { words::BENCH_FOLLOW_HINT };
        let g = clip.layout(words::t(hint).into(), font("body", 12.0), rgb(t.dim), area.width() - 8.0);
        clip.galley(pos2(area.left() + 4.0, y), g, rgb(t.dim));
        if let Some(n) = &self.note {
            let g = clip.layout(n.clone(), font("body", 12.0), rgb(t.warn), area.width() - 8.0);
            let at = area.bottom() - g.size().y;
            clip.galley(pos2(area.left() + 4.0, at), g, rgb(t.warn));
        }
    }

    fn panel(&self, p: &egui::Painter, r: Rect) {
        let t = tokens();
        p.rect_filled(r, 6.0, crate::editor::theme::over(t.panel, t.slab.over(t.page)));
    }

    fn turntable(&mut self, ui: &mut egui::Ui, main: Rect, drawn: &mut Drawn) {
        let t = tokens();
        let p = ui.painter().clone();
        let Some(pair) = &self.pair else { return };
        let (name, orig, now) = (pair.modded.name.clone(), bench::hull(&pair.original), bench::hull(&pair.modded));
        let pic = Rect::from_min_max(main.min, pos2(main.right(), main.bottom() - 58.0));
        self.car_picture(ui, pic, 0, &name, &[orig, now], now, Some(orig).filter(|o| *o != now), true);
        drawn.hulls.push(pic);
        let h = now;
        let wheelbase = (h.wheels[0][0] - h.wheels[2][0]).abs();
        let track = (h.wheels[0][1] - h.wheels[1][1]).abs();
        let info = format!(
            "{}  ·  {:.2} × {:.2} × {:.2} m  ·  {} {wheelbase:.2} m  ·  {} {track:.2} m",
            name, h.size[0], h.size[1], h.size[2], "wheelbase", "track"
        );
        let top = pic.bottom() + 8.0;
        let mut c = p.clone();
        c.set_clip_rect(Rect::from_min_max(pos2(main.left(), top), main.max));
        c.text(pos2(main.left() + 4.0, top), Align2::LEFT_TOP, info, font(LABEL, 14.0), rgb(t.ink));
        let hint = if self.has_mod { words::BENCH_MOUSE_HINT } else { words::BENCH_NO_MOD };
        c.text(pos2(main.left() + 4.0, top + 22.0), Align2::LEFT_TOP, words::t(hint), font("body", 12.0), rgb(t.dim));
    }

    /// The car `name` in `r`: the game's own model on the stage (turned by `angle`, raised by `pitch`, `zoom`ed; drag
    /// and scroll on it change them), or the body box and wheels alone while the picture is not there (no graphics
    /// card, the model still loading) or when dimensions are on. `hulls` are every car of the view (one scale for
    /// all), `now` is this car's body, `ghost` the original's when it differs.
    #[allow(clippy::too_many_arguments)]
    fn car_picture(
        &mut self,
        ui: &mut egui::Ui,
        r: Rect,
        slot: usize,
        name: &str,
        hulls: &[bench::Hull],
        now: bench::Hull,
        ghost: Option<bench::Hull>,
        accent: bool,
    ) {
        let t = tokens();
        let p = ui.painter().clone();
        self.panel(&p, r);
        let resp = ui.interact(r, ui.id().with(("bench-car", slot)), egui::Sense::click_and_drag());
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Image, true, format!("{} {name}", words::t(words::BENCH_CAR)))
        });
        if resp.dragged() {
            let d = resp.drag_delta();
            self.angle = (self.angle + d.x * 0.01).rem_euclid(std::f32::consts::TAU);
            self.pitch = (self.pitch + d.y * 0.005).clamp(0.02, 1.3);
            self.spin = false;
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.zoom = (self.zoom * (scroll * 0.002).exp()).clamp(MIN_ZOOM, MAX_ZOOM);
            }
        }
        let aspect = (r.width() / r.height().max(1.0)).max(0.1);
        let orbit = orbit(hulls, &now, self.angle, self.pitch, self.zoom, aspect);
        let ppp = ui.ctx().pixels_per_point();
        let size = ((r.width() * ppp).round().max(16.0) as u32, (r.height() * ppp).round().max(16.0) as u32);
        // An added car's files are the mod's, not the game's: the picture is of the car it is a copy of.
        let model = ob_studio::cars::base_of(&self.added, name).unwrap_or_else(|| name.to_string());
        self.wants.push(Want { slot, model, camera: orbit.camera.clone(), world: orbit.world, size });
        let mut clip = p.clone();
        clip.set_clip_rect(r);
        // The picture is the stage's last for this car at about this shape; until then, the body box alone.
        let pic = self.pictures[slot].filter(|pic| {
            let a = pic.size.0 as f32 / pic.size.1.max(1) as f32;
            (a / aspect - 1.0).abs() < 0.05
        });
        let vp = orbit.camera.view_projection(aspect) * orbit.world;
        let col = rgb(if accent { t.lime } else { t.dim });
        match pic {
            Some(pic) => {
                self.shown[slot] = true;
                clip.image(pic.id, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                if let Some(g) = ghost {
                    draw_hull(&clip, &g, vp, r, rgb(t.dim).gamma_multiply(0.7), false);
                }
                draw_hull(&clip, &now, vp, r, col, true);
            }
        }
        if self.dims && pic.is_some() {
            if let Some(g) = ghost {
                draw_hull(&clip, &g, vp, r, rgb(t.dim).gamma_multiply(0.8), false);
            }
            draw_hull(&clip, &now, vp, r, col, true);
        }
    }

    fn launch_view(&mut self, ui: &mut egui::Ui, main: Rect, drawn: &mut Drawn) {
        let t = tokens();
        let p = ui.painter().clone();
        let Some(pair) = &self.pair else { return };
        let Some((lo, lm)) = &pair.launch else { return };
        let table_h = 6.0 * 20.0 + 40.0;
        let chart = Rect::from_min_max(main.min, pos2(main.right(), (main.bottom() - table_h).max(main.top() + 120.0)));
        drawn.chart = Some(chart);
        self.panel(&p, chart);
        let mut clip = p.clone();
        clip.set_clip_rect(chart);
        let c = Rect::from_min_max(
            pos2(chart.left() + 44.0, chart.top() + 20.0),
            pos2(chart.right() - 16.0, chart.bottom() - 26.0),
        );
        if c.width() < 60.0 || c.height() < 40.0 {
            return;
        }
        // The car's times, as the numbers under the chart have them.
        let end = |l: &Launch| l.samples.last().map_or(1.0, |s| l.seconds(s.t, s.mph));
        let tmax = end(lo).max(end(lm)).max(1.0);
        let tmax = (tmax / 2.0).ceil() * 2.0;
        let vmax = 140.0_f64;
        let px = |s: f64| c.left() + (s / tmax) as f32 * c.width();
        let py = |v: f64| c.bottom() - (v / vmax) as f32 * c.height();
        let faint = Stroke::new(1.0, rgb(t.dim).gamma_multiply(0.25));
        for k in 0..=7 {
            let v = 20.0 * k as f64;
            clip.line_segment([pos2(c.left(), py(v)), pos2(c.right(), py(v))], faint);
            clip.text(
                pos2(c.left() - 6.0, py(v)),
                Align2::RIGHT_CENTER,
                format!("{v:.0}"),
                font("body", 11.0),
                rgb(t.dim),
            );
        }
        let mut s = 0.0;
        while s <= tmax + 0.01 {
            clip.line_segment([pos2(px(s), c.top()), pos2(px(s), c.bottom())], faint);
            clip.text(
                pos2(px(s), c.bottom() + 4.0),
                Align2::CENTER_TOP,
                format!("{s:.0}"),
                font("body", 11.0),
                rgb(t.dim),
            );
            s += 2.0;
        }
        clip.text(pos2(c.left() - 6.0, c.top() - 10.0), Align2::RIGHT_CENTER, "mph", font("body", 11.0), rgb(t.dim));
        clip.text(pos2(c.right(), c.bottom() + 16.0), Align2::RIGHT_TOP, "s", font("body", 11.0), rgb(t.dim));
        for mph in [60.0, 100.0] {
            clip.line_segment(
                [pos2(c.left(), py(mph)), pos2(c.right(), py(mph))],
                Stroke::new(1.0, rgb(t.info).gamma_multiply(0.5)),
            );
        }
        let shown = |l: &Launch| -> usize { self.play.as_ref().map_or(l.samples.len(), |p| p.shown(l).len()) };
        for (l, col, w) in [(lo, rgb(t.dim), 2.0), (lm, rgb(t.lime), 2.5)] {
            let n = shown(l);
            // The game's loop hands every second step of a gear change no push at all; the line joins the pushed steps.
            let pts: Vec<Pos2> =
                l.samples[..n].iter().filter(|s| !s.shifting).map(|s| pos2(px(l.seconds(s.t, s.mph)), py(s.mph))).collect();
            if pts.len() > 1 {
                clip.add(Shape::line(pts, Stroke::new(w, col)));
            }
            // Where the gears change.
            for (_, at, mph) in l.shifts() {
                if l.samples[..n].last().is_some_and(|s| s.t >= at) {
                    clip.circle_filled(pos2(px(l.seconds(at, mph)), py(mph)), 2.5, col);
                }
            }
        }
        // The legend, top left of the chart.
        let mut lx = c.left() + 8.0;
        for (name, col) in [(words::BENCH_LAUNCH_ORIGINAL, t.dim), (words::BENCH_LAUNCH_MOD, t.lime)] {
            clip.line_segment([pos2(lx, c.top() + 8.0), pos2(lx + 18.0, c.top() + 8.0)], Stroke::new(3.0, rgb(col)));
            let g = clip.layout_no_wrap(words::t(name).into(), font(LABEL, 12.0), rgb(t.ink));
            clip.galley(pos2(lx + 24.0, c.top() + 8.0 - g.size().y / 2.0), g.clone(), rgb(t.ink));
            lx += 24.0 + g.size().x + 16.0;
        }
        if self.play.is_none() {
            // Not run yet: the finished curves are shown; Run plays them.
        } else if self.running() {
            clip.text(
                pos2(c.right() - 8.0, c.top() + 8.0),
                Align2::RIGHT_CENTER,
                words::t(words::BENCH_UNDER_WAY),
                font("body", 12.0),
                rgb(t.dim),
            );
        }
        // The numbers.
        let (fo, fm) = (bench::figures(&pair.original), bench::figures(&pair.modded));
        let rows = bench::rows(&fo, &fm);
        let top = chart.bottom() + 8.0;
        let mut y = top;
        let mut c2 = p.clone();
        c2.set_clip_rect(Rect::from_min_max(pos2(main.left(), top), main.max));
        let col = |i: usize| main.left() + 4.0 + [0.0, 0.46, 0.64, 0.82][i] * main.width();
        for (i, h) in
            ["", words::BENCH_LAUNCH_ORIGINAL, words::BENCH_LAUNCH_MOD, words::BENCH_CHANGE].iter().enumerate()
        {
            c2.text(pos2(col(i), y), Align2::LEFT_TOP, words::t(h), font(LABEL, 12.0), rgb(t.dim));
        }
        y += 18.0;
        for id in ["zero_60", "zero_100", "quarter", "quarter_mph", "top_mph"] {
            let Some(r) = rows.iter().find(|r| r.id == id) else { continue };
            self.number_row(&c2, col, y, r, false);
            drawn.table.push(Rect::from_min_size(pos2(main.left(), y), vec2(main.width(), 20.0)));
            y += 20.0;
        }
        let mut foot = vec![words::t(words::BENCH_FIGURES_ARE_THE_GAME_S).to_string()];
        if !pair.modded.held.is_empty() {
            foot.push(format!("{} {}", words::t(words::BENCH_HELD), pair.modded.held.join(", ")));
        }
        for (i, f) in foot.iter().enumerate() {
            let g =
                c2.layout(f.clone(), font("body", 12.0), rgb(if i == 0 { t.dim } else { t.warn }), main.width() - 8.0);
            let h = g.size().y;
            c2.galley(pos2(main.left() + 4.0, y + 2.0), g, rgb(if i == 0 { t.dim } else { t.warn }));
            y += h + 2.0;
        }
    }

    /// One row of numbers: the name, A, B and the difference, the difference coloured by whether B is better.
    fn number_row(&self, p: &egui::Painter, col: impl Fn(usize) -> f32, y: f32, r: &Row, strong: bool) {
        let _ = strong;
        self.number_cells(p, col, y, words::t(words::bench_row(r.id)), r);
    }

    fn number_cells(&self, p: &egui::Painter, col: impl Fn(usize) -> f32, y: f32, name: &str, r: &Row) {
        let t = tokens();
        let unit = words::bench_unit(r.id);
        let text = |v: f64| {
            if unit.is_empty() { format!("{:.*}", r.decimals, v) } else { format!("{:.*} {unit}", r.decimals, v) }
        };
        p.text(pos2(col(0), y), Align2::LEFT_TOP, name, font("body", 13.0), rgb(t.ink));
        p.text(pos2(col(1), y), Align2::LEFT_TOP, text(r.a), font("body", 13.0), rgb(t.dim));
        p.text(pos2(col(2), y), Align2::LEFT_TOP, text(r.b), font("body", 13.0), rgb(t.ink));
        let (mark, c) = match r.tone() {
            Tone::Better => (format!("{:+.*}", r.decimals, r.delta()), t.ok),
            Tone::Worse => (format!("{:+.*}", r.decimals, r.delta()), t.err),
            Tone::Same => ("·".to_string(), t.dim),
        };
        p.text(pos2(col(3), y), Align2::LEFT_TOP, mark, font(SEMI, 13.0), rgb(c));
    }

    fn dyno_view(&mut self, ui: &mut egui::Ui, main: Rect, focused: bool) -> Option<Ask> {
        let t = tokens();
        let p = ui.painter().clone();
        if self.dyno.car != self.car || self.dyno.sheet.is_none() {
            if let Some(c) = self.car.clone() {
                self.dyno.open(&c);
            }
        }
        if !self.has_mod {
            p.text(main.left_top(), Align2::LEFT_TOP, words::t(words::BENCH_NO_MOD), font("body", 13.0), rgb(t.dim));
        }
        let r = Rect::from_min_max(main.min + vec2(0.0, if self.has_mod { 0.0 } else { 22.0 }), main.max);
        let before = self.dyno.car.clone();
        let mut editing = self.editing.take();
        let ask = self.dyno.draw(ui, r, focused && self.inside, &mut editing);
        self.editing = editing;
        if let Some(e) = self.dyno.refused.take() {
            self.note = Some(e);
        }
        if self.dyno.car != before {
            self.car = self.dyno.car.clone();
        }
        ask.filter(|a| !matches!(a, Ask::Moved))
    }

    fn compare_view(&mut self, ui: &mut egui::Ui, main: Rect, drawn: &mut Drawn) {
        let t = tokens();
        let p = ui.painter().clone();
        let Some(pair) = &self.pair else { return };
        let (a, b) = self.sides(pair);
        let (ha, hb) = (bench::hull(a), bench::hull(b));
        let rows = self.rows_of(pair);
        let play: Vec<Row> = bench::what_changed(&rows);
        let other = bench::other_changes(a, b);
        let side = |c: &Car| {
            format!(
                "{} · {}",
                c.name,
                words::t(if c.version == Version::Mod { words::BENCH_THE_MODS } else { words::BENCH_THE_ORIGINALS })
            )
        };
        let (name_a, name_b) = (side(a), side(b));
        let (a_model, b_model) = (a.name.clone(), b.name.clone());
        let mut clip = p.clone();
        clip.set_clip_rect(main);

        // The content is taller than a small window: it scrolls to keep the focused row in view.
        let pane_h = (main.height() * 0.28).clamp(120.0, 230.0);
        let strip_lines = play.len().max(1) + usize::from(!other.is_empty());
        let strip_h = 26.0 + strip_lines as f32 * 18.0;
        let head_h = 20.0;
        let row_h = 20.0;
        let content_h = pane_h + 10.0 + strip_h + 10.0 + head_h + rows.len() as f32 * row_h;
        let table_top = pane_h + 10.0 + strip_h + 10.0 + head_h;
        let n_head = self.heads().len();
        if let Some(i) = self.focus.checked_sub(n_head) {
            let y = table_top + i as f32 * row_h;
            if y < self.scroll {
                self.scroll = (y - row_h).max(0.0);
            } else if y + row_h > self.scroll + main.height() {
                self.scroll = y + row_h - main.height();
            }
        } else {
            self.scroll = 0.0;
        }
        if ui.rect_contains_pointer(main) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        self.scroll = self.scroll.clamp(0.0, (content_h - main.height()).max(0.0));
        let top = main.top() - self.scroll;

        let half = (main.width() - 12.0) / 2.0;
        let all = [ha, hb];
        for (i, (h, name, model)) in
            [(ha, &name_a, a_model.clone()), (hb, &name_b, b_model.clone())].into_iter().enumerate()
        {
            let r = Rect::from_min_size(pos2(main.left() + i as f32 * (half + 12.0), top), vec2(half, pane_h));
            if r.intersects(main) {
                let visible = r.intersect(main);
                self.car_picture(ui, visible, i, &model, &all, h, None, i == 1);
                drawn.hulls.push(visible);
            }
            let mut c = clip.clone();
            c.set_clip_rect(r.intersect(main));
            let label = format!("{} · {name}", if i == 0 { words::BENCH_A } else { words::BENCH_B });
            c.text(
                pos2(r.left() + 8.0, r.top() + 6.0),
                Align2::LEFT_TOP,
                label,
                font(LABEL, 12.0),
                rgb(if i == 0 { t.ink } else { t.lime }),
            );
        }
        // What changed in play.
        let sy = top + pane_h + 10.0;
        let strip = Rect::from_min_size(pos2(main.left(), sy), vec2(main.width(), strip_h));
        self.panel(&clip, strip);
        let mut c = clip.clone();
        c.set_clip_rect(strip.intersect(main));
        c.text(
            pos2(strip.left() + 8.0, strip.top() + 6.0),
            Align2::LEFT_TOP,
            words::t(words::BENCH_WHAT_CHANGED),
            font(LABEL, 12.0),
            rgb(t.dim),
        );
        let mut y = strip.top() + 24.0;
        if play.is_empty() {
            c.text(
                pos2(strip.left() + 8.0, y),
                Align2::LEFT_TOP,
                words::t(words::BENCH_NOTHING_CHANGED),
                font("body", 13.0),
                rgb(t.dim),
            );
            y += 18.0;
        }
        for r in &play {
            let col = match r.tone() {
                Tone::Better => t.ok,
                Tone::Worse => t.err,
                Tone::Same => t.dim,
            };
            c.circle_filled(pos2(strip.left() + 14.0, y + 8.0), 3.0, rgb(col));
            c.text(
                pos2(strip.left() + 24.0, y),
                Align2::LEFT_TOP,
                words::bench_play(r.id, r.a, r.b, r.decimals),
                font("body", 13.0),
                rgb(t.ink),
            );
            y += 18.0;
        }
        if !other.is_empty() {
            let list: Vec<String> = other.iter().map(|(g, n)| format!("{g} {n}")).collect();
            c.text(
                pos2(strip.left() + 8.0, y),
                Align2::LEFT_TOP,
                format!("{}: {}", words::t(words::BENCH_OTHER_VALUES), list.join(" · ")),
                font("body", 12.0),
                rgb(t.dim),
            );
        }
        if strip.intersects(main) {
            drawn.strip = Some(strip.intersect(main));
        }
        // The numbers.
        let ty = sy + strip_h + 10.0;
        let col = |i: usize| main.left() + 8.0 + [0.0, 0.40, 0.60, 0.80][i] * main.width();
        let mut c = clip.clone();
        c.set_clip_rect(main);
        for (i, h) in [
            String::new(),
            words::BENCH_A.to_string(),
            words::BENCH_B.to_string(),
            words::t(words::BENCH_CHANGE).to_string(),
        ]
        .iter()
        .enumerate()
        {
            c.text(pos2(col(i), ty), Align2::LEFT_TOP, h, font(LABEL, 12.0), rgb(t.dim));
        }
        for (i, r) in rows.iter().enumerate() {
            let y = ty + head_h + i as f32 * row_h;
            let rr = Rect::from_min_size(pos2(main.left(), y), vec2(main.width(), row_h));
            if rr.bottom() < main.top() || rr.top() > main.bottom() {
                continue;
            }
            self.row_bar(&c, rr, self.focus == i + n_head, true);
            self.number_row(&c, col, y + 2.0, r, true);
            drawn.table.push(rr.intersect(main));
        }
    }
}

fn bench_sub(p: &Page) -> String {
    match p.view {
        View::Runs => return p.runs.sub(),
        View::Find => return p.find.sub(&p.env),
        _ => {}
    }
    let car = p.car.clone().unwrap_or_default();
    match (p.view, &p.other) {
        (View::Compare, Some(o)) => words::bench_sub(&car, Some(o)),
        _ => words::bench_sub(&car, None),
    }
}

/// The camera and the car's place for a picture: the car stands on the ground at the middle of the picture, turned
/// `angle` about the vertical, seen from `pitch` over the ground, far enough for the biggest of `hulls` to fit.
struct Orbit {
    camera: Camera,
    world: Mat4,
}

/// The lowest point of the car's wheels, where the ground is in the record's own measures.
fn ground_of(h: &bench::Hull) -> f32 {
    (0..4).map(|i| h.wheels[i][2] - h.radius[i]).fold(f32::MAX, f32::min)
}

fn orbit(hulls: &[bench::Hull], h: &bench::Hull, angle: f32, pitch: f32, zoom: f32, aspect: f32) -> Orbit {
    let x_mid = (h.wheels[0][0] + h.wheels[2][0]) / 2.0;
    let world = Mat4::from_rotation_z(angle) * Mat4::from_translation(Vec3::new(-x_mid, 0.0, -ground_of(h)));
    let mut dist = 1.0_f32;
    let mut height = 1.4_f32;
    for k in hulls {
        let diag = (k.size[0] * k.size[0] + k.size[1] * k.size[1]).sqrt().max(0.5);
        let half_h = (k.size[2] + 0.12) * 0.5 * pitch.cos() + diag * 0.5 * pitch.sin();
        let half_w = diag * 0.5;
        let need = (half_w * 1.1 / aspect).max(half_h * 1.15) / (FOV * 0.5).tan() + diag * 0.22;
        dist = dist.max(need);
        height = height.max(k.size[2] + 0.12);
    }
    let dist = dist / zoom;
    let target = Vec3::new(0.0, 0.0, (h.size[2] + 0.12) * 0.5);
    let eye = target + Vec3::new(0.0, -dist * pitch.cos(), dist * pitch.sin());
    let mut camera = Camera::look_at(eye, target, Vec3::Z, FOV);
    camera.near = 0.05;
    camera.far = 200.0;
    Orbit { camera, world }
}

/// Where a point of the picture's car lands in `r` (None: behind the camera).
fn on_screen(vp: Mat4, r: Rect, p: Vec3) -> Option<Pos2> {
    let c = vp * p.extend(1.0);
    if c.w <= 1e-4 {
        return None;
    }
    let (x, y) = (c.x / c.w, c.y / c.w);
    Some(pos2(r.center().x + x * r.width() * 0.5, r.center().y - y * r.height() * 0.5))
}

/// The car as lines: the body box (a low box and the cabin on it), the wheels and the ring it stands in, seen through
/// `vp` (the camera and the car's place) in `r`. `mark`: the centre of mass too.
fn draw_hull(p: &egui::Painter, h: &bench::Hull, vp: Mat4, r: Rect, col: Color32, mark: bool) {
    let stroke = Stroke::new(1.6, col);
    let ground = ground_of(h);
    let x_mid = (h.wheels[0][0] + h.wheels[2][0]) / 2.0;
    let [l, w, ht] = h.size;
    let bottom = ground + 0.12;
    let belt = bottom + ht * 0.55;
    let top = bottom + ht;
    // The car's own measures: the picture's world has the car's middle on the axis and its ground at zero.
    let pr = |x: f32, y: f32, z: f32| on_screen(vp, r, Vec3::new(x, y, z));
    let seg = |a: Option<Pos2>, b: Option<Pos2>, s: Stroke| {
        if let (Some(a), Some(b)) = (a, b) {
            p.line_segment([a, b], s);
        }
    };
    // The ring the car stands on (in the picture's world, not turned with the car).
    let ring_r = (l * l + w * w).sqrt() * 0.62;
    let ring: Vec<Pos2> = (0..=48)
        .filter_map(|k| {
            let a = k as f32 / 48.0 * std::f32::consts::TAU;
            // The ring does not turn with the car: undo the car's turn by working in the car's own frame.
            on_screen(vp, r, Vec3::new(x_mid + ring_r * a.cos(), ring_r * a.sin(), ground))
        })
        .collect();
    if ring.len() > 2 {
        p.add(Shape::line(ring, Stroke::new(1.0, col.gamma_multiply(0.35))));
    }
    let boxed = |x0: f32, x1: f32, y: f32, z0: f32, z1: f32| {
        let c = [
            pr(x0, -y, z0),
            pr(x1, -y, z0),
            pr(x1, y, z0),
            pr(x0, y, z0),
            pr(x0, -y, z1),
            pr(x1, -y, z1),
            pr(x1, y, z1),
            pr(x0, y, z1),
        ];
        for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)] {
            seg(c[a], c[b], stroke);
        }
    };
    let (x0, x1) = (x_mid - l / 2.0, x_mid + l / 2.0);
    boxed(x0, x1, w / 2.0, bottom, belt);
    // The cabin: the middle half of the length, narrower, from the belt line up.
    boxed(x_mid - l * 0.28, x_mid + l * 0.12, w * 0.4, belt, top);
    // The wheels: a circle in the car's side plane at each wheel.
    for i in 0..4 {
        let [wx, wy, wz] = h.wheels[i];
        let rad = h.radius[i];
        for side in [-0.5, 0.5] {
            let pts: Vec<Pos2> = (0..=20)
                .filter_map(|k| {
                    let a = k as f32 / 20.0 * std::f32::consts::TAU;
                    pr(wx + rad * a.cos(), wy + side * h.width[i] * wy.signum(), wz + rad * a.sin())
                })
                .collect();
            if pts.len() > 2 {
                p.add(Shape::line(pts, Stroke::new(1.2, col.gamma_multiply(0.8))));
            }
        }
    }
    if mark && let Some(c) = pr(h.centre_of_mass[0], h.centre_of_mass[1], h.centre_of_mass[2]) {
        p.circle_stroke(c, 3.5, Stroke::new(1.2, col));
        p.line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], Stroke::new(1.0, col));
        p.line_segment([c - vec2(0.0, 5.0), c + vec2(0.0, 5.0)], Stroke::new(1.0, col));
    }
}

#[cfg(test)]
#[path = "bench_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "bench_game_tests.rs"]
mod game_tests;
