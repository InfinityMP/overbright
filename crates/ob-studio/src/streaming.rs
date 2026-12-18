//! "Will my additions stream in": what the game loads and draws from one spot, and the flags for the props a mod
//! adds or moves (docs/modding/studio.md "Streaming check", docs/original/streaming.md for the rules and their
//! evidence).
//!
//! * **Spot** ([`spot`]): the road section under the eye, the sections the game loads while the eye is in it (the
//!   fixed shared sections 2400, 2500 and 2600, the section's visible list and each listed section's other level of
//!   detail), the sections it draws (the list, with the Z sections), and what the loaded set takes of the original's
//!   Track Streaming pool ([`POOL_BYTES`]).
//! * **Findings** ([`findings`]): an added or moved prop that **pops in** (a road section within sight of it does not
//!   draw its section), a **collision gap** (a road section within reach of it does not load its section, so the
//!   prop is not there to hit), a loaded set that **does not fit the original's streaming pool** once the additions
//!   are in.
//!   Each pop-in and gap has a fix for an added prop: the stream section whose roads draw it from the most places
//!   ([`Fix`], one history step: `Op::StreamWith`).
//!
//! The rules are pure functions of the region's visible lists, so every one is tested without game files.

use std::collections::{BTreeSet, HashMap};

use glam::Vec2;
use ob_assets::world::{World, is_panorama};
use ob_formats::formats::visibility_data::Visibility;

use crate::world_checks::{Prop, blind, props_of, sight, visible_lists};

/// The sections the game loads whatever the position (0x5E5120's fixed list: 2500, 2400, 2600).
pub const FIXED: [u32; 3] = [2500, 2400, 2600];
/// How many sections one view loads at most (0x5DFF60's capacity argument 0x180, from 0x5E5120).
pub const LOAD_CAP: usize = 0x180;
/// How many sections one view draws at most (0x5E96C0).
pub const DRAW_CAP: usize = 0x80;
/// How near (metres, from the prop's edge) a road section must be to a prop for the prop's collision to matter there.
pub const REACH: f32 = 30.0;
/// The original's Track Streaming pool in a one-player game (bytes): 0x57A5B8 passes 0x79DC5C[i] KB to 0x5E4E80, which
/// takes the block from the main heap (0x440820) and makes it memory pool 1, "Track Streaming" (0x5E4B80); i is 0 in a
/// one-player game on any region but L4RG. Every section the streamer loads is a block of this pool (0x5DADC0).
pub const POOL_BYTES: u64 = POOL_KB[0] as u64 * 1024;
/// 0x79DC5C: the pool's size in KB for a one-player game, a two-player game (0x89E7C0 = 2) and the region L4RG.
pub const POOL_KB: [u32; 3] = [60_000, 43_000, 36_000];
/// The pool's block size: 0x5DA4B0 rounds every allocation up to a multiple of 0x80 bytes.
pub const POOL_ALIGN: u64 = 0x80;

/// What a section of `size` bytes takes of the pool (0x5DA4B0's rounding).
pub fn pooled(size: u64) -> u64 {
    size.div_ceil(POOL_ALIGN) * POOL_ALIGN
}

/// What one placement of an added prop costs in its section's instance table (bytes, an estimate: the table's record
/// size is not traced).
pub const INSTANCE_BYTES: u64 = 0x40;

/// What a spot loads and draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spot {
    pub at: Vec2,
    /// The road section under the eye (None: the region has no visible lists).
    pub road: Option<u32>,
    /// The sections loaded there, ascending.
    pub loaded: Vec<u32>,
    /// The sections drawn there, ascending (the road's own list; the Z sections are drawn in every spot).
    pub drawn: Vec<u32>,
    /// The loaded sections' size on the stream file (bytes).
    pub bytes: u64,
    /// What the loaded sections take of the streaming pool (bytes, each rounded up to [`POOL_ALIGN`]).
    pub pooled: u64,
    /// What the mod's additions put on this spot's loaded set (bytes, estimated).
    pub added: u64,
}

/// A section's other level of detail: the game loads section + detail limit with each listed section of a letter
/// A to T (0x5DFF60).
fn detail_twin(section: u32, limit: u32) -> Option<u32> {
    let (letter, n) = (section / 100, section % 100);
    ((1..=20).contains(&letter) && n > 0 && n < limit).then_some(section + limit)
}

/// The sections loaded while the eye is in road section `road`.
pub fn loaded_for(vis: &Visibility, road: u32) -> Vec<u32> {
    let mut set: BTreeSet<u32> = FIXED.into_iter().collect();
    for &s in vis.visible_from(road).unwrap_or_default() {
        set.insert(s);
        if let Some(t) = detail_twin(s, vis.detail_limit) {
            set.insert(t);
        }
    }
    set.into_iter().take(LOAD_CAP).collect()
}

fn size_of(world: &World, section: u32) -> u64 {
    world.sections.iter().find(|s| s.number == section).map_or(0, |s| u64::from(s.size))
}

fn bytes_of(world: &World, set: &[u32]) -> u64 {
    set.iter().map(|&s| size_of(world, s)).sum()
}

fn pooled_of(world: &World, set: &[u32]) -> u64 {
    set.iter().map(|&s| pooled(size_of(world, s))).sum()
}

/// The bytes a prop adds to a loaded set: its instance record, and its model when no placement of the original in
/// that set has the model (inferred from the region's placements: the loader is not consulted).
fn prop_bytes(world: &World, p: &Prop, set: &[u32]) -> u64 {
    let has = world.placements.iter().take(world.map_overlay.first_added.unwrap_or(world.placements.len())).any(|q| {
        q.solid == p.solid && set.contains(&q.section)
    });
    let model = match world.solids.get(p.solid) {
        Some(s) if !has => (s.vertices.len() as u64) * 32 + (s.indices.len() as u64) * 2,
        _ => 0,
    };
    INSTANCE_BYTES + model
}

/// The largest loaded set among the region's road sections, as the pool holds it (bytes).
pub fn native_max(world: &World) -> u64 {
    let vis = &world.visibility;
    vis.lists.iter().map(|l| pooled_of(world, &loaded_for(vis, l.section))).max().unwrap_or(0)
}

/// What the game loads and draws with the eye at `at`.
pub fn spot(world: &World, at: Vec2) -> Spot {
    let vis = &world.visibility;
    let Some(road) = vis.section_at(at).filter(|&s| vis.visible_from(s).is_some()) else {
        return Spot { at, ..Spot::default() };
    };
    let loaded = loaded_for(vis, road);
    let mut drawn: Vec<u32> = vis.visible_from(road).unwrap_or_default().to_vec();
    drawn.sort_unstable();
    drawn.dedup();
    drawn.truncate(DRAW_CAP);
    let added = props_of(world).iter().filter(|p| p.added && loaded.contains(&p.section)).map(|p| prop_bytes(world, p, &loaded)).sum();
    Spot { at, road: Some(road), bytes: bytes_of(world, &loaded), pooled: pooled_of(world, &loaded), added, loaded, drawn }
}

/// Where a placement is: its region's section and the road sections that draw it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemSpot {
    pub section: u32,
    /// The road sections whose list holds the item's section.
    pub drawn_from: Vec<u32>,
    /// Whether the section is loaded wherever the road is within [`REACH`] of the item.
    pub reachable: bool,
}

/// What draws the placement `index`.
pub fn item(world: &World, index: usize) -> Option<ItemSpot> {
    let p = world.placements.get(index)?;
    let vis = &world.visibility;
    let mut from: Vec<u32> = vis.lists.iter().filter(|l| l.visible.contains(&p.section)).map(|l| l.section).collect();
    from.sort_unstable();
    from.dedup();
    let lists = visible_lists(vis);
    let near = blind(vis, &lists, p.transform.w_axis.truncate().truncate_to_2(), p.section, REACH);
    Some(ItemSpot { section: p.section, drawn_from: from, reachable: near.is_empty() })
}

trait Flat {
    fn truncate_to_2(self) -> Vec2;
}
impl Flat for glam::Vec3 {
    fn truncate_to_2(self) -> Vec2 {
        self.truncate()
    }
}

/// What a finding is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    PopIn,
    CollisionGap,
    Memory,
}

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Kind::PopIn => "stream_pop_in",
            Kind::CollisionGap => "stream_collision_gap",
            Kind::Memory => "stream_memory",
        }
    }
}

/// The one-step fix of an added prop: stream it with `section`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    pub section: u32,
    /// The road sections within sight that do not draw the prop's section now, and with the new one.
    pub blind_before: usize,
    pub blind_after: usize,
}

/// One entry of the report.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub kind: Kind,
    pub text: String,
    /// The spot to show (x, y).
    pub at: Option<Vec2>,
    /// The placement (index in the world) it is about.
    pub prop: Option<usize>,
    /// The added prop's id in the mod (what the fix names).
    pub id: Option<String>,
    pub fix: Option<Fix>,
}

/// The edit that gives the added prop `id` the stream section `section` (one history step).
pub fn stream_op(id: &str, section: u32) -> ob_map::tools::map::ops::Op {
    ob_map::tools::map::ops::Op::StreamWith {
        key: ob_map::tools::map::ops::PropKey::Added(id.to_string()),
        section: Some(section),
    }
}

/// The section that makes `p` pop in least: the one the most road sections within its sight draw. None when none
/// does better than its own.
pub fn best_section(vis: &Visibility, p: &Prop) -> Option<Fix> {
    let lists = visible_lists(vis);
    let range = sight(p.radius);
    let at = p.at.truncate();
    let near: Vec<u32> = vis
        .drivable()
        .filter(|(_, b)| lists.contains_key(&b.section) && b.distance_outside(at, range) < range)
        .map(|(_, b)| b.section)
        .collect();
    let before = near.iter().filter(|s| !lists[s].contains(&p.section) && **s != p.section).count();
    if before == 0 {
        return None;
    }
    let mut candidates: BTreeSet<u32> = near.iter().flat_map(|s| lists[s].iter().copied()).collect();
    candidates.retain(|&c| !is_panorama(c));
    let score = |c: u32| near.iter().filter(|s| !lists[s].contains(&c) && **s != c).count();
    // Fewest blind roads; the prop's own section and then the lowest number win a tie.
    let best = candidates.into_iter().min_by_key(|&c| (score(c), c != p.section, c))?;
    let after = score(best);
    (after < before).then_some(Fix { section: best, blind_before: before, blind_after: after })
}

/// Every finding for the props `world` added or moved.
pub fn findings(world: &World) -> Vec<Finding> {
    let vis = &world.visibility;
    if vis.lists.is_empty() {
        return Vec::new();
    }
    let props = props_of(world);
    let lists = visible_lists(vis);
    let mut out = Vec::new();
    let id_of = |p: &Prop| world.map_overlay.added.get(&p.index).map(|(_, id)| id.clone());
    for p in &props {
        let at = p.at.truncate();
        let what = if p.added { "added" } else { "moved" };
        let range = sight(p.radius);
        let now = blind(vis, &lists, at, p.section, range);
        let before: BTreeSet<u32> = match p.was {
            Some(w) => blind(vis, &lists, w.truncate(), p.section, range).into_iter().map(|b| b.0).collect(),
            None => BTreeSet::new(),
        };
        let new: Vec<(u32, f32)> = now.into_iter().filter(|b| !before.contains(&b.0)).collect();
        if let Some(&(road, d)) = new.iter().min_by(|a, b| a.1.total_cmp(&b.1)) {
            let fix = if p.added { best_section(vis, p) } else { None };
            out.push(Finding {
                kind: Kind::PopIn,
                text: format!(
                    "The {what} prop {} would pop in: road section {road}, {d:.0} m from it ({} such section{}), does not draw its section {} (seen up to about {range:.0} m)",
                    p.name,
                    new.len(),
                    if new.len() == 1 { "" } else { "s" },
                    p.section
                ),
                at: Some(at),
                prop: Some(p.index),
                id: id_of(p),
                fix,
            });
        }
        if p.empty {
            continue;
        }
        let reach = p.radius.max(0.0) + REACH;
        let gaps: Vec<(u32, f32)> = blind(vis, &lists, at, p.section, reach)
            .into_iter()
            .filter(|(s, _)| !loaded_for(vis, *s).contains(&p.section))
            .collect();
        let was_gaps: BTreeSet<u32> = match p.was {
            Some(w) => blind(vis, &lists, w.truncate(), p.section, reach).into_iter().map(|b| b.0).collect(),
            None => BTreeSet::new(),
        };
        let gaps: Vec<(u32, f32)> = gaps.into_iter().filter(|g| !was_gaps.contains(&g.0)).collect();
        if let Some(&(road, d)) = gaps.iter().min_by(|a, b| a.1.total_cmp(&b.1)) {
            let fix = if p.added { best_section(vis, p) } else { None };
            out.push(Finding {
                kind: Kind::CollisionGap,
                text: format!(
                    "The {what} prop {} has a collision gap: road section {road}, {d:.0} m from it ({} such section{}), does not load its section {}, so a car there passes through it",
                    p.name,
                    gaps.len(),
                    if gaps.len() == 1 { "" } else { "s" },
                    p.section
                ),
                at: Some(at),
                prop: Some(p.index),
                id: id_of(p),
                fix,
            });
        }
    }
    out.extend(memory(world, &props));
    out
}

/// The loaded sets the additions push past the original's streaming pool ([`POOL_BYTES`]): each section of the set as
/// the pool holds it, an addition's bytes counted in its own section before the rounding.
fn memory(world: &World, props: &[Prop]) -> Option<Finding> {
    let added: Vec<&Prop> = props.iter().filter(|p| p.added).collect();
    if added.is_empty() {
        return None;
    }
    let vis = &world.visibility;
    let mut over: HashMap<u32, u64> = HashMap::new();
    for l in &vis.lists {
        let set = loaded_for(vis, l.section);
        let mut extra: HashMap<u32, u64> = HashMap::new();
        for p in added.iter().filter(|p| set.contains(&p.section)) {
            *extra.entry(p.section).or_default() += prop_bytes(world, p, &set);
        }
        if extra.is_empty() {
            continue;
        }
        let total: u64 = set.iter().map(|&s| pooled(size_of(world, s) + extra.get(&s).copied().unwrap_or(0))).sum();
        if total > POOL_BYTES {
            over.insert(l.section, total);
        }
    }
    let (&road, &worst) = over.iter().max_by_key(|(s, b)| (**b, std::cmp::Reverse(**s)))?;
    Some(Finding {
        kind: Kind::Memory,
        text: format!(
            "{} road section{} would load more than the original's streaming pool holds ({:.1} MB): road section {road} loads {:.1} MB with the additions",
            over.len(),
            if over.len() == 1 { "" } else { "s" },
            POOL_BYTES as f64 / 1_048_576.0,
            worst as f64 / 1_048_576.0
        ),
        at: None,
        prop: None,
        id: None,
        fix: None,
    })
}

#[cfg(test)]
#[path = "streaming_tests.rs"]
mod tests;
