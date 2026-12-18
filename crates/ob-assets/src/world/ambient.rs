//! Night light for added and moved scenery: an added or moved prop takes the baked light of the original scenery
//! around its new place (docs/modding/map-editor.md "Light of added and moved props").
//!
//! The original has no light of its own for scenery at run time: the solid loader (0x5CC290, chunk 0x134B01 at
//! 0x5CC386) creates a managed, write-only vertex buffer and copies the file's vertices into it unchanged (Lock,
//! `rep movs`, Unlock), the vertex has no normal (`f32 pos[3], D3DCOLOR, f32 uv[2]`), and world.efx's `world`
//! technique outputs the vertex colour as it is (`mov oD0, v1`; the pixel shader `tex × v0 × 2`). Every lamp pool,
//! the moon and the shade are baked into the vertex colours offline (traced; docs/formats/world.md "Solids").
//! A model's colours therefore hold the light of the place it was made for, and a copy put elsewhere carries that
//! light with it.
//!
//! So an added or moved prop's colours are scaled by how much brighter (and which colour) the baked light is at
//! its new place than at the place its colours were made for: `tint = light(new place) / light(model's place)`,
//! where `light(p)` is the area-weighted mean vertex colour of the original scenery around `p` (its colour at the
//! nearest point of each triangle, a smooth fall-off to [`radius_of`]), its own model left out. Only models the
//! region places once count as neighbours: a model placed many times (a street light, a bin) has the same colours
//! at every place, so they tell nothing about any one place (measured: `devprobes` `neighbour_light_variants`). The tint goes
//! on the prop's own copy of its model ([`super::looks`]), so the original scenery is never touched or re-baked,
//! and a prop moved a little keeps the look it had. Only the original placements as loaded are its neighbours,
//! so the result does not depend on other edits or their order, and the game and Studio make the same one.

use std::collections::HashMap;
use std::sync::Arc;

use glam::{Mat4, Vec3};

use super::*;
use ob_formats::formats::texture_data::Blend;

/// The smallest neighbourhood (metres) the light is taken from: about a street's width around a prop.
pub const MIN_RADIUS: f32 = 8.0;
/// The largest neighbourhood (metres), for the biggest models.
pub const MAX_RADIUS: f32 = 40.0;
/// How far (metres) beyond a model's own half size its neighbours are looked for.
pub const MARGIN: f32 = 6.0;
/// A triangle counts with at most this area (m²): a big ground piece under a prop is one neighbour among
/// several, not all of them.
const MAX_AREA: f32 = 4.0;
/// Less neighbouring area than this (weighted m²) is no neighbourhood: the prop keeps its colours.
const MIN_WEIGHT: f32 = 0.5;
/// A colour channel darker than this (0–255) is taken as this when divided by, so a near-black reference does
/// not blow the tint up.
const FLOOR: f32 = 8.0;
/// The tint's bounds per channel: at most four times (a prop from a dark corner put under a lamp; it never
/// passes its new neighbours' level, as the tint is their light over the light it was made for), never below a
/// quarter.
pub const TINT_MIN: f32 = 0.25;
pub const TINT_MAX: f32 = 4.0;
/// Tints are rounded to steps of 1/64, so props in alike light share a model copy and a small move keeps its
/// look; within one step of 1 there is no tint at all.
const STEP: f32 = 64.0;
/// How many original placements of a model an added copy's reference light is taken from (the nearest).
const REFERENCES: usize = 8;
/// The band around the neighbours' median level that counts ([`trimmed_mean`]).
const TRIM_BELOW: f32 = 0.33;
const TRIM_ABOVE: f32 = 2.0;
/// The grid cell (metres, x and y) the neighbours are found on.
const CELL: f32 = 32.0;

/// The neighbourhood radius of a model with this bounding box: its half size plus [`MARGIN`], within
/// [`MIN_RADIUS`]..[`MAX_RADIUS`].
pub fn radius_of(bbox_min: [f32; 3], bbox_max: [f32; 3]) -> f32 {
    let half = Vec3::from_array(bbox_max).distance(Vec3::from_array(bbox_min)) * 0.5;
    if !half.is_finite() {
        return MIN_RADIUS;
    }
    (half + MARGIN).clamp(MIN_RADIUS, MAX_RADIUS)
}

/// The original placements by where they stand, for [`World::baked_light_at`] (built once a world; the
/// originals as loaded do not change).
#[derive(Debug, Default)]
pub struct AmbientIndex {
    /// (placement, its transform as loaded, its world box min, max).
    items: Vec<(u32, Mat4, Vec3, Vec3)>,
    cells: HashMap<(i32, i32), Vec<u32>>,
}

/// What the light of one prop came out as (for logs, tests and the editor): the light at its place, the light
/// its model was made for, and the tint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropLight {
    pub here: [f32; 3],
    pub made_for: [f32; 3],
    pub tint: [f32; 3],
}

fn cell(v: f32) -> i32 {
    (v / CELL).floor() as i32
}

/// The world box of a solid's box under `t`.
pub(super) fn world_box(t: &Mat4, min: [f32; 3], max: [f32; 3]) -> (Vec3, Vec3) {
    let (min, max) = (Vec3::from_array(min), Vec3::from_array(max));
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for k in 0..8 {
        let c = Vec3::new(
            if k & 1 == 0 { min.x } else { max.x },
            if k & 2 == 0 { min.y } else { max.y },
            if k & 4 == 0 { min.z } else { max.z },
        );
        let w = t.transform_point3(c);
        lo = lo.min(w);
        hi = hi.max(w);
    }
    (lo, hi)
}

/// The point of triangle `a b c` nearest to `p` as barycentric weights (Ericson, Real-Time Collision Detection
/// 5.1.5).
fn nearest_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> [f32; 3] {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return [1.0 - v, v, 0.0];
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return [0.0, 0.0, 1.0];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return [1.0 - w, 0.0, w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return [0.0, 1.0 - w, w];
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    [1.0 - v - w, v, w]
}

/// The weighted mean colour of `samples` (luminance, colour, weight) whose luminance lies within
/// [`TRIM_BELOW`]..[`TRIM_ABOVE`] times their weighted median: a sign or a neon tube painted near white, or a
/// black hole, among the surfaces is not the light of the place. None below [`MIN_WEIGHT`].
fn trimmed_mean(samples: &mut [(f32, Vec3, f32)]) -> Option<[f32; 3]> {
    let total: f32 = samples.iter().map(|s| s.2).sum();
    if !(total >= MIN_WEIGHT) {
        return None;
    }
    samples.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut acc = 0.0;
    let median = samples
        .iter()
        .find(|s| {
            acc += s.2;
            acc >= total * 0.5
        })?
        .0;
    let (lo, hi) = (median * TRIM_BELOW, median * TRIM_ABOVE);
    let (mut sum, mut weight) = (Vec3::ZERO, 0.0f32);
    for &(l, c, w) in samples.iter() {
        if l >= lo && l <= hi {
            sum += w * c;
            weight += w;
        }
    }
    (weight > 0.0 && weight >= MIN_WEIGHT * 0.5).then(|| (sum / weight).to_array())
}

/// The colour (red, green, blue, 0–255) of a vertex's D3DCOLOR bytes (B, G, R, A).
fn rgb(c: [u8; 4]) -> Vec3 {
    Vec3::new(c[2] as f32, c[1] as f32, c[0] as f32)
}

impl World {
    /// The number of original placements (those after are added by mods).
    fn originals_end(&self) -> usize {
        self.map_overlay.first_added.unwrap_or(self.placements.len()).min(self.placements.len())
    }

    /// The index of the original placements as loaded (built the first time).
    fn ambient_index(&mut self) -> Arc<AmbientIndex> {
        if let Some(ix) = &self.map_overlay.looks.ambient_index {
            return ix.clone();
        }
        let _t = ob_core::prof::span("World: ambient light index");
        let mut ix = AmbientIndex::default();
        // A placement hidden as loaded (a scenery group's member, a load-made helper) lights nothing; one a mod
        // deleted or moved stood in the original and counts where it stood.
        let shown = |w: &World, j: usize| {
            w.placements[j].flags & HIDDEN_FLAG == 0 || w.map_overlay.original_transform.contains_key(&j)
        };
        let mut placed = vec![0u32; self.solids.len()];
        for j in 0..self.originals_end() {
            if shown(self, j) {
                placed[self.origin_solid(self.placements[j].solid)] += 1;
            }
        }
        for j in 0..self.originals_end() {
            let p = &self.placements[j];
            // Only a model the region places once holds the light of its place: one placed many times has the
            // same colours everywhere, made for none of its places in particular.
            if !shown(self, j) || placed[self.origin_solid(p.solid)] != 1 {
                continue;
            }
            let edited = self.map_overlay.original_transform.get(&j);
            let t = edited.copied().unwrap_or(p.transform);
            let s = &self.solids[self.origin_solid(p.solid)];
            if s.vertices.is_empty() || s.indices.is_empty() {
                continue;
            }
            let (lo, hi) = world_box(&t, s.bbox_min, s.bbox_max);
            if !(lo.is_finite() && hi.is_finite()) {
                continue;
            }
            let k = ix.items.len() as u32;
            ix.items.push((j as u32, t, lo, hi));
            for cx in cell(lo.x)..=cell(hi.x) {
                for cy in cell(lo.y)..=cell(hi.y) {
                    ix.cells.entry((cx, cy)).or_default().push(k);
                }
            }
        }
        let ix = Arc::new(ix);
        self.map_overlay.looks.ambient_index = Some(ix.clone());
        ix
    }

    /// The baked light of the original scenery around `at` (red, green, blue, 0–255 as the vertex colours hold
    /// it): the area-weighted mean colour of every opaque triangle within `radius`, each at its point nearest to
    /// `at`, weighted by `(1 − (d / radius)²)²`, those far off the median level left out ([`trimmed_mean`]);
    /// the placements of solid `skip` left out. None where there is (almost) nothing.
    pub fn baked_light_at(&mut self, at: Vec3, radius: f32, skip: Option<usize>) -> Option<[f32; 3]> {
        let ix = self.ambient_index();
        let (lo, hi) = (at - Vec3::splat(radius), at + Vec3::splat(radius));
        let mut seen: Vec<u32> = Vec::new();
        for cx in cell(lo.x)..=cell(hi.x) {
            for cy in cell(lo.y)..=cell(hi.y) {
                if let Some(v) = ix.cells.get(&(cx, cy)) {
                    seen.extend_from_slice(v);
                }
            }
        }
        seen.sort_unstable();
        seen.dedup();
        let mut samples: Vec<(f32, Vec3, f32)> = Vec::new();
        let r2 = radius * radius;
        for k in seen {
            let (j, t, blo, bhi) = &ix.items[k as usize];
            let solid = self.origin_solid(self.placements[*j as usize].solid);
            if skip == Some(solid) || at.clamp(*blo, *bhi).distance_squared(at) > r2 {
                continue;
            }
            let s = &self.solids[solid];
            // In the model's own space (placements are turns and moves, possibly mirrored: distances keep).
            let local = t.inverse().transform_point3(at);
            let (smin, smax) = (Vec3::from_array(s.bbox_min), Vec3::from_array(s.bbox_max));
            if smin.cmple(smax).all() && local.clamp(smin, smax).distance_squared(local) > r2 {
                continue;
            }
            for m in &s.materials {
                let opaque = s
                    .textures
                    .get(m.texture_slot as usize)
                    .and_then(|h| self.textures.get(h))
                    .is_none_or(|tx| tx.blend == Blend::None);
                if !opaque {
                    continue;
                }
                let end = (m.first_index + m.index_count).min(s.indices.len() as u32) as usize;
                let range = &s.indices[(m.first_index as usize).min(end)..end];
                for tri in range.chunks_exact(3) {
                    let v = |i: u16| s.vertices.get(i as usize);
                    let (Some(a), Some(b), Some(c)) = (v(tri[0]), v(tri[1]), v(tri[2])) else { continue };
                    let (pa, pb, pc) =
                        (Vec3::from_array(a.position), Vec3::from_array(b.position), Vec3::from_array(c.position));
                    let area = 0.5 * (pb - pa).cross(pc - pa).length();
                    if !(area > 1e-6) {
                        continue;
                    }
                    let w3 = nearest_on_triangle(local, pa, pb, pc);
                    let q = pa * w3[0] + pb * w3[1] + pc * w3[2];
                    let d2 = q.distance_squared(local);
                    if d2 >= r2 {
                        continue;
                    }
                    let f = 1.0 - d2 / r2;
                    let w = area.min(MAX_AREA) * f * f;
                    let colour = rgb(a.color) * w3[0] + rgb(b.color) * w3[1] + rgb(c.color) * w3[2];
                    samples.push((colour.dot(Vec3::new(0.299, 0.587, 0.114)), colour, w));
                }
            }
        }
        trimmed_mean(&mut samples)
    }

    /// The middle of placement `i`'s model where it stands now, and the radius its light is taken from.
    fn light_spot(&self, i: usize, t: &Mat4) -> (Vec3, f32) {
        let s = &self.solids[self.origin_solid(self.placements[i].solid)];
        let mid = (Vec3::from_array(s.bbox_min) + Vec3::from_array(s.bbox_max)) * 0.5;
        let mid = if mid.is_finite() { mid } else { Vec3::ZERO };
        (t.transform_point3(mid), radius_of(s.bbox_min, s.bbox_max))
    }

    /// The light of added or moved placement `i` (None for any other, or where its new place or its model's
    /// place has no neighbours): its model's colours were made for the light around where the original stood
    /// (a moved one), or around the original placements of its model nearest to it (an added one; its model's
    /// own mean colour when the region never places it).
    pub fn neighbour_light(&mut self, i: usize) -> Option<PropLight> {
        let p = self.placements.get(i)?.clone();
        if p.flags & HIDDEN_FLAG != 0 {
            return None;
        }
        let n = self.originals_end();
        let solid = self.origin_solid(p.solid);
        let (here_at, radius) = self.light_spot(i, &p.transform);
        let made_for = if i < n {
            let was = *self.map_overlay.original_transform.get(&i)?;
            if was == p.transform {
                return None;
            }
            let (at, _) = self.light_spot(i, &was);
            self.cached_light(at, radius, Some(solid))?
        } else {
            if !self.map_overlay.added.contains_key(&i) {
                return None;
            }
            self.model_light(solid, here_at, radius)?
        };
        // The model's own placements are never its neighbours (a copy beside its original is lit as the original).
        let here = self.cached_light(here_at, radius, Some(solid))?;
        // Over the bound the three channels are scaled down together, so the light keeps its colour (a sodium
        // lamp's orange).
        let raw: [f32; 3] = std::array::from_fn(|c| here[c].max(FLOOR) / made_for[c].max(FLOOR));
        let over = (raw.iter().copied().fold(0.0f32, f32::max) / TINT_MAX).max(1.0);
        let tint = raw.map(|t| ((t / over).clamp(TINT_MIN, TINT_MAX) * STEP).round() / STEP);
        Some(PropLight { here, made_for, tint })
    }

    /// [`World::baked_light_at`], kept for the world's life (the originals as loaded do not change).
    fn cached_light(&mut self, at: Vec3, radius: f32, skip: Option<usize>) -> Option<[f32; 3]> {
        let key = (at.to_array().map(f32::to_bits), radius.to_bits(), skip.unwrap_or(usize::MAX));
        if let Some(l) = self.map_overlay.looks.light_cache.get(&key) {
            return *l;
        }
        let l = self.baked_light_at(at, radius, skip);
        self.map_overlay.looks.light_cache.insert(key, l);
        l
    }

    /// The light solid `s`'s colours were made for, seen from `near`: the mean light around the (up to
    /// [`REFERENCES`]) original placements of it nearest to `near`, each left out of its own; the model's own
    /// area-weighted mean colour when the region places it nowhere. The model's placements are left out of the
    /// light.
    fn model_light(&mut self, s: usize, near: Vec3, radius: f32) -> Option<[f32; 3]> {
        let n = self.originals_end();
        let mut refs: Vec<(f32, usize, Mat4)> = (0..n)
            .filter_map(|j| {
                let p = &self.placements[j];
                if self.origin_solid(p.solid) != s {
                    return None;
                }
                let edited = self.map_overlay.original_transform.get(&j);
                if p.flags & HIDDEN_FLAG != 0 && edited.is_none() {
                    return None;
                }
                let t = edited.copied().unwrap_or(p.transform);
                Some((t.w_axis.truncate().distance_squared(near), j, t))
            })
            .collect();
        refs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        refs.truncate(REFERENCES);
        if refs.is_empty() {
            return self.own_light(s);
        }
        let (mut sum, mut k) = (Vec3::ZERO, 0);
        for (_, j, t) in refs {
            let (at, _) = self.light_spot(j, &t);
            if let Some(l) = self.cached_light(at, radius, Some(s)) {
                sum += Vec3::from_array(l);
                k += 1;
            }
        }
        if k == 0 {
            return self.own_light(s);
        }
        Some((sum / k as f32).to_array())
    }

    /// The area-weighted mean colour of solid `s`'s opaque triangles.
    fn own_light(&self, s: usize) -> Option<[f32; 3]> {
        let s = &self.solids[s];
        let (mut sum, mut weight) = (Vec3::ZERO, 0.0f32);
        for m in &s.materials {
            let end = (m.first_index + m.index_count).min(s.indices.len() as u32) as usize;
            for tri in s.indices[(m.first_index as usize).min(end)..end].chunks_exact(3) {
                let v = |i: u16| s.vertices.get(i as usize);
                let (Some(a), Some(b), Some(c)) = (v(tri[0]), v(tri[1]), v(tri[2])) else { continue };
                let (pa, pb, pc) =
                    (Vec3::from_array(a.position), Vec3::from_array(b.position), Vec3::from_array(c.position));
                let area = 0.5 * (pb - pa).cross(pc - pa).length();
                if area > 1e-6 {
                    sum += area * (rgb(a.color) + rgb(b.color) + rgb(c.color)) / 3.0;
                    weight += area;
                }
            }
        }
        (weight > 0.0).then(|| (sum / weight).to_array())
    }

    /// The tints of every added and moved placement that gets one (placement, tint), in placement order.
    #[allow(clippy::disallowed_methods, reason = "the keys are sorted and deduplicated right after")]
    pub fn neighbour_tints(&mut self) -> Vec<(usize, [f32; 3])> {
        let _t = ob_core::prof::span("World: light of added and moved props");
        let mut todo: Vec<usize> = self.map_overlay.added.keys().copied().collect();
        todo.extend(self.map_overlay.original_transform.keys().copied());
        todo.sort_unstable();
        todo.dedup();
        todo.into_iter()
            .filter_map(|i| self.neighbour_light(i).filter(|l| l.tint != [1.0; 3]).map(|l| (i, l.tint)))
            .collect()
    }
}

#[cfg(test)]
pub(in crate::world) mod tests {
    use super::*;
    use glam::Mat3;
    use ob_formats::formats::hash::bin_hash;
    use ob_formats::formats::solid_data::{Material, Vertex};
    use ob_map::tools::map::format::{MapMod, PropEdit};

    pub(in crate::world) const REGION: &str = "L4RA";

    /// A solid of `quads` (each four corners, one grey level `grey` on every vertex), no texture.
    pub(in crate::world) fn solid(name: &str, quads: &[[[f32; 3]; 4]], grey: u8) -> Solid {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for q in quads {
            let b = vertices.len() as u16;
            vertices.extend(q.iter().map(|&position| Vertex {
                position,
                color: [grey, grey, grey, 255],
                uv: [0.0, 0.0],
            }));
            indices.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
        }
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in &vertices {
            for c in 0..3 {
                lo[c] = lo[c].min(v.position[c]);
                hi[c] = hi[c].max(v.position[c]);
            }
        }
        Solid {
            name: name.into(),
            hash: bin_hash(name),
            bbox_min: lo,
            bbox_max: hi,
            textures: Vec::new(),
            materials: vec![Material {
                texture_slot: 0,
                light_material: 0xFF,
                first_index: 0,
                index_count: indices.len() as u32,
                flags: 0,
            }],
            vertices,
            normals: Vec::new(),
            light_materials: Vec::new(),
            indices,
            mesh_flags: 0,
            markers: Vec::new(),
            light_markers: Vec::new(),
        }
    }

    pub(in crate::world) fn ground(x: f32) -> [[f32; 3]; 4] {
        [[x - 15.0, -15.0, 0.0], [x + 15.0, -15.0, 0.0], [x + 15.0, 15.0, 0.0], [x - 15.0, 15.0, 0.0]]
    }

    /// A dark street (grey 40) around x = 0 with a post (grey 80) on it, a brighter one (grey 70) around x = 100.
    pub(in crate::world) fn world() -> World {
        let mut w = World::flat(400.0);
        let post = [[-0.2, 0.0, 0.0], [0.2, 0.0, 0.0], [0.2, 0.0, 4.0], [-0.2, 0.0, 4.0]];
        w.solids = vec![
            solid("DARK_STREET", &[ground(0.0)], 40),
            solid("LIT_STREET", &[ground(100.0)], 70),
            solid("XO_POST", &[post], 80),
        ];
        w.solid_by_hash = w.solids.iter().enumerate().map(|(i, s)| (s.hash, i)).collect();
        let place = |solid, t: Mat4| Placement {
            solid,
            low_solid: None,
            mid_solid: None,
            transform: t,
            section: 618,
            flags: 0,
            cull_radius: 20.0,
        };
        w.placements = vec![
            place(0, Mat4::IDENTITY),
            place(1, Mat4::IDENTITY),
            place(2, Mat4::from_translation(Vec3::new(0.0, 0.0, 0.0))),
        ];
        w
    }

    fn apply(w: &mut World, props: Vec<PropEdit>) {
        let m = MapMod { name: "m".into(), props, ..Default::default() };
        w.apply_map_mods(REGION, &[("pack".to_string(), m)]);
    }

    fn post_move(w: &World, to: Vec3) -> PropEdit {
        let target = w.placement_ref(REGION, 2).unwrap();
        PropEdit::Move { target, position: to, rotation: Mat3::IDENTITY }
    }

    fn greys(w: &World, i: usize) -> Vec<u8> {
        w.solids[w.placements[i].solid].vertices.iter().map(|v| v.color[2]).collect()
    }

    #[test]
    fn the_light_around_a_place_is_the_neighbouring_scenery_colour() {
        let mut w = world();
        let at = |w: &mut World, x: f32| w.baked_light_at(Vec3::new(x, 0.0, 2.0), 8.0, Some(2)).map(|c| c[0].round());
        // (The post's solid, 2, left out.)
        assert_eq!(at(&mut w, 0.0), Some(40.0));
        assert_eq!(at(&mut w, 100.0), Some(70.0));
        assert_eq!(at(&mut w, 50.0), None, "nothing within reach");
        // The post itself counts when not left out: lighter than the street alone.
        assert!(w.baked_light_at(Vec3::new(0.0, 0.0, 2.0), 8.0, None).unwrap()[0] > 40.5);
    }

    #[test]
    fn a_sign_painted_near_white_beside_the_place_is_not_its_light() {
        let mut w = world();
        let sign = [[2.0, 1.0, 1.0], [4.0, 1.0, 1.0], [4.0, 1.0, 3.0], [2.0, 1.0, 3.0]];
        w.solids.push(solid("XS_NEON_SIGN", &[sign], 250));
        let place = Placement { solid: 3, ..w.placements[2].clone() };
        w.placements.push(Placement { transform: Mat4::IDENTITY, ..place });
        let l = w.baked_light_at(Vec3::new(0.0, 0.0, 2.0), 8.0, Some(2)).unwrap();
        assert_eq!(l[0].round(), 40.0, "the street's light, the sign left out as far off the median");
    }

    #[test]
    fn a_prop_moved_into_brighter_light_is_lit_as_its_new_neighbours_and_the_originals_stay_as_baked() {
        let mut w = world();
        let colours = |w: &World| {
            w.solids[..3].iter().map(|s| s.vertices.iter().map(|v| v.color).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        let before = colours(&w);
        let e = post_move(&w, Vec3::new(100.0, 0.0, 0.0));
        apply(&mut w, vec![e]);
        assert_eq!(w.map_overlay.looks.lit, 1);
        // 70 / 40 = 1.75: the post's 80 becomes 140.
        assert!(w.has_look(2));
        assert_eq!(greys(&w, 2), [140; 4]);
        assert_eq!(colours(&w), before, "the original models are not re-baked");
        assert_eq!(greys(&w, 0), [40; 4]);
    }

    #[test]
    fn an_added_copy_takes_its_neighbours_light_relative_to_where_its_model_stands() {
        let mut w = world();
        let add = |x: f32| PropEdit::Add {
            id: format!("a{x}"),
            region: REGION.into(),
            solid: "XO_POST".into(),
            position: Vec3::new(x, 3.0, 0.0),
            rotation: Mat3::IDENTITY,
            section: None,
        };
        apply(&mut w, vec![add(100.0), add(1.0)]);
        let (lit, near) = (3, 4);
        assert_eq!(greys(&w, lit), [140; 4], "on the brighter street");
        assert!(!w.has_look(near), "beside the original: the same light, no copy");
        assert_eq!(w.map_overlay.looks.copies(), 1);
    }

    #[test]
    fn a_small_move_keeps_the_look_and_the_tint_is_at_most_four() {
        let mut w = world();
        let e = post_move(&w, Vec3::new(0.05, 0.0, 0.0));
        apply(&mut w, vec![e]);
        assert!(!w.has_look(2) && w.map_overlay.looks.copies() == 0);
        let mut w = world();
        w.solids[1] = solid("LIT_STREET", &[ground(100.0)], 250);
        w.solids[2].vertices.iter_mut().for_each(|v| v.color = [30, 30, 30, 255]);
        let e = post_move(&w, Vec3::new(100.0, 0.0, 0.0));
        apply(&mut w, vec![e]);
        assert_eq!(greys(&w, 2), [120; 4], "30 x 4 at most (250 / 40 would be 6.25)");
    }

    #[test]
    fn a_tint_over_the_bound_keeps_the_lights_colour() {
        let mut w = world();
        // An orange pool: red 250, green 125, blue 40 (bytes B, G, R) against the dark street's 40.
        w.solids[1].vertices.iter_mut().for_each(|v| v.color = [40, 125, 250, 255]);
        w.solids[2].vertices.iter_mut().for_each(|v| v.color = [30, 30, 30, 255]);
        let e = post_move(&w, Vec3::new(100.0, 0.0, 0.0));
        apply(&mut w, vec![e]);
        let c = w.solids[w.placements[2].solid].vertices[0].color;
        // 6.25, 3.125, 1 scaled by 4 / 6.25 together: 4, 2, 0.64.
        assert_eq!((c[2], c[1], c[0]), (120, 60, 19));
    }

    #[test]
    fn a_tint_of_the_mods_own_multiplies_with_the_neighbours_light() {
        let mut w = world();
        let target = w.placement_ref(REGION, 2).unwrap();
        let m = MapMod {
            name: "m".into(),
            props: vec![post_move(&w, Vec3::new(100.0, 0.0, 0.0))],
            looks: vec![crate::tools::map::PropLook {
                region: REGION.into(),
                key: ob_map::tools::map::ops::PropKey::Original(target),
                swaps: Vec::new(),
                tint: Some([0.5, 1.0, 1.0]),
            }],
            ..Default::default()
        };
        w.apply_map_mods(REGION, &[("pack".to_string(), m)]);
        let c = w.solids[w.placements[2].solid].vertices[0].color;
        assert_eq!((c[2], c[1], c[0]), (70, 140, 140), "red x 0.5 x 1.75, green and blue x 1.75");
    }

    #[test]
    fn a_mod_without_moves_or_adds_makes_no_copy() {
        let mut w = world();
        let target = w.placement_ref(REGION, 2).unwrap();
        apply(&mut w, vec![PropEdit::Delete { target }]);
        assert_eq!(w.map_overlay.looks.copies(), 0);
        assert_eq!(w.map_overlay.looks.lit, 0);
        assert_eq!(w.solids.len(), 3);
    }
}
