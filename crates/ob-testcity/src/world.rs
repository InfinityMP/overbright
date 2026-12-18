//! The city's track files: four stream sections (a 2 by 2 of 320 m squares around the origin), a square ring road
//! (centre line 160 m from the origin, 16 m wide), box buildings along both sides, lamp posts, a fence round the whole
//! 640 m square. Floors and walls for the collision packs, outlines and visible lists, generated textures.
//!
//! Layout rules the readers expect (docs/formats/world.md): chunks of the original's ids, payloads on 16-byte file
//! boundaries, texture data on a 128-byte boundary, a streaming-section table in the resident file.

use crate::WorldFiles;
use crate::art;
use crate::chunks::{Out, f32s, put_f32, put_u16, put_u32};
use glam::Vec3;
use ob_formats::formats::collision::{CollisionFace, CollisionPack, FLAG_QUAD, FLAG_WALL, face_record};
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::texwizard::tpk_bytes;

/// Half the side of one stream section, metres.
pub const SECTION_HALF: f32 = 160.0;
/// The ring road's centre line (distance from the origin on each axis) and half width.
pub const RING: f32 = 160.0;
pub const ROAD_HALF_WIDTH: f32 = 8.0;
/// Half the side of the whole city; the fence stands there.
pub const CITY_HALF: f32 = 320.0;
/// The fence's height.
pub const FENCE_HEIGHT: f32 = 4.0;
/// The drivable sections A1 to A4.
pub const SECTIONS: [u32; 4] = [101, 102, 103, 104];
/// The shared section (the buildings' and lamps' solids, the textures).
pub const SHARED: u32 = 2401;
/// The detail limit, 20 as in the original.
pub const DETAIL_LIMIT: u32 = 20;

/// Centre of a drivable section (x, y).
pub fn section_centre(i: usize) -> (f32, f32) {
    let (x, y) = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)][i];
    (x * SECTION_HALF, y * SECTION_HALF)
}

/// The section a point belongs to (index into [`SECTIONS`]).
pub fn section_of(x: f32, y: f32) -> usize {
    usize::from(x > 0.0) + 2 * usize::from(y > 0.0)
}

/// One building template: footprint half sizes and height.
pub struct Template {
    pub name: &'static str,
    pub half: (f32, f32),
    pub height: f32,
}

pub const TEMPLATES: [Template; 3] = [
    Template { name: "TC_BUILDING_A", half: (10.0, 10.0), height: 18.0 },
    Template { name: "TC_BUILDING_B", half: (12.0, 8.0), height: 30.0 },
    Template { name: "TC_BUILDING_C", half: (8.0, 8.0), height: 12.0 },
];
pub const LAMP_NAME: &str = "TC_LAMP_POST";
pub const LAMP_HEIGHT: f32 = 8.0;

/// The roadside barriers: a concrete wall beside both edges of the ring road, 0.6 m thick and [`BARRIER_HEIGHT`] high,
/// in pieces of at most 169.5 m so each stands in one stream section.
pub const BARRIER_HEIGHT: f32 = 0.9;
pub const BARRIER_HALF_THICKNESS: f32 = 0.3;
/// How far the barriers stand off the road's edge, m: the AI's racing line runs 7.4 m from the centreline in the corners.
pub const BARRIER_SETBACK: f32 = 1.5;
/// The barriers' distance from the origin on each axis: beside the road's outer edge and beside its inner edge.
pub const BARRIER_OUTER: f32 = RING + ROAD_HALF_WIDTH + BARRIER_SETBACK;
pub const BARRIER_INNER: f32 = RING - ROAD_HALF_WIDTH - BARRIER_SETBACK;
/// The four barrier solids: outer and inner, long in x and long in y.
pub const BARRIER_SOLIDS: [&str; 4] = ["TC_BARRIER_OX", "TC_BARRIER_OY", "TC_BARRIER_IX", "TC_BARRIER_IY"];

/// One barrier piece: its centre and half sizes (xy), and its solid (index into [`BARRIER_SOLIDS`]).
#[derive(Clone, Copy, Debug)]
pub struct Barrier {
    pub x: f32,
    pub y: f32,
    pub half: (f32, f32),
    pub solid: usize,
}

/// Every barrier piece: for the outer then the inner edge, the south, north, west and east sides, each in two halves
/// split where the sections meet (x = 0 or y = 0).
pub fn barriers() -> Vec<Barrier> {
    let mut v = Vec::new();
    for (inner, edge) in [(0usize, BARRIER_OUTER), (1, BARRIER_INNER)] {
        let half = edge / 2.0;
        for side in 0..4 {
            for sign in [-1.0f32, 1.0] {
                let along = sign * half;
                let (x, y, h, solid) = match side {
                    0 => (along, -edge, (half, BARRIER_HALF_THICKNESS), 2 * inner),
                    1 => (along, edge, (half, BARRIER_HALF_THICKNESS), 2 * inner),
                    2 => (-edge, along, (BARRIER_HALF_THICKNESS, half), 2 * inner + 1),
                    _ => (edge, along, (BARRIER_HALF_THICKNESS, half), 2 * inner + 1),
                };
                v.push(Barrier { x, y, half: h, solid });
            }
        }
    }
    v
}

/// One placed prop of the city.
#[derive(Clone, Copy, Debug)]
pub struct Prop {
    /// Template index for a building, `None` for a lamp post.
    pub template: Option<usize>,
    pub x: f32,
    pub y: f32,
}

/// The half sizes of barrier solid `k`.
fn barrier_half(k: usize) -> (f32, f32) {
    let long = if k < 2 { BARRIER_OUTER / 2.0 } else { BARRIER_INNER / 2.0 };
    if k % 2 == 0 { (long, BARRIER_HALF_THICKNESS) } else { (BARRIER_HALF_THICKNESS, long) }
}

fn mix(a: u32, b: u32) -> u32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 13)
}

/// Every building and lamp post, in a fixed order: the four sides of the ring, outer row then inner row, then the lamps.
pub fn props() -> Vec<Prop> {
    let mut v = Vec::new();
    let ts = [-140.0f32, -100.0, -60.0, -20.0, 20.0, 60.0, 100.0, 140.0];
    let mut n = 0u32;
    for side in 0..4 {
        for (row, off) in [190.0f32, 130.0].into_iter().enumerate() {
            for &t in &ts {
                n += 1;
                let template = (mix(n, row as u32) % 3) as usize;
                let (x, y) = match side {
                    0 => (t, -off),
                    1 => (t, off),
                    2 => (-off, t),
                    _ => (off, t),
                };
                v.push(Prop { template: Some(template), x, y });
            }
        }
    }
    let edge = RING + ROAD_HALF_WIDTH + 2.0;
    for t in [-120.0f32, -80.0, -40.0, 40.0, 80.0, 120.0] {
        v.push(Prop { template: None, x: t, y: -edge });
        v.push(Prop { template: None, x: t, y: edge });
        v.push(Prop { template: None, x: -edge, y: t });
        v.push(Prop { template: None, x: edge, y: t });
    }
    v
}

// ---- meshes ------------------------------------------------------------------------------------------------

pub(crate) struct Mesh {
    pub(crate) verts: Vec<([f32; 3], [f32; 2])>,
    pub(crate) idx: Vec<u16>,
    /// (texture slot, first index, index count)
    pub(crate) mats: Vec<(u8, u32, u32)>,
}

impl Mesh {
    pub(crate) fn new() -> Mesh {
        Mesh { verts: Vec::new(), idx: Vec::new(), mats: Vec::new() }
    }

    pub(crate) fn quad(&mut self, c: [[f32; 3]; 4], uv: [[f32; 2]; 4]) {
        let base = self.verts.len() as u16;
        for k in 0..4 {
            self.verts.push((c[k], uv[k]));
        }
        self.idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    pub(crate) fn material(&mut self, slot: u8, from: u32) {
        self.mats.push((slot, from, self.idx.len() as u32 - from));
    }
}

/// A box (no bottom): four walls with material slot 0, the roof with slot 1.
pub(crate) fn box_mesh(hx: f32, hy: f32, h: f32) -> Mesh {
    let mut m = Mesh::new();
    let walls = [([-hx, -hy], [hx, -hy]), ([hx, -hy], [hx, hy]), ([hx, hy], [-hx, hy]), ([-hx, hy], [-hx, -hy])];
    for (a, b) in walls {
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        m.quad(
            [[a[0], a[1], 0.0], [b[0], b[1], 0.0], [b[0], b[1], h], [a[0], a[1], h]],
            [[0.0, h / 16.0], [len / 16.0, h / 16.0], [len / 16.0, 0.0], [0.0, 0.0]],
        );
    }
    m.material(0, 0);
    let from = m.idx.len() as u32;
    m.quad([[-hx, -hy, h], [hx, -hy, h], [hx, hy, h], [-hx, hy, h]], [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    m.material(1, from);
    m
}

fn flat_quad(rect: [f32; 4], z: f32, uv: [[f32; 2]; 4], slot: u8) -> Mesh {
    let [x0, y0, x1, y1] = rect;
    let mut m = Mesh::new();
    m.quad([[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]], uv);
    m.material(slot, 0);
    m
}

pub(crate) fn merge(parts: Vec<Mesh>) -> Mesh {
    let mut out = Mesh::new();
    for p in parts {
        let base = out.verts.len() as u16;
        let first = out.idx.len() as u32;
        out.verts.extend(p.verts);
        out.idx.extend(p.idx.iter().map(|i| i + base));
        out.mats.extend(p.mats.iter().map(|&(s, f, c)| (s, f + first, c)));
    }
    out
}

pub(crate) fn bounds(m: &Mesh) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for (p, _) in &m.verts {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

pub(crate) fn radius(m: &Mesh) -> f32 {
    m.verts.iter().map(|(p, _)| Vec3::from(*p).length()).fold(0.0, f32::max)
}

/// One solid chunk (`0x80134010`) of `mesh` named `name`, using the textures named in `tex`.
pub(crate) fn write_solid(o: &mut Out, name: &str, mesh: &Mesh, tex: &[&str]) {
    write_solid_as(o, name, mesh, tex, false);
}

/// [`write_solid`] as a car's lit mesh (the car shader's flag 0x80, 36-byte vertices with a normal): the car renderer
/// draws no other. The normals are the faces' (the car meshes' faces own their vertices) summed per vertex.
pub(crate) fn write_lit_solid(o: &mut Out, name: &str, mesh: &Mesh, tex: &[&str]) {
    write_solid_as(o, name, mesh, tex, true);
}

fn normals(mesh: &Mesh) -> Vec<[f32; 3]> {
    let mut n = vec![glam::Vec3::ZERO; mesh.verts.len()];
    for t in mesh.idx.chunks_exact(3) {
        let p = |i: u16| glam::Vec3::from(mesh.verts[i as usize].0);
        let f = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
        for &i in t {
            n[i as usize] += f;
        }
    }
    n.into_iter().map(|v| v.try_normalize().unwrap_or(glam::Vec3::Z).to_array()).collect()
}

fn write_solid_as(o: &mut Out, name: &str, mesh: &Mesh, tex: &[&str], lit: bool) {
    let solid = o.begin(0x8013_4010);
    // Header: hash at 0x10, bounds at 0x20 and 0x30, the name at 0xA4.
    let mut h = vec![0u8; 0xA4 + name.len() + 1];
    put_u32(&mut h, 0x10, bin_hash(name));
    let (lo, hi) = bounds(mesh);
    for k in 0..3 {
        put_f32(&mut h, 0x20 + k * 4, lo[k]);
        put_f32(&mut h, 0x30 + k * 4, hi[k]);
    }
    h[0xA4..0xA4 + name.len()].copy_from_slice(name.as_bytes());
    o.leaf16(0x0013_4011, &h);
    let mut t = Vec::new();
    for n in tex {
        t.extend_from_slice(&bin_hash(n).to_le_bytes());
        t.extend_from_slice(&0u32.to_le_bytes());
    }
    o.leaf(0x0013_4012, &t);
    let m = o.begin(0x8013_4100);
    let mut mh = vec![0u8; 0x40];
    put_u32(&mut mh, 0x10, mesh.mats.len() as u32);
    put_u32(&mut mh, 0x34, mesh.verts.len() as u32);
    if lit {
        put_u32(&mut mh, 0x0C, 0x80 | 0x100);
    }
    o.leaf16(0x0013_4900, &mh);
    let mut vb = Vec::new();
    let n = if lit { normals(mesh) } else { Vec::new() };
    for (i, (p, uv)) in mesh.verts.iter().enumerate() {
        f32s(&mut vb, p);
        if lit {
            f32s(&mut vb, &n[i]);
        }
        vb.extend_from_slice(&[255, 255, 255, 255]); // baked colour: white (B, G, R, A)
        f32s(&mut vb, uv);
    }
    o.leaf16(0x0013_4B01, &vb);
    let mut mb = Vec::new();
    for &(slot, first, count) in &mesh.mats {
        let mut r = vec![0u8; 0x3C];
        put_u32(&mut r, 0x0C, count);
        r[0x1C] = slot;
        r[0x20] = 0xFF; // the default light material
        put_u32(&mut r, 0x34, first);
        mb.extend(r);
    }
    o.leaf16(0x0013_4B02, &mb);
    let ib: Vec<u8> = mesh.idx.iter().flat_map(|i| i.to_le_bytes()).collect();
    o.leaf16(0x0013_4B03, &ib);
    o.end(m);
    o.end(solid);
}

// ---- scenery -----------------------------------------------------------------------------------------------

struct Info {
    name: String,
    solid: String,
    radius: f32,
}

struct Inst {
    info: u16,
    pos: [f32; 3],
    half: [f32; 2],
    height: f32,
}

fn write_scenery(o: &mut Out, number: u32, infos: &[Info], insts: &[Inst]) {
    let s = o.begin(0x8003_4100);
    let mut hdr = vec![0u8; 0x20];
    put_u32(&mut hdr, 0x0C, number);
    o.leaf(0x0003_4101, &hdr);
    let mut ib = Vec::new();
    for i in infos {
        let mut r = vec![0u8; 0x44];
        r[..i.name.len()].copy_from_slice(i.name.as_bytes());
        put_u32(&mut r, 0x20, bin_hash(&i.solid));
        put_f32(&mut r, 0x3C, i.radius);
        ib.extend(r);
    }
    o.leaf(0x0003_4102, &ib);
    let mut nb = Vec::new();
    for i in insts {
        let mut r = vec![0u8; 0x40];
        for k in 0..2 {
            put_f32(&mut r, k * 4, i.pos[k] - i.half[k]);
            put_f32(&mut r, 0x0C + k * 4, i.pos[k] + i.half[k]);
        }
        put_f32(&mut r, 8, i.pos[2]);
        put_f32(&mut r, 0x14, i.pos[2] + i.height);
        put_u16(&mut r, 0x18, i.info);
        for k in 0..3 {
            put_f32(&mut r, 0x20 + k * 4, i.pos[k]);
        }
        // Identity, signed 2.13 fixed point: rows are the local axes.
        for (k, v) in [8192i16, 0, 0, 0, 8192, 0, 0, 0, 8192].iter().enumerate() {
            r[0x2C + 2 * k..0x2E + 2 * k].copy_from_slice(&v.to_le_bytes());
        }
        nb.extend(r);
    }
    o.leaf16(0x0003_4103, &nb);
    o.end(s);
}

// ---- collision ---------------------------------------------------------------------------------------------

fn eighths(v: f32) -> i16 {
    (v * 8.0).round() as i16
}

fn face(c: [[f32; 3]; 4], flags: u8) -> CollisionFace {
    let x: [i16; 4] = std::array::from_fn(|i| eighths(c[i][0]));
    let y: [i16; 4] = std::array::from_fn(|i| eighths(c[i][1]));
    // The corner holding the smallest or largest value (the first of equals).
    let pick = |v: &[i16; 4], max: bool| {
        (1..4).fold(0usize, |b, i| if (max && v[i] > v[b]) || (!max && v[i] < v[b]) { i } else { b }) as u8
    };
    let bounds = pick(&x, false) | pick(&y, false) << 2 | pick(&x, true) << 4 | pick(&y, true) << 6;
    CollisionFace {
        vertices: std::array::from_fn(|i| Vec3::new(x[i] as f32 / 8.0, y[i] as f32 / 8.0, c[i][2])),
        corners: 4,
        surface: 0,
        flags,
        group: 0,
        bounds,
        x,
        y,
    }
}

/// A wall from `a` to `b` (xy), `h` high, from z = 0.
fn wall(a: [f32; 2], b: [f32; 2], h: f32) -> CollisionFace {
    face([[a[0], a[1], 0.0], [b[0], b[1], 0.0], [b[0], b[1], h], [a[0], a[1], h]], FLAG_WALL | FLAG_QUAD)
}

fn collision_pack(section: u32, i: usize, props: &[Prop]) -> Vec<u8> {
    let (cx, cy) = section_centre(i);
    let (x0, y0, x1, y1) = (cx - SECTION_HALF, cy - SECTION_HALF, cx + SECTION_HALF, cy + SECTION_HALF);
    let mut faces = vec![face([[x0, y0, 0.0], [x1, y0, 0.0], [x1, y1, 0.0], [x0, y1, 0.0]], FLAG_QUAD)];
    for p in props.iter().filter(|p| section_of(p.x, p.y) == i) {
        let Some(t) = p.template else { continue };
        let (hx, hy) = TEMPLATES[t].half;
        let h = TEMPLATES[t].height;
        let c = [[p.x - hx, p.y - hy], [p.x + hx, p.y - hy], [p.x + hx, p.y + hy], [p.x - hx, p.y + hy]];
        for k in 0..4 {
            faces.push(wall(c[k], c[(k + 1) % 4], h));
        }
    }
    for b in barriers().iter().filter(|b| section_of(b.x, b.y) == i) {
        let (hx, hy) = b.half;
        let c = [[b.x - hx, b.y - hy], [b.x + hx, b.y - hy], [b.x + hx, b.y + hy], [b.x - hx, b.y + hy]];
        for k in 0..4 {
            faces.push(wall(c[k], c[(k + 1) % 4], BARRIER_HEIGHT));
        }
    }
    // The fence: the sides of this section that lie on the city's edge.
    if x0 <= -CITY_HALF {
        faces.push(wall([x0, y1], [x0, y0], FENCE_HEIGHT));
    }
    if x1 >= CITY_HALF {
        faces.push(wall([x1, y0], [x1, y1], FENCE_HEIGHT));
    }
    if y0 <= -CITY_HALF {
        faces.push(wall([x0, y0], [x1, y0], FENCE_HEIGHT));
    }
    if y1 >= CITY_HALF {
        faces.push(wall([x1, y1], [x0, y1], FENCE_HEIGHT));
    }
    // The grid: 32 m cells, row-major from the section's low corner; every face in each cell its box touches (floor
    // first: it is face 0).
    let (w, hgt) = (10usize, 10usize);
    let mut per_cell: Vec<Vec<u16>> = vec![Vec::new(); w * hgt];
    let cell = |v: f32, o: f32, n: usize| (((v - o) / 32.0).floor().max(0.0) as usize).min(n - 1);
    for (n, f) in faces.iter().enumerate() {
        let xs = f.x.map(|v| v as f32 / 8.0);
        let ys = f.y.map(|v| v as f32 / 8.0);
        let lo = |a: [f32; 4]| a.into_iter().fold(f32::MAX, f32::min);
        let hi = |a: [f32; 4]| a.into_iter().fold(f32::MIN, f32::max);
        for cy in cell(lo(ys), y0, hgt)..=cell(hi(ys), y0, hgt) {
            for cx in cell(lo(xs), x0, w)..=cell(hi(xs), x0, w) {
                per_cell[cy * w + cx].push(n as u16);
            }
        }
    }
    let mut refs = Vec::new();
    let mut cells = Vec::new();
    for list in &per_cell {
        cells.push((refs.len() as u16, list.len() as u16));
        refs.extend(list.iter().map(|&f| (f, 0xFFFFu16)));
    }
    CollisionPack {
        section: section as u16,
        pad: 0,
        width: w as u16,
        height: hgt as u16,
        origin: [x0, y0],
        bounds_min: [x0.to_bits(), y0.to_bits(), 0f32.to_bits(), 0],
        bounds_max: [x1.to_bits(), y1.to_bits(), 30f32.to_bits(), 0],
        faces: faces.iter().map(face_record).collect(),
        refs,
        cells,
    }
    .write()
}

// ---- the files ---------------------------------------------------------------------------------------------

/// The road's rectangles (world x0, y0, x1, y1): the four sides of the ring.
fn road_rects() -> [[f32; 4]; 4] {
    let (r, w) = (RING, ROAD_HALF_WIDTH);
    let e = r + w;
    [[-e, -r - w, e, -r + w], [-e, r - w, e, r + w], [-r - w, -e, -r + w, e], [r - w, -e, r + w, e]]
}

/// The pieces of the road inside section `i`, relative to the section's centre; the texture's u runs across the road.
fn road_mesh(i: usize) -> Mesh {
    let (cx, cy) = section_centre(i);
    let mut parts = Vec::new();
    for [x0, y0, x1, y1] in road_rects() {
        let (ax, ay) = (x0.max(cx - SECTION_HALF), y0.max(cy - SECTION_HALF));
        let (bx, by) = (x1.min(cx + SECTION_HALF), y1.min(cy + SECTION_HALF));
        if ax < bx && ay < by {
            let along_y = (x1 - x0) < (y1 - y0);
            let (u0, u1, v0, v1) =
                if along_y { (0.0, 1.0, ay / 8.0, by / 8.0) } else { (0.0, 1.0, ax / 8.0, bx / 8.0) };
            let uv = if along_y {
                [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]
            } else {
                [[v0, u0], [v1, u0], [v1, u1], [v0, u1]]
            };
            parts.push(flat_quad([ax - cx, ay - cy, bx - cx, by - cy], 0.03, uv, 0));
        }
    }
    merge(parts)
}

/// The two track files of the city.
pub fn build() -> WorldFiles {
    let props = props();
    let mut s = Out::default();
    let mut ranges: Vec<(String, u32, usize, usize)> = Vec::new();

    // The shared section: building and lamp solids, then the textures (128-aligned).
    s.align_chunks(16);
    let at = s.buf.len();
    let list = s.begin(0x8013_4000);
    for t in &TEMPLATES {
        write_solid(&mut s, t.name, &box_mesh(t.half.0, t.half.1, t.height), &[art::FACADE, art::ROOF]);
    }
    write_solid(&mut s, LAMP_NAME, &box_mesh(0.25, 0.25, LAMP_HEIGHT), &[art::LAMP, art::LAMP]);
    for (k, name) in BARRIER_SOLIDS.iter().enumerate() {
        let (hx, hy) = barrier_half(k);
        write_solid(&mut s, name, &box_mesh(hx, hy, BARRIER_HEIGHT), &[art::BARRIER, art::BARRIER]);
    }
    s.end(list);
    s.align_chunks(128);
    s.buf.extend(tpk_bytes(&art::textures()));
    ranges.push(("X1".into(), SHARED, at, s.buf.len() - at));

    for (i, &number) in SECTIONS.iter().enumerate() {
        s.align_chunks(16);
        let at = s.buf.len();
        let (cx, cy) = section_centre(i);
        let full = [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]];
        let ground = flat_quad([-SECTION_HALF, -SECTION_HALF, SECTION_HALF, SECTION_HALF], 0.0, full, 0);
        let road = road_mesh(i);
        let (g_name, r_name) = (format!("TC_GROUND_{number}"), format!("TC_ROAD_{number}"));
        let list = s.begin(0x8013_4000);
        write_solid(&mut s, &g_name, &ground, &[art::GRASS]);
        write_solid(&mut s, &r_name, &road, &[art::ASPHALT]);
        s.end(list);
        // Infos: ground, road, the three buildings, the lamp.
        let mut infos = vec![
            Info { name: g_name.clone(), solid: g_name, radius: radius(&ground) },
            Info { name: r_name.clone(), solid: r_name, radius: radius(&road) },
        ];
        for t in &TEMPLATES {
            let r = (t.half.0.powi(2) + t.half.1.powi(2) + t.height.powi(2)).sqrt();
            infos.push(Info { name: t.name.into(), solid: t.name.into(), radius: r });
        }
        infos.push(Info { name: LAMP_NAME.into(), solid: LAMP_NAME.into(), radius: LAMP_HEIGHT });
        for (k, name) in BARRIER_SOLIDS.iter().enumerate() {
            let (hx, hy) = barrier_half(k);
            let r = (hx * hx + hy * hy + BARRIER_HEIGHT * BARRIER_HEIGHT).sqrt();
            infos.push(Info { name: (*name).into(), solid: (*name).into(), radius: r });
        }
        let mut insts = vec![
            Inst { info: 0, pos: [cx, cy, 0.0], half: [SECTION_HALF; 2], height: 0.0 },
            Inst { info: 1, pos: [cx, cy, 0.0], half: [SECTION_HALF; 2], height: 0.03 },
        ];
        for p in props.iter().filter(|p| section_of(p.x, p.y) == i) {
            match p.template {
                Some(t) => insts.push(Inst {
                    info: 2 + t as u16,
                    pos: [p.x, p.y, 0.0],
                    half: [TEMPLATES[t].half.0, TEMPLATES[t].half.1],
                    height: TEMPLATES[t].height,
                }),
                None => insts.push(Inst { info: 5, pos: [p.x, p.y, 0.0], half: [0.25, 0.25], height: LAMP_HEIGHT }),
            }
        }
        for b in barriers().iter().filter(|b| section_of(b.x, b.y) == i) {
            insts.push(Inst {
                info: 6 + b.solid as u16,
                pos: [b.x, b.y, 0.0],
                half: [b.half.0, b.half.1],
                height: BARRIER_HEIGHT,
            });
        }
        write_scenery(&mut s, number, &infos, &insts);
        s.align_chunks(16);
        s.buf.extend(collision_pack(number, i, &props));
        ranges.push((format!("A{}", i + 1), number, at, s.buf.len() - at));
    }

    WorldFiles { track: track_file(&ranges), stream: s.buf }
}

fn track_file(ranges: &[(String, u32, usize, usize)]) -> Vec<u8> {
    let mut t = Out::default();
    let mut table = Vec::new();
    for (name, number, at, size) in ranges {
        let mut r = vec![0u8; 0x50];
        r[..name.len()].copy_from_slice(name.as_bytes());
        put_u32(&mut r, 8, *number);
        put_u32(&mut r, 0x10, 1);
        put_u32(&mut r, 0x14, *at as u32);
        put_u32(&mut r, 0x18, *size as u32);
        table.extend(r);
    }
    t.leaf(0x0003_4110, &table);

    let c = t.begin(0x8003_4150);
    t.leaf(0x0003_4151, &DETAIL_LIMIT.to_le_bytes());
    // Outlines: the section squares.
    let mut outlines = Vec::new();
    for (i, &number) in SECTIONS.iter().enumerate() {
        let (cx, cy) = section_centre(i);
        let (x0, y0, x1, y1) = (cx - SECTION_HALF, cy - SECTION_HALF, cx + SECTION_HALF, cy + SECTION_HALF);
        let mut r = vec![0u8; 36 + 8 * 4];
        put_u16(&mut r, 8, number as u16);
        put_u16(&mut r, 10, 4);
        for (k, v) in [x0, y0, x1, y1].into_iter().enumerate() {
            put_f32(&mut r, 12 + k * 4, v);
        }
        put_f32(&mut r, 28, cx);
        put_f32(&mut r, 32, cy);
        for (k, (x, y)) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].into_iter().enumerate() {
            put_f32(&mut r, 36 + k * 8, x);
            put_f32(&mut r, 40 + k * 8, y);
        }
        outlines.extend(r);
    }
    t.leaf(0x0003_4152, &outlines);
    // Visible lists: every drivable section sees all four and the shared section.
    let mut lists = Vec::new();
    for &number in &SECTIONS {
        let mut r = vec![0u8; 0x14 + 72 * 2];
        put_u32(&mut r, 8, number);
        let vis: Vec<u32> = SECTIONS.iter().copied().chain([SHARED]).collect();
        put_u32(&mut r, 0x10, vis.len() as u32);
        for (k, v) in vis.iter().enumerate() {
            put_u16(&mut r, 0x14 + k * 2, *v as u16);
        }
        lists.extend(r);
    }
    t.leaf(0x0003_4153, &lists);
    t.end(c);
    t.buf
}
