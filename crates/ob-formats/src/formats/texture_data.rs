//! The data of the game's textures as the engine uses them: the pixels with their format, blending and scrolling, and
//! the top level as RGBA. The parser of the original's texture packs is [`super::texture`]; the open-file reader is in
//! `ob-asset-format` (`textures`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    /// DXT1 / BC1: 8 bytes per 4x4 block, 1-bit alpha.
    Dxt1,
    /// DXT3 / BC2: 16 bytes per block, explicit 4-bit alpha.
    Dxt3,
    /// DXT5 / BC3: 16 bytes per block, interpolated alpha.
    Dxt5,
    /// 8-bit indices into a 256-entry BGRA palette.
    P8,
    /// 32-bit BGRA.
    Bgra8,
    /// 32-bit RGBA, for textures the clone generates itself.
    Rgba8,
    /// BC7: 16 bytes per block. Never in the game's files: only Overbright
    /// texture packs compiled from PNG (`obpack`, docs/modding/texture-packs.md).
    Bc7,
}

impl PixelFormat {
    pub fn is_block_compressed(self) -> bool {
        matches!(self, Self::Dxt1 | Self::Dxt3 | Self::Dxt5 | Self::Bc7)
    }

    /// Bytes for one mip level of the given size.
    pub fn level_size(self, width: u32, height: u32) -> usize {
        // In usize: a 16-bit width and height multiply past u32.
        let (w, h) = (width as usize, height as usize);
        let blocks = w.div_ceil(4) * h.div_ceil(4);
        match self {
            Self::Dxt1 => blocks * 8,
            Self::Dxt3 | Self::Dxt5 | Self::Bc7 => blocks * 16,
            Self::P8 => w * h,
            Self::Bgra8 | Self::Rgba8 => w * h * 4,
        }
    }
}

/// Frame-buffer blending for a texture, exactly as SPEED2.EXE sets it when
/// it binds the texture (function 0x5BCC40, switch on entry byte 0x56).
/// Every blended mode also turns depth writes off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Blend {
    /// 0x56 = 0: no blending.
    None,
    /// 0x56 = 1, and any value without a case of its own: SRCALPHA / INVSRCALPHA.
    Alpha,
    /// 0x56 = 2: SRCALPHA / ONE.
    Additive,
    /// 0x56 = 5: DESTALPHA / INVDESTALPHA.
    DestAlpha,
    /// 0x56 = 6: DESTALPHA / ONE.
    DestAlphaAdditive,
}

/// Texture-coordinate scrolling, as SPEED2.EXE computes it when binding a
/// texture (0x5BCC40 → 0x5B7D50/0x5B7D90 → 0x48B450). With `t` in seconds
/// (EA's 4000 Hz tick counter × 0.00025):
///
/// * kind 0: no offset;
/// * kind 1: `x = t * speed`, offset = `x - trunc(x)`;
/// * kind 2: the same with `t` snapped to whole steps: `x = trunc(t / step) * speed`;
/// * kind 3: a fixed offset, `-fixed / 1024`.
///
/// The offset is added to the UVs by world.efx (`add oT0, v2, TextureOffset`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scroll {
    pub kind: u8,
    /// Entry +0x5A / +0x5C, divided by 1024.
    pub speed: [f32; 2],
    /// Entry +0x58, divided by 256.
    pub step: f32,
    /// Entry +0x5E / +0x60, scaled by -1/1024 (kind 3).
    pub fixed: [f32; 2],
}

impl Scroll {
    pub fn offset(&self, t: f32) -> [f32; 2] {
        let frac = |x: f32| x - x.trunc();
        match self.kind {
            0 => [0.0, 0.0],
            3 => self.fixed,
            kind => {
                let t = if kind == 2 && self.step != 0.0 { (t / self.step).trunc() } else { t };
                [frac(t * self.speed[0]), frac(t * self.speed[1])]
            }
        }
    }
}

/// Alpha-test reference the game uses for cut-out textures (0x5BCC40 passes
/// 95 when entry byte 0x55 is 1).
pub const ALPHA_TEST_REF: u8 = 95;

#[derive(Clone, Debug)]
pub struct Texture {
    pub name: String,
    pub hash: u32,
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    /// Mip levels actually present in `data` (at least 1).
    pub mip_count: u32,
    /// All mip levels, largest first.
    pub data: ob_core::cache::Bytes,
    /// 256 BGRA entries for [`PixelFormat::P8`], empty otherwise.
    pub palette: Vec<u8>,
    /// Entry byte 0x55 == 1: discard texels with alpha <= [`ALPHA_TEST_REF`].
    pub alpha_test: bool,
    pub blend: Blend,
    /// Draw-order bucket (entry byte 0x51); glows use 5.
    pub rendering_order: u8,
    /// Entry byte 0x54: non-zero puts the texture's draws in the second
    /// set of buckets (0x8712F0), flushed after the first (0x870D30) by
    /// 0x5CF430 (see `render`'s draw order).
    pub late_buckets: bool,
    pub scroll: Scroll,
}

impl Texture {
    /// Decode the top mip level to RGBA8 (row-major, `width * height * 4`).
    pub fn decode_rgba(&self) -> Vec<u8> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut rgba = vec![0u8; w * h * 4];
        match self.format {
            PixelFormat::Bgra8 => {
                for (dst, src) in rgba.chunks_exact_mut(4).zip(self.data.chunks_exact(4)) {
                    dst.copy_from_slice(&[src[2], src[1], src[0], src[3]]);
                }
            }
            PixelFormat::Rgba8 => rgba.copy_from_slice(&self.data[..w * h * 4]),
            PixelFormat::P8 => {
                for (dst, &i) in rgba.chunks_exact_mut(4).zip(&self.data) {
                    // A palette shorter than 256 entries (damaged file):
                    // the missing entries are transparent black.
                    let p = self.palette.get(i as usize * 4..i as usize * 4 + 4).unwrap_or(&[0; 4]);
                    dst.copy_from_slice(&[p[2], p[1], p[0], p[3]]);
                }
            }
            PixelFormat::Bc7 => {
                let blocks_x = w.div_ceil(4);
                let mut texels = [0u8; 64];
                for (n, block) in self.data.chunks_exact(16).take(blocks_x * h.div_ceil(4)).enumerate() {
                    block_compression::decode::decode_block_bc7(block, &mut texels, 16);
                    let (bx, by) = ((n % blocks_x) * 4, (n / blocks_x) * 4);
                    for (i, texel) in texels.chunks_exact(4).enumerate() {
                        let (x, y) = (bx + i % 4, by + i / 4);
                        if x < w && y < h {
                            rgba[(y * w + x) * 4..][..4].copy_from_slice(texel);
                        }
                    }
                }
            }
            PixelFormat::Dxt1 | PixelFormat::Dxt3 | PixelFormat::Dxt5 => {
                let block_bytes = if self.format == PixelFormat::Dxt1 { 8 } else { 16 };
                let blocks_x = w.div_ceil(4);
                for (n, block) in self.data.chunks_exact(block_bytes).take(blocks_x * h.div_ceil(4)).enumerate() {
                    let texels = decode_block(self.format, block);
                    let (bx, by) = ((n % blocks_x) * 4, (n / blocks_x) * 4);
                    for (i, texel) in texels.iter().enumerate() {
                        let (x, y) = (bx + i % 4, by + i / 4);
                        if x < w && y < h {
                            rgba[(y * w + x) * 4..][..4].copy_from_slice(texel);
                        }
                    }
                }
            }
        }
        rgba
    }
}

fn rgb565(c: u16) -> [u8; 3] {
    let r = (c >> 11) & 31;
    let g = (c >> 5) & 63;
    let b = c & 31;
    [(r * 255 / 31) as u8, (g * 255 / 63) as u8, (b * 255 / 31) as u8]
}

/// Decode one 4x4 block into 16 RGBA texels.
fn decode_block(format: PixelFormat, block: &[u8]) -> [[u8; 4]; 16] {
    let (alpha, color) = match format {
        PixelFormat::Dxt1 => (None, block),
        _ => (Some(&block[..8]), &block[8..]),
    };
    let c0 = u16::from_le_bytes([color[0], color[1]]);
    let c1 = u16::from_le_bytes([color[2], color[3]]);
    let (a, b) = (rgb565(c0), rgb565(c1));
    let mix = |wa: u32, wb: u32, d: u32| -> [u8; 4] {
        std::array::from_fn(|i| if i == 3 { 255 } else { ((a[i] as u32 * wa + b[i] as u32 * wb) / d) as u8 })
    };
    // DXT1 with c0 <= c1 is the 3-colour + transparent mode; DXT3/5 always
    // use four colours.
    let palette = if c0 > c1 || format != PixelFormat::Dxt1 {
        [mix(1, 0, 1), mix(0, 1, 1), mix(2, 1, 3), mix(1, 2, 3)]
    } else {
        [mix(1, 0, 1), mix(0, 1, 1), mix(1, 1, 2), [0, 0, 0, 0]]
    };
    let bits = u32::from_le_bytes([color[4], color[5], color[6], color[7]]);
    let mut out: [[u8; 4]; 16] = std::array::from_fn(|i| palette[((bits >> (i * 2)) & 3) as usize]);

    match (format, alpha) {
        (PixelFormat::Dxt3, Some(a)) => {
            for (i, texel) in out.iter_mut().enumerate() {
                let nibble = (a[i / 2] >> ((i % 2) * 4)) & 0xF;
                texel[3] = nibble * 17;
            }
        }
        (PixelFormat::Dxt5, Some(a)) => {
            let (a0, a1) = (a[0] as u32, a[1] as u32);
            let table: [u8; 8] = std::array::from_fn(|i| match i {
                0 => a0 as u8,
                1 => a1 as u8,
                _ if a0 > a1 => (((8 - i as u32) * a0 + (i as u32 - 1) * a1) / 7) as u8,
                6 => 0,
                7 => 255,
                _ => (((6 - i as u32) * a0 + (i as u32 - 1) * a1) / 5) as u8,
            });
            let bits = a[2..8].iter().rev().fold(0u64, |acc, &b| (acc << 8) | b as u64);
            for (i, texel) in out.iter_mut().enumerate() {
                texel[3] = table[((bits >> (i * 3)) & 7) as usize];
            }
        }
        _ => {}
    }
    out
}

ob_core::persist!(Texture { name, hash, width, height, format, mip_count, data, palette: pod, alpha_test, blend, rendering_order, late_buckets, scroll });
ob_core::persist!(Scroll { kind, speed, step, fixed });
ob_core::persist_enum!(PixelFormat { Dxt1, Dxt3, Dxt5, P8, Bgra8, Rgba8 });
ob_core::persist_enum!(Blend { None, Alpha, Additive, DestAlpha, DestAlphaAdditive });
