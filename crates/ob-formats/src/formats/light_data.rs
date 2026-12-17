//! The data of the world's lights: the light packs (street lamps and other lights with a box tree to find the ones
//! near a point) and the flare packs (the lamps' glows) as the game uses them. The parser of the original's chunks is
//! [`super::lights`]; the open-file reader is in `ob-asset-format` (`lighting`).

use glam::Vec3;

pub const LIGHT_PACK: u32 = 0x8013_5000;

#[derive(Clone, Debug)]
pub struct WorldLight {
    pub kind: u8,
    pub sub: u8,
    pub on: bool,
    /// Red, green, blue (0–255).
    pub colour: [u8; 3],
    pub position: Vec3,
    pub outer: f32,
    pub direction: Vec3,
    pub intensity: f32,
    pub inner: f32,
    pub cone: f32,
}

#[derive(Clone, Debug)]
pub struct LightNode {
    pub centre: Vec3,
    pub half: Vec3,
    /// > 0: children; ≤ 0: minus the lights listed.
    pub count: i16,
    pub indices: Vec<u16>,
}

#[derive(Clone, Debug, Default)]
pub struct LightPack {
    pub section: u32,
    pub nodes: Vec<LightNode>,
    pub lights: Vec<WorldLight>,
}


impl LightPack {
    /// A pack of section `section` with no light and one leaf holding the box (`centre`, `half`): what a section
    /// without lamps of its own can take placed lamps into ([`Self::add_light`]).
    pub fn single_leaf(section: u32, centre: Vec3, half: Vec3) -> LightPack {
        LightPack { section, nodes: vec![LightNode { centre, half, count: 0, indices: Vec::new() }], lights: Vec::new() }
    }

    /// The box of the whole tree (its root node): centre and half extents. None for a pack without a tree.
    pub fn root_box(&self) -> Option<(Vec3, Vec3)> {
        self.nodes.first().map(|n| (n.centre, n.half))
    }

    /// Put `light` into the pack as a new record: it joins every leaf whose box its reach (`outer`) touches, so a
    /// car anywhere within reach finds it through the same leaf lookup as the original's lights ([`Self::leaf_lights`]).
    /// False (and nothing added) when the pack has no tree, no leaf is within reach, or it holds 65535 lights.
    pub fn add_light(&mut self, light: WorldLight) -> bool {
        let Ok(at) = u16::try_from(self.lights.len()) else { return false };
        if at == u16::MAX {
            return false;
        }
        let reach = |n: &LightNode| {
            let (lo, hi) = (n.centre - n.half, n.centre + n.half);
            light.position.clamp(lo, hi).distance_squared(light.position) <= light.outer * light.outer
        };
        let leaves: Vec<usize> = (0..self.nodes.len()).filter(|&k| self.nodes[k].count < 1 && reach(&self.nodes[k])).collect();
        if leaves.is_empty() {
            return false;
        }
        for k in leaves {
            let n = &mut self.nodes[k];
            n.indices.push(at);
            n.count = -(n.indices.len() as i16);
        }
        self.lights.push(light);
        true
    }

    /// Take every light after the first `keep` out again (the leaves forget them too): a pack as it was before
    /// [`Self::add_light`].
    pub fn truncate_lights(&mut self, keep: usize) {
        if keep >= self.lights.len() {
            return;
        }
        self.lights.truncate(keep);
        for n in self.nodes.iter_mut().filter(|n| n.count < 1) {
            n.indices.retain(|&i| (i as usize) < keep);
            n.count = -(n.indices.len() as i16);
        }
    }

    fn inside(node: &LightNode, p: Vec3) -> bool {
        let d = (p - node.centre).abs();
        d.x < node.half.x && d.y < node.half.y && d.z < node.half.z
    }

    /// The leaf that holds `p` (0x5747F0): from the root, the first child
    /// whose box holds it, depth first, down to a node without children.
    pub fn leaf_lights(&self, p: Vec3) -> Option<impl Iterator<Item = &WorldLight>> {
        let root = self.nodes.first()?;
        if !Self::inside(root, p) {
            return None;
        }
        // Work budget: a tree visits each node at most once, so a walk that
        // needs more calls than twice the node count is a cycle (or a DAG
        // blown up by shared children) in a hostile file; the native routine
        // would loop forever there. Valid data never gets near it.
        let mut budget = self.nodes.len() * 2 + 16;
        let leaf = if root.count < 1 { Some(root) } else { self.descend(root, p, 0, &mut budget) }?;
        Some(leaf.indices.iter().filter_map(|&i| self.lights.get(i as usize)))
    }

    /// 0x574740.
    fn descend(&self, node: &LightNode, p: Vec3, depth: usize, budget: &mut usize) -> Option<&LightNode> {
        if depth > 32 || *budget == 0 {
            return None;
        }
        *budget -= 1;
        for &c in node.indices.iter().take(node.count.max(0) as usize) {
            let Some(child) = self.nodes.get(c as usize) else { continue };
            if Self::inside(child, p) {
                if child.count < 1 {
                    return Some(child);
                }
                if let Some(found) = self.descend(child, p, depth + 1, budget) {
                    return Some(found);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(centre: f32, half: f32, count: i16, indices: &[u16]) -> LightNode {
        LightNode { centre: Vec3::splat(centre), half: Vec3::splat(half), count, indices: indices.to_vec() }
    }

    /// A node naming itself ten times is 10^32 calls to the depth limit;
    /// the walk now ends (without a leaf) almost at once.
    #[test]
    fn self_referencing_node_is_bounded() {
        let pack = LightPack { nodes: vec![node(0.0, 10.0, 10, &[0; 10])], ..Default::default() };
        assert!(pack.leaf_lights(Vec3::ZERO).is_none());
    }

    /// A light added to a tree reaches the leaves its radius touches and no others; taking it out restores them.
    #[test]
    fn an_added_light_joins_the_leaves_it_reaches_and_comes_out_again() {
        let light = |x: f32| WorldLight { kind: 2, sub: 2, on: true, colour: [9; 3], position: Vec3::new(x, 0.0, 0.0), outer: 4.0, direction: Vec3::NEG_Z, intensity: 1.0, inner: 1.0, cone: 0.0 };
        // Two leaves under a root: x in [-10, 0] and [0, 10]; the first one already lists light 0.
        let mut pack = LightPack {
            nodes: vec![
                LightNode { centre: Vec3::ZERO, half: Vec3::splat(10.0), count: 2, indices: vec![1, 2] },
                LightNode { centre: Vec3::new(-5.0, 0.0, 0.0), half: Vec3::splat(5.0), count: -1, indices: vec![0] },
                LightNode { centre: Vec3::new(5.0, 0.0, 0.0), half: Vec3::splat(5.0), count: 0, indices: vec![] },
            ],
            lights: vec![light(-8.0)],
            ..Default::default()
        };
        let before = pack.clone();
        let ids = |p: &LightPack, x: f32| p.leaf_lights(Vec3::new(x, 0.0, 0.0)).unwrap().map(|l| l.position.x).collect::<Vec<_>>();
        assert!(pack.add_light(light(-2.0)));
        assert_eq!(ids(&pack, -5.0), [-8.0, -2.0], "the leaf it stands in");
        assert_eq!(ids(&pack, 5.0), [-2.0], "and the next one, within its 4 m");
        assert!(pack.add_light(light(9.0)));
        assert_eq!(ids(&pack, -5.0), [-8.0, -2.0], "out of reach of the first leaf");
        pack.truncate_lights(1);
        assert_eq!((ids(&pack, -5.0), ids(&pack, 5.0), pack.lights.len()), (ids(&before, -5.0), ids(&before, 5.0), 1));
        // No tree, or no leaf in reach: not added.
        assert!(!LightPack::default().add_light(light(0.0)));
        assert!(!pack.add_light(light(50.0)));
        assert!(LightPack::single_leaf(1, Vec3::ZERO, Vec3::splat(5.0)).add_light(light(0.0)));
    }

    /// Valid trees: the first matching leaf in depth-first order.
    #[test]
    fn first_leaf_in_depth_first_order() {
        let light = WorldLight { kind: 2, sub: 0, on: true, colour: [0; 3], position: Vec3::ZERO, outer: 1.0, direction: Vec3::ZERO, intensity: 1.0, inner: 0.0, cone: 0.0 };
        let pack = LightPack {
            nodes: vec![node(0.0, 10.0, 2, &[1, 2]), node(0.0, 5.0, -1, &[0]), node(0.0, 5.0, -1, &[1])],
            lights: vec![light.clone(), light],
            ..Default::default()
        };
        let got: Vec<_> = pack.leaf_lights(Vec3::ZERO).unwrap().collect();
        assert_eq!(got.len(), 1);
        assert!(std::ptr::eq(got[0], &pack.lights[0]));
    }
}

/// A streaming section's flare pack (container 0x80135100, loaded by
/// 0x48E0B0's 0x80135100 case; the section's record 0x883EC0[section]
/// keeps it at +0x08): the glow sprites of the street lamps, drawn by
/// 0x491860 (see `nfsu2::glow`).
///
/// * 0x135101 header (16-byte aligned): +0x08 u32 version (the loader
///   drops any but 3), +0x30 the box's minimum, +0x40 its maximum (the
///   frustum test 0x5BC310), +0x50 u16 the flare count, +0x52 a loaded
///   flag, +0x54 the section number, +0x58 the list head.
/// * 0x135102 flares (16-byte aligned), 0x30 bytes each, linked into the
///   list at +0x00 / +0x04: +0x08 a name hash, +0x10 the position, +0x1C
///   the reflection's ground cache (999 until 0x490920 fills it), +0x20
///   the direction, +0x2C the type (index into 0x7F3CC8), +0x2D flags.
pub const FLARE_PACK: u32 = 0x8013_5100;

#[derive(Clone, Copy, Debug)]
pub struct Flare {
    pub position: Vec3,
    pub direction: Vec3,
    pub kind: u8,
    pub flags: u8,
}

#[derive(Clone, Debug, Default)]
pub struct FlarePack {
    pub section: u32,
    pub min: Vec3,
    pub max: Vec3,
    pub flares: Vec<Flare>,
}


ob_core::persist!(LightPack { section, nodes, lights });
ob_core::persist!(LightNode { centre, half, count, indices });
ob_core::persist!(WorldLight { kind, sub, on, colour, position, outer, direction, intensity, inner, cone });
ob_core::persist!(FlarePack { section, min, max, flares });
ob_core::persist!(Flare { position, direction, kind, flags });

