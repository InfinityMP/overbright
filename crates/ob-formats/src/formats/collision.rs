//! Track collision (STREAM<track>.BUN, one `0x80034130` pack per section;
//! read by 0x5D8150, faces turned into polygons by 0x5D7F20 / 0x5D2CD0).
//!
//! * `0x34131` header (16-byte aligned): section number (u16), two bytes,
//!   grid width and height (u16 each, 32 m cells), the grid origin (x, y),
//!   then the bounds min and max (x, y, z, pad).
//! * `0x34134` faces, 32 bytes each:
//!   * byte 0: barrier group — 0 always present, otherwise only while the
//!     group is switched on (see [`parse_barrier_groups`]; checked at
//!     0x5E1037); byte 1: which corners give the face's x/y bounds
//!     (2 bits each);
//!   * byte 2: surface; byte 3: flags — 0x02 wall, 0x04 the wall reaches
//!     ±2048 m, 0x08 a second floor class, 0x10 four corners (else three);
//!   * i16 at 4: base height in metres;
//!   * i16 at 6: the game's cache slot (0xFFFF on disk);
//!   * x[4] and y[4] in i16 eighths of a metre, z[4] in i16 256ths of a
//!     metre above the base height.
//! * `0x34135` u16s, `0x34136` face references and `0x34137` grid cells
//!   (u16 start, u16 count): the game's lookup, rebuilt by the clone.

use glam::Vec3;

use super::bundle::Chunk;
use super::reader::Reader;
pub use super::collision_data::*;

pub const COLLISION_PACK: u32 = 0x8003_4130;
const HEADER: u32 = 0x0003_4131;
const FACES: u32 = 0x0003_4134;

/// The section number and faces of one collision pack.
pub fn parse_collision_pack(pack: Chunk) -> (Option<u16>, Vec<CollisionFace>) {
    let section = pack.child(HEADER).and_then(|h| Reader::new(h.aligned(16)).u16_at(0).ok());
    let mut faces = Vec::new();
    if let Some(chunk) = pack.child(FACES) {
        for f in Reader::new(chunk.body).whole_records(32) {
            // A whole 32-byte record: every field below is inside it.
            let f: [u8; 32] = f.array_at(0).unwrap_or([0; 32]);
            let i16_at = |at: usize| i16::from_le_bytes([f[at], f[at + 1]]) as f32;
            let base = i16_at(4);
            let flags = f[3];
            let mut vertices: [Vec3; 4] =
                std::array::from_fn(|i| Vec3::new(i16_at(8 + i * 2) / 8.0, i16_at(16 + i * 2) / 8.0, base + i16_at(24 + i * 2) / 256.0));
            if flags & FLAG_TALL != 0 {
                // 0x5D7F20: corners 0 and 3 drop to −2048, 1 and 2 rise to 2048.
                for (v, z) in vertices.iter_mut().zip([-2048.0, 2048.0, 2048.0, -2048.0]) {
                    v.z = z;
                }
            }
            let corners = if flags & FLAG_QUAD != 0 { 4 } else { 3 };
            let raw = |at: usize| -> [i16; 4] { std::array::from_fn(|i| i16::from_le_bytes([f[at + i * 2], f[at + i * 2 + 1]])) };
            faces.push(CollisionFace { vertices, corners, surface: f[2], flags, group: f[0], bounds: f[1], x: raw(8), y: raw(16) });
        }
    }
    (section, faces)
}

const PACK_REFS: u32 = 0x0003_4136;
const PACK_CELLS: u32 = 0x0003_4137;
/// The header body's size.
const HEADER_LEN: usize = 48;

/// Why a pack is not one [`CollisionPack`] holds exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackError {
    /// The chunk is not made of the four known children, once each, in order.
    Layout(String),
    /// A child's size is not a whole number of records.
    Size(u32),
}

impl std::fmt::Display for PackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PackError::Layout(s) => write!(f, "collision pack layout: {s}"),
            PackError::Size(id) => write!(f, "collision pack child {id:#x} is not a whole number of records"),
        }
    }
}

impl std::error::Error for PackError {}

impl CollisionPack {
    /// The pack chunk (`COLLISION_PACK`) whole. An error when it holds
    /// anything but the header, faces, references and cells, in that order
    /// (a pack that would not be written back the same).
    pub fn parse(pack: Chunk) -> Result<CollisionPack, PackError> {
        let kids: Vec<Chunk> = pack.children().collect();
        let ids: Vec<u32> = kids.iter().map(|c| c.id).collect();
        if ids != [HEADER, FACES, PACK_REFS, PACK_CELLS] {
            return Err(PackError::Layout(format!("children {ids:x?}")));
        }
        if kids[0].body.len() != HEADER_LEN {
            return Err(PackError::Layout(format!("header of {} bytes", kids[0].body.len())));
        }
        let h = Reader::new(kids[0].body);
        let word = |at: usize| h.u32_at(at).map_err(|_| PackError::Size(HEADER));
        let half = |at: usize| h.u16_at(at).map_err(|_| PackError::Size(HEADER));
        let quad = |at: usize| -> Result<[u32; 4], PackError> {
            Ok([word(at)?, word(at + 4)?, word(at + 8)?, word(at + 12)?])
        };
        let records = |c: &Chunk, n: usize, id: u32| -> Result<Vec<Vec<u8>>, PackError> {
            if c.body.len() % n != 0 {
                return Err(PackError::Size(id));
            }
            Ok(c.body.chunks_exact(n).map(<[u8]>::to_vec).collect())
        };
        let faces = records(&kids[1], 32, FACES)?.into_iter().map(|r| r.try_into().unwrap_or([0; 32])).collect();
        let pairs = |c: &Chunk, id: u32| -> Result<Vec<(u16, u16)>, PackError> {
            Ok(records(c, 4, id)?
                .iter()
                .map(|b| (u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[2], b[3]])))
                .collect())
        };
        Ok(CollisionPack {
            section: half(0)?,
            pad: half(2)?,
            width: half(4)?,
            height: half(6)?,
            origin: [f32::from_bits(word(8)?), f32::from_bits(word(12)?)],
            bounds_min: quad(16)?,
            bounds_max: quad(32)?,
            faces,
            refs: pairs(&kids[2], PACK_REFS)?,
            cells: pairs(&kids[3], PACK_CELLS)?,
        })
    }

    /// The pack chunk whole: its 8-byte header and the four children, each
    /// with its own, back to back. Written at a file offset that is a
    /// multiple of 16 (every shipped pack is), the header's body and the
    /// references land on 16-byte boundaries as the game expects.
    pub fn write(&self) -> Vec<u8> {
        let mut body = Vec::new();
        let child = |out: &mut Vec<u8>, id: u32, data: &[u8]| {
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(data);
        };
        let mut h = Vec::with_capacity(HEADER_LEN);
        h.extend_from_slice(&self.section.to_le_bytes());
        h.extend_from_slice(&self.pad.to_le_bytes());
        h.extend_from_slice(&self.width.to_le_bytes());
        h.extend_from_slice(&self.height.to_le_bytes());
        h.extend_from_slice(&self.origin[0].to_bits().to_le_bytes());
        h.extend_from_slice(&self.origin[1].to_bits().to_le_bytes());
        for w in self.bounds_min.iter().chain(&self.bounds_max) {
            h.extend_from_slice(&w.to_le_bytes());
        }
        child(&mut body, HEADER, &h);
        child(&mut body, FACES, &self.faces.concat());
        let pairs = |v: &[(u16, u16)]| -> Vec<u8> {
            v.iter().flat_map(|&(a, b)| a.to_le_bytes().into_iter().chain(b.to_le_bytes())).collect()
        };
        child(&mut body, PACK_REFS, &pairs(&self.refs));
        child(&mut body, PACK_CELLS, &pairs(&self.cells));
        let mut out = Vec::with_capacity(body.len() + 8);
        child(&mut out, COLLISION_PACK, &body);
        out
    }
}

/// A face's 32-byte record, as the packs store it. The base height is the
/// whole metre under the lowest corner (the middle one for a face taller
/// than the i16 heights reach), the way an added face is based; a face
/// that is read back from a record keeps the record's own (see
/// [`CollisionPack::faces`]). The cache slot is 0xFFFF as on disk.
pub fn face_record(f: &CollisionFace) -> [u8; 32] {
    let n = f.corners.clamp(3, 4);
    let (zlo, zhi) = f.vertices[..n].iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v.z), h.max(v.z)));
    let base = if (zhi - zlo.floor()) * 256.0 <= i16::MAX as f32 { zlo.floor() } else { ((zlo + zhi) * 0.5).floor() };
    let base = base.clamp(i16::MIN as f32, i16::MAX as f32) as i16;
    let mut r = [0u8; 32];
    r[0] = f.group;
    r[1] = f.bounds;
    r[2] = f.surface;
    r[3] = f.flags;
    r[4..6].copy_from_slice(&base.to_le_bytes());
    r[6..8].copy_from_slice(&0xFFFFu16.to_le_bytes());
    for i in 0..4 {
        let v = f.vertices[if i < n { i } else { n - 1 }];
        let z = ((v.z - base as f32) * 256.0).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        r[8 + i * 2..10 + i * 2].copy_from_slice(&f.x[i].to_le_bytes());
        r[16 + i * 2..18 + i * 2].copy_from_slice(&f.y[i].to_le_bytes());
        r[24 + i * 2..26 + i * 2].copy_from_slice(&z.to_le_bytes());
    }
    r
}

/// The track's barrier groups (track bundle `0x3412F`, registered by
/// 0x5E78B0 at 0x88F768 +0x828 count / +0x82C entries): 32-byte entries
/// {u32 name hash, u32, u8 on, name[23]}, indexed by a face's group byte.
/// Entry 0 is `NONE`. The others are `BARRIERS_<race>` and
/// `PLAYER_BARRIERS_<race>`, switched on for their race (0x578070), and
/// `BARRIERS_CAREER<n>`, switched on in free roam for career stage n. The
/// `on` byte is 1 in every shipped entry; the game resets it once the
/// bundle is in (0x5D8360), see `nfsu2::collision::BarrierSwitches`.
pub const BARRIER_GROUPS: u32 = 0x0003_412F;

pub fn parse_barrier_groups(chunk: Chunk) -> Vec<BarrierGroup> {
    chunk
        .body
        .chunks_exact(32)
        .map(|e| {
            let e: &[u8; 32] = e.try_into().unwrap_or(&[0; 32]);
            let name = &e[9..];
            BarrierGroup {
                hash: u32::from_le_bytes([e[0], e[1], e[2], e[3]]),
                name: String::from_utf8_lossy(&name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())]).into_owned(),
            }
        })
        .collect()
}

/// Collision volumes of a model (`0x80034020` in a car's GEOMETRY.BIN), in
/// pairs: `0x39200` a header — {u32 3, u32 3, u32, u32, u32 1, u32 vertex
/// count, u32 name hash, name} — and `0x39201` the vertices, 48 bytes each
/// with the position at +16. `<CAR>_CV` is the body's convex hull, the one
/// the car's collision body is built from (looked up by name at 0x5A18D0;
/// constructor 0x5AEC50); `<CAR>_W0n_CV` are the wheels'. Each vertex
/// record holds its link count (i16 +8), its first link (i16 +0xA) and the
/// index it reports (i16 +0xC); `0x39202` after the pair is the link list,
/// i16 vertex indices from the 16-byte aligned payload (0x5A1760: shape
/// +0x50 links, +0x54 records). The hull's support climbs over them
/// (0x5AFBB0, [`HullLinks`]).
pub const COLLISION_VOLUMES: u32 = 0x8003_4020;
const VOLUME_HEADER: u32 = 0x0003_9200;
const VOLUME_VERTICES: u32 = 0x0003_9201;
const VOLUME_LINKS: u32 = 0x0003_9202;

pub fn parse_collision_volumes(chunk: Chunk) -> Vec<CollisionVolume> {
    let mut volumes = Vec::new();
    let mut header: Option<(String, usize, u32)> = None;
    for c in chunk.children() {
        let b = Reader::new(c.payload());
        match c.id {
            VOLUME_HEADER if b.len() >= 28 => {
                header = (|| Some((b.cstr_at(28, 32).ok()?, b.u32_at(20).ok()? as usize, b.u32_at(24).ok()?)))();
            }
            VOLUME_VERTICES => {
                if let Some((name, count, hash)) = header.take() {
                    // At most the whole 48-byte records there are.
                    let records: Vec<_> = b.whole_records(48).take(count).collect();
                    let vertices = records.iter().filter_map(|v| v.vec3_at(16).ok().map(Vec3::from)).collect();
                    let field = |at: usize| -> Vec<u16> { records.iter().map(|v| v.i16_at(at).unwrap_or(0).max(0) as u16).collect() };
                    let links = HullLinks { count: field(8), first: field(0xA), index: field(0xC), list: Vec::new() };
                    volumes.push(CollisionVolume { name, hash, vertices, links });
                }
            }
            VOLUME_LINKS => {
                if let Some(v) = volumes.last_mut().filter(|v| v.links.list.is_empty()) {
                    v.links.list = c.aligned(16).chunks_exact(2).map(|p| i16::from_le_bytes([p[0], p[1]]).max(0) as u16).collect();
                }
            }
            _ => {}
        }
    }
    volumes
}

const GRID_REFS: u32 = 0x0003_4136;
const GRID_CELLS: u32 = 0x0003_4137;

pub fn parse_collision_grid(pack: Chunk) -> Option<CollisionGrid> {
    let h = Reader::new(pack.child(HEADER)?.aligned(16));
    if h.len() < 16 {
        return None;
    }
    let pairs = |id: u32| -> Vec<(u16, u16)> {
        pack.child(id).map_or_else(Vec::new, |c| Reader::new(c.body).whole_records(4).filter_map(|b| Some((b.u16_at(0).ok()?, b.u16_at(2).ok()?))).collect())
    };
    Some(CollisionGrid {
        section: h.u16_at(0).ok()?,
        width: h.u16_at(4).ok()?,
        height: h.u16_at(6).ok()?,
        origin: [h.f32_at(8).ok()?, h.f32_at(12).ok()?],
        cells: pairs(GRID_CELLS),
        refs: pairs(GRID_REFS),
    })
}

