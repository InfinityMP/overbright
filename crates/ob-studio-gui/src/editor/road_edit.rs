//! Editing the region's roads and their lanes in the World view (docs/modding/map-editor.md "Roads and lanes"): with
//! the layer on (View ▸ Edit roads, the tree's Roads branch, the Roads section of the Properties column) every road is
//! drawn over the view; a click selects one, its points are dragged, and the panel has its lanes, widths and joins.
//!
//! Every change is one [`Op`] and so one undo step; a drag shows at once and makes its step on release. What is drawn
//! is the network as the game will read it ([`ob_studio::roads::View`]), so a join that does not hold or a road nothing
//! leads to shows here as it will be.

use egui::{Color32, Pos2, Rect, RichText, Ui};
use glam::{Vec2, Vec3};

use super::app::{Overlay, flying, pointer_taken};
use super::collision::Proj;
use super::lamps::{dim, finished, ground_at, heading};
use super::overlay::{colour as mark, label2d, line2d, marker2d};
use super::state::{EditorState, Focus, Mode};
use super::undo::run;
use ob_formats::formats::route_edit::{
    Lanes, MAX_SPEED, MAX_WIDTH, MIN_SPEED, MIN_WIDTH, NEW_WIDTH, PointKey, RoadEdit, RoadKey, RoadPoint, nearest,
};
use ob_look::theme::THEME_A;
use ob_map::tools::map::ops::{Op, RoadEnd, road_name, road_point_name};
use ob_map::tools::map::roads::{RoadChange, of_region};
use ob_studio::roads::{Road, View};

/// How near (screen points) a click must be to a point or a road to pick it.
const POINT_PX: f32 = 11.0;
const ROAD_PX: f32 = 14.0;
/// A new road's first or last point this near another road's middle is joined to it, metres.
const JOIN_NEAR: f32 = 12.0;
/// Roads further than this from the 3D camera are not drawn, metres.
const DRAWN: f32 = 700.0;
/// The pointer must move this far (screen points) before a press on a point is a drag.
const DRAG_PX: f32 = 4.0;

/// What the next clicks in the view do.
#[derive(Clone, Debug, PartialEq)]
pub enum Tool {
    /// Put down the points of a new road.
    Road { points: Vec<Vec3> },
    /// Put a point into the selected road.
    Point,
    /// Join the selected road to the one clicked.
    Join,
}

/// A point of the selected road on its way.
#[derive(Clone, Debug)]
struct Drag {
    point: PointKey,
    press: Pos2,
    from: Vec3,
    at: Vec3,
    moved: bool,
}

/// What only the window knows about road editing.
#[derive(Default)]
pub struct RoadUi {
    /// The roads are drawn and take clicks.
    pub on: bool,
    pub selected: Option<RoadKey>,
    /// The selected point of the selected road.
    pub point: Option<PointKey>,
    pub armed: Option<Tool>,
    drag: Option<Drag>,
    /// The panel's lanes and widths while a value is dragged or typed.
    draft: Option<(Lanes, [f32; 2])>,
    /// The road edits the window's road networks were read with ([`sync`]).
    seen: Vec<RoadChange>,
    /// Counts up whenever they are read again.
    pub generation: u32,
    /// Where the panel's controls were drawn last. The tests read them.
    pub widgets: Vec<(String, Rect)>,
}

impl RoadUi {
    /// A point or a value is on its way and not yet a step.
    pub fn dragging(&self) -> bool {
        self.drag.is_some() || self.draft.is_some()
    }

    fn select(&mut self, road: Option<RoadKey>, point: Option<PointKey>) {
        self.draft = None;
        self.drag = None;
        (self.selected, self.point) = (road, point);
    }
}

/// After the mod changed: the road networks the window holds are read again with its road edits in them, and a road or
/// point that is gone is let go of.
pub fn sync(s: &mut EditorState) {
    if s.road_edit.seen != s.session.map.roads {
        s.road_edit.seen = s.session.map.roads.clone();
        s.road_edit.generation += 1;
        s.assets.set_roads(ob_studio::roads::network(&s.session.map));
        s.nets.clear();
    }
    let Some(key) = s.road_edit.selected.clone() else { return };
    let view = s.session.road_view();
    let gone = match &key {
        RoadKey::Original(id) => view.gone.iter().any(|g| g.0 == *id),
        RoadKey::Added(_) => false,
    };
    match view.road(&key) {
        Some(r) => {
            if s.road_edit.point.as_ref().is_some_and(|p| r.point(p).is_none()) {
                s.road_edit.point = None;
            }
        }
        None if gone => s.road_edit.point = None,
        None => s.road_edit.select(None, None),
    }
}

/// Run a road operation and select the road it made or changed.
fn act(s: &mut EditorState, op: Op) -> bool {
    match run(s, op) {
        Ok(c) => {
            if let Some(road) = c.road
                && s.road_edit.selected.as_ref() != Some(&road)
            {
                s.road_edit.select(Some(road), None);
            }
            s.road_edit.draft = None;
            true
        }
        Err(_) => false,
    }
}

/// The road within [`JOIN_NEAR`] of `p`, for a new road's end.
fn road_at(view: &View, p: Vec3) -> Option<RoadKey> {
    view.nearest(p.truncate(), JOIN_NEAR).map(|(r, _)| r.key.clone())
}

/// Make the road of `points` (one undo step): each end on another road is joined to it.
pub fn add_road(s: &mut EditorState, points: &[Vec3]) -> bool {
    let view = s.session.road_view();
    let end = |p: Option<&Vec3>| p.and_then(|p| road_at(&view, *p));
    let op = Op::PutRoad {
        id: None,
        points: Some(points.iter().map(|p| RoadPoint { position: p.to_array(), width: [NEW_WIDTH; 2] }).collect()),
        lanes: None,
        start: end(points.first()),
        end: end(points.last()),
    };
    act(s, op)
}

/// The armed tool takes the ground point `g` under a click.
fn click_tool(s: &mut EditorState, tool: Tool, g: Vec3) {
    match tool {
        Tool::Road { mut points } => {
            // A click on the last point ends the road, as Enter does.
            if points.len() >= 2 && points.last().is_some_and(|l| l.distance(g) < 2.0) {
                finish(s);
                return;
            }
            if points.last().is_none_or(|l| l.distance(g) >= 2.0) {
                points.push(g);
            }
            s.road_edit.armed = Some(Tool::Road { points });
        }
        Tool::Point => {
            let Some(road) = s.road_edit.selected.clone() else { return };
            let view = s.session.road_view();
            if let Some(after) = view.road(&road).and_then(|r| piece_under(r, g.truncate()))
                && act(s, Op::InsertRoadPoint { road, after, position: Some(g.to_array()) })
            {
                s.road_edit.armed = None;
            }
        }
        Tool::Join => {
            let Some(a) = s.road_edit.selected.clone() else { return };
            let view = s.session.road_view();
            let other = view
                .roads
                .iter()
                .filter(|r| r.key != a)
                .filter_map(|r| nearest(&r.line(), g.truncate()).map(|n| (n.2, r)))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, b)) = other else { return };
            let at = meeting(view.road(&a), b, g.truncate());
            let b = b.key.clone();
            if act(s, Op::JoinRoads { a: a.clone(), b, at: at.to_array() }) {
                s.road_edit.select(Some(a), None);
                s.road_edit.armed = None;
            }
        }
    }
}

/// Where roads `a` and `b` meet nearest the click `p`: an end of either on the other, else the click.
fn meeting(a: Option<&Road>, b: &Road, p: Vec2) -> Vec2 {
    let Some(a) = a else { return p };
    let (la, lb) = (a.line(), b.line());
    let ends = |from: &[Vec2], to: &[Vec2]| -> Vec<Vec2> {
        [from.first(), from.last()]
            .into_iter()
            .flatten()
            .copied()
            .filter(|e| nearest(to, *e).is_some_and(|n| n.2 <= JOIN_NEAR))
            .collect()
    };
    let mut at = Vec::new();
    for (r, from, to) in [(a, &la, &lb), (b, &lb, &la)] {
        if matches!(r.key, RoadKey::Added(_)) {
            at.extend(ends(from, to));
        }
    }
    at.into_iter().min_by(|x, y| x.distance(p).total_cmp(&y.distance(p))).unwrap_or(p)
}

/// The point of `r` after which a new point near `p` goes.
fn piece_under(r: &Road, p: Vec2) -> Option<PointKey> {
    let (k, ..) = nearest(&r.line(), p)?;
    // The places the engine put in are no points of their own: the last real one before.
    let k = k.min(r.points.len().saturating_sub(2));
    r.points[..=k].iter().rev().find_map(|p| p.key.clone())
}

/// End the armed tool: a new road with its points is made.
pub fn finish(s: &mut EditorState) {
    let Some(Tool::Road { points }) = s.road_edit.armed.clone() else { return };
    if points.len() < 2 {
        s.status = "A road needs two points".into();
        return;
    }
    if add_road(s, &points) {
        s.road_edit.armed = None;
    }
}

/// Esc: one level back (a drag, the last point of a new road, the tool, the point, the road).
pub fn step_back(s: &mut EditorState) -> bool {
    let u = &mut s.road_edit;
    if u.drag.take().is_some() || u.draft.take().is_some() {
        return true;
    }
    match &mut u.armed {
        Some(Tool::Road { points }) if !points.is_empty() => {
            points.pop();
            return true;
        }
        Some(_) => {
            u.armed = None;
            return true;
        }
        None => {}
    }
    u.point.take().is_some() || u.selected.take().is_some()
}

/// Del: the selected point, else the selected road.
pub fn remove_selected(s: &mut EditorState) {
    let Some(road) = s.road_edit.selected.clone() else { return };
    match s.road_edit.point.take() {
        Some(point) => {
            act(s, Op::DeleteRoadPoint { road, point });
        }
        None => {
            act(s, Op::DeleteRoad { road });
        }
    }
    sync(s);
}

/// Arm the new-road tool (Edit ▸ Add road).
pub fn arm_road(s: &mut EditorState) {
    s.road_edit.on = true;
    s.road_edit.select(None, None);
    s.road_edit.armed = Some(Tool::Road { points: Vec::new() });
    (s.draw, s.wall) = (None, None);
    s.selection.clear();
    s.lamps.selected = None;
    s.lamps.armed = false;
}

/// Select a road and show the layer.
pub fn select(s: &mut EditorState, road: RoadKey, point: Option<PointKey>) {
    s.road_edit.on = true;
    s.road_edit.armed = None;
    s.road_edit.select(Some(road), point);
    s.mode = Mode::Props;
    s.selection.clear();
    s.lamps.selected = None;
    s.wall = None;
}

/// Select the road a key of the Changes page names (`469`, `<mod>:<id>` of a road, an inserted point or a join), and
/// take the view there.
pub fn go(s: &mut EditorState, item: &str) -> bool {
    let edits = of_region(&s.session.map.roads, &s.session.region);
    let (road, point) = match item.split_once(':') {
        None => (item.parse::<RoadKey>().ok(), None),
        Some((_, id)) => match edits.iter().find(|e| e.id() == Some(id)) {
            Some(RoadEdit::Insert { road, .. }) => (Some(RoadKey::Original(*road)), Some(PointKey::Added(id.into()))),
            Some(RoadEdit::Join { a, .. }) => (Some(a.clone()), None),
            Some(_) => (Some(RoadKey::Added(id.into())), None),
            None => (None, None),
        },
    };
    let view = s.session.road_view();
    let Some(road) = road else { return false };
    let at = match (view.road(&road), view.gone.iter().find(|g| RoadKey::Original(g.0) == road)) {
        (Some(r), _) => {
            let first_edit = edits.iter().find_map(|e| match e {
                RoadEdit::Point { road: n, at, .. } if RoadKey::Original(*n) == road => Some(Vec2::from_array(*at)),
                _ => None,
            });
            point
                .as_ref()
                .and_then(|p| r.point(p))
                .map(|p| p.position.truncate())
                .or(first_edit)
                .or_else(|| r.line().get(r.points.len() / 2).copied())
        }
        (None, Some(g)) => g.1.get(g.1.len() / 2).copied(),
        (None, None) => return false,
    };
    select(s, road, point);
    if let Some(at) = at {
        s.goal = Some(super::views::Goal::At(at));
    }
    true
}

/// Select the road of a Problems or Validation entry about the roads (by its words).
pub fn show_problem(s: &mut EditorState, text: &str) {
    let view = s.session.road_view();
    let named = view.problems.iter().find(|p| p.text == text).map(|p| p.road.clone());
    // The ground check is made of the view's roads, not among its problems: it begins with the road's name.
    let named = named.or_else(|| {
        view.roads
            .iter()
            .filter(|r| r.edited)
            .find(|r| text.strip_prefix(&road_name(&r.key)).is_some_and(|t| t.starts_with(':')))
            .map(|r| r.key.clone())
    });
    if let Some(road) = named.filter(|r| view.road(r).is_some()) {
        select(s, road, None);
    }
}

fn line(proj: &Proj, painter: &egui::Painter, pts: &[Vec3], col: Color32, width: f32) {
    match proj {
        Proj::Camera(cam, rect) => super::overlay::Overlay::new(painter, cam, *rect).polyline(pts, false, col, width),
        Proj::Top(..) => {
            for w in pts.windows(2) {
                if let (Some(a), Some(b)) = (proj.at(w[0]), proj.at(w[1])) {
                    line2d(painter, a, b, col, width);
                }
            }
        }
    }
}

/// The points of `r` as they are shown: with the drag in progress.
fn shown(r: &Road, drag: Option<&Drag>) -> Vec<Vec3> {
    r.points
        .iter()
        .map(|p| match drag {
            Some(d) if p.key.as_ref() == Some(&d.point) => d.at,
            _ => p.position,
        })
        .collect()
}

/// `pts` moved `by` metres to the right of the way they run.
fn beside(pts: &[Vec3], by: impl Fn(usize) -> f32) -> Vec<Vec3> {
    (0..pts.len())
        .map(|k| {
            let d = (pts[(k + 1).min(pts.len() - 1)] - pts[k.saturating_sub(1)]).truncate().normalize_or_zero();
            pts[k] + Vec3::new(d.y, -d.x, 0.0) * by(k)
        })
        .collect()
}

/// The edges, lanes and points of the selected road.
fn draw_selected(u: &RoadUi, r: &Road, proj: &Proj, painter: &egui::Painter) {
    let pts = shown(r, u.drag.as_ref());
    let (lanes, half) = match &u.draft {
        Some((l, w)) => (l, Some(*w)),
        None => (&r.lanes, None),
    };
    let width = |k: usize, side: usize| {
        let own = u.point.is_none() || r.points[k].key == u.point;
        half.filter(|_| own).map_or(r.points[k].width[side], |w| w[side])
    };
    line(proj, painter, &beside(&pts, |k| -width(k, 0)), mark::DIM, 1.0);
    line(proj, painter, &beside(&pts, |k| width(k, 1)), mark::DIM, 1.0);
    for (list, way) in [(&lanes.forward, 1.0f32), (&lanes.backward, -1.0)] {
        for &o in list {
            let l = beside(&pts, |_| o);
            line(proj, painter, &l, mark::INK.gamma_multiply(0.75), 1.0);
            // An arrow every few points says which way the lane is driven.
            for k in (0..l.len().saturating_sub(1)).step_by(3) {
                let (a, b) = (l[k], l[k + 1]);
                let mid = a.lerp(b, 0.5);
                let d = (b - a).normalize_or_zero() * way;
                let side = Vec3::new(d.y, -d.x, 0.0);
                line(
                    proj,
                    painter,
                    &[mid - d * 1.2 + side * 0.8, mid + d * 1.2, mid - d * 1.2 - side * 0.8],
                    mark::INK,
                    1.5,
                );
            }
        }
    }
    line(proj, painter, &pts, mark::SELECT, 3.0);
    for (k, p) in r.points.iter().enumerate() {
        let (Some(key), Some(at)) = (&p.key, proj.at(pts[k])) else { continue };
        let chosen = u.point.as_ref() == Some(key);
        marker2d(
            painter,
            at,
            if chosen { 7.0 } else { 4.5 },
            if chosen { mark::SELECT } else { mark::SHADOW },
            mark::SELECT,
            None,
        );
    }
}

/// The roads over the view, and their clicks, drags and keys.
pub struct RoadsOverlay;

impl Overlay for RoadsOverlay {
    fn overlay(&mut self, s: &mut EditorState, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) -> bool {
        sync(s);
        if s.focus == Focus::Races || s.mode != Mode::Props || !s.road_edit.on {
            s.road_edit.drag = None;
            return false;
        }
        let Some(proj) = Proj::of(s, ctx, rect) else { return false };
        let view = s.session.road_view();
        if !s.session.roads.known() {
            label2d(
                painter,
                rect.center_bottom() - egui::vec2(0.0, 40.0),
                "The region's roads did not read from the game's files",
                mark::WARN,
            );
            return false;
        }
        let eye = s.camera.position.truncate();
        let seen = |line: &[Vec2]| match &proj {
            Proj::Camera(..) => line.iter().any(|p| p.distance(eye) < DRAWN),
            Proj::Top(top, r) => {
                let half = r.size() * top.metres_per_point(*r) / 2.0 + egui::vec2(40.0, 40.0);
                line.iter().any(|p| (p.x - top.centre.x).abs() < half.x && (p.y - top.centre.y).abs() < half.y)
            }
        };
        let chosen = s.road_edit.selected.clone();
        for r in view.roads.iter().filter(|r| Some(&r.key) != chosen.as_ref() && seen(&r.line())) {
            let pts: Vec<Vec3> = r.points.iter().map(|p| p.position).collect();
            let col = if r.edited { mark::SELECT.gamma_multiply(0.6) } else { mark::ROAD.gamma_multiply(0.7) };
            line(&proj, painter, &pts, col, if r.edited { 2.0 } else { 1.5 });
        }
        for (id, pts) in view.gone.iter().filter(|g| seen(&g.1)) {
            let z = |p: &Vec2| p.extend(super::validate::ground(s, *p));
            let picked = chosen == Some(RoadKey::Original(*id));
            line(
                &proj,
                painter,
                &pts.iter().map(z).collect::<Vec<_>>(),
                mark::ERROR.gamma_multiply(if picked { 1.0 } else { 0.5 }),
                if picked { 3.0 } else { 1.5 },
            );
        }
        if let Some(r) = chosen.as_ref().and_then(|k| view.road(k)) {
            draw_selected(&s.road_edit, r, &proj, painter);
        }
        for p in view.problems.iter().filter(|p| p.level != super::state::Level::Info) {
            if let Some(at) = proj.at(p.at.extend(super::validate::ground(s, p.at))).filter(|a| rect.contains(*a)) {
                let col = if p.level == super::state::Level::Error { mark::ERROR } else { mark::WARN };
                marker2d(painter, at, 8.0, col, mark::INK, Some("!"));
            }
        }

        let (pointer, pressed, down, released) = ctx.input(|i| {
            (i.pointer.hover_pos(), i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released())
        });
        let over = pointer
            .filter(|p| rect.contains(*p) && ctx.layer_id_at(*p).is_none_or(|l| l.order == egui::Order::Background));
        if let Some(Tool::Road { points }) = &s.road_edit.armed {
            let mut pts = points.clone();
            if let Some(g) = over.and_then(|p| ground_at(s, ctx, rect, p)) {
                pts.push(g);
            }
            line(&proj, painter, &pts, mark::SELECT, 2.5);
            for (k, p) in pts.iter().enumerate() {
                // An end that will be joined has a ring.
                let end = k == 0 || k + 1 == pts.len();
                if let Some(at) = proj.at(*p) {
                    marker2d(painter, at, 5.0, mark::SELECT, mark::INK, None);
                    if end && road_at(&view, *p).is_some() {
                        painter.circle_stroke(at, 11.0, egui::Stroke::new(2.0, mark::SELECT));
                    }
                }
            }
        }
        if !ctx.egui_wants_keyboard_input() && !flying(ctx) {
            let (esc, del, enter) = ctx.input(|i| {
                (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Delete), i.key_pressed(egui::Key::Enter))
            });
            if esc {
                step_back(s);
            } else if enter {
                finish(s);
            } else if del && s.selection.is_empty() && s.wall.is_none() && s.road_edit.armed.is_none() {
                remove_selected(s);
            }
        }

        if let Some(mut d) = s.road_edit.drag.take() {
            if let Some(p) = pointer {
                d.moved |= p.distance(d.press) >= DRAG_PX;
                if d.moved
                    && let Some(g) = drag_to(s, &proj, rect, p, d.from)
                {
                    d.at = g;
                }
            }
            if down && !released {
                s.road_edit.drag = Some(d);
            } else if d.moved
                && let Some(road) = s.road_edit.selected.clone()
            {
                act(s, Op::EditRoadPoint { road, point: d.point, position: Some(d.at.to_array()), width: None });
            }
            ctx.request_repaint();
            return true;
        }
        let Some(at) = over.filter(|_| pressed && !flying(ctx) && !pointer_taken(ctx)) else { return false };
        if let Some(tool) = s.road_edit.armed.clone() {
            if let Some(g) = ground_at(s, ctx, rect, at) {
                click_tool(s, tool, g);
            }
            return true;
        }
        if s.draw.is_some() || s.lamps.armed {
            return false;
        }
        // A point of the selected road first, then any road.
        if let Some(r) = chosen.as_ref().and_then(|k| view.road(k)) {
            let hit = r
                .points
                .iter()
                .filter_map(|p| Some((proj.at(p.position)?.distance(at), p)))
                .filter(|(d, p)| *d <= POINT_PX && p.key.is_some())
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, p)) = hit {
                let point = p.key.clone().unwrap_or(PointKey::Index(0));
                s.road_edit.select(chosen, Some(point.clone()));
                s.road_edit.drag = Some(Drag { point, press: at, from: p.position, at: p.position, moved: false });
                return true;
            }
        }
        match pick(&view, &proj, at) {
            Some(road) => {
                select(s, road, None);
                true
            }
            None => {
                s.road_edit.select(None, None);
                false
            }
        }
    }
}

/// Where a dragged point goes: the ground under the pointer, on the floor nearest the height it had (a road under a
/// bridge stays under it in the view from above).
fn drag_to(s: &EditorState, proj: &Proj, rect: Rect, at: Pos2, from: Vec3) -> Option<Vec3> {
    match proj {
        Proj::Camera(..) => super::props::ground_under(s, rect, at),
        Proj::Top(top, shown) => {
            let xy = top.to_world(*shown, at);
            Some(xy.extend(s.session.world.grid_ground(xy.extend(from.z + 2.0)).unwrap_or(from.z)))
        }
    }
}

/// The road whose line is within [`ROAD_PX`] of `at` on the screen.
fn pick(view: &View, proj: &Proj, at: Pos2) -> Option<RoadKey> {
    let mut best: Option<(f32, &Road)> = None;
    for r in &view.roads {
        for w in r.points.windows(2) {
            let (Some(a), Some(b)) = (proj.at(w[0].position), proj.at(w[1].position)) else { continue };
            let ab = b - a;
            let t = ((at - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
            // The mod's own road wins where it lies over the original it starts on.
            let d = (a + ab * t).distance(at) - if matches!(r.key, RoadKey::Added(_)) { 2.0 } else { 0.0 };
            if d <= ROAD_PX && best.is_none_or(|x| d < x.0) {
                best = Some((d, r));
            }
        }
    }
    best.map(|b| b.1.key.clone())
}

/// What the armed tool's clicks do, for the hint line (its name, the words, what Esc does).
pub fn hint(t: &Tool) -> (&'static str, &'static str, &'static str) {
    match t {
        Tool::Road { points } if points.is_empty() => {
            ("Add road", "Click where the road starts; on another road it is joined to it", "stop")
        }
        Tool::Road { .. } => (
            "Add road",
            "Click the next point · Enter or a click on the last point ends the road",
            "take the last point back",
        ),
        Tool::Point => ("Add point", "Click where the new point of the road goes", "stop"),
        Tool::Join => ("Join roads", "Click the road to join, near where the two meet", "stop"),
    }
}

fn button(ui: &mut Ui, widgets: &mut Vec<(String, Rect)>, text: &str, tip: &str) -> bool {
    let r = ui.button(text).on_hover_text(tip);
    widgets.push((text.to_string(), r.rect));
    r.clicked()
}

/// The selected road's panel (true: it took the Properties column).
pub fn panel(s: &mut EditorState, ui: &mut Ui) -> bool {
    if !s.road_edit.on {
        return false;
    }
    let Some(key) = s.road_edit.selected.clone() else { return false };
    let view = s.session.road_view();
    let Some(r) = view.road(&key).cloned() else {
        if !view.gone.iter().any(|g| RoadKey::Original(g.0) == key) {
            return false;
        }
        ui.label(RichText::new(title(&key)).strong().color(super::props::colour(THEME_A.ink)));
        dim(ui, "Taken out by this map mod: no traffic, and no way leads over it. The street itself still stands.");
        if ui.button("Reset road").clicked() {
            act(s, Op::ResetRoad { road: key, point: None });
        }
        return true;
    };
    let mut widgets = Vec::new();
    let own = matches!(&key, RoadKey::Added(_));
    ui.horizontal(|ui| {
        ui.label(RichText::new(title(&key)).strong().color(super::props::colour(THEME_A.ink)));
        if own || r.edited {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                super::props::tag(
                    ui,
                    if own { "added by this map mod" } else { "changed" },
                    super::props::colour(THEME_A.lime),
                );
            });
        }
    });
    let points = r.points.iter().filter(|p| p.key.is_some()).count();
    dim(
        ui,
        &format!(
            "{:.0} m · {points} points · {}",
            r.length(),
            if r.reached { "reached by the road network" } else { "no road leads here" }
        ),
    );
    for p in view.problems.iter().filter(|p| p.road == key) {
        ui.label(RichText::new(&p.text).small().color(super::props::colour(if p.level == super::state::Level::Info {
            THEME_A.dim
        } else {
            THEME_A.warn
        })));
    }
    ui.separator();
    let mut ops: Vec<Op> = Vec::new();

    // ---- the point ----
    let chosen = s.road_edit.point.clone().and_then(|k| r.point(&k).cloned());
    let (mut lanes, mut width) = s.road_edit.draft.clone().unwrap_or_else(|| {
        let at = chosen.as_ref().or(r.points.get(r.points.len() / 2));
        (r.lanes.clone(), at.map_or([NEW_WIDTH; 2], |p| p.width))
    });
    let was = (lanes.clone(), width);
    let mut width_done = false;
    heading(
        ui,
        &chosen
            .as_ref()
            .and_then(|p| p.key.as_ref())
            .map_or("Width (m)".to_string(), |k| format!("{} · width (m)", sentence(&road_point_name(k)))),
    );
    ui.horizontal(|ui| {
        for (k, side) in ["Left", "Right"].into_iter().enumerate() {
            ui.label(side);
            let w =
                ui.add(egui::DragValue::new(&mut width[k]).speed(0.05).range(MIN_WIDTH..=MAX_WIDTH).fixed_decimals(1));
            widgets.push((format!("{side} width"), w.rect));
            width_done |= finished(&w);
        }
        if chosen.is_none() {
            dim(ui, "the whole road");
        }
    });
    let of_points = |width: [f32; 2]| -> Vec<Op> {
        r.points
            .iter()
            .filter(|p| p.key.is_some() && chosen.as_ref().is_none_or(|c| c.key == p.key))
            .filter_map(|p| {
                Some(Op::EditRoadPoint { road: key.clone(), point: p.key.clone()?, position: None, width: Some(width) })
            })
            .collect()
    };
    if let Some(p) = &chosen {
        let k = r.points.iter().position(|q| q.key == p.key).unwrap_or(0);
        ui.horizontal_wrapped(|ui| {
            if let Some(pk) = &p.key {
                let inside = k > 0 && k + 1 < r.points.len();
                if matches!(pk, PointKey::Index(_))
                    && inside
                    && button(
                        ui,
                        &mut widgets,
                        "Split here",
                        "Cut the road in two at this point; the parts stay joined",
                    )
                {
                    ops.push(Op::SplitRoad { road: key.clone(), point: pk.clone(), id: None });
                }
                if button(ui, &mut widgets, "Delete point", "Del") {
                    ops.push(Op::DeleteRoadPoint { road: key.clone(), point: pk.clone() });
                }
                if !own
                    && r.edited
                    && edited_point(s, &key, pk)
                    && button(ui, &mut widgets, "Reset point", "Put it back as the original has it")
                {
                    ops.push(Op::ResetRoad { road: key.clone(), point: Some(pk.clone()) });
                }
            }
        });
    }

    // ---- lanes ----
    heading(ui, "Lanes");
    let mut lanes_done = false;
    let half = r.points.iter().flat_map(|p| p.width).fold(MAX_WIDTH, f32::min);
    for (forward, name) in [(true, "With the points"), (false, "Against them")] {
        ui.horizontal(|ui| {
            ui.label(name).on_hover_text("The small arrows in the view show which way each lane is driven");
            let n = if forward { lanes.forward.len() } else { lanes.backward.len() };
            for (text, to) in [("−", n.checked_sub(1)), ("+", (n < 4).then_some(n + 1))] {
                let b = ui.add_enabled(to.is_some(), egui::Button::new(text).small());
                widgets.push((format!("{name} {text}"), b.rect));
                if let Some(to) = to.filter(|_| b.clicked()) {
                    let (f, b) = if forward { (to, lanes.backward.len()) } else { (lanes.forward.len(), to) };
                    lanes = Lanes { speed: lanes.speed, racers: lanes.racers, ..Lanes::even(f, b, half) };
                    lanes_done = true;
                }
            }
            ui.label(format!("{}", if forward { lanes.forward.len() } else { lanes.backward.len() }));
        });
        let list = if forward { &mut lanes.forward } else { &mut lanes.backward };
        if !list.is_empty() {
            ui.horizontal_wrapped(|ui| {
                dim(ui, "right of the middle");
                for o in list.iter_mut() {
                    let w = ui.add(
                        egui::DragValue::new(o)
                            .speed(0.05)
                            .range(-MAX_WIDTH..=MAX_WIDTH)
                            .fixed_decimals(1)
                            .suffix(" m"),
                    );
                    lanes_done |= finished(&w);
                }
            });
        }
    }
    ui.horizontal(|ui| {
        ui.label("Traffic speed (m/s)");
        let mut v = lanes.speed.unwrap_or(ob_formats::formats::route_edit::LANE_SPEED);
        let w = ui.add(egui::DragValue::new(&mut v).speed(0.1).range(MIN_SPEED..=MAX_SPEED).fixed_decimals(0));
        widgets.push(("Speed".into(), w.rect));
        if w.changed() {
            lanes.speed = Some(v.round());
        }
        lanes_done |= finished(&w);
    });
    let mut racers = lanes.racers.unwrap_or(true);
    if ui
        .checkbox(&mut racers, "Opponents may turn in")
        .on_hover_text("Cars that choose their own way over the city's roads")
        .changed()
    {
        lanes.racers = Some(racers);
        lanes_done = true;
    }

    // ---- joins ----
    heading(ui, "Joins");
    let edits = of_region(&s.session.map.roads, &s.session.region);
    let mut none = true;
    for e in &edits {
        match e {
            RoadEdit::Road { id, start, end, .. } if key == RoadKey::Added(id.clone()) => {
                for (name, to, which) in [("Start", start, RoadEnd::Start), ("End", end, RoadEnd::End)] {
                    none = false;
                    ui.horizontal(|ui| {
                        ui.label(format!("{name}: {}", to.as_ref().map_or("open".into(), road_name)));
                        if to.is_some() && ui.small_button("Take apart").clicked() {
                            ops.push(Op::SeparateRoads { join: None, road: Some(key.clone()), end: Some(which) });
                        }
                    });
                }
            }
            RoadEdit::Road { id, start, end, .. } if [start, end].iter().any(|k| k.as_ref() == Some(&key)) => {
                none = false;
                if ui.selectable_label(false, format!("{id} joins here")).clicked() {
                    s.road_edit.select(Some(RoadKey::Added(id.clone())), None);
                }
            }
            RoadEdit::Join { id, a, b, .. } if *a == key || *b == key => {
                none = false;
                ui.horizontal(|ui| {
                    ui.label(format!("With {}", road_name(if *a == key { b } else { a })));
                    if ui.small_button("Take apart").clicked() {
                        ops.push(Op::SeparateRoads { join: Some(id.clone()), road: None, end: None });
                    }
                });
            }
            _ => {}
        }
    }
    if none {
        dim(ui, "Only the original's own.");
    }
    ui.add_space(6.0);
    let mut arm = None;
    let mut delete = false;
    ui.horizontal_wrapped(|ui| {
        if button(ui, &mut widgets, "Join…", "Then click the other road where the two meet") {
            arm = Some(Tool::Join);
        }
        if button(ui, &mut widgets, "Add point", "Then click where it goes") {
            arm = Some(Tool::Point);
        }
        if !own && r.edited && button(ui, &mut widgets, "Reset road", "Put it back as the original has it") {
            ops.push(Op::ResetRoad { road: key.clone(), point: None });
        }
        if button(ui, &mut widgets, "Delete road", "Del") {
            delete = true;
        }
    });
    dim(ui, "Lanes and roads lead the cars; they draw no street. Put road models and collision under a new road.");
    s.road_edit.widgets = widgets;

    if arm.is_some() {
        s.road_edit.armed = arm;
    }
    if (lanes.clone(), width) != was {
        s.road_edit.draft = Some((lanes.clone(), width));
    }
    if lanes_done && lanes != r.lanes {
        ops.push(Op::SetRoadLanes { road: key.clone(), lanes });
    }
    if width_done {
        let list = of_points(width);
        match list.len() {
            0 => {}
            1 => ops.extend(list),
            _ => ops.push(Op::Group { label: format!("Change width of {}", road_name(&key)), ops: list }),
        }
    }
    if lanes_done || width_done {
        s.road_edit.draft = None;
    }
    if delete {
        ops.push(Op::DeleteRoad { road: key });
    }
    for op in ops {
        act(s, op);
    }
    sync(s);
    true
}

/// Whether the mod changes this point of an original road.
fn edited_point(s: &EditorState, road: &RoadKey, point: &PointKey) -> bool {
    of_region(&s.session.map.roads, &s.session.region).iter().any(|e| match (e, road, point) {
        (RoadEdit::Point { road: r, point: p, .. }, RoadKey::Original(n), PointKey::Index(k)) => (r, p) == (n, k),
        (RoadEdit::Insert { id, .. }, _, PointKey::Added(i)) => id == i,
        _ => false,
    })
}

fn sentence(t: &str) -> String {
    let mut c = t.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

fn title(key: &RoadKey) -> String {
    match key {
        RoadKey::Original(n) => format!("Road {n}"),
        RoadKey::Added(id) => format!("Road {id}"),
    }
}

/// The roads the mod changes and takes out: what to call each, and its key.
fn changed(view: &View) -> Vec<(String, RoadKey)> {
    let mut v: Vec<(String, RoadKey)> =
        view.roads.iter().filter(|r| r.edited).map(|r| (title(&r.key), r.key.clone())).collect();
    v.extend(view.gone.iter().map(|g| (format!("Road {} (taken out)", g.0), RoadKey::Original(g.0))));
    v
}

fn rows(s: &mut EditorState, ui: &mut Ui) {
    let view = s.session.road_view();
    for (name, key) in changed(&view) {
        let bad = view.problems.iter().any(|p| p.road == key && p.level != super::state::Level::Info);
        ui.horizontal(|ui| {
            let text = RichText::new(&name).color(super::props::colour(if bad { THEME_A.warn } else { THEME_A.ink }));
            if ui.selectable_label(s.road_edit.selected.as_ref() == Some(&key), text).clicked() {
                select(s, key.clone(), None);
            }
            if ui.small_button("Show").on_hover_text("Fly the view to this road").clicked() {
                let item = match &key {
                    RoadKey::Original(n) => n.to_string(),
                    RoadKey::Added(id) => format!("mod:{id}"),
                };
                go(s, &item);
            }
        });
    }
}

fn tools(s: &mut EditorState, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(s.road_edit.on, "Edit roads")
            .on_hover_text("Show the roads over the view; click one to change it")
            .clicked()
        {
            s.road_edit.on = !s.road_edit.on;
            if !s.road_edit.on {
                s.road_edit.armed = None;
                s.road_edit.select(None, None);
            }
        }
        let armed = matches!(s.road_edit.armed, Some(Tool::Road { .. }));
        if ui.selectable_label(armed, if armed { "Click in the view…" } else { "Add road" }).clicked() {
            if armed {
                s.road_edit.armed = None;
            } else {
                arm_road(s);
            }
        }
    });
}

/// The Roads section of the Properties column when nothing is selected.
pub fn section(s: &mut EditorState, ui: &mut Ui) {
    heading(ui, "Roads");
    tools(s, ui);
    if changed(&s.session.road_view()).is_empty() {
        dim(ui, "The roads and lanes traffic, opponents and the GPS arrow follow. This map mod changes none.");
    }
    rows(s, ui);
}

/// The tree's Roads branch: the roads the mod changes, each a row the keyboard and the pad reach.
pub struct TreeRoads;

impl super::state::Panel for TreeRoads {
    fn ui(&mut self, s: &mut EditorState, ui: &mut Ui) {
        let n = changed(&s.session.road_view()).len();
        let title = if n > 0 { format!("Roads  ·  {n}") } else { "Roads".to_string() };
        egui::CollapsingHeader::new(RichText::new(title).color(super::props::colour(THEME_A.ink)))
            .id_salt("tree-roads")
            .default_open(false)
            .show(ui, |ui| {
                tools(s, ui);
                rows(s, ui);
            });
    }
}

#[cfg(test)]
#[path = "road_edit_tests.rs"]
mod tests;
