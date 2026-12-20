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
        };
        t.extend(f, ENTRY_REACH);
        t.roomed = t.steps.len();
        let dir = f.direction(record, cp, backward);
        Some((t, detmath::atan2(dir.y, dir.x)))
    }
}
