//! The skinned solids of the scene bundles (`NIS/Scene_*.bun`: the characters): the engine's own form of a solid with
//! bone weights, from the list's glTF file when the mounted base set holds it, else from the original's chunk. Posing
//! them is `ob_assets::character`'s.

use super::{OpenList, open_numbered};
use glam::Vec3;
use ob_formats::formats::bundle::{Chunk, chunks, id};
use ob_formats::formats::reader::{read_f32, read_u16, read_u32};

/// A skinned draw range.
#[derive(Clone, Debug)]
pub struct SkinRange {
    pub texture_slot: u8,
    pub first_index: u32,
    pub index_count: u32,
    /// The palette's bone numbers (bytes +0x21..+0x34).
    pub palette: [u8; 19],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SkinVertex {
    pub position: Vec3,
    pub normal: Vec3,
    /// D3DCOLOR bytes (B, G, R, A).
    pub color: [u8; 4],
    pub uv: [f32; 2],
    pub weights: [f32; 3],
    pub bones: [u8; 3],
}

/// A solid with a bone palette per draw range.
#[derive(Clone, Debug)]
pub struct SkinnedSolid {
    pub hash: u32,
    pub name: String,
    pub textures: Vec<u32>,
    pub vertices: Vec<SkinVertex>,
    pub indices: Vec<u16>,
    pub ranges: Vec<SkinRange>,
}

/// The skinned solids of the scene bundle `bun` in the file's order; `path` is the game file it was read from (none: the
/// original's bytes alone).
pub fn lists(path: Option<&std::path::Path>, bun: &[u8]) -> Vec<SkinnedSolid> {
    let open = path.and_then(open_numbered);
    let mut out = Vec::new();
    for (n, c) in chunks(bun, 0).filter(|c| c.id == id::SOLID_LIST).enumerate() {
        match open.as_ref().and_then(|o| o.get(&n)).map(SkinnedSolid::from_open) {
            Some(Ok(m)) => out.extend(m),
            _ => out.extend(SkinnedSolid::of_list(c)),
        }
    }
    out
}

impl SkinnedSolid {
    /// The skinned solids of an original solid list (mesh flags bit 0).
    pub fn of_list(list: Chunk<'_>) -> Vec<SkinnedSolid> {
        list.children().filter(|c| c.id == 0x8013_4010).filter_map(SkinnedSolid::parse).collect()
    }

    /// The skinned solids of an open list (what [`SkinnedSolid::of_list`] gives for the same chunk).
    fn from_open(list: &OpenList) -> Result<Vec<SkinnedSolid>, String> {
        use super::doc::Layout;
        let docs = list.docs()?;
        Ok(docs.iter().filter_map(|d| SkinnedSolid::from_doc(d).filter(|_| d.mesh.layout == Layout::Skinned60)).collect())
    }

    fn from_doc(d: &super::doc::Solid<'_>) -> Option<SkinnedSolid> {
        let m = &d.mesh;
        if m.flags() & 1 == 0 || m.layout.stride() != 60 {
            return None;
        }
        let f = |v: &[u8], o: usize| f32::from_le_bytes([v[o], v[o + 1], v[o + 2], v[o + 3]]);
        let vertices: Vec<SkinVertex> = m
            .vertices
            .chunks_exact(60)
            .map(|v| SkinVertex {
                position: Vec3::new(f(v, 0), f(v, 4), f(v, 8)),
                normal: Vec3::new(f(v, 12), f(v, 16), f(v, 20)),
                color: [v[24], v[25], v[26], v[27]],
                uv: [f(v, 28), f(v, 32)],
                weights: [f(v, 36), f(v, 40), f(v, 44)],
                bones: [f(v, 48) as u8, f(v, 52) as u8, f(v, 56) as u8],
            })
            .collect();
        let word = |r: &[u8], o: usize| u32::from_le_bytes([r[o], r[o + 1], r[o + 2], r[o + 3]]);
        let ranges: Vec<SkinRange> = m
            .ranges
            .iter()
            .map(|r| SkinRange {
                texture_slot: r[0x1C],
                index_count: word(r, 0x0C),
                first_index: word(r, 0x34),
                palette: r[0x21..0x34].try_into().unwrap(),
            })
            .collect();
        let n = ranges.iter().map(|r| (r.first_index + r.index_count) as usize).max().unwrap_or(0);
        if m.indices.len() < n * 2 {
            return None;
        }
        let indices: Vec<u16> = (0..n).map(|i| u16::from_le_bytes([m.indices[i * 2], m.indices[i * 2 + 1]])).collect();
        if !indices.iter().all(|&i| (i as usize) < vertices.len()) {
            return None;
        }
        Some(SkinnedSolid { hash: d.hash(), name: d.name.clone(), textures: d.textures.clone(), vertices, indices, ranges })
    }

    fn parse(solid: Chunk<'_>) -> Option<SkinnedSolid> {
        let h = solid.child(0x0013_4011)?.aligned(16);
        if !(h.len() > 0xA4) {
            return None;
        }
        let name: String = h[0xA4..].iter().take_while(|&&b| b != 0).map(|&b| b as char).collect();
        let textures = solid.child(0x0013_4012).map(|t| t.body.chunks_exact(8).map(|e| read_u32(e, 0)).collect()).unwrap_or_default();
        let mesh = solid.child(0x8013_4100)?;
        let mh = mesh.child(0x0013_4900)?.aligned(16);
        if !(mh.len() >= 0x38 && read_u32(mh, 0x0C) & 1 != 0) {
            return None;
        }
        let count = read_u32(mh, 0x34) as usize;
        let vb = mesh.child(0x0013_4B01)?.payload();
        if vb.len() < count * 60 {
            return None;
        }
        let vertices = vb[..count * 60]
            .chunks_exact(60)
            .map(|v| {
                let f = |o: usize| read_f32(v, o);
                SkinVertex {
                    position: Vec3::new(f(0), f(4), f(8)),
                    normal: Vec3::new(f(12), f(16), f(20)),
                    color: [v[24], v[25], v[26], v[27]],
                    uv: [f(28), f(32)],
                    weights: [f(36), f(40), f(44)],
                    bones: [f(48) as u8, f(52) as u8, f(56) as u8],
                }
            })
            .collect();
        let materials = read_u32(mh, 0x10) as usize;
        let mb = mesh.child(0x0013_4B02)?.payload();
        let ranges: Vec<SkinRange> = mb
            .chunks_exact(0x3C)
            .take(materials)
            .map(|m| SkinRange { texture_slot: m[0x1C], index_count: read_u32(m, 0x0C), first_index: read_u32(m, 0x34), palette: m[0x21..0x34].try_into().unwrap() })
            .collect();
        let ib = mesh.child(0x0013_4B03)?.payload();
        let n = ranges.iter().map(|r| (r.first_index + r.index_count) as usize).max().unwrap_or(0);
        if ib.len() < n * 2 {
            return None;
        }
        let indices: Vec<u16> = (0..n).map(|i| read_u16(ib, i * 2)).collect();
        if indices.iter().any(|&i| i as usize >= count) {
            return None;
        }
        Some(SkinnedSolid { hash: read_u32(h, 0x10), name, textures, vertices, indices, ranges })
    }
}
