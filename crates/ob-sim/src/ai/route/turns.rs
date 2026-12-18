//! The racer walk's turns: the corner cut when the walk takes a turn
//! junction (bit 26, AIWalk_AddTurn 0x41EE20) and, on every list update,
//! the corner points, the racing line bent through the apex and the speed
//! limits around it (0x422780 with 0x41F8E0 and AIWalk_BendTurnLanes
//! 0x419000). See docs/formats/ai.md, "Corner apex".

use glam::Vec2;

use super::walk::{FuturePoint, Turn};
use super::{DECEL, DECEL_SUV, GRIP, GRIP_SUV, MAX_POINTS, RacerRoute, TURN_CAP, curvature, hermite, path::lane_room};
use ob_formats::formats::route_data::{RouteFile, lane, lane_offset};

/// 0x41EE20's clearance unit: √(5² · 0.5) (0x783C80, 0x784260).
const APEX_IN: f32 = 3.535_534;
/// 0x41EE20's list spacing around the corner (0x783C88).
const CUT: f32 = 3.0;
/// 0x422780's corner distances (0x41F8E0 mode 1: ∓75, 0x42960000) and the
/// lane speed at a turn (+0x138 … +0x144 = 6.0, 0x40C00000).
const CORNER: f32 = 75.0;
const TURN_LANE_SPEED: f32 = 6.0;

/// A point's road edges as laterals off its control point: the left edge
/// (vt+0x0C(l) + the lane's place, negative) and the right (vt+0x10(l) +
/// the place); the same for every lane.
fn edges(f: &RouteFile, p: &FuturePoint) -> (f32, f32) {
    let (l, r) = lane_room(f, p.record, p.cp, p.backward, 0);
    let c = lane_offset(&f.records[p.record].points[p.cp], lane(0, p.backward));
    (l + c, r + c)
}

/// 0x4122C0 with lane −1 or a lateral already absolute: the point `s`
/// along the list on `p`'s segment, `lateral` off its control point.
fn at(f: &RouteFile, p: &FuturePoint, s: f32, lateral: f32) -> Vec2 {
    f.point(p.record, p.cp, p.backward, s - p.s + p.offset, lateral).truncate()
}

/// 0x40AE30: the list's s of a position projected on `p`'s segment.
fn s_of(f: &RouteFile, p: &FuturePoint, x: Vec2) -> f32 {
    p.s - p.offset + f.along(p.record, p.cp, p.backward, x)
}

/// 0x43CEB0: `v` scaled to length `len` ((1, 0) when it has none).
fn set_len(v: Vec2, len: f32) -> Vec2 {
    let m = v.length();
    if m > 0.0 { v * (len / m) } else { Vec2::X * len }
}

impl RacerRoute {
    /// The turn records for the harness rows, as the original's side reads
    /// them (walk +0xD0, +0x148, +0x130, +0x151, +0xE4 / +0xE8):
    /// `tn=<count>,tt=<point>:<s_t>:<side 1 left>:<x>:<y>|…`.
    pub fn turn_note(&self) -> String {
        let tt: Vec<String> = self
            .turns
            .iter()
            .map(|t| format!("{}:{:.1}:{}:{:.1}:{:.1}", t.fp, t.s, u8::from(t.side > 0.0), t.apex.x, t.apex.y))
            .collect();
        format!("tn={},tt={}", self.turns.len(), tt.join("|"))
    }

    /// 0x41EE20: the walk takes a turn junction to `q` (its s the last
    /// point's plus the straight distance, 0x422599). The list is cut short
    /// of the corner, filled every 3 m to it, and `q` is moved on to 3 m
    /// past the apex; the turn is registered while fewer than five are.
    pub(super) fn add_turn(&mut self, f: &RouteFile, mut q: FuturePoint) {
        let Some(p) = self.points.last().cloned() else { return };
        // The road edges at the point before and at the target
        // (vt+0x38 at their own place, lane 2 ± its room: the edge itself).
        let (pl, pr) = edges(f, &p);
        let (ql, qr) = edges(f, &q);
        let (p_left, p_right) = (at(f, &p, p.s, pl), at(f, &p, p.s, pr));
        let (q_left, q_right) = (at(f, &q, q.s, ql), at(f, &q, q.s, qr));
        let a = s_of(f, &q, p_left);
        let b = s_of(f, &q, p_right);
        let c = s_of(f, &p, q_left);
        let d = s_of(f, &p, q_right);
        // 0x41F3A7: the inside is left when p's left edge lies further along
        // the target road than its right one.
        let left = a > b;
        let corner = if c > d { d } else { c };
        // Lanes 2–5's clearances √(room²/2) − 1.2 on the inside
        // (0x41F202..0x41F272), the least of them and 3.54.
        let mut clear = [0.0f32; 4];
        let mut least = APEX_IN;
        for (k, slot) in clear.iter_mut().enumerate() {
            let l = k + 2;
            let (lr, rr) = lane_room(f, p.record, p.cp, p.backward, l);
            let adj = p.lane_adjust[k];
            let room = if left { lr - adj } else { rr - adj };
            *slot = (room * room * 0.5).sqrt() - 1.2;
            if *slot <= least {
                least = *slot;
            }
        }
        let total = least + corner;
        // The trim (0x41F280): points at or past total − 3 go.
        while self.points.last().is_some_and(|l| l.s >= total - CUT) {
            self.points.pop();
            if self.points.is_empty() {
                // 0x41F2CA: nothing left before the corner; the target is
                // appended as it came and no turn is registered.
                self.current = 0;
                self.points.push(q);
                return;
            }
        }
        self.current = self.current.min(self.points.len() - 1);
        // The fill (0x41F2D0, 0x418A50): a point 3 m on along the last's
        // segment while the last lies more than 6 m short of total.
        while self.points.len() < MAX_POINTS {
            let l = self.points.last().expect("a point");
            if total - 2.0 * CUT <= l.s {
                break;
            }
            let n = FuturePoint { s: l.s + CUT, offset: l.offset + CUT, speed: [-1.0; 5], inserted: None, ..l.clone() };
            self.points.push(n);
        }
        // The apex (0x41F3C0): 3.54 inside the edge at corner + 3.54, on the
        // list's last point; lanes 2–5 their clearance inside the edge at
        // corner + clearance.
        let last = self.points.last().cloned().expect("a point");
        let (ll, lr) = edges(f, &last);
        let apex_s = APEX_IN + corner;
        let apex = at(f, &last, apex_s, if left { ll + APEX_IN } else { lr - APEX_IN });
        let lanes: [Vec2; 4] =
            std::array::from_fn(|k| at(f, &last, corner + clear[k], if left { ll + clear[k] } else { lr - clear[k] }));
        // The target is the apex; on a right-hand inside, the highest lane
        // 2–5 the target's record has (0x40B0B0), when it has one.
        let mut target = apex;
        if !left {
            let rec = &f.records[q.record];
            if let Some(l) = (2..=5).rev().find(|&l| rec.lanes.get(lane(l, q.backward)).copied().unwrap_or(false)) {
                target = lanes[l - 2];
            }
        }
        // The target is walked on (0x41EC20) while its segment does not
        // reach 3 m past the target, then sits that far past its point.
        let mut rem = f.along(q.record, q.cp, q.backward, target) - q.offset + CUT;
        let mut guard = 0;
        while f.segment(q.record, q.cp, q.backward) <= rem && guard < 100 {
            guard += 1;
            let Some((r, c, fw, _)) = self.step(f, q.record, q.cp, !q.backward) else { break };
            q = FuturePoint { record: r, cp: c, backward: !fw, s: 0.0, offset: 0.0, ..q };
            rem = f.along(q.record, q.cp, q.backward, target) + CUT;
        }
        q.offset = rem;
        q.s = total + CUT;
        // A full list drops the target (0x41F814) and still registers.
        if self.points.len() < MAX_POINTS {
            self.points.push(q);
        }
        if self.turns.len() < 5 {
            self.turns.push(Turn {
                fp: self.points.len().saturating_sub(2),
                s: corner,
                side: if left { 1.0 } else { -1.0 },
                apex,
                apex_s,
                knots: [apex; 5],
                knot_s: [-1.0; 5],
                spans: [(-1, -1); 4],
            });
        }
        // Five registered already: 0x41A090 runs, a diagnostic walk whose
        // results are all discarded (traced), so nothing more happens.
    }

    /// 0x41F8E0 mode 1 for turn `k`: the corner point (s_t + d/2, 8 m to
    /// the outside, 5 m inside the edge) and the plain lane-0 line at
    /// s_t + d, with the points the spans between them cover.
    fn corner_points(&mut self, f: &RouteFile, k: usize, ahead: bool) {
        let t = self.turns[k].clone();
        let n1 = self.points.len() as i32 - 1;
        let start = t.fp as i32 + i32::from(ahead);
        if start != start.max(0).min(n1) {
            return;
        }
        let d = if ahead { CORNER } else { -CORNER };
        let (far, mid) = (t.s + d, t.s + d * 0.5);
        let s = |i: i32| self.points[i as usize].s;
        let clamp = |i: i32| i.max(0).min(n1);
        let (m, j);
        let spans;
        if ahead {
            let mut i = start;
            while s(i) < mid && i < n1 {
                i += 1;
            }
            let mut jf = i;
            if s(i) < far {
                while jf < n1 {
                    jf += 1;
                    if s(jf) >= far {
                        break;
                    }
                }
            }
            (m, j) = (i, jf);
            spans = [(start, (i - 1).max(start)), (i, (jf - 1).max(i))];
        } else {
            let mut i = start;
            while s(i) > mid && i > 0 {
                i -= 1;
            }
            let mut jf = i;
            while s(jf) > far && jf > 0 {
                jf -= 1;
            }
            (m, j) = (i, jf);
            spans = [((jf + 1).min(i), i), ((i + 1).min(start), start)];
        }
        let mp = self.points[m as usize].clone();
        let fp = self.points[j as usize].clone();
        // The corner's extra off the lane-0 line (0x41FB49..0x41FC86).
        let (lr, rr) = lane_room(f, mp.record, mp.cp, mp.backward, 0);
        let extra = if t.side > 0.0 {
            (8.0 - mp.adjust).min(rr - mp.adjust - 5.0)
        } else {
            (-8.0 - mp.adjust).max(lr - mp.adjust + 5.0)
        };
        let knot = self.line_point(f, &mp, mid - mp.s + mp.offset, extra).truncate();
        let plain = self.line_point(f, &fp, far - fp.s + fp.offset, -fp.adjust).truncate();
        let t = &mut self.turns[k];
        let spans = spans.map(|(a, b)| (clamp(a), clamp(b)));
        if ahead {
            t.knots[3] = knot;
            t.knots[4] = plain;
            t.knot_s[3] = mid;
            t.knot_s[4] = far;
            t.spans[2] = spans[0];
            t.spans[3] = spans[1];
        } else {
            t.knots[1] = knot;
            t.knots[0] = plain;
            t.knot_s[1] = mid;
            t.knot_s[0] = far;
            t.spans[0] = spans[0];
            t.spans[1] = spans[1];
        }
    }

    /// 0x419000: the racing line (+0x04) of the points each span covers
    /// moved onto a Hermite curve through the turn's knots.
    fn bend_turn(&mut self, f: &RouteFile, k: usize) {
        let t = self.turns[k].clone();
        let n = self.points.len() as i32;
        let len: [f32; 4] = std::array::from_fn(|j| t.knot_s[j + 1] - t.knot_s[j]);
        let m: [f32; 4] = std::array::from_fn(|j| (len[j] * 0.75).max(1.0));
        // End tangents: towards the next knot, the last span towards the
        // line at the point after its last (else that point's direction),
        // a tenth as long.
        let mut end: [Vec2; 4] =
            std::array::from_fn(|j| if j < 3 { set_len(t.knots[j + 2] - t.knots[j + 1], m[j]) } else { Vec2::ZERO });
        let l3 = t.spans[3].1;
        let v = if l3 == l3.max(0).min(n - 2) {
            let p = &self.points[l3 as usize + 1];
            self.line_point(f, p, p.offset, 0.0).truncate() - t.knots[4]
        } else {
            let p = &self.points[n as usize - 1];
            f.direction(p.record, p.cp, p.backward)
        };
        end[3] = set_len(v, m[3] * 0.1);
        for j in 0..4 {
            let (a, b) = t.spans[j];
            if len[j] <= 0.1 || a != a.max(0).min(n - 1) || b != b.max(0).min(n - 1) {
                continue;
            }
            let scale = if j == 0 { m[0] * 0.1 } else { m[j] };
            let start = if a < 1 {
                let p = &self.points[0];
                f.direction(p.record, p.cp, p.backward)
            } else {
                let p = &self.points[a as usize - 1];
                t.knots[j] - self.line_point(f, p, p.offset, 0.0).truncate()
            };
            let start = set_len(start, scale);
            for i in a..=b {
                let p = &self.points[i as usize];
                let h = hermite(t.knots[j], start, t.knots[j + 1], end[j], (p.s - t.knot_s[j]) * (1.0 / len[j]));
                let cp = &f.records[p.record].points[p.cp];
                let delta =
                    f.lateral(p.record, p.cp, p.backward, h) - (lane_offset(cp, lane(0, p.backward)) + p.adjust);
                self.points[i as usize].adjust += delta;
            }
        }
    }

    /// 0x422780's corner points and the line bent through them, without
    /// the speeds (the human walk, whose speeds this game does not keep).
    pub(super) fn turn_lines(&mut self, f: &RouteFile) {
        for k in 0..self.turns.len() {
            self.turn_line(f, k);
        }
    }

    /// 0x422780's first part for turn `k`: the knots' s and spans reset
    /// (−1), the corner points behind and ahead, the bend.
    fn turn_line(&mut self, f: &RouteFile, k: usize) {
        let t = &mut self.turns[k];
        t.knot_s = [-1.0, -1.0, t.apex_s, -1.0, -1.0];
        t.knots[2] = t.apex;
        t.spans = [(-1, -1); 4];
        self.corner_points(f, k, false);
        self.corner_points(f, k, true);
        self.bend_turn(f, k);
    }

    /// 0x422780: per turn the corner points, the bend, then the speed
    /// through the circle K1 – apex – K3 (60 when the turn's point is the
    /// list's last or past it), held on the point before and after it and
    /// spread both ways (0x40A6E0); the traffic lanes 6 m/s at the turn.
    pub(super) fn turns(&mut self, f: &RouteFile, class: usize, suv: bool, accel: &dyn Fn(f32) -> f32) {
        let c = class.min(3);
        let (decel, grip) = if suv { (DECEL_SUV[c], GRIP_SUV[c]) } else { (DECEL[c], GRIP[c]) };
        for k in 0..self.turns.len() {
            self.turn_line(f, k);
            let t = self.turns[k].clone();
            let n = self.points.len();
            let v_t = if t.fp as i32 > n as i32 - 2 {
                TURN_CAP
            } else {
                super::walk::turn_speed(grip, curvature(t.knots[1], t.apex, t.knots[3]))
            };
            let (entry, exit) = (t.fp, t.fp + 1);
            if let Some(p) = self.points.get_mut(entry) {
                let into = p.s - t.s;
                let v = v_t * v_t - 2.0 * decel * into;
                // A negative root is NaN on the FPU, and NaN never lowers.
                if v >= 0.0 {
                    p.speed[0] = p.speed[0].min(v.sqrt());
                }
                for s in &mut p.speed[1..] {
                    *s = s.min(TURN_LANE_SPEED - 0.2 * into);
                }
            }
            if let Some(p) = self.points.get_mut(exit) {
                let out = p.s - t.s;
                let v = v_t * v_t + 2.0 * accel(v_t) * out;
                if v >= 0.0 {
                    p.speed[0] = p.speed[0].min(v.sqrt());
                }
                for s in &mut p.speed[1..] {
                    *s = s.min(TURN_LANE_SPEED + 0.2 * out);
                }
            }
            if entry > 0 && entry - 1 < n {
                self.propagate(entry - 1, false, decel, accel);
            }
            if exit + 1 < n {
                self.propagate(exit + 1, true, decel, accel);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::route::AiRoutes;

    /// The Quick Race circuit 4014 forward: a racer walking record 423 takes
    /// the turn junction to record 435 (bit 26). Read in the original's
    /// memory under Wine (walk = controller +0x370, a Quick Race's three
    /// rivals): turn record apex (−338.73, −315.53), inside to the right
    /// (+0x151 = 0), apex s = s_t + 3.54, the point before on 423 / 33 at
    /// +0x58 = 8.0 (adjust 10.88 after the bend), the target on 435 / 22 at
    /// +0x58 = 1.5, s_t − 0.2 and s_t + 6.6 along the list.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn the_4014_turn_matches_the_original() {
        let root = crate::testkit::game_root();
        let d = std::fs::read(root.join("TRACKS/ROUTESL4RA/Routes4014F.bin")).expect("Routes4014F.bin");
        let r = AiRoutes {
            file: RouteFile::parse(&d),
            track: 4014,
            backward: false,
            race_coords: true,
            resets: Vec::new(),
            blocks: Vec::new(),
        };
        let f = &r.file;
        let ri = f.record(423).expect("record 423");
        let rec = &f.records[ri];
        let backward = rec.flags >> 1 & 1 != 0;
        let ci = if backward { rec.points.len() - 1 } else { 0 };
        let mut route = RacerRoute::from_node(&r, rec.points[ci].position, ri, ci, backward);
        route.clock = 1000.0;
        route.branch_hold = 0.0;
        for _ in 0..200 {
            if let Some(t) = route.turns.first() {
                let id = |i: usize| (f.records[route.points[i].record].id, route.points[i].cp);
                assert_eq!(id(t.fp), (423, 33));
                assert_eq!(id(t.fp + 1), (435, 22));
                assert!(t.apex.distance(Vec2::new(-338.73, -315.53)) < 0.05, "{:?}", t.apex);
                assert!(t.side < 0.0);
                assert!((t.apex_s - t.s - APEX_IN).abs() < 1e-3);
                let (b, a) = (&route.points[t.fp], &route.points[t.fp + 1]);
                assert!((b.offset - 8.0).abs() < 0.05 && (a.offset - 1.5).abs() < 0.05, "{} {}", b.offset, a.offset);
                assert!((b.s - t.s + 0.2).abs() < 0.1 && (a.s - t.s - 6.6).abs() < 0.1, "{} {} {}", b.s, a.s, t.s);
                assert!((b.adjust - 10.88).abs() < 0.1, "{}", b.adjust);
                return;
            }
            let k = (route.current + 2).min(route.points.len() - 1);
            let p = route.points[k].clone();
            let pos = f.records[p.record].points[p.cp].position;
            route.update(&r, pos, 20.0, f.direction(p.record, p.cp, p.backward), 0, false, &|_| 3.0);
        }
        panic!("no turn registered");
    }
}
