//! The city's textures: patterns computed from the pixel position and a fixed integer hash. Our own work, no source image.

use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::texture::{Blend, PixelFormat, Scroll, Texture};

pub const ASPHALT: &str = "TC_ASPHALT";
pub const GRASS: &str = "TC_GRASS";
pub const FACADE: &str = "TC_FACADE";
pub const ROOF: &str = "TC_ROOF";
pub const LAMP: &str = "TC_LAMP";
pub const BARRIER: &str = "TC_BARRIER";

/// A deterministic hash of three integers (a small integer mixer; the same on every system).
fn mix(a: u32, b: u32, c: u32) -> u32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77) ^ c.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// 64 by 64 texels, one mip level, BGRA bytes.
fn make(name: &str, seed: u32, pixel: impl Fn(u32, u32, u32) -> [u8; 3]) -> Texture {
    let n = 64;
    let mut data = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let [r, g, b] = pixel(x, y, mix(x, y, seed));
            data.extend_from_slice(&[b, g, r, 255]);
        }
    }
    Texture {
        name: name.into(),
        hash: bin_hash(name),
        width: n,
        height: n,
        format: PixelFormat::Rgba8,
        mip_count: 1,
        data: data.into(),
        palette: Vec::new(),
        alpha_test: false,
        blend: Blend::None,
        rendering_order: 0,
        late_buckets: false,
        scroll: Scroll::default(),
    }
}

fn grey(base: i32, noise: u32, spread: i32) -> u8 {
    (base + (noise & 0xFF) as i32 * spread / 256 - spread / 2).clamp(0, 255) as u8
}

/// The textures of the city, in a fixed order. The engine's world shader brightens its textures (the original's art is
/// authored dark), so these are made half as bright as they are meant to look.
pub fn textures() -> Vec<Texture> {
    let mut v = raw_textures();
    for t in &mut v {
        let halved: Vec<u8> = t.data.chunks_exact(4).flat_map(|p| [p[0] / 2, p[1] / 2, p[2] / 2, p[3]]).collect();
        t.data = halved.into();
    }
    v
}

fn raw_textures() -> Vec<Texture> {
    vec![
        // Dark grey asphalt with a dashed centre line.
        make(ASPHALT, 1, |x, y, h| {
            let g = grey(70, h, 24);
            if (30..34).contains(&x) && (y / 8) % 2 == 0 { [214, 190, 70] } else { [g, g, g + 4] }
        }),
        make(GRASS, 2, |_, _, h| [grey(60, h, 30), grey(110, h >> 8, 40), grey(54, h >> 16, 24)]),
        // A pale wall with a grid of dark windows.
        make(FACADE, 3, |x, y, h| {
            let window = (x % 16) >= 4 && (x % 16) < 12 && (y % 16) >= 5 && (y % 16) < 13;
            if window {
                [28, 40, 64 + (h & 15) as u8]
            } else {
                [grey(176, h, 18), grey(170, h >> 8, 18), grey(160, h >> 16, 18)]
            }
        }),
        make(ROOF, 4, |_, _, h| [grey(96, h, 20), grey(88, h >> 8, 20), grey(84, h >> 16, 20)]),
        make(LAMP, 5, |_, _, h| [grey(150, h, 10), grey(150, h >> 8, 10), grey(156, h >> 16, 10)]),
        // Pale concrete with a red band along its length.
        make(BARRIER, 6, |_, y, h| {
            if (24..40).contains(&y) {
                [grey(190, h, 12), grey(40, h >> 8, 12), grey(36, h >> 16, 12)]
            } else {
                [grey(168, h, 14), grey(166, h >> 8, 14), grey(160, h >> 16, 14)]
            }
        }),
    ]
}

pub const CAR_PAINT: &str = "TC_CAR_PAINT";
pub const CAR_GLASS: &str = "TC_CAR_GLASS";
pub const CAR_TRIM: &str = "TC_CAR_TRIM";
pub const CAR_TYRE: &str = "TC_CAR_TYRE";
pub const CAR_RIM: &str = "TC_CAR_RIM";
pub const SHARED_CARS: &str = "TC_CARS_SHARED";
pub const SHARED_WHEELS: &str = "TC_WHEELS_SHARED";

/// The generated car's own textures (`CARS/TESTCAR/TEXTURES.BIN`), in a fixed order.
pub fn car_textures() -> Vec<Texture> {
    vec![
        // A mid blue with a pale stripe down the middle.
        make(CAR_PAINT, 11, |x, _, h| {
            if (28..36).contains(&x) {
                [226, 226, 214]
            } else {
                [grey(36, h, 10), grey(78, h >> 8, 12), grey(150, h >> 16, 14)]
            }
        }),
        make(CAR_GLASS, 12, |_, y, h| {
            [grey(34 + y as i32 / 3, h, 6), grey(46 + y as i32 / 3, h >> 8, 6), grey(60 + y as i32 / 3, h >> 16, 6)]
        }),
        make(CAR_TRIM, 13, |_, _, h| [grey(40, h, 8), grey(40, h >> 8, 8), grey(44, h >> 16, 8)]),
        make(CAR_TYRE, 14, |_, _, h| [grey(26, h, 10), grey(26, h >> 8, 10), grey(28, h >> 16, 10)]),
        make(CAR_RIM, 15, |x, y, h| {
            let (dx, dy) = (x as i32 - 32, y as i32 - 32);
            if dx * dx + dy * dy < 120 {
                [grey(120, h, 10), grey(120, h >> 8, 10), grey(126, h >> 16, 10)]
            } else {
                [grey(190, h, 14), grey(190, h >> 8, 14), grey(196, h >> 16, 14)]
            }
        }),
    ]
}

/// One small texture for each of the two shared car packs the car loader reads (`CARS/TEXTURES.BIN`,
/// `CARS/WHEELS/TEXTURES.BIN`); the generated car uses neither.
pub fn shared_car_textures() -> (Vec<Texture>, Vec<Texture>) {
    (
        vec![make(SHARED_CARS, 21, |_, _, h| [grey(128, h, 20); 3])],
        vec![make(SHARED_WHEELS, 22, |_, _, h| [grey(100, h, 20); 3])],
    )
}
