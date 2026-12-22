//! The Dyno view of the Cars table (docs/modding/studio.md, "Dyno"): one car's torque and power curves over rpm,
//! its gears with their shift points and speeds, the original's values as the base line behind the mod's. A torque
//! point or the redline is dragged on the chart; every value is also a row of the list that takes keys, the pad
//! and typed numbers. Each change is one step of the mod's history (the Data page's `Ask`s). Values stay inside
//! the range the game's own cars use unless the mod turned on "Beyond the original's limits".

use std::sync::Arc;

use egui::{Align2, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2};
use ob_asset_format::records::File;
use ob_studio::data::CellEdit;
use ob_studio::dyno::{Kind, POINTS, Sheet};

use crate::editor::theme::{self, LABEL, SEMI, font, rgb, tokens};

use super::data::Ask;
use super::words;

const ROW_H: f32 = 22.0;
const HANDLE: f32 = 9.0;

/// What the view drew where (the tests' clip check).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    pub chart: Option<Rect>,
    pub handles: Vec<Rect>,
    pub rows: Vec<Rect>,
    pub focus: Option<Rect>,
    pub beyond: Option<Rect>,
    pub test: Option<Rect>,
}

/// The view's state; it lives in the Data page.
#[derive(Debug, Default)]
pub struct State {
    pub on: bool,
    /// The car shown (a record name).
    pub car: Option<String>,
    /// The focused value: a place in [`Sheet::shown`].
    pub focus: usize,
    /// Keys and pad take big steps.
    pub coarse: bool,
    originals: Option<Arc<Vec<Vec<u8>>>>,
    mine: Option<File>,
    pub sheet: Option<Sheet>,
    /// A value being dragged on the chart: the handle and its value in the field's unit.
    preview: Option<(usize, f64)>,
    /// Why a typed value was not taken when another was clicked (the page says it).
    pub refused: Option<String>,
    scroll: f32,
    pub last: Drawn,
}

impl State {
    /// The game's car records and this mod's overlay, again (after every change).
    pub fn feed(&mut self, originals: Option<Arc<Vec<Vec<u8>>>>, mine: File) {
        self.originals = originals;
        self.mine = Some(mine);
        self.rebuild();
    }

    fn rebuild(&mut self) {
        let (Some(o), Some(m)) = (&self.originals, &self.mine) else {
            self.sheet = None;
            return;
        };
        let names = ob_studio::dyno::names(o);
        if self.car.as_ref().is_none_or(|c| !names.contains(c)) {
            self.car = names.first().cloned();
        }
        self.sheet = self.car.as_deref().and_then(|c| Sheet::new(o, m, c));
        let n = self.sheet.as_ref().map_or(0, |s| s.shown().len());
        self.focus = self.focus.min(n.saturating_sub(1));
    }

    /// Opens the view on `car` (a record name).
    pub fn open(&mut self, car: &str) {
        self.on = true;
        self.car = Some(car.to_string());
        self.focus = 0;
        self.rebuild();
    }

    /// The next (`d` = 1) or previous car.
    pub fn step_car(&mut self, d: i32) {
        let Some(o) = &self.originals else { return };
        let names = ob_studio::dyno::names(o);
        if names.is_empty() {
            return;
        }
        let at = self.car.as_ref().and_then(|c| names.iter().position(|n| n == c)).unwrap_or(0) as i32;
        let to = (at + d).rem_euclid(names.len() as i32) as usize;
        self.car = Some(names[to].clone());
        self.preview = None;
        self.rebuild();
    }

    /// Left and right: the value before or after; past the ends, the car before or after.
    pub fn move_focus(&mut self, d: i32) {
        let n = self.sheet.as_ref().map_or(0, |s| s.shown().len()) as i32;
        let to = self.focus as i32 + d;
        if to < 0 || to >= n {
            self.step_car(d);
            self.focus = if d < 0 { self.sheet.as_ref().map_or(0, |s| s.shown().len().saturating_sub(1)) } else { 0 };
        } else {
            self.focus = to as usize;
        }
    }

    /// The handle the focus is on.
    pub fn focused(&self) -> Option<usize> {
        self.sheet.as_ref()?.shown().get(self.focus).copied()
    }

    /// Up (`dir` = 1) and down: one step of the focused value, as an edit; the words say when it is at its limit.
    pub fn nudge(&self, dir: i32) -> Result<Ask, String> {
        let s = self.sheet.as_ref().ok_or_else(|| words::t(words::DYNO_NO_CAR).to_string())?;
        let i = self.focused().ok_or_else(|| words::t(words::DYNO_NO_CAR).to_string())?;
        let e = s.nudge(i, f64::from(dir), self.coarse).ok_or_else(|| words::t(words::DYNO_NO_CAR).to_string())?;
        if same(s, i, &e) {
            return Err(words::t(words::DYNO_AT_LIMIT).to_string());
        }
        Ok(self.ask(i, e))
    }

    /// The text of the focused value, to type over.
    pub fn text_of_focused(&self) -> Option<String> {
        let s = self.sheet.as_ref()?;
        let i = self.focused()?;
        Some(s.shown_value(i, s.current[i]))
    }

    /// The typed text as an edit of the focused value.
    pub fn typed(&self, text: &str) -> Result<Ask, String> {
        let s = self.sheet.as_ref().ok_or_else(|| words::t(words::DYNO_NO_CAR).to_string())?;
        let i = self.focused().ok_or_else(|| words::t(words::DYNO_NO_CAR).to_string())?;
        let e = s.typed(i, text)?;
        Ok(self.ask(i, e))
    }

    fn ask(&self, i: usize, e: CellEdit) -> Ask {
        let s = self.sheet.as_ref().expect("a sheet");
        let label = format!("{} {} {}", s.name, s.handles[i].label, e.text);
        Ask::Dyno { edits: vec![e], label }
    }

    /// Draws the view in `r`; what it asks. `editing` is the page's text being typed over the focused value.
    pub fn draw(&mut self, ui: &mut egui::Ui, r: Rect, focused: bool, editing: &mut Option<String>) -> Option<Ask> {
        let t = tokens();
        let p = ui.painter().clone();
        let mut drawn = Drawn::default();
        let mut ask = None;
        let Some(s) = self.sheet.clone() else {
            p.text(r.left_top(), Align2::LEFT_TOP, words::t(words::DYNO_NO_CAR), font("body", 15.0), rgb(t.dim));
            self.last = drawn;
            return None;
        };
        // The line over the chart: the car (◀ ▶ step through the cars) and the curves' peaks.
        let head = Rect::from_min_size(r.min, vec2(r.width(), 26.0));
        let mut x = head.left();
        for (label, d, tip) in [("<", -1, words::DYNO_PREVIOUS_CAR), (">", 1, words::DYNO_NEXT_CAR)] {
            let b = Rect::from_min_size(pos2(x, head.top()), vec2(28.0, 24.0));
            if ui.put(b, super::changes::small_button(label, false)).on_hover_text(words::t(tip)).clicked() {
                self.step_car(d);
                ask = Some(Ask::Moved);
            }
            x = b.right() + 4.0;
            if d == -1 {
                let g = p.layout_no_wrap(s.name.clone(), font(SEMI, 18.0), rgb(t.lime));
                let w = g.size().x.max(90.0);
                p.galley(pos2(x + 4.0, head.center().y - g.size().y / 2.0), g, rgb(t.lime));
                x += w + 12.0;
            }
        }
        let ((tr, tn), (pr, pp)) = s.peaks(false);
        let ((_, on), (_, op)) = s.peaks(true);
        let peaks = format!(
            "{} {tn:.0} N m @ {tr:.0} rpm ({}) · {} {pp:.0} hp @ {pr:.0} rpm ({})",
            words::t(words::DYNO_TORQUE),
            words::dyno_was(&format!("{on:.0}")),
            words::t(words::DYNO_POWER),
            words::dyno_was(&format!("{op:.0}")),
        );
        let mut clip = p.clone();
        clip.set_clip_rect(Rect::from_min_max(pos2(x, head.top()), head.max));
        clip.text(pos2(x, head.center().y), Align2::LEFT_CENTER, peaks, font("body", 13.0), rgb(t.dim));
        // The line under: Beyond the original's limits, the test drive.
        let foot = Rect::from_min_max(pos2(r.left(), r.bottom() - 26.0), r.max);
        let tw = p.layout_no_wrap(words::t(words::DYNO_TEST).into(), font(LABEL, 14.0), rgb(t.ink)).size().x + 24.0;
        let test = Rect::from_min_size(pos2(foot.right() - tw, foot.top() + 2.0), vec2(tw, 22.0));
        if ui
            .put(test, super::changes::small_button(words::t(words::DYNO_TEST), false))
            .on_hover_text(words::t(words::DYNO_TEST_HELP))
            .clicked()
        {
            ask = Some(Ask::TestDrive);
        }
        drawn.test = Some(test);
        let bw =
            p.layout_no_wrap(
                words::t(words::DYNO_BEYOND_IS_OFF).to_string(),
                font(LABEL, 14.0),
                rgb(t.ink),
            )
            .size()
            .x + 30.0;
        let beyond = Rect::from_min_size(pos2(foot.left(), foot.top() + 2.0), vec2(bw, 22.0));
        let mark = words::t(if s.beyond { words::DYNO_BEYOND_IS_ON } else { words::DYNO_BEYOND_IS_OFF });
        if ui
            .put(beyond, super::changes::small_button(&mark, s.beyond))
            .on_hover_text(words::t(words::DYNO_BEYOND_HELP))
            .clicked()
        {
            ask = Some(Ask::Beyond(!s.beyond));
        }
        drawn.beyond = Some(beyond);
        if s.beyond {
            let mut c = p.clone();
            c.set_clip_rect(Rect::from_min_max(
                pos2(beyond.right() + 10.0, foot.top()),
                pos2(test.left() - 8.0, foot.bottom()),
            ));
            c.text(
                pos2(beyond.right() + 12.0, foot.center().y),
                Align2::LEFT_CENTER,
                words::t(words::DYNO_BEYOND_ON),
                font(SEMI, 13.0),
                rgb(t.warn),
            );
        }
        // The body: the chart and the list side by side, or one over the other in a narrow window.
        let body = Rect::from_min_max(pos2(r.left(), head.bottom() + 4.0), pos2(r.right(), foot.top() - 4.0));
        let wide = body.width() >= 720.0;
        let (chart, list) = if wide {
            let w = (body.width() * 0.58).floor();
            (
                Rect::from_min_size(body.min, vec2(w, body.height())),
                Rect::from_min_max(pos2(body.left() + w + 12.0, body.top()), body.max),
            )
        } else {
            let h = (body.height() * 0.5).floor();
            (
                Rect::from_min_size(body.min, vec2(body.width(), h)),
                Rect::from_min_max(pos2(body.left(), body.top() + h + 6.0), body.max),
            )
        };
        if let Some(a) = self.draw_chart(ui, chart, &s, focused, &mut drawn) {
            ask = Some(a);
        }
        ask = self.draw_list(ui, list, &s, focused, editing, &mut drawn).or(ask);
        self.last = drawn;
        ask
    }

    fn draw_chart(&mut self, ui: &mut egui::Ui, r: Rect, s: &Sheet, focused: bool, drawn: &mut Drawn) -> Option<Ask> {
        let t = tokens();
        let p = ui.painter().clone();
        let mut ask = None;
        drawn.chart = Some(r);
        p.rect_filled(r, 6.0, theme::over(t.panel, t.slab.over(t.page)));
        let c = Rect::from_min_max(pos2(r.left() + 52.0, r.top() + 24.0), pos2(r.right() - 48.0, r.bottom() - 30.0));
        if c.width() < 60.0 || c.height() < 40.0 {
            return None;
        }
        let mut clip = p.clone();
        clip.set_clip_rect(r);
        let (idle, red, max) = s.rpm(false);
        let (_, red0, max0) = s.rpm(true);
        let xmax = ((max.max(max0).max(red).max(red0) / 1000.0).ceil() * 1000.0).max(1000.0);
        let tix: Vec<usize> = (0..POINTS).collect();
        // The scale: the largest the allowed range or the curves reach.
        let mut ymax = 100.0_f64;
        for &i in &tix {
            ymax = ymax.max(s.limits[i].1 * 1000.0).max(s.current[i] * 1000.0).max(s.original[i] * 1000.0);
        }
        let ymax = (ymax * 1.06 / 50.0).ceil() * 50.0;
        let pmax = {
            let a = s.peaks(false).1.1.max(s.peaks(true).1.1);
            let hi = (s.range(POINTS - 1).1 * 1000.0).max(1.0);
            let _ = hi;
            ((a * 1.15 / 50.0).ceil() * 50.0).max(50.0)
        };
        let px = |rpm: f64| c.left() + (rpm / xmax) as f32 * c.width();
        let py = |nm: f64| c.bottom() - (nm / ymax) as f32 * c.height();
        let pq = |hp: f64| c.bottom() - (hp / pmax) as f32 * c.height();
        // The grid and its labels: rpm below, N m at the left, hp at the right.
        let faint = Stroke::new(1.0, rgb(t.dim).gamma_multiply(0.25));
        for k in 0..=4 {
            let y = c.bottom() - c.height() * k as f32 / 4.0;
            clip.line_segment([pos2(c.left(), y), pos2(c.right(), y)], faint);
            clip.text(
                pos2(c.left() - 6.0, y),
                Align2::RIGHT_CENTER,
                format!("{:.0}", ymax * k as f64 / 4.0),
                font("body", 12.0),
                rgb(t.dim),
            );
            clip.text(
                pos2(c.right() + 6.0, y),
                Align2::LEFT_CENTER,
                format!("{:.0}", pmax * k as f64 / 4.0),
                font("body", 12.0),
                rgb(t.info),
            );
        }
        let step = if xmax > 9000.0 { 2000.0 } else { 1000.0 };
        let mut v = 0.0;
        while v <= xmax + 0.1 {
            let x = px(v);
            clip.line_segment([pos2(x, c.top()), pos2(x, c.bottom())], faint);
            clip.text(pos2(x, c.bottom() + 4.0), Align2::CENTER_TOP, format!("{v:.0}"), font("body", 12.0), rgb(t.dim));
            v += step;
        }
        clip.text(
            pos2(c.left() - 6.0, c.top() - 14.0),
            Align2::RIGHT_CENTER,
            words::t(words::DYNO_NM),
            font("body", 12.0),
            rgb(t.dim),
        );
        clip.text(pos2(c.right() + 6.0, c.top() - 14.0), Align2::LEFT_CENTER, "hp", font("body", 12.0), rgb(t.info));
        clip.text(pos2(c.right(), c.bottom() + 16.0), Align2::RIGHT_TOP, "rpm", font("body", 12.0), rgb(t.dim));
        // The range the game's own cars use at each point, as a band behind the curve.
        if !s.beyond {
            for w in tix.windows(2) {
                let xs = |i: usize| px(idle + (max - idle) * i as f64 / (POINTS - 1) as f64);
                let q = [
                    pos2(xs(w[0]), py(s.limits[w[0]].1 * 1000.0)),
                    pos2(xs(w[1]), py(s.limits[w[1]].1 * 1000.0)),
                    pos2(xs(w[1]), py(s.limits[w[1]].0 * 1000.0)),
                    pos2(xs(w[0]), py(s.limits[w[0]].0 * 1000.0)),
                ];
                clip.add(Shape::convex_polygon(q.to_vec(), rgb(t.lime).gamma_multiply(0.08), Stroke::NONE));
            }
        }
        // The curves: the original's as the base line, then the mod's.
        let line = |original: bool, power: bool| -> Vec<Pos2> {
            s.curve(60, original)
                .into_iter()
                .map(|(rpm, nm, hp)| pos2(px(rpm), if power { pq(hp) } else { py(nm) }))
                .collect()
        };
        let dim = Stroke::new(1.5, rgb(t.dim).gamma_multiply(0.8));
        clip.add(Shape::dashed_line(&line(true, true), Stroke::new(1.5, rgb(t.info).gamma_multiply(0.45)), 5.0, 4.0));
        clip.add(Shape::line(line(true, false), dim));
        clip.add(Shape::line(line(false, true), Stroke::new(2.0, rgb(t.info))));
        // The redline: the shift-up point sits 100 rpm under it. Dragged sideways.
        let ri = s.index("engine.redline_rpm").unwrap_or(0);
        let red_now = match self.preview {
            Some((i, v)) if i == ri => v,
            _ => red,
        };
        let rx = px(red_now);
        clip.line_segment(
            [pos2(px(red0), c.top()), pos2(px(red0), c.bottom())],
            Stroke::new(1.0, rgb(t.dim).gamma_multiply(0.6)),
        );
        clip.line_segment([pos2(rx, c.top()), pos2(rx, c.bottom())], Stroke::new(1.5, rgb(t.warn)));
        clip.text(
            pos2(rx + 4.0, c.top() + 2.0),
            Align2::LEFT_TOP,
            format!("{} {:.0}", words::t(words::DYNO_SHIFT), red_now - 100.0),
            font("body", 12.0),
            rgb(t.warn),
        );
        let grab = Rect::from_center_size(pos2(rx, c.center().y), vec2(14.0, c.height()));
        let resp = ui.interact(grab, egui::Id::new("dyno-redline"), Sense::click_and_drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if resp.drag_started() || resp.clicked() {
            self.focus = s.shown().iter().position(|&h| h == ri).unwrap_or(self.focus);
        }
        if resp.dragged()
            && let Some(m) = resp.interact_pointer_pos()
        {
            let rpm = ((m.x - c.left()) / c.width()) as f64 * xmax;
            self.preview = Some((ri, s.clamp(ri, (rpm / 10.0).round() * 10.0)));
        }
        if resp.drag_stopped()
            && let Some((i, v)) = self.preview.take()
            && let Some(e) = s.set_value(i, v)
            && !same(s, i, &e)
        {
            ask = Some(self.ask(i, e));
        }
        // The mod's torque curve on top, with a handle at each point.
        let pts: Vec<Pos2> = (0..POINTS)
            .map(|i| {
                let v = match self.preview {
                    Some((h, v)) if h == i => v,
                    _ => s.current[i],
                };
                pos2(px(idle + (max - idle) * i as f64 / (POINTS - 1) as f64), py(v * 1000.0))
            })
            .collect();
        clip.add(Shape::line(pts.clone(), Stroke::new(2.5, rgb(t.lime))));
        let focus_handle = self.focused();
        for (i, at) in pts.iter().enumerate() {
            let hit = Rect::from_center_size(*at, vec2(HANDLE * 2.4, HANDLE * 2.4));
            let resp = ui.interact(hit, egui::Id::new(("dyno-point", i)), Sense::click_and_drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
            if resp.drag_started() || resp.clicked() {
                self.focus = s.shown().iter().position(|&h| h == i).unwrap_or(self.focus);
            }
            if resp.dragged()
                && let Some(m) = resp.interact_pointer_pos()
            {
                let nm = ((c.bottom() - m.y) / c.height()) as f64 * ymax;
                self.preview = Some((i, s.clamp(i, nm.min(ymax) / 1000.0)));
            }
            if resp.drag_stopped()
                && let Some((h, v)) = self.preview.take()
                && let Some(e) = s.set_value(h, v)
                && !same(s, h, &e)
            {
                ask = Some(self.ask(h, e));
            }
            let on = focus_handle == Some(i);
            let pinned = {
                let (lo, hi) = s.range(i);
                let v = self.preview.filter(|(h, _)| *h == i).map_or(s.current[i], |p| p.1);
                !s.beyond && (v <= lo + 1e-9 || v >= hi - 1e-9) && self.preview.is_some_and(|(h, _)| h == i)
            };
            clip.circle_filled(*at, HANDLE * 0.62, rgb(if pinned { t.warn } else { t.lime }));
            clip.circle_stroke(*at, HANDLE * 0.62, Stroke::new(1.5, rgb(t.page)));
            if on && focused {
                clip.circle_stroke(*at, HANDLE, Stroke::new(2.0, rgb(t.lime)));
                drawn.focus = Some(hit);
            } else if on {
                clip.circle_stroke(*at, HANDLE, Stroke::new(1.0, rgb(t.dim)));
            }
            drawn.handles.push(hit);
        }
        // The key: what the lines are.
        let key_y = c.bottom() + 16.0;
        let mut kx = c.left();
        for (label, col, dash) in [
            (words::t(words::DYNO_TORQUE), t.lime, false),
            (words::t(words::DYNO_POWER), t.info, false),
            (words::t(words::ORIGINAL), t.dim, true),
        ] {
            clip.line_segment([pos2(kx, key_y + 7.0), pos2(kx + 18.0, key_y + 7.0)], Stroke::new(2.0, rgb(col)));
            let g = clip.layout_no_wrap(label.into(), font("body", 12.0), rgb(t.dim));
            let w = g.size().x;
            clip.galley(pos2(kx + 24.0, key_y), g, rgb(t.dim));
            kx += 24.0 + w + 14.0;
            let _ = dash;
        }
        ask
    }

    fn draw_list(
        &mut self,
        ui: &mut egui::Ui,
        r: Rect,
        s: &Sheet,
        focused: bool,
        editing: &mut Option<String>,
        drawn: &mut Drawn,
    ) -> Option<Ask> {
        let mut typed_ask = None;
        let t = tokens();
        let p = ui.painter().clone();
        let shown = s.shown();
        // The last line: the focused value's range, or the keys.
        let detail = Rect::from_min_max(pos2(r.left(), r.bottom() - 20.0), r.max);
        let rows = Rect::from_min_max(r.min, pos2(r.right(), detail.top() - 2.0));
        let total = shown.len() as f32 * ROW_H;
        if ui.rect_contains_pointer(rows) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        if self.focus < shown.len() {
            let (a, b) = (self.focus as f32 * ROW_H, (self.focus + 1) as f32 * ROW_H);
            if b - self.scroll > rows.height() {
                self.scroll = b - rows.height();
            }
            if a < self.scroll {
                self.scroll = a;
            }
        }
        self.scroll = self.scroll.clamp(0.0, (total - rows.height()).max(0.0));
        let mut clip = p.clone();
        clip.set_clip_rect(rows);
        if total > rows.height() {
            let thumb_h = (rows.height() * rows.height() / total).max(24.0);
            let room = (rows.height() - thumb_h).max(1.0);
            let at = rows.top() + self.scroll / (total - rows.height()) * room;
            let thumb = Rect::from_min_size(pos2(rows.right() - 6.0, at), vec2(4.0, thumb_h));
            p.rect_filled(thumb, 2.0, rgb(t.dim).gamma_multiply(0.6));
        }
        let wl = (rows.width() * 0.34).max(70.0);
        let wv = (rows.width() * 0.24).max(60.0);
        let ww = (rows.width() * 0.2).max(50.0);
        for (k, &i) in shown.iter().enumerate() {
            let y = rows.top() + k as f32 * ROW_H - self.scroll;
            let line = Rect::from_min_size(pos2(rows.left(), y), vec2(rows.width(), ROW_H));
            if line.bottom() < rows.top() || line.top() > rows.bottom() {
                continue;
            }
            let h = &s.handles[i];
            let on = k == self.focus;
            if k % 2 == 1 {
                clip.rect_filled(line, 0.0, theme::over(t.panel, t.slab.over(t.page)).gamma_multiply(0.5));
            }
            let cur = match self.preview {
                Some((pi, v)) if pi == i => v,
                _ => s.current[i],
            };
            let changed = (s.current[i] - s.original[i]).abs() > 1e-9;
            let out = s.beyond_range(i);
            let mut cc = clip.clone();
            cc.set_clip_rect(line.intersect(rows));
            if changed {
                super::draw::source_mark(
                    &cc,
                    pos2(line.left() + 8.0, line.center().y),
                    6.0,
                    super::draw::Source::Yours,
                );
            }
            cc.text(
                pos2(line.left() + 18.0, line.center().y),
                Align2::LEFT_CENTER,
                &h.label,
                font(LABEL, 14.0),
                rgb(t.ink),
            );
            let vr = Rect::from_min_size(pos2(line.left() + wl, y), vec2(wv, ROW_H));
            if on && editing.is_some() {
                let mut text = editing.clone().unwrap_or_default();
                let resp =
                    ui.put(vr.shrink2(vec2(2.0, 1.0)), egui::TextEdit::singleline(&mut text).font(font("body", 14.0)));
                resp.request_focus();
                *editing = Some(text);
            } else {
                let unit = if h.unit.is_empty() { String::new() } else { format!(" {}", h.unit) };
                cc.text(
                    pos2(vr.left() + 4.0, line.center().y),
                    Align2::LEFT_CENTER,
                    format!("{}{unit}", s.shown_value(i, cur)),
                    font(SEMI, 14.0),
                    rgb(if out { t.warn } else { t.ink }),
                );
            }
            if changed {
                cc.text(
                    pos2(line.left() + wl + wv, line.center().y),
                    Align2::LEFT_CENTER,
                    words::dyno_was(&s.shown_value(i, s.original[i])),
                    font("body", 12.0),
                    rgb(t.dim),
                );
            }
            if let Kind::Ratio(g) = h.kind {
                let up = s.shift_rpm(g, false);
                let at = line.left() + wl + wv + ww;
                let mph = s.speed_mph(g, up, false);
                let text = if line.right() - at > 120.0 {
                    format!("{up:.0} rpm · {mph:.0} mph")
                } else {
                    format!("{mph:.0} mph")
                };
                cc.text(pos2(at, line.center().y), Align2::LEFT_CENTER, text, font("body", 12.0), rgb(t.dim));
            }
            let resp = ui.interact(line.intersect(rows), egui::Id::new(("dyno-row", i)), Sense::click());
            if resp.clicked() {
                // What is typed over another value is kept as Enter keeps it; a refused one stays open.
                let kept = editing.as_ref().map(|text| self.typed(text));
                match kept {
                    Some(Err(e)) => self.refused = Some(e),
                    kept => {
                        *editing = None;
                        self.focus = k;
                        if let Some(Ok(a)) = kept {
                            typed_ask = Some(a);
                        } else if resp.double_clicked() {
                            *editing = self.text_of_focused();
                        }
                    }
                }
            }
            if on && focused {
                clip.rect_stroke(line.shrink(1.0), 4.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Inside);
                drawn.focus = Some(line);
            }
            drawn.rows.push(line);
        }
        let mut dc = p.clone();
        dc.set_clip_rect(detail);
        let text = match self.focused() {
            Some(i) => {
                let h = &s.handles[i];
                let (lo, hi) = s.range(i);
                words::dyno_range(&s.shown_value(i, lo), &s.shown_value(i, hi), h.unit)
            }
            None => String::new(),
        };
        dc.text(detail.left_center(), Align2::LEFT_CENTER, text, font("body", 12.0), rgb(t.dim));
        typed_ask
    }
}

/// Whether the edit leaves handle `i` at its value.
fn same(s: &Sheet, i: usize, e: &CellEdit) -> bool {
    let Some(f) = ob_asset_format::records::field(ob_asset_format::records::CAR, e.field) else { return false };
    let cur = ob_asset_format::records::text_of(f, s.current[i]);
    cur == e.text
}

#[cfg(test)]
#[path = "dyno_tests.rs"]
mod tests;
