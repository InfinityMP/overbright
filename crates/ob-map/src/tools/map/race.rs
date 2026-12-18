//! A custom race as the race set-up takes it: the same [`Route`] a track's
//! own route is (`career::load_route`), built from the mod's checkpoints
//! and markers on the base track's road network (its Paths<track>.bin,
//! with the base track's race barriers closed, as `load_route` does).

use anyhow::{Context, Result, ensure};
use glam::{Vec2, Vec3};

use super::format::{CustomRace, Spot};
use ob_formats::formats::road_data::{RoadNet, RoadRoute};
use crate::frontend::career::routes::{Route, route_path};
use crate::frontend::career::tracks::Track;

/// The base track's road network with its race barriers closed, and the
/// roads of the mods in use in it ([`super::roads`]).
pub fn road_net(root: &std::path::Path, track: &Track) -> Result<RoadNet> {
    let path = route_path(root, track);
    let data = ob_core::game_fs::read_route(&path).with_context(|| format!("reading {}", path.display()))?;
    let mut net = net_from(&data, track.number);
    if let (Some(roads), Some(folder)) = (super::roads::in_use(), path.parent()) {
        roads.extend(&track.region, folder, &mut net, &ob_core::game_fs::read_original_route);
    }
    Ok(net)
}

/// [`road_net`] with the roads of `roads` instead of the mods in use: the
/// editor's own edits on the original's files.
pub fn road_net_with(root: &std::path::Path, track: &Track, roads: Option<&super::roads::RoadNetwork>) -> Result<RoadNet> {
    let path = route_path(root, track);
    let read = &ob_core::game_fs::read_original_route;
    let data = read(&path).with_context(|| format!("reading {}", path.display()))?;
    let Some(roads) = roads else { return Ok(net_from(&data, track.number)) };
    let mut net = net_from(&roads.file(&path, &data, read).unwrap_or(data), track.number);
    roads.extend(&track.region, path.parent().unwrap_or(root), &mut net, read);
    Ok(net)
}

/// [`road_net`] from the file's bytes.
pub fn net_from(data: &[u8], track: u16) -> RoadNet {
    let mut net = ob_asset_format::route_files::road_net(data);
    let n = track as i16;
    net.close_barriers(&[&format!("BARRIERS_{n}"), &format!("PLAYER_BARRIERS_{n}")]);
    net.track = Some(track);
    net
}

/// Why a race cannot be raced: the first checkpoint leg with no way
/// through the network (`Err((k, why))`: leg k → k + 1), else the route.
pub fn check(net: &RoadNet, race: &CustomRace) -> Result<Vec<(usize, u8)>, (usize, String)> {
    if race.checkpoints.len() < 2 {
        return Err((0, "a race needs at least 2 checkpoints".into()));
    }
    let points = closed(race);
    if let Some(route) = net.route(&points, race.kind.loops()) {
        return Ok(route);
    }
    for (k, pair) in points.windows(2).enumerate() {
        if net.route(pair, false).is_none() {
            return Err((k, format!("no road from checkpoint {} to {}", k + 1, (k + 1) % race.checkpoints.len() + 1)));
        }
    }
    Err((0, "the route runs over a road it already took".into()))
}

/// The checkpoints as the route is built through them: a circuit's
/// first again at the end.
fn closed(race: &CustomRace) -> Vec<Vec2> {
    let mut points = race.checkpoints.clone();
    if race.kind.loops() && points.len() > 2 && points.first() != points.last() {
        points.push(points[0]);
    }
    points
}

/// The default start grid behind `start`, facing its heading: 8 slots in
/// rows of two, 7 m between rows and 4 m across (the game's grids are
/// about that), pole on the left.
pub fn default_grid(start: Spot) -> Vec<Spot> {
    let h = start.heading.to_radians();
    let fwd = Vec2::new(h.cos(), h.sin());
    let left = fwd.perp();
    (0..8)
        .map(|k| {
            let row = (k / 2) as f32;
            let side = if k % 2 == 0 { 2.0 } else { -2.0 };
            let at = start.position.truncate() - fwd * (4.0 + row * 7.0) + left * side;
            Spot { position: at.extend(start.position.z), heading: start.heading }
        })
        .collect()
}

/// The race's [`Route`] on `net`. `ground`: the height at a point (the
/// world's ground; the start's own height without one).
pub fn route(net: &RoadNet, race: &CustomRace, ground: &dyn Fn(Vec2) -> Option<f32>) -> Result<Route> {
    let segments = check(net, race).map_err(|(_, why)| anyhow::anyhow!(why))?;
    let loops = race.kind.loops();
    let road: RoadRoute = net.race_road(&segments, loops);
    ensure!(road.length > 1.0, "the route is empty");
    let a = race.checkpoints[0];
    let b = race.checkpoints[1];
    let start = race.start.unwrap_or_else(|| {
        let z = ground(a).unwrap_or(0.0);
        Spot { position: a.extend(z), heading: (b - a).y.atan2((b - a).x).to_degrees() }
    });
    let grid = if race.grid.is_empty() { default_grid(start) } else { race.grid.clone() };
    let grid: Vec<(Vec3, f32)> = grid
        .iter()
        .map(|g| {
            let z = ground(g.position.truncate()).unwrap_or(g.position.z);
            (g.position.truncate().extend(z), g.heading.to_radians())
        })
        .collect();
    let start_at = road.locate_once(start.position.truncate());
    let finish_at = match race.finish {
        _ if loops => start_at,
        Some(f) => road.locate_once(f.position.truncate()),
        // A sprint without a finish marker ends at its last checkpoint.
        None => road.locate_once(*race.checkpoints.last().unwrap()),
    };
    Ok(Route {
        checkpoints: closed(race),
        loops,
        grid,
        start_line: Some(start.position),
        start_heading: Some(line_heading(start)),
        finish_heading: race.finish.map(line_heading).or(Some(line_heading(start)).filter(|_| loops)),
        finish_line: race.finish.map(|f| f.position).or(Some(start.position).filter(|_| loops)),
        road,
        start_at,
        finish_at,
        splits: [None; 3],
        backward: race.backward,
    })
}

/// A start or finish line's heading as the game's own line markers hold
/// it (radians): a turn less than the way the cars face. The format's
/// heading is the way the cars face (degrees around +z from +x, as a grid
/// slot's); the original's `StartLine` marker is a quarter turn clockwise
/// of its grid's `StartingPosition`s on every track (0x4000 of 0x10000),
/// and the race start and ending scenes (0x431990 takes the 0x4000 off
/// again) are placed by it.
pub fn line_heading(spot: Spot) -> f32 {
    (spot.heading - 90.0).to_radians()
}

/// A race that stays this near the base track's own course, metres, is
/// driven on its racing line: the race graph's streets lie up to 22 m off
/// the racing line's middle.
const COURSE: f32 = 25.0;

/// The line the opponents of a race without a drawn AI line drive when its
/// course leaves the base track's own (`base`: that track's route the same
/// way round): the middle of the race's own road. None when the race stays
/// on the base track's course, whose racing line is better than any
/// middle line.
pub fn own_line(route: &Route, base: &Route) -> Option<Vec<Vec2>> {
    let road = &route.road;
    if road.points.len() < 2 || base.road.points.len() < 2 {
        return None;
    }
    let raced = |at: f32| route.loops || (at >= route.start_at - 60.0 && at <= route.finish_at + 10.0);
    let mut leaves = false;
    for (w, at) in road.points.windows(2).zip(road.at.windows(2)) {
        let pieces = (w[0].distance(w[1]) / 10.0).ceil().max(1.0) as usize;
        for k in 0..pieces {
            let t = k as f32 / pieces as f32;
            if !raced(at[0] + (at[1] - at[0]) * t) {
                continue;
            }
            let (d, i) = polyline_distance(&base.road.points, w[0].lerp(w[1], t));
            let way = base.road.points[i + 1] - base.road.points[i];
            leaves |= d > COURSE || (w[1] - w[0]).dot(way) < -0.5 * (w[1] - w[0]).length() * way.length();
        }
    }
    if !leaves {
        return None;
    }
    // Points about as far apart as an AI road's; the line is smoothed through them.
    const APART: f32 = 12.0;
    let mut line: Vec<Vec2> = Vec::new();
    for &p in &road.points {
        if line.last().is_none_or(|l| l.distance(p) >= APART) {
            line.push(p);
        }
    }
    let last = road.points[road.points.len() - 1];
    if route.loops {
        while line.len() > 2 && line[line.len() - 1].distance(line[0]) < APART {
            line.pop();
        }
    } else if line[line.len() - 1] != last {
        line.push(last);
    }
    Some(line)
}

/// A point on the road network: the nearest point of an open segment's
/// centre line to some spot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadPoint {
    /// The point on the centre line.
    pub at: Vec2,
    /// The line's direction there, in the segment's node order.
    pub dir: Vec2,
    pub segment: usize,
    /// How far the spot was from `at`.
    pub distance: f32,
}

/// The point of the network's centre lines nearest `p`, over the segments
/// no closed barrier shuts (the ones a race can use).
pub fn snap(net: &RoadNet, p: Vec2) -> Option<RoadPoint> {
    let mut best: Option<RoadPoint> = None;
    for (k, s) in net.segments.iter().enumerate() {
        if s.barriers.iter().any(|&b| net.closed.get(b).copied().unwrap_or(false)) {
            continue;
        }
        let end = s.end.min(net.nodes.len());
        if end <= s.first {
            continue;
        }
        let mut consider = |a: Vec2, b: Vec2| {
            let ab = b - a;
            let t = if ab.length_squared() > 1e-9 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            let at = a + ab * t;
            let distance = at.distance(p);
            if best.is_none_or(|b| distance < b.distance) {
                best = Some(RoadPoint { at, dir: ab.normalize_or_zero(), segment: k, distance });
            }
        };
        if end - s.first == 1 {
            let a = net.nodes[s.first].0;
            consider(a, a);
        }
        for n in s.first..end - 1 {
            consider(net.nodes[n].0, net.nodes[n + 1].0);
        }
    }
    best
}

/// The distance from `p` to the nearest point of a polyline (infinite for
/// an empty one), and the index of the piece it is on.
pub fn polyline_distance(line: &[Vec2], p: Vec2) -> (f32, usize) {
    let mut best = (f32::INFINITY, 0);
    if line.len() == 1 {
        return (line[0].distance(p), 0);
    }
    for (k, w) in line.windows(2).enumerate() {
        let ab = w[1] - w[0];
        let t = if ab.length_squared() > 1e-9 { ((p - w[0]).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
        let d = (w[0] + ab * t).distance(p);
        if d < best.0 {
            best = (d, k);
        }
    }
    best
}

/// Each checkpoint leg's road on its own (k → k + 1, a circuit's last
/// back to the first): the nodes in driving order, or None when no road
/// leads through. The editor's preview of a race that does not build as a
/// whole.
pub fn legs(net: &RoadNet, race: &CustomRace) -> Vec<Option<Vec<Vec2>>> {
    closed(race).windows(2).map(|pair| net.route(pair, false).map(|r| net.polyline(&r))).collect()
}

/// The grid the race is started on: its own slots, else the default
/// grid behind its start (the start being the first checkpoint facing
/// the second when it has none), as [`route`] makes it.
pub fn effective_grid(race: &CustomRace) -> Vec<Spot> {
    if !race.grid.is_empty() {
        return race.grid.clone();
    }
    match race.start.or_else(|| default_start(race)) {
        Some(start) => default_grid(start),
        None => Vec::new(),
    }
}

/// The start a race without a start line gets: the first checkpoint,
/// facing the second.
pub fn default_start(race: &CustomRace) -> Option<Spot> {
    let (a, b) = (*race.checkpoints.first()?, *race.checkpoints.get(1)?);
    Some(Spot { position: a.extend(0.0), heading: (b - a).y.atan2((b - a).x).to_degrees() })
}
