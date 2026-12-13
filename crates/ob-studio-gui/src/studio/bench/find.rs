//! The Bench's Find the broken mod view: a problem the player sees with their mods on is looked for by switching the
//! mods on and off in halves on a temporary stack (ob_studio::bisect) and testing what is left, until one mod, or the
//! smallest group that needs each other, is named. The player's own mod settings are never touched.

use std::path::PathBuf;

use egui::{Align2, Rect, Stroke, pos2, vec2};
use ob_studio::bisect::{self, Ask, Check, Found, Game, Step};
use ob_studio::runs::library::{self, Entry};

use super::job::Job;
use super::{Drawn, Env, Page};
use crate::editor::theme::{LABEL, SEMI, font, rgb, tokens};
use crate::studio::words;

/// What the search looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// A mod that is on is refused by the stack's checks.
    Check,
    /// The test game stops while it plays a run.
    Crash,
    /// A run played again is not the run recorded.
    Differs,
}

pub const PROBLEMS: [Problem; 3] = [Problem::Check, Problem::Crash, Problem::Differs];

impl Problem {
    fn index(self) -> usize {
        PROBLEMS.iter().position(|p| *p == self).unwrap_or(0)
    }
}

pub struct State {
    pub problem: Problem,
    pub run: Option<String>,
    pub job: Option<Job<Found>>,
    pub steps: Vec<Step>,
    pub result: Option<Found>,
    /// The player's packs that are on, weakest first.
    pub stack: Vec<String>,
    stack_of: Option<(PathBuf, f64)>,
}

impl Default for State {
    fn default() -> Self {
        State { problem: Problem::Check, run: None, job: None, steps: Vec::new(), result: None, stack: Vec::new(), stack_of: None }
    }
}

impl State {
    pub fn needs_run(&self) -> bool {
        self.problem != Problem::Check
    }

    pub fn refresh(&mut self, env: &Env, now: f64) {
        if self.job.is_some() {
            return;
        }
        let stale = self.stack_of.as_ref().is_none_or(|(d, t)| *d != env.mods_dir || now - t > 3.0);
        if stale {
            self.stack = bisect::stack_of(&env.mods_dir);
            self.stack_of = Some((env.mods_dir.clone(), now));
        }
    }

    pub fn problem_name(&self) -> &'static str {
        words::t(words::BENCH_PROBLEMS[self.problem.index()])
    }

    pub fn run_name(&self) -> String {
        self.run.clone().unwrap_or_else(|| "-".into())
    }

    pub fn step_problem(&mut self, d: i32) {
        let n = PROBLEMS.len() as i32;
        self.problem = PROBLEMS[(self.problem.index() as i32 + d).rem_euclid(n) as usize];
        self.result = None;
        self.steps.clear();
    }

    pub fn step_run(&mut self, d: i32, list: &[Entry]) {
        if list.is_empty() {
            return;
        }
        let at = self.run.as_ref().and_then(|r| list.iter().position(|e| &e.name == r)).unwrap_or(0) as i32;
        self.run = Some(list[(at + d).rem_euclid(list.len() as i32) as usize].name.clone());
        self.result = None;
    }

    pub fn sub(&self, env: &Env) -> String {
        let _ = env;
        format!("{} ({})", self.problem_name(), self.stack.len())
    }

    pub fn cancel(&mut self) {
        if let Some(j) = &self.job {
            j.cancel();
        }
    }

    pub fn poll(&mut self) {
        let Some(j) = &self.job else { return };
        self.steps = j.seen().0;
        if let Some(f) = j.take() {
            self.result = Some(f);
            self.job = None;
        }
    }

    /// Starts the search on a thread.
    pub fn start(
        &mut self,
        ctx: &egui::Context,
        env: &Env,
        list: &[Entry],
        runs_dir: Option<PathBuf>,
        map_file: Option<PathBuf>,
    ) -> Result<(), String> {
        if self.stack.is_empty() {
            return Err(words::t(words::BENCH_FIND_NO_MODS).into());
        }
        if self.run.is_none() {
            self.run = list.first().map(|e| e.name.clone());
        }
        let real_mods = env.mods_dir.clone();
        // A folder of this search alone: two searches in one process (or a cancelled one still cleaning up) must not
        // build, replace and remove each other's stack.
        static SEARCHES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = SEARCHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let work = std::env::temp_dir().join(format!("overbright-find-{}-{n}", std::process::id()));
        let probe: Box<dyn bisect::Probe + Send> = match self.problem {
            Problem::Check => Box::new(Check { real_mods, work: work.join("stack") }),
            p => {
                let (Some(dir), Some(name)) = (runs_dir, self.run.clone()) else {
                    return Err(words::t(words::BENCH_FIND_NEEDS_RUN).into());
                };
                let (Some(map_file), Some(root)) = (map_file, env.game_root.clone()) else {
                    return Err(words::t(words::BENCH_FIND_NEEDS_GAME).into());
                };
                Box::new(Game {
                    exe: env.exe.clone(),
                    root,
                    map_file,
                    run: library::path(&dir, &name),
                    real_mods,
                    work: work.clone(),
                    fps: 60,
                    ask: if p == Problem::Crash { Ask::Crash } else { Ask::Differs },
                })
            }
        };
        let all = self.stack.clone();
        self.steps.clear();
        self.result = None;
        let mut probe = probe;
        self.job = Some(Job::start(ctx, "bench find", move |h| {
            let f = bisect::find(&all, &mut *probe, &h.cancel, &mut |s| h.step(s));
            let _ = std::fs::remove_dir_all(&work);
            f
        })?);
        Ok(())
    }
}

impl Page {
    /// Begins what the page asked for, on the window's own thread of work: the run copy of the open mod (`map_file`)
    /// is what the test game plays on.
    pub fn begin(&mut self, what: super::Start, ctx: &egui::Context, map_file: Option<PathBuf>) {
        let res = match what {
            super::Start::Prove => self.runs.start(ctx, &self.env, map_file),
            super::Start::Find => {
                let (env, list) = (self.env.clone(), self.runs.list.clone());
                let dir = env.runs_dir.clone();
                self.find.start(ctx, &env, &list, dir, map_file)
            }
        };
        self.note = res.err();
    }

    pub(super) fn find_view(&mut self, ui: &mut egui::Ui, main: Rect, drawn: &mut Drawn) {
        let t = tokens();
        let p = ui.painter().clone();
        let mut clip = p.clone();
        clip.set_clip_rect(main);
        let wrap = |text: &str, size: f32, col, w: f32| clip.layout(text.to_string(), font("body", size), col, w);
        let mut y = main.top();
        // What is looked for, and the promise.
        let help = words::t(words::BENCH_PROBLEM_HELP[self.find.problem.index()]);
        for (text, col) in [(help, t.ink), (words::t(words::BENCH_FIND_SAFE), t.dim)] {
            let g = wrap(text, 13.0, rgb(col), main.width() - 4.0);
            let h = g.size().y;
            clip.galley(pos2(main.left() + 2.0, y), g, rgb(col));
            y += h + 6.0;
        }
        // The stack.
        let line = if self.find.stack.is_empty() {
            words::t(words::BENCH_FIND_NO_MODS).to_string()
        } else {
            format!("{}: {}", words::t(words::BENCH_FIND_YOUR_MODS), self.find.stack.join(" · "))
        };
        let g = wrap(&line, 12.0, rgb(t.dim), main.width() - 4.0);
        let h = g.size().y;
        clip.galley(pos2(main.left() + 2.0, y), g, rgb(t.dim));
        y += h + 10.0;
        // The result panel sits at the bottom, the progress above it.
        let res_h = 62.0;
        let res = Rect::from_min_size(pos2(main.left(), (main.bottom() - res_h).max(y)), vec2(main.width(), res_h));
        let prog = Rect::from_min_max(pos2(main.left(), y), pos2(main.right(), (res.top() - 8.0).max(y)));
        if prog.height() > 50.0 {
            self.panel(&clip, prog);
            drawn.chart = Some(prog);
            let mut c = clip.clone();
            c.set_clip_rect(prog);
            let est = bisect::estimate(self.find.stack.len().max(1));
            let n = self.find.steps.len();
            let head = if self.find.job.is_some() || n > 0 {
                words::bench_trial(n, est.max(n))
            } else {
                words::t(words::BENCH_FIND_IDLE).to_string()
            };
            c.text(pos2(prog.left() + 8.0, prog.top() + 6.0), Align2::LEFT_TOP, head, font(LABEL, 12.0), rgb(t.dim));
            if n > 0 {
                let bar = Rect::from_min_size(pos2(prog.left() + 8.0, prog.top() + 24.0), vec2(prog.width() - 16.0, 6.0));
                c.rect_filled(bar, 3.0, rgb(t.dim).gamma_multiply(0.25));
                let done = if self.find.job.is_some() { (n as f32 / est.max(n + 1) as f32).min(0.95) } else { 1.0 };
                c.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * done, bar.height())), 3.0, rgb(t.lime));
            }
            let rows = ((prog.height() - 40.0) / 20.0).floor().max(0.0) as usize;
            let from = n.saturating_sub(rows);
            let mut ry = prog.top() + 38.0;
            for s in &self.find.steps[from..] {
                let r = Rect::from_min_size(pos2(prog.left(), ry), vec2(prog.width(), 20.0));
                let col = if s.bad { t.err } else { t.ok };
                c.circle_filled(pos2(prog.left() + 14.0, ry + 9.0), 3.5, rgb(col));
                c.text(
                    pos2(prog.left() + 26.0, ry + 2.0),
                    Align2::LEFT_TOP,
                    words::bench_step(s.n, &s.on, s.bad),
                    font("body", 13.0),
                    rgb(t.ink),
                );
                drawn.table.push(r.intersect(prog));
                ry += 20.0;
            }
        }
        // The result.
        self.panel(&clip, res);
        let mut c = clip.clone();
        c.set_clip_rect(res);
        let (title, detail, col) = match &self.find.result {
            Some(Found::Culprit { mods, what, .. }) => (
                format!(
                    "{}: {}",
                    words::t(if mods.len() == 1 { words::BENCH_FIND_DONE_ONE } else { words::BENCH_FIND_DONE_MANY }),
                    mods.join(", ")
                ),
                what.clone(),
                t.lime,
            ),
            Some(Found::NotFromMods(why)) => (words::t(words::BENCH_FIND_NOT_MODS).to_string(), why.clone(), t.warn),
            Some(Found::Cancelled) => (words::t(words::BENCH_FIND_CANCELLED).to_string(), String::new(), t.dim),
            Some(Found::Failed(e)) => (words::t(words::BENCH_FIND_FAILED).to_string(), e.clone(), t.err),
            None => (String::new(), String::new(), t.dim),
        };
        c.text(pos2(res.left() + 10.0, res.top() + 10.0), Align2::LEFT_TOP, title, font(SEMI, 16.0), rgb(col));
        let g = c.layout(detail, font("body", 12.0), rgb(t.dim), res.width() - 20.0);
        c.galley(pos2(res.left() + 10.0, res.top() + 34.0), g, rgb(t.dim));
        c.rect_stroke(res, 6.0, Stroke::new(1.0, rgb(col).gamma_multiply(0.4)), egui::StrokeKind::Inside);
        drawn.strip = Some(res.intersect(main));
    }
}
