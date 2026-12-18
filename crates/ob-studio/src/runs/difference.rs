//! The difference report (docs/modding/studio.md, "Runs"): the first tick where two runs part ways and what differs
//! there, and, for two world state files, every field that differs. No window: the Runs workspace's Difference tab
//! and the command line's `runs diff` read these functions.
//!
//! Two runs are compared record by record (the player's inputs, every car's pose, speed, lap, checkpoint, place,
//! wheels and drive channels, the events and what the AI cars did), by tick and exact bits, never by how the file
//! was written; the first tick where any record differs is the answer, with every value that differs at it. The
//! state hash (the run file's `H` lines) is compared as well: it covers the whole world, so it parts where nothing
//! the file records does when the difference is in a part of the world the run file does not hold. A run file holds
//! no more than the root hash of that part, so it can say *that* and *when*, not which field; two state files
//! ([`states`]) name the field.

use std::collections::BTreeMap;
use std::path::Path;

use super::format::{AiSample, CarSample, Event, Frame, Input, StateHash};
use super::record::Recording;

/// The most differing values one report lists.
pub const MAX_LISTED: usize = 40;

/// One value that differs.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// The part of the world or the run: `Your input`, `Car 0 (Your slot (AI))`, `Events`, `State hash` …
    pub part: String,
    /// The field in it, in words: `position x`, `speed`, `gear`.
    pub field: String,
    /// The value in the first run and in the second.
    pub a: String,
    pub b: String,
}

/// Two runs compared.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunDifference {
    /// The last tick each run holds (none for a run with no ticks).
    pub last: (Option<u64>, Option<u64>),
    /// The first tick where a record differs.
    pub tick: Option<u64>,
    /// The race clock of that tick (s), when a run has a frame of it.
    pub time: Option<f32>,
    /// What differs at [`RunDifference::tick`], at most [`MAX_LISTED`].
    pub changes: Vec<Change>,
    /// How many more differ there.
    pub more: usize,
    /// The first tick whose state hash differs (the hash covers every tick up to it).
    pub hash_tick: Option<u64>,
    /// How often the two runs carry the hash, in ticks (the larger of the two).
    pub hash_every: u64,
    /// The hashes compared are the root over every part of the world (not the older cars-only hash).
    pub whole_world: bool,
    /// How many state hashes the two have at the same tick.
    pub hashes_compared: usize,
    /// Both runs carry a root hash, but of two definitions (a 0.11 `ob.run/1.4` run and a newer one): the roots are
    /// not compared, the cars-only hash is.
    pub roots_unlike: Option<(super::format::RootKind, super::format::RootKind)>,
}

impl RunDifference {
    /// Nothing differs: not a record, not a state hash they share.
    pub fn same(&self) -> bool {
        self.tick.is_none() && self.hash_tick.is_none()
    }

    /// The tick the runs are known to have parted by or at: the first record that differs, or the first hash.
    pub fn parts_at(&self) -> Option<u64> {
        match (self.tick, self.hash_tick) {
            (Some(t), Some(h)) => Some(t.min(h)),
            (t, h) => t.or(h),
        }
    }

    /// Only the state hash differs: the difference is in a part of the world the run file does not record.
    pub fn hidden(&self) -> bool {
        self.tick.is_none() && self.hash_tick.is_some()
    }
}

fn f(x: f32) -> String {
    x.to_string()
}

struct Out<'a> {
    part: &'a str,
    list: Vec<Change>,
}

impl Out<'_> {
    fn put(&mut self, field: impl Into<String>, a: String, b: String) {
        self.list.push(Change { part: self.part.into(), field: field.into(), a, b });
    }

    fn float(&mut self, field: &str, a: f32, b: f32) {
        if a.to_bits() != b.to_bits() {
            self.put(field, f(a), f(b));
        }
    }

    fn floats(&mut self, field: &str, names: &[&str], a: &[f32], b: &[f32]) {
        for (i, (x, y)) in a.iter().zip(b).enumerate() {
            let n = names.get(i).map_or_else(|| (i + 1).to_string(), |n| n.to_string());
            self.float(&format!("{field} {n}"), *x, *y);
        }
    }

    fn word<T: PartialEq + ToString>(&mut self, field: &str, a: T, b: T) {
        if a != b {
            self.put(field, a.to_string(), b.to_string());
        }
    }
}

const XYZ: [&str; 3] = ["x", "y", "z"];
const WHEELS: [&str; 4] = ["front left", "front right", "rear left", "rear right"];

fn car_changes(label: &str, a: &CarSample, b: &CarSample, list: &mut Vec<Change>) {
    let mut o = Out { part: label, list: Vec::new() };
    o.floats("position", &XYZ, &a.position.to_array(), &b.position.to_array());
    o.floats("rotation", &["x", "y", "z", "w"], &a.rotation.to_array(), &b.rotation.to_array());
    o.float("speed", a.speed, b.speed);
    o.word("lap", a.lap, b.lap);
    o.word("checkpoint", a.checkpoint, b.checkpoint);
    o.word("place", a.place, b.place);
    match (&a.wheels, &b.wheels) {
        (Some(x), Some(y)) => {
            o.floats("front steer", &["left", "right"], &x.steer, &y.steer);
            o.floats("wheel roll", &WHEELS, &x.roll, &y.roll);
            o.floats("wheel lift", &WHEELS, &x.lift, &y.lift);
            o.word("lights", x.lights, y.lights);
        }
        (None, None) => {}
        (x, y) => o.put("wheels", has(x.is_some()), has(y.is_some())),
    }
    match (&a.drive, &b.drive) {
        (Some(x), Some(y)) => {
            o.word("gear", x.gear, y.gear);
            o.float("engine rpm", x.rpm, y.rpm);
            o.float("throttle", x.throttle, y.throttle);
            o.float("brake", x.brake, y.brake);
            o.float("handbrake", x.handbrake, y.handbrake);
            o.float("steering input", x.steer, y.steer);
            o.word("nitrous key", x.nitrous, y.nitrous);
        }
        (None, None) => {}
        (x, y) => o.put("drive channels", has(x.is_some()), has(y.is_some())),
    }
    list.extend(o.list);
}

fn has(b: bool) -> String {
    if b { "recorded" } else { "not recorded" }.into()
}

fn frame_changes(rec: &Recording, a: &Frame, b: &Frame, list: &mut Vec<Change>) {
    let ids: std::collections::BTreeSet<u32> = a.cars.iter().chain(&b.cars).map(|c| c.id).collect();
    for id in ids {
        let label = format!("Car {id} ({})", rec.name(id));
        match (a.cars.iter().find(|c| c.id == id), b.cars.iter().find(|c| c.id == id)) {
            (Some(x), Some(y)) => car_changes(&label, x, y, list),
            (x, y) => {
                list.push(Change { part: label, field: "in the run".into(), a: yes(x.is_some()), b: yes(y.is_some()) })
            }
        }
    }
}

fn yes(b: bool) -> String {
    if b { "there" } else { "not there" }.into()
}

fn input_changes(a: &Input, b: &Input, list: &mut Vec<Change>) {
    let mut o = Out { part: "Your input", list: Vec::new() };
    o.float("throttle", a.throttle, b.throttle);
    o.float("brake", a.brake, b.brake);
    o.float("handbrake", a.handbrake, b.handbrake);
    o.float("steering", a.steer, b.steer);
    match (a.wheel, b.wheel) {
        (Some(x), Some(y)) => o.float("wheel", x, y),
        (None, None) => {}
        (x, y) => o.put("wheel", x.map_or("keys or pad".into(), f), y.map_or("keys or pad".into(), f)),
    }
    o.word("nitrous key", a.nitrous, b.nitrous);
    o.word("actions held", a.held, b.held);
    o.word("presses", a.acts, b.acts);
    o.float("tick length", a.dt, b.dt);
    list.extend(o.list);
}

fn event_words(e: &Event) -> String {
    format!("{:?} (car {}, checkpoint {}, {})", e.kind, e.car, e.checkpoint, e.value)
}

fn ai_words(a: &AiSample) -> String {
    let aim = a.aim.map_or("no aim".to_string(), |p| format!("aim {}, {}, {}", p.x, p.y, p.z));
    format!("{} / {}, speed {}, {aim}", a.action, a.goal, a.target_speed)
}

/// The records of one kind by tick.
fn by_tick<'a, T>(items: &'a [T], tick: impl Fn(&T) -> u64) -> BTreeMap<u64, Vec<&'a T>> {
    let mut m: BTreeMap<u64, Vec<&T>> = BTreeMap::new();
    for i in items {
        m.entry(tick(i)).or_default().push(i);
    }
    m
}

/// The first tick where the records `a` and `b` of one kind differ, and what differs there.
fn first<T>(
    a: &[T],
    b: &[T],
    tick: impl Fn(&T) -> u64 + Copy,
    mut same: impl FnMut(&T, &T, &mut Vec<Change>),
    mut lone: impl FnMut(&T, bool, &mut Vec<Change>),
) -> Option<(u64, Vec<Change>)> {
    let (ma, mb) = (by_tick(a, tick), by_tick(b, tick));
    let mut ticks: Vec<u64> = ma.keys().chain(mb.keys().filter(|t| !ma.contains_key(t))).copied().collect();
    ticks.sort_unstable();
    for t in ticks {
        let (x, y) = (ma.get(&t).map_or(&[][..], |v| v), mb.get(&t).map_or(&[][..], |v| v));
        let mut list = Vec::new();
        for i in 0..x.len().max(y.len()) {
            match (x.get(i), y.get(i)) {
                (Some(p), Some(q)) => same(p, q, &mut list),
                (Some(p), None) => lone(p, true, &mut list),
                (None, Some(q)) => lone(q, false, &mut list),
                (None, None) => {}
            }
        }
        if !list.is_empty() {
            return Some((t, list));
        }
    }
    None
}

/// What the AI cars did, by tick and car.
fn ai_list(r: &Recording) -> Vec<AiSample> {
    let mut v: Vec<AiSample> = r.ai.values().flatten().map(|(_, s)| s.clone()).collect();
    v.sort_by_key(|s| (s.tick, s.car));
    v
}

/// The first tick where the state hashes of the two runs differ, the number of ticks where both have one, and
/// whether the root hash over the whole world was the one compared.
fn hashes(a: &Recording, b: &Recording) -> (Option<u64>, usize, bool) {
    // Roots of two definitions never match: only the cars-only hash compares then.
    let alike = a.root_kind() == b.root_kind();
    let map = |r: &Recording| -> BTreeMap<u64, (u64, Option<u64>)> {
        let roots: BTreeMap<u64, u64> = if alike { r.roots.iter().copied().collect() } else { BTreeMap::new() };
        r.hashes.iter().map(|&(t, h)| (t, (h, roots.get(&t).copied()))).collect()
    };
    let (ma, mb) = (map(a), map(b));
    let (mut found, mut n, mut whole) = (None, 0, false);
    for (t, (ha, ra)) in &ma {
        let Some((hb, rb)) = mb.get(t) else { continue };
        n += 1;
        let (differs, root) = match (ra, rb) {
            (Some(x), Some(y)) => (x != y, true),
            _ => (ha != hb, false),
        };
        whole |= root;
        if differs && found.is_none() {
            found = Some(*t);
        }
    }
    (found, n, whole)
}

/// The report on runs `a` and `b`.
pub fn runs(a: &Recording, b: &Recording) -> RunDifference {
    let tick_of_frame = |f: &Frame| f.tick;
    let mut found: Vec<(u64, u8, Vec<Change>)> = Vec::new();
    let end = |part: &str, what: &str, has_a: bool| Change {
        part: part.into(),
        field: what.into(),
        a: if has_a { "goes on" } else { "ends before" }.into(),
        b: if has_a { "ends before" } else { "goes on" }.into(),
    };
    if let Some((t, c)) = first(
        &a.inputs,
        &b.inputs,
        |i| i.tick,
        |x, y, l| input_changes(x, y, l),
        |_, in_a, l| l.push(end("Your input", "the run's inputs", in_a)),
    ) {
        found.push((t, 0, c));
    }
    if let Some((t, c)) = first(
        &a.frames,
        &b.frames,
        tick_of_frame,
        |x, y, l| frame_changes(a, x, y, l),
        |_, in_a, l| l.push(end("Cars", "the run's ticks", in_a)),
    ) {
        found.push((t, 1, c));
    }
    if let Some((t, c)) = first(
        &a.events,
        &b.events,
        |e| e.tick,
        |x, y, l| {
            if (x.kind, x.car, x.checkpoint, x.value.to_bits(), x.time.to_bits())
                != (y.kind, y.car, y.checkpoint, y.value.to_bits(), y.time.to_bits())
            {
                l.push(Change {
                    part: "Events".into(),
                    field: format!("{:?}", x.kind),
                    a: event_words(x),
                    b: event_words(y),
                });
            }
        },
        |e, in_a, l| {
            let (x, y) = if in_a {
                (event_words(e), "not happening".to_string())
            } else {
                ("not happening".to_string(), event_words(e))
            };
            l.push(Change { part: "Events".into(), field: format!("{:?}", e.kind), a: x, b: y });
        },
    ) {
        found.push((t, 2, c));
    }
    if let Some((t, c)) = first(
        &ai_list(a),
        &ai_list(b),
        |s| s.tick,
        |x, y, l| {
            if x.car != y.car || ai_words(x) != ai_words(y) {
                l.push(Change {
                    part: format!("AI of car {}", x.car),
                    field: "what it does".into(),
                    a: ai_words(x),
                    b: ai_words(y),
                });
            }
        },
        |s, in_a, l| {
            let (x, y) =
                if in_a { (ai_words(s), "no record".to_string()) } else { ("no record".to_string(), ai_words(s)) };
            l.push(Change { part: format!("AI of car {}", s.car), field: "what it does".into(), a: x, b: y });
        },
    ) {
        found.push((t, 3, c));
    }
    found.sort_by_key(|f| (f.0, f.1));
    let tick = found.first().map(|f| f.0);
    let mut changes: Vec<Change> = found.into_iter().filter(|f| Some(f.0) == tick).flat_map(|f| f.2).collect();
    let more = changes.len().saturating_sub(MAX_LISTED);
    changes.truncate(MAX_LISTED);
    let (hash_tick, hashes_compared, whole_world) = hashes(a, b);
    let roots_unlike = (!a.roots.is_empty() && !b.roots.is_empty() && a.root_kind() != b.root_kind())
        .then(|| (a.root_kind(), b.root_kind()));
    let every = |r: &Recording| r.header.as_ref().map_or(StateHash::EVERY, |h| h.hash_interval());
    let time = tick.or(hash_tick).and_then(|t| {
        let at = |r: &Recording| r.frames.iter().find(|f| f.tick >= t).map(|f| f.time);
        at(a).or_else(|| at(b))
    });
    RunDifference {
        last: (a.frames.last().map(|f| f.tick), b.frames.last().map(|f| f.tick)),
        tick,
        time,
        changes,
        more,
        hash_tick,
        hash_every: every(a).max(every(b)),
        whole_world,
        hashes_compared,
        roots_unlike,
    }
}

/// The report in plain lines, as the command line prints it.
pub fn lines(a: &str, b: &str, d: &RunDifference) -> Vec<String> {
    let when = |t: u64| match d.time {
        Some(s) => format!("tick {t} ({s:.2} s)"),
        None => format!("tick {t}"),
    };
    let mut out = vec![format!("{a} and {b}")];
    let roots_note = d.roots_unlike.map(|(x, y)| {
        format!(
            "  the root hashes are not compared: the first run carries {}, the second {}; the cars-only hash is",
            x.words(),
            y.words()
        )
    });
    if d.same() {
        out.push(format!(
            "  no difference: every record matches, and so do the {} state hashes both runs carry",
            d.hashes_compared
        ));
        out.extend(roots_note);
        return out;
    }
    match (d.tick, d.hash_tick) {
        (Some(t), _) => out.push(format!("  the runs part at {}", when(t))),
        (None, Some(h)) => out.push(format!(
            "  every record matches, but the state hash parts at tick {h}: the runs part in a part of the world the run file does not record (within the {} ticks up to it)",
            d.hash_every
        )),
        _ => {}
    }
    for c in &d.changes {
        out.push(format!("  {}: {}: {} instead of {}", c.part, c.field, c.b, c.a));
    }
    if d.more > 0 {
        out.push(format!("  and {} more at that tick", d.more));
    }
    if let (Some(t), Some(h)) = (d.tick, d.hash_tick) {
        let hash = if d.whole_world { "state hash (the whole world)" } else { "state hash (the cars)" };
        out.push(if h < t {
            format!("  the {hash} already parts at tick {h}, before any record does: a part of the world the run file does not record changed first")
        } else {
            format!("  the {hash} first differs at tick {h}")
        });
    }
    out.extend(roots_note);
    if d.hash_tick.is_some() {
        out.push("  to see which field, compare the two runs' state files (`runs diffstates`)".into());
    }
    if let (Some(x), Some(y)) = d.last {
        if x != y {
            out.push(format!("  the first run holds {x} ticks, the second {y}"));
        }
    }
    out
}

/// Two world state files compared.
#[derive(Clone, Debug, PartialEq)]
pub struct StateDifference {
    /// Every field that differs, in nesting order, at most [`MAX_LISTED`].
    pub changes: Vec<Change>,
    /// How many differ in all.
    pub total: usize,
}

/// The plain name of a state file's part (the first name of a field's path).
fn state_part(top: &str) -> &'static str {
    match top {
        "world" => "World",
        "clock" => "Frame clock",
        _ => "State",
    }
}

/// The name of a group of the world's state (its second path name), in words.
fn state_group(name: &str) -> String {
    let words = match name {
        "setup" => "setup",
        "race" => "race",
        "drive" => "drive",
        "race_extra" => "race extras",
        "rng" => "random numbers",
        "settings" => "options",
        "outcome" => "race end",
        "stamps" => "collision stamps",
        n => return n.replace('_', " "),
    };
    words.into()
}

/// Whether the file at `path` can be read as a state file, and its fields differ from another's: the fields where
/// `b` differs from `a`, each named with its part of the world (`World: drive`, …) and its path.
pub fn states(a: &Path, b: &Path) -> Result<StateDifference, String> {
    let read = |p: &Path| ob_world::StateFile::read(p).map_err(|e| format!("{e:#}"));
    let (x, y) = (read(a)?, read(b)?);
    let all = x.differences(&y).map_err(|e| format!("{e:#}"))?;
    Ok(from_fields(&all))
}

/// The report on the fields `all` (from [`ob_world::StateFile::differences`]).
pub fn from_fields(all: &[ob_world::FieldDifference]) -> StateDifference {
    let changes = all
        .iter()
        .take(MAX_LISTED)
        .map(|d| {
            let mut names = d.path.splitn(3, '.');
            let top = names.next().unwrap_or_default();
            let group = names.next().map(state_group);
            let rest = names.next().unwrap_or_default();
            let part = match group {
                Some(g) => format!("{}: {g}", state_part(top)),
                None => state_part(top).to_string(),
            };
            let field = if rest.is_empty() { d.path.clone() } else { rest.to_string() };
            Change { part, field, a: d.a.clone(), b: d.b.clone() }
        })
        .collect();
    StateDifference { changes, total: all.len() }
}

#[cfg(test)]
#[path = "difference_tests.rs"]
mod tests;
