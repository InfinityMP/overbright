//! Taking a moving car onto a traffic lane where it is (online shared traffic, #864; no native counterpart): a game
//! that starts running a car another game ran until now (the group's previous owner left, groups merged, a player gave
//! a car back) has the car's place, heading and speed but not the other game's walk. The car goes on from where it
//! is: on the lane that fits its place and heading best, its walk starting at that segment's control point behind it.
//! The placer's own placements never come here.

use super::*;
use ob_core::detmath;

/// How far (m) from a road's centre line a car can be taken onto it.
const ADOPT_REACH: f32 = 40.0;
/// The least cosine between a road's way and the car's.
const ADOPT_ALONG: f32 = 0.5;
/// What a road's way across the car's costs against metres beside its lane (m for a right angle).
const ADOPT_TURN: f32 = 15.0;

/// The traffic lane of a control point's way nearest `at`, with the distance sideways (m) from its line.
fn nearest_lane(f: &RouteFile, base: Step, at: Vec2) -> Option<(f32, usize)> {
    let d = f.direction(base.record, base.cp, base.backward).normalize_or_zero();
    (2..=5usize)
        .filter(|&l| has_lane(f, base, l))
        .map(|l| ((at - point(f, Step { lane: l, ..base }, 0.0).truncate()).perp_dot(d).abs(), l))
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
}

impl TrafficLane {
    /// The lane a car at `at` heading `heading` (a direction) drives on, or None when no road near it has a traffic
    /// lane its way. The walk's generator comes from `rng` without a draw, as a placement's does.
    ///
    /// The lane is the one that fits the car's place and heading best: a car in the middle of a turn is nearer the road
    /// it crosses than the one it turns into. A road closed by a career stage's barrier is a road like any other: the
    /// traffic's links ignore those barriers (0x5E1CB0 for link type 1).
    pub fn adopt(f: &RouteFile, at: Vec2, heading: Vec2, rng: &GameRng) -> Option<(TrafficLane, f32)> {
        let mut near: Vec<(f32, usize, usize)> = Vec::new();
        for (record, r) in f.records.iter().enumerate() {
            for k in 0..r.points.len().saturating_sub(1) {
                let (a, b) = (r.points[k].position.truncate(), r.points[k + 1].position.truncate());
                let t0 = (at - a).dot(b - a) / (b - a).length_squared().max(1e-6);
                let t = t0.clamp(0.0, 1.0);
                let d = at.distance(a + (b - a) * t);
                if d > ADOPT_REACH {
                    continue;
                }
                let along = f.direction(record, k, false).normalize_or_zero().dot(heading.normalize_or_zero());
                let backward = along < 0.0;
                if along.abs() < ADOPT_ALONG {
                    continue;
                }
                let cp = if backward { k + 1 } else { k };
                let Some((side, _)) = nearest_lane(f, Step { record, cp, backward, lane: 0 }, at) else { continue };
                // How far the car is past the segment's ends, along the road.
                let past = (t0 - t).abs() * a.distance(b);
                near.push((side + past + (1.0 - along.abs()) * ADOPT_TURN, record, k));
            }
        }
        let best = near.into_iter().min_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))))?;
        Self::adopt_on(f, best.1, best.2, at, heading, rng)
    }

    /// The lane a rolling car (one the MeloMvr moves: hit, or resting) belongs to at `at`: the car's way as
    /// [`TrafficLane::adopt`], else the other way of that road, else the nearest road that has a traffic lane (a car
    /// resting by a road without traffic, such as a shortcut). Only membership: it keeps the car one of the traffic's,
    /// drawn and met, until it is placed anew. None only when no road has a traffic lane.
    pub fn adopt_rolling(f: &RouteFile, at: Vec2, heading: Vec2, rng: &GameRng) -> Option<TrafficLane> {
        if let Some((l, _)) = Self::adopt(f, at, heading, rng).or_else(|| Self::adopt(f, at, -heading, rng)) {
            return Some(l);
        }
        let laned = |r: usize| {
            (2..=5).any(|l| {
                [false, true].into_iter().any(|backward| has_lane(f, Step { record: r, cp: 0, backward, lane: l }, l))
            })
        };
        let mut best: Option<(f32, usize, usize)> = None;
        for (ri, r) in f.records.iter().enumerate().filter(|(ri, _)| laned(*ri)) {
            for k in 0..r.points.len().saturating_sub(1) {
                let (a, b) = (r.points[k].position.truncate(), r.points[k + 1].position.truncate());
                let t = ((at - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                let d = at.distance(a + (b - a) * t);
                if best.is_none_or(|x| d < x.0) {
                    best = Some((d, ri, k));
                }
            }
        }
        let (_, record, k) = best?;
        Self::adopt_on(f, record, k, at, heading, rng)
            .or_else(|| Self::adopt_on(f, record, k, at, -heading, rng))
            .map(|l| l.0)
    }

    fn adopt_on(
        f: &RouteFile,
        record: usize,
        k: usize,
        at: Vec2,
        heading: Vec2,
        rng: &GameRng,
    ) -> Option<(TrafficLane, f32)> {
        let fwd = f.direction(record, k, false);
        let backward = fwd.dot(heading) < 0.0;
        // The control point behind the car along its way.
        let n = f.records[record].points.len();
        let cp = if backward { (k + 1).min(n.saturating_sub(1)) } else { k };
        let base = Step { record, cp, backward, lane: 0 };
        let lane_of = nearest_lane(f, base, at)?;
        let start = Step { lane: lane_of.1, ..base };
        let mut t = TrafficLane {
            steps: VecDeque::from([start]),
            rng: lane_stream(rng),
            obey: None,
            avoid: None,
            roomed: 0,
            took_avoid: false,
            behind: None,
            kept: Vec::new(),
            heading: Some(heading.normalize_or_zero()),
            walked: 0.0,
            last_turn: -99_999.0,
            turned: None,
            lead: (0, 0.0),
            xs: VecDeque::new(),
            drag: false,
            race: None,
        };
        t.extend(f, ENTRY_REACH);
        t.roomed = t.steps.len();
        let dir = f.direction(record, cp, backward);
        Some((t, detmath::atan2(dir.y, dir.x)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_formats::formats::{roads::RoadNet, route_data::RouteBarrier};

    /// L4RA's free-roam network and its closed barriers at a career stage, as 0x578070 closes them.
    fn network(stage: u32) -> (RouteFile, Vec<RouteBarrier>) {
        let dir = crate::testkit::game_root().join("TRACKS/ROUTESL4RA");
        let paths = std::fs::read(dir.join("PathsFreeRoam.bin")).unwrap();
        let mut f = RouteFile::parse(&std::fs::read(dir.join("RoutesFreeRoam.bin")).unwrap());
        f.finalize_free_roam_paths(&paths, 4000, stage);
        let mut net = RoadNet::parse(&paths);
        let own = format!("BARRIERS_CAREER{stage}");
        net.close_barriers(&["BARRIERS_4000", "PLAYER_BARRIERS_4000", &own]);
        (f, RouteBarrier::from_net(&net).into_iter().filter(|b| b.closed).collect())
    }

    /// The control points of `metres` of a walk from `s`.
    fn drive(f: &RouteFile, mut s: Step, metres: f32, rng: &mut GameRng) -> Vec<Vec2> {
        let mut out = vec![point(f, s, 0.0).truncate()];
        let mut run = 0.0;
        while run < metres {
            let Some(n) = walk(f, s, rng) else { break };
            let p = point(f, n, 0.0).truncate();
            run += p.distance(*out.last().unwrap()).max(0.1);
            out.push(p);
            s = n;
        }
        out
    }

    /// A car taken over anywhere on its way, turns and junctions included, goes on along that way. (Picking the road by
    /// the nearest centre line alone kept 73 % on it and found no lane for 10 %.)
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn an_adopted_car_stays_on_its_road() {
        let (f, _) = network(1);
        let mut rng = GameRng(4243);
        let (mut n, mut none, mut kept) = (0, 0, 0);
        for _ in 0..300 {
            let Some((t, _, _)) = TrafficLane::fill_race(&f, false, 0.5, &|_, _, _| true, &mut rng) else { continue };
            let line = drive(&f, *t.steps.front().unwrap(), 400.0, &mut rng);
            for w in line.windows(2) {
                let d = (w[1] - w[0]).normalize_or_zero();
                if d == Vec2::ZERO {
                    continue;
                }
                n += 1;
                let Some((a, _)) = TrafficLane::adopt(&f, w[0].midpoint(w[1]), d, &rng) else {
                    none += 1;
                    continue;
                };
                let p = point(&f, a.steps[0], 0.0).truncate();
                kept += usize::from(line.iter().any(|q| q.distance(p) < 1.0));
            }
        }
        assert!(n > 5000, "{n} places");
        assert!(none * 100 <= n, "no lane for {none} of {n}");
        assert!(kept * 100 >= n * 87, "{kept} of {n} stay on their road");
    }

    /// The original's traffic drives closed roads: 0x5D5020 sets +0x10 and +0x12 of every barrier it closes, and the
    /// pruning passes over a barrier with +0x12 for the traffic's links (type 1). So its links are the same at every
    /// career stage, and players whose stages differ share one traffic. (Observed under Wine at stage 1: cars go
    /// through the closed barrier at -290, 220.)
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn the_traffics_roads_are_the_same_at_every_career_stage() {
        let links = |stage: u32| {
            let (f, barriers) = network(stage);
            let mut v: Vec<_> = f
                .junctions
                .iter()
                .filter(|j| matches!(j.flags >> 4 & 0xF, 2 | 4))
                .map(|j| (j.target_record, j.target_point, j.flags >> 4 & 0xF, j.direction(), j.flips()))
                .collect();
            v.sort_unstable();
            (v, barriers.len())
        };
        let (open, none) = links(5);
        assert_eq!(none, 0, "stage 5 closes no road");
        for stage in 0..5 {
            let (l, closed) = links(stage);
            assert!(closed > 0, "stage {stage} closes roads");
            assert!(
                l == open,
                "stage {stage}: the traffic's links differ from stage 5's ({} / {})",
                l.len(),
                open.len()
            );
        }
    }
}
