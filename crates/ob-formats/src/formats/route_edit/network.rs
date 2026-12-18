//! The AI route files with a mod's road edits in them: [`apply`] reads a
//! `Routes<track><F|B>.bin` or `RoutesFreeRoam.bin` as its raw records
//! (layouts: [`crate::formats::ai_routes`]), changes the roads the edits
//! name and writes the file back. Bytes no edit touches stay as they are,
//! and a file no edit touches is given back unchanged.
//!
//! Points, junctions and intersections name each other by a number of
//! their own while the edits run, so points can come and go; the indices
//! are written at the end.

use std::collections::{HashMap, HashSet};

use glam::{Vec2, Vec3};

use super::{JOIN_REACH, LANE_SPEED, Lanes, MAX_ROADS, PointKey, RoadEdit, RoadKey, RoadPoint, sample};
use crate::formats::bundle::chunks;

/// Which of the two kinds of route file is edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// The open world's network: every edit applies.
    OpenWorld,
    /// A race of the original's: it holds the part of the network the race
    /// uses. Its racers keep their course: an added road carries traffic
    /// only, and a removed one loses its traffic but stays under the race.
    Race,
}

/// What an edit, or an end of an added road, could not do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The road or point named is not in the data (or not where the edit has it).
    Missing,
    /// The road's point is the last two's: a road keeps two.
    TooShort,
    /// The road's end (true: its last) is too far from the road it joins.
    Far(bool),
    /// The two roads to join do not meet near the place.
    Apart,
    /// No number is left for another road.
    Full,
    /// The road ends without a way on (true: at its last point).
    DeadEnd(bool),
}

/// The edited file.
#[derive(Clone, Debug, Default)]
pub struct Applied {
    pub bytes: Vec<u8>,
    /// Whether any edit changed the file.
    pub changed: bool,
    /// The record id of every road the mods made (present in this file).
    pub made: Vec<(RoadKey, u16)>,
    /// For every record an edit changed or made: what each of its points
    /// is called (the ones the engine puts in for a junction have none).
    pub points: HashMap<u16, Vec<Option<PointKey>>>,
    /// What went wrong, by edit.
    pub troubles: Vec<(usize, Trouble)>,
}

const HEAD: usize = 0x8C;
const POINT: usize = 0x38;
const JUNCTION: usize = 32;
const CROSSING: usize = 0x114;
/// How far before a crossing a turn leaves its road, and after it the
/// place it arrives at, metres (the original's turns: about 5.5 and 5).
const TURN: f32 = 5.5;
/// Two roads are driven straight through where their directions agree this well (cos 35°).
const STRAIGHT: f32 = 0.82;

#[derive(Clone)]
struct Pt {
    raw: [u8; POINT],
    uid: u32,
    key: Option<PointKey>,
    /// The junctions at the point, by their place in [`Net::junctions`].
    slots: Vec<usize>,
    /// The traffic intersection it stands at, by its place in the list.
    crossing: Option<usize>,
    moved: bool,
}

#[derive(Clone)]
struct Road {
    key: RoadKey,
    id: u16,
    head: [u8; HEAD],
    pts: Vec<Pt>,
    touched: bool,
}

#[derive(Clone)]
struct Link {
    raw: [u8; JUNCTION],
    target: Option<u32>,
    own: Option<u32>,
    gone: bool,
}

#[derive(Clone)]
struct Crossing {
    raw: [u8; CROSSING],
    at: [Option<u32>; 2],
    gone: bool,
}

fn g16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn g32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn gf(b: &[u8], at: usize) -> f32 {
    f32::from_bits(g32(b, at))
}
fn p16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}
fn p32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}
fn pf(b: &mut [u8], at: usize, v: f32) {
    p32(b, at, v.to_bits());
}

impl Pt {
    fn xy(&self) -> Vec2 {
        Vec2::new(gf(&self.raw, 0), gf(&self.raw, 4))
    }
    fn z(&self) -> f32 {
        f32::from(g16(&self.raw, 0x12) as i16) / 8.0
    }
    fn place(&mut self, p: Vec3) {
        pf(&mut self.raw, 0, p.x);
        pf(&mut self.raw, 4, p.y);
        p16(&mut self.raw, 0x12, (p.z * 8.0).round().clamp(-32768.0, 32767.0) as i16 as u16);
        self.moved = true;
    }
    fn width(&self) -> [f32; 2] {
        [f32::from(g16(&self.raw, 0x14)) / 256.0, f32::from(g16(&self.raw, 0x16)) / 256.0]
    }
    fn set_width(&mut self, w: [f32; 2]) {
        p16(&mut self.raw, 0x14, (w[0] * 256.0).round().clamp(0.0, 65535.0) as u16);
        p16(&mut self.raw, 0x16, (w[1] * 256.0).round().clamp(0.0, 65535.0) as u16);
    }
    fn flags(&self) -> u32 {
        g32(&self.raw, 0x0C)
    }
}

struct Net {
    roads: Vec<Road>,
    links: Vec<Link>,
    crossings: Vec<Crossing>,
    next: u32,
    mode: Use,
}

/// One way away from a place on a road.
#[derive(Clone, Copy, Debug)]
struct Arm {
    road: usize,
    at: u32,
    /// Away from the place the way the road's points run.
    forward: bool,
}

impl Net {
    fn read(data: &[u8], mode: Use) -> Net {
        let mut n = Net { roads: Vec::new(), links: Vec::new(), crossings: Vec::new(), next: 1, mode };
        for c in chunks(data, 0) {
            match c.id {
                0x34121 => {
                    let mut at = 0;
                    while at + HEAD <= c.body.len() {
                        let count = (g16(c.body, at + 0x34) as i16).max(0) as usize;
                        let end = at + HEAD + count * POINT;
                        if end > c.body.len() {
                            break;
                        }
                        let head: [u8; HEAD] = c.body[at..at + HEAD].try_into().expect("a head");
                        let id = g16(&head, 0x0A);
                        let pts = (0..count)
                            .map(|k| {
                                let o = at + HEAD + k * POINT;
                                n.next += 1;
                                Pt {
                                    raw: c.body[o..o + POINT].try_into().expect("a point"),
                                    uid: n.next,
                                    key: Some(PointKey::Index(k as u16)),
                                    slots: Vec::new(),
                                    crossing: None,
                                    moved: false,
                                }
                            })
                            .collect();
                        n.roads.push(Road { key: RoadKey::Original(id), id, head, pts, touched: false });
                        at = end;
                    }
                }
                0x34122 if c.body.len() >= 4 => {
                    for raw in c.body[4..].chunks_exact(JUNCTION) {
                        n.links.push(Link {
                            raw: raw.try_into().expect("a junction"),
                            target: None,
                            own: None,
                            gone: false,
                        });
                    }
                }
                0x34123 => {
                    for raw in c.body.chunks_exact(CROSSING) {
                        n.crossings.push(Crossing {
                            raw: raw.try_into().expect("a crossing"),
                            at: [None; 2],
                            gone: false,
                        });
                    }
                }
                _ => {}
            }
        }
        let by_id: HashMap<u16, usize> = n.roads.iter().enumerate().map(|(k, r)| (r.id, k)).collect();
        let uid =
            |road: u16, point: u16| by_id.get(&road).and_then(|&r| n.roads[r].pts.get(point as usize)).map(|p| p.uid);
        let links: Vec<(Option<u32>, Option<u32>)> = n
            .links
            .iter()
            .map(|l| (uid(g16(&l.raw, 8), g16(&l.raw, 4)), uid(g16(&l.raw, 0x0A), g16(&l.raw, 6))))
            .collect();
        let crossings: Vec<[Option<u32>; 2]> = n
            .crossings
            .iter()
            .map(|x| [uid(g16(&x.raw, 4), g16(&x.raw, 0x0A)), uid(g16(&x.raw, 6), g16(&x.raw, 0x0C))])
            .collect();
        for (l, (t, o)) in n.links.iter_mut().zip(links) {
            (l.target, l.own) = (t, o);
        }
        for (x, at) in n.crossings.iter_mut().zip(crossings) {
            x.at = at;
        }
        let (nl, nx) = (n.links.len(), n.crossings.len());
        for r in &mut n.roads {
            for p in &mut r.pts {
                p.slots =
                    [g16(&p.raw, 0x1C), g16(&p.raw, 0x1E)].into_iter().map(usize::from).filter(|&j| j < nl).collect();
                let x = (p.flags() >> 19 & 0x3F) as usize;
                p.crossing = (x != 0x3F && x < nx).then_some(x);
            }
        }
        n
    }

    fn road(&self, key: &RoadKey) -> Option<usize> {
        self.roads.iter().position(|r| r.key == *key)
    }

    fn index(&self, road: usize, uid: u32) -> usize {
        self.roads[road].pts.iter().position(|p| p.uid == uid).expect("a road's own point")
    }

    fn line(&self, road: usize) -> Vec<Vec2> {
        self.roads[road].pts.iter().map(Pt::xy).collect()
    }

    /// The point `index` of the original's road `id` when it stands at `at`.
    fn original(&self, id: u16, index: u16, at: [f32; 2]) -> Option<(usize, usize)> {
        let road = self.road(&RoadKey::Original(id))?;
        let k = self.roads[road].pts.iter().position(|p| p.key == Some(PointKey::Index(index)))?;
        Some((road, k)).filter(|_| self.stands(road, k, at))
    }

    fn stands(&self, road: usize, k: usize, at: [f32; 2]) -> bool {
        self.roads[road].pts[k].xy().distance(Vec2::from_array(at)) < 0.6
    }

    /// A point between the road's `k`-th and the next, `t` of the way.
    fn between(&mut self, road: usize, k: usize, t: f32) -> Pt {
        let (a, b) = (&self.roads[road].pts[k], &self.roads[road].pts[k + 1]);
        let mut p = a.clone();
        let mix = |x: f32, y: f32| x + (y - x) * t;
        let at = a.xy().lerp(b.xy(), t).extend(mix(a.z(), b.z()));
        let (wa, wb) = (a.width(), b.width());
        let coord = mix(gf(&a.raw, 8), gf(&b.raw, 8));
        for l in 0x22..0x2C {
            p.raw[l] = mix(f32::from(a.raw[l] as i8), f32::from(b.raw[l] as i8)).round() as i8 as u8;
        }
        p.place(at);
        p.set_width([mix(wa[0], wb[0]), mix(wa[1], wb[1])]);
        pf(&mut p.raw, 8, coord);
        p.slots.clear();
        p.crossing = None;
        p.key = None;
        self.next += 1;
        p.uid = self.next;
        p
    }

    fn put(&mut self, road: usize, after: usize, p: Pt) -> u32 {
        let uid = p.uid;
        self.roads[road].pts.insert(after + 1, p);
        self.roads[road].touched = true;
        uid
    }

    /// Takes a road's point out: what was joined at it is joined at its
    /// neighbour from now on.
    fn take(&mut self, road: usize, k: usize) -> bool {
        if self.roads[road].pts.len() < 3 {
            return false;
        }
        let p = self.roads[road].pts.remove(k);
        let near = if k == 0 {
            0
        } else if k >= self.roads[road].pts.len() {
            k - 1
        } else {
            let d = |i: usize| self.roads[road].pts[i].xy().distance(p.xy());
            if d(k - 1) < d(k) { k - 1 } else { k }
        };
        for i in [k.saturating_sub(1), k.min(self.roads[road].pts.len() - 1)] {
            self.roads[road].pts[i].moved = true;
        }
        let to = self.roads[road].pts[near].uid;
        for l in &mut self.links {
            for e in [&mut l.target, &mut l.own] {
                if *e == Some(p.uid) {
                    *e = Some(to);
                }
            }
        }
        for j in p.slots {
            if self.roads[road].pts[near].slots.len() < 2 {
                self.roads[road].pts[near].slots.push(j);
            } else {
                self.links[j].gone = true;
            }
        }
        if let Some(x) = p.crossing {
            for e in &mut self.crossings[x].at {
                if *e == Some(p.uid) {
                    *e = Some(to);
                }
            }
            if self.roads[road].pts[near].crossing.is_none() {
                self.roads[road].pts[near].crossing = Some(x);
            } else {
                self.crossings[x].gone = true;
            }
        }
        self.roads[road].touched = true;
        true
    }

    fn free_id(&self) -> Option<u16> {
        let used: HashSet<u16> = self.roads.iter().map(|r| r.id).collect();
        let top = used.iter().copied().filter(|&i| i < MAX_ROADS).max().unwrap_or(0);
        (top + 1..MAX_ROADS).find(|i| !used.contains(i)).or_else(|| (1..MAX_ROADS).rev().find(|i| !used.contains(i)))
    }

    /// A road of its own from sampled points.
    fn add(&mut self, key: RoadKey, id: u16, points: &[RoadPoint], drawn: &[RoadPoint], lanes: &Lanes) -> usize {
        let mut head = [0u8; HEAD];
        p32(&mut head, 0, 0x0B);
        p32(&mut head, 4, 0x0B);
        p16(&mut head, 8, 1);
        p16(&mut head, 0x0A, id);
        head[0x10..0x16].copy_from_slice(b"ObRoad");
        pf(&mut head, 0x30, 1.0);
        head[0x44..0x54].fill(0xFF);
        p32(&mut head, 0x70, 0x007F_E141);
        for at in [0x74, 0x7C] {
            head[at + 1] = 1;
            pf(&mut head, at + 4, 999.0);
        }
        let mut drawn = drawn.iter().enumerate().peekable();
        let pts = points
            .iter()
            .map(|p| {
                let mut raw = [0u8; POINT];
                p32(&mut raw, 0x0C, u32::from(id) | 0x1000 | 0x3F << 19 | 0xF << 25);
                for l in 2..10 {
                    raw[0x22 + l] = 0xFF;
                    raw[0x2C + l] = 6;
                }
                raw[0x2C] = 100;
                raw[0x2D] = 100;
                self.next += 1;
                let key = drawn.next_if(|(_, d)| d.position == p.position).map(|(k, _)| PointKey::Index(k as u16));
                let mut o = Pt { raw, uid: self.next, key, slots: Vec::new(), crossing: None, moved: true };
                o.place(Vec3::from_array(p.position));
                o.set_width(p.width);
                o
            })
            .collect();
        self.roads.push(Road { key, id, head, pts, touched: true });
        let road = self.roads.len() - 1;
        let lanes = Lanes { speed: Some(lanes.speed.unwrap_or(LANE_SPEED)), ..lanes.clone() };
        self.set_lanes(road, &lanes);
        road
    }

    /// The road's traffic lanes: which of the record's lanes 2–5 / 6–9
    /// exist, where each lies on every point and how fast it is driven.
    /// The slots follow the original's: one lane is the third of its side,
    /// two the second and third, the rightmost last.
    fn set_lanes(&mut self, road: usize, lanes: &Lanes) {
        let r = &mut self.roads[road];
        r.touched = true;
        match lanes.racers {
            Some(false) => r.head[0x71] |= 4,
            Some(true) => r.head[0x71] &= !4,
            None => {}
        }
        let mut places: [Option<f32>; 8] = [None; 8];
        for (side, list, sign) in [(0, &lanes.forward, 1.0), (4, &lanes.backward, -1.0f32)] {
            let mut own: Vec<f32> = list.iter().take(4).map(|o| o * sign).collect();
            own.sort_by(f32::total_cmp);
            let first = match own.len() {
                1 => 2,
                2 => 1,
                _ => 0,
            };
            for (k, o) in own.into_iter().enumerate() {
                places[side + first + k] = Some(o);
            }
        }
        let had: Vec<usize> = (0..8).filter(|&l| r.head[0x84 + l] != 0).collect();
        for p in &mut r.pts {
            let wide = p.width()[0].max(p.width()[1]).max(0.1);
            let was = had.iter().map(|&l| p.raw[0x2E + l]).max().unwrap_or(0);
            for (l, o) in places.iter().enumerate() {
                let Some(o) = o else {
                    p.raw[0x24 + l] = 0xFF;
                    p.raw[0x2E + l] = 6;
                    continue;
                };
                p.raw[0x24 + l] = (o * 128.0 / wide).round().clamp(-127.0, 127.0) as i8 as u8;
                // Where the road is slow for a turn it stays slow.
                p.raw[0x2E + l] = match lanes.speed {
                    Some(v) if was == 0 || was >= 8 => v.round() as u8,
                    _ if was != 0 => was,
                    _ => LANE_SPEED as u8,
                };
            }
        }
        for (l, o) in places.iter().enumerate() {
            r.head[0x84 + l] = u8::from(o.is_some());
        }
    }

    fn has_lanes(&self, road: usize, forward: bool) -> bool {
        let at = if forward { 0x84 } else { 0x88 };
        self.roads[road].head[at..at + 4].iter().any(|&l| l != 0)
    }

    /// The ways away from a place on a road; at a road's end also the way
    /// on into the road it is driven straight into.
    fn arms(&self, road: usize, at: u32) -> Vec<Arm> {
        let k = self.index(road, at);
        let last = self.roads[road].pts.len() - 1;
        let mut out = Vec::new();
        if k < last {
            out.push(Arm { road, at, forward: true });
        }
        if k > 0 {
            out.push(Arm { road, at, forward: false });
        }
        if out.len() == 1 {
            let leaving = !out[0].forward;
            let on = self.roads[road].pts[k].slots.iter().find_map(|&j| {
                let l = &self.links[j];
                let f = g32(&l.raw, 0x0C);
                if l.gone || f >> 8 & 0xF != 2 || f >> 26 & 1 != 0 || (f >> 18 & 1 != 0) == leaving {
                    return None;
                }
                let t = l.target?;
                let r = self.roads.iter().position(|r| r.pts.iter().any(|p| p.uid == t)).filter(|&r| r != road)?;
                let forward = leaving ^ (f >> 23 & 1 != 0);
                let k = self.index(r, t);
                let goes = if forward { k + 1 < self.roads[r].pts.len() } else { k > 0 };
                goes.then_some(Arm { road: r, at: t, forward })
            });
            out.extend(on);
        }
        out
    }

    /// The direction away from the place along an arm.
    fn heading(&self, a: Arm) -> Vec2 {
        let pts = &self.roads[a.road].pts;
        let mut k = self.index(a.road, a.at);
        let from = pts[k].xy();
        let mut to = from;
        while to.distance(from) < 6.0 {
            let next = if a.forward { Some(k + 1).filter(|&n| n < pts.len()) } else { k.checked_sub(1) };
            let Some(n) = next else { break };
            k = n;
            to = pts[k].xy();
        }
        (to - from).normalize_or_zero()
    }

    /// The road's point about `dist` metres along the arm with room for
    /// `need` more junctions, put in when there is none.
    fn along(&mut self, a: Arm, dist: f32, need: usize) -> u32 {
        for extra in 0..8 {
            let want = dist + 2.5 * extra as f32;
            let mut k = self.index(a.road, a.at);
            let mut gone = 0.0;
            loop {
                let pts = &self.roads[a.road].pts;
                let next = if a.forward { Some(k + 1).filter(|&n| n < pts.len()) } else { k.checked_sub(1) };
                // The road is shorter than that: its far end.
                let Some(n) = next else {
                    if pts[k].slots.len() + need <= 2 || gone < 2.0 {
                        return pts[k].uid;
                    }
                    break;
                };
                let step = pts[k].xy().distance(pts[n].xy());
                if gone > 0.0 && (gone - want).abs() < 1.5 && pts[k].slots.len() + need <= 2 {
                    return pts[k].uid;
                }
                if gone + step > want + 1.5 && want - gone > 1.0 {
                    let t = ((want - gone) / step).clamp(0.05, 0.95);
                    let (low, t) = if a.forward { (k, t) } else { (n, 1.0 - t) };
                    let p = self.between(a.road, low, t);
                    return self.put(a.road, low, p);
                }
                gone += step;
                k = n;
                if gone > want + 1.5 {
                    break;
                }
            }
        }
        a.at
    }

    /// The place on a road nearest `p`, as one of its points: an end
    /// within 8 m, a point within 2 m, else a new one.
    fn meet(&mut self, road: usize, p: Vec2, reach: f32) -> Option<u32> {
        let line = self.line(road);
        let (k, t, d) = super::nearest(&line, p)?;
        if d > reach {
            return None;
        }
        let pts = &self.roads[road].pts;
        let at = line[k].lerp(line[k + 1], t);
        for end in [0, line.len() - 1] {
            if line[end].distance(at) < 8.0 {
                return Some(pts[end].uid);
            }
        }
        for i in [k, k + 1] {
            if line[i].distance(at) < 2.0 {
                return Some(pts[i].uid);
            }
        }
        let q = self.between(road, k, t);
        Some(self.put(road, k, q))
    }

    /// Joins two roads at a place of each: from every way in of one to
    /// every way out of the other and back.
    fn join(&mut self, (a, at_a): (usize, u32), (b, at_b): (usize, u32)) {
        let (arms_a, arms_b) = (self.arms(a, at_a), self.arms(b, at_b));
        for (from, to) in [(&arms_a, &arms_b), (&arms_b, &arms_a)] {
            for &f in from.iter() {
                self.ways(f, to);
            }
        }
        // Where they cross, the traffic of the two roads takes turns.
        let (ka, kb) = (self.index(a, at_a), self.index(b, at_b));
        let free = self.roads[a].pts[ka].crossing.is_none() && self.roads[b].pts[kb].crossing.is_none();
        let bend =
            arms_a.iter().any(|&x| arms_b.iter().any(|&y| self.heading(x).dot(self.heading(y)).abs() < STRAIGHT));
        if free && bend && arms_a.len() + arms_b.len() > 2 && self.crossings.iter().filter(|x| !x.gone).count() < 0x3E {
            let mut raw = [0u8; CROSSING];
            p32(&mut raw, 0, 1);
            p16(&mut raw, 8, 0xFFFF);
            p32(&mut raw, 0x10, 0xFFFF_FFFF);
            // The sixteen empty car slots, as the original's file has them.
            for s in raw[0x14..].chunks_exact_mut(16) {
                p32(s, 4, 0xFFFF_FFFF);
                pf(s, 8, -1.0);
                pf(s, 12, -1.0);
            }
            let x = self.crossings.len();
            self.crossings.push(Crossing { raw, at: [Some(at_a), Some(at_b)], gone: false });
            self.roads[a].pts[ka].crossing = Some(x);
            self.roads[b].pts[kb].crossing = Some(x);
        }
    }

    /// The junctions of one way in: to each of the ways out.
    fn ways(&mut self, from: Arm, outs: &[Arm]) {
        let come = -self.heading(from);
        // The road goes on past the place when the place is not its end there.
        let k = self.index(from.road, from.at);
        let ends = if from.forward { k == 0 } else { k + 1 == self.roads[from.road].pts.len() };
        let backward = from.forward;
        // A road that already has its way on there only gets branches.
        let held = ends
            && self.roads[from.road].pts[k].slots.iter().any(|&j| {
                let f = g32(&self.links[j].raw, 0x0C);
                !self.links[j].gone && (f >> 18 & 1 != 0) == backward && f >> 8 & 0xF == 2
            });
        let must = ends && !held;
        let mut outs: Vec<(Arm, Vec2, f32)> = outs
            .iter()
            .map(|&o| {
                let h = self.heading(o);
                (o, h, come.dot(h))
            })
            .filter(|o| o.2 > -0.95)
            .collect();
        // Right turns first, the way straight on (or the left) last.
        let right = |h: Vec2| come.x * h.y - come.y * h.x < 0.0;
        outs.sort_by_key(|o| (o.2 >= STRAIGHT, !right(o.1)));
        outs.truncate(2);
        let driven = outs.iter().rposition(|o| self.has_lanes(o.0.road, o.0.forward));
        let count = outs.len();
        for (i, &(o, h, cos)) in outs.iter().enumerate() {
            let straight = cos >= STRAIGHT;
            let own = if straight && ends { from.at } else { self.along(from, TURN, 1) };
            let starts = {
                let k = self.index(o.road, o.at);
                if o.forward { k == 0 } else { k + 1 == self.roads[o.road].pts.len() }
            };
            let target = if straight && starts { o.at } else { self.along(o, TURN, 0) };
            let racers = if must && i + 1 == count { 2 } else { 4 };
            let traffic = if !self.has_lanes(o.road, o.forward) {
                7
            } else if must && driven == Some(i) {
                2
            } else if !must && !straight && !right(h) {
                // Traffic does not cut across the other way's lanes (the original's crossings).
                7
            } else {
                4
            };
            self.link(own, target, (racers, traffic), backward, backward == o.forward, !straight);
        }
    }

    fn link(&mut self, own: u32, target: u32, (racers, traffic): (u32, u32), backward: bool, flips: bool, turn: bool) {
        let Some((road, k)) =
            self.roads.iter().enumerate().find_map(|(r, x)| x.pts.iter().position(|p| p.uid == own).map(|k| (r, k)))
        else {
            return;
        };
        if self.roads[road].pts[k].slots.len() >= 2 || self.links.len() >= 0xFFFE {
            return;
        }
        let file = racers | traffic << 4;
        // In an original's race no racer leaves the course for the new road.
        let live = if self.mode == Use::Race { 7 | traffic << 4 } else { file };
        let flags = live | file << 8 | u32::from(backward) << 18 | u32::from(flips) << 23 | u32::from(turn) << 26;
        let mut raw = [0u8; JUNCTION];
        p32(&mut raw, 0x0C, flags);
        p32(&mut raw, 0x10, 0xFFFF_FFFF);
        raw[0x18..0x20].fill(0xFF);
        self.links.push(Link { raw, target: Some(target), own: Some(own), gone: false });
        let j = self.links.len() - 1;
        // A branch is asked before the way on the road already has there.
        let before = racers == 4
            && self.roads[road].pts[k].slots.first().is_some_and(|&s| {
                let f = g32(&self.links[s].raw, 0x0C);
                matches!(f >> 8 & 0xF, 2 | 3)
            });
        let slots = &mut self.roads[road].pts[k].slots;
        if before {
            slots.insert(0, j)
        } else {
            slots.push(j)
        }
        self.roads[road].touched = true;
    }

    /// The end of a road without a way on: the walk stops there.
    fn close(&mut self, road: usize, last: bool) {
        let k = if last { self.roads[road].pts.len() - 1 } else { 0 };
        if self.roads[road].pts[k].slots.len() >= 2 {
            return;
        }
        let own = self.roads[road].pts[k].uid;
        let mut raw = [0u8; JUNCTION];
        p32(&mut raw, 0x0C, 0x3333 | u32::from(!last) << 18);
        p32(&mut raw, 0x10, 0xFFFF_FFFF);
        raw[0x18..0x20].fill(0xFF);
        self.links.push(Link { raw, target: Some(own), own: Some(own), gone: false });
        let j = self.links.len() - 1;
        self.roads[road].pts[k].slots.push(j);
        self.roads[road].touched = true;
    }

    /// Whether a way leaves the road at its end: a junction driven towards
    /// that end on one of its last points.
    fn leaves(&self, road: usize, last: bool) -> bool {
        let pts = &self.roads[road].pts;
        let end = pts[if last { pts.len() - 1 } else { 0 }].xy();
        let near: Vec<&Pt> = if last { pts.iter().rev().take(4).collect() } else { pts.iter().take(4).collect() };
        near.iter().filter(|p| p.xy().distance(end) < 4.0 * TURN).any(|p| {
            p.slots.iter().any(|&j| {
                let (l, f) = (&self.links[j], g32(&self.links[j].raw, 0x0C));
                !l.gone && (f >> 18 & 1 != 0) != last && f >> 8 & 0xF != 7
            })
        })
    }

    /// Writes lengths, directions and slopes where points moved, and the
    /// heads of the roads touched.
    fn settle(&mut self) {
        for r in self.roads.iter_mut().filter(|r| r.touched) {
            let n = r.pts.len();
            for i in 0..n.saturating_sub(1) {
                if !r.pts[i].moved && !r.pts[i + 1].moved {
                    continue;
                }
                let d = r.pts[i + 1].xy() - r.pts[i].xy();
                let (l, dz) = (d.length(), r.pts[i + 1].z() - r.pts[i].z());
                let t = d.try_normalize().unwrap_or(Vec2::X);
                let raw = &mut r.pts[i].raw;
                p16(raw, 0x10, (l * 256.0).round().clamp(1.0, 65535.0) as u16);
                p16(raw, 0x18, (t.x * 32767.0).round() as i16 as u16);
                p16(raw, 0x1A, (t.y * 32767.0).round() as i16 as u16);
                raw[0x21] = (if l > 0.0 { dz / l } else { 0.0 } * 128.0).round().clamp(-127.0, 127.0) as i8 as u8;
            }
            if n > 1 && (r.pts[n - 1].moved || r.pts[n - 2].moved) {
                let (t, grade): ([u8; 4], u8) =
                    (r.pts[n - 2].raw[0x18..0x1C].try_into().expect("four"), r.pts[n - 2].raw[0x21]);
                let raw = &mut r.pts[n - 1].raw;
                raw[0x18..0x1C].copy_from_slice(&t);
                raw[0x21] = grade;
                // Every last point of the original's reads 5 m.
                p16(raw, 0x10, 5 * 256);
            }
            p16(&mut r.head, 0x34, n as u16);
            p16(&mut r.head, 0x36, n as u16);
            let long: f32 = r.pts.iter().take(n.saturating_sub(1)).map(|p| f32::from(g16(&p.raw, 0x10)) / 256.0).sum();
            pf(&mut r.head, 0x40, long);
            let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
            for p in &r.pts {
                let w = p.width()[0].max(p.width()[1]);
                lo = lo.min(p.xy() - w);
                hi = hi.max(p.xy() + w);
            }
            for (at, v) in [(0x60, lo.x), (0x64, lo.y), (0x68, hi.x), (0x6C, hi.y)] {
                pf(&mut r.head, at, v);
            }
        }
    }

    fn write(&mut self, data: &[u8]) -> Vec<u8> {
        self.settle();
        let mut place: HashMap<u32, (u16, u16)> = HashMap::new();
        for r in &self.roads {
            for (k, p) in r.pts.iter().enumerate() {
                place.insert(p.uid, (r.id, k as u16));
            }
        }
        for l in &mut self.links {
            // A junction into a road that is gone goes with it.
            l.gone |= [l.target, l.own].into_iter().flatten().any(|u| !place.contains_key(&u));
        }
        for x in &mut self.crossings {
            x.gone |= x.at.iter().flatten().any(|u| !place.contains_key(u));
        }
        let number = |gone: Vec<bool>| -> Vec<Option<usize>> {
            let mut n = 0;
            gone.into_iter()
                .map(|g| {
                    (!g).then(|| {
                        n += 1;
                        n - 1
                    })
                })
                .collect()
        };
        let new_link = number(self.links.iter().map(|l| l.gone).collect());
        let new_crossing = number(self.crossings.iter().map(|x| x.gone).collect());
        let mut records = Vec::new();
        for r in &self.roads {
            records.extend_from_slice(&r.head);
            for p in &r.pts {
                let mut raw = p.raw;
                let slots: Vec<u16> = p.slots.iter().filter_map(|&j| new_link[j]).map(|j| j as u16).collect();
                for s in 0..2 {
                    p16(&mut raw, 0x1C + 2 * s, slots.get(s).copied().unwrap_or(0xFFFF));
                }
                let x = p.crossing.and_then(|x| new_crossing[x]).unwrap_or(0x3F) as u32;
                let f = p.flags() & !(0x3F << 19) & !0x7FF | x << 19 | p.flags() & 0x7FF;
                p32(&mut raw, 0x0C, f);
                records.extend_from_slice(&raw);
            }
        }
        let mut junctions = data_head(data);
        for l in self.links.iter().filter(|l| !l.gone) {
            let mut raw = l.raw;
            for (u, at) in [(l.target, 0), (l.own, 2)] {
                if let Some(&(id, k)) = u.and_then(|u| place.get(&u)) {
                    p16(&mut raw, 4 + at, k);
                    p16(&mut raw, 8 + at, id);
                }
            }
            junctions.extend_from_slice(&raw);
        }
        let mut crossings = Vec::new();
        for x in self.crossings.iter().filter(|x| !x.gone) {
            let mut raw = x.raw;
            for (s, u) in x.at.iter().enumerate() {
                if let Some(&(id, k)) = u.and_then(|u| place.get(&u)) {
                    p16(&mut raw, 4 + 2 * s, id);
                    p16(&mut raw, 0x0A + 2 * s, k);
                }
            }
            crossings.extend_from_slice(&raw);
        }
        let mut out = Vec::with_capacity(data.len() + 4096);
        let mut seen = [false; 3];
        let mut put = |id: u32, body: &[u8]| {
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(body);
        };
        for c in chunks(data, 0) {
            match c.id {
                0x34121 => {
                    if !std::mem::replace(&mut seen[0], true) {
                        put(c.id, &records);
                    }
                }
                0x34122 => {
                    if !std::mem::replace(&mut seen[1], true) {
                        put(c.id, &junctions);
                    }
                }
                0x34123 => {
                    if !std::mem::replace(&mut seen[2], true) {
                        put(c.id, &crossings);
                    }
                }
                _ => put(c.id, c.body),
            }
        }
        if !seen[1] && junctions.len() > 4 {
            put(0x34122, &junctions);
        }
        if !seen[2] && !crossings.is_empty() {
            put(0x34123, &crossings);
        }
        out
    }
}

/// The four bytes before the first junction, as the file has them.
fn data_head(data: &[u8]) -> Vec<u8> {
    chunks(data, 0).find(|c| c.id == 0x34122).and_then(|c| c.body.get(..4)).map_or_else(|| vec![0; 4], <[u8]>::to_vec)
}

/// The route file `data` with `edits` in it. The edits run in a fixed
/// order whatever order they are listed in: points, splits, new roads,
/// lanes, removals, joins.
pub fn apply(data: &[u8], edits: &[RoadEdit], mode: Use) -> Applied {
    let mut out = Applied { bytes: data.to_vec(), ..Default::default() };
    if edits.is_empty() {
        return out;
    }
    let mut net = Net::read(data, mode);
    if net.roads.is_empty() {
        return out;
    }
    let mut troubles: Vec<(usize, Trouble)> = Vec::new();
    let each = || edits.iter().enumerate();
    // Points: every one is found first, by its place in the original's road, then moved.
    let mut found: Vec<(usize, usize, u32)> = Vec::new();
    for (e, x) in each() {
        let (road, point, at) = match x {
            RoadEdit::Point { road, point, at, .. } | RoadEdit::Split { road, point, at, .. } => (*road, *point, *at),
            RoadEdit::Insert { road, after, at, .. } => (*road, *after, *at),
            _ => continue,
        };
        match net.original(road, point, at) {
            Some((r, k)) => found.push((e, r, net.roads[r].pts[k].uid)),
            None => troubles.push((e, Trouble::Missing)),
        }
    }
    let whole: Vec<(usize, usize)> = each()
        .filter_map(|(e, x)| match x {
            RoadEdit::Lanes { road: RoadKey::Original(id), at, .. }
            | RoadEdit::Remove { road: RoadKey::Original(id), at } => match net.original(*id, 0, *at) {
                Some((r, _)) => Some((e, r)),
                None => {
                    troubles.push((e, Trouble::Missing));
                    None
                }
            },
            _ => None,
        })
        .collect();
    // Inserted points first, the later ones of a road first, so a point's place in the road stays right; two after
    // one point stay in the order listed.
    for &(e, r, uid) in found.iter().rev() {
        if let RoadEdit::Insert { id, position, width, .. } = &edits[e] {
            let k = net.index(r, uid);
            if k + 1 >= net.roads[r].pts.len() {
                troubles.push((e, Trouble::Missing));
                continue;
            }
            let (p, a, b) = (Vec3::from_array(*position), net.roads[r].pts[k].xy(), net.roads[r].pts[k + 1].xy());
            let t = super::nearest(&[a, b], p.truncate()).map_or(0.5, |n| n.1);
            let mut q = net.between(r, k, t);
            q.place(p);
            q.set_width(*width);
            q.key = Some(PointKey::Added(id.clone()));
            net.put(r, k, q);
        }
    }
    for &(e, r, uid) in &found {
        if let RoadEdit::Point { position, width, remove, .. } = &edits[e] {
            let k = net.index(r, uid);
            if *remove {
                if !net.take(r, k) {
                    troubles.push((e, Trouble::TooShort));
                }
                continue;
            }
            let p = &mut net.roads[r].pts[k];
            if let Some(at) = position {
                p.place(Vec3::from_array(*at));
            }
            if let Some(w) = width {
                p.set_width(*w);
                p.moved = true;
            }
            net.roads[r].touched = true;
        }
    }
    // Splits, the later ones of a road first.
    let mut cuts: Vec<(usize, usize, u32)> =
        found.iter().copied().filter(|&(e, ..)| matches!(edits[e], RoadEdit::Split { .. })).collect();
    cuts.sort_by_key(|&(e, r, _)| match &edits[e] {
        RoadEdit::Split { point, .. } => (r, std::cmp::Reverse(*point)),
        _ => (r, std::cmp::Reverse(0)),
    });
    for (e, r, uid) in cuts {
        let RoadEdit::Split { id, .. } = &edits[e] else { continue };
        let Some(k) = net.roads[r].pts.iter().position(|p| p.uid == uid) else {
            troubles.push((e, Trouble::Missing));
            continue;
        };
        let Some(number) = net.free_id() else {
            troubles.push((e, Trouble::Full));
            continue;
        };
        if k == 0 || k + 1 >= net.roads[r].pts.len() {
            troubles.push((e, Trouble::Missing));
            continue;
        }
        split(&mut net, r, k, RoadKey::Added(id.clone()), number);
        out.made.push((RoadKey::Added(id.clone()), number));
    }
    // New roads: in a race's file only the ones that hang on a road it has.
    let mut present: HashSet<RoadKey> = net.roads.iter().map(|r| r.key.clone()).collect();
    let joined: Vec<(&RoadKey, &RoadKey)> = each()
        .filter_map(|(_, x)| match x {
            RoadEdit::Join { a, b, .. } => Some((a, b)),
            _ => None,
        })
        .collect();
    loop {
        let before = present.len();
        for (_, x) in each() {
            let RoadEdit::Road { id, start, end, .. } = x else { continue };
            let key = RoadKey::Added(id.clone());
            let hangs = [start, end].into_iter().flatten().any(|k| present.contains(k))
                || joined.iter().any(|(a, b)| (**a == key && present.contains(b)) || (**b == key && present.contains(a)))
                // Another road that is there ends on this one.
                || each().any(|(_, y)| match y {
                    RoadEdit::Road { id: o, start, end, .. } => {
                        present.contains(&RoadKey::Added(o.clone())) && [start, end].into_iter().flatten().any(|k| *k == key)
                    }
                    _ => false,
                });
            if hangs || mode == Use::OpenWorld {
                present.insert(key);
            }
        }
        if present.len() == before {
            break;
        }
    }
    let mut new: Vec<(usize, usize)> = Vec::new();
    for (e, x) in each() {
        let RoadEdit::Road { id, points, lanes, .. } = x else { continue };
        let key = RoadKey::Added(id.clone());
        if !present.contains(&key) || points.len() < 2 {
            continue;
        }
        let Some(number) = net.free_id() else {
            troubles.push((e, Trouble::Full));
            continue;
        };
        let road = net.add(key.clone(), number, &sample(points), points, lanes);
        out.made.push((key, number));
        new.push((e, road));
    }
    for (e, x) in each() {
        let (RoadEdit::Lanes { road, .. } | RoadEdit::Remove { road, .. }) = x else { continue };
        let r = match road {
            RoadKey::Original(_) => whole.iter().find(|w| w.0 == e).map(|w| w.1),
            RoadKey::Added(_) => net.road(road),
        };
        let Some(r) = r else {
            if matches!(road, RoadKey::Added(_)) {
                troubles.push((e, Trouble::Missing));
            }
            continue;
        };
        match x {
            RoadEdit::Lanes { lanes, .. } => net.set_lanes(r, lanes),
            _ => {
                let gone: HashSet<u32> = net.roads[r].pts.iter().map(|p| p.uid).collect();
                if mode == Use::Race {
                    net.set_lanes(r, &Lanes::default());
                    let into: Vec<usize> = (0..net.links.len())
                        .filter(|&j| net.links[j].target.is_some_and(|t| gone.contains(&t)))
                        .collect();
                    for j in into {
                        let own = net.links[j].own;
                        if own.is_some_and(|o| !gone.contains(&o)) {
                            let f = g32(&net.links[j].raw, 0x0C);
                            p32(&mut net.links[j].raw, 0x0C, f & !0xF0 | 0x70);
                        }
                    }
                } else {
                    // The roads that ended at it: their ends, to close below.
                    let ended: Vec<(usize, bool)> = net
                        .roads
                        .iter()
                        .enumerate()
                        .filter(|&(k, _)| k != r)
                        .flat_map(|(k, road)| {
                            [false, true].into_iter().filter_map(move |last| {
                                let p = if last { road.pts.last() } else { road.pts.first() }?;
                                Some((k, last, p))
                            })
                        })
                        .filter(|(.., p)| {
                            p.slots.iter().any(|&j| net.links[j].target.is_some_and(|t| gone.contains(&t)))
                        })
                        .map(|(k, last, _)| (k, last))
                        .collect();
                    for l in &mut net.links {
                        l.gone |= [l.target, l.own].into_iter().flatten().any(|u| gone.contains(&u));
                    }
                    for x in &mut net.crossings {
                        x.gone |= x.at.iter().flatten().any(|u| gone.contains(u));
                    }
                    let links = &net.links;
                    for road in &mut net.roads {
                        for p in &mut road.pts {
                            p.slots.retain(|&j| !links[j].gone);
                        }
                    }
                    net.roads[r].pts.clear();
                    net.roads[r].touched = true;
                    for (k, last) in ended {
                        if !net.roads[k].pts.is_empty() && !net.leaves(k, last) {
                            net.close(k, last);
                        }
                    }
                }
            }
        }
    }
    let alive = |net: &Net, key: &RoadKey| net.road(key).filter(|&r| !net.roads[r].pts.is_empty());
    for &(e, r) in &new {
        let RoadEdit::Road { start, end, .. } = &edits[e] else { continue };
        if net.roads[r].pts.is_empty() {
            continue;
        }
        for (last, to) in [(false, start), (true, end)] {
            let Some(b) = to.as_ref().and_then(|k| alive(&net, k)) else {
                if to.is_some() && mode == Use::OpenWorld {
                    troubles.push((e, Trouble::Missing));
                }
                continue;
            };
            let p = if last { net.roads[r].pts.last() } else { net.roads[r].pts.first() }.expect("two points");
            let (uid, at) = (p.uid, p.xy());
            match net.meet(b, at, JOIN_REACH) {
                Some(there) => net.join((r, uid), (b, there)),
                None => troubles.push((e, Trouble::Far(last))),
            }
        }
    }
    for (e, x) in each() {
        let RoadEdit::Join { a, b, at, .. } = x else { continue };
        let (Some(ra), Some(rb)) = (alive(&net, a), alive(&net, b)) else {
            troubles.push((e, Trouble::Missing));
            continue;
        };
        let at = Vec2::from_array(*at);
        match (net.meet(ra, at, JOIN_REACH), net.meet(rb, at, JOIN_REACH)) {
            (Some(pa), Some(pb)) => net.join((ra, pa), (rb, pb)),
            _ => troubles.push((e, Trouble::Apart)),
        }
    }
    for &(e, r) in &new {
        if net.roads[r].pts.is_empty() {
            continue;
        }
        for last in [false, true] {
            if !net.leaves(r, last) {
                net.close(r, last);
                troubles.push((e, Trouble::DeadEnd(last)));
            }
        }
    }
    net.roads.retain(|r| !r.pts.is_empty());
    let alive: HashSet<&RoadKey> = net.roads.iter().map(|r| &r.key).collect();
    out.made.retain(|(k, _)| alive.contains(k));
    out.changed = net.roads.iter().any(|r| r.touched) || net.links.iter().any(|l| l.gone);
    if out.changed {
        out.points = net
            .roads
            .iter()
            .filter(|r| r.touched)
            .map(|r| (r.id, r.pts.iter().map(|p| p.key.clone()).collect()))
            .collect();
        out.bytes = net.write(data);
    }
    if mode == Use::Race {
        // A race's file holds a part of the network: what is not in it is not missing.
        troubles.retain(|t| t.1 == Trouble::Full);
    }
    troubles.sort_by_key(|t| t.0);
    out.troubles = troubles;
    out
}

/// Cuts road `r` at its point `k`: the rest becomes the road `key`, driven straight on from the cut both ways.
fn split(net: &mut Net, r: usize, k: usize, key: RoadKey, id: u16) {
    let mut head = net.roads[r].head;
    p16(&mut head, 0x0A, id);
    let (c0, c1) = (gf(&head, 0x38), gf(&head, 0x3C));
    let mut rest: Vec<Pt> = net.roads[r].pts.split_off(k + 1);
    // The cut point ends the first part and, doubled, begins the second.
    let mut first = net.roads[r].pts[k].clone();
    net.next += 1;
    first.uid = net.next;
    first.moved = true;
    first.crossing = None;
    first.slots.clear();
    // What leaves the point the way the points run goes with the second part.
    let links = &mut net.links;
    let here = std::mem::take(&mut net.roads[r].pts[k].slots);
    for j in here {
        if g32(&links[j].raw, 0x0C) >> 18 & 1 == 0 {
            links[j].own = Some(first.uid);
            first.slots.push(j);
        } else {
            net.roads[r].pts[k].slots.push(j);
        }
    }
    net.roads[r].pts[k].moved = true;
    rest.insert(0, first);
    for p in &mut rest {
        let f = p.flags() & !0x7FF | u32::from(id);
        p32(&mut p.raw, 0x0C, f);
    }
    let coords = |pts: &[Pt]| (gf(&pts[0].raw, 8), gf(&pts[pts.len() - 1].raw, 8));
    if (c0, c1) != (0.0, 0.0) {
        let (mine, theirs) = (coords(&net.roads[r].pts), coords(&rest));
        for (h, (a, b)) in [(&mut net.roads[r].head, mine), (&mut head, theirs)] {
            let (a, b) = if c0 <= c1 { (a.min(b), a.max(b)) } else { (a.max(b), a.min(b)) };
            pf(h, 0x38, a);
            pf(h, 0x3C, b);
        }
    }
    let (a, b) = (net.roads[r].pts[k].uid, rest[0].uid);
    net.roads[r].touched = true;
    net.roads.push(Road { key, id, head, pts: rest, touched: true });
    for (own, target, backward) in [(a, b, false), (b, a, true)] {
        let mut raw = [0u8; JUNCTION];
        p32(&mut raw, 0x0C, 0x2222 | u32::from(backward) << 18);
        p32(&mut raw, 0x10, 0xFFFF_FFFF);
        raw[0x18..0x20].fill(0xFF);
        net.links.push(Link { raw, target: Some(target), own: Some(own), gone: false });
        let j = net.links.len() - 1;
        for road in &mut net.roads {
            if let Some(p) = road.pts.iter_mut().find(|p| p.uid == own)
                && p.slots.len() < 2
            {
                p.slots.push(j);
            }
        }
    }
}
