//! A custom race's AI line: the racing line its opponents drive, drawn in the map editor as points (`ai` keys of
//! the `[race]` section, [`CustomRace::ai_line`](super::format::CustomRace::ai_line)).
//!
//! The race set-up loads the base track's route file as always (`ob_sim::ai::route::AiRoutes::load`); `ob_sim::ai::route::custom_line::apply` (which reads the route
//! file's encoding, as the rest of the route layer does) then
//! makes the base race's own racing line unavailable to the racers and adds one record made from the drawn line, and for
//! a circuit adds a race link (a type 2 junction, taken always) from its last point to its first. The opponents'
//! walk, the racing-line speeds and the lap logic then run on it exactly as on a shipped record (docs/formats/ai.md,
//! "AI route layer"; docs/original/tracing/ai-lanes.md, "What a custom race needs"). Every other record (the traffic roads, the base race's
//! records the human's road follows) stays as the file has them. With no line nothing here runs and the file is the
//! original's.

use glam::Vec2;

/// The distance between the control points the drawn line is sampled at, m (a shipped record's points are about
/// this far apart; the walk smooths between them).
pub const STEP: f32 = 10.0;
/// A sprint's line runs on this far past its last point, so the racers' look-ahead does not meet the end of the
/// road before the finish line.
pub const RUN_ON: f32 = 60.0;
/// The road's half width on each side of the line, m.
pub const HALF_WIDTH: f32 = 8.0;
/// A control point's flags (+0x0C, above the record id): a start point for racers (bit 11), on lane 0 (bit 18), at no traffic intersection (bits 19–24 = 0x3F).
pub const POINT_FLAGS: u32 = 0x800 | 0x4_0000 | 0x1F8_0000;
/// The record's own flags: listed (bit 6), a race record (kind 0), forward.
pub const RECORD_FLAGS: u32 = 0x40;
/// The junction's flags: type 2, a race link, on the forward direction (bit 18 clear).
pub const LINK_FLAGS: u32 = 2;

/// The line through `points` as a smooth curve (a uniform Catmull-Rom spline through every point, closed back to the
/// first for `closed`), sampled every [`STEP`] metres or so; the first point is first, and a closed curve does not
/// repeat it at the end. A line of one point is that point.
pub fn curve(points: &[Vec2], closed: bool) -> Vec<Vec2> {
    let n = points.len();
    if n < 2 {
        return points.to_vec();
    }
    let at = |i: isize| -> Vec2 {
        if closed {
            points[i.rem_euclid(n as isize) as usize]
        } else if i < 0 {
            points[0] * 2.0 - points[1]
        } else if i as usize >= n {
            points[n - 1] * 2.0 - points[n - 2]
        } else {
            points[i as usize]
        }
    };
    let spans = if closed { n } else { n - 1 };
    let mut out = Vec::new();
    for s in 0..spans as isize {
        let (p0, p1, p2, p3) = (at(s - 1), at(s), at(s + 1), at(s + 2));
        let pieces = ((p1.distance(p2) / STEP).ceil() as usize).max(1);
        for k in 0..pieces {
            let t = k as f32 / pieces as f32;
            let (t2, t3) = (t * t, t * t * t);
            out.push(0.5 * (2.0 * p1 + (p2 - p0) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3));
        }
    }
    if !closed {
        out.push(points[n - 1]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::map::format::{CustomRace, MapMod, RaceKind};

    fn square() -> Vec<Vec2> {
        vec![Vec2::new(0.0, 0.0), Vec2::new(200.0, 0.0), Vec2::new(200.0, 200.0), Vec2::new(0.0, 200.0)]
    }

    #[test]
    fn the_curve_passes_every_point_and_is_sampled_finely() {
        let line = square();
        for closed in [false, true] {
            let c = curve(&line, closed);
            for p in &line {
                assert!(c.iter().any(|q| q.distance(*p) < 1e-3), "{closed}: passes {p}");
            }
            let gaps: Vec<f32> = c.windows(2).map(|w| w[0].distance(w[1])).collect();
            assert!(gaps.iter().all(|&g| g <= STEP * 1.5 && g > 0.0), "{closed}: steps about {STEP} m");
        }
        assert_eq!(curve(&line, true).len(), 80 + 0, "a closed curve does not repeat its first point");
        assert_eq!(curve(&line, false).len(), 60 + 1);
    }

    #[test]
    fn the_line_is_in_the_mod_file_and_only_when_there() {
        let mut race = CustomRace::new("r", 4001, RaceKind::Circuit);
        race.checkpoints = vec![Vec2::new(0.0, 0.0), Vec2::new(50.0, 0.0)];
        let plain = MapMod { races: vec![race.clone()], ..Default::default() };
        assert!(!plain.write().contains("ai ="), "no line, no key: the file reads and writes as before");
        race.ai_line = vec![Vec2::new(1.5, 2.0), Vec2::new(-30.25, 4.0), Vec2::new(10.0, 90.0)];
        let m = MapMod { races: vec![race], ..Default::default() };
        let text = m.write();
        assert!(text.contains("ai = 1.5 2\nai = -30.25 4\nai = 10 90\n"), "{text}");
        assert_eq!(MapMod::parse(&text).unwrap(), m);
        // JSON round trip (the ops and the CLI).
        let json = serde_json::to_string(&m).unwrap();
        assert_eq!(serde_json::from_str::<MapMod>(&json).unwrap(), m);
        let too_many = format!("overbright-map 1\n[race]\nid = r\ntrack = 1\nmode = sprint\n{}", "ai = 1 1\n".repeat(257));
        assert!(MapMod::parse(&too_many).is_err());
    }
}
