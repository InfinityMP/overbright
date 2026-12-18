//! Texture swaps and tints of single props (`PropLook`, docs/modding/map-editor.md "Texture swap and tint").
//!
//! A look is made with the world's own materials: the placement is pointed at a copy of its model (and of its
//! lower LODs) whose texture list names the swapped textures and whose baked vertex colours are multiplied by the
//! tint. Both are what the world shader already reads, so the renderer has nothing new to draw; props with the
//! same look share one copy, and the copies stand after the original solids, so nothing that names a solid by its
//! index changes. A world without looks has no copy and is as it was.

use std::collections::HashMap;

use super::*;
use ob_formats::formats::hash::bin_hash;
use ob_map::tools::map::ops::PropKey;
use crate::tools::map::PropLook;

/// What the looks made on one world (`Applied::looks`).
#[derive(Clone, Debug, Default)]
pub struct LooksApplied {
    /// The number of solids the world had before the first copy.
    base_solids: Option<usize>,
    /// The solid each copy was made from (copy `base_solids + k` of `origin[k]`).
    origin: Vec<usize>,
    /// The copies made, by (solid, swaps as hashes, tint bits).
    made: HashMap<(usize, Vec<(u32, u32)>, Option<[u32; 3]>, Option<usize>), usize>,
    /// How many placements have a look now.
    pub placements: usize,
    /// The looks left out, one by one (the mod folder, the prop's key, why): the install is not the one the mod
    /// was made for, or a swap would change the model's edges. Made again by every [`World::apply_looks`].
    pub skipped: Vec<(String, String, String)>,
    /// How many added and moved props took a tint from their neighbours' light (`super::ambient`).
    pub lit: usize,
    /// How many added and moved props took the pool of a placed lamp (`super::lamps`).
    pub pooled: usize,
    /// The lamps the mods place on this world (`World::apply_lamps`; kept across [`World::strip_looks`]).
    pub(super) lamps: Vec<crate::tools::map::PlacedLamp>,
    /// The light packs that hold lamp records and how many lights each had before them (index, count).
    pub(super) lamp_packs: Vec<(usize, usize)>,
    /// The original placements by place, for the neighbours' light (built once a world).
    pub(super) ambient_index: Option<std::sync::Arc<super::ambient::AmbientIndex>>,
    /// The neighbours' light found so far, by (place, radius, placement left out).
    pub(super) light_cache: HashMap<([u32; 3], u32, usize), Option<[f32; 3]>>,
}

impl LooksApplied {
    /// How many copies of models the world holds for looks.
    pub fn copies(&self) -> usize {
        self.origin.len()
    }
}

/// What [`World::look_state`] returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookState {
    placements: Vec<(usize, usize, Option<usize>, Option<usize>)>,
    solids: usize,
    copies: u64,
}

/// What a texture must match for a swap to keep the model's edges and blending: the cut-out and the blend mode.
fn edge_class(t: &Texture) -> (bool, ob_formats::formats::texture_data::Blend) {
    (t.alpha_test, t.blend)
}

impl World {
    /// The region's texture of this name.
    #[allow(clippy::disallowed_methods, reason = "min over every match: order-free")]
    pub fn texture_named(&self, name: &str) -> Option<&Texture> {
        self.textures.get(&bin_hash(name)).filter(|t| t.name == name).or_else(|| self.textures.iter().filter(|(_, t)| t.name == name).min_by_key(|(h, _)| **h).map(|(_, t)| t))
    }

    /// The name of the texture with hash `h` when the region has it.
    fn texture_name(&self, h: u32) -> Option<&str> {
        self.textures.get(&h).map(|t| t.name.as_str())
    }

    /// The textures the model of placement `i` draws with, by name (those the region has): what a swap can name.
    pub fn look_surfaces(&self, i: usize) -> Vec<String> {
        let Some(p) = self.placements.get(i) else { return Vec::new() };
        let s = &self.solids[self.origin_solid(p.solid)];
        let mut names: Vec<String> = Vec::new();
        for &h in &s.textures {
            if let Some(n) = self.texture_name(h)
                && !names.iter().any(|x| x == n)
            {
                names.push(n.to_string());
            }
        }
        names
    }

    /// The region's textures that can stand where `from` is on a prop without changing its edges (the same
    /// cut-out and blend), sorted by name, `from` itself left out. All of the region's textures when `from`
    /// is not one of them.
    #[allow(clippy::disallowed_methods, reason = "sorted right after")]
    pub fn swap_choices(&self, from: &str) -> Vec<String> {
        let class = self.texture_named(from).map(edge_class);
        let mut v: Vec<String> = self
            .textures
            .values()
            .filter(|t| t.name != from && !t.name.is_empty() && class.is_none_or(|c| edge_class(t) == c))
            .map(|t| t.name.clone())
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// Why texture `to` cannot go where placement `i`'s model has `from` (None: it can).
    pub fn check_swap(&self, i: usize, from: &str, to: &str) -> Result<(), String> {
        if !self.look_surfaces(i).iter().any(|n| n == from) {
            return Err(format!("this model has no texture {from}"));
        }
        if from == to {
            return Ok(());
        }
        let Some(t) = self.texture_named(to) else { return Err(format!("the region has no texture {to}")) };
        match self.texture_named(from).map(edge_class) {
            Some(c) if c != edge_class(t) => {
                Err(format!("{to} would change the edges of this model (it cuts out or blends differently from {from})"))
            }
            _ => Ok(()),
        }
    }

    /// The solid a placement's solid index stands for before looks.
    pub(super) fn origin_solid(&self, s: usize) -> usize {
        match self.map_overlay.looks.base_solids {
            Some(b) if s >= b => self.map_overlay.looks.origin.get(s - b).copied().unwrap_or(s),
            _ => s,
        }
    }

    /// The solid placement `i` has before its look (its model).
    pub fn plain_solid(&self, i: usize) -> Option<usize> {
        self.placements.get(i).map(|p| self.origin_solid(p.solid))
    }

    /// How many other visible placements use the same model as placement `i` (before any look: a copy made for a
    /// texture swap, a tint, a neighbour's light or a lamp's pool counts as its original). The map editor warns
    /// about it: the light of an added or moved prop is made on a model copy of its own, so it never reaches them.
    pub fn model_sharers(&self, i: usize) -> usize {
        let Some(m) = self.plain_solid(i) else { return 0 };
        self.placements
            .iter()
            .enumerate()
            .filter(|(j, p)| *j != i && p.flags & super::HIDDEN_FLAG == 0 && self.origin_solid(p.solid) == m)
            .count()
    }

    /// Whether placement `i` has a look now.
    pub fn has_look(&self, i: usize) -> bool {
        self.placements.get(i).is_some_and(|p| self.origin_solid(p.solid) != p.solid)
    }

    /// What the looks make the world draw: the placements with a look and their models, and what the copies hold
    /// (their textures and colours). Two states are equal when a renderer built from one draws what one built from
    /// the other draws.
    pub fn look_state(&self) -> LookState {
        use std::hash::{Hash, Hasher};
        let base = self.map_overlay.looks.base_solids.unwrap_or(usize::MAX);
        let placements = self
            .placements
            .iter()
            .enumerate()
            .filter(|(_, p)| p.solid >= base || p.low_solid.is_some_and(|s| s >= base) || p.mid_solid.is_some_and(|s| s >= base))
            .map(|(i, p)| (i, p.solid, p.low_solid, p.mid_solid))
            .collect();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for s in self.solids.iter().skip(self.map_overlay.looks.base_solids.unwrap_or(self.solids.len())) {
            s.textures.hash(&mut h);
            s.vertices.iter().for_each(|v| v.color.hash(&mut h));
        }
        self.lamp_signature().hash(&mut h);
        LookState { placements, solids: self.solids.len(), copies: h.finish() }
    }

    /// Take every look off: the placements go back to their models and the copies go.
    pub fn strip_looks(&mut self) {
        let Some(base) = self.map_overlay.looks.base_solids.take() else { return };
        let origin = std::mem::take(&mut self.map_overlay.looks.origin);
        let back = |s: usize| if s >= base { origin.get(s - base).copied().unwrap_or(s) } else { s };
        for p in &mut self.placements {
            p.solid = back(p.solid);
            p.low_solid = p.low_solid.map(back);
            p.mid_solid = p.mid_solid.map(back);
        }
        self.solids.truncate(base);
        self.map_overlay.looks.made.clear();
        self.map_overlay.looks.placements = 0;
        self.map_overlay.looks.lit = 0;
        self.map_overlay.looks.pooled = 0;
        self.map_overlay.looks.skipped.clear();
        self.light_placements = Default::default();
        self.light_by_section = Default::default();
    }

    /// The copy of solid `s` with `swaps` (hash → hash) and `tint` made (or the one made before).
    ///
    /// `pool`: the placement whose place the copy gets the placed lamps' light for, per corner (a copy of its own).
    fn look_copy(&mut self, s: usize, swaps: &[(u32, u32)], tint: Option<[f32; 3]>, pool: Option<usize>) -> usize {
        let key = (s, swaps.to_vec(), tint.map(|t| t.map(f32::to_bits)), pool);
        if let Some(&c) = self.map_overlay.looks.made.get(&key) {
            return c;
        }
        let looks = &mut self.map_overlay.looks;
        let base = *looks.base_solids.get_or_insert(self.solids.len());
        let mut c = self.solids[s].clone();
        for h in &mut c.textures {
            if let Some(&(_, to)) = swaps.iter().find(|(from, _)| from == h) {
                *h = to;
            }
        }
        if let Some(t) = tint {
            // The vertex colour is D3DCOLOR bytes B, G, R, A: the tint multiplies the colour, never the alpha.
            let by = |v: u8, f: f32| (v as f32 * f).round().clamp(0.0, 255.0) as u8;
            for v in &mut c.vertices {
                let [b, g, r, a] = v.color;
                v.color = [by(b, t[2]), by(g, t[1]), by(r, t[0]), a];
            }
        }
        if let Some(i) = pool {
            let t = self.placements[i].transform;
            let lamps = &self.map_overlay.looks.lamps;
            for v in &mut c.vertices {
                let add = super::lamps::pool_at(lamps, t.transform_point3(glam::Vec3::from_array(v.position)));
                if add != [0.0; 3] {
                    v.color = super::lamps::lit_colour(v.color, add);
                }
            }
        }
        let at = self.solids.len();
        self.solids.push(c);
        let looks = &mut self.map_overlay.looks;
        debug_assert_eq!(at - base, looks.origin.len());
        looks.origin.push(s);
        looks.made.insert(key, at);
        at
    }

    /// Make the looks of `mods` (folder, look) for `region` on the placements they name, after the edits that
    /// move, hide and add placements, and give every added and moved prop the light of its neighbours
    /// ([`World::neighbour_tints`], multiplied with its own tint). A look naming a placement or a texture this
    /// install has not, or a swap that would change the model's edges, is left out and listed in
    /// `map_overlay.skipped`. Looks already on the world are taken off first.
    pub fn apply_looks(&mut self, region: &str, mods: &[(&str, &PropLook)]) -> bool {
        let had = self.map_overlay.looks.base_solids.is_some();
        self.strip_looks();
        let todo: Vec<&(&str, &PropLook)> = mods.iter().filter(|(_, l)| l.region.eq_ignore_ascii_case(region) && !l.is_plain()).collect();
        let lit = if self.map_overlay.added.is_empty() && self.map_overlay.original_transform.is_empty() {
            Vec::new()
        } else {
            self.neighbour_tints()
        };
        let pooled = self.lamp_lit_placements();
        if todo.is_empty() && lit.is_empty() && pooled.is_empty() {
            return had;
        }
        // Each prop's swaps and tint, in placement order (a later look of one prop replaces an earlier one).
        let mut want: std::collections::BTreeMap<usize, (Vec<(u32, u32)>, Option<[f32; 3]>)> = Default::default();
        let mut skipped: Vec<(String, String, String)> = Vec::new();
        for (folder, l) in todo {
            let (i, key) = match &l.key {
                PropKey::Original(r) => (self.find_placement(r), crate::mod_packs::placement_key(r)),
                PropKey::Added(id) => (self.map_overlay.placement_of_add(folder, id), crate::mod_packs::added_key(&l.region, folder, id)),
            };
            let Some(i) = i else {
                skipped.push((folder.to_string(), key, "this install has no such prop, so its look is left out".to_string()));
                continue;
            };
            let mut pairs: Vec<(u32, u32)> = Vec::new();
            let mut why = None;
            for w in &l.swaps {
                match self.check_swap(i, &w.from, &w.to) {
                    Err(e) => {
                        why = Some(e);
                        break;
                    }
                    Ok(()) if w.from == w.to => {}
                    Ok(()) => {
                        let from = self.look_surface_hash(i, &w.from);
                        let to = self.texture_named(&w.to).map(|t| t.hash);
                        if let (Some(f), Some(t)) = (from, to) {
                            pairs.push((f, t));
                        }
                    }
                }
            }
            if let Some(e) = why {
                skipped.push((folder.to_string(), key, format!("{e}, so its look is left out")));
                continue;
            }
            pairs.sort_unstable();
            let tint = l.tint.filter(|t| *t != [1.0; 3]);
            want.insert(i, (pairs, tint));
        }
        let lit_count = lit.len();
        for &i in &pooled {
            want.entry(i).or_default();
        }
        for (i, light) in lit {
            let (_, tint) = want.entry(i).or_default();
            let own = tint.unwrap_or([1.0; 3]);
            *tint = Some(std::array::from_fn(|c| own[c] * light[c]));
        }
        let mut placed = 0;
        for (i, (pairs, tint)) in want {
            let tint = tint.filter(|t| *t != [1.0; 3]);
            let pool = pooled.binary_search(&i).is_ok().then_some(i);
            if pairs.is_empty() && tint.is_none() && pool.is_none() {
                continue;
            }
            let p = self.placements[i].clone();
            let solid = self.look_copy(p.solid, &pairs, tint, pool);
            let low = p.low_solid.map(|s| self.look_copy(s, &pairs, tint, pool));
            let mid = p.mid_solid.map(|s| self.look_copy(s, &pairs, tint, pool));
            let q = &mut self.placements[i];
            (q.solid, q.low_solid, q.mid_solid) = (solid, low, mid);
            self.changed.push(i);
            placed += 1;
        }
        self.map_overlay.looks.placements = placed;
        self.map_overlay.looks.lit = lit_count;
        self.map_overlay.looks.pooled = pooled.len();
        for (pack, key, why) in &skipped {
            log::warn!("map mods: {pack}: look of {key} skipped: {why}");
        }
        self.map_overlay.looks.skipped = skipped;
        self.light_placements = Default::default();
        self.light_by_section = Default::default();
        if placed > 0 {
            log::info!(
                "map mods on {region}: {placed} prop(s) with a texture swap, a tint or their neighbours' light ({lit_count} lit by their neighbours, {} by placed lamps), {} model copies",
                pooled.len(),
                self.map_overlay.looks.copies()
            );
        }
        true
    }

    /// The hash of the texture named `name` among those placement `i`'s model draws with.
    fn look_surface_hash(&self, i: usize, name: &str) -> Option<u32> {
        let s = &self.solids[self.plain_solid(i)?];
        s.textures.iter().copied().find(|&h| self.texture_name(h) == Some(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_formats::formats::solid_data::{Material, Vertex};
    use ob_formats::formats::texture_data::{Blend, PixelFormat, Scroll};
    use crate::tools::map::TextureSwap;
    use ob_map::tools::map::format::PropRef;
    use glam::{Mat4, Vec3};

    const REGION: &str = "L4RA";

    fn texture(name: &str, alpha_test: bool, blend: Blend) -> Texture {
        Texture {
            name: name.into(),
            hash: bin_hash(name),
            width: 4,
            height: 4,
            format: PixelFormat::Rgba8,
            mip_count: 1,
            data: vec![200u8; 64].into(),
            palette: vec![],
            alpha_test,
            blend,
            rendering_order: 0,
            late_buckets: false,
            scroll: Scroll::default(),
        }
    }

    /// Two cones and a barrel on a flat floor: the cone draws with WALL_A and EDGE_A (a cut-out), the region also
    /// has WALL_B (plain) and EDGE_B (a cut-out) and GLOW_B (blended).
    fn world() -> World {
        let mut w = World::flat(100.0);
        let solid = |name: &str, textures: &[&str]| Solid {
            name: name.into(),
            hash: bin_hash(name),
            bbox_min: [-0.5, -0.5, 0.0],
            bbox_max: [0.5, 0.5, 1.0],
            textures: textures.iter().map(|t| bin_hash(t)).collect(),
            vertices: (0..3).map(|k| Vertex { position: [k as f32, 0.0, 0.0], color: [100, 200, 50, 255 - k], uv: [0.25 * k as f32, 0.5] }).collect(),
            normals: Vec::new(),
            light_materials: Vec::new(),
            indices: vec![0, 1, 2],
            materials: vec![Material { texture_slot: 0, light_material: 0xFF, first_index: 0, index_count: 3, flags: 0 }],
            mesh_flags: 0,
            markers: Vec::new(),
            light_markers: Vec::new(),
        };
        w.solids = vec![solid("XC_CONE_01", &["WALL_A", "EDGE_A"]), solid("XC_BARREL_01", &["WALL_A"])];
        for t in [
            texture("WALL_A", false, Blend::None),
            texture("WALL_B", false, Blend::None),
            texture("EDGE_A", true, Blend::None),
            texture("EDGE_B", true, Blend::None),
            texture("GLOW_B", false, Blend::Additive),
        ] {
            w.textures.insert(t.hash, t);
        }
        let place = |solid, at: Vec3| Placement {
            solid,
            low_solid: None,
            mid_solid: None,
            transform: Mat4::from_translation(at),
            section: 618,
            flags: 0,
            cull_radius: 5.0,
        };
        w.placements = vec![place(0, Vec3::new(10.0, 0.0, 0.0)), place(0, Vec3::new(10.0, 0.0, 0.0)), place(1, Vec3::new(30.0, 0.0, 0.0))];
        w
    }

    fn at(x: f32, nth: u32, solid: &str) -> PropKey {
        PropKey::Original(PropRef { region: REGION.into(), section: 618, solid: solid.into(), at: Vec3::new(x, 0.0, 0.0), nth })
    }

    fn look(key: PropKey, swaps: &[(&str, &str)], tint: Option<[f32; 3]>) -> PropLook {
        PropLook {
            region: REGION.into(),
            key,
            swaps: swaps.iter().map(|(a, b)| TextureSwap { from: (*a).into(), to: (*b).into() }).collect(),
            tint,
        }
    }

    fn apply(w: &mut World, looks: &[PropLook]) {
        let v: Vec<(&str, &PropLook)> = looks.iter().map(|l| ("pack", l)).collect();
        w.apply_looks(REGION, &v);
    }

    #[test]
    fn a_look_changes_one_prop_and_taking_it_off_restores_the_world() {
        let mut w = world();
        let before: Vec<_> = w.placements.iter().map(|p| (p.solid, p.low_solid, p.mid_solid)).collect();
        let name_before = w.placement_ref(REGION, 1).unwrap();
        apply(&mut w, &[look(at(10.0, 1, "XC_CONE_01"), &[("WALL_A", "WALL_B")], Some([1.0, 0.5, 0.0]))]);
        // The second of the two cones at one place has a copy of the model; the first and the barrel are as they were.
        assert_eq!((w.placements[0].solid, w.placements[2].solid), (0, 1));
        let copy = w.placements[1].solid;
        assert_eq!(copy, 2, "the copy stands after the original solids");
        let c = &w.solids[copy];
        assert_eq!(c.name, "XC_CONE_01", "the copy keeps the model's name");
        assert_eq!(c.textures, vec![bin_hash("WALL_B"), bin_hash("EDGE_A")], "only the named texture is swapped");
        assert_eq!(c.indices, w.solids[0].indices);
        assert_eq!(c.vertices[0].uv, w.solids[0].vertices[0].uv, "the mapping is not touched");
        // The colours are multiplied (bytes are B, G, R, A); the alpha stays.
        assert_eq!(c.vertices[0].color, [0, 100, 50, 255], "B x 0, G x 0.5, R x 1");
        assert_eq!(c.vertices[2].color[3], w.solids[0].vertices[2].color[3]);
        assert_eq!(w.solids[0].textures, vec![bin_hash("WALL_A"), bin_hash("EDGE_A")], "the original model is as it was");
        // The prop keeps its name in the mod, and the look is found again.
        assert_eq!(w.placement_ref(REGION, 1).unwrap(), name_before);
        assert!(w.has_look(1) && !w.has_look(0) && w.plain_solid(1) == Some(0));
        assert_eq!(w.look_surfaces(1), ["WALL_A", "EDGE_A"]);
        w.strip_looks();
        let after: Vec<_> = w.placements.iter().map(|p| (p.solid, p.low_solid, p.mid_solid)).collect();
        assert_eq!((before, w.solids.len()), (after, 2), "taking the looks off gives the world back");
    }

    #[test]
    fn props_with_the_same_look_share_one_copy_and_a_tint_alone_leaves_the_textures() {
        let mut w = world();
        let both = [
            look(at(10.0, 0, "XC_CONE_01"), &[], Some([0.5, 0.5, 0.5])),
            look(at(10.0, 1, "XC_CONE_01"), &[], Some([0.5, 0.5, 0.5])),
            look(at(30.0, 0, "XC_BARREL_01"), &[], Some([0.5, 0.5, 0.5])),
        ];
        apply(&mut w, &both);
        assert_eq!(w.placements[0].solid, w.placements[1].solid, "one copy for the same look");
        assert_ne!(w.placements[2].solid, w.placements[0].solid, "another model, another copy");
        assert_eq!(w.solids.len(), 4);
        assert_eq!(w.solids[w.placements[0].solid].textures, w.solids[0].textures);
        // Applying again is the same world; a tint of 1 is no look at all.
        let once: Vec<_> = w.placements.iter().map(|p| p.solid).collect();
        apply(&mut w, &both);
        assert_eq!(w.placements.iter().map(|p| p.solid).collect::<Vec<_>>(), once);
        apply(&mut w, &[look(at(10.0, 0, "XC_CONE_01"), &[], Some([1.0; 3]))]);
        assert_eq!(w.solids.len(), 2, "a plain look makes no copy");
    }

    #[test]
    fn a_swap_that_would_change_the_edges_or_name_nothing_is_left_out_with_a_reason() {
        let mut w = world();
        // EDGE_A cuts out, GLOW_B blends, WALL_B is plain: only EDGE_B keeps the cone's cut-out.
        assert_eq!(w.swap_choices("EDGE_A"), ["EDGE_B"]);
        assert_eq!(w.swap_choices("WALL_A"), ["WALL_B"]);
        assert!(w.check_swap(0, "EDGE_A", "GLOW_B").unwrap_err().contains("edges"));
        assert!(w.check_swap(0, "EDGE_A", "NO_SUCH").unwrap_err().contains("no texture"));
        assert!(w.check_swap(2, "EDGE_A", "EDGE_B").unwrap_err().contains("no texture EDGE_A"), "the barrel has none");
        assert!(w.check_swap(0, "EDGE_A", "EDGE_B").is_ok() && w.check_swap(0, "EDGE_A", "EDGE_A").is_ok());
        apply(
            &mut w,
            &[
                look(at(10.0, 0, "XC_CONE_01"), &[("EDGE_A", "GLOW_B")], None),
                look(at(500.0, 0, "XC_CONE_01"), &[], Some([0.5; 3])),
            ],
        );
        assert_eq!(w.solids.len(), 2, "nothing was made");
        let why: Vec<&str> = w.map_overlay.looks.skipped.iter().map(|s| s.2.as_str()).collect();
        assert_eq!(why.len(), 2, "{why:?}");
        assert!(why[0].contains("edges") && why[1].contains("no such prop"), "{why:?}");
    }
}
