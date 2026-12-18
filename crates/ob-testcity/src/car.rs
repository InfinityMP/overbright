//! The generated car (issue #92, slice 3): `TESTCAR`, written in the layouts the car loader reads, from numbers in this
//! source. Nothing is derived from the original's files.
//!
//! * `GLOBAL/GLOBALB.BUN`: the car-type table (one handling record), the part database with the car's three parts and the
//!   slot groups. Only what the loader reads for this car; no light materials, no animation table.
//! * `CARS/TESTCAR/GEOMETRY.BIN`: the body solid (paint, glass and trim), the wheel solid and the collision hull `TESTCAR_CV`.
//! * `CARS/TESTCAR/TEXTURES.BIN`: the car's own generated textures. `CARS/TEXTURES.BIN` and `CARS/WHEELS/TEXTURES.BIN`
//!   hold one small texture each, since the loader reads both shared packs.
//!
//! The handling record is a light front-drive coupe's order of magnitude, with tyres of 2.8 g of lateral grip: the
//! engine's route manager works the racing speeds of the AI out for that grip (slice 2 found a 1.4 g car slides wide).

use crate::art;
use crate::chunks::{Out, put_f32, put_u16, put_u32};
use crate::world::{Mesh, write_lit_solid};
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::parts::SLOT_TYPES;
use ob_formats::formats::texwizard::tpk_bytes;

/// The car's type name (and the folder under `CARS/`).
pub const NAME: &str = "TESTCAR";
/// The lateral grip of the tyres in g, which the engine's racing-speed code assumes.
pub const GRIP_G: f32 = 2.8;
/// The body and wheel slots of the part database.
pub const BODY_SLOT: usize = 0;
pub const FRONT_WHEELS: usize = 0x1D;
pub const REAR_WHEELS: usize = 0x1E;

pub const BODY_SOLID: &str = "TESTCAR_BODY_A";
pub const WHEEL_SOLID: &str = "TESTCAR_WHEEL_A";
/// The wheel's radius and width, m.
pub const WHEEL_RADIUS: f32 = 0.3;
pub const WHEEL_WIDTH: f32 = 0.184;
/// The hull's corners, m (x forward, y left, z up): the body block's height from 0, 0.2 m above the road. A hull reaching
/// below that drags on the road in corners and sends the AI wide (measured in the lap test).
pub const HULL: ([f32; 3], [f32; 3]) = ([-2.2, -0.97, 0.0], [2.2, 0.97, 0.62]);

fn put(r: &mut [u8], at: usize, values: &[f32]) {
    for (i, v) in values.iter().enumerate() {
        put_f32(r, at + i * 4, *v);
    }
}

/// The handling record (0x890 bytes) in the car-type table's layout.
pub fn record() -> Vec<u8> {
    let mut r = vec![0u8; crate::CAR_TYPE_SIZE];
    r[..NAME.len()].copy_from_slice(NAME.as_bytes());
    r[0xC0..0xC5].copy_from_slice(b"TESTC");
    put(&mut r, 0x110, &[0.3, 0.0, 0.3]); // centre of mass
    // Wheels: front left, front right, rear right, rear left (x forward, y left, z up), radius, width, face, wide face.
    for (i, (x, y)) in [(1.2, 0.72), (1.2, -0.72), (-1.3, -0.74), (-1.3, 0.74)].into_iter().enumerate() {
        let r0 = 0x120 + i * 0x30;
        put(&mut r, r0, &[x, y, 0.1]);
        put(&mut r, r0 + 0x10, &[WHEEL_RADIUS, WHEEL_WIDTH]);
        let side = if y > 0.0 { 1.0 } else { -1.0 };
        put(&mut r, r0 + 0x1C, &[side * (y.abs() + 0.5 * WHEEL_WIDTH), side * (y.abs() + 0.5 * WHEEL_WIDTH + 0.03)]);
    }
    put(&mut r, 0x1E0, &[12.0, 1.0, 1.0, GRIP_G, 1.2]); // front tyres
    put(&mut r, 0x200, &[12.0, 1.0, 1.0, GRIP_G, 1.2]); // rear tyres
    put(&mut r, 0x220, &[1.1, 3.9, 1.7, 1.3]); // mass (t), length, width, height
    put(&mut r, 0x230, &[0.45]);
    put(&mut r, 0x244, &[1.5]);
    put(&mut r, 0x258, &[1.6]);
    put(&mut r, 0x270, &[2.2]);
    put(&mut r, 0x280, &[4.8, 27.0, 5.1, 5.5, 20.0, 0.16, -0.15, 0.15]); // front suspension
    put(&mut r, 0x2A0, &[5.8, 35.0, 5.6, 5.5, 27.0, 0.165, -0.15, 0.05]); // rear suspension
    put(&mut r, 0x2C0, &[0.8, 500.0, 3.8, 3.8, 0.0, 0.04]); // gearbox: front drive
    put_u32(&mut r, 0x2D8, 5);
    put(&mut r, 0x2DC, &[2.0]); // clutch rate
    put(&mut r, 0x2E0, &[-3.3, 0.0, 3.45, 1.87, 1.36, 1.05, 0.84, 0.0]); // reverse, neutral, five forward
    put(&mut r, 0x300, &[800.0, 6500.0, 7000.0, 0.0006]); // idle, redline, max rpm, crank inertia
    put(&mut r, 0x310, &[0.2, 0.26, 0.3, 0.34, 0.38, 0.36, 0.34, 0.32, 0.27]); // torque, kN m
    put(&mut r, 0x358, &[0.075, 0.16, 0.1]); // closed-throttle drag
    put(&mut r, 0x370, &[0.0, 0.141, 0.145, 0.0, 1.15, 0.47, 0.43, 0.55, 0.0, 2.5, 17.0, 0.0]);
    put(&mut r, 0x3A0, &[125.0]); // top speed, mph
    // Camera table: one far chase view.
    // Traffic: the record's kind 2 and the number of cars of this model each traffic zone allows (the pool draws from it).
    put_u32(&mut r, 0x844, 2);
    r[0x854..0x859].fill(8);
    put_u32(&mut r, 0x720, 1);
    put_u16(&mut r, 0x730, 0);
    put(&mut r, 0x734, &[0.0, 3.0, -8.0]);
    r
}

// ---- meshes ------------------------------------------------------------------------------------------------------

/// A box from `lo` to `hi`: four walls in material `wall`, the top in `top`, the bottom in `bottom`; every face's
/// corners run counter-clockwise seen from outside.
fn block(m: &mut Mesh, lo: [f32; 3], hi: [f32; 3], wall: u8, top: u8, bottom: u8) {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    let uv = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let from = m.idx.len() as u32;
    let walls = [([x0, y0], [x1, y0]), ([x1, y0], [x1, y1]), ([x1, y1], [x0, y1]), ([x0, y1], [x0, y0])];
    for (a, b) in walls {
        m.quad([[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]], uv);
    }
    m.material(wall, from);
    let from = m.idx.len() as u32;
    m.quad([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], uv);
    m.material(top, from);
    let from = m.idx.len() as u32;
    m.quad([[x0, y1, z0], [x1, y1, z0], [x1, y0, z0], [x0, y0, z0]], uv);
    m.material(bottom, from);
}

/// The body: a low block with a glass cabin and a bumper at each end. Material slots: 0 paint, 1 glass, 2 trim.
fn body_mesh() -> Mesh {
    let mut m = Mesh::new();
    block(&mut m, [-2.0, -0.9, 0.0], [2.0, 0.9, 0.5], 0, 0, 2);
    block(&mut m, [-1.1, -0.78, 0.5], [0.7, 0.78, 0.98], 1, 0, 0);
    block(&mut m, [2.0, -0.88, 0.05], [2.1, 0.88, 0.3], 2, 2, 2);
    block(&mut m, [-2.1, -0.88, 0.05], [-2.0, 0.88, 0.3], 2, 2, 2);
    m
}

/// A twelve-sided wheel on the y axis, from y 0 to the width; the tyre (slot 0) round it, the rim (slot 1) outside.
fn wheel_mesh() -> Mesh {
    const N: usize = 12;
    let (r, w) = (WHEEL_RADIUS, WHEEL_WIDTH);
    let ring = |k: usize| {
        let a = std::f32::consts::TAU * (k % N) as f32 / N as f32;
        (r * a.cos(), r * a.sin())
    };
    let mut m = Mesh::new();
    let uv = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let from = m.idx.len() as u32;
    for k in 0..N {
        let ((x0, z0), (x1, z1)) = (ring(k), ring(k + 1));
        m.quad([[x0, 0.0, z0], [x0, w, z0], [x1, w, z1], [x1, 0.0, z1]], uv);
    }
    // The inner cap faces -y.
    for k in (0..N).step_by(2) {
        let (a, b, c) = (ring(k), ring(k + 1), ring(k + 2));
        m.quad([[0.0, 0.0, 0.0], [a.0, 0.0, a.1], [b.0, 0.0, b.1], [c.0, 0.0, c.1]], uv);
    }
    m.material(0, from);
    let from = m.idx.len() as u32;
    // The outer cap faces +y.
    for k in (0..N).step_by(2) {
        let (a, b, c) = (ring(k), ring(k + 1), ring(k + 2));
        m.quad([[0.0, w, 0.0], [c.0, w, c.1], [b.0, w, b.1], [a.0, w, a.1]], uv);
    }
    m.material(1, from);
    m
}

// ---- files -------------------------------------------------------------------------------------------------------

/// The collision hull's volume chunk: the eight corners of [`HULL`] with their links along the box's edges.
fn hull_volume(o: &mut Out) {
    let name = format!("{NAME}_CV");
    let at = o.begin(ob_formats::formats::collision::COLLISION_VOLUMES);
    let mut h = vec![0u8; 28 + 32];
    put_u32(&mut h, 20, 8);
    put_u32(&mut h, 24, bin_hash(&name));
    h[28..28 + name.len()].copy_from_slice(name.as_bytes());
    o.leaf16(0x0003_9200, &h);
    let (lo, hi) = HULL;
    let mut v = Vec::new();
    let mut list = Vec::new();
    for i in 0..8usize {
        let mut r = vec![0u8; 48];
        put_u16(&mut r, 8, 3); // neighbours
        put_u16(&mut r, 0xA, (i * 3) as u16); // first in the list
        put_u16(&mut r, 0xC, i as u16); // the support index it reports
        for (k, c) in (0..3).map(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] }).enumerate() {
            put_f32(&mut r, 16 + k * 4, c);
        }
        v.extend(r);
        for k in 0..3 {
            list.extend(((i ^ (1 << k)) as i16).to_le_bytes());
        }
    }
    o.leaf16(0x0003_9201, &v);
    o.leaf16(0x0003_9202, &list);
    o.end(at);
}

/// `CARS/TESTCAR/GEOMETRY.BIN`.
pub fn geometry() -> Vec<u8> {
    let mut o = Out::default();
    let list = o.begin(0x8013_4000);
    write_lit_solid(&mut o, BODY_SOLID, &body_mesh(), &[art::CAR_PAINT, art::CAR_GLASS, art::CAR_TRIM]);
    write_lit_solid(&mut o, WHEEL_SOLID, &wheel_mesh(), &[art::CAR_TYRE, art::CAR_RIM]);
    o.end(list);
    o.align_chunks(16);
    hull_volume(&mut o);
    o.buf
}

/// The one light material, "DEFAULT" (the car renderer falls back to it for every surface): a soft diffuse light with a
/// little highlight and no environment reflection (0xA0 bytes, the floats from +0x30).
fn default_light_material() -> Vec<u8> {
    let mut r = vec![0u8; 0xA0];
    r[0x14..0x14 + 7].copy_from_slice(b"DEFAULT");
    let rgb = |r: &mut Vec<u8>, at: usize, scale: f32, c: [f32; 3]| put(r, at, &[scale, c[0], c[1], c[2]]);
    rgb(&mut r, 0x30, 1.0, [1.0; 3]); // diffuse minimum (the ambient)
    rgb(&mut r, 0x40, 1.0, [1.6; 3]); // diffuse maximum
    put(&mut r, 0x50, &[1.0, 1.0, 24.0]); // alpha minimum and maximum, specular power
    rgb(&mut r, 0x5C, 1.0, [0.0; 3]); // specular minimum
    rgb(&mut r, 0x6C, 1.0, [0.35; 3]); // specular maximum
    put(&mut r, 0x7C, &[1.0]); // environment power
    r
}

/// `GLOBAL/GLOBALB.BUN`: the car-type table, the part database and the slot groups.
pub fn globalb() -> Vec<u8> {
    let mut o = Out::default();
    o.leaf16(crate::CAR_TYPES, &record());

    // The part database. Strings: one dword-aligned pool ("TC").
    let db = o.begin(0x8003_4602);
    o.leaf(0x0003_4603, &[0u8; 0x3C]);
    o.leaf(0x0003_4606, b"TC\0\0");
    o.leaf(0x0003_460C, &[]);
    o.leaf(0x0003_4605, &[]);
    // Two models of hashed solids (group A: LOD A only; the rest 0xFFFFFFFF).
    let model = |solid: &str| {
        let mut r = vec![0xFFu8; 0x24];
        r[0] = 0; // hashes, not names
        r[1] = 0;
        r[2..4].copy_from_slice(&0xFFFFu16.to_le_bytes());
        put_u32(&mut r, 4, bin_hash(solid));
        r
    };
    let models: Vec<u8> = [model(BODY_SOLID), model(WHEEL_SOLID)].concat();
    o.leaf(0x0003_460A, &models);
    o.leaf(0x0003_460B, &bin_hash(NAME).to_le_bytes());
    // Parts (0x0E bytes): the hash, the part type the slot takes, kind and level 0, the group 0, the name, no attributes,
    // the model. Both wheel slots take the same type when the table says so; one part then serves both.
    let mut parts = Vec::new();
    let mut types = Vec::new();
    for (slot, model_index, part) in
        [(BODY_SLOT, 0u16, "TC_BODY_STOCK"), (FRONT_WHEELS, 1, "TC_WHEELS_STOCK"), (REAR_WHEELS, 1, "TC_WHEELS_STOCK")]
    {
        let kind = SLOT_TYPES[slot];
        if types.contains(&kind) {
            continue;
        }
        types.push(kind);
        let mut r = vec![0u8; 0x0E];
        put_u32(&mut r, 0, bin_hash(part));
        r[4] = kind;
        put_u16(&mut r, 8, 0);
        put_u16(&mut r, 0xA, 0xFFFF);
        put_u16(&mut r, 0xC, model_index);
        parts.extend(r);
    }
    o.leaf(0x0003_4604, &parts);
    o.end(db);

    // Slot groups: every slot takes the car's own parts (0xFFFFFFFF), then nothing; no overrides.
    let mut sg = Vec::new();
    for _ in 0..0xAA {
        sg.extend(0xFFFF_FFFFu32.to_le_bytes());
        sg.extend(0u32.to_le_bytes());
    }
    o.leaf(0x0003_4607, &sg);
    o.leaf(0x0013_5200, &default_light_material());
    crate::shared::presets(&mut o);
    crate::shared::career(&mut o);
    o.buf.extend(crate::ai::data_file());
    o.buf
}

/// Every file of the car, by path below the folder root.
pub fn files() -> Vec<(String, Vec<u8>)> {
    let (cars, wheels) = art::shared_car_textures();
    let global = globalb();
    let mut v = crate::shared::files(&global);
    v.extend([
        ("GLOBAL/GLOBALB.BUN".into(), global),
        (format!("CARS/{NAME}/GEOMETRY.BIN"), geometry()),
        (format!("CARS/{NAME}/TEXTURES.BIN"), tpk_bytes(&art::car_textures())),
        ("CARS/TEXTURES.BIN".into(), tpk_bytes(&cars)),
        ("CARS/WHEELS/TEXTURES.BIN".into(), tpk_bytes(&wheels)),
    ]);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    /// Every triangle of a convex mesh faces away from its middle (counter-clockwise seen from outside).
    fn faces_outward(m: &Mesh) {
        let pts: Vec<Vec3> = m.verts.iter().map(|(p, _)| Vec3::from(*p)).collect();
        let middle = pts.iter().copied().sum::<Vec3>() / pts.len() as f32;
        for t in m.idx.chunks(3) {
            let (a, b, c) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
            let n = (b - a).cross(c - a);
            assert!(n.length() > 1e-6, "a degenerate triangle {t:?}");
            assert!(n.dot((a + b + c) / 3.0 - middle) > 0.0, "triangle {t:?} faces inward");
        }
    }

    #[test]
    fn the_wheel_and_every_block_face_outward() {
        faces_outward(&wheel_mesh());
        for (lo, hi) in [
            ([-2.0, -0.9, 0.0], [2.0, 0.9, 0.5]),
            ([-1.1, -0.78, 0.5], [0.7, 0.78, 0.98]),
            ([2.0, -0.88, 0.05], [2.1, 0.88, 0.3]),
        ] {
            let mut m = Mesh::new();
            block(&mut m, lo, hi, 0, 1, 2);
            faces_outward(&m);
        }
    }

    #[test]
    fn the_record_has_the_grip_the_racing_speeds_assume() {
        let r = record();
        for at in [0x1E0usize, 0x200] {
            assert_eq!(f32::from_le_bytes(r[at + 12..at + 16].try_into().unwrap()), 2.8);
        }
    }
}
