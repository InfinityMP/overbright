//! A race from a driven line: Studio turns a recorded run's line into a custom race (docs/modding/studio.md,
//! "Runs"): the start where the run began, the finish where it ended, checkpoints along the line at the road's
//! junctions or every so many metres, in the direction the run went. The race is an ordinary one, edited in the
//! race editor afterwards. It reads the run and the road; nothing is written here.

use glam::{Vec2, Vec3};

use super::ghost::GhostRun;
use ob_formats::formats::road_data::RoadNet;
use crate::tools::map::format::{CustomRace, MAX_LAPS, RaceKind, Spot, valid_id};
use crate::tools::map::ops::{Op, RacePart, max_points};
use crate::tools::map::race::{self, polyline_distance};

/// The closest two checkpoints (and a checkpoint and the start or the finish) are put, m.
pub const MIN_GAP: f32 = 50.0;
/// Without a closer junction a checkpoint is put at least this often, m (junction mode).
pub const MAX_GAP: f32 = 400.0;
/// A junction counts for the line when the line passes within this, m.
pub const JUNCTION_REACH: f32 = 15.0;
/// The shortest and the longest step of `--every`, m.
pub const EVERY: (f32, f32) = (MIN_GAP, 2000.0);
/// A line is shorter than this, m, and no race.
pub const MIN_LENGTH: f32 = 100.0;
/// A run that ends this close to where it began, m, is a circuit.
const LOOP_CLOSE: f32 = 40.0;
/// A driven point farther than this, m, from the race's route is a line the track's road does not carry.
pub const ON_ROAD: f32 = 25.0;

/// Where the checkpoints go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spacing {
    /// At the road's junctions the line passes ([`MIN_GAP`] apart at the least, one at least every [`MAX_GAP`]).
    Junctions,
    /// Every this many metres of the line.
    Every(f32),
}

/// What the race is made with.
#[derive(Clone, Debug)]
pub struct Options {
    /// The race's id (`a-z`, `0-9`, `-`, `_`).
    pub id: String,
    pub name: String,
    /// The base track; the run's own when it was of a race (its header), else it has to be given.
    pub track: Option<u16>,
    pub spacing: Spacing,
    /// The mode; else a circuit when the run came back to its start and a sprint when not.
    pub kind: Option<RaceKind>,
    /// The base track's backward lanes (the way the run goes round is the checkpoints' order; this is only the
    /// track's own side).
    pub backward: bool,
}

/// The race and what was found making it.
#[derive(Clone, Debug)]
pub struct Made {
    pub race: CustomRace,
    /// The driven line's length, m.
    pub length: f32,
    /// With the road at hand: the farthest a driven point is from the race's route, m.
    pub off_route: Option<f32>,
}

/// The line the run drove: its player's car from the start (the first tick of the clock at 0 or later) to where it
/// last moved, one point at least a metre from the last.
pub fn driven_line(run: &GhostRun) -> Vec<(Vec3, f32)> {
    let moving = run.poses.iter().rposition(|p| p.car.speed > 1.0).unwrap_or(run.poses.len().saturating_sub(1));
    let first = run.poses.iter().position(|p| p.time >= 0.0).unwrap_or(0);
    let mut line: Vec<(Vec3, f32)> = Vec::new();
    for p in run.poses.iter().take(moving + 1).skip(first) {
        let at = p.car.position;
        if line.last().is_none_or(|l| l.0.truncate().distance(at.truncate()) >= 1.0) {
            line.push((at, p.car.speed));
        }
    }
    line
}

/// The road's junctions: the end of a segment that branches (two exits or more), where it ends.
pub fn junctions(net: &RoadNet) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::new();
    for s in &net.segments {
        if s.end <= s.first || s.end > net.nodes.len() {
            continue;
        }
        for (k, node) in [(0, s.first), (1, s.end - 1)] {
            if s.exits[k].len() >= 2 {
                let at = net.nodes[node].0;
                if out.iter().all(|o| o.distance(at) > 1.0) {
                    out.push(at);
                }
            }
        }
    }
    out
}

/// The point `s` m along the line, and the line's direction there.
fn at(line: &[Vec2], arc: &[f32], s: f32) -> Vec2 {
    let k = arc.partition_point(|&a| a <= s).clamp(1, line.len() - 1);
    let (a, b) = (arc[k - 1], arc[k]);
    let t = if b > a { ((s - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 };
    line[k - 1].lerp(line[k], t)
}

/// The heading (degrees around +z from +x) of the line over `s .. s + span`.
fn heading(line: &[Vec2], arc: &[f32], s: f32, span: f32) -> f32 {
    let (a, b) = (at(line, arc, s), at(line, arc, s + span));
    (b - a).y.atan2((b - a).x).to_degrees()
}

/// Arc lengths at which the checkpoints go, from 0 (the start) on.
fn arcs(
    line: &[Vec2],
    arc: &[f32],
    total: f32,
    closed: bool,
    spacing: Spacing,
    net: Option<&RoadNet>,
) -> Result<Vec<f32>, String> {
    // A circuit's last checkpoint stays a gap short of the start it runs on to.
    let end = if closed { total - MIN_GAP } else { total };
    let mut v = vec![0.0f32];
    match spacing {
        Spacing::Every(n) => {
            if !(EVERY.0..=EVERY.1).contains(&n) || !n.is_finite() {
                return Err(format!("a step of {n} m is not {}..{} m", EVERY.0, EVERY.1));
            }
            let mut s = n;
            while s <= end - n * 0.5 {
                v.push(s);
                s += n;
            }
        }
        Spacing::Junctions => {
            let net = net.ok_or(
                "checkpoints at junctions need the base track's road (the game's files); give a step in metres instead",
            )?;
            let mut found: Vec<f32> = junctions(net)
                .iter()
                .filter_map(|j| {
                    let (d, k) = polyline_distance(line, *j);
                    // The line's arc at the piece it is nearest on.
                    (d <= JUNCTION_REACH).then(|| {
                        let ab = line[k + 1] - line[k];
                        let t = if ab.length_squared() > 1e-9 {
                            ((*j - line[k]).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        arc[k] + (arc[k + 1] - arc[k]) * t
                    })
                })
                .collect();
            found.sort_by(f32::total_cmp);
            let mut last = 0.0f32;
            for s in found {
                if s - last >= MIN_GAP && end - s >= MIN_GAP {
                    // The stretch before it, no longer than the longest gap.
                    gap_fill(&mut v, last, s);
                    v.push(s);
                    last = s;
                }
            }
            gap_fill(&mut v, last, end);
        }
    }
    if !closed {
        v.push(total);
    }
    // A gap shorter than the minimum (an end the step does not reach) is no checkpoint.
    let mut out: Vec<f32> = Vec::new();
    for (i, s) in v.iter().enumerate() {
        let last = i + 1 == v.len() && !closed;
        if last || out.last().is_none_or(|p| s - p >= MIN_GAP - 0.01) {
            if last && out.last().is_some_and(|p| s - p < MIN_GAP - 0.01) {
                out.pop();
            }
            out.push(*s);
        }
    }
    Ok(out)
}

/// Evenly spaced points between `from` and `to` so no stretch is longer than [`MAX_GAP`].
fn gap_fill(v: &mut Vec<f32>, from: f32, to: f32) {
    let parts = ((to - from) / MAX_GAP).ceil() as usize;
    for k in 1..parts {
        v.push(from + (to - from) * k as f32 / parts as f32);
    }
}

/// The race of a run's line. `net`: the base track's road (its junctions, and to check the race builds on it and
/// follows the line); without it only a step in metres works and nothing is checked against the road.
pub fn race_from_run(run: &GhostRun, net: Option<&RoadNet>, o: &Options) -> Result<Made, String> {
    if !valid_id(&o.id) {
        return Err(format!("`{}` is not a race id (a-z, 0-9, - and _, up to 40)", o.id));
    }
    let track = match (o.track, run.header.track) {
        (Some(t), _) => t,
        (None, t) if t != 0 && !run.header.race.is_empty() => t,
        _ => return Err("the run is not of a race: say which base track the race is on".into()),
    };
    let driven = driven_line(run);
    let line: Vec<Vec2> = driven.iter().map(|p| p.0.truncate()).collect();
    if line.len() < 2 {
        return Err("the run has no driven line".into());
    }
    let mut arc = vec![0.0f32];
    for w in line.windows(2) {
        arc.push(arc.last().unwrap() + w[0].distance(w[1]));
    }
    let total = *arc.last().unwrap();
    if total < MIN_LENGTH {
        return Err(format!("the line is {total:.0} m; a race needs {MIN_LENGTH:.0} m or more"));
    }
    let came_back = line[0].distance(line[line.len() - 1]) <= LOOP_CLOSE && total >= 4.0 * MIN_LENGTH;
    let kind = o.kind.unwrap_or(if came_back { RaceKind::Circuit } else { RaceKind::Sprint });
    let closed = kind.loops();
    if closed && !came_back {
        return Err("the run did not come back to where it began; it is no circuit".into());
    }
    let arcs = arcs(&line, &arc, total, closed, o.spacing, net)?;
    if arcs.len() < 2 {
        return Err(format!("the line has room for {} checkpoint(s); a race needs 2", arcs.len()));
    }
    if arcs.len() > max_points(RacePart::Checkpoint) {
        return Err(format!(
            "{} checkpoints are more than a race holds ({}): use a longer step",
            arcs.len(),
            max_points(RacePart::Checkpoint)
        ));
    }
    let z = |p: Vec2| {
        let k = line.iter().position(|l| *l == p).unwrap_or(0);
        driven[k.min(driven.len() - 1)].0.z
    };
    let mut r = CustomRace::new(&o.id, track, kind);
    r.name = o.name.clone();
    r.backward = o.backward;
    r.checkpoints = arcs.iter().map(|s| at(&line, &arc, *s)).collect();
    if closed {
        r.laps = run.header.laps.clamp(2, MAX_LAPS);
    }
    let s0 = line[0];
    r.start = Some(Spot { position: s0.extend(z(s0)), heading: heading(&line, &arc, 0.0, 10.0) });
    if !closed {
        let e = line[line.len() - 1];
        r.finish =
            Some(Spot { position: e.extend(z(e)), heading: heading(&line, &arc, (total - 10.0).max(0.0), 10.0) });
    }
    r.grid = race::default_grid(r.start.unwrap());
    let off_route = match net {
        None => None,
        Some(net) => {
            let segments =
                race::check(net, &r).map_err(|(_, why)| format!("the race does not build on the road: {why}"))?;
            let route = net.polyline(&segments);
            let far = line.iter().map(|p| polyline_distance(&route, *p).0).fold(0.0f32, f32::max);
            if far > ON_ROAD {
                return Err(format!("the line leaves the race's route by {far:.0} m: it is not on this track's road"));
            }
            Some(far)
        }
    };
    Ok(Made { race: r, length: total, off_route })
}

/// The race put in the mod as one undo step: a new race, then its start, checkpoints and finish.
pub fn op(made: &Made) -> Op {
    let r = &made.race;
    Op::Group {
        label: format!("Race from run: {}", r.name),
        ops: vec![
            Op::NewRace { track: r.track, kind: r.kind, id: Some(r.id.clone()) },
            Op::PutRace { race: r.id.clone(), to: r.clone() },
        ],
    }
}

/// A race id for `base` (made of `a-z`, `0-9`, `-`, `_`) no race of `taken` has: `base`, else `base-2`, …
pub fn free_id(base: &str, taken: &[String]) -> String {
    let clean: String = base
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let clean: String = clean.trim_matches('-').chars().take(34).collect();
    let clean = if clean.is_empty() { "race".to_string() } else { clean };
    let mut id = clean.clone();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{clean}-{n}");
        n += 1;
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_formats::formats::road_data::Segment;
    use crate::tools::map::sim::format::{CarInfo, CarKind, CarLook, CarSample, Frame, Header, Line, VERSION, Wheels};
    use glam::Quat;

    /// A run of the player's car along `path` (a pose every `step` m), 30 m/s, the clock from 0 (`laps` laps).
    fn run_along(path: &[Vec2], laps: u32) -> GhostRun {
        let mut o = vec![Line::Header(Header {
            version: VERSION,
            race: "dock".into(),
            track: 4014,
            laps,
            ..Default::default()
        })];
        o.push(Line::Car(CarInfo { id: 0, kind: CarKind::Player, name: "me".into() }));
        o.push(Line::Look(CarLook { id: 0, model: "RX8".into(), camber_bits: 0, parts: vec![] }));
        for (t, p) in path.iter().enumerate() {
            let car = CarSample {
                id: 0,
                kind: CarKind::Player,
                position: p.extend(0.5),
                rotation: Quat::IDENTITY,
                speed: 30.0,
                lap: 0,
                checkpoint: 0,
                place: 1,
                wheels: Some(Wheels::default()),
                drive: None,
            };
            o.push(Line::Frame(Frame { tick: t as u64, time: t as f32 / 60.0, cars: vec![car] }));
        }
        o.push(Line::End("finish".into()));
        GhostRun::read(&o.iter().map(|l| l.write() + "\n").collect::<String>()).unwrap()
    }

    fn straight(from: f32, to: f32, step: f32) -> Vec<Vec2> {
        let n = ((to - from) / step) as usize;
        (0..=n).map(|k| Vec2::new(from + k as f32 * step, 0.0)).collect()
    }

    fn seg(first: usize, end: usize, exits: [Vec<(usize, u8)>; 2]) -> Segment {
        Segment { first, end, length: 0.0, spline_length: 0.0, exits, barriers: vec![], tracks: Default::default() }
    }

    /// Three streets: x 0..300, x 300..700 straight on, and 300 along y; the first ends in a junction at x = 300.
    fn road() -> RoadNet {
        let mut net = RoadNet::default();
        for x in [0.0, 100.0, 200.0, 300.0, 300.0, 400.0, 500.0, 600.0, 700.0, 300.0, 300.0, 300.0] {
            net.nodes.push((Vec2::new(x, 0.0), 0));
        }
        net.nodes[9].0 = Vec2::new(300.0, 0.0);
        net.nodes[10].0 = Vec2::new(300.0, 100.0);
        net.nodes[11].0 = Vec2::new(300.0, 200.0);
        net.links = vec![(0xFF, 0, [-1; 3]); net.nodes.len()];
        net.along = vec![0.0; net.nodes.len()];
        net.segments = vec![
            seg(0, 4, [vec![], vec![(1, 0), (2, 0)]]),
            seg(4, 9, [vec![(0, 1)], vec![]]),
            seg(9, 12, [vec![(0, 1)], vec![]]),
        ];
        for (k, s) in net.segments.iter().enumerate() {
            for n in s.first..s.end {
                net.nodes[n].1 = k;
            }
        }
        for s in &mut net.segments {
            s.length = net.nodes[s.first..s.end].windows(2).map(|w| w[0].0.distance(w[1].0)).sum();
            s.spline_length = s.length;
        }
        net
    }

    fn options(spacing: Spacing) -> Options {
        Options { id: "from-run".into(), name: "From run".into(), track: None, spacing, kind: None, backward: false }
    }

    #[test]
    fn a_sprint_has_its_start_finish_and_checkpoints_in_the_run_direction() {
        let run = run_along(&straight(0.0, 700.0, 5.0), 1);
        let made = race_from_run(&run, None, &options(Spacing::Every(200.0))).unwrap();
        let r = &made.race;
        assert_eq!((r.kind, r.track, r.laps), (RaceKind::Sprint, 4014, 1));
        let xs: Vec<f32> = r.checkpoints.iter().map(|c| c.x).collect();
        assert_eq!(xs, vec![0.0, 200.0, 400.0, 600.0, 700.0], "start, every 200 m, and the end");
        assert!(r.checkpoints.iter().all(|c| c.y == 0.0));
        let (s, f) = (r.start.unwrap(), r.finish.unwrap());
        assert!(
            s.position.x == 0.0 && f.position.x == 700.0 && s.heading.abs() < 1e-3 && f.heading.abs() < 1e-3,
            "{s:?} {f:?}"
        );
        assert_eq!(r.grid.len(), 8, "the default grid behind the start");
        // Driven the other way, the checkpoints run the other way.
        let back: Vec<Vec2> = straight(0.0, 700.0, 5.0).into_iter().rev().collect();
        let r = race_from_run(&run_along(&back, 1), None, &options(Spacing::Every(200.0))).unwrap().race;
        assert!(
            r.checkpoints.windows(2).all(|w| w[1].x < w[0].x) && (r.start.unwrap().heading.abs() - 180.0).abs() < 1e-3
        );
    }

    #[test]
    fn checkpoints_come_at_the_junctions_the_line_passes_and_the_race_builds_on_the_road() {
        let net = road();
        assert_eq!(junctions(&net), vec![Vec2::new(300.0, 0.0)]);
        let run = run_along(&straight(0.0, 700.0, 5.0), 1);
        let made = race_from_run(&run, Some(&net), &options(Spacing::Junctions)).unwrap();
        let xs: Vec<f32> = made.race.checkpoints.iter().map(|c| c.x).collect();
        assert_eq!(xs, vec![0.0, 300.0, 700.0], "start, the junction, the end");
        assert!(made.off_route.unwrap() < 1.0, "the route follows the line: {:?}", made.off_route);
        assert!(race::check(&net, &made.race).is_ok());
        // Every N m on the same road builds as well, and the route still follows the line.
        let m = race_from_run(&run, Some(&net), &options(Spacing::Every(150.0))).unwrap();
        assert!(m.off_route.unwrap() < 1.0 && m.race.checkpoints.len() >= 5);
        // Junctions need the road.
        assert!(race_from_run(&run, None, &options(Spacing::Junctions)).is_err());
    }

    #[test]
    fn a_line_off_the_road_is_refused_in_words() {
        let net = road();
        let off: Vec<Vec2> = straight(0.0, 700.0, 5.0).into_iter().map(|p| p + Vec2::new(0.0, 60.0)).collect();
        let e = race_from_run(&run_along(&off, 1), Some(&net), &options(Spacing::Every(200.0))).unwrap_err();
        assert!(e.contains("not on this track's road") || e.contains("does not build"), "{e}");
    }

    #[test]
    fn a_run_back_to_its_start_is_a_circuit_and_a_short_one_no_race() {
        let ring: Vec<Vec2> = (0..=240)
            .map(|k| {
                let a = k as f32 / 240.0 * std::f32::consts::TAU;
                Vec2::new(200.0 * a.cos(), 200.0 * a.sin())
            })
            .collect();
        let made = race_from_run(&run_along(&ring, 3), None, &options(Spacing::Every(300.0))).unwrap();
        let r = made.race;
        assert_eq!((r.kind, r.laps, r.finish), (RaceKind::Circuit, 3, None), "a circuit runs on from the start");
        assert!(r.checkpoints.len() >= 3 && r.checkpoints[0].distance(ring[0]) < 0.01);
        assert!(race_from_run(&run_along(&straight(0.0, 60.0, 5.0), 1), None, &options(Spacing::Every(50.0))).is_err());
        let mut o = options(Spacing::Every(300.0));
        o.kind = Some(RaceKind::Circuit);
        assert!(
            race_from_run(&run_along(&straight(0.0, 700.0, 5.0), 1), None, &o).is_err(),
            "no circuit from a line that does not come back"
        );
        for bad in [10.0, 5000.0, f32::NAN] {
            assert!(
                race_from_run(&run_along(&straight(0.0, 700.0, 5.0), 1), None, &options(Spacing::Every(bad))).is_err()
            );
        }
    }

    #[test]
    fn the_race_goes_in_as_one_step_with_a_free_id() {
        let made =
            race_from_run(&run_along(&straight(0.0, 700.0, 5.0), 1), None, &options(Spacing::Every(200.0))).unwrap();
        let Op::Group { ops, .. } = op(&made) else { panic!("one group") };
        assert_eq!(ops.len(), 2);
        assert_eq!(free_id("Drive: Dock!", &["drive--dock".to_string()]), "drive--dock-2");
        assert_eq!(free_id("", &[]), "race");
        assert!(valid_id(&free_id("A very long name that goes on and on and on and on and on", &[])));
    }
}
