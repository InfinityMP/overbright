//! The road network in Studio (docs/modding/map-editor.md "Roads and lanes"): the region's network with the mod's
//! edits in it as the panels and the checks read it ([`View`]), the road operations ([`edit`], run by
//! [`crate::session::MapSession`]) and the live problems ([`checks`]).
//!
//! Everything starts from the original's open-world route file of the region; the edits go through the same engine
//! the game reads its files through (`ob_formats::formats::route_edit`), so what is drawn here is what is driven.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use glam::{Vec2, Vec3};

use ob_formats::formats::ai_routes::{RouteFile, RouteRecord, lane_offset};
use ob_formats::formats::route_edit::network::{Trouble, Use, apply};
use ob_formats::formats::route_edit::{
    JOIN_REACH, Lanes, MAX_EDITS, PointKey, RoadEdit, RoadKey, RoadPoint, nearest, valid_id,
};
use ob_map::tools::map::format::MapMod;
use ob_map::tools::map::ops::{Change, Op, Refused, RoadEnd, ensure, road_name};
use ob_map::tools::map::roads::{RoadChange, RoadNetwork, of_region};

use crate::session::Level;
use crate::validate::Check;

/// An added road's end this near the place of a join is the end that is joined, metres.
const END_NEAR: f32 = 12.0;
/// A road's point further than this above or below the ground is reported, metres.
const OFF_GROUND: f32 = 3.0;

/// A point of a road as it is with the edits.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    /// What an edit names it by; None for a place the engine put in for a turn or a smooth bend.
    pub key: Option<PointKey>,
    pub position: Vec3,
    pub width: [f32; 2],
}

/// A road as it is with the edits.
#[derive(Clone, Debug, PartialEq)]
pub struct Road {
    pub key: RoadKey,
    /// Its number in the game's route file.
    pub id: u16,
    pub points: Vec<Point>,
    pub lanes: Lanes,
    /// The mod made or changed it.
    pub edited: bool,
    /// Traffic, opponents and the GPS find a way onto it.
    pub reached: bool,
}

impl Road {
    pub fn line(&self) -> Vec<Vec2> {
        self.points.iter().map(|p| p.position.truncate()).collect()
    }

    pub fn length(&self) -> f32 {
        self.line().windows(2).map(|w| w[0].distance(w[1])).sum()
    }

    pub fn point(&self, key: &PointKey) -> Option<&Point> {
        self.points.iter().find(|p| p.key.as_ref() == Some(key))
    }
}

/// Something to look at on a road.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub road: RoadKey,
    pub at: Vec2,
    pub level: Level,
    pub text: String,
    pub code: &'static str,
}

/// The region's network with the mod's edits.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub roads: Vec<Road>,
    /// The original roads the mod takes out, as they were.
    pub gone: Vec<(u16, Vec<Vec2>)>,
    pub problems: Vec<Problem>,
    /// What the engine said, by edit.
    troubles: Vec<(usize, Trouble)>,
}

impl View {
    pub fn road(&self, key: &RoadKey) -> Option<&Road> {
        self.roads.iter().find(|r| r.key == *key)
    }

    /// The road nearest `p` within `reach` metres: the road, how far, and whether only the mod's own are asked.
    pub fn nearest(&self, p: Vec2, reach: f32) -> Option<(&Road, f32)> {
        let mut best: Option<(&Road, f32)> = None;
        for r in &self.roads {
            let Some((_, _, d)) = nearest(&r.line(), p).filter(|n| n.2 <= reach) else { continue };
            // A road of the mod's own lies over the original it starts on: it wins a near tie.
            let d = if matches!(r.key, RoadKey::Added(_)) { d - 1.0 } else { d };
            if best.is_none_or(|b| d < b.1) {
                best = Some((r, d));
            }
        }
        best
    }
}

/// The lanes of a record, in metres from its middle (as its middle point has them).
fn lanes_of(r: &RouteRecord) -> Lanes {
    let Some(c) = r.points.get(r.points.len() / 2) else { return Lanes::default() };
    let side = |from: usize, sign: f32| -> Vec<f32> {
        let mut v: Vec<f32> = (from..from + 4)
            .filter(|&l| r.lanes[l])
            .map(|l| (lane_offset(c, l) * sign * 10.0).round() / 10.0)
            .collect();
        v.sort_by(f32::total_cmp);
        v
    };
    let speed = (2..10).filter(|&l| r.lanes[l]).map(|l| c.lane_speed[l]).max();
    Lanes {
        forward: side(2, 1.0),
        backward: side(6, -1.0),
        speed: speed.map(f32::from),
        racers: Some(r.flags >> 10 & 1 == 0),
    }
}

/// The region's original network, and its view with a mod's edits, kept until the edits change.
#[derive(Default)]
pub struct Roads {
    original: Option<Arc<Vec<u8>>>,
    base: RefCell<Option<Rc<View>>>,
    view: RefCell<Option<(Vec<RoadChange>, Rc<View>)>>,
}

impl Roads {
    /// The network of the region's open-world route file (`RoutesFreeRoam.bin`) as the original has it.
    pub fn new(original: Vec<u8>) -> Roads {
        Roads { original: (!original.is_empty()).then(|| Arc::new(original)), ..Default::default() }
    }

    /// Whether the original's roads are at hand (the game's files were read).
    pub fn known(&self) -> bool {
        self.original.is_some()
    }

    /// The network as the original has it.
    pub fn base(&self) -> Rc<View> {
        self.base.borrow_mut().get_or_insert_with(|| Rc::new(self.make(&[]))).clone()
    }

    /// The network with the edits of `map` in `region`.
    pub fn view(&self, map: &MapMod, region: &str) -> Rc<View> {
        if map.roads.is_empty() {
            return self.base();
        }
        if let Some((of, v)) = &*self.view.borrow()
            && *of == map.roads
        {
            return v.clone();
        }
        let v = Rc::new(self.make(&of_region(&map.roads, region)));
        *self.view.borrow_mut() = Some((map.roads.clone(), v.clone()));
        v
    }

    fn make(&self, edits: &[RoadEdit]) -> View {
        let Some(original) = &self.original else { return View::default() };
        let done = apply(original, edits, Use::OpenWorld);
        let file = RouteFile::parse(&done.bytes);
        let in_net = connected(&file);
        let mut v = View { troubles: done.troubles.clone(), ..Default::default() };
        for (i, r) in file.records.iter().enumerate() {
            let made = done.made.iter().find(|m| m.1 == r.id).map(|m| m.0.clone());
            let keys = done.points.get(&r.id);
            let points = r
                .points
                .iter()
                .enumerate()
                .map(|(k, p)| Point {
                    key: keys.map_or(Some(PointKey::Index(k as u16)), |l| l.get(k).cloned().flatten()),
                    position: p.position,
                    width: p.half_width,
                })
                .collect();
            // An original road that hangs alone in the original too is no fault of the mod's.
            let alone = || {
                made.is_none()
                    && !edits.is_empty()
                    && self.base().road(&RoadKey::Original(r.id)).is_some_and(|b| !b.reached)
            };
            let reached = in_net[i] || alone();
            v.roads.push(Road {
                key: made.unwrap_or(RoadKey::Original(r.id)),
                id: r.id,
                points,
                lanes: lanes_of(r),
                edited: false,
                reached,
            });
        }
        for e in edits {
            let mut touched = vec![e.road()];
            if let RoadEdit::Split { id, .. } = e {
                touched.push(RoadKey::Added(id.clone()));
            }
            if matches!(e, RoadEdit::Join { .. }) {
                touched.clear();
            }
            for r in v.roads.iter_mut().filter(|r| touched.contains(&r.key)) {
                r.edited = true;
                // The lanes as they were given, not as the file rounds them.
                if let RoadEdit::Road { lanes, .. } | RoadEdit::Lanes { lanes, .. } = e
                    && e.road() == r.key
                {
                    r.lanes = Lanes {
                        speed: lanes.speed.or(r.lanes.speed),
                        racers: lanes.racers.or(r.lanes.racers),
                        ..lanes.clone()
                    };
                }
            }
            if let RoadEdit::Remove { road: RoadKey::Original(id), .. } = e
                && let Some(r) = self.base().road(&RoadKey::Original(*id))
            {
                v.gone.push((*id, r.line()));
            }
        }
        v.problems = problems(&v, edits);
        v
    }
}

/// Which roads hang together with the region's network: those joined, over any number of others, to the largest part of
/// it by junctions that opponents or traffic may take (type 7 is none, 0x5DCBA0).
fn connected(f: &RouteFile) -> Vec<bool> {
    let mut part: Vec<usize> = (0..f.records.len()).collect();
    fn root(part: &mut [usize], mut i: usize) -> usize {
        while part[i] != i {
            part[i] = part[part[i]];
            i = part[i];
        }
        i
    }
    for (i, r) in f.records.iter().enumerate() {
        for j in r.points.iter().flat_map(|p| f.junctions_at(p)) {
            let j = &f.junctions[j];
            if matches!(j.flags & 0xF, 7 | 8) && j.flags >> 4 & 0xF == 7 {
                continue;
            }
            if let Some(to) = f.record(j.target().0) {
                let (a, b) = (root(&mut part, i), root(&mut part, to));
                part[a] = b;
            }
        }
    }
    let roots: Vec<usize> = (0..part.len()).map(|i| root(&mut part, i)).collect();
    let mut size = vec![0usize; part.len()];
    for (r, &p) in f.records.iter().zip(&roots) {
        size[p] += r.points.len();
    }
    let main = (0..size.len()).max_by_key(|&i| (size[i], std::cmp::Reverse(i)));
    roots.iter().map(|&p| Some(p) == main).collect()
}

/// What is wrong or missing on the edited roads.
fn problems(v: &View, edits: &[RoadEdit]) -> Vec<Problem> {
    let mut out: Vec<Problem> = Vec::new();
    for (e, t) in &v.troubles {
        let edit = &edits[*e];
        let road = edit.road();
        let name = road_name(&road);
        let points = v.road(&road).map(Road::line).unwrap_or_default();
        let end = |last: bool| if last { points.last() } else { points.first() }.copied().unwrap_or_default();
        let which = |last: bool| if last { "end" } else { "start" };
        let at = match edit {
            RoadEdit::Point { at, .. }
            | RoadEdit::Insert { at, .. }
            | RoadEdit::Split { at, .. }
            | RoadEdit::Lanes { at, .. }
            | RoadEdit::Remove { at, .. }
            | RoadEdit::Join { at, .. } => Vec2::from_array(*at),
            RoadEdit::Road { .. } => end(false),
        };
        let (at, level, text, code) = match t {
            Trouble::Missing => (
                at,
                Level::Warning,
                format!("{}: not in this game's roads, so this edit does nothing", edit.key()),
                "road_missing",
            ),
            Trouble::TooShort => {
                (at, Level::Warning, format!("{name} would be left with one point: a point stays"), "road_short")
            }
            Trouble::Far(last) => (
                end(*last),
                Level::Warning,
                format!("The {} of {name} is more than {JOIN_REACH:.0} m from the road it joins", which(*last)),
                "road_gap",
            ),
            Trouble::Apart => {
                (at, Level::Warning, format!("{}: the two roads do not meet there", edit.key()), "road_gap")
            }
            Trouble::Full => (at, Level::Error, format!("{name}: the region holds no more roads"), "road_full"),
            Trouble::DeadEnd(last) => (
                end(*last),
                Level::Warning,
                format!("{name} is a dead end at its {}: join it to a road", which(*last)),
                "road_dead_end",
            ),
        };
        out.push(Problem { road, at, level, text, code });
    }
    for r in v.roads.iter().filter(|r| r.edited) {
        let name = road_name(&r.key);
        let middle = r.points.get(r.points.len() / 2).map(|p| p.position.truncate()).unwrap_or_default();
        if !r.reached {
            out.push(Problem {
                road: r.key.clone(),
                at: middle,
                level: Level::Warning,
                text: format!("No road leads to {name}: nothing will drive on it"),
                code: "road_unreached",
            });
        }
        if r.lanes.forward.is_empty() && r.lanes.backward.is_empty() {
            out.push(Problem {
                road: r.key.clone(),
                at: middle,
                level: Level::Info,
                text: format!("{name} has no lanes: no traffic"),
                code: "road_no_lanes",
            });
        }
        for (side, list) in [("", &r.lanes.forward), (" backward", &r.lanes.backward)] {
            let wide = r.points.iter().map(|p| p.width).fold([f32::MAX; 2], |a, w| [a[0].min(w[0]), a[1].min(w[1])]);
            if matches!(r.key, RoadKey::Added(_)) && list.iter().any(|&o| o > wide[1] || -o > wide[0]) {
                out.push(Problem {
                    road: r.key.clone(),
                    at: middle,
                    level: Level::Warning,
                    text: format!("A{side} lane of {name} lies beside the road: make the road wider"),
                    code: "road_lane_outside",
                });
            }
        }
        // A bend no car follows: the direction turns by more than 100° at one point.
        let line = r.line();
        for w in line.windows(3) {
            let (a, b) = ((w[1] - w[0]).normalize_or_zero(), (w[2] - w[1]).normalize_or_zero());
            if a.dot(b) < -0.17 {
                out.push(Problem {
                    road: r.key.clone(),
                    at: w[1],
                    level: Level::Warning,
                    text: format!("{name} turns back on itself here"),
                    code: "road_kink",
                });
                break;
            }
        }
    }
    // No two roads of a mod keep their number when one joins nothing: the same sentence once.
    out.dedup();
    out
}

/// The road entries of the Validation tab and `checks run`: the view's problems, and the points of new or moved roads
/// that hang over the ground or lie under it (`ground`: the floor nearest a place, None where there is none or the
/// world is not read).
pub fn checks(v: &View, ground: Option<&dyn Fn(Vec3) -> Option<f32>>) -> Vec<Check> {
    let mut out: Vec<Check> = v
        .problems
        .iter()
        .map(|p| Check { code: Some(p.code), ..Check::general(p.level, p.text.clone(), p.at) })
        .collect();
    if let Some(ground) = ground {
        for r in v.roads.iter().filter(|r| r.edited && matches!(r.key, RoadKey::Added(_))) {
            let off: Vec<(Vec2, String)> = r
                .points
                .iter()
                .filter(|p| p.key.is_some())
                .filter_map(|p| match ground(p.position) {
                    Some(z) if (p.position.z - z).abs() <= OFF_GROUND => None,
                    Some(z) if p.position.z > z => {
                        Some((p.position.truncate(), format!("{:.0} m above the ground", p.position.z - z)))
                    }
                    Some(z) => Some((p.position.truncate(), format!("{:.0} m under the ground", z - p.position.z))),
                    None => Some((p.position.truncate(), "over no ground at all".into())),
                })
                .collect();
            if let Some((at, how)) = off.first() {
                let n = off.len();
                let text = format!(
                    "{}: {n} point{} off the ground, the first {how}",
                    road_name(&r.key),
                    if n == 1 { "" } else { "s" }
                );
                out.push(Check { code: Some("road_off_ground"), ..Check::general(Level::Warning, text, *at) });
            }
        }
    }
    let edited = v.roads.iter().filter(|r| r.edited).count() + v.gone.len();
    if edited > 0 && out.iter().all(|c| c.level == Level::Info) {
        out.push(Check {
            ok: true,
            code: Some("roads"),
            ..Check::general(
                Level::Info,
                format!(
                    "{edited} changed road{}: every one can be reached and driven",
                    if edited == 1 { "" } else { "s" }
                ),
                Vec2::ZERO,
            )
        });
    }
    out
}

/// The mod's roads as the race graphs and the game read them, for this mod alone; None when it edits none.
pub fn network(map: &MapMod) -> Option<RoadNetwork> {
    RoadNetwork::new(&[("", &map.roads)])
}

/// The road edits of a mod in one region, worked on by one operation.
struct Work<'a> {
    map: &'a mut MapMod,
    roads: &'a Roads,
    region: &'a str,
}

impl Work<'_> {
    fn here(&self, c: &RoadChange) -> bool {
        c.region.eq_ignore_ascii_case(self.region)
    }

    fn find(&self, want: impl Fn(&RoadEdit) -> bool) -> Option<usize> {
        self.map.roads.iter().position(|c| self.here(c) && want(&c.edit))
    }

    fn push(&mut self, edit: RoadEdit) {
        self.map.roads.push(RoadChange { region: self.region.to_string(), edit });
    }

    /// Puts an edit in place of the one with its key, or adds it.
    fn put(&mut self, edit: RoadEdit) {
        let key = edit.key();
        match self.find(|e| e.key() == key) {
            Some(k) => self.map.roads[k].edit = edit,
            None => self.push(edit),
        }
    }

    fn added(&self, id: &str) -> Option<usize> {
        self.find(|e| matches!(e, RoadEdit::Road { id: i, .. } if i == id))
    }

    fn id(&self, given: Option<String>, kind: &str) -> Result<String, Refused> {
        let Some(id) = given else { return Ok(self.map.fresh_road_id(kind)) };
        ensure(valid_id(&id), Refused::BadValue)?;
        ensure(self.map.roads.iter().all(|c| c.edit.id() != Some(id.as_str())), Refused::IdTaken)?;
        Ok(id)
    }

    /// The original road a key's points belong to: itself, or the road a split-off part was cut from.
    fn original(&self, road: &RoadKey) -> Option<u16> {
        match road {
            RoadKey::Original(id) => Some(*id),
            RoadKey::Added(id) => self.map.roads.iter().filter(|c| self.here(c)).find_map(|c| match &c.edit {
                RoadEdit::Split { id: i, road, .. } if i == id => Some(*road),
                _ => None,
            }),
        }
    }

    /// The point `n` of original road `id` as the original has it.
    fn as_made(&self, id: u16, n: u16) -> Result<Point, Refused> {
        let base = self.roads.base();
        let r = base.road(&RoadKey::Original(id)).ok_or(Refused::NoRoad)?;
        r.points.get(usize::from(n)).cloned().ok_or(Refused::NoRoad)
    }

    /// Where an edit of the whole road is guarded: the first point of the original road, or of the split-off part.
    fn guard(&self, road: &RoadKey) -> Result<[f32; 2], Refused> {
        match road {
            RoadKey::Original(id) => Ok(self.as_made(*id, 0)?.position.truncate().to_array()),
            RoadKey::Added(id) => self
                .map
                .roads
                .iter()
                .find_map(|c| match &c.edit {
                    RoadEdit::Split { id: i, at, .. } if i == id => Some(*at),
                    _ => None,
                })
                .ok_or(Refused::NoRoad),
        }
    }

    /// Every place the mod names `road` as one to join goes through `to`: another road, or none.
    fn rejoin(&mut self, road: &RoadKey, to: &dyn Fn(Vec2) -> Option<RoadKey>) {
        let region = self.region;
        self.map.roads.retain_mut(|c| {
            if !c.region.eq_ignore_ascii_case(region) {
                return true;
            }
            match &mut c.edit {
                RoadEdit::Road { points, start, end, .. } => {
                    let place = |p: &RoadPoint| Vec2::new(p.position[0], p.position[1]);
                    for (k, p) in [(start, points.first()), (end, points.last())] {
                        if k.as_ref() == Some(road) {
                            *k = p.and_then(|p| to(place(p)));
                        }
                    }
                    true
                }
                RoadEdit::Join { a, b, at, .. } => {
                    for k in [&mut *a, &mut *b] {
                        if k == road {
                            match to(Vec2::from_array(*at)) {
                                Some(n) => *k = n,
                                None => return false,
                            }
                        }
                    }
                    a != b
                }
                _ => true,
            }
        });
    }
}

/// Runs a road operation on `map`; the reason beyond the refusal's own words goes to `why`.
pub fn edit(
    map: &mut MapMod,
    roads: &Roads,
    region: &str,
    op: Op,
    c: &mut Change,
    why: &mut Option<String>,
) -> Result<(), Refused> {
    let before = roads.view(map, region);
    let troubled = before.troubles.len();
    let mut w = Work { map, roads, region };
    // A new join or road that does not reach is refused; a move that pulls one apart is made and reported.
    let mut must_hold: Option<String> = None;
    match op {
        Op::PutRoad { id, points, lanes, start, end } => {
            let known = id.as_ref().and_then(|i| w.added(i));
            let k = match known {
                Some(k) => k,
                None => {
                    let id = w.id(id, "road")?;
                    let points = points.clone().ok_or(Refused::BadValue)?;
                    must_hold = Some(format!("road {id}"));
                    w.push(RoadEdit::Road { id, points, lanes: Lanes::two_way(), start: None, end: None });
                    w.map.roads.len() - 1
                }
            };
            let RoadEdit::Road { id, points: p, lanes: l, start: s, end: e } = &mut w.map.roads[k].edit else {
                return Err(Refused::NoRoad);
            };
            if let Some(n) = points {
                *p = n;
            }
            if let Some(n) = lanes {
                *l = n;
            }
            if start.is_some() {
                *s = start;
            }
            if end.is_some() {
                *e = end;
            }
            c.road = Some(RoadKey::Added(id.clone()));
        }
        Op::EditRoadPoint { road, point, position, width } => {
            ensure(position.is_some() || width.is_some(), Refused::BadValue)?;
            match (&road, &point) {
                (RoadKey::Added(id), PointKey::Index(n)) if w.added(id).is_some() => {
                    let k = w.added(id).ok_or(Refused::NoRoad)?;
                    let RoadEdit::Road { points, .. } = &mut w.map.roads[k].edit else { return Err(Refused::NoRoad) };
                    let p = points.get_mut(usize::from(*n)).ok_or(Refused::NoRoad)?;
                    p.position = position.unwrap_or(p.position);
                    p.width = width.unwrap_or(p.width);
                }
                (_, PointKey::Added(id)) => {
                    let k =
                        w.find(|e| matches!(e, RoadEdit::Insert { id: i, .. } if i == id)).ok_or(Refused::NoRoad)?;
                    let RoadEdit::Insert { position: p, width: wd, .. } = &mut w.map.roads[k].edit else {
                        return Err(Refused::NoRoad);
                    };
                    *p = position.unwrap_or(*p);
                    *wd = width.unwrap_or(*wd);
                }
                (_, PointKey::Index(n)) => {
                    let id = w.original(&road).ok_or(Refused::NoRoad)?;
                    let made = w.as_made(id, *n)?;
                    let was =
                        w.find(|e| matches!(e, RoadEdit::Point { road, point, .. } if (*road, *point) == (id, *n)));
                    let (mut p, mut wd) = (None, None);
                    if let Some(k) = was {
                        let RoadEdit::Point { position, width, .. } = &w.map.roads[k].edit else {
                            return Err(Refused::NoRoad);
                        };
                        (p, wd) = (*position, *width);
                    }
                    // Back where the original has it: no edit.
                    let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.005);
                    p = position.or(p).filter(|p| !same(p, &made.position.to_array()));
                    wd = width.or(wd).filter(|v| !same(v, &made.width));
                    match (p.is_some() || wd.is_some(), was) {
                        (true, _) => w.put(RoadEdit::Point {
                            road: id,
                            point: *n,
                            at: made.position.truncate().to_array(),
                            position: p,
                            width: wd,
                            remove: false,
                        }),
                        (false, Some(k)) => {
                            w.map.roads.remove(k);
                        }
                        _ => {}
                    }
                }
            }
            c.road = Some(road);
        }
        Op::InsertRoadPoint { road, after, position } => {
            let r = before.road(&road).ok_or(Refused::NoRoad)?;
            let k = r.points.iter().position(|p| p.key.as_ref() == Some(&after)).ok_or(Refused::NoRoad)?;
            if let RoadKey::Added(id) = &road
                && let Some(i) = w.added(id)
            {
                let PointKey::Index(n) = after else { return Err(Refused::NoRoad) };
                let RoadEdit::Road { points, .. } = &mut w.map.roads[i].edit else { return Err(Refused::NoRoad) };
                let n = usize::from(n);
                ensure(n + 1 < points.len(), Refused::RoadEnd)?;
                let (a, b) = (points[n], points[n + 1]);
                let mid = |x: f32, y: f32| (x + y) / 2.0;
                let p = position.unwrap_or(std::array::from_fn(|i| mid(a.position[i], b.position[i])));
                points.insert(
                    n + 1,
                    RoadPoint { position: p, width: [mid(a.width[0], b.width[0]), mid(a.width[1], b.width[1])] },
                );
            } else {
                let next = r.points.get(k + 1).ok_or(Refused::RoadEnd)?;
                let a = &r.points[k];
                let original = w.original(&road).ok_or(Refused::NoRoad)?;
                // Behind an inserted point: the same original point, and after it in the list.
                let (n, at_list) = match &after {
                    PointKey::Index(n) => (
                        *n,
                        w.find(
                            |e| matches!(e, RoadEdit::Insert { road, after, .. } if (*road, *after) == (original, *n)),
                        ),
                    ),
                    PointKey::Added(id) => {
                        let i = w
                            .find(|e| matches!(e, RoadEdit::Insert { id: j, .. } if j == id))
                            .ok_or(Refused::NoRoad)?;
                        let RoadEdit::Insert { after, .. } = &w.map.roads[i].edit else { return Err(Refused::NoRoad) };
                        (*after, Some(i + 1))
                    }
                };
                let p = position.unwrap_or(((a.position + next.position) / 2.0).to_array());
                let edit = RoadEdit::Insert {
                    id: w.id(None, "point")?,
                    road: original,
                    after: n,
                    at: w.as_made(original, n)?.position.truncate().to_array(),
                    position: p,
                    width: [(a.width[0] + next.width[0]) / 2.0, (a.width[1] + next.width[1]) / 2.0],
                };
                let region = w.region.to_string();
                w.map.roads.insert(at_list.unwrap_or(w.map.roads.len()), RoadChange { region, edit });
            }
            c.road = Some(road);
        }
        Op::DeleteRoadPoint { road, point } => {
            match (&road, &point) {
                (RoadKey::Added(id), PointKey::Index(n)) if w.added(id).is_some() => {
                    let k = w.added(id).ok_or(Refused::NoRoad)?;
                    let RoadEdit::Road { points, .. } = &mut w.map.roads[k].edit else { return Err(Refused::NoRoad) };
                    ensure(usize::from(*n) < points.len(), Refused::NoRoad)?;
                    ensure(points.len() > 2, Refused::RoadEnd)?;
                    points.remove(usize::from(*n));
                }
                (_, PointKey::Added(id)) => {
                    let k =
                        w.find(|e| matches!(e, RoadEdit::Insert { id: i, .. } if i == id)).ok_or(Refused::NoRoad)?;
                    w.map.roads.remove(k);
                }
                (_, PointKey::Index(n)) => {
                    let id = w.original(&road).ok_or(Refused::NoRoad)?;
                    let made = w.as_made(id, *n)?;
                    let left = before.road(&road).map_or(0, |r| r.points.iter().filter(|p| p.key.is_some()).count());
                    let cut =
                        w.find(|e| matches!(e, RoadEdit::Split { road, point, .. } if (*road, *point) == (id, *n)));
                    if left < 3 || cut.is_some() {
                        return Err(Refused::RoadEnd);
                    }
                    w.put(RoadEdit::Point {
                        road: id,
                        point: *n,
                        at: made.position.truncate().to_array(),
                        position: None,
                        width: None,
                        remove: true,
                    });
                }
            }
            c.road = Some(road);
        }
        Op::SetRoadLanes { road, lanes } => {
            match &road {
                RoadKey::Added(id) if w.added(id).is_some() => {
                    let k = w.added(id).ok_or(Refused::NoRoad)?;
                    if let RoadEdit::Road { lanes: l, .. } = &mut w.map.roads[k].edit {
                        *l = lanes;
                    }
                }
                _ => {
                    let at = w.guard(&road)?;
                    let now = roads.base().road(&road).map(|r| r.lanes.clone());
                    if now.as_ref() == Some(&lanes) {
                        // The original's own lanes again.
                        if let Some(k) = w.find(|e| matches!(e, RoadEdit::Lanes { road: r, .. } if *r == road)) {
                            w.map.roads.remove(k);
                        }
                    } else {
                        w.put(RoadEdit::Lanes { road: road.clone(), at, lanes });
                    }
                }
            }
            c.road = Some(road);
        }
        Op::SplitRoad { road, point, id } => {
            let PointKey::Index(n) = point else {
                *why = Some("split it at one of the road's own points, not at an inserted one".into());
                return Err(Refused::RoadEnd);
            };
            let r = before.road(&road).ok_or(Refused::NoRoad)?;
            let id = w.id(id, "road")?;
            let new = RoadKey::Added(id.clone());
            let own = match &road {
                RoadKey::Added(a) => w.added(a),
                RoadKey::Original(_) => None,
            };
            let (first, rest): (Vec<Vec2>, Vec<Vec2>);
            if let Some(k) = own {
                let RoadEdit::Road { points, lanes, end, .. } = &mut w.map.roads[k].edit else {
                    return Err(Refused::NoRoad);
                };
                let i = usize::from(n);
                ensure(i > 0 && i + 1 < points.len(), Refused::RoadEnd)?;
                let place = |p: &RoadPoint| Vec2::new(p.position[0], p.position[1]);
                let later = points[i..].to_vec();
                points.truncate(i + 1);
                (first, rest) = (points.iter().map(place).collect(), later.iter().map(place).collect());
                let (lanes, end) = (lanes.clone(), end.take());
                w.push(RoadEdit::Road { id, points: later, lanes, start: Some(road.clone()), end });
            } else {
                let original = w.original(&road).ok_or(Refused::NoRoad)?;
                let at = r.points.iter().position(|p| p.key == Some(PointKey::Index(n))).ok_or(Refused::NoRoad)?;
                ensure(at > 0 && at + 1 < r.points.len(), Refused::RoadEnd)?;
                let guard = w.as_made(original, n)?.position.truncate().to_array();
                let line = r.line();
                (first, rest) = (line[..=at].to_vec(), line[at..].to_vec());
                // The road's changed lanes go with both parts.
                let lanes =
                    w.find(|e| matches!(e, RoadEdit::Lanes { road: r, .. } if *r == road)).and_then(|k| {
                        match &w.map.roads[k].edit {
                            RoadEdit::Lanes { lanes, .. } => Some(lanes.clone()),
                            _ => None,
                        }
                    });
                w.push(RoadEdit::Split { id, road: original, point: n, at: guard });
                if let Some(lanes) = lanes {
                    w.push(RoadEdit::Lanes { road: new.clone(), at: guard, lanes });
                }
            }
            // What was joined to the road is joined to the part it meets.
            let (old, part) = (road.clone(), new.clone());
            let to = |p: Vec2| {
                let d = |l: &[Vec2]| nearest(l, p).map_or(f32::MAX, |n| n.2);
                Some(if d(&rest) < d(&first) { part.clone() } else { old.clone() })
            };
            // The new part's own start stays on the first.
            let last = w.map.roads.len() - 1;
            let keep = matches!(&w.map.roads[last].edit, RoadEdit::Road { .. }).then(|| w.map.roads.pop()).flatten();
            w.rejoin(&road, &to);
            w.map.roads.extend(keep);
            c.road = Some(new);
        }
        Op::JoinRoads { a, b, at } => {
            ensure(a != b, Refused::BadValue)?;
            let (ra, rb) = (before.road(&a).ok_or(Refused::NoRoad)?, before.road(&b).ok_or(Refused::NoRoad)?);
            let p = Vec2::from_array(at);
            let near = |r: &Road| nearest(&r.line(), p).map_or(f32::MAX, |n| n.2);
            ensure(near(ra) <= JOIN_REACH && near(rb) <= JOIN_REACH, Refused::RoadsApart)?;
            let mut done = false;
            for (x, y) in [(&a, &b), (&b, &a)] {
                let RoadKey::Added(id) = x else { continue };
                let Some(k) = w.added(id) else { continue };
                let RoadEdit::Road { points, start, end, .. } = &mut w.map.roads[k].edit else { continue };
                let place = |p: &RoadPoint| Vec2::new(p.position[0], p.position[1]);
                let (ds, de) = (
                    points.first().map_or(f32::MAX, |q| place(q).distance(p)),
                    points.last().map_or(f32::MAX, |q| place(q).distance(p)),
                );
                let (slot, d) = if ds <= de { (start, ds) } else { (end, de) };
                if d <= END_NEAR && slot.as_ref().is_none_or(|s| s == y) {
                    *slot = Some(y.clone());
                    must_hold = Some(format!("road {id}"));
                    done = true;
                    break;
                }
            }
            if !done {
                let id = w.id(None, "join")?;
                must_hold = Some(format!("join {id}"));
                w.push(RoadEdit::Join { id, a: a.clone(), b, at });
            }
            c.road = Some(a);
        }
        Op::SeparateRoads { join, road, end } => {
            if let Some(id) = join {
                let k = w.find(|e| matches!(e, RoadEdit::Join { id: i, .. } if *i == id)).ok_or(Refused::NoRoad)?;
                w.map.roads.remove(k);
            } else {
                let Some(RoadKey::Added(id)) = &road else { return Err(Refused::NoRoad) };
                let k = w.added(id).ok_or(Refused::NoRoad)?;
                let RoadEdit::Road { start, end: e, .. } = &mut w.map.roads[k].edit else {
                    return Err(Refused::NoRoad);
                };
                match end.ok_or(Refused::BadValue)? {
                    RoadEnd::Start => *start = None,
                    RoadEnd::End => *e = None,
                }
                c.road = road;
            }
        }
        Op::DeleteRoad { road } => {
            match &road {
                RoadKey::Added(id) if w.added(id).is_some() => {
                    let k = w.added(id).ok_or(Refused::NoRoad)?;
                    w.map.roads.remove(k);
                }
                _ => {
                    ensure(before.road(&road).is_some(), Refused::NoRoad)?;
                    let at = w.guard(&road)?;
                    w.put(RoadEdit::Remove { road: road.clone(), at });
                }
            }
            w.rejoin(&road, &|_| None);
        }
        Op::ResetRoad { road, point } => {
            let original = match &road {
                RoadKey::Added(id) if w.added(id).is_some() => return Err(Refused::Added),
                _ => w.original(&road).ok_or(Refused::NoRoad)?,
            };
            let len = w.map.roads.len();
            match point {
                Some(PointKey::Index(n)) => {
                    let region = w.region;
                    w.map.roads.retain(|c| {
                        !(c.region.eq_ignore_ascii_case(region)
                            && matches!(c.edit, RoadEdit::Point { road, point, .. } if (road, point) == (original, n)))
                    });
                }
                Some(PointKey::Added(id)) => {
                    let k =
                        w.find(|e| matches!(e, RoadEdit::Insert { id: i, .. } if *i == id)).ok_or(Refused::NoRoad)?;
                    w.map.roads.remove(k);
                }
                None => {
                    let parts: Vec<RoadKey> = w
                        .map
                        .roads
                        .iter()
                        .filter(|c| w.here(c))
                        .filter_map(|c| match &c.edit {
                            RoadEdit::Split { id, road, .. } if *road == original => Some(RoadKey::Added(id.clone())),
                            _ => None,
                        })
                        .collect();
                    let whole = RoadKey::Original(original);
                    let region = w.region;
                    w.map.roads.retain(|c| {
                        !c.region.eq_ignore_ascii_case(region)
                            || match &c.edit {
                                RoadEdit::Point { road, .. }
                                | RoadEdit::Insert { road, .. }
                                | RoadEdit::Split { road, .. } => *road != original,
                                RoadEdit::Lanes { road, .. } | RoadEdit::Remove { road, .. } => {
                                    *road != whole && !parts.contains(road)
                                }
                                _ => true,
                            }
                    });
                    for p in &parts {
                        w.rejoin(p, &|_| Some(whole.clone()));
                    }
                }
            }
            ensure(w.map.roads.len() != len, Refused::NotEdited)?;
            c.road = Some(RoadKey::Original(original));
        }
        _ => return Err(Refused::BadValue),
    }
    ensure(w.map.roads.len() <= MAX_EDITS, Refused::Full)?;
    if let Err((_, m)) = ob_map::tools::map::roads::check(&w.map.roads) {
        *why = Some(m);
        return Err(Refused::BadValue);
    }
    if let Some(key) = must_hold
        && roads.known()
    {
        let after = roads.view(w.map, region);
        let edits = of_region(&w.map.roads, region);
        let bad = after.troubles.iter().find(|(e, t)| {
            edits[*e].key() == key && matches!(t, Trouble::Far(_) | Trouble::Apart | Trouble::Missing | Trouble::Full)
        });
        if let Some((_, t)) = bad.filter(|_| after.troubles.len() > troubled || before.troubles.is_empty()) {
            let text = after
                .problems
                .iter()
                .find(|p| p.code == "road_gap" || p.code == "road_full" || p.code == "road_missing")
                .map(|p| p.text.clone());
            *why = text;
            return Err(match t {
                Trouble::Full => Refused::Full,
                Trouble::Missing => Refused::NoRoad,
                _ => Refused::RoadsApart,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "roads_tests.rs"]
mod tests;
