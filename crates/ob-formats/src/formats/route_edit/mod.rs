//! Edits to a region's road network, layered over the original's
//! (docs/modding/asset-format/roads-ai.md §3.8, docs/modding/map-editor.md
//! "Roads and lanes"): what a map mod says about the roads ([`RoadEdit`])
//! and the two networks the game reads made from it, the AI route files
//! ([`network`]) and the race road graph ([`graph`]).
//!
//! An edit names an original road by its record id and a point of it by
//! its index, with the place the original has it at (`at`), so a mod holds
//! only what it changes and an edit made for other data does nothing
//! instead of moving the wrong road.

pub mod graph;
pub mod network;

use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// A road: an original one by its record id (written as the number), or
/// one the mod made by its id (an added road, or the later part of a
/// split one).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum RoadKey {
    Original(u16),
    Added(String),
}

/// A point of a road: by its place in the road as the original or the mod
/// has it, or an inserted one by its id.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum PointKey {
    Index(u16),
    Added(String),
}

/// A road's or point's id: `a-z`, `0-9`, `-`, `_`, 1 to 40 long and not
/// only digits (a number names an original road or a place in a road).
pub fn valid_id(s: &str) -> bool {
    (1..=40).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        && !s.bytes().all(|b| b.is_ascii_digit())
}

macro_rules! key_text {
    ($t:ident, $number:ident, $what:literal) => {
        impl std::fmt::Display for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                match self {
                    $t::$number(n) => write!(f, "{n}"),
                    $t::Added(id) => f.write_str(id),
                }
            }
        }
        impl From<$t> for String {
            fn from(k: $t) -> String {
                k.to_string()
            }
        }
        impl TryFrom<String> for $t {
            type Error = String;
            fn try_from(s: String) -> Result<$t, String> {
                s.parse()
            }
        }
        impl std::str::FromStr for $t {
            type Err = String;
            fn from_str(s: &str) -> Result<$t, String> {
                if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
                    return s.parse().map($t::$number).map_err(|_| format!(concat!("`{}` is not ", $what), s));
                }
                if valid_id(s) { Ok($t::Added(s.to_string())) } else { Err(format!(concat!("`{}` is not ", $what), s)) }
            }
        }
    };
}
key_text!(RoadKey, Original, "a road (its number, or the id of an added one)");
key_text!(PointKey, Index, "a road point (its number, or the id of an added one)");

/// A point of an added road: the middle of the road and its half widths
/// to the left and right, metres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoadPoint {
    pub position: [f32; 3],
    pub width: [f32; 2],
}

/// The traffic lanes of a road: for each lane its middle, metres from the
/// road's middle to the right of the way the road's points run (negative:
/// to the left), in both lists.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lanes {
    /// Lanes driven the way the points run, at most 4.
    pub forward: Vec<f32>,
    /// Lanes driven against it, at most 4.
    pub backward: Vec<f32>,
    /// The traffic's speed, m/s; none: what the road has ([`LANE_SPEED`] on an added one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
    /// Whether opponents that choose their own way (a street race in the
    /// open world, the police-free chases) may turn into the road; none:
    /// as the road has it (yes on an added one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub racers: Option<bool>,
}

/// One edit of a region's road network.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "edit", rename_all = "snake_case", deny_unknown_fields)]
pub enum RoadEdit {
    /// A new road through `points`, joined at its ends to the roads named.
    Road {
        id: String,
        points: Vec<RoadPoint>,
        lanes: Lanes,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start: Option<RoadKey>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end: Option<RoadKey>,
    },
    /// An original road's point moved, made wider or narrower, or taken out.
    Point {
        road: u16,
        point: u16,
        at: [f32; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<[f32; 2]>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        remove: bool,
    },
    /// A point put into an original road after its point `after`.
    Insert { id: String, road: u16, after: u16, at: [f32; 2], position: [f32; 3], width: [f32; 2] },
    /// An original road cut in two at `point`: the later part is the road `id`.
    Split { id: String, road: u16, point: u16, at: [f32; 2] },
    /// The lanes of an original road or of a split-off part.
    Lanes { road: RoadKey, at: [f32; 2], lanes: Lanes },
    /// An original road, or a split-off part, taken out.
    Remove { road: RoadKey, at: [f32; 2] },
    /// Two roads joined where they meet or cross, near `at`.
    Join { id: String, a: RoadKey, b: RoadKey, at: [f32; 2] },
}

/// At most this many road edits in one mod.
pub const MAX_EDITS: usize = 10_000;
/// An added road's points: 2 to this many.
pub const MAX_POINTS: usize = 1_000;
/// Two neighbouring points of an added road lie this far apart, metres.
pub const MIN_STEP: f32 = 1.0;
pub const MAX_STEP: f32 = 1_000.0;
/// A road's half width on one side, metres.
pub const MIN_WIDTH: f32 = 1.0;
pub const MAX_WIDTH: f32 = 60.0;
/// The traffic's speed on a road, m/s.
pub const MIN_SPEED: f32 = 2.0;
pub const MAX_SPEED: f32 = 60.0;
/// The speed of an added road's lanes when none is given, m/s (the
/// original's city streets have 15 to 20).
pub const LANE_SPEED: f32 = 18.0;
/// The half widths a new road's points get in the editor, metres.
pub const NEW_WIDTH: f32 = 7.0;
/// The most roads a region can hold (the route manager's slots, 0x5DC).
pub const MAX_ROADS: u16 = 0x5DC;
/// An added road's end, or a join, meets the other road within this
/// distance of it, metres.
pub const JOIN_REACH: f32 = 25.0;

impl Lanes {
    /// The lanes a new road gets: one each way, a quarter of the road in.
    pub fn two_way() -> Lanes {
        Lanes { forward: vec![3.5], backward: vec![-3.5], speed: Some(LANE_SPEED), racers: None }
    }

    /// `forward` and `backward` lanes side by side over a road `half` wide
    /// on each side, the driving side right.
    pub fn even(forward: usize, backward: usize, half: f32) -> Lanes {
        let n = (forward + backward).max(1) as f32;
        let wide = (2.0 * half / n).min(4.0);
        let round = |v: f32| (v * 100.0).round() / 100.0;
        let both = forward > 0 && backward > 0;
        // Both ways: each side out from the middle; one way: over the whole road.
        let side = |count: usize, sign: f32| -> Vec<f32> {
            (0..count)
                .map(|k| {
                    if both {
                        round(sign * wide * (k as f32 + 0.5))
                    } else {
                        round(wide * (k as f32 + 0.5) - wide * count as f32 / 2.0)
                    }
                })
                .collect()
        };
        Lanes { forward: side(forward, 1.0), backward: side(backward, -1.0), speed: None, racers: None }
    }

    fn check(&self) -> Result<(), String> {
        for (n, l) in [("forward", &self.forward), ("backward", &self.backward)] {
            if l.len() > 4 {
                return Err(format!("a road has at most 4 {n} lanes"));
            }
            if l.iter().any(|o| !o.is_finite() || o.abs() > MAX_WIDTH) {
                return Err(format!("a lane lies within {MAX_WIDTH} m of the road's middle"));
            }
        }
        if let Some(v) = self.speed
            && !(MIN_SPEED..=MAX_SPEED).contains(&v)
        {
            return Err(format!("a lane's speed is {MIN_SPEED} to {MAX_SPEED} m/s"));
        }
        Ok(())
    }
}

fn check_place(p: &[f32], what: &str) -> Result<(), String> {
    if p.iter().all(|v| v.is_finite() && v.abs() <= 100_000.0) {
        Ok(())
    } else {
        Err(format!("{what} must be on the map"))
    }
}

fn check_width(w: [f32; 2]) -> Result<(), String> {
    if w.iter().all(|v| v.is_finite() && (MIN_WIDTH..=MAX_WIDTH).contains(v)) {
        Ok(())
    } else {
        Err(format!("a road is {MIN_WIDTH} to {MAX_WIDTH} m wide on each side of its middle"))
    }
}

fn check_id(id: &str) -> Result<(), String> {
    if valid_id(id) {
        Ok(())
    } else {
        Err(format!("`{id}` is not an id (a-z, 0-9, - and _, at most 40, not only digits)"))
    }
}

impl RoadEdit {
    /// The id of what the edit makes (a road, a point, a join).
    pub fn id(&self) -> Option<&str> {
        match self {
            RoadEdit::Road { id, .. }
            | RoadEdit::Insert { id, .. }
            | RoadEdit::Split { id, .. }
            | RoadEdit::Join { id, .. } => Some(id),
            _ => None,
        }
    }

    /// The road the edit changes or makes (a join: its first).
    pub fn road(&self) -> RoadKey {
        match self {
            RoadEdit::Road { id, .. } => RoadKey::Added(id.clone()),
            RoadEdit::Point { road, .. } | RoadEdit::Insert { road, .. } | RoadEdit::Split { road, .. } => {
                RoadKey::Original(*road)
            }
            RoadEdit::Lanes { road, .. } | RoadEdit::Remove { road, .. } => road.clone(),
            RoadEdit::Join { a, .. } => a.clone(),
        }
    }

    /// What the edit is an edit of: two edits of a mod with one key are one
    /// too many, and of two packs the stronger one's is taken.
    pub fn key(&self) -> String {
        match self {
            RoadEdit::Road { id, .. } => format!("road {id}"),
            RoadEdit::Point { road, point, .. } => format!("road {road} point {point}"),
            RoadEdit::Insert { id, .. } => format!("point {id}"),
            RoadEdit::Split { road, point, .. } => format!("road {road} split {point}"),
            RoadEdit::Lanes { road, .. } => format!("road {road} lanes"),
            RoadEdit::Remove { road, .. } => format!("road {road} removed"),
            RoadEdit::Join { id, .. } => format!("join {id}"),
        }
    }

    /// Whether the edit holds values the file can hold and the game can
    /// build (the reader and every operation check this one rule).
    pub fn check(&self) -> Result<(), String> {
        if let Some(id) = self.id() {
            check_id(id)?;
        }
        let key = |k: &RoadKey| match k {
            RoadKey::Original(n) if *n == 0 || *n >= MAX_ROADS => {
                Err(format!("`{n}` is not a road's number (1 to {})", MAX_ROADS - 1))
            }
            RoadKey::Added(id) => check_id(id),
            _ => Ok(()),
        };
        key(&self.road())?;
        match self {
            RoadEdit::Road { id, points, lanes, start, end } => {
                if !(2..=MAX_POINTS).contains(&points.len()) {
                    return Err(format!("a road has 2 to {MAX_POINTS} points"));
                }
                for p in points {
                    check_place(&p.position, "a road's point")?;
                    check_width(p.width)?;
                }
                for w in points.windows(2) {
                    let d =
                        Vec3::from_array(w[0].position).truncate().distance(Vec3::from_array(w[1].position).truncate());
                    if !(MIN_STEP..=MAX_STEP).contains(&d) {
                        return Err(format!("a road's points lie {MIN_STEP} to {MAX_STEP} m apart"));
                    }
                }
                for k in [start, end].into_iter().flatten() {
                    key(k)?;
                    if *k == RoadKey::Added(id.clone()) {
                        return Err("a road cannot be joined to itself".into());
                    }
                }
                lanes.check()
            }
            RoadEdit::Point { at, position, width, remove, .. } => {
                check_place(at, "a road's point")?;
                if *remove == (position.is_some() || width.is_some()) {
                    return Err("a point is moved, given a width, or taken out".into());
                }
                if let Some(p) = position {
                    check_place(p, "a road's point")?;
                }
                width.map_or(Ok(()), check_width)
            }
            RoadEdit::Insert { at, position, width, .. } => {
                check_place(at, "a road's point")?;
                check_place(position, "a road's point")?;
                check_width(*width)
            }
            RoadEdit::Split { at, point, .. } => {
                if *point == 0 {
                    return Err("a road is split at a point between its ends".into());
                }
                check_place(at, "a road's point")
            }
            RoadEdit::Lanes { at, lanes, .. } => {
                check_place(at, "a road's point")?;
                lanes.check()
            }
            RoadEdit::Remove { at, .. } => check_place(at, "a road's point"),
            RoadEdit::Join { a, b, at, .. } => {
                key(a)?;
                key(b)?;
                if a == b {
                    return Err("a road cannot be joined to itself".into());
                }
                check_place(at, "a join")
            }
        }
    }
}

/// What is wrong inside one list of edits (one mod's): the first edit that
/// repeats another's key or id, or names a road the list does not make,
/// with why. `known`: whether an original road exists, when the network is
/// at hand.
pub fn check_list(edits: &[RoadEdit]) -> Result<(), (usize, String)> {
    if edits.len() > MAX_EDITS {
        return Err((MAX_EDITS, format!("more than {MAX_EDITS} road edits")));
    }
    let mut keys = std::collections::HashSet::new();
    let mut ids = std::collections::HashSet::new();
    let mut removed = std::collections::HashSet::new();
    for (k, e) in edits.iter().enumerate() {
        e.check().map_err(|m| (k, m))?;
        if !keys.insert(e.key()) {
            return Err((k, format!("`{}` is edited twice", e.key())));
        }
        if let Some(id) = e.id()
            && !ids.insert(id.to_string())
        {
            return Err((k, format!("the id `{id}` is used twice")));
        }
        if let RoadEdit::Remove { road, .. } = e {
            removed.insert(road.clone());
        }
    }
    let makes = |id: &str, split_only: bool| {
        edits.iter().any(|e| match e {
            RoadEdit::Split { id: i, .. } => i == id,
            RoadEdit::Road { id: i, .. } => !split_only && i == id,
            _ => false,
        })
    };
    for (k, e) in edits.iter().enumerate() {
        let (named, split_only): (Vec<&RoadKey>, bool) = match e {
            RoadEdit::Road { start, end, .. } => ([start, end].into_iter().flatten().collect(), false),
            RoadEdit::Join { a, b, .. } => (vec![a, b], false),
            RoadEdit::Lanes { road, .. } | RoadEdit::Remove { road, .. } => (vec![road], true),
            _ => (Vec::new(), false),
        };
        for r in named {
            if let RoadKey::Added(id) = r
                && !makes(id, split_only)
            {
                return Err((k, format!("there is no road `{id}`")));
            }
        }
    }
    Ok(())
}

/// The smooth middle line through an added road's points, sampled about
/// every [`SAMPLE`] metres (a Catmull-Rom curve through every point, as a
/// drawn AI line), with the widths between the points' own.
pub fn sample(points: &[RoadPoint]) -> Vec<RoadPoint> {
    let n = points.len();
    if n < 2 {
        return points.to_vec();
    }
    let at = |i: isize| -> Vec3 {
        if i < 0 {
            Vec3::from_array(points[0].position) * 2.0 - Vec3::from_array(points[1].position)
        } else if i as usize >= n {
            Vec3::from_array(points[n - 1].position) * 2.0 - Vec3::from_array(points[n - 2].position)
        } else {
            Vec3::from_array(points[i as usize].position)
        }
    };
    let mut out = Vec::new();
    for s in 0..n - 1 {
        let i = s as isize;
        let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let pieces = ((p1.truncate().distance(p2.truncate()) / SAMPLE).ceil() as usize).max(1);
        for k in 0..pieces {
            let t = k as f32 / pieces as f32;
            let (t2, t3) = (t * t, t * t * t);
            let mut p = 0.5
                * (2.0 * p1
                    + (p2 - p0) * t
                    + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                    + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3);
            // Heights run straight between the points: no hump over a flat street.
            p.z = p1.z + (p2.z - p1.z) * t;
            let w = |side: usize| points[s].width[side] + (points[s + 1].width[side] - points[s].width[side]) * t;
            out.push(RoadPoint { position: p.to_array(), width: [w(0), w(1)] });
        }
    }
    out.push(points[n - 1]);
    out
}

/// The distance between an added road's sampled points, metres (the
/// original's control points are about this far apart).
pub const SAMPLE: f32 = 15.0;

/// The place on a polyline nearest `p`: the piece's first point, how far
/// along the piece (0..1), and the distance.
pub fn nearest(line: &[Vec2], p: Vec2) -> Option<(usize, f32, f32)> {
    let mut best: Option<(usize, f32, f32)> = None;
    for (k, w) in line.windows(2).enumerate() {
        let ab = w[1] - w[0];
        let l = ab.length_squared();
        let t = if l > 1e-9 { ((p - w[0]).dot(ab) / l).clamp(0.0, 1.0) } else { 0.0 };
        let d = (w[0] + ab * t).distance(p);
        if best.is_none_or(|b| d < b.2) {
            best = Some((k, t, d));
        }
    }
    best
}

#[cfg(test)]
mod tests;
