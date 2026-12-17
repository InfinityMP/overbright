//! Lamps a map mod places (`PlacedLamp`, docs/modding/map-editor.md "Placed lamps"): each is a new point-light
//! record in the light pack of the section it stands in, and a pool of light on the props the mod added or moved
//! around it.
//!
//! The original has no light for scenery at run time: lamp pools are baked into the vertex colours of each model
//! (`super::ambient`), and the light records of the packs (0x80135000) light the cars only (0x48E3D0, docs/formats/
//! cars-1.md "Light packs"). So a placed lamp does what the original's lamps do, by the two means there are:
//!
//! - its record is in the pack, so a car near it is lit by it as by any street lamp (the native path, traced; the
//!   record has the 0x60-byte layout of the original's, kind 2 = point, on, the colour with the lamp's strength
//!   folded in because the native car light does not read the strength field);
//! - a prop the mod added or moved, within its reach, gets the lamp's pool in its own copy of its model's vertex
//!   colours ([`super::looks`]): per corner, so a prop's near side is brighter than its far side. The weight is the
//!   game's own (1 inside the inner radius, falling straight to 0 at the outer radius, squared distances), the
//!   colour the lamp's. The vertex has no normal (`f32 pos[3], D3DCOLOR, f32 uv[2]`), so the pool does not
//!   depend on which way a surface faces.
//!
//! The original scenery is never re-baked: it keeps its colours, and a mod with no lamp changes nothing.

use super::*;
use crate::tools::map::PlacedLamp;
use glam::Vec3;

/// The vertex colour's gain from a pool of full weight and strength 1: `v + pool x (v + FLOOR)`, so a white lamp
/// at full weight and strength 1 adds three quarters of a surface's colour and also lifts a dark one.
const POOL_FLOOR: f32 = 32.0;
/// The most light a pool adds to a channel (a pile of lamps does not burn a surface out beyond twice more).
const POOL_MAX: f32 = 2.0;
/// The share of a lamp's colour a prop takes, the same 0.75 the game's car light takes of a record's colour
/// (0x48E3D0: colour x 0.75 x weight / 255), so a prop and a car are lit alike by the same lamp.
const POOL_SCALE: f32 = 0.75;

/// What the lamps add to the light at `at`: red, green, blue as fractions of full (a lamp of colour 255 and
/// strength 1 at full weight adds 0.75, as the game's car light does).
pub fn pool_at(lamps: &[PlacedLamp], at: Vec3) -> [f32; 3] {
    let mut add = [0.0f32; 3];
    for l in lamps {
        let w = l.weight_at(at.distance(l.position)) * l.intensity;
        if w > 0.0 {
            for (a, c) in add.iter_mut().zip(l.colour) {
                *a += POOL_SCALE * w * c as f32 / 255.0;
            }
        }
    }
    add.map(|a| a.min(POOL_MAX))
}

/// A vertex colour (bytes B, G, R, A) with the pool `add` on it; the alpha stays.
pub fn lit_colour(c: [u8; 4], add: [f32; 3]) -> [u8; 4] {
    let by = |v: u8, a: f32| (v as f32 + a * (v as f32 + POOL_FLOOR)).round().clamp(0.0, 255.0) as u8;
    [by(c[0], add[2]), by(c[1], add[1]), by(c[2], add[0]), c[3]]
}

/// The light record a lamp is in a pack: colour bytes in the order the original's records have them (red, green,
/// blue; the records of Bayview are (110, 110, 125) and the moon (40, 40, 55)).
pub fn lamp_light(l: &PlacedLamp) -> WorldLight {
    // The native car light reads the colour and the radii, not the strength field: the strength goes into the
    // colour (up to white).
    let colour = l.colour.map(|c| (c as f32 * l.intensity).round().clamp(0.0, 255.0) as u8);
    WorldLight {
        kind: 2,
        sub: 2,
        on: true,
        colour,
        position: l.position,
        outer: l.radius,
        direction: Vec3::NEG_Z,
        intensity: 1.0,
        inner: l.inner,
        cone: 0.0,
    }
}

impl World {
    /// Put the lamps `lamps` of `region` into the world: their records into the light packs (the lamps of an earlier
    /// call are taken out first), and kept for the pools on added and moved props ([`World::apply_looks`] reads
    /// them; call this before it). A lamp standing in no pack's box is left out and logged. True when the lamps or
    /// the packs changed.
    pub fn apply_lamps(&mut self, region: &str, lamps: &[&PlacedLamp]) -> bool {
        let before = (self.map_overlay.looks.lamps.clone(), self.map_overlay.looks.lamp_packs.len());
        for (k, keep) in std::mem::take(&mut self.map_overlay.looks.lamp_packs) {
            if let Some(p) = self.light_packs.get_mut(k) {
                p.truncate_lights(keep);
            }
        }
        let mine: Vec<PlacedLamp> =
            lamps.iter().filter(|l| l.region.eq_ignore_ascii_case(region)).map(|l| (*l).clone()).collect();
        let mut made: Vec<(usize, usize)> = Vec::new();
        for l in &mine {
            // The pack whose box holds the lamp and is smallest (the section it stands in).
            let pack = (0..self.light_packs.len())
                .filter_map(|k| {
                    let (c, h) = self.light_packs[k].root_box()?;
                    let d = (l.position - c).abs();
                    (d.x <= h.x && d.y <= h.y && d.z <= h.z).then_some((k, h.x * h.y * h.z))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
                .map(|(k, _)| k);
            let Some(k) = pack else {
                log::warn!("map mods: lamp {} stands outside every light pack of {region}: it lights props only", l.id);
                continue;
            };
            let keep = self.light_packs[k].lights.len();
            if self.light_packs[k].add_light(lamp_light(l)) && !made.iter().any(|(p, _)| *p == k) {
                made.push((k, keep));
            }
        }
        let changed = before.0 != mine || before.1 != made.len();
        self.map_overlay.looks.lamps = mine;
        self.map_overlay.looks.lamp_packs = made;
        if changed {
            log::info!("map mods on {region}: {} placed lamp(s)", self.map_overlay.looks.lamps.len());
        }
        changed
    }

    /// The lamps placed on this world.
    pub fn placed_lamps(&self) -> &[PlacedLamp] {
        &self.map_overlay.looks.lamps
    }

    /// The added and moved placements within reach of a placed lamp, ascending: their models take the pool.
    #[allow(clippy::disallowed_methods, reason = "the keys are sorted and deduplicated right after")]
    pub(super) fn lamp_lit_placements(&self) -> Vec<usize> {
        let lamps = &self.map_overlay.looks.lamps;
        if lamps.is_empty() {
            return Vec::new();
        }
        let mut todo: Vec<usize> = self.map_overlay.added.keys().copied().collect();
        todo.extend(self.map_overlay.original_transform.keys().copied());
        todo.sort_unstable();
        todo.dedup();
        todo.retain(|&i| {
            let Some(p) = self.placements.get(i) else { return false };
            if p.flags & HIDDEN_FLAG != 0 {
                return false;
            }
            let s = &self.solids[self.origin_solid(p.solid)];
            if s.vertices.is_empty() {
                return false;
            }
            let (lo, hi) = super::ambient::world_box(&p.transform, s.bbox_min, s.bbox_max);
            lamps.iter().any(|l| l.position.clamp(lo, hi).distance(l.position) < l.radius)
        });
        todo
    }

    /// What the placed lamps are, for [`World::look_state`].
    pub(super) fn lamp_signature(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for l in &self.map_overlay.looks.lamps {
            (
                &l.id,
                l.position.to_array().map(f32::to_bits),
                l.colour,
                l.radius.to_bits(),
                l.inner.to_bits(),
                l.intensity.to_bits(),
            )
                .hash(&mut h);
        }
        self.map_overlay.looks.lamp_packs.len().hash(&mut h);
        h.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::super::ambient::tests::{REGION, world};
    use super::*;
    use glam::Mat3;
    use ob_formats::formats::light_data::LightPack;
    use ob_map::tools::map::format::{MapMod, PropEdit};

    /// `world()` of the neighbour-light tests (a dark street at x = 0, a brighter one at x = 100, a post on the
    /// dark one) with a light pack whose box holds the dark street, and a post added at (3, 0) and one at (60, 0).
    fn lit_world() -> World {
        let mut w = world();
        w.light_packs = vec![LightPack::single_leaf(618, Vec3::ZERO, Vec3::splat(200.0))];
        w
    }

    fn mod_with(lamps: Vec<PlacedLamp>) -> MapMod {
        let add = |id: &str, x: f32| PropEdit::Add {
            id: id.into(),
            region: REGION.into(),
            solid: "XO_POST".into(),
            position: Vec3::new(x, 0.0, 0.0),
            rotation: Mat3::IDENTITY,
            section: None,
        };
        MapMod { name: "m".into(), props: vec![add("near", 3.0), add("far", 60.0)], lamps, ..Default::default() }
    }

    fn lamp(at: Vec3) -> PlacedLamp {
        PlacedLamp {
            id: "l1".into(),
            region: REGION.into(),
            position: at,
            colour: [255, 128, 0],
            radius: 20.0,
            inner: 5.0,
            intensity: 1.0,
        }
    }

    fn apply(w: &mut World, m: MapMod) {
        w.apply_map_mods(REGION, &[("pack".to_string(), m)]);
    }

    fn reds(w: &World, i: usize) -> Vec<u8> {
        w.solids[w.placements[i].solid].vertices.iter().map(|v| v.color[2]).collect()
    }

    fn colours(w: &World) -> Vec<Vec<[u8; 4]>> {
        w.solids.iter().map(|s| s.vertices.iter().map(|v| v.color).collect()).collect()
    }

    #[test]
    fn the_weight_is_the_games_own_one_inside_the_inner_radius_then_straight_down_to_the_reach() {
        let l = lamp(Vec3::ZERO);
        assert_eq!((l.weight_at(0.0), l.weight_at(5.0), l.weight_at(20.0), l.weight_at(30.0)), (1.0, 1.0, 0.0, 0.0));
        // d = 12.5: 1 - (156.25 - 25) / (400 - 25) = 0.65
        assert!((l.weight_at(12.5) - 0.65).abs() < 1e-5);
    }

    #[test]
    fn a_pool_adds_the_lamps_colour_and_a_dark_corner_is_lifted_too() {
        let l = lamp(Vec3::ZERO);
        let add = pool_at(&[l.clone()], Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(add, [0.75, 0.75 * 128.0 / 255.0, 0.0]);
        // Bytes B, G, R, A: red 80 + 0.75 x (80 + 32) = 164; blue untouched; the alpha stays.
        assert_eq!(lit_colour([80, 80, 80, 200], add), [80, 80 + (0.37647 * 112.0f32).round() as u8, 164, 200]);
        assert_eq!(pool_at(&[l.clone(), l.clone(), l.clone(), l], Vec3::ZERO)[0], POOL_MAX, "a pile of lamps stops at twice");
        assert_eq!(pool_at(&[], Vec3::ZERO), [0.0; 3]);
    }

    /// A pure red lamp makes the prop and the record red, never blue (the vertex bytes are B, G, R, A; the record's
    /// are R, G, B).
    #[test]
    fn a_red_lamp_adds_red_to_the_prop_and_the_record_not_blue() {
        let (mut plain, mut lit) = (lit_world(), lit_world());
        apply(&mut plain, mod_with(vec![]));
        let mut l = lamp(Vec3::new(0.0, 2.0, 0.0));
        l.colour = [255, 0, 0];
        l.intensity = 1.0;
        apply(&mut lit, mod_with(vec![l]));
        let near = lit.placements.len() - 2;
        let (a, b) = (&plain.solids[plain.placements[near].solid].vertices[0], &lit.solids[lit.placements[near].solid].vertices[0]);
        assert!(b.color[2] > a.color[2], "red up: {:?} -> {:?}", a.color, b.color);
        assert_eq!((b.color[0], b.color[1]), (a.color[0], a.color[1]), "blue and green as they were");
        assert_eq!(lit.light_packs[0].lights[0].colour, [255, 0, 0], "the record: red, green, blue");
    }

    #[test]
    fn a_placed_lamp_lights_the_added_prop_near_it_and_not_the_one_out_of_reach() {
        let (mut plain, mut lit) = (lit_world(), lit_world());
        apply(&mut plain, mod_with(vec![]));
        let mut l = lamp(Vec3::new(0.0, 2.0, 0.0));
        l.inner = 1.0;
        apply(&mut lit, mod_with(vec![l]));
        let (near, far) = (lit.placements.len() - 2, lit.placements.len() - 1);
        assert_eq!(lit.map_overlay.looks.pooled, 1);
        assert!(reds(&lit, near).iter().zip(reds(&plain, near)).all(|(a, b)| *a > b), "brighter near the lamp");
        assert_eq!(reds(&lit, far), reds(&plain, far), "no lamp within reach: as without it");
        // The pool is per corner: the corners at the foot of the post (z = 0, the lamp's height) are nearer than
        // those 4 m up.
        let r = reds(&lit, near);
        assert!(r[0] > r[2], "{r:?}");
    }

    #[test]
    fn no_lamp_changes_nothing_and_the_originals_are_never_re_baked() {
        let (mut plain, mut lit) = (lit_world(), lit_world());
        let before = colours(&plain);
        apply(&mut plain, mod_with(vec![]));
        apply(&mut lit, mod_with(vec![lamp(Vec3::new(0.0, 2.0, 2.0))]));
        let originals = |w: &World| colours(w)[..3].to_vec();
        assert_eq!(originals(&plain), before[..3].to_vec());
        assert_eq!(originals(&lit), before[..3].to_vec(), "the original models keep their baked light");
        assert_eq!(lit.map_overlay.looks.pooled, 1);
        assert_eq!(plain.map_overlay.looks.pooled, 0);
        assert!(plain.light_packs[0].lights.is_empty(), "no lamp, no record");
        // A mod without lamps leaves the world as the mod without lamps made it: the same colours, bit for bit.
        let mut again = lit_world();
        apply(&mut again, mod_with(vec![]));
        assert_eq!(colours(&again), colours(&plain));
    }

    #[test]
    fn the_lamp_is_a_point_light_record_a_car_finds_through_the_packs_tree_and_taking_it_out_restores_the_pack() {
        let mut w = lit_world();
        assert!(w.light_packs[0].leaf_lights(Vec3::new(2.0, 0.0, 0.0)).unwrap().next().is_none());
        let mut l = lamp(Vec3::new(0.0, 2.0, 2.0));
        l.intensity = 0.5;
        assert!(w.apply_lamps(REGION, &[&l]));
        let found: Vec<_> = w.light_packs[0].leaf_lights(Vec3::new(2.0, 0.0, 0.0)).unwrap().collect();
        assert_eq!(found.len(), 1);
        let r = found[0];
        assert!((r.kind, r.sub, r.on) == (2, 2, true) && r.position == l.position && (r.outer, r.inner) == (20.0, 5.0));
        assert_eq!(r.colour, [128, 64, 0], "the strength is in the colour: the native car light does not read it");
        // A lamp somewhere else changes it; none takes it out.
        let mut moved = l.clone();
        moved.position = Vec3::new(150.0, 0.0, 2.0);
        w.apply_lamps(REGION, &[&moved]);
        // (The one leaf holds the whole box; the car's weight for a light 150 m off is 0, as for any far lamp.)
        assert_eq!(w.light_packs[0].lights.len(), 1);
        assert_eq!(w.light_packs[0].lights[0].position, moved.position);
        w.apply_lamps(REGION, &[]);
        assert!(w.light_packs[0].lights.is_empty() && w.placed_lamps().is_empty());
        // Another region's lamp is not this world's.
        let mut other = l;
        other.region = "L5RA".into();
        w.apply_lamps(REGION, &[&other]);
        assert!(w.light_packs[0].lights.is_empty());
    }

    #[test]
    fn a_lamp_moved_or_removed_live_changes_the_prop_again_and_the_look_state_says_so() {
        let mut w = lit_world();
        apply(&mut w, mod_with(vec![]));
        let first = w.look_state();
        let mut m = mod_with(vec![lamp(Vec3::new(0.0, 2.0, 2.0))]);
        w.apply_looks(REGION, &[]);
        w.apply_lamps(REGION, &m.lamps.iter().collect::<Vec<_>>());
        w.apply_looks(REGION, &[]);
        let with = w.look_state();
        assert_ne!(first, with);
        m.lamps[0].intensity = 2.0;
        w.apply_lamps(REGION, &m.lamps.iter().collect::<Vec<_>>());
        w.apply_looks(REGION, &[]);
        assert_ne!(with, w.look_state(), "a stronger lamp is another picture");
        w.apply_lamps(REGION, &[]);
        w.apply_looks(REGION, &[]);
        assert_eq!(first, w.look_state(), "the lamp taken out gives the picture without it");
    }
}
