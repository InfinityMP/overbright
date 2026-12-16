//! A solid list as one glTF 2.0 file with its buffer (docs/modding/asset-format/meshes.md §3): the profile's writer
//! ([`write_list`]) and reader ([`read_list`]). The buffer holds the original vertex and index arrays byte for byte;
//! every other header field is in the `OB_solid`, `OB_marker` and `OB_solid_list` extensions.

use super::doc::{Layout, Solid};
use crate::float;
use std::fmt::Write as _;

/// The file's format marker (meshes.md §3.6).
pub const SCHEMA: &str = "ob.mesh/1.0";
const GENERATOR: &str = "overbright-import";

const F32: u32 = 5126;
const U8: u32 = 5121;
const U16: u32 = 5123;

/// Solid header words that are plain `u32` fields: (name, word, default).
pub(super) const HEADER_U32: &[(&str, usize, u32)] = &[
    ("u_0x00", 0, 0),
    ("u_0x04", 1, 0),
    ("u_0x08", 2, 0),
    ("u_0x0c", 3, 0x16),
    ("u_0x18", 6, 0),
    ("u_0x1c", 7, 0),
    ("u_0x2c", 11, 0),
    ("u_0x3c", 15, 0),
    ("u_0x4c", 19, 0),
    ("u_0x5c", 23, 0),
    ("u_0x6c", 27, 0),
    ("u_0x80", 32, 0),
    ("u_0x84", 33, 0),
    ("u_0x88", 34, 0x000E_E580),
    ("u_0x8c", 35, 0x000E_E580),
    ("u_0x90", 36, 0),
    ("u_0x9c", 39, 0),
    ("u_0xa0", 40, 0),
];
/// Solid header words that are `f32` fields (compared by bits): (name, word, default bits).
pub(super) const HEADER_F32: &[(&str, usize, u32)] =
    &[("u_0x7c", 31, 0x3F80_0000), ("u_0x94", 37, 0), ("u_0x98", 38, 0)];
/// The mesh header's `u32` fields: (name, word, default).
pub(super) const MESH_U32: &[(&str, usize, u32)] = &[
    ("u_0x00", 0, 0),
    ("u_0x04", 1, 0),
    ("u_0x08", 2, 0x10),
    ("u_0x14", 5, 0),
    ("u_0x18", 6, 0),
    ("u_0x1c", 7, 0),
    ("u_0x20", 8, 0),
    ("u_0x28", 10, 0),
    ("u_0x2c", 11, 0),
    ("u_0x30", 12, 0),
    ("u_0x38", 14, 0),
    ("u_0x3c", 15, 0),
    ("u_0x40", 16, 0),
];
pub(super) const IDENTITY: [u32; 9] = [0x3F80_0000, 0, 0, 0, 0x3F80_0000, 0, 0, 0, 0x3F80_0000];
/// The words of the axes rows (their padding words are `u_0x4c`, `u_0x5c`, `u_0x6c`).
pub(super) const AXES: [usize; 9] = [16, 17, 18, 20, 21, 22, 24, 25, 26];

fn f(x: u32) -> Result<String, String> {
    let t = float::write_f32(f32::from_bits(x));
    if t.starts_with('"') { Err(format!("the value {t} has no JSON number")) } else { Ok(t) }
}

fn f_list(bits: impl IntoIterator<Item = u32>) -> Result<String, String> {
    let mut s = String::from("[");
    for (i, b) in bits.into_iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&f(b)?);
    }
    s.push(']');
    Ok(s)
}

fn hex32(x: u32) -> String {
    format!("\"0x{x:08X}\"")
}

fn hex_bytes(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2 + 2);
    s.push('"');
    for x in b {
        let _ = write!(s, "{x:02x}");
    }
    s.push('"');
    s
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

fn word(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

struct Bin(Vec<u8>);

impl Bin {
    /// Appends `bytes` at a 16-aligned offset: `(offset, length)`.
    fn add(&mut self, bytes: &[u8]) -> (usize, usize) {
        let at = self.0.len().next_multiple_of(16);
        self.0.resize(at, 0);
        self.0.extend_from_slice(bytes);
        (at, bytes.len())
    }
}

/// Writes a solid list. `bin_uri` names the buffer. Errors when a value has no JSON form (a NaN bound).
pub fn write_list(solids: &[Solid], bin_uri: &str) -> Result<(String, Vec<u8>), String> {
    let mut bin = Bin(Vec::new());
    let mut views = Vec::<String>::new();
    let mut accessors = Vec::<String>::new();
    let mut meshes = Vec::<String>::new();
    let mut nodes = Vec::<String>::new();
    // Node 0 is the root; solids are nodes 1..=n; marker nodes follow.
    let n = solids.len();
    let mut marker_nodes = Vec::<String>::new();
    let mut solid_nodes = Vec::<String>::new();
    for s in solids {
        let m = &s.mesh;
        // A placeholder has no views, accessors or mesh: its node holds the solid's header and tables only.
        let placeholder = m.is_placeholder();
        let stride = m.layout.stride();
        let vcount = m.vertex_count();
        let mesh_index = if placeholder {
            None
        } else {
            let (vo, vl) = bin.add(&m.vertices);
            let vview = views.len();
            views.push(format!(
                "{{\"buffer\":0,\"byteOffset\":{vo},\"byteLength\":{vl},\"byteStride\":{stride},\"target\":34962}}"
            ));
            let (io, il) = bin.add(&m.indices);
            let iview = views.len();
            views.push(format!("{{\"buffer\":0,\"byteOffset\":{io},\"byteLength\":{il},\"target\":34963}}"));
            // Vertex attributes.
            let mut attrs = Vec::<(String, usize)>::new();
            let mut lo = [f32::INFINITY; 3];
            let mut hi = [f32::NEG_INFINITY; 3];
            for v in m.vertices.chunks_exact(stride) {
                for k in 0..3 {
                    let x = f32::from_le_bytes([v[k * 4], v[k * 4 + 1], v[k * 4 + 2], v[k * 4 + 3]]);
                    if !x.is_finite() {
                        return Err(format!("solid {} has a vertex position that is not finite", s.name));
                    }
                    lo[k] = lo[k].min(x);
                    hi[k] = hi[k].max(x);
                }
            }
            let mut acc = |attr: &str, off: usize, ct: u32, ty: &str, extra: String| {
                attrs.push((attr.to_string(), accessors.len()));
                accessors.push(format!(
                    "{{\"bufferView\":{vview},\"byteOffset\":{off},\"componentType\":{ct},\"count\":{vcount},\"type\":\"{ty}\"{extra}}}"
                ));
            };
            let bounds = format!(",\"min\":{},\"max\":{}", f_list(lo.map(f32::to_bits))?, f_list(hi.map(f32::to_bits))?);
            acc("POSITION", 0, F32, "VEC3", bounds);
            let (color, uv) = match m.layout {
                Layout::World24 => (12, 16),
                Layout::Lit36 | Layout::Skinned60 => (24, 28),
            };
            if m.layout != Layout::World24 {
                acc("NORMAL", 12, F32, "VEC3", String::new());
            }
            acc("_COLOR_BGRA", color, U8, "VEC4", ",\"normalized\":true".into());
            acc("TEXCOORD_0", uv, F32, "VEC2", String::new());
            if m.layout == Layout::Skinned60 {
                acc("_WEIGHTS3", 36, F32, "VEC3", String::new());
                acc("_BONES3", 48, F32, "VEC3", String::new());
            }
            // Primitives: one per draw range that draws.
            let mut prims = Vec::<String>::new();
            for (k, r) in m.ranges.iter().enumerate() {
                let (count, first) = (word(r, 0x0C), word(r, 0x34));
                if count == 0 {
                    continue;
                }
                let a = accessors.len();
                accessors.push(format!(
                    "{{\"bufferView\":{iview},\"byteOffset\":{},\"componentType\":{U16},\"count\":{count},\"type\":\"SCALAR\"}}",
                    u64::from(first) * 2
                ));
                let at: Vec<String> = attrs.iter().map(|(n, i)| format!("\"{n}\":{i}")).collect();
                prims.push(format!(
                    "{{\"attributes\":{{{}}},\"indices\":{a},\"mode\":4,\"extras\":{{\"ob_range\":{k}}}}}",
                    at.join(",")
                ));
            }
            let mesh_index = meshes.len();
            meshes.push(format!("{{\"name\":{},\"primitives\":[{}]}}", json_str(&s.name), prims.join(",")));
            Some(mesh_index)
        };
        // Extra chunks.
        let mut extras = Vec::<String>::new();
        for (id, body) in &s.extras {
            if body.len() > 64 {
                let (o, l) = bin.add(body);
                extras.push(format!("{{\"id\":{},\"bufferView\":{}}}", hex32(*id), views.len()));
                views.push(format!("{{\"buffer\":0,\"byteOffset\":{o},\"byteLength\":{l}}}"));
            } else {
                extras.push(format!("{{\"id\":{},\"bytes\":{}}}", hex32(*id), hex_bytes(body)));
            }
        }
        // The OB_solid extension.
        let h = &s.header;
        let mut e = String::new();
        let _ = write!(e, "\"hash\":{},\"layout\":\"{}\"", hex32(h[4]), if placeholder { "none" } else { m.layout.name() });
        if s.name_truncated {
            e.push_str(",\"name_truncated\":true");
        }
        let _ = write!(
            e,
            ",\"bbox_min\":{},\"bbox_max\":{}",
            f_list(h[8..11].iter().copied())?,
            f_list(h[12..15].iter().copied())?
        );
        if AXES.iter().map(|&i| h[i]).ne(IDENTITY) {
            let _ = write!(e, ",\"axes\":{}", f_list(AXES.iter().map(|&i| h[i]))?);
        }
        if h[28..31] != [0, 0, 0] {
            let _ = write!(e, ",\"translation\":{}", f_list(h[28..31].iter().copied())?);
        }
        let _ = write!(e, ",\"triangle_count\":{}", h[5]);
        for &(name, i, d) in HEADER_U32 {
            if h[i] != d {
                let _ = write!(e, ",\"{name}\":{}", h[i]);
            }
        }
        for &(name, i, d) in HEADER_F32 {
            if h[i] != d {
                let _ = write!(
                    e,
                    ",\"{name}\":{}",
                    if f32::from_bits(h[i]).is_finite() { f(h[i])? } else { float::bits32(f32::from_bits(h[i])) }
                );
            }
        }
        let w = &m.words;
        let _ = write!(e, ",\"mesh\":{{\"flags\":{}", w[3]);
        if w[9] != h[5] {
            let _ = write!(e, ",\"triangle_count\":{}", w[9]);
        }
        for &(name, i, d) in MESH_U32 {
            if w[i] != d {
                let _ = write!(e, ",\"{name}\":{}", w[i]);
            }
        }
        e.push('}');
        let tex: Vec<String> = s.textures.iter().map(|&t| hex32(t)).collect();
        let _ = write!(e, ",\"textures\":[{}]", tex.join(","));
        if let Some(l) = &s.light_materials {
            let v: Vec<String> = l.iter().map(|&t| hex32(t)).collect();
            let _ = write!(e, ",\"light_materials\":[{}]", v.join(","));
        }
        let mut ranges = Vec::<String>::new();
        for r in &m.ranges {
            let mut d = format!(
                "{{\"bbox_min\":{},\"bbox_max\":{},\"index_count\":{},\"first_index\":{},\"texture_slot\":{}",
                f_list((0..3).map(|k| word(r, k * 4)))?,
                f_list((0..3).map(|k| word(r, 0x10 + k * 4)))?,
                word(r, 0x0C),
                word(r, 0x34),
                r[0x1C]
            );
            if r[0x1D..0x20] != [0, 0, 0] {
                let _ = write!(d, ",\"u_0x1d\":{}", hex_bytes(&r[0x1D..0x20]));
            }
            if r[0x20] != 0xFF {
                let _ = write!(d, ",\"light_material\":{}", r[0x20]);
            }
            if r[0x21..0x34].iter().any(|&b| b != 0) {
                let _ = write!(d, ",\"palette\":{}", hex_bytes(&r[0x21..0x34]));
            }
            if word(r, 0x38) != 0 {
                let _ = write!(d, ",\"flags\":{}", word(r, 0x38));
            }
            d.push('}');
            ranges.push(d);
        }
        let _ = write!(e, ",\"draw_ranges\":[{}]", ranges.join(","));
        if !extras.is_empty() {
            let _ = write!(e, ",\"extra_chunks\":[{}]", extras.join(","));
        }
        // Marker nodes.
        let mut kids = Vec::<usize>::new();
        if let Some(ms) = &s.markers {
            for mk in ms {
                kids.push(1 + n + marker_nodes.len());
                let mut x = format!("\"hash\":{}", hex32(mk.hash));
                if mk.kind != 0 {
                    let _ = write!(x, ",\"kind\":{}", mk.kind);
                }
                if mk.u_0x08 != 0 {
                    let _ = write!(x, ",\"u_0x08\":{}", mk.u_0x08);
                }
                if mk.u_0x0c != 0 {
                    let _ = write!(x, ",\"u_0x0c\":{}", mk.u_0x0c);
                }
                marker_nodes.push(format!(
                    "{{\"name\":\"0x{:08X}\",\"matrix\":{},\"extensions\":{{\"OB_marker\":{{{x}}}}}}}",
                    mk.hash,
                    f_list(mk.matrix)?
                ));
            }
        }
        let kids_s = if kids.is_empty() {
            String::new()
        } else {
            format!(",\"children\":[{}]", kids.iter().map(usize::to_string).collect::<Vec<_>>().join(","))
        };
        solid_nodes.push(format!(
            "{{\"name\":{}{}{kids_s},\"extensions\":{{\"OB_solid\":{{{e}}}}}}}",
            json_str(&s.name),
            mesh_index.map_or(String::new(), |i| format!(",\"mesh\":{i}"))
        ));
    }
    let root_kids: Vec<String> = (1..=n).map(|i| i.to_string()).collect();
    nodes.push(format!(
        "{{\"name\":\"OB_Z_UP\",\"rotation\":[-0.70710677,0.0,0.0,0.70710677],\"children\":[{}]}}",
        root_kids.join(",")
    ));
    nodes.extend(solid_nodes);
    nodes.extend(marker_nodes);
    let json = format!(
        "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"{GENERATOR} {}\"}},\"extensionsUsed\":[\"OB_marker\",\"OB_solid\",\"OB_solid_list\"],\
\"buffers\":[{{\"uri\":{},\"byteLength\":{}}}],\"bufferViews\":[{}],\"accessors\":[{}],\"meshes\":[{}],\"nodes\":[{}],\
\"scene\":0,\"scenes\":[{{\"nodes\":[0],\"extensions\":{{\"OB_solid_list\":{{\"schema\":\"{SCHEMA}\"}}}}}}]}}\n",
        env!("CARGO_PKG_VERSION"),
        json_str(bin_uri),
        bin.0.len(),
        views.join(","),
        accessors.join(","),
        meshes.join(","),
        nodes.join(",")
    );
    Ok((json, bin.0))
}

// ---- reading: see read.rs ----
pub use super::read::read_list;
