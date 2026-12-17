//! The data of the parameter maps (fog and the other values that vary across the city) as the game uses them. The
//! parser of the original's chunks, with the chunk layout and the lookup's trace, is [`super::parameter_map`]; the
//! open-file reader is in `ob-asset-format` (`lighting`).

use glam::Vec2;

#[derive(Clone, Debug)]
pub struct ParameterMap {
    pub name_hash: u32,
    pub min: Vec2,
    pub max: Vec2,
    /// Value rows, each with one float per field (in field order).
    pub rows: Vec<Vec<f32>>,
    /// The quadtree's nodes (0x3B608, or 0x3B607 widened); empty: one value everywhere.
    pub tree: Vec<[u16; 4]>,
}

impl ParameterMap {
    /// The value row in effect at ground position `p`.
    pub fn sample(&self, p: Vec2) -> &[f32] {
        &self.rows[self.row_at(p).min(self.rows.len() - 1)]
    }

    fn row_at(&self, p: Vec2) -> usize {
        if self.tree.is_empty() {
            return 0;
        }
        let (mut lo, mut hi) = (self.min, self.max);
        let mut node = 0usize;
        // Bounded by the node count so corrupt data cannot loop forever.
        for _ in 0..self.tree.len() {
            let n = self.tree[node];
            if n[0] == 0 {
                return n[1] as usize;
            }
            let mid = (lo + hi) * 0.5;
            let (right, up) = (p.x >= mid.x, p.y >= mid.y);
            if right { lo.x = mid.x } else { hi.x = mid.x }
            if up { lo.y = mid.y } else { hi.y = mid.y }
            node = n[match (right, up) {
                (false, false) => 0,
                (false, true) => 1,
                (true, false) => 2,
                (true, true) => 3,
            }] as usize;
            if node >= self.tree.len() {
                break;
            }
        }
        0
    }
}

ob_core::persist!(ParameterMap { name_hash, min, max, rows, tree });
