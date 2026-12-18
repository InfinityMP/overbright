//! The track's collision and the cars' hulls as the game uses them: faces with their barrier group and flags, the lookup
//! grid and its edit, a whole pack field for field, barrier groups, hull volumes with their links. The parser and the
//! writer of the original's chunks are [`super::collision`]; the open-file reader is in `ob-asset-format` (`collision`).

use glam::Vec3;

pub const FLAG_WALL: u8 = 0x02;
pub const FLAG_TALL: u8 = 0x04;
pub const FLAG_QUAD: u8 = 0x10;

#[derive(Clone, Copy, Debug)]
pub struct CollisionFace {
    /// Corners, world space; only the first `corners` are used.
    pub vertices: [Vec3; 4],
    pub corners: usize,
    pub surface: u8,
    pub flags: u8,
    /// Barrier group; 0 = always present.
    pub group: u8,
    /// Byte 1: which corners give the x-min, y-min, x-max and y-max.
    pub bounds: u8,
    /// The corners as stored, eighths of a metre.
    pub x: [i16; 4],
    pub y: [i16; 4],
}

impl CollisionFace {
    pub fn is_wall(&self) -> bool {
        self.flags & FLAG_WALL != 0
    }
}

/// One whole collision pack as the file holds it, field for field, so that
/// writing it back gives the bytes it was read from (`CollisionPack::write`).
/// [`CollisionFace`] keeps a face's corners as the game uses them, which drops
/// the base height, the raw heights, the cache slot and the heights of a tall
/// wall; a pack that is rewritten keeps the 32-byte records instead.
#[derive(Clone, Debug, PartialEq)]
pub struct CollisionPack {
    /// Header +0 (the stream section's number).
    pub section: u16,
    /// Header +2.
    pub pad: u16,
    /// The grid, in 32 m cells (+4, +6).
    pub width: u16,
    pub height: u16,
    /// The grid's corner (+8, +12).
    pub origin: [f32; 2],
    /// Header +16 and +32: x, y, z and the pad word, as stored (bits).
    pub bounds_min: [u32; 4],
    pub bounds_max: [u32; 4],
    /// `0x34134`: the 32-byte face records.
    pub faces: Vec<[u8; 32]>,
    /// `0x34136`: {face, sub-cell mask}.
    pub refs: Vec<(u16, u16)>,
    /// `0x34137`: {first reference, count}, row-major.
    pub cells: Vec<(u16, u16)>,
}

/// A pack's references and cells after an edit (the one rule for the live
/// world and for a written pack): the faces in `cut` leave every cell (they
/// stay in the face list, so no other face's index moves), and each face of
/// `add` (indices follow the `faces` already there) joins the end of the
/// cells it names (cell index, sub-cell mask), after the cell's own
/// references; a floor (no flag 0x02 or 0x08: drawn ground) goes before
/// them, as the height query stops at a cell's first wall and the original
/// lists floors first. None (nothing changed) when the pack's face or
/// reference count would pass the format's u16 limit.
pub fn edit_cells(
    cells: &[(u16, u16)],
    refs: &[(u16, u16)],
    faces: usize,
    cut: &std::collections::HashSet<u16>,
    add: &[(CollisionFace, Vec<(usize, u16)>)],
) -> Option<(Vec<(u16, u16)>, Vec<(u16, u16)>)> {
    let added_refs: usize = add.iter().map(|(_, c)| c.len()).sum();
    if faces + add.len() > u16::MAX as usize + 1 || refs.len() + added_refs > u16::MAX as usize {
        return None;
    }
    let mut per_cell: Vec<Vec<(u16, u16)>> = vec![Vec::new(); cells.len()];
    let mut floors_of: Vec<Vec<(u16, u16)>> = vec![Vec::new(); cells.len()];
    for (k, (f, at)) in add.iter().enumerate() {
        let face = (faces + k) as u16;
        let to = if f.flags & 0x0A == 0 { &mut floors_of } else { &mut per_cell };
        for &(c, mask) in at {
            if let Some(l) = to.get_mut(c) {
                l.push((face, mask));
            }
        }
    }
    let mut out_refs = Vec::with_capacity(refs.len() + added_refs);
    let mut out_cells = Vec::with_capacity(cells.len());
    for (c, &(first, count)) in cells.iter().enumerate() {
        let start = out_refs.len();
        out_refs.extend(floors_of[c].iter().copied());
        let own = refs.get(first as usize..first as usize + count as usize).unwrap_or(&[]);
        out_refs.extend(own.iter().filter(|(f, _)| !cut.contains(f)));
        out_refs.extend(per_cell[c].iter().copied());
        out_cells.push((start as u16, (out_refs.len() - start) as u16));
    }
    Some((out_refs, out_cells))
}

/// One barrier group: its name and the name's hash (+0), by which
/// 0x5D3C70 finds it (among entries 1.., so never `NONE`).
#[derive(Clone, Debug)]
pub struct BarrierGroup {
    pub hash: u32,
    pub name: String,
}

/// A hull's vertex links (0x5A1760, 0x5AFBB0): per vertex the index it
/// reports as a support (record +0xC: its own, or 0 for a vertex with no
/// links — duplicates and points inside), its neighbours `list[first ..
/// first + count]`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HullLinks {
    pub index: Vec<u16>,
    pub first: Vec<u16>,
    pub count: Vec<u16>,
    pub list: Vec<u16>,
}

ob_core::persist!(HullLinks { index, first, count, list });

impl HullLinks {
    /// Vertex `v`'s neighbours (none when the list does not hold them).
    pub fn of(&self, v: usize) -> &[u16] {
        let (f, n) = (self.first[v] as usize, self.count[v] as usize);
        self.list.get(f..f + n).unwrap_or(&[])
    }
}

#[derive(Clone, Debug)]
pub struct CollisionVolume {
    pub name: String,
    /// The header's name hash (+24): what 0x5A18D0 matches a key against.
    pub hash: u32,
    pub vertices: Vec<Vec3>,
    pub links: HullLinks,
}

/// A pack's lookup grid: `0x34131` header (section u16 at 0, width and
/// height u16 at 4 and 6, origin x/y f32 at 8 and 12; 32 m cells), cells
/// `0x34137` {u16 first reference, u16 count}, references `0x34136`
/// {u16 face, u16 mask of the cell's 4×4 eight-metre sub-cells the face
/// touches}. Every cell lists its floors before its walls.
#[derive(Clone, Debug, Default)]
pub struct CollisionGrid {
    pub section: u16,
    pub width: u16,
    pub height: u16,
    pub origin: [f32; 2],
    pub cells: Vec<(u16, u16)>,
    pub refs: Vec<(u16, u16)>,
}

ob_core::persist!(BarrierGroup { hash, name });
ob_core::persist!(CollisionGrid { section, width, height, origin, cells, refs });
ob_core::persist!(CollisionFace { vertices, corners, surface, flags, group, bounds, x, y });
