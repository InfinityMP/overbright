//! The map checks: what keeps a custom race from being raced (errors, they block Test race), what is likely a
//! mistake (warnings) and what is fine (info), each with the spot "Show" takes the camera to and, where one
//! exists, a one-click fix ("Try base track N", "Snap grid to road").
//!
//! The checks are pure functions of the mod and the base tracks' road networks: the map editor's Validation tab
//! shows them and the command-line tool runs them (`checks run`). Whether a race was tested since its last change
//! is kept in the mod's `.editor/tested.txt` ([`Tested`]); the mod's exports leave it out.

use std::collections::HashMap;
use std::path::Path;

use glam::{Vec2, Vec3};

use crate::session::Level;
use ob_formats::formats::roads::RoadNet;
use ob_map::tools::map::format::{
    CollisionEdit, CustomRace, MAX_CHECKPOINTS, MAX_GRID, MAX_LAPS, MapMod, Spot, valid_id,
};
use ob_map::tools::map::ops::{RacePart, RacePoint};
use ob_map::tools::map::race::{self, RoadPoint};

/// A grid slot or a start / finish line further than this from the base
/// track's road network is reported. The network's line need not run in
/// the middle of the road: the game's own grids lie up to about 19 m from
/// it on wide streets (all but four of its 98 race tracks within 20 m).
pub const OFF_ROAD_M: f32 = 20.0;
/// A checkpoint further than this from the road network: the route is
/// built from the road node nearest it, likely not the road meant.
pub const CHECKPOINT_OFF_ROAD_M: f32 = 25.0;
/// Checkpoints closer together than this are likely a double click.
pub const CLOSE_M: f32 = 30.0;
/// Checkpoints further apart than this leave the route to the network's
/// shortest way, which may not be the road meant.
pub const FAR_M: f32 = 1500.0;
/// A grid slot moved onto the road keeps at most this much of its offset
/// across the road (two cars side by side).
const GRID_SIDE_M: f32 = 2.0;
/// A start or finish line or a grid slot higher than this above the floor under it: the cars drop at the start.
pub const ABOVE_FLOOR_M: f32 = 2.0;
/// The file in the mod's `.editor/` folder that records the tested races.
pub const TESTED_FILE: &str = ob_map::tools::map::store::TESTED;

/// A one-click fix of a validation entry.
#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    /// Race on this base track instead: its barriers leave the route open.
    TryTrack(u16),
    /// Move the grid slots that are off the road onto it.
    SnapGrid,
    /// Move the start line onto the road, along it.
    SnapStart,
    /// Move the finish line onto the route, along it.
    SnapFinish,
    /// Turn the start line (and the grid slots facing its old way) to the
    /// route's driving direction there.
    TurnStart,
    /// Run the race the other way round on its base track (true: Backward).
    Direction(bool),
    /// Laps into the range the mode allows.
    Laps(u32),
    /// A free id.
    Rename(String),
}

impl Fix {
    /// The button's label.
    pub fn label(&self) -> String {
        match self {
            Fix::TryTrack(t) => format!("Try base track {t}"),
            Fix::SnapGrid => "Snap grid to road".into(),
            Fix::SnapStart => "Snap start to road".into(),
            Fix::SnapFinish => "Snap finish to route".into(),
            Fix::TurnStart => "Turn start along route".into(),
            Fix::Direction(true) => "Switch to Backward".into(),
            Fix::Direction(false) => "Switch to Forward".into(),
            Fix::Laps(n) => format!("Set laps to {n}"),
            Fix::Rename(id) => format!("Rename to {id}"),
        }
    }
}

/// One validation entry with what the panel needs beyond [`Issue`].
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub level: Level,
    /// A passed check (shown with a tick).
    pub ok: bool,
    pub text: String,
    pub race: Option<usize>,
    /// The race part to select on Show.
    pub point: Option<RacePoint>,
    /// The spot to show (x, y; the panel puts it on the ground).
    pub at: Option<Vec2>,
    pub fix: Option<Fix>,
    /// The drawn wall or ground the entry names (its id): Show selects it.
    pub wall: Option<String>,
    /// The placement (index in the world) the entry is about: Show selects it.
    pub prop: Option<usize>,
    /// The kind of finding, for scripts (`prop_floating`, `wall_across_road` …); None for the older entries.
    pub code: Option<&'static str>,
}

impl Check {
    fn new(level: Level, race: usize, text: String) -> Check {
        Check {
            level,
            ok: false,
            text,
            race: Some(race),
            point: None,
            at: None,
            fix: None,
            wall: None,
            prop: None,
            code: None,
        }
    }

    /// An entry of the mod as a whole (its drawn and removed collision), not of one race.
    pub fn general(level: Level, text: String, at: Vec2) -> Check {
        Check {
            level,
            ok: false,
            text,
            race: None,
            point: None,
            at: Some(at),
            fix: None,
            wall: None,
            prop: None,
            code: None,
        }
    }

    /// Name the drawn wall or ground the entry is about.
    pub fn wall(mut self, id: &str) -> Check {
        self.wall = Some(id.to_string());
        self
    }

    fn at(mut self, at: Vec2, point: Option<RacePoint>) -> Check {
        (self.at, self.point) = (Some(at), point);
        self
    }

    fn fix(mut self, fix: Fix) -> Check {
        self.fix = Some(fix);
        self
    }
}

fn point(part: RacePart, index: usize) -> Option<RacePoint> {
    Some(RacePoint { part, index })
}

/// The races tested and what each was when it was: a fingerprint of the
/// parts that change how it races (not its name).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tested(pub HashMap<String, u64>);

impl Tested {
    /// The record of the mod folder `dir` (empty when there is none).
    pub fn load(dir: &Path) -> Tested {
        let text = std::fs::read_to_string(dir.join(TESTED_FILE)).unwrap_or_default();
        Tested(
            text.lines()
                .filter_map(|l| {
                    let (id, h) = l.trim().split_once(' ')?;
                    Some((id.to_string(), u64::from_str_radix(h.trim(), 16).ok()?))
                })
                .collect(),
        )
    }

    /// Whether `race` was tested as it is now.
    pub fn is_tested(&self, race: &CustomRace) -> bool {
        self.0.get(&race.id) == Some(&fingerprint(race))
    }

    /// Record `race` as tested and write the record (atomically) to `dir`.
    pub fn mark(&mut self, dir: &Path, race: &CustomRace) -> std::io::Result<()> {
        self.0.insert(race.id.clone(), fingerprint(race));
        let mut ids: Vec<_> = self.0.iter().collect();
        ids.sort();
        let text: String = ids.iter().map(|(id, h)| format!("{id} {h:016x}\n")).collect();
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("{TESTED_FILE}.tmp"));
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, dir.join(TESTED_FILE))?;
        Ok(())
    }
}

/// Record `race` of the mod folder `dir` as tested (after a test run that
/// finished it).
pub fn mark_tested(dir: &Path, race: &CustomRace) -> std::io::Result<()> {
    Tested::load(dir).mark(dir, race)
}

/// FNV-1a over what makes the race drive the way it does.
pub fn fingerprint(r: &CustomRace) -> u64 {
    let mut text = format!(
        "{} {} {:?} {} {:?} {:?} {:?} {:?}",
        r.track, r.backward, r.kind, r.laps, r.checkpoints, r.grid, r.start, r.finish
    );
    // Only a race with an AI line adds to it, so the others keep the fingerprints they were marked tested with.
    if !r.ai_line.is_empty() {
        text += &format!(" ai {:?}", r.ai_line);
    }
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

fn km(m: f32) -> String {
    if m >= 1000.0 { format!("{:.1} km", m / 1000.0) } else { format!("{m:.0} m") }
}

/// What a custom race is limited to: the base track's road network covers
/// only the area around that track's own race (docs/original/tracing/ai-lanes.md),
/// never the whole region.
pub const AREA_NOTE: &str = "a race uses only its base track's roads";

/// The size of the area `net`'s roads cover ("1.2 km × 800 m").
pub fn area(net: &RoadNet) -> Option<String> {
    let mut it = net.nodes.iter().map(|&(p, _)| p);
    let first = it.next()?;
    let (lo, hi) = it.fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p)));
    let d = hi - lo;
    Some(format!("{} × {}", km(d.x), km(d.y)))
}

/// A free race id like `base`, `base-2`, ….
pub fn free_id(map: &MapMod, base: &str) -> String {
    let base: String = base
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let base = if base.is_empty() { "race".to_string() } else { base };
    let taken = |id: &str| map.races.iter().filter(|r| r.id == id).count();
    if taken(&base) == 0 {
        return base;
    }
    (2..).map(|n| format!("{base}-{n}")).find(|id| taken(id) == 0).unwrap()
}

/// The checks of race `k` of `map`. `net`: its base track's network
/// (None: unreadable); `others`: the region's other race tracks' networks,
/// tried when a leg has no road.
pub fn race_checks(
    map: &MapMod,
    k: usize,
    net: Option<&RoadNet>,
    others: &[(u16, &RoadNet)],
    tested: &Tested,
) -> Vec<Check> {
    let r = &map.races[k];
    let name = if r.name.is_empty() { r.id.as_str() } else { r.name.as_str() };
    let mut out = Vec::new();
    let first = r.checkpoints.first().copied().or(r.start.map(|s| s.position.truncate()));
    let err = |text: String| Check::new(Level::Error, k, format!("{name}: {text}"));
    let warn = |text: String| Check::new(Level::Warning, k, format!("{name}: {text}"));

    if !valid_id(&r.id) {
        out.push(
            err(format!("the id `{}` may only hold a-z, 0-9, - and _", r.id)).fix(Fix::Rename(free_id(map, &r.id))),
        );
    } else if map.races.iter().take(k).any(|o| o.id == r.id) {
        out.push(err(format!("the id `{}` is used by an earlier race", r.id)).fix(Fix::Rename(free_id(map, &r.id))));
    }
    if r.kind.loops() && !(1..=MAX_LAPS).contains(&r.laps) {
        out.push(
            err(format!("{} laps; a circuit runs 1 to {MAX_LAPS}", r.laps)).fix(Fix::Laps(r.laps.clamp(1, MAX_LAPS))),
        );
    } else if !r.kind.loops() && r.laps != 1 {
        out.push(warn(format!("{} laps on a {} (it runs once)", r.laps, r.kind.name())).fix(Fix::Laps(1)));
    }
    if r.checkpoints.len() > MAX_CHECKPOINTS {
        out.push(err(format!("{} checkpoints; a race holds at most {MAX_CHECKPOINTS}", r.checkpoints.len())));
    }
    if r.grid.len() > MAX_GRID {
        out.push(err(format!("{} grid slots; a grid holds at most {MAX_GRID}", r.grid.len())));
    }
    if r.checkpoints.len() < 2 {
        let mut c = err(format!("{} checkpoint(s); a race needs at least 2", r.checkpoints.len()));
        if let Some(at) = first {
            c = c.at(at, point(RacePart::Checkpoint, 0));
        }
        out.push(c);
    }
    for (i, w) in r.checkpoints.windows(2).enumerate() {
        let d = w[0].distance(w[1]);
        if d < CLOSE_M {
            out.push(
                warn(format!("checkpoints {} and {} are {d:.0} m apart", i + 1, i + 2))
                    .at(w[1], point(RacePart::Checkpoint, i + 1)),
            );
        } else if d > FAR_M {
            out.push(
                warn(format!(
                    "checkpoints {} and {} are {} apart; the route between takes the shortest road",
                    i + 1,
                    i + 2,
                    km(d)
                ))
                .at(w[1], point(RacePart::Checkpoint, i + 1)),
            );
        }
    }
    let Some(net) = net else {
        out.push(err(format!("base track {} has no road network", r.track)));
        return out;
    };
    let near = |p: Vec2| race::snap(net, p);
    for (i, &c) in r.checkpoints.iter().enumerate() {
        if let Some(rp) = near(c).filter(|rp| rp.distance > CHECKPOINT_OFF_ROAD_M) {
            out.push(
                warn(format!(
                    "checkpoint {} is {:.0} m from base track {}'s roads; {AREA_NOTE}",
                    i + 1,
                    rp.distance,
                    r.track
                ))
                .at(c, point(RacePart::Checkpoint, i)),
            );
        }
    }

    // The route.
    let mut road: Option<Vec<Vec2>> = None;
    if r.checkpoints.len() >= 2 {
        match race::check(net, r) {
            Err((leg, why)) => {
                let a = r.checkpoints[leg.min(r.checkpoints.len() - 1)];
                let n = r.checkpoints.len();
                let pair = [a, r.checkpoints[(leg + 1) % n]];
                let mut open = net.clone();
                open.closed.iter_mut().for_each(|c| *c = false);
                let barrier = why.starts_with("no road")
                    && net.route(&pair, false).is_none()
                    && open.route(&pair, false).is_some();
                let text = if barrier {
                    format!("{why}: a race barrier of track {} closes it", r.track)
                } else if why.starts_with("no road") {
                    format!("{why} on base track {}'s roads; {AREA_NOTE}", r.track)
                } else {
                    why
                };
                let mut c = err(text).at(a, point(RacePart::Checkpoint, leg));
                // Only a track whose own roads reach every checkpoint: a
                // route that builds from far-off road nodes is not the race.
                let reaches = |o: &RoadNet| {
                    r.checkpoints
                        .iter()
                        .all(|&c| race::snap(o, c).is_some_and(|rp| rp.distance <= CHECKPOINT_OFF_ROAD_M))
                };
                if let Some((t, _)) =
                    others.iter().find(|(t, o)| *t != r.track && reaches(o) && race::check(o, r).is_ok())
                {
                    c = c.fix(Fix::TryTrack(*t));
                }
                out.push(c);
            }
            Ok(_) => match race::route(net, r, &|_| None) {
                Ok(route) => {
                    let mut c = Check::new(
                        Level::Info,
                        k,
                        format!(
                            "{name}: {} on track {}, {}{}, {} checkpoints; it stays on that track's roads{}",
                            r.kind.name(),
                            r.track,
                            km(route.road.length),
                            if r.kind.loops() { " a lap" } else { "" },
                            r.checkpoints.len(),
                            area(net).map_or(String::new(), |a| format!(" (an area of {a})"))
                        ),
                    );
                    c.ok = true;
                    out.push(c);
                    road = Some(route.road.points.clone());
                }
                Err(e) => out.push(err(format!("{e}")).at(r.checkpoints[0], point(RacePart::Checkpoint, 0))),
            },
        }
    }

    // Start line and grid.
    if let Some(s) = r.start {
        let p = s.position.truncate();
        if let Some(rp) = near(p).filter(|rp| rp.distance > OFF_ROAD_M) {
            out.push(
                warn(format!("the start line is {:.0} m from the road network", rp.distance))
                    .at(p, point(RacePart::Start, 0))
                    .fix(Fix::SnapStart),
            );
        } else if let Some(d) = road.as_deref().map(|l| race::polyline_distance(l, p).0).filter(|&d| d > OFF_ROAD_M) {
            out.push(
                warn(format!("the start line is {d:.0} m from the route"))
                    .at(p, point(RacePart::Start, 0))
                    .fix(Fix::SnapStart),
            );
        } else if let Some(off) = road.as_deref().and_then(|l| start_off_route(l, s)).filter(|o| o.abs() > TURNED_DEG) {
            out.push(
                warn(format!(
                    "the start line faces {:.0}° {} of the route's direction, so the cars start {}",
                    off.abs(),
                    if off > 0.0 { "left" } else { "right" },
                    if off.abs() > 135.0 { "against the race" } else { "across the road" }
                ))
                .at(p, point(RacePart::Start, 0))
                .fix(Fix::TurnStart),
            );
        }
    }
    let grid = race::effective_grid(r);
    let off: Vec<(usize, f32)> = grid
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            near(g.position.truncate()).filter(|rp| rp.distance > OFF_ROAD_M).map(|rp| (i, rp.distance))
        })
        .collect();
    if let Some(&(i, d)) = off.first() {
        let text = if off.len() == 1 {
            format!("grid slot {} is {d:.0} m from the road network", i + 1)
        } else {
            format!(
                "grid slots {} are off the road network",
                off.iter().map(|o| (o.0 + 1).to_string()).collect::<Vec<_>>().join(", ")
            )
        };
        out.push(warn(text).at(grid[i].position.truncate(), point(RacePart::Grid, i)).fix(Fix::SnapGrid));
    }

    // The AI line: one point is no line, and the opponents drive the base track's.
    if r.ai_line.len() == 1 {
        out.push(
            warn("the AI line has 1 point; it needs 2 or more, and with fewer the opponents drive the base track's line".into())
                .at(r.ai_line[0], point(RacePart::AiLine, 0)),
        );
    }

    // The finish.
    if let Some(f) = r.finish.filter(|_| !r.kind.loops()) {
        let p = f.position.truncate();
        if let Some(line) = road.as_deref() {
            let (d, piece) = race::polyline_distance(line, p);
            let (_, last_piece) = race::polyline_distance(line, *r.checkpoints.last().unwrap());
            if d > OFF_ROAD_M {
                out.push(
                    warn(format!("the finish line is {d:.0} m from the route"))
                        .at(p, point(RacePart::Finish, 0))
                        .fix(Fix::SnapFinish),
                );
            } else if piece < last_piece {
                out.push(
                    warn("the finish line comes before the last checkpoint".into()).at(p, point(RacePart::Finish, 0)),
                );
            }
        }
    }
    // A drawn wall across the route: the cars hit it (a wall on a bridge over the route is told too; the route
    // has no heights).
    if let Some(line) = road.as_deref() {
        for e in &map.collision {
            let CollisionEdit::Wall { id, from, to, .. } = e else { continue };
            if let Some(at) = crossing(line, from.truncate(), to.truncate()) {
                out.push(warn(format!("the drawn wall {id} crosses the route; the cars run into it")).at(at, None).wall(id));
            }
        }
    }
    if road.is_some() && out.iter().all(|c| c.level == Level::Info) {
        let mut parts = Vec::new();
        if r.start.is_some() {
            parts.push("start line on the route".to_string());
        }
        if r.finish.is_some() && !r.kind.loops() {
            parts.push("finish line after the last checkpoint".to_string());
        }
        parts.push(format!("{} grid slots", grid.len()));
        let mut c = Check::new(Level::Info, k, format!("{name}: {}", parts.join(", ")));
        c.ok = true;
        out.push(c);
    }
    let mut t = Check::new(
        Level::Info,
        k,
        if tested.is_tested(r) {
            format!("{name}: tested")
        } else {
            format!("{name}: not tested since the last change")
        },
    );
    t.ok = tested.is_tested(r);
    out.push(t);
    out
}

/// Every race's checks, errors first. `nets` holds the base tracks'
/// networks read so far; `region_tracks` the region's race tracks, whose
/// networks (where read) are tried for broken routes.
pub fn checks(
    map: &MapMod,
    nets: &HashMap<u16, Option<RoadNet>>,
    region_tracks: &[u16],
    tested: &Tested,
) -> Vec<Check> {
    let others: Vec<(u16, &RoadNet)> =
        region_tracks.iter().filter_map(|t| nets.get(t).and_then(|n| n.as_ref()).map(|n| (*t, n))).collect();
    let mut out: Vec<Check> = (0..map.races.len())
        .flat_map(|k| race_checks(map, k, nets.get(&map.races[k].track).and_then(|n| n.as_ref()), &others, tested))
        .collect();
    out.sort_by_key(|c| (std::cmp::Reverse(c.level), c.ok));
    out
}

/// The checks that need the region's world: a start or finish line or grid slot with no floor under it (the cars
/// fall through the world), or high above it. `under(q)`: the highest floor at or below `q`, None with none
/// (`World::road_height_below`); each point is looked under from 1 m above it, as the game puts its own start-grid
/// markers. A world with no floor at all (not read) gets none of these checks: the caller leaves them out.
pub fn floor_checks(map: &MapMod, under: &dyn Fn(Vec3) -> Option<f32>) -> Vec<Check> {
    let mut out = Vec::new();
    for (k, r) in map.races.iter().enumerate() {
        let name = if r.name.is_empty() { r.id.as_str() } else { r.name.as_str() };
        let mut spots: Vec<(RacePart, usize, Spot)> = Vec::new();
        spots.extend(r.start.map(|s| (RacePart::Start, 0, s)));
        spots.extend(r.finish.map(|s| (RacePart::Finish, 0, s)));
        spots.extend(r.grid.iter().enumerate().map(|(i, s)| (RacePart::Grid, i, *s)));
        for (part, i, s) in spots {
            let what = match part {
                RacePart::Start => "the start line".to_string(),
                RacePart::Finish => "the finish line".to_string(),
                _ => format!("grid slot {}", i + 1),
            };
            let p = s.position;
            let c = match under(p + Vec3::Z) {
                None => {
                    let top = under(Vec3::new(p.x, p.y, 1.0e6));
                    let where_ = top.map_or_else(
                        || "there is no road at this place".to_string(),
                        |z| format!("the road is {:.0} m above it", z - p.z),
                    );
                    // The cars stand on the start line and the grid; the finish line is only crossed.
                    let (level, tail) = match part {
                        RacePart::Finish => (Level::Warning, ""),
                        _ => (Level::Error, "; the cars fall through the world"),
                    };
                    Check::new(level, k, format!("{name}: {what} has no floor under it ({where_}){tail}"))
                }
                Some(z) if p.z - z > ABOVE_FLOOR_M => {
                    Check::new(Level::Warning, k, format!("{name}: {what} is {:.0} m above the floor", p.z - z))
                }
                Some(_) => continue,
            };
            out.push(c.at(p.truncate(), point(part, i)));
        }
    }
    out
}

/// The checks of the mod's drawn and removed collision that need the region's world (docs/modding/map-editor.md
/// "Removed and drawn collision"): a drawn wall standing above the floor at an end (the cars drive under it, as
/// `under` in [`floor_checks`]); `unmatched`: the removed walls the region's collision does not have (removing
/// them does nothing); `outside`: drawn faces outside the region's collision area (the game leaves them out),
/// both as the world reports them after applying the mod (`PropCollision::unmatched_at`, `outside_at`).
pub fn collision_checks(
    map: &MapMod,
    under: &dyn Fn(Vec3) -> Option<f32>,
    unmatched: &[Vec3],
    outside: &[Vec3],
) -> Vec<Check> {
    let mut out = Vec::new();
    for e in &map.collision {
        let CollisionEdit::Wall { id, from, to, .. } = e else { continue };
        let high = [from, to].into_iter().map(|p| (p, under(*p + Vec3::Z).map(|z| p.z - z))).find(|(_, h)| match h {
            Some(h) => *h > ABOVE_FLOOR_M,
            None => true,
        });
        if let Some((p, h)) = high {
            let text = match h {
                Some(h) => {
                    format!("The drawn wall {id} stands {h:.0} m above the floor at one end; cars drive under it")
                }
                None => format!("The drawn wall {id} has no floor under one end; cars may drive under it"),
            };
            out.push(Check::general(Level::Warning, text, p.truncate()).wall(id));
        }
    }
    for p in unmatched {
        out.push(Check::general(
            Level::Warning,
            "A removed wall is not in this region's collision (the game's files differ from the ones it was removed \
             from); removing it does nothing"
                .into(),
            p.truncate(),
        ));
    }
    // One entry per drawn wall or ground with a face outside, at that face.
    let mut told = std::collections::HashSet::new();
    for p in outside {
        let owner = map.collision.iter().find(|e| {
            ob_map::tools::map::draw::faces(e).iter().any(|f| {
                let n = if f.quad { 4 } else { 3 };
                (f.corners[..n].iter().copied().sum::<Vec3>() / n as f32).distance(*p) < 0.01
            })
        });
        let Some(e) = owner else { continue };
        let id = e.id().unwrap_or_default().to_string();
        if !told.insert(id.clone()) {
            continue;
        }
        let what = if matches!(e, CollisionEdit::Wall { .. }) { "wall" } else { "ground" };
        out.push(Check::general(
            Level::Warning,
            format!(
                "The drawn {what} {id} is partly outside the region's collision area; the game leaves that part out"
            ),
            p.truncate(),
        )
        .wall(&id));
    }
    out
}

/// Where segment `a` → `b` first crosses `line` (None: it does not).
pub(crate) fn crossing(line: &[Vec2], a: Vec2, b: Vec2) -> Option<Vec2> {
    let d = b - a;
    line.windows(2).find_map(|w| {
        let e = w[1] - w[0];
        let den = d.perp_dot(e);
        if den.abs() < 1e-6 {
            return None;
        }
        let q = w[0] - a;
        let (t, u) = (q.perp_dot(e) / den, q.perp_dot(d) / den);
        ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| a + d * t)
    })
}

/// Whether any of `checks` blocks Test race for race `k`.
pub fn blocks(checks: &[Check], k: usize) -> bool {
    checks.iter().any(|c| c.race == Some(k) && c.level == Level::Error)
}

/// A spot moved onto the road at `rp`, its heading along the road in the
/// way nearer its old one.
pub fn along_road(spot: Spot, rp: RoadPoint, z: f32) -> Spot {
    let h = spot.heading.to_radians();
    let dir = if rp.dir.dot(Vec2::new(h.cos(), h.sin())) >= 0.0 { rp.dir } else { -rp.dir };
    let heading = if dir == Vec2::ZERO { spot.heading } else { dir.y.atan2(dir.x).to_degrees() };
    Spot { position: rp.at.extend(z), heading }
}

/// A start line facing further than this off the route's direction (degrees)
/// starts its cars across the road or against the race.
const TURNED_DEG: f32 = 45.0;

/// The route's driving direction at the piece of `line` nearest `p`.
fn route_dir(line: &[Vec2], p: Vec2) -> Option<Vec2> {
    let (_, i) = race::polyline_distance(line, p);
    let d = (*line.get(i + 1)? - line[i]).normalize_or_zero();
    (d != Vec2::ZERO).then_some(d)
}

/// How far `start` faces off the route's driving direction where it is
/// (degrees, −180..180, positive to the left).
fn start_off_route(line: &[Vec2], start: Spot) -> Option<f32> {
    let dir = route_dir(line, start.position.truncate())?;
    let along = dir.y.atan2(dir.x).to_degrees();
    Some((start.heading - along + 540.0).rem_euclid(360.0) - 180.0)
}

/// Apply `fix` to race `k` of `map` (the pure part of [`apply`]).
/// `net`: the race's road network; `ground`: heights for moved spots.
pub fn fix_race(map: &mut MapMod, k: usize, fix: &Fix, net: Option<&RoadNet>, ground: &dyn Fn(Vec2) -> f32) -> bool {
    let Some(r) = map.races.get_mut(k) else { return false };
    match fix {
        Fix::TryTrack(t) => r.track = *t,
        Fix::Laps(n) => r.laps = *n,
        Fix::Direction(back) => r.backward = *back,
        Fix::Rename(id) => r.id = id.clone(),
        Fix::SnapStart => {
            let (Some(net), Some(s)) = (net, r.start) else { return false };
            let Some(rp) = race::snap(net, s.position.truncate()) else { return false };
            r.start = Some(along_road(s, rp, ground(rp.at)));
        }
        Fix::TurnStart => {
            let (Some(net), Some(s)) = (net, r.start) else { return false };
            let Some(line) = race::route(net, r, &|_| None).ok().map(|route| route.road.points) else { return false };
            let Some(dir) = route_dir(&line, s.position.truncate()) else { return false };
            let heading = dir.y.atan2(dir.x).to_degrees();
            // The race's own grid slots that faced the start's old way turn
            // with it, each about its own place.
            for g in &mut r.grid {
                if ((g.heading - s.heading + 540.0).rem_euclid(360.0) - 180.0).abs() < 1.0 {
                    g.heading = heading;
                }
            }
            r.start = Some(Spot { heading, ..s });
        }
        Fix::SnapFinish => {
            let (Some(net), Some(f)) = (net, r.finish) else { return false };
            let line = race::route(net, r, &|_| None).ok().map(|route| route.road.points);
            let p = f.position.truncate();
            let rp = match line.as_deref() {
                Some(l) if l.len() >= 2 => {
                    let (_, i) = race::polyline_distance(l, p);
                    let (a, b) = (l[i], l[i + 1]);
                    let ab = b - a;
                    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
                    let at = a + ab * t;
                    RoadPoint { at, dir: ab.normalize_or_zero(), segment: 0, distance: at.distance(p) }
                }
                _ => match race::snap(net, p) {
                    Some(rp) => rp,
                    None => return false,
                },
            };
            // Along the route's driving direction.
            let heading = if rp.dir == Vec2::ZERO { f.heading } else { rp.dir.y.atan2(rp.dir.x).to_degrees() };
            r.finish = Some(Spot { position: rp.at.extend(ground(rp.at)), heading });
        }
        Fix::SnapGrid => {
            let Some(net) = net else { return false };
            if r.grid.is_empty() {
                // The default grid follows the start: put the start on the road.
                let Some(s) = r.start.or_else(|| race::default_start(r)) else { return false };
                let Some(rp) = race::snap(net, s.position.truncate()) else { return false };
                r.start = Some(along_road(s, rp, ground(rp.at)));
                let still_off = race::effective_grid(r)
                    .iter()
                    .any(|g| race::snap(net, g.position.truncate()).is_some_and(|rp| rp.distance > OFF_ROAD_M));
                if !still_off {
                    return true;
                }
                r.grid = race::effective_grid(r);
            }
            for g in &mut r.grid {
                let p = g.position.truncate();
                let Some(rp) = race::snap(net, p).filter(|rp| rp.distance > OFF_ROAD_M) else { continue };
                let across = rp.dir.perp();
                let side = (p - rp.at).dot(across).clamp(-GRID_SIDE_M, GRID_SIDE_M);
                let at = rp.at + across * side;
                g.position = at.extend(ground(at));
            }
        }
    }
    true
}

#[cfg(test)]
mod floor_tests {
    use super::*;
    use ob_map::tools::map::format::RaceKind;

    /// A road at z = 12 for 100 m around the origin, nothing anywhere else.
    fn road(q: Vec3) -> Option<f32> {
        (q.x.abs() < 100.0 && q.z >= 12.0).then_some(12.0)
    }

    #[test]
    fn a_point_with_no_floor_under_it_is_flagged() {
        let spot = |x: f32, z: f32| Spot { position: Vec3::new(x, 0.0, z), heading: 0.0 };
        let mut r = CustomRace::new("r", 4001, RaceKind::Sprint);
        r.start = Some(spot(0.0, 0.0));
        r.finish = Some(spot(50.0, 12.4));
        r.grid = vec![spot(-10.0, 20.0), spot(500.0, 0.0), spot(-20.0, 12.0)];
        let map = MapMod { races: vec![r], ..MapMod::default() };
        let c = floor_checks(&map, &road);
        let texts: Vec<(Level, &str)> = c.iter().map(|c| (c.level, c.text.as_str())).collect();
        assert_eq!(
            texts,
            vec![
                (
                    Level::Error,
                    "r: the start line has no floor under it (the road is 12 m above it); the cars fall through the \
                     world"
                ),
                (Level::Warning, "r: grid slot 1 is 8 m above the floor"),
                (
                    Level::Error,
                    "r: grid slot 2 has no floor under it (there is no road at this place); the cars fall through the \
                     world"
                ),
            ]
        );
        assert_eq!(c[0].point, Some(RacePoint { part: RacePart::Start, index: 0 }));
        assert_eq!(c[2].at, Some(Vec2::new(500.0, 0.0)), "Show goes there");
    }

    #[test]
    fn drawn_walls_above_the_floor_unmatched_removals_and_faces_outside_are_flagged() {
        let wall = |id: &str, x: f32, z: f32| CollisionEdit::Wall {
            id: id.into(),
            region: "L4RA".into(),
            from: Vec3::new(x, 0.0, z),
            to: Vec3::new(x, 10.0, z),
            height: 2.0,
            surface: 0,
        };
        let ground = CollisionEdit::Ground {
            id: "ground-1".into(),
            region: "L4RA".into(),
            outline: vec![Vec3::new(0.0, 0.0, 12.0), Vec3::new(10.0, 0.0, 12.0), Vec3::new(0.0, 10.0, 12.0)],
            surface: 0,
        };
        let map = MapMod {
            collision: vec![
                wall("wall-1", 0.0, 12.0),
                wall("wall-2", 10.0, 20.0),
                wall("wall-3", 500.0, 0.0),
                ground.clone(),
            ],
            ..MapMod::default()
        };
        let face = ob_map::tools::map::draw::faces(&ground)[0];
        let outside = [face.corners[..3].iter().copied().sum::<Vec3>() / 3.0];
        let unmatched = [Vec3::new(5.0, 5.0, 12.0)];
        let c = collision_checks(&map, &road, &unmatched, &outside);
        let texts: Vec<&str> = c.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(
            texts,
            vec![
                "The drawn wall wall-2 stands 8 m above the floor at one end; cars drive under it",
                "The drawn wall wall-3 has no floor under one end; cars may drive under it",
                "A removed wall is not in this region's collision (the game's files differ from the ones it was \
                 removed from); removing it does nothing",
                "The drawn ground ground-1 is partly outside the region's collision area; the game leaves that part out",
            ]
        );
        assert!(c.iter().all(|c| c.level == Level::Warning && c.race.is_none() && c.at.is_some()));
        assert_eq!(c[2].at, Some(Vec2::new(5.0, 5.0)), "Show goes to the removed wall");
        // The entries about a drawn wall or ground name it, so Show selects it; the removed wall has none to name.
        let named: Vec<Option<&str>> = c.iter().map(|c| c.wall.as_deref()).collect();
        assert_eq!(named, vec![Some("wall-2"), Some("wall-3"), None, Some("ground-1")]);
    }
}

#[cfg(test)]
mod direction_tests {
    use super::*;
    use ob_map::tools::map::format::RaceKind;

    #[test]
    fn the_direction_fix_switches_the_race_both_ways() {
        let mut map = MapMod { races: vec![CustomRace::new("r", 4001, RaceKind::Sprint)], ..MapMod::default() };
        assert!(fix_race(&mut map, 0, &Fix::Direction(true), None, &|_| 0.0));
        assert!(map.races[0].backward);
        assert_eq!(Fix::Direction(true).label(), "Switch to Backward");
        assert!(fix_race(&mut map, 0, &Fix::Direction(false), None, &|_| 0.0));
        assert!(!map.races[0].backward);
        assert_eq!(Fix::Direction(false).label(), "Switch to Forward");
    }
}
