//! Taking a moving car onto a traffic lane where it is (online shared traffic, #864; no native counterpart): a game
//! that starts running a car another game ran until now (the group's previous owner left, groups merged, a player gave
//! a car back) has the car's place, heading and speed but not the other game's walk. The car goes on from where it
//! is: on the lane of the nearest road segment whose direction is the car's way and whose centre is nearest it, its
//! walk starting at that segment's control point behind it. The placer's own placements never come here.

use super::*;
use ob_core::detmath;

impl TrafficLane {
    /// The lane a car at `at` heading `heading` (a direction) drives on, or None when no record of `f` has a traffic
    /// lane its way. The walk's generator comes from `rng` without a draw, as a placement's does.
    pub fn adopt(f: &RouteFile, at: Vec2, heading: Vec2, rng: &GameRng) -> Option<(TrafficLane, f32)> {
        let (record, k) = road_node(f, at)?;
        Self::adopt_on(f, record, k, at, heading, rng)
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
        Self::adopt_on(f, record, k, at, heading, rng).or_else(|| Self::adopt_on(f, record, k, at, -heading, rng)).map(|l| l.0)
    }

    fn adopt_on(f: &RouteFile, record: usize, k: usize, at: Vec2, heading: Vec2, rng: &GameRng) -> Option<(TrafficLane, f32)> {
        let fwd = f.direction(record, k, false);
        let backward = fwd.dot(heading) < 0.0;
        // The control point behind the car along its way.
        let n = f.records[record].points.len();
        let cp = if backward { (k + 1).min(n.saturating_sub(1)) } else { k };
        let base = Step { record, cp, backward, lane: 0 };
        let lane_of = (2..=5usize)
            .filter(|&l| has_lane(f, base, l))
            .map(|l| {
                let s = Step { lane: l, ..base };
                let p = point(f, s, 0.0).truncate();
                let d = f.direction(record, cp, backward).normalize_or_zero();
                // Sideways distance from the lane's line.
                let side = (at - p).perp_dot(d).abs();
                (side, l)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))?;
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
