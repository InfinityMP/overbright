//! A small car unit made from placeholder geometry of our own (no original art): the test car of the add-on car
//! loader (docs/modding/add-on-cars.md). Its files are in the original's encoding, so the game's own parsers read
//! them: `GEOMETRY.BIN` holds one solid list with a box body and a flat chassis plate (36-byte lit vertices, the
//! car effect's flags), `TEXTURES.BIN` one texture pack with a two-colour check pattern.
//!
//! The solid list holds only what the clone's parser reads (no list header, no collision volume: the car gets the
//! default hull, as the original gives a car without one).

use std::path::Path;

use ob_asset_format::meshes::doc as id;
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::solid_data::{MESH_FLAG_CAR_SHADER, MESH_FLAG_NORMALS};
use ob_formats::formats::texture_data::{Blend, PixelFormat, Texture};

/// A chunk to lay out: a leaf whose data starts at a 16-byte file offset, a leaf read from its first byte (the hash
/// tables), or a container.
enum Node {
    Leaf(u32, Vec<u8>),
    Plain(u32, Vec<u8>),
    Box(u32, Vec<Node>),
}

impl Node {
    /// The chunk's bytes when it starts at the file offset `at`.
    fn bytes(&self, at: usize) -> Vec<u8> {
        let (id, body) = match self {
            Node::Leaf(id, data) => {
                // `Chunk::aligned(16)` / `payload()` skip to the next 16-byte file offset.
                let mut body = vec![0u8; (16 - (at + 8) % 16) % 16];
                body.extend_from_slice(data);
                (*id, body)
            }
            Node::Plain(id, data) => (*id, data.clone()),
            Node::Box(id, children) => {
                let mut body = Vec::new();
                for c in children {
                    body.extend(c.bytes(at + 8 + body.len()));
                }
                (*id, body)
            }
        };
        let mut out = id.to_le_bytes().to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out
    }
}

fn put_u32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn put_vec3(b: &mut [u8], at: usize, v: [f32; 3]) {
    for (k, x) in v.iter().enumerate() {
        b[at + 4 * k..at + 4 * k + 4].copy_from_slice(&x.to_le_bytes());
    }
}

/// One lit solid named `name`: the quads `faces` (four corners each, counter-clockwise seen from outside, with the
/// face's normal), drawn with the texture `texture`.
fn solid(name: &str, faces: &[([[f32; 3]; 4], [f32; 3])], texture: u32) -> Node {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    let mut vertices = Vec::new();
    let mut indices: Vec<u16> = Vec::new();
    for (corners, normal) in faces {
        let first = (vertices.len() / 36) as u16;
        for (k, p) in corners.iter().enumerate() {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
            let mut v = [0u8; 36];
            put_vec3(&mut v, 0, *p);
            put_vec3(&mut v, 12, *normal);
            v[24..28].copy_from_slice(&[0x80, 0x80, 0x80, 0xFF]);
            let uv = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]][k];
            v[28..32].copy_from_slice(&uv[0].to_le_bytes());
            v[32..36].copy_from_slice(&uv[1].to_le_bytes());
            vertices.extend(v);
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }
    let flags = MESH_FLAG_CAR_SHADER | MESH_FLAG_NORMALS;
    let mut header = vec![0u8; 0xA4 + 32];
    put_u32(&mut header, 0x10, bin_hash(name));
    put_vec3(&mut header, 0x20, lo);
    put_vec3(&mut header, 0x30, hi);
    let n = name.as_bytes();
    header[0xA4..0xA4 + n.len().min(31)].copy_from_slice(&n[..n.len().min(31)]);
    let mut textures = vec![0u8; 8];
    put_u32(&mut textures, 0, texture);
    let mut mesh_header = vec![0u8; 0x38];
    put_u32(&mut mesh_header, 0x0C, flags);
    put_u32(&mut mesh_header, 0x10, 1);
    put_u32(&mut mesh_header, 0x34, (vertices.len() / 36) as u32);
    let mut material = vec![0u8; 0x3C];
    put_u32(&mut material, 0x0C, indices.len() as u32);
    material[0x1C] = 0;
    material[0x20] = 0xFF;
    put_u32(&mut material, 0x34, 0);
    put_u32(&mut material, 0x38, flags);
    Node::Box(
        id::SOLID,
        vec![
            Node::Leaf(id::SOLID_HEADER, header),
            Node::Plain(id::SOLID_TEXTURES, textures),
            Node::Box(
                id::SOLID_MESH,
                vec![
                    Node::Leaf(id::MESH_HEADER, mesh_header),
                    Node::Leaf(id::MESH_VERTICES, vertices),
                    Node::Leaf(id::MESH_RANGES, material),
                    Node::Leaf(id::MESH_INDICES, indices.iter().flat_map(|i| i.to_le_bytes()).collect()),
                ],
            ),
        ],
    )
}

/// The six faces of the box `lo`..`hi`.
fn box_faces(lo: [f32; 3], hi: [f32; 3]) -> Vec<([[f32; 3]; 4], [f32; 3])> {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    vec![
        ([[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]], [1.0, 0.0, 0.0]),
        ([[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]], [-1.0, 0.0, 0.0]),
        ([[x1, y1, z0], [x0, y1, z0], [x0, y1, z1], [x1, y1, z1]], [0.0, 1.0, 0.0]),
        ([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], [0.0, -1.0, 0.0]),
        ([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], [0.0, 0.0, 1.0]),
        ([[x0, y1, z0], [x1, y1, z0], [x1, y0, z0], [x0, y0, z0]], [0.0, 0.0, -1.0]),
    ]
}

/// The names of the sample unit's solids for the car type `name`: the models of a car's stock body part (slot 5,
/// `<NAME>_KIT00_BODY_A`) and of its base part (slot 0, `<NAME>_BASE_A`), so the stock parts an added car copies
/// from a base car (docs/modding/add-on-cars.md) draw them.
pub fn solid_names(name: &str) -> [String; 2] {
    [format!("{name}_KIT00_BODY_A"), format!("{name}_BASE_A")]
}

/// The name of the sample unit's one texture.
pub fn texture_name(name: &str) -> String {
    format!("{name}_SKIN1")
}

/// The sample unit's `GEOMETRY.BIN` for the car type `name`.
pub fn geometry(name: &str) -> Vec<u8> {
    let skin = bin_hash(&texture_name(name));
    let [body, chassis] = solid_names(name);
    let list = Node::Box(
        ob_asset_format::meshes::LIST,
        vec![
            // A car-sized box (car space: x forward, y left, z up, metres).
            solid(&body, &box_faces([-2.1, -0.9, 0.0], [2.1, 0.9, 1.3]), skin),
            solid(&chassis, &box_faces([-1.9, -0.8, -0.1], [1.9, 0.8, 0.0]), skin),
        ],
    );
    list.bytes(0)
}

/// The sample unit's `TEXTURES.BIN`: one 8 × 8 BGRA texture, a check of two greys.
pub fn textures(name: &str) -> Vec<u8> {
    let texture_name = texture_name(name);
    let data: Vec<u8> = (0..64)
        .flat_map(|i| if (i / 8 + i % 8) % 2 == 0 { [0x60, 0x60, 0x60, 0xFF] } else { [0xA0, 0xA0, 0xA0, 0xFF] })
        .collect();
    ob_formats::formats::texwizard::tpk_bytes(&[Texture {
        hash: bin_hash(&texture_name),
        name: texture_name,
        width: 8,
        height: 8,
        format: PixelFormat::Bgra8,
        mip_count: 1,
        data: data.into(),
        palette: Vec::new(),
        alpha_test: false,
        blend: Blend::None,
        rendering_order: 0,
        late_buckets: false,
        scroll: Default::default(),
    }])
}

/// Writes the sample unit of the car type `name` into the folder `dir` (made if needed).
pub fn write(dir: &Path, name: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("GEOMETRY.BIN"), geometry(name))?;
    std::fs::write(dir.join("TEXTURES.BIN"), textures(name))
}
