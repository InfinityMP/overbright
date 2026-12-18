use super::*;

/// A point of the JustDrive path: the FuturePoint's distance, the offset
/// off the racing line, the place, and the FuturePoint's road record and
/// control point (+0x5C / +0x5E, which 0x415D50 hands 0x404CD0 into the
/// path's +0x150 / +0x178 slots).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct LinePoint {
    pub(super) s: f32,
    pub(super) lateral: f32,
    pub(super) pos: Vec3,
    pub(super) record: usize,
    pub(super) cp: usize,
}

impl RacerRoute {
    /// Whether the driven path was planned afresh (0x420D40's 0x41D160(0,
    /// 0)) since the last call: 0x420810, handing the path to the driver,
    /// then posts driver event 4 (+0x250, 0x4208CA; the trackers skip the
    /// rate for that update). The single-player branch of its test (0x89E7D8,
    /// 0x890108, 0x890114, 0x89E7D9, 0x890104 all clear) always posts.
    pub fn take_replanned(&mut self) -> bool {
        std::mem::take(&mut self.replanned)
    }

    /// Whether a road-node search (0x42CDC0) ran since the last call; a
    /// racer outside drag then resets its lane record (0x413860).
    pub fn take_searched(&mut self) -> bool {
        std::mem::take(&mut self.searched)
    }

    /// The racing-line points of the next points for the driver (≤ 20).
    pub fn path(&self, routes: &AiRoutes) -> Vec<Vec3> {
        self.points
            .iter()
            .filter(|p| p.s > self.distance)
            .take(PATH_POINTS)
            .map(|p| self.racing_point(&routes.file, p))
            .collect()
    }

    /// The point GetUnstuck's slot 6 faces (0x4143F0): 0x4032A0 takes the
    /// list entry (+0x324, count +0x320) `ahead` past the car's point (the
    /// racer's slot +0x308 block's +0x28) — 3, or 1 in a drift or Street X
    /// race (0x89E7D9 / 0x890104 / 0x89E7E3 / 0x89010C) — clamped to the
    /// last, and 0x4122C0 places it at its own distance (+0x54) on the
    /// racer's lane (+0x30C; lane 0 here), 2D.
    pub fn facing_point(&self, routes: &AiRoutes, near: bool) -> Option<Vec2> {
        let i = (self.current + if near { 1 } else { 3 }).min(self.points.len().checked_sub(1)?);
        Some(self.racing_point(&routes.file, &self.points[i]).truncate())
    }

    /// AIActionJustDrive's path (0x42B340 → 0x420D40 → 0x41D530) on its
    /// racing-line lane record {lane 0, offset 0, `rate`}. The rate is 0.2
    /// (0x783680) in Street X (0x89E7E3 or 0x89010C), else 0.05
    /// (0x7E8E64). The path (≤ 20 points, 0x415D50) is kept from frame to
    /// frame (0x420D40 starts from the driven path, car +0x30 → +0x10):
    /// it is planned again from the car (0x41D160(0, 0)) when 0x41BFE0
    /// says so — the path is empty, or the car's offset off the line
    /// (0x60BFB0) differs from the path's at the car (0x419C60) by more
    /// than 1.5 m (0x7E8D94; 4.5 in drift races) and by more than the
    /// path point's distance (0x419CC0 → 0x40AE30) less the car's, or the
    /// lane record's rate is the jump rate 999 ([`JUMP_RATE`]; the
    /// controller's request byte +0x774 is not ported, **open**);
    /// otherwise the points behind the car go (0x404EF0 / 0x40F7A0: the
    /// first point ahead of it along its heading, car +0x60 / +0x70) and
    /// the path is cut after the first point max(30, |v| / 2) m on
    /// (0x41D160 → 0x415590; 0x7837E8 / 0x7837E0). 0x41D530 then adds
    /// a point per FuturePoint past the last (0x4198C0: at least 0.5 m
    /// on), the lateral offset starting at the last point's (0x4123C0) —
    /// or, planned afresh, at the car's from the point after the car's —
    /// and moving to 0 by `rate` per metre (0x40FC80; the step, vt+0x18
    /// 0x40B050, is the distance from the previous FuturePoint), held in the lane's
    /// room less the margin (1 m, 0x7837EC; 5 m in drift races, 0x420DAE)
    /// with the rate dropped to 0 once the room holds the offset against
    /// its motion. Inserted (junction-gap) points keep their place.
    ///
    /// `fresh` plans it from the car regardless (the clone's GetUnstuck,
    // prov: inferred ai.route.facing_point
    /// during which the game runs that action instead; **inferred**: that
    /// JustDrive then starts again from the car).
    ///
    /// `target` is the lane record's offset (+0x30C +0x04): 0x40FC80 moves
    /// the offset towards it, not towards 0 (its fourth argument; 0 for
    /// JustDrive's plain line, the pass / block offsets of the racer
    /// actions, see `ai::actions`).
    #[allow(clippy::too_many_arguments)]
    pub fn line_path(
        &mut self,
        routes: &AiRoutes,
        rate: f32,
        position: Vec3,
        forward: Vec3,
        speed: f32,
        drift: bool,
        fresh: bool,
        target: f32,
    ) -> Vec<Vec3> {
        self.line_path_with(routes, rate, position, forward, speed, drift, fresh, target, KEEP_RATE, false)
    }

    /// Action 0x13 "Drive at offset" (vtable 0x785A18, update 0x42BC50)
    /// near its target: when the driven path's offset at the car (0x419C60)
    /// is within 1.5 m (0x7E8D94) of the car's own off the line (0x60BFB0
    /// of its entry), the path is kept without 0x420D40's replan test: the
    /// driven path (0x401D40), cut after the first point max(0.75 × |v|,
    /// 30 m) on (0x41D160 with 0x783764 / 0x783768), then extended on the
    /// lane record by 0x41D530 with the 1 m margin (0x78375C). Otherwise
    /// it is 0x420D40, [`RacerRoute::line_path`]. **Verified** (dis
    /// 0x42BCE2–0x42BDE6).
    #[allow(clippy::too_many_arguments)]
    pub fn offset_path(
        &mut self,
        routes: &AiRoutes,
        rate: f32,
        position: Vec3,
        forward: Vec3,
        speed: f32,
        drift: bool,
        target: f32,
    ) -> Vec<Vec3> {
        let heading = forward.truncate();
        let at = self
            .line
            .iter()
            .position(|p| (p.pos - position).truncate().dot(heading) > 0.0)
            .unwrap_or(self.line.len().saturating_sub(1));
        let near = self.line.get(at).is_some_and(|p| (self.lateral - self.driven_at(&routes.file, p).0).abs() < REPLAN);
        if near {
            self.line_path_with(routes, rate, position, forward, speed, drift, false, target, OFFSET_KEEP_RATE, true)
        } else {
            self.line_path(routes, rate, position, forward, speed, drift, false, target)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line_path_with(
        &mut self,
        routes: &AiRoutes,
        rate: f32,
        position: Vec3,
        forward: Vec3,
        speed: f32,
        drift: bool,
        fresh: bool,
        target: f32,
        keep_rate: f32,
        keep: bool,
    ) -> Vec<Vec3> {
        let f = &routes.file;
        if self.points.get(self.current).is_none() {
            return Vec::new();
        }
        let heading = forward.truncate();
        let ahead = |q: Vec3| (q - position).truncate().dot(heading) > 0.0;
        // 0x404EF0: the path point the car is at, the first ahead of it
        // (else the last).
        let at = self.line.iter().position(|p| ahead(p.pos)).unwrap_or(self.line.len().saturating_sub(1));
        let threshold = if drift { REPLAN_DRIFT } else { REPLAN };
        // 0x41BFE0 also plans afresh on a lane record whose rate is the
        // jump rate 999 (|rate − 999| < 0.001, 0x41C04E..0x41C06A): the
        // AvoidAvoidable fallback's offset then starts at the car instead
        // of past the kept part of the driven path.
        let jump = (rate - JUMP_RATE).abs() < 0.001;
        let replan = !keep
            && (fresh
                || jump
                || self.line.get(at).is_none_or(|p| {
                    let (lateral, s) = self.driven_at(f, p);
                    let off = (self.lateral - lateral).abs();
                    off > threshold && off > s - self.distance
                }));
        if replan {
            self.line.clear();
            self.replanned = true;
            self.replanned_at = self.clock;
        } else {
            self.line.drain(..at);
            match self.line.iter().position(|p| ahead(p.pos)) {
                None => self.line.clear(),
                Some(k) => {
                    self.line.drain(..k);
                    // 0x415590: the first point `keep` metres on, 2D.
                    let keep = (speed * keep_rate).max(KEEP_MIN);
                    let mut d = (self.line[0].pos - position).truncate().length();
                    let mut j = 0;
                    while d < keep && j + 1 < self.line.len() {
                        d += (self.line[j + 1].pos - self.line[j].pos).truncate().length();
                        j += 1;
                    }
                    self.line.truncate(j + 1);
                }
            }
        }
        let (mut lateral, from) = match self.line.last() {
            Some(l) => (l.lateral, l.s + 0.5),
            None => (self.lateral, self.distance),
        };
        // 0x420D40: 1 m inside the room, none on the jump rate, 5 m in
        // drift races (0x420D5D..0x420DA9); 0x41D530 adds the car's own
        // entry's half extent across (+0x08, 0x41D5F9..0x41D60F).
        let margin = if drift {
            ROOM_MARGIN_DRIFT
        } else if jump {
            0.0
        } else {
            ROOM_MARGIN
        } + self.own_across;
        // A path with no point left is planned from the point after the
        // one the car's own road entry is filed at (0x41D530 with a count
        // of 0: entry +0x28 + 1, at most the last point; 0x41D568..0x41D593),
        // the nearest list point (0x419C10), with no test of the car's
        // distance; else from the first point past the path's last.
        // The offset then starts at the entry's off the line there
        // (0x60BFB0: entry +0x14, which 0x6148F0 files by 0x4123C0 at that
        // point).
        let start = if self.line.is_empty() {
            let n = self.points.len();
            if let Some(at) = self.locate_object(routes, position) {
                lateral = at.lateral;
            }
            self.nearest_index(routes, position).map_or(self.current + 1, |k| (k + 1).min(n.saturating_sub(1)))
        } else {
            1
        };
        let mut rate = rate;
        for i in start.max(1)..self.points.len() {
            if self.line.len() >= PATH_POINTS {
                break;
            }
            let p = &self.points[i];
            if !self.line.is_empty() && p.s <= from {
                continue;
            }
            let step = rate * (p.s - self.points[i - 1].s).max(0.0);
            let moved = if lateral > target { (lateral - step).max(target) } else { (lateral + step).min(target) };
            // The room (0x40FC80, lane 0: +0x18 + margin .. +0x2C −
            // margin), taken as the road's edges off the racing line; 0
            // kept inside it outside drift races, crossed bounds meeting
            // at their mean in them.
            let cp = &f.records[p.record].points[p.cp];
            let line = lane_offset(cp, lane(0, p.backward)) + p.adjust;
            // The travel direction's left and right halves (as `project`'s
            // edge: backward the record's halves swap sides).
            let (left, right) =
                if p.backward { (cp.half_width[1], cp.half_width[0]) } else { (cp.half_width[0], cp.half_width[1]) };
            let (mut lo, mut hi) = (-left - line + margin, right - line - margin);
            if !drift {
                (lo, hi) = (lo.min(0.0), hi.max(0.0));
            } else if lo > hi {
                (lo, hi) = ((lo + hi) / 2.0, (lo + hi) / 2.0);
            }
            let held = moved.clamp(lo, hi);
            // 0x41D530: held back against its motion, the rate drops to 0.
            if (held - target).abs() > 0.001 && (held - lateral) * (target - lateral).signum() < 0.0 {
                rate = 0.0;
            }
            lateral = held;
            // 0x415D50: every point, a junction gap's inserted ones too
            // (+0x74), is 0x4122C0 at its own distance with the lateral:
            // the control point's geometry at the point's offset, lane 0's
            // offset, its adjust (+0x04, which the smoothing 0x41A180 set
            // so that the line passes the Hermite curve) and the lateral.
            // The clone took an inserted point's smoothed place itself,
            // without the lateral, so a car off its line got a path that
            // zigzagged between the line and its lateral every 8 m
            // (docs/notes/outrun/ai-strength.md).
            let pos = self.line_point(f, p, p.offset, lateral);
            self.line.push(LinePoint { s: p.s, lateral, pos, record: p.record, cp: p.cp });
        }
        self.line.iter().map(|p| p.pos).collect()
    }

    /// The driver's path on a traffic lane (0x420D40 → 0x41D530 in a drag
    /// race, where 0x415B70's lane keeping is skipped): a point for each
    /// FuturePoint ahead (at most 20) on the lane, its lateral offset
    /// starting at the car's off the lane's centre (0x60BFB0) and moving to
    /// the lane record's offset (+0x04, 0) by `rate` per metre (0x40FC80;
    /// the step taken as the distance from the last point), on the lane's
    /// position plus the point's lane adjustment (+0x08.., 0x41A180), then held in
    /// the point's room for the lane (0x40FC80: low +0x1C + 4·(lane − 2),
    /// high +0x30 + 4·(lane − 2), [`lane_room`]) less `margin` on each side;
    /// in a drag race (0x89E7D8 / 0x890108) the bounds never pass 0 (low
    /// = min(low + margin, 0), high = max(high − margin, 0)). When the
    /// clamp moved the offset against the way it was going and it is not
    /// yet at the lane's centre (|offset| > 0.001, 0x78435C), the rate is
    /// 0 for the rest of the path (0x41D68E..0x41D6DE): the offset then
    /// only follows the rooms. `margin` is 0x41D530's: 1 m (0x420D40 with a
    /// rate other than 999) plus the car's own road entry's +0x08 (planner
    /// +0x10 + 0x30·own index, 0x41D5F9..0x41D60F), its half extent across
    /// its heading.
    pub fn lane_path(&self, routes: &AiRoutes, position: Vec3, l: usize, rate: f32, margin: f32) -> Vec<Vec3> {
        let f = &routes.file;
        let Some(here) = self.points.get(self.current) else { return Vec::new() };
        let mut lateral = self.lane_lateral(routes, position, l);
        let mut rate = rate;
        let mut last = here.s;
        let mut path = Vec::with_capacity(PATH_POINTS);
        for p in self.points.iter().filter(|p| p.s > self.distance).take(PATH_POINTS) {
            let step = rate * (p.s - last).max(0.0);
            last = p.s;
            let from = lateral;
            let moved = if from > 0.0 { (from - step).max(0.0) } else { (from + step).min(0.0) };
            let adj = p.lane_adjust[l - 2];
            let (lo, hi) = lane_room(f, p.record, p.cp, p.backward, l);
            let (lo, hi) = (lo - adj, hi - adj);
            let (lo, hi) = ((lo + margin).min(0.0), (hi - margin).max(0.0));
            lateral = moved.max(lo).min(hi);
            // The direction of travel: towards 0 (the record's offset).
            let toward = if from < 0.0 { 1.0 } else { -1.0 };
            if lateral.abs() > 0.001 && (lateral - from) * toward < 0.0 {
                rate = 0.0;
            }
            let cp = &f.records[p.record].points[p.cp];
            path.push(f.point(p.record, p.cp, p.backward, p.offset, lane_offset(cp, lane(l, p.backward)) + adj + lateral));
        }
        path
    }

    /// A point's place on the racing line (0x4122C0 at its own s, lane 0).
    pub(super) fn smooth(&mut self, f: &RouteFile, from: usize) {
        let n = self.points.len();
        if n == 0 {
            return;
        }
        let mut i = from.min(n - 1) as isize;
        let mut plain = 0;
        while i >= 0 && plain < 2 {
            if self.points[i as usize].inserted.is_none() {
                plain += 1;
            }
            i -= 1;
        }
        let mut i0 = i.max(0) as usize;
        let scaled = |v: Vec2, len: f32| {
            let m = v.length() / len;
            if m != 0.0 { v / m } else { Vec2::X }
        };
        while i0 < n {
            while i0 < n && self.points[i0].inserted.is_some() {
                i0 += 1;
            }
            let mut i1 = i0 + 1;
            while i1 < n && self.points[i1].inserted.is_some() {
                i1 += 1;
            }
            if i0 < n && i1 < n && i1 - i0 > 1 {
                let (a, b) = (&self.points[i0], &self.points[i1]);
                let (s0, span) = (a.s, b.s - a.s);
                // At the list's first point the start tangent is the point's
                // vt+0x20 (0x41A4DF, lanes 0x41A567), the way back against its
                // travel: forward 0x40D090 → 0x401AA0 (the previous control
                // point's direction reversed, its own for the first),
                // backward 0x40D2C0 (its own direction); the end's is vt+0x1C (0x41A6D4),
                // the travel direction. The clone took the travel direction at
                // both ends, which bent the line beside the start grid by up
                // to 0.1 m (docs/notes/parity/racer-traffic-217.md).
                let (dir_a, dir_b) =
                    (f.direction(a.record, a.cp, !a.backward), f.direction(b.record, b.cp, b.backward));
                let len = span * 0.75;
                let p0 = self.racing_point(f, a).truncate();
                let p1 = self.racing_point(f, b).truncate();
                let t0 = if i0 > 0 {
                    scaled(p0 - self.racing_point(f, &self.points[i0 - 1]).truncate(), len)
                } else {
                    scaled(dir_a, len)
                };
                let next = (i1 + 1..n).find(|&k| self.points[k].inserted.is_none());
                let t1 = match next {
                    Some(k) => scaled(self.racing_point(f, &self.points[k]).truncate() - p1, len),
                    None => scaled(f.direction(b.record, b.cp, b.backward), len),
                };
                for k in i0 + 1..i1 {
                    let h = hermite(p0, t0, p1, t1, (self.points[k].s - s0) * (1.0 / span));
                    let p = &self.points[k];
                    let cp = &f.records[p.record].points[p.cp];
                    let delta =
                        f.lateral(p.record, p.cp, p.backward, h) - (lane_offset(cp, lane(0, p.backward)) + p.adjust);
                    self.points[k].adjust += delta;
                }
                // Lanes 2–5 bend the same way (+0x08…): each lane's own
                // curve between its places at i0 and i1 (0x4122C0 on the
                // lane), the tangents from its place at i0 − 1 and to its
                // place at the next plain point.
                for l in 2..=5 {
                    let place = |p: &FuturePoint| Self::lane_place(f, p, l);
                    let (q0, q1) = (place(&self.points[i0]), place(&self.points[i1]));
                    let u0 = if i0 > 0 {
                        scaled(q0 - place(&self.points[i0 - 1]), len)
                    } else {
                        scaled(dir_a, len)
                    };
                    let u1 = match next {
                        Some(k) => scaled(place(&self.points[k]) - q1, len),
                        None => scaled(dir_b, len),
                    };
                    for k in i0 + 1..i1 {
                        let h = hermite(q0, u0, q1, u1, (self.points[k].s - s0) * (1.0 / span));
                        let p = &self.points[k];
                        let cp = &f.records[p.record].points[p.cp];
                        let delta = f.lateral(p.record, p.cp, p.backward, h)
                            - (lane_offset(cp, lane(l, p.backward)) + p.lane_adjust[l - 2]);
                        self.points[k].lane_adjust[l - 2] += delta;
                    }
                }
            }
            i0 = i1;
        }
    }

    /// A point's place on traffic lane `l` (2–5): 0x4122C0 at its own
    /// +0x58 with the lane's position and the point's lane adjustment.
    pub(super) fn lane_place(f: &RouteFile, p: &FuturePoint, l: usize) -> Vec2 {
        let cp = &f.records[p.record].points[p.cp];
        f.point(p.record, p.cp, p.backward, p.offset, lane_offset(cp, lane(l, p.backward)) + p.lane_adjust[l - 2]).truncate()
    }

    /// A driven path point read back through the walk (0x419C60 and
    /// 0x419CC0, both from 0x41BFE0's re-plan test; 0x419C60 also from
    /// action 0x13's near test 0x42BD33): the point's control point
    /// (0x4052C0: path +0x150 / +0x178 at the point's index, none for an
    /// empty slot) is looked up in the list (0x411C80: the first point
    /// with that record and control point, an inserted or filled point's
    /// base before the point itself); on that list point the place's
    /// offset off the racing line (0x4123C0 with lane 0: the lateral
    /// vt+0x34 less the lane's position and the point's adjust) and its
    /// distance along the list (0x40AE30: +0x54 − +0x58 + the along
    /// vt+0x2C). With no such list point both are 0 (the float local the
    /// two functions start at 0, 0x419C77 / 0x419CD7). **Verified** (dis
    /// 0x419C60–0x419D10, 0x4052C0, 0x411C80, 0x4123C0, 0x40AE30).
    pub(super) fn driven_at(&self, f: &RouteFile, p: &LinePoint) -> (f32, f32) {
        let Some(q) = self.points.iter().find(|q| q.record == p.record && q.cp == p.cp) else {
            return (0.0, 0.0);
        };
        let cp = &f.records[q.record].points[q.cp];
        let at = p.pos.truncate();
        let line = lane_offset(cp, lane(0, q.backward)) + q.adjust;
        (f.lateral(q.record, q.cp, q.backward, at) - line, q.s - q.offset + f.along(q.record, q.cp, q.backward, at))
    }

    pub(super) fn racing_point(&self, f: &RouteFile, p: &FuturePoint) -> Vec3 {
        if let Some(q) = p.inserted {
            return q;
        }
        self.line_point(f, p, p.offset, 0.0)
    }

    pub(super) fn line_point(&self, f: &RouteFile, p: &FuturePoint, d: f32, extra: f32) -> Vec3 {
        let cp = &f.records[p.record].points[p.cp];
        let l = lane_offset(cp, lane(0, p.backward)) + p.adjust + extra;
        f.point(p.record, p.cp, p.backward, d, l)
    }

    /// The racing line at a distance along the list, `extra` metres to
    /// the right (0x4122C0 from the point at or before `s`).
    pub(super) fn point_at(&self, f: &RouteFile, s: f32, extra: f32) -> Vec3 {
        let p = self.points.iter().rev().find(|p| p.s <= s).unwrap_or(&self.points[0]);
        self.line_point(f, p, s - p.s + p.offset, extra)
    }

    /// Where the car is along the list (0x419B20): the nearest point by
    /// ground distance plus 10× the height difference (0x4198C0), then the
    /// one whose stretch holds the car; its distance (0x40AE30).
    pub(super) fn project(&mut self, f: &RouteFile, position: Vec3) {
        let score = |p: &FuturePoint| {
            let q = self.racing_point(f, p);
            q.truncate().distance(position.truncate())
                + (f.records[p.record].points[p.cp].position.z - position.z).abs() * 10.0
        };
        let Some(mut i) =
            (0..self.points.len()).min_by(|&a, &b| score(&self.points[a]).total_cmp(&score(&self.points[b])))
        else {
            return;
        };
        let s_of = |i: usize| {
            let p = &self.points[i];
            p.s - p.offset + f.along(p.record, p.cp, p.backward, position.truncate())
        };
        let mut s = s_of(i);
        while i + 1 < self.points.len() && self.points[i + 1].s <= s {
            i += 1;
            s = s_of(i);
        }
        while i > 0 && self.points[i].s > s {
            i -= 1;
            s = s_of(i);
        }
        let p = &self.points[i];
        let cp = &f.records[p.record].points[p.cp];
        let side = f.lateral(p.record, p.cp, p.backward, position.truncate());
        // The road's right half is the record's right forward, its left
        // backward.
        let edge = if (side >= 0.0) != p.backward { cp.half_width[1] } else { cp.half_width[0] };
        self.off_road = side.abs() - edge;
        self.lateral = side - lane_offset(cp, lane(0, p.backward)) - p.adjust;
        self.current = i;
        self.distance = s;
    }
}

/// A FuturePoint's room for lane `l` (0x41FD50 from the point's slots
/// +0x0C / +0x10: forward 0x40B2A0 / 0x40B1F0, backward 0x40B840 /
/// 0x40B780): from the lane's position (0x401C40) to the road's left and
/// right edges (control point +0x14 / +0x16, the halves swapped backward).
/// The point's own lane adjustment (+0x08.. for lanes 2–5) is taken off by
/// the caller (`lane_path`). 0x41FD50's pass back from the
/// list's end limits each point's bounds by the next one's ± (Δs × 99999,
/// 0x784360; three times that on a slope beyond ∓0.12, 0x7854E0 /
/// 0x785368): with any distance between the points it never binds.
pub fn lane_room(f: &ob_formats::formats::route_data::RouteFile, record: usize, cp: usize, backward: bool, l: usize) -> (f32, f32) {
    let point = &f.records[record].points[cp];
    let c = lane_offset(point, lane(l, backward));
    let [left, right] = if backward { [point.half_width[1], point.half_width[0]] } else { point.half_width };
    (-left - c, right - c)
}
