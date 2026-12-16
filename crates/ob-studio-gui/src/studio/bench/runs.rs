//! The Bench's Run compare view: two recorded runs of the open mod side by side (ob_studio::bench_runs): speed and the
//! line each drove, what changed in play, the sectors and the numbers, and the check that the comparison is the same
//! at 30, 60, 120 and 200 frames a second.

use std::path::{Path, PathBuf};

use egui::{Align2, Color32, Pos2, Rect, Shape, Stroke, pos2, vec2};
use ob_studio::bench::Tone;
use ob_studio::bench_runs::{self, Compare, Proof};
use ob_studio::runs::library::{self, Entry};
use ob_studio::runs::record::Recording;
use ob_studio::runs::replay::RATES;

use super::job::Job;
use super::{Drawn, Env, Page};
use crate::editor::theme::{LABEL, font, rgb, tokens};
use crate::studio::words;

#[derive(Default)]
pub struct State {
    pub list: Vec<Entry>,
    listed: Option<(PathBuf, f64)>,
    pub a: Option<String>,
    pub b: Option<String>,
    loaded: Option<[(String, u64); 2]>,
    pub cmp: Option<Compare>,
    pub err: Option<String>,
    pub proof: Option<Proof>,
    pub job: Option<Job<Proof>>,
    dir: Option<PathBuf>,
}

fn step_in(v: usize, d: i32, n: usize) -> usize {
    if n == 0 { 0 } else { (v as i32 + d).rem_euclid(n as i32) as usize }
}

impl State {
    /// The runs folder's list (again when the folder changed or a second has gone), the choice kept or the two newest.
    pub fn refresh(&mut self, env: &Env, now: f64) {
        let stale = self.listed.as_ref().is_none_or(|(d, t)| Some(d) != env.runs_dir.as_ref() || now - t > 1.5);
        if stale {
            self.dir = env.runs_dir.clone();
            self.list = env.runs_dir.as_deref().map(library::list).unwrap_or_default();
            self.listed = env.runs_dir.clone().map(|d| (d, now));
            if env.runs_dir.is_none() {
                self.listed = Some((PathBuf::new(), now));
            }
        }
        let has = |n: &Option<String>| n.as_ref().is_some_and(|n| self.list.iter().any(|e| &e.name == n));
        if !has(&self.a) || !has(&self.b) {
            self.b = self.list.first().map(|e| e.name.clone());
            self.a = self.list.get(1).map(|e| e.name.clone());
        }
        self.load();
    }

    fn entry(&self, name: &Option<String>) -> Option<&Entry> {
        name.as_ref().and_then(|n| self.list.iter().find(|e| &e.name == n))
    }

    fn load(&mut self) {
        let (Some(a), Some(b)) = (self.entry(&self.a).cloned(), self.entry(&self.b).cloned()) else {
            self.cmp = None;
            self.err = None;
            self.loaded = None;
            return;
        };
        let key = [(a.name.clone(), a.bytes), (b.name.clone(), b.bytes)];
        if self.loaded.as_ref() == Some(&key) {
            return;
        }
        self.loaded = Some(key);
        self.proof = None;
        let read = |e: &Entry| std::fs::read_to_string(&e.path).map(|t| Recording::read(&t)).map_err(|x| format!("{}: {x}", e.path.display()));
        match (read(&a), read(&b)) {
            (Ok(x), Ok(y)) => {
                self.cmp = bench_runs::compare(&x, &y);
                self.err = self.cmp.is_none().then(|| words::t(words::BENCH_CANNOT_COMPARE).to_string());
            }
            (Err(e), _) | (_, Err(e)) => {
                self.cmp = None;
                self.err = Some(e);
            }
        }
    }

    pub fn name(&self, first: bool) -> String {
        let n = if first { &self.a } else { &self.b };
        n.clone().unwrap_or_else(|| "-".into())
    }

    pub fn step(&mut self, first: bool, d: i32) {
        let n = self.list.len();
        let cur = if first { &self.a } else { &self.b };
        let at = cur.as_ref().and_then(|c| self.list.iter().position(|e| &e.name == c)).unwrap_or(0);
        let to = self.list.get(step_in(at, d, n)).map(|e| e.name.clone());
        if first {
            self.a = to;
        } else {
            self.b = to;
        }
        self.proof = None;
    }

    /// The rows of the table the focus runs over: the numbers, then the sectors.
    pub fn table_len(&self) -> usize {
        self.cmp.as_ref().map_or(0, |c| c.rows.len() + c.sectors.len())
    }

    pub fn sub(&self) -> String {
        match (&self.a, &self.b) {
            (Some(a), Some(b)) => format!("{a} and {b}"),
            _ => String::new(),
        }
    }

    pub fn cancel(&mut self) {
        if let Some(j) = &self.job {
            j.cancel();
        }
    }

    pub fn poll(&mut self) {
        if let Some(j) = &self.job
            && let Some(p) = j.take()
        {
            self.proof = Some(p);
            self.job = None;
        }
    }

    /// The paths of the two runs.
    pub fn paths(&self) -> Option<(PathBuf, PathBuf)> {
        Some((self.entry(&self.a)?.path.clone(), self.entry(&self.b)?.path.clone()))
    }

    /// Starts the rate check on a thread.
    pub fn start(&mut self, ctx: &egui::Context, env: &Env, map_file: Option<PathBuf>) -> Result<(), String> {
        let (a, b) = self.paths().ok_or_else(|| words::t(words::BENCH_NO_RUNS).to_string())?;
        let (Some(map), Some(root)) = (map_file, env.game_root.clone()) else {
            return Err(words::t(words::BENCH_RATE_NEEDS).to_string());
        };
        let exe = env.exe.clone();
        let work = rate_check_dir();
        self.proof = None;
        self.job = Some(Job::start(ctx, "bench rate check", move |h| {
            let p = bench_runs::proof(&exe, &root, &map, &a, &b, &work.join("rates"), &h.cancel, |f| h.rate(f));
            let _ = std::fs::remove_dir_all(&work);
            p
        })?);
        Ok(())
    }
}

/// A line chart of the two runs' values over time: A grey, B lime.
fn speed_chart(p: &egui::Painter, r: Rect, a: &[(f32, f32)], b: &[(f32, f32)]) {
    let t = tokens();
    let c = Rect::from_min_max(pos2(r.left() + 38.0, r.top() + 24.0), pos2(r.right() - 12.0, r.bottom() - 22.0));
    if c.width() < 40.0 || c.height() < 30.0 {
        return;
    }
    let tmax = a.last().map_or(1.0, |s| s.0).max(b.last().map_or(1.0, |s| s.0)).max(1.0);
    let vmax = a.iter().chain(b).map(|s| s.1).fold(10.0_f32, f32::max);
    let vmax = (vmax / 20.0).ceil() * 20.0;
    let px = |s: f32| c.left() + s / tmax * c.width();
    let py = |v: f32| c.bottom() - v / vmax * c.height();
    let faint = Stroke::new(1.0, rgb(t.dim).gamma_multiply(0.25));
    let mut v = 0.0;
    while v <= vmax + 0.01 {
        p.line_segment([pos2(c.left(), py(v)), pos2(c.right(), py(v))], faint);
        p.text(pos2(c.left() - 5.0, py(v)), Align2::RIGHT_CENTER, format!("{v:.0}"), font("body", 11.0), rgb(t.dim));
        v += (vmax / 4.0).max(1.0);
    }
    let step = (tmax / 5.0).ceil().max(1.0);
    let mut s = 0.0;
    while s <= tmax + 0.01 {
        p.text(pos2(px(s), c.bottom() + 3.0), Align2::CENTER_TOP, format!("{s:.0}"), font("body", 11.0), rgb(t.dim));
        s += step;
    }
    // Long runs are drawn from at most a point per pixel.
    let thin = |s: &[(f32, f32)]| -> Vec<Pos2> {
        let every = (s.len() / (c.width() as usize).max(1)).max(1);
        s.iter().step_by(every).map(|(x, y)| pos2(px(*x), py(*y))).collect()
    };
    for (s, col, w) in [(a, rgb(t.dim), 2.0), (b, rgb(t.lime), 2.5)] {
        let pts = thin(s);
        if pts.len() > 1 {
            p.add(Shape::line(pts, Stroke::new(w, col)));
        }
    }
}

/// The two lines seen from above, to one scale.
fn line_map(p: &egui::Painter, r: Rect, a: &[glam::Vec2], b: &[glam::Vec2]) {
    let t = tokens();
    let inner = r.shrink2(vec2(14.0, 26.0));
    if inner.width() < 20.0 || inner.height() < 20.0 || (a.is_empty() && b.is_empty()) {
        return;
    }
    let (mut lo, mut hi) = (glam::Vec2::splat(f32::MAX), glam::Vec2::splat(f32::MIN));
    for v in a.iter().chain(b) {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    let size = (hi - lo).max(glam::Vec2::splat(1.0));
    let scale = (inner.width() / size.x).min(inner.height() / size.y);
    let centre = inner.center();
    let mid = (lo + hi) * 0.5;
    // North up: y grows upward on screen.
    let at = |v: glam::Vec2| pos2(centre.x + (v.x - mid.x) * scale, centre.y - (v.y - mid.y) * scale);
    let thin = |s: &[glam::Vec2]| -> Vec<Pos2> {
        let every = (s.len() / 600).max(1);
        s.iter().step_by(every).map(|v| at(*v)).collect()
    };
    for (s, col, w) in [(a, rgb(t.dim), 2.0), (b, rgb(t.lime), 2.0)] {
        let pts = thin(s);
        if pts.len() > 1 {
            p.add(Shape::line(pts, Stroke::new(w, col)));
        }
        if let Some(first) = s.first() {
            p.circle_filled(at(*first), 3.0, col);
        }
    }
}

impl Page {
    pub(super) fn runs_view(&mut self, ui: &mut egui::Ui, main: Rect, drawn: &mut Drawn) {
        let t = tokens();
        let p = ui.painter().clone();
        let msg = |s: &str| {
            p.text(main.left_top(), Align2::LEFT_TOP, s, font("body", 14.0), rgb(t.dim));
        };
        if self.env.runs_dir.is_none() {
            msg(words::t(words::BENCH_RUNS_NEED_MOD));
            return;
        }
        match self.runs.list.len() {
            0 => return msg(words::t(words::BENCH_NO_RUNS)),
            1 => return msg(words::t(words::BENCH_ONE_RUN)),
            _ => {}
        }
        let Some(cmp) = self.runs.cmp.clone() else {
            msg(self.runs.err.clone().unwrap_or_default().as_str());
            return;
        };
        let (changed, sectors) = (cmp.changed(), cmp.sectors_changed());
        let parting = cmp.parting.hash_tick.map(|tick| words::bench_parting(cmp.parting.time, tick));
        let mut strip_lines: Vec<(Color32, String)> = Vec::new();
        for r in &changed {
            let col = match r.tone() {
                Tone::Better => t.ok,
                Tone::Worse => t.err,
                Tone::Same => t.dim,
            };
            strip_lines.push((rgb(col), words::bench_play(r.id, r.a, r.b, r.decimals)));
        }
        for s in &sectors {
            let col = if s.b < s.a { t.ok } else { t.err };
            strip_lines.push((rgb(col), words::bench_sector_play(s.n, s.a, s.b)));
        }
        if let Some(pt) = parting {
            strip_lines.push((rgb(t.dim), pt));
        }
        if strip_lines.is_empty() {
            strip_lines.push((rgb(t.dim), words::t(words::BENCH_RUNS_NOTHING).into()));
        }
        let (rate_text, rate_col) = match (&self.runs.job, &self.runs.proof) {
            (Some(j), _) => {
                let (_, fps) = j.seen();
                let k = RATES.iter().position(|r| *r == fps).map_or(0, |i| i + 1);
                (words::bench_rate_going(fps, k, RATES.len()), t.dim)
            }
            (None, Some(pr)) => (words::bench_rate_done(pr), if pr.identical() { t.ok } else { t.err }),
            (None, None) => (words::t(words::BENCH_RATE_NOT_CHECKED).to_string(), t.dim),
        };
        let mut clip = p.clone();
        clip.set_clip_rect(main);
        let pane_h = (main.height() * 0.30).clamp(110.0, 200.0);
        let strip_h = 26.0 + (strip_lines.len() + 1) as f32 * 18.0;
        let (head_h, row_h) = (20.0, 20.0);
        let table_top = pane_h + 10.0 + strip_h + 10.0 + head_h;
        let n_rows = cmp.rows.len();
        let content_h = table_top + (n_rows + cmp.sectors.len()) as f32 * row_h + 4.0 + if cmp.sectors.is_empty() { 0.0 } else { head_h };
        let n_head = self.heads().len();
        if let Some(i) = self.focus.checked_sub(n_head) {
            let y = table_top + i as f32 * row_h + if i >= n_rows { head_h } else { 0.0 };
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
        // The speed chart and the line map.
        for i in 0..2 {
            let r = Rect::from_min_size(pos2(main.left() + i as f32 * (half + 12.0), top), vec2(half, pane_h));
            if !r.intersects(main) {
                continue;
            }
            self.panel(&clip, r);
            let mut c = clip.clone();
            c.set_clip_rect(r.intersect(main));
            let title = words::t(if i == 0 { words::BENCH_SPEED } else { words::BENCH_LINE });
            c.text(pos2(r.left() + 8.0, r.top() + 6.0), Align2::LEFT_TOP, title, font(LABEL, 12.0), rgb(t.dim));
            let mut lx = r.right() - 8.0;
            for (name, col) in [(words::BENCH_B, t.lime), (words::BENCH_A, t.dim)] {
                let g = c.layout_no_wrap(words::t(name).into(), font(LABEL, 12.0), rgb(t.ink));
                lx -= g.size().x;
                c.galley(pos2(lx, r.top() + 6.0), g, rgb(t.ink));
                lx -= 22.0;
                c.line_segment([pos2(lx, r.top() + 13.0), pos2(lx + 16.0, r.top() + 13.0)], Stroke::new(3.0, rgb(col)));
                lx -= 10.0;
            }
            if i == 0 {
                let (sa, sb): (Vec<_>, Vec<_>) = (cmp.a.speed.clone(), cmp.b.speed.clone());
                speed_chart(&c, r, &sa, &sb);
                drawn.chart = Some(r.intersect(main));
            } else {
                line_map(&c, r, &cmp.a.line, &cmp.b.line);
                drawn.hulls.push(r.intersect(main));
            }
        }
        // What changed in play, and the frame-rate check.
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
        for (col, text) in &strip_lines {
            c.circle_filled(pos2(strip.left() + 14.0, y + 8.0), 3.0, *col);
            c.text(pos2(strip.left() + 24.0, y), Align2::LEFT_TOP, text, font("body", 13.0), rgb(t.ink));
            y += 18.0;
        }
        c.text(pos2(strip.left() + 8.0, y), Align2::LEFT_TOP, rate_text, font("body", 12.0), rgb(rate_col));
        if strip.intersects(main) {
            drawn.strip = Some(strip.intersect(main));
        }
        // The numbers, then the sectors.
        let ty = sy + strip_h + 10.0;
        let col = |i: usize| main.left() + 8.0 + [0.0, 0.40, 0.60, 0.80][i] * main.width();
        let mut c = clip.clone();
        c.set_clip_rect(main);
        for (i, h) in [String::new(), words::BENCH_A.into(), words::BENCH_B.into(), words::t(words::BENCH_CHANGE).into()]
            .iter()
            .enumerate()
        {
            c.text(pos2(col(i), ty), Align2::LEFT_TOP, h, font(LABEL, 12.0), rgb(t.dim));
        }
        let mut place = |p: &mut Self, k: usize, y: f32, name: &str, r: &ob_studio::bench::Row, drawn: &mut Drawn| {
            let rr = Rect::from_min_size(pos2(main.left(), y), vec2(main.width(), row_h));
            if rr.bottom() < main.top() || rr.top() > main.bottom() {
                return;
            }
            p.row_bar(&c, rr, p.focus == k + n_head, true);
            p.number_cells(&c, col, y + 2.0, name, r);
            drawn.table.push(rr.intersect(main));
        };
        for (i, r) in cmp.rows.iter().enumerate() {
            place(self, i, ty + head_h + i as f32 * row_h, words::t(words::bench_row(r.id)), r, drawn);
        }
        if !cmp.sectors.is_empty() {
            let sy0 = ty + head_h + n_rows as f32 * row_h;
            c.text(pos2(col(0), sy0 + 2.0), Align2::LEFT_TOP, words::t(words::BENCH_SECTORS), font(LABEL, 12.0), rgb(t.dim));
            for (i, s) in cmp.sectors.iter().enumerate() {
                let name = format!("{} {}", words::t(words::BENCH_SECTOR), s.n);
                place(self, n_rows + i, sy0 + head_h + i as f32 * row_h, &name, &s.row(), drawn);
            }
        }
    }
}

/// Where the mod's run file is, by name (the Find view's run choice reads the same list).
pub fn run_path(dir: &Path, name: &str) -> PathBuf {
    library::path(dir, name)
}

/// A folder of its own for one rate check's replays. The check removes it when it ends, so two checks of one program
/// (a second window, a test beside another) must not share one: the first to end would delete the replays the other's
/// game is writing.
pub(crate) fn rate_check_dir() -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("overbright-bench-{}-{n}", std::process::id()))
}

#[cfg(test)]
mod work_dir_tests {
    #[test]
    fn two_rate_checks_of_one_program_get_folders_of_their_own() {
        let (a, b) = (super::rate_check_dir(), super::rate_check_dir());
        assert_ne!(a, b, "a check that ends removes its folder: it must not be the other's");
    }
}
