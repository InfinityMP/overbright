//! The texture-mod tests' fixtures (a fresh folder, a game texture, a PNG, a ZIP, a TexWizard pack made here),
//! also used by the library's tests that run the launcher and the pack loader on them.

use std::path::PathBuf;

use ob_formats::formats::texture_data::{Blend, PixelFormat, Texture};
use ob_formats::formats::tpf;

/// A fresh folder for one test.
pub fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-texture-mods-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A game texture of `w` × `h` RGBA8 texels of one colour.
pub fn texture(name: &str, w: u32, h: u32, rgba: [u8; 4]) -> Texture {
    Texture {
        name: name.into(),
        hash: ob_formats::formats::hash::bin_hash(name),
        width: w,
        height: h,
        format: PixelFormat::Rgba8,
        mip_count: 1,
        data: rgba.repeat((w * h) as usize).into(),
        palette: Vec::new(),
        alpha_test: false,
        blend: Blend::None,
        rendering_order: 0,
        late_buckets: false,
        scroll: Default::default(),
    }
}

/// A PNG of `w` × `h` texels with a gradient (not the original's pixels).
pub fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x * 16) as u8, (y * 16) as u8, 200, 255]));
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

/// A plain (stored, unencrypted, unmasked) ZIP of `entries` with a
/// comment: what `tpf::read` reads like a TexMod package.
pub fn zip(entries: &[(&str, Vec<u8>)], comment: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let crc = tpf::zip_crc(data);
        let at = out.len() as u32;
        let header = |sig: &[u8], central: bool| {
            let mut h = sig.to_vec();
            if central {
                h.extend(20u16.to_le_bytes());
            }
            h.extend(20u16.to_le_bytes()); // version needed
            h.extend(0u16.to_le_bytes()); // flags
            h.extend(0u16.to_le_bytes()); // stored
            h.extend(0u32.to_le_bytes()); // time, date
            h.extend(crc.to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((name.len() as u16).to_le_bytes());
            h.extend(0u16.to_le_bytes()); // extra
            if central {
                h.extend([0u8; 6]); // comment length, disk, internal attributes
                h.extend(0u32.to_le_bytes()); // external attributes
                h.extend(at.to_le_bytes());
            }
            h.extend(name.as_bytes());
            h
        };
        out.extend(header(b"PK\x03\x04", false));
        out.extend(data);
        central.extend(header(b"PK\x01\x02", true));
    }
    let cd = out.len() as u32;
    out.extend(&central);
    out.extend(b"PK\x05\x06");
    out.extend([0u8; 4]);
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(cd.to_le_bytes());
    out.extend((comment.len() as u16).to_le_bytes());
    out.extend(comment.as_bytes());
    out
}

pub fn key(t: &Texture) -> u32 {
    crate::tpf_import::texmod_hash(t).unwrap()
}

/// A TexWizard pack made here: ROAD_TEST and CAR_TEST paired with the pack's
/// own textures, one pair whose original the game does not have.
pub fn texwizard_files() -> (Vec<u8>, Vec<u8>) {
    let mut road = texture("_ROAD_TEST", 8, 8, [10, 200, 30, 255]);
    road.format = PixelFormat::Bgra8;
    let mut car = texture("_CAR_TEST", 8, 8, [200, 10, 30, 255]);
    car.format = PixelFormat::Bgra8;
    let meta = br#"{
      "textures": [
        [ "ROAD_TEST", "_ROAD_TEST" ],
        [ "CAR_TEST", "_CAR_TEST" ],
        [ "NOT_A_TEXTURE_OF_THE_GAME", "_ROAD_TEST" ],
      ]
    }"#
    .to_vec();
    (meta, ob_formats::formats::texwizard::tpk_bytes(&[road, car]))
}

/// A stand-in for the game's HEADLIGHTGLOW (GLOBALB, P8 128 × 128, TPK
/// byte +0x56 = 2: SRCALPHA / ONE): a dim warm glow fading to black, alpha
/// 254 everywhere, as the stock texture is. 32 × 32 RGBA8 here.
pub fn flare_original() -> Texture {
    let n = 32u32;
    let data: Vec<u8> = (0..n * n)
        .flat_map(|i| {
            let (x, y) = ((i % n) as f32 + 0.5 - n as f32 / 2.0, (i / n) as f32 + 0.5 - n as f32 / 2.0);
            let f = (1.0 - (x * x + y * y).sqrt() / (n as f32 / 2.0)).max(0.0).powi(2);
            [(f * 254.0) as u8, (f * 240.0) as u8, (f * 236.0) as u8, 254]
        })
        .collect();
    Texture { format: PixelFormat::Rgba8, blend: Blend::Additive, data: data.into(), ..texture("HEADLIGHTGLOW", n, n, [0; 4]) }
}

/// How a TexMod flare replacement is stored ([`flare_dds`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlareFormat {
    /// DXT1 without alpha: the black edge is opaque.
    Dxt1Opaque,
    /// DXT1 with its 1-bit alpha: the black edge is transparent.
    Dxt1Alpha,
    /// DXT5: alpha falls off with the glow.
    Dxt5,
    /// Uncompressed A8R8G8B8, the black edge opaque.
    Argb8,
}

pub const FLARE_FORMATS: [FlareFormat; 4] = [FlareFormat::Dxt1Opaque, FlareFormat::Dxt1Alpha, FlareFormat::Dxt5, FlareFormat::Argb8];

/// The replacement's size and the radius past which it is black.
pub const FLARE_SIZE: u32 = 64;
pub const FLARE_EDGE: f32 = 22.0;

/// A replacement flare as a pack author makes one: a small hot white core,
/// a falloff, black from [`FLARE_EDGE`] out to the square's edge, RGBA8
/// with alpha by `format`.
pub fn flare_rgba(format: FlareFormat) -> Vec<u8> {
    let n = FLARE_SIZE;
    (0..n * n)
        .flat_map(|i| {
            let (x, y) = ((i % n) as f32 + 0.5 - n as f32 / 2.0, (i / n) as f32 + 0.5 - n as f32 / 2.0);
            let f = (1.0 - (x * x + y * y).sqrt() / FLARE_EDGE).max(0.0).powi(3);
            let v = (f * 255.0).round() as u8;
            let a = match format {
                FlareFormat::Dxt1Alpha if v == 0 => 0,
                FlareFormat::Dxt5 => v,
                _ => 255,
            };
            [v, v, v, a]
        })
        .collect()
}

/// [`flare_rgba`] as the DDS file a TexMod package carries.
pub fn flare_dds(format: FlareFormat) -> Vec<u8> {
    let (n, rgba) = (FLARE_SIZE, flare_rgba(format));
    let bc = |f: PixelFormat, data| crate::upscale::dds_bytes(&crate::upscale::Encoded { format: f, width: n, height: n, mips: 1, data });
    match format {
        FlareFormat::Dxt1Opaque | FlareFormat::Dxt1Alpha => bc(PixelFormat::Dxt1, crate::upscale::encode_bc1(&rgba, n, n)),
        FlareFormat::Dxt5 => bc(PixelFormat::Dxt5, crate::upscale::encode_bc3(&rgba, n, n)),
        FlareFormat::Argb8 => {
            // DX9 header, DDPF_RGB | DDPF_ALPHAPIXELS, 32 bit, A8R8G8B8 masks.
            let mut h = [0u32; 32];
            h[0] = u32::from_le_bytes(*b"DDS ");
            h[1] = 124;
            h[2] = 0x1 | 0x2 | 0x4 | 0x1000 | 0x8;
            h[3] = n;
            h[4] = n;
            h[5] = n * 4;
            h[19] = 32;
            h[20] = 0x40 | 0x1;
            h[22] = 32;
            h[23] = 0x00FF_0000;
            h[24] = 0x0000_FF00;
            h[25] = 0x0000_00FF;
            h[26] = 0xFF00_0000;
            h[27] = 0x1000;
            let mut out: Vec<u8> = h.iter().flat_map(|v| v.to_le_bytes()).collect();
            out.extend(rgba.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]));
            out
        }
    }
}

/// A TexMod package replacing [`flare_original`] with [`flare_dds`].
pub fn flare_package(format: FlareFormat) -> Vec<u8> {
    zip(&[(&format!("SPEED2.EXE_0x{:08X}.dds", key(&flare_original())), flare_dds(format))], &format!("Flare {format:?}"))
}

/// What the game adds to the screen for a texel of an additive (SRCALPHA /
/// ONE) texture under worldnodepth's pixel shader, `2·tex·v0` with alpha
/// `tex.a·v0.a` (docs/formats/world.md "Light glow sprites"): per channel,
/// 0..1, for vertex colour `v` (the brake light's `128 25 25`, alpha 240).
pub fn additive_contribution(texel: [u8; 4], v: [u8; 4]) -> [f32; 3] {
    let a = (texel[3] as f32 / 255.0) * (v[3] as f32 / 255.0);
    std::array::from_fn(|c| (2.0 * texel[c] as f32 / 255.0 * v[c] as f32 / 255.0).min(1.0) * a)
}
