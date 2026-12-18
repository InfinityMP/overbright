//! Collision from a mesh (docs/modding/map-editor.md "Collision from a mesh"; part of #93): the walls and floors of
//! an object of your own, built from its triangles as faces of the open collision format
//! (docs/modding/asset-format/collision.md), and written into the region's packs.
//!
//! * [`faces_from_mesh`] turns triangles into faces at a placement: a triangle facing up (within
//!   [`Params::floor_slope_deg`]) is an ordinary floor (flag 0x01 with [`Params::levels`]), a steeper one is a
//!   wall (flag 0x02), one facing down is left out. The faces are quantised as the packs store them
//!   ([`world_face`]), sorted by their 32-byte records and without repeats, so the same mesh at the same placement
//!   always gives the same bytes.
//! * [`apply`] writes them into the packs whose grid they touch. It is idempotent: a second run with the record the
//!   first returned changes nothing, byte for byte. A moved object is the same call with its new placement: the
//!   faces it wrote before (`previous`, the record) leave, the new ones come in. A face the pack already has
//!   (byte-identical, or a wall with the same corners, as an original barrier) is not written again, so the
//!   original's barriers are never doubled and a hand-made copy of a face is not added twice.
//!
//! The record is the list of 32-byte face records this object owns; nothing in a pack names the object a face came
//! from, so whoever keeps the object (the Studio action, a test) keeps the record next to it.

use std::collections::BTreeSet;

use glam::{Mat4, Vec3};
use ob_asset_format::collision::{Pack, face_record};
use ob_formats::formats::collision_data::{CollisionFace, edit_cells};

use super::prop_collision::{FLAG_LEVELS, LocalFace, packs_of, world_face};
use ob_formats::formats::collision_data::FLAG_WALL;

const FACE: usize = 32;
/// The format's face and reference counts are u16.
const MAX_FACES: usize = 65_536;

/// How a mesh becomes faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// Surface id of every face (grip and sound); 16 is the road's in L4RA.
    pub surface: u8,
    /// A triangle whose normal is at most this many degrees from straight up is a floor; steeper ones that do not
    /// face down are walls.
    pub floor_slope_deg: f32,
    /// Floors carry flag 0x01 (compete by height, for overpasses over roads that carry it too) instead of being
    /// ordinary floors. The height query takes an ordinary floor whose outline holds the point at any height and
    /// before a 0x01 floor, so a solid object's top needs the default (false); a 0x01 floor never beats an
    /// ordinary road under it.
    pub levels: bool,
    /// The mesh winds clockwise seen from outside (normals are taken the other way round).
    pub flip_winding: bool,
}

impl Default for Params {
    fn default() -> Params {
        Params { surface: 16, floor_slope_deg: 50.0, levels: false, flip_winding: false }
    }
}

/// An object's triangles in its own space.
#[derive(Clone, Copy, Debug)]
pub struct Mesh<'a> {
    pub vertices: &'a [Vec3],
    pub triangles: &'a [[u32; 3]],
}

/// The faces of a mesh at a placement.
#[derive(Clone, Debug, Default)]
pub struct MeshFaces {
    /// Sorted by record, without repeats.
    pub faces: Vec<(CollisionFace, [u8; FACE])>,
    pub floors: usize,
    pub walls: usize,
    /// Triangles facing down, with no area, with a missing vertex, or with no area once quantised.
    pub skipped: usize,
}

/// The faces of `mesh` placed at `to_world`.
pub fn faces_from_mesh(mesh: Mesh<'_>, to_world: Mat4, params: &Params) -> MeshFaces {
    let flip = params.flip_winding != (to_world.determinant() < 0.0);
    let min_up = params.floor_slope_deg.clamp(0.0, 89.0).to_radians().cos();
    let mut out = MeshFaces::default();
    let mut seen = BTreeSet::new();
    for t in mesh.triangles {
        let corner = |i: u32| mesh.vertices.get(i as usize).map(|v| to_world.transform_point3(*v));
        let (Some(a), Some(mut b), Some(mut c)) = (corner(t[0]), corner(t[1]), corner(t[2])) else {
            out.skipped += 1;
            continue;
        };
        if flip {
            std::mem::swap(&mut b, &mut c);
        }
        let n = (b - a).cross(c - a);
        let len = n.length();
        if !(len > 1e-9) {
            out.skipped += 1;
            continue;
        }
        let up = n.z / len;
        let floor = up >= min_up;
        if up <= -min_up {
            out.skipped += 1;
            continue;
        }
        let local = LocalFace {
            corners: [a, b, c, c],
            quad: false,
            surface: params.surface,
            flags: if !floor {
                FLAG_WALL
            } else if params.levels {
                FLAG_LEVELS
            } else {
                0
            },
        };
        let face = world_face(&local, Mat4::IDENTITY);
        // A triangle that quantises to a line in plan is no floor; a wall may be one (it stands on it), but not a point.
        let (x, y) = (face.x, face.y);
        let plan = (x[1] as i32 - x[0] as i32) * (y[2] as i32 - y[0] as i32)
            - (x[2] as i32 - x[0] as i32) * (y[1] as i32 - y[0] as i32);
        let point = x[..3].iter().all(|&v| v == x[0]) && y[..3].iter().all(|&v| v == y[0]);
        if (floor && plan == 0) || point {
            out.skipped += 1;
            continue;
        }
        let record = face_record(&face);
        if !seen.insert(record) {
            continue;
        }
        if floor {
            out.floors += 1;
        } else {
            out.walls += 1;
        }
        out.faces.push((face, record));
    }
    out.faces.sort_by(|p, q| p.1.cmp(&q.1));
    out
}

/// A face record as the pack stores it, read back as the face the engine's load makes of it (a mod's stored
/// record puts its faces into the loaded world this way). Writing it again with `face_record` gives the record.
pub fn face_of_record(f: &[u8; FACE]) -> CollisionFace {
    let i16_at = |at: usize| i16::from_le_bytes([f[at], f[at + 1]]);
    let base = i16_at(4) as f32;
    let corners = if f[3] & ob_formats::formats::collision_data::FLAG_QUAD != 0 { 4 } else { 3 };
    CollisionFace {
        vertices: std::array::from_fn(|i| {
            Vec3::new(i16_at(8 + i * 2) as f32 / 8.0, i16_at(16 + i * 2) as f32 / 8.0, base + i16_at(24 + i * 2) as f32 / 256.0)
        }),
        corners,
        surface: f[2],
        flags: f[3],
        group: f[0],
        bounds: f[1],
        x: std::array::from_fn(|i| i16_at(8 + i * 2)),
        y: std::array::from_fn(|i| i16_at(16 + i * 2)),
    }
}

/// What [`apply`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Faces written (one per pack that holds it).
    pub added: usize,
    /// Faces of the previous record taken out (one per pack).
    pub cut: usize,
    /// Faces left out because the pack already had them (as an original barrier or an earlier copy).
    pub present: usize,
    /// Faces outside every pack's grid.
    pub outside: usize,
    /// The record: the 32-byte face records this object owns now, sorted. Give it back as `previous` next time.
    pub record: Vec<[u8; FACE]>,
    /// No pack's bytes changed.
    pub unchanged: bool,
}

/// Why a mesh's collision could not be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A pack would pass the format's face or reference count.
    Full(u16),
    /// A pack's own cells or references are not what the format says.
    BadPack(u16),
    /// A pack does not satisfy the format's checks after the write (`COL.*`).
    Invalid(u16, String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Full(s) => write!(f, "collision pack {s} is full"),
            Error::BadPack(s) => write!(f, "collision pack {s} is not a pack this can edit"),
            Error::Invalid(s, m) => write!(f, "collision pack {s} would not pass its checks: {m}"),
        }
    }
}

impl std::error::Error for Error {}

fn pairs(b: &[u8]) -> Vec<(u16, u16)> {
    b.chunks_exact(4).map(|c| (u16::from_le_bytes([c[0], c[1]]), u16::from_le_bytes([c[2], c[3]]))).collect()
}

fn unpairs(v: &[(u16, u16)]) -> Vec<u8> {
    v.iter().flat_map(|&(a, b)| a.to_le_bytes().into_iter().chain(b.to_le_bytes())).collect()
}

/// A face's identity as a barrier would double it: its corners, in any order, whatever its group.
fn corners_of(r: &[u8; FACE]) -> Vec<(i16, i16, i32)> {
    let s = |o: usize| i16::from_le_bytes([r[o], r[o + 1]]);
    let base = s(4) as i32 * 256;
    let n = if r[3] & 0x10 != 0 { 4 } else { 3 };
    let mut v: Vec<_> = (0..n).map(|i| (s(8 + i * 2), s(16 + i * 2), base + s(24 + i * 2) as i32)).collect();
    v.sort_unstable();
    v
}

/// Write the faces of `new` into `packs` (the region's packs, in any order). `previous` is the record of the last
/// call for this object (empty the first time). Idempotent: with the record it returned, the same faces change
/// nothing. A different mesh or placement takes the previous faces out and puts the new ones in.
pub fn apply(packs: &mut [Pack], previous: &[[u8; FACE]], new: &MeshFaces) -> Result<Report, Error> {
    let grids: Vec<([f32; 2], u16, u16)> = packs.iter().map(|p| (p.origin, p.width, p.height)).collect();
    let prev: BTreeSet<[u8; FACE]> = previous.iter().copied().collect();
    // Which packs each new face goes into, with its cells.
    let mut per_pack: Vec<Vec<(usize, Vec<(usize, u16)>)>> = vec![Vec::new(); packs.len()];
    let mut outside = 0;
    for (k, (face, _)) in new.faces.iter().enumerate() {
        let at = packs_of(face, &grids);
        if at.is_empty() {
            outside += 1;
        }
        for (pi, cells) in at {
            per_pack[pi].push((k, cells));
        }
    }
    let mut report = Report { outside, ..Report::default() };
    let mut record: BTreeSet<[u8; FACE]> = BTreeSet::new();
    for (pi, pack) in packs.iter_mut().enumerate() {
        let bad = || Error::BadPack(pack.section);
        let faces: Vec<[u8; FACE]> = pack.faces.chunks_exact(FACE).map(|c| c.try_into().unwrap()).collect();
        // The faces of the previous record that are in this pack: the last one equal to each record.
        let mut cut: BTreeSet<usize> = BTreeSet::new();
        for r in &prev {
            if let Some(i) = faces.iter().rposition(|f| f == r) {
                cut.insert(i);
            }
        }
        let cut_records: BTreeSet<[u8; FACE]> = cut.iter().map(|&i| faces[i]).collect();
        // What goes in: the pack's faces after the cut do not have it (byte for byte, or a wall of the same corners).
        let kept: BTreeSet<[u8; FACE]> =
            faces.iter().enumerate().filter(|(i, _)| !cut.contains(i)).map(|(_, f)| *f).collect();
        let kept_walls: BTreeSet<Vec<(i16, i16, i32)>> =
            kept.iter().filter(|r| r[3] & FLAG_WALL != 0).map(corners_of).collect();
        let mut add: Vec<(CollisionFace, Vec<(usize, u16)>)> = Vec::new();
        let mut add_records: BTreeSet<[u8; FACE]> = BTreeSet::new();
        for (k, cells) in std::mem::take(&mut per_pack[pi]) {
            let (face, rec) = &new.faces[k];
            if kept.contains(rec) || (rec[3] & FLAG_WALL != 0 && kept_walls.contains(&corners_of(rec))) {
                report.present += 1;
                continue;
            }
            add_records.insert(*rec);
            add.push((*face, cells));
        }
        if add_records == cut_records {
            // The pack holds exactly what is asked: leave its bytes alone (a rebuild must not reorder it).
            record.extend(cut_records);
            continue;
        }
        report.cut += cut.len();
        report.added += add.len();
        record.extend(add_records);
        if faces.len() - cut.len() + add.len() > MAX_FACES {
            return Err(Error::Full(pack.section));
        }
        // Compact: the cut faces leave the list and every later index moves down.
        let mut to_new = vec![0u16; faces.len()];
        let mut next = 0u16;
        for (i, slot) in to_new.iter_mut().enumerate() {
            if !cut.contains(&i) {
                *slot = next;
                next = next.wrapping_add(1);
            }
        }
        let (cells, refs) = (pairs(&pack.cells), pairs(&pack.refs));
        let (mut keep_refs, mut keep_cells) = (Vec::new(), Vec::new());
        for &(first, count) in &cells {
            let own = refs.get(first as usize..first as usize + count as usize).ok_or_else(bad)?;
            let start = keep_refs.len();
            for &(f, m) in own {
                if (f as usize) >= faces.len() {
                    return Err(bad());
                }
                if !cut.contains(&(f as usize)) {
                    keep_refs.push((to_new[f as usize], m));
                }
            }
            keep_cells.push((start as u16, (keep_refs.len() - start) as u16));
        }
        let none = std::collections::HashSet::new();
        let (refs, cells) = edit_cells(&keep_cells, &keep_refs, faces.len() - cut.len(), &none, &add)
            .ok_or(Error::Full(pack.section))?;
        let mut bytes: Vec<u8> = Vec::with_capacity(pack.faces.len());
        for (i, f) in faces.iter().enumerate() {
            if !cut.contains(&i) {
                bytes.extend_from_slice(f);
            }
        }
        for (f, _) in &add {
            bytes.extend_from_slice(&face_record(f));
        }
        let mut edited = pack.clone();
        edited.faces = bytes;
        edited.refs = unpairs(&refs);
        edited.cells = unpairs(&cells);
        edited.check(None).map_err(|r| Error::Invalid(pack.section, r.to_string()))?;
        *pack = edited;
    }
    report.record = record.into_iter().collect();
    report.unchanged = report.cut == 0 && report.added == 0;
    Ok(report)
}

#[cfg(test)]
mod tests;
