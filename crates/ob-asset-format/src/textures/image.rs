//! The image items of the textures kind (docs/modding/asset-format/textures.md §3.3): one file per texture that holds
//! the original's bytes unchanged, in a form every paint program opens.
//!
//! - **DDS** (a legacy DX9 header, 128 bytes): `DXT1`, `DXT3` and `DXT5` blocks as the pack holds them, 32-bit
//!   A8R8G8B8 texels, and 8-bit palettised images (`DDPF_PALETTEINDEXED8`, the 1,024-byte palette of 256 entries
//!   B, G, R, A right after the header, as D3DX writes it). Every level of the chain, largest first.
//! - **PNG** (8-bit, not interlaced): a one-level 32-bit texture as RGBA, a one-level palettised one as an indexed
//!   image (`PLTE` holds the palette's R, G, B, `tRNS` its alpha), so the indices and the palette come back as they
//!   were.
//!
//! The reader accepts exactly what the writer makes (and refuses everything else with `TEX.11` or `TEX.12`): a
//! damaged or foreign file is a refusal, never a guess.

use ob_formats::formats::texture::PixelFormat;

/// A decoded image item: the texture's bytes as the engine holds them (`Texture::data`, `Texture::palette`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Img {
    pub format: PixelFormat,
    pub width: u32,
    pub height: u32,
    /// Levels present.
    pub mips: u32,
    /// All levels, largest first.
    pub data: Vec<u8>,
    /// 1,024 bytes (256 × B, G, R, A) for `P8`, empty otherwise.
    pub palette: Vec<u8>,
}

/// The sides of the sides of a level `n` of a `w` × `h` image.
pub fn level_dims(w: u32, h: u32, n: u32) -> (u32, u32) {
    ((w >> n).max(1), (h >> n).max(1))
}

/// Bytes of the first `mips` levels.
pub fn chain_size(format: PixelFormat, w: u32, h: u32, mips: u32) -> usize {
    (0..mips)
        .map(|n| {
            let (lw, lh) = level_dims(w, h, n);
            format.level_size(lw, lh)
        })
        .sum()
}

/// The extension of the item a texture is written as.
pub fn extension(format: PixelFormat, mips: u32) -> &'static str {
    match format {
        PixelFormat::P8 | PixelFormat::Bgra8 if mips == 1 => "png",
        _ => "dds",
    }
}

/// The extension of the item a texture of a pack is written as: `ktx2` (Zstandard levels) for an image of a
/// block-compressed pack that holds at least [`super::ktx2::MIN_COMPRESSED`] bytes, else [`extension`]. The plain packs'
/// images and the small ones stay as they were: stored, read in place.
pub fn extension_in(compressed_pack: bool, img: &Img) -> &'static str {
    if compressed_pack && img.data.len() >= super::ktx2::MIN_COMPRESSED { "ktx2" } else { extension(img.format, img.mips) }
}

/// [`write`] for an item whose extension [`extension_in`] chose.
pub fn write_in(compressed_pack: bool, img: &Img) -> Result<Vec<u8>, String> {
    if extension_in(compressed_pack, img) == "ktx2" { super::ktx2::write(img, true) } else { write(img) }
}

fn tex11(msg: impl std::fmt::Display) -> String {
    format!("TEX.11 {msg}")
}

// ---- DDS ----------------------------------------------------------------------------------------------------------

const DDS_MAGIC: &[u8; 4] = b"DDS ";
const DDSD_REQUIRED: u32 = 0x1 | 0x2 | 0x4 | 0x1000;
const DDSD_PITCH: u32 = 0x8;
const DDSD_MIPMAPCOUNT: u32 = 0x2_0000;
const DDSD_LINEARSIZE: u32 = 0x8_0000;
const DDPF_ALPHAPIXELS: u32 = 0x1;
const DDPF_FOURCC: u32 = 0x4;
const DDPF_PALETTEINDEXED8: u32 = 0x20;
const DDPF_RGB: u32 = 0x40;
const DDSCAPS_COMPLEX: u32 = 0x8;
const DDSCAPS_TEXTURE: u32 = 0x1000;
const DDSCAPS_MIPMAP: u32 = 0x40_0000;
const HEADER: usize = 128;

fn put(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn fourcc(format: PixelFormat) -> Option<&'static [u8; 4]> {
    match format {
        PixelFormat::Dxt1 => Some(b"DXT1"),
        PixelFormat::Dxt3 => Some(b"DXT3"),
        PixelFormat::Dxt5 => Some(b"DXT5"),
        _ => None,
    }
}

pub fn write_dds(img: &Img) -> Result<Vec<u8>, String> {
    let mut b = Vec::with_capacity(HEADER + img.palette.len() + img.data.len());
    b.extend_from_slice(DDS_MAGIC);
    put(&mut b, 124);
    let mut flags = DDSD_REQUIRED;
    flags |= if fourcc(img.format).is_some() { DDSD_LINEARSIZE } else { DDSD_PITCH };
    if img.mips > 1 {
        flags |= DDSD_MIPMAPCOUNT;
    }
    put(&mut b, flags);
    put(&mut b, img.height);
    put(&mut b, img.width);
    put(
        &mut b,
        match img.format {
            PixelFormat::P8 => img.width,
            PixelFormat::Bgra8 => img.width * 4,
            f => f.level_size(img.width, img.height) as u32,
        },
    );
    put(&mut b, 0); // depth
    put(&mut b, if img.mips > 1 { img.mips } else { 0 });
    b.resize(b.len() + 44, 0); // reserved
    put(&mut b, 32);
    let (pf, cc, bits, masks) = match img.format {
        PixelFormat::Dxt1 | PixelFormat::Dxt3 | PixelFormat::Dxt5 => {
            (DDPF_FOURCC, *fourcc(img.format).unwrap(), 0, [0; 4])
        }
        PixelFormat::Bgra8 => (DDPF_RGB | DDPF_ALPHAPIXELS, [0; 4], 32, [0x00FF_0000, 0xFF00, 0xFF, 0xFF00_0000]),
        PixelFormat::P8 => (DDPF_PALETTEINDEXED8, [0; 4], 8, [0; 4]),
        f => return Err(format!("TEX.12 {f:?} is not a game format")),
    };
    put(&mut b, pf);
    b.extend_from_slice(&cc);
    put(&mut b, bits);
    for m in masks {
        put(&mut b, m);
    }
    let mut caps = DDSCAPS_TEXTURE;
    if img.mips > 1 {
        caps |= DDSCAPS_COMPLEX | DDSCAPS_MIPMAP;
    }
    put(&mut b, caps);
    b.resize(HEADER, 0);
    if img.format == PixelFormat::P8 {
        if img.palette.len() != 1024 {
            return Err(tex11("a palettised image needs its 1,024-byte palette"));
        }
        b.extend_from_slice(&img.palette);
    }
    b.extend_from_slice(&img.data);
    Ok(b)
}

fn le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// A DDS item as it lies in its bytes: the texture's format and sides and where its palette and levels are, so that
/// a loader can hand out the levels in place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DdsView {
    pub format: PixelFormat,
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    pub palette: std::ops::Range<usize>,
    pub data: std::ops::Range<usize>,
}

pub fn read_dds(b: &[u8]) -> Result<Img, String> {
    let v = view_dds(b)?;
    Ok(Img {
        format: v.format,
        width: v.width,
        height: v.height,
        mips: v.mips,
        data: b[v.data].to_vec(),
        palette: b[v.palette].to_vec(),
    })
}

/// [`read_dds`] without the copy: the same checks, the places of the palette and the levels.
pub fn view_dds(b: &[u8]) -> Result<DdsView, String> {
    if b.len() < HEADER || &b[..4] != DDS_MAGIC || le(b, 4) != 124 || le(b, 76) != 32 {
        return Err(tex11("not a DDS file (or a truncated header)"));
    }
    let flags = le(b, 8);
    if flags & DDSD_REQUIRED != DDSD_REQUIRED {
        return Err(tex11("a DDS header without size and pixel format"));
    }
    let (height, width, depth) = (le(b, 12), le(b, 16), le(b, 24));
    if width == 0 || height == 0 || width > 8192 || height > 8192 || depth > 1 {
        return Err(tex11(format!("a {width} x {height} x {depth} image (1 to 8,192 a side, no volume)")));
    }
    let mips = if flags & DDSD_MIPMAPCOUNT != 0 { le(b, 28) } else { 1 };
    let full = 32 - width.max(height).leading_zeros();
    if mips == 0 || mips > full {
        return Err(tex11(format!("{mips} levels for a {width} x {height} image (at most {full})")));
    }
    if le(b, 108) & 0x200 != 0 || le(b, 112) != 0 {
        return Err(format!("TEX.12 a cube map or volume DDS"));
    }
    let (pf, cc, bits) = (le(b, 80), &b[84..88], le(b, 88));
    let masks = [le(b, 92), le(b, 96), le(b, 100), le(b, 104)];
    let format = if pf & DDPF_FOURCC != 0 {
        match cc {
            b"DXT1" => PixelFormat::Dxt1,
            b"DXT3" => PixelFormat::Dxt3,
            b"DXT5" => PixelFormat::Dxt5,
            _ => return Err(format!("TEX.12 the DDS pixel format {:?}", String::from_utf8_lossy(cc))),
        }
    } else if pf == DDPF_PALETTEINDEXED8 && bits == 8 {
        PixelFormat::P8
    } else if pf == DDPF_RGB | DDPF_ALPHAPIXELS && bits == 32 && masks == [0x00FF_0000, 0xFF00, 0xFF, 0xFF00_0000] {
        PixelFormat::Bgra8
    } else {
        return Err("TEX.12 a DDS pixel format other than DXT1, DXT3, DXT5, A8R8G8B8 and P8".into());
    };
    let pal = if format == PixelFormat::P8 { 1024 } else { 0 };
    let want = chain_size(format, width, height, mips);
    if b.len() != HEADER + pal + want {
        return Err(tex11(format!("{} bytes where the header's levels need {}", b.len(), HEADER + pal + want)));
    }
    Ok(DdsView { format, width, height, mips, palette: HEADER..HEADER + pal, data: HEADER + pal..b.len() })
}

// ---- PNG ----------------------------------------------------------------------------------------------------------

pub fn write_png(img: &Img) -> Result<Vec<u8>, String> {
    if img.mips != 1 {
        return Err(tex11("a PNG holds one level"));
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width, img.height);
        enc.set_depth(png::BitDepth::Eight);
        // A fixed setting, so that the same texture is the same file on every machine.
        enc.set_compression(png::Compression::Fast);
        enc.set_filter(png::Filter::NoFilter);
        let pixels: Vec<u8>;
        match img.format {
            PixelFormat::Bgra8 => {
                enc.set_color(png::ColorType::Rgba);
                pixels = img.data.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
            }
            PixelFormat::P8 => {
                if img.palette.len() != 1024 {
                    return Err(tex11("a palettised image needs its 1,024-byte palette"));
                }
                enc.set_color(png::ColorType::Indexed);
                enc.set_palette(img.palette.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect::<Vec<u8>>());
                enc.set_trns(img.palette.chunks_exact(4).map(|p| p[3]).collect::<Vec<u8>>());
                pixels = img.data.clone();
            }
            f => return Err(format!("TEX.12 {f:?} has no PNG form")),
        }
        let mut w = enc.write_header().map_err(|e| tex11(e))?;
        w.write_image_data(&pixels).map_err(|e| tex11(e))?;
        w.finish().map_err(|e| tex11(e))?;
    }
    Ok(out)
}

pub fn read_png(b: &[u8]) -> Result<Img, String> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(b));
    dec.set_transformations(png::Transformations::IDENTITY);
    let mut r = dec.read_info().map_err(|e| tex11(e))?;
    let info = r.info();
    if info.interlaced || info.bit_depth != png::BitDepth::Eight {
        return Err(tex11("an interlaced or non-8-bit PNG"));
    }
    let (width, height) = (info.width, info.height);
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err(tex11(format!("a {width} x {height} image (1 to 8,192 a side)")));
    }
    let color = info.color_type;
    let (mut palette, trns) = (info.palette.clone(), info.trns.clone());
    let mut buf = vec![0u8; r.output_buffer_size().ok_or_else(|| tex11("an image too large"))?];
    let frame = r.next_frame(&mut buf).map_err(|e| tex11(e))?;
    buf.truncate(frame.buffer_size());
    match color {
        png::ColorType::Rgba => {
            // R and B swapped in place (the decoder's buffer becomes the texture's).
            for p in buf.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            Ok(Img { format: PixelFormat::Bgra8, width, height, mips: 1, data: buf, palette: Vec::new() })
        }
        png::ColorType::Indexed => {
            let rgb = palette.take().ok_or_else(|| tex11("an indexed PNG without a palette"))?;
            if rgb.len() != 768 {
                return Err(tex11("an indexed PNG whose palette is not 256 entries"));
            }
            let alpha = trns.ok_or_else(|| tex11("an indexed PNG without tRNS"))?;
            if alpha.len() != 256 {
                return Err(tex11("an indexed PNG whose tRNS is not 256 entries"));
            }
            let palette: Vec<u8> =
                rgb.chunks_exact(3).zip(alpha.iter()).flat_map(|(c, &a)| [c[2], c[1], c[0], a]).collect();
            Ok(Img { format: PixelFormat::P8, width, height, mips: 1, data: buf, palette })
        }
        _ => Err("TEX.12 a PNG that is neither RGBA nor indexed".into()),
    }
}

/// An image item by its file name's extension.
pub fn read(path: &str, bytes: &[u8]) -> Result<Img, String> {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let img = match ext.as_str() {
        "dds" => read_dds(bytes),
        "png" => read_png(bytes),
        "ktx2" => super::ktx2::read(bytes),
        _ => Err(format!("TEX.12 {path}: an image that is neither PNG, DDS nor KTX 2.0")),
    };
    img.map_err(|m| format!("{path}: {m}"))
}

pub fn write(img: &Img) -> Result<Vec<u8>, String> {
    if extension(img.format, img.mips) == "png" { write_png(img) } else { write_dds(img) }
}
