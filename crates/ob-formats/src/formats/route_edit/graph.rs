//! The race road graph (`Paths<track>.bin`, [`crate::formats::roads`]) with
//! a mod's road edits in it. The graph is a second, coarser network beside
//! the AI route files: its nodes run along the same streets, a few metres
//! off the AI roads' middle.
//!
//! Two parts, for two users. [`Moves::paths`] carries the nodes of a moved
//! street with it, for every race (the original's too). [`extend`] adds the
//! new roads to a parsed graph, cut into it where they join, and closes the
//! removed ones; only a race of a mod's own asks for that, so the original's
//! races keep the course they have.

use std::collections::HashMap;

use glam::Vec2;

use super::network::{Use, apply};
use super::{PointKey, RoadEdit, RoadKey, nearest, sample};
use crate::formats::ai_routes::RouteFile;
use crate::formats::roads::{RoadNet, Segment, TrackList};

/// A node of the graph belongs to the AI road this near it, metres (the
/// original's nodes lie 7 m off at the median, 22 m at most).
const NEAR: f32 = 25.0;
/// Where a new road meets a street of the graph this near its end, it
/// joins the street's end, metres.
const END: f32 = 12.0;
/// A new road is cut into a street of the graph this near, metres.
const REACH: f32 = 35.0;
/// Nodes this near a new road look for their place on the race road
/// afresh each time (their stored neighbours know nothing of it), metres.
const AFRESH: f32 = 130.0;

/// The middle lines of a region's AI roads (its `RoutesFreeRoam.bin`), by record id.
pub type Lines = HashMap<u16, Vec<Vec2>>;

pub fn lines(open_world: &[u8]) -> Lines {
    RouteFile::parse(open_world)
        .records
        .iter()
        .map(|r| (r.id, r.points.iter().map(|p| p.position.truncate()).collect()))
        .collect()
}

/// Where the original roads' points went.
#[derive(Clone, Debug, Default)]
pub struct Moves {
    old: Lines,
    /// The moved roads: each point of the new line with its place in the old one.
    new: HashMap<u16, Vec<(Option<u16>, Vec2)>>,
}

impl Moves {
    /// The moves `edits` make in a region's open-world route file.
    pub fn new(open_world: &[u8], edits: &[RoadEdit]) -> Moves {
        let points: Vec<RoadEdit> = edits
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    RoadEdit::Point { position: Some(_), .. }
                        | RoadEdit::Point { remove: true, .. }
                        | RoadEdit::Insert { .. }
                )
            })
            .cloned()
            .collect();
        if points.is_empty() {
            return Moves::default();
        }
        let done = apply(open_world, &points, Use::OpenWorld);
        let file = RouteFile::parse(&done.bytes);
        let new = done
            .points
            .iter()
            .filter_map(|(id, keys)| {
                let r = &file.records[*file.by_id.get(id)?];
                let at = |k: &Option<PointKey>| match k {
                    Some(PointKey::Index(i)) => Some(*i),
                    _ => None,
                };
                Some((*id, keys.iter().zip(&r.points).map(|(k, p)| (at(k), p.position.truncate())).collect()))
            })
            .collect();
        Moves { old: lines(open_world), new }
    }

    pub fn is_empty(&self) -> bool {
        self.new.is_empty()
    }

    /// Where a place beside a street goes: with the street when the street
    /// nearest it moved, else nowhere.
    pub fn carry(&self, p: Vec2) -> Vec2 {
        if self.is_empty() {
            return p;
        }
        let mut best: Option<(u16, usize, f32, f32)> = None;
        for (&id, line) in &self.old {
            if let Some((k, t, d)) = nearest(line, p)
                // Equal distances (a point two roads share): the lower id, whatever the map's order.
                && best.is_none_or(|b| d < b.3 || (d == b.3 && id < b.0))
            {
                best = Some((id, k, t, d));
            }
        }
        let Some((id, k, t, d)) = best else { return p };
        let Some(new) = self.new.get(&id).filter(|_| d <= NEAR) else { return p };
        let old = &self.old[&id];
        let from = new.iter().rposition(|n| n.0.is_some_and(|i| usize::from(i) <= k)).unwrap_or(0);
        let to = new.iter().position(|n| n.0.is_some_and(|i| usize::from(i) > k)).unwrap_or(new.len() - 1).max(from);
        let (i0, i1) = (new[from].0.map_or(0, usize::from), new[to].0.map_or(old.len() - 1, usize::from));
        let long = |l: &[Vec2]| l.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
        let at = old[k].lerp(old[k + 1], t);
        let gone = long(&old[i0.min(k)..=k]) + old[k].distance(at);
        let part = (gone / long(&old[i0.min(k)..=i1.max(k + 1)]).max(0.01)).clamp(0.0, 1.0);
        let line: Vec<Vec2> = new[from..=to].iter().map(|n| n.1).collect();
        let mut left = part * long(&line);
        let mut there = line[0];
        for w in line.windows(2) {
            let l = w[0].distance(w[1]);
            there = w[0].lerp(w[1], if l > 0.0 { (left / l).min(1.0) } else { 0.0 });
            if left <= l {
                break;
            }
            left -= l;
        }
        p + (there - at)
    }

    /// A `Paths<track>.bin` with the nodes beside the moved roads moved with
    /// them, and the lengths of their segments as they are now.
    pub fn paths(&self, data: &[u8]) -> Vec<u8> {
        let mut out = data.to_vec();
        if self.is_empty() {
            return out;
        }
        let net = RoadNet::parse(data);
        let moved: Vec<Vec2> = net.nodes.iter().map(|n| self.carry(n.0)).collect();
        if moved.iter().zip(&net.nodes).all(|(m, n)| *m == n.0) {
            return out;
        }
        let mut tables = [None; 2];
        crate::formats::bundle::walk(crate::formats::bundle::chunks(data, 0), &mut |c| match c.id {
            0x34148 => tables[0] = Some(c.offset),
            0x34149 => tables[1] = Some(c.offset),
            _ => {}
        });
        let [Some(nodes), Some(segments)] = tables else { return out };
        let mut put = |at: usize, v: f32| {
            if let Some(b) = out.get_mut(at..at + 4) {
                b.copy_from_slice(&v.to_le_bytes());
            }
        };
        for (k, m) in moved.iter().enumerate().filter(|(k, m)| **m != net.nodes[*k].0) {
            put(nodes + k * 0x18, m.x);
            put(nodes + k * 0x18 + 4, m.y);
        }
        for (k, s) in net.segments.iter().enumerate() {
            let range = s.first..s.end.min(moved.len());
            let was: f32 = range.clone().skip(1).map(|j| net.nodes[j - 1].0.distance(net.nodes[j].0)).sum();
            let now: f32 = range.skip(1).map(|j| moved[j - 1].distance(moved[j])).sum();
            if was > 0.0 && (now - was).abs() > 1e-3 {
                put(segments + k * 0xDC + 0x64, s.length * now / was);
                put(segments + k * 0xDC + 0x6C, s.spline_length * now / was);
            }
        }
        out
    }
}

/// One end of a segment: the segment, and whether it is its last node's.
type End = (usize, usize);

struct Work<'a> {
    net: &'a mut RoadNet,
    /// The mod's road a segment is a part of (none: the original's).
    of: Vec<Option<RoadKey>>,
}

impl Work<'_> {
    /// Cuts segment `s` at its node `n` (not an end): the node is doubled, the later part is a new segment.
    fn cut(&mut self, s: usize, n: usize) -> usize {
        let net = &mut *self.net;
        let at = n + 1;
        net.nodes.insert(at, net.nodes[n]);
        net.links.insert(at, net.links[n]);
        net.along.insert(at, net.along[n]);
        for l in &mut net.links {
            for k in l.2.iter_mut().filter(|k| **k >= at as i16) {
                *k += 1;
            }
        }
        for x in &mut net.segments {
            if x.first >= at {
                x.first += 1;
                x.end += 1;
            }
        }
        let new = net.segments.len();
        let (first, end) = (net.segments[s].first, net.segments[s].end + 1);
        let long = |net: &RoadNet, a: usize, b: usize| {
            (a + 1..b).map(|j| net.nodes[j - 1].0.distance(net.nodes[j].0)).sum::<f32>()
        };
        let (a, b) = (long(net, first, at), long(net, at, end));
        let part = a / (a + b).max(0.01);
        let mut rest = net.segments[s].clone();
        (rest.first, rest.end) = (at, end);
        (rest.length, rest.spline_length) = (rest.length * (1.0 - part), rest.spline_length * (1.0 - part));
        rest.exits[0] = vec![(s, 1)];
        // A barrier closes the part it stands on.
        let place = |net: &RoadNet, k: usize| net.barrier_ends.get(k).map(|e| (e[0] + e[1]) * 0.5);
        let d = |net: &RoadNet, p: Vec2, a: usize, b: usize| {
            (a..b).map(|j| net.nodes[j].0.distance(p)).fold(f32::MAX, f32::min)
        };
        let (mine, theirs): (Vec<usize>, Vec<usize>) = rest
            .barriers
            .iter()
            .partition(|&&k| place(net, k).is_none_or(|p| d(net, p, first, at) <= d(net, p, at, end)));
        rest.barriers = theirs;
        let seg = &mut net.segments[s];
        seg.barriers = mine;
        seg.end = at;
        (seg.length, seg.spline_length) = (seg.length * part, seg.spline_length * part);
        seg.exits[1] = vec![(new, 0)];
        net.segments.push(rest);
        for j in at..end {
            net.nodes[j].1 = new;
        }
        // Who entered the street at its far end enters the new part there.
        for (k, x) in net.segments.iter_mut().enumerate() {
            for (e, list) in x.exits.iter_mut().enumerate() {
                for t in list.iter_mut().filter(|t| **t == (s, 1)) {
                    if (k, e) != (new, 0) {
                        *t = (new, 1);
                    }
                }
            }
        }
        self.of.push(self.of[s].clone());
        new
    }

    /// The ends that meet at the place of the graph nearest `p`, the street
    /// cut there when the place is between its ends. Only streets of `of`.
    fn meet(&mut self, p: Vec2, of: Option<&RoadKey>) -> Vec<End> {
        let mut best: Option<(usize, usize, f32, f32)> = None;
        for (k, s) in self.net.segments.iter().enumerate() {
            if self.of[k].as_ref() != of || s.barriers.iter().any(|&b| self.net.closed.get(b).copied().unwrap_or(false))
            {
                continue;
            }
            let line: Vec<Vec2> = (s.first..s.end.min(self.net.nodes.len())).map(|j| self.net.nodes[j].0).collect();
            if let Some((i, t, d)) = nearest(&line, p)
                && best.is_none_or(|b| d < b.3)
            {
                best = Some((k, s.first + i, t, d));
            }
        }
        let Some((s, n, t, _)) = best.filter(|b| b.3 <= REACH) else { return Vec::new() };
        let seg = self.net.segments[s].clone();
        let at = self.net.nodes[n].0.lerp(self.net.nodes[n + 1].0, t);
        for (side, j) in [(0, seg.first), (1, seg.end - 1)] {
            if self.net.nodes[j].0.distance(at) < END {
                let mut out = vec![(s, side)];
                out.extend(seg.exits[side].iter().map(|&(x, dir)| (x, usize::from(dir))));
                return out;
            }
        }
        // The nearer node of the piece, away from the ends.
        let n = if t < 0.5 { n.max(seg.first + 1) } else { (n + 1).min(seg.end - 2) };
        if n <= seg.first || n + 1 >= seg.end {
            return vec![(s, usize::from(t >= 0.5))];
        }
        let new = self.cut(s, n);
        vec![(s, 1), (new, 0)]
    }

    fn connect(&mut self, a: &[End], b: &[End]) {
        for &(s, e) in a {
            for &(t, f) in b {
                if s == t {
                    continue;
                }
                for ((x, i), (y, j)) in [((s, e), (t, f)), ((t, f), (s, e))] {
                    let to = (y, j as u8);
                    let list = &mut self.net.segments[x].exits[i];
                    if !list.contains(&to) && list.len() < 8 {
                        list.push(to);
                    }
                }
            }
        }
    }
}

/// The graph `net` of a base track with the new roads of `edits` in it and
/// the removed ones closed; moved roads are already in it ([`Moves::paths`]).
/// `lines`: the region's AI roads as the original has them.
pub fn extend(net: &mut RoadNet, edits: &[RoadEdit], lines: &Lines) {
    let changes =
        edits.iter().any(|e| matches!(e, RoadEdit::Road { .. } | RoadEdit::Remove { .. } | RoadEdit::Join { .. }));
    if !changes || net.segments.is_empty() {
        return;
    }
    let count = net.segments.len();
    let mut w = Work { of: vec![None; count], net };
    // Removed streets: a segment whose nodes mostly lie on them is shut.
    let removed: Vec<u16> = edits
        .iter()
        .filter_map(|e| match e {
            RoadEdit::Remove { road: RoadKey::Original(id), .. } => Some(*id),
            _ => None,
        })
        .collect();
    if !removed.is_empty() {
        for s in 0..count {
            let range = w.net.segments[s].first..w.net.segments[s].end.min(w.net.nodes.len());
            let total = range.len();
            let on = range
                .filter(|&j| {
                    let p = w.net.nodes[j].0;
                    let d = |want: bool| {
                        lines
                            .iter()
                            .filter(|(id, _)| removed.contains(id) == want)
                            .filter_map(|(_, l)| nearest(l, p))
                            .map(|n| n.2)
                            .fold(f32::MAX, f32::min)
                    };
                    let gone = d(true);
                    gone <= NEAR && gone < d(false)
                })
                .count();
            if total > 0 && on * 2 >= total {
                let k = w.net.closed.len();
                w.net.closed.push(true);
                w.net.barrier_ends.push([Vec2::ZERO; 2]);
                w.net.barrier_held.push(false);
                w.net.barrier_names.push(Vec::new());
                w.net.segments[s].barriers.push(k);
            }
        }
    }
    // The new roads' own segments, not joined yet.
    let gone =
        |id: &str| edits.iter().any(|e| matches!(e, RoadEdit::Remove { road: RoadKey::Added(i), .. } if i == id));
    let mut places: Vec<Vec2> = Vec::new();
    for e in edits {
        let RoadEdit::Road { id, points, .. } = e else { continue };
        if points.len() < 2 || gone(id) {
            continue;
        }
        let line: Vec<Vec2> = sample(points).iter().map(|p| Vec2::new(p.position[0], p.position[1])).collect();
        let first = w.net.nodes.len();
        let seg = w.net.segments.len();
        for &p in &line {
            w.net.nodes.push((p, seg));
            w.net.links.push((0, 0, [-1; 3]));
            w.net.along.push(0.0);
        }
        let length = line.windows(2).map(|p| p[0].distance(p[1])).sum();
        w.net.segments.push(Segment {
            first,
            end: first + line.len(),
            length,
            spline_length: length,
            exits: [Vec::new(), Vec::new()],
            barriers: Vec::new(),
            tracks: TrackList::default(),
        });
        w.of.push(Some(RoadKey::Added(id.clone())));
        places.extend(line);
    }
    if !places.is_empty() {
        for (n, l) in w.net.nodes.iter().zip(w.net.links.iter_mut()) {
            if l.0 != 0xFF && places.iter().any(|p| p.distance(n.0) < AFRESH) {
                (l.0, l.1) = (0, 0);
            }
        }
    }
    let on_road = |k: &RoadKey| -> Option<RoadKey> {
        match k {
            // A split-off part is a part of an original street.
            RoadKey::Added(id) if edits.iter().any(|e| matches!(e, RoadEdit::Road { id: i, .. } if i == id)) => {
                Some(k.clone())
            }
            _ => None,
        }
    };
    for e in edits {
        match e {
            RoadEdit::Road { id, points, start, end, .. } if points.len() >= 2 && !gone(id) => {
                let key = RoadKey::Added(id.clone());
                for (last, to) in [(false, start), (true, end)] {
                    let Some(to) = to else { continue };
                    let p = points[if last { points.len() - 1 } else { 0 }].position;
                    let p = Vec2::new(p[0], p[1]);
                    let there = w.meet(p, on_road(to).as_ref());
                    let here: Vec<End> = w.meet(p, Some(&key)).into_iter().take(1).collect();
                    w.connect(&here, &there);
                }
            }
            RoadEdit::Join { a, b, at, .. } => {
                let p = Vec2::from_array(*at);
                let (ka, kb) = (on_road(a), on_road(b));
                if ka == kb {
                    // Two streets of the original's: the graph has its own crossing of them, or neither.
                    continue;
                }
                let ea = w.meet(p, ka.as_ref());
                let eb = w.meet(p, kb.as_ref());
                w.connect(&ea, &eb);
            }
            _ => {}
        }
    }
}
