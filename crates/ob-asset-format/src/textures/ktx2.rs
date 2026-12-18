//! KTX 2.0 images (docs/modding/asset-format/textures.md §3.3): one file per texture with every level of the
//! original's bytes, each level Zstandard-compressed on its own (supercompression 2) or stored (0).
//!
//! The profile is the page's: `VK_FORMAT_R8_UINT` for palette images (the 1,024-byte palette in the key `OBpalette`),
//! `B8G8R8A8_UNORM` for 32-bit images, `BC1_RGBA`, `BC2` and `BC3` for the block formats; two-dimensional, one face,
//! no array, `typeSize` 1, a full or partial chain of levels, `KTXorientation` `rd`. The level data is stored smallest
//! level first (KTX §3.9.7), each level at a multiple of 16 bytes; the bytes of a level are the engine's.
//!
//! **A damaged or lying file is a refusal, never an allocation**: the size of every level is worked out from the
//! image's size and format and the file's declared sizes must equal it before anything is inflated; the inflated
//! bytes are read into a buffer of exactly that size (a frame that holds less or more is refused), and the frame's
//! window may not be larger than the level. `TEX.6` names the refusals, `TEX.8` a palette that is missing or where it
//! does not belong.

use super::image::{Img, level_dims};
use ob_formats::formats::texture::PixelFormat;
use std::io::Read;

const IDENTIFIER: [u8; 12] = [0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A];
const HEADER: usize = 80;
const INDEX_ENTRY: usize = 24;
/// Level data starts at a multiple of this (KTX needs lcm(block size, 4) for stored levels, 8 for supercompressed).
const ALIGN: usize = 16;
/// The largest chain a reader inflates in total (8,192 x 8,192 x 4 bytes with every level is 358 MB).
const MAX_CHAIN: usize = 384 << 20;
/// Images of at least this many pixel bytes are worth compressing; smaller ones stay stored and mappable.
pub const MIN_COMPRESSED: usize = 64 << 10;
/// Zstandard output: the writer's name, the same on every machine (the bundle is deterministic).
const WRITER: &[u8] = b"Overbright importer\0";

const SCHEME_NONE: u32 = 0;
const SCHEME_ZSTD: u32 = 2;

fn tex6(m: impl std::fmt::Display) -> String {
    format!("TEX.6 {m}")
}

fn vk_format(f: PixelFormat) -> Option<u32> {
    Some(match f {
        PixelFormat::P8 => 13,
        PixelFormat::Bgra8 => 44,
        PixelFormat::Dxt1 => 133,
        PixelFormat::Dxt3 => 135,
        PixelFormat::Dxt5 => 137,
        _ => return None,
    })
}

fn format_of(vk: u32) -> Option<PixelFormat> {
    [PixelFormat::P8, PixelFormat::Bgra8, PixelFormat::Dxt1, PixelFormat::Dxt3, PixelFormat::Dxt5]
        .into_iter()
        .find(|&f| vk_format(f) == Some(vk))
}

/// The data format descriptor of a format (a basic descriptor, BT.709 primaries, linear transfer).
fn dfd(f: PixelFormat) -> Vec<u8> {
    // (colour model, block dimension - 1, bytes per block, samples: (bit offset, bit length - 1, channel, upper))
    let (model, dim, bytes, samples): (u8, u8, u8, Vec<(u16, u8, u8, u32)>) = match f {
        PixelFormat::P8 => (1, 0, 1, vec![(0, 7, 0, 255)]),
        PixelFormat::Bgra8 => (1, 0, 4, vec![(0, 7, 2, 255), (8, 7, 1, 255), (16, 7, 0, 255), (24, 7, 15, 255)]),
        PixelFormat::Dxt1 => (128, 3, 8, vec![(0, 63, 1, u32::MAX)]),
        PixelFormat::Dxt3 => (129, 3, 16, vec![(0, 63, 15, u32::MAX), (64, 63, 0, u32::MAX)]),
        _ => (130, 3, 16, vec![(0, 63, 15, u32::MAX), (64, 63, 0, u32::MAX)]),
    };
    let block = 24 + 16 * samples.len();
    let mut d = Vec::with_capacity(4 + block);
    d.extend_from_slice(&((4 + block) as u32).to_le_bytes());
    d.extend_from_slice(&0u32.to_le_bytes()); // vendor 0, type 0 (basic)
    d.extend_from_slice(&(2u32 | ((block as u32) << 16)).to_le_bytes()); // version 2, block size
    d.extend_from_slice(&[model, 1, 1, 0]); // colour model, BT.709, linear, flags
    d.extend_from_slice(&[dim, dim, 0, 0]); // texel block dimensions - 1
    d.extend_from_slice(&[bytes, 0, 0, 0, 0, 0, 0, 0]); // bytesPlane0..7
    for (off, len, ch, upper) in samples {
        d.extend_from_slice(&off.to_le_bytes());
        d.push(len);
        d.push(ch);
        d.extend_from_slice(&[0, 0, 0, 0]); // sample position
        d.extend_from_slice(&0u32.to_le_bytes()); // lower
        d.extend_from_slice(&upper.to_le_bytes());
    }
    d
}

fn kv(out: &mut Vec<u8>, key: &str, value: &[u8]) {
    let n = key.len() + 1 + value.len();
    out.extend_from_slice(&(n as u32).to_le_bytes());
    out.extend_from_slice(key.as_bytes());
    out.push(0);
    out.extend_from_slice(value);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

fn pad(v: &mut Vec<u8>, to: usize) {
    while v.len() % to != 0 {
        v.push(0);
    }
}

/// The deflated form of one level: Zstandard, the fastest level the pure-Rust encoder has (the same bytes on every
/// machine).
fn deflate(level: &[u8]) -> Vec<u8> {
    ruzstd::encoding::compress_to_vec(level, ruzstd::encoding::CompressionLevel::Fastest)
}

/// Writes `img` as a KTX 2.0 file, its levels Zstandard-compressed when `zstd`.
pub fn write(img: &Img, zstd: bool) -> Result<Vec<u8>, String> {
    let vk = vk_format(img.format).ok_or_else(|| format!("TEX.12 {:?} has no KTX 2.0 form", img.format))?;
    if (img.format == PixelFormat::P8) != (img.palette.len() == 1024)
        || (img.format != PixelFormat::P8 && !img.palette.is_empty())
    {
        return Err("TEX.8 a palette on a format without one, or none on a palette image".into());
    }
    let want = super::image::chain_size(img.format, img.width, img.height, img.mips);
    if img.data.len() != want || img.mips == 0 {
        return Err(tex6(format!("{} bytes where the levels need {want}", img.data.len())));
    }
    // Levels, largest first as the engine holds them.
    let mut levels: Vec<&[u8]> = Vec::new();
    let mut at = 0;
    for n in 0..img.mips {
        let (w, h) = level_dims(img.width, img.height, n);
        let s = img.format.level_size(w, h);
        levels.push(&img.data[at..at + s]);
        at += s;
    }
    let packed: Vec<Vec<u8>> = levels.iter().map(|l| if zstd { deflate(l) } else { l.to_vec() }).collect();
    let dfd = dfd(img.format);
    let mut kvd = Vec::new();
    kvd_keys(&mut kvd, img);
    let n = img.mips as usize;
    let dfd_at = HEADER + INDEX_ENTRY * n;
    let kvd_at = dfd_at + dfd.len();
    let mut data_at = kvd_at + kvd.len();
    data_at += (ALIGN - data_at % ALIGN) % ALIGN;
    // Offsets: smallest level first.
    let mut offsets = vec![0usize; n];
    let mut cursor = data_at;
    for i in (0..n).rev() {
        offsets[i] = cursor;
        cursor += packed[i].len();
        cursor += (ALIGN - cursor % ALIGN) % ALIGN;
    }
    let mut out = Vec::with_capacity(cursor);
    out.extend_from_slice(&IDENTIFIER);
    for v in [vk, 1, img.width, img.height, 0, 0, 1, img.mips, if zstd { SCHEME_ZSTD } else { SCHEME_NONE }] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in [dfd_at as u32, dfd.len() as u32, kvd_at as u32, kvd.len() as u32] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&0u64.to_le_bytes());
    out.extend_from_slice(&0u64.to_le_bytes());
    for i in 0..n {
        out.extend_from_slice(&(offsets[i] as u64).to_le_bytes());
        out.extend_from_slice(&(packed[i].len() as u64).to_le_bytes());
        out.extend_from_slice(&(levels[i].len() as u64).to_le_bytes());
    }
    out.extend_from_slice(&dfd);
    out.extend_from_slice(&kvd);
    pad(&mut out, ALIGN);
    for i in (0..n).rev() {
        out.extend_from_slice(&packed[i]);
        pad(&mut out, ALIGN);
    }
    Ok(out)
}

fn kvd_keys(kvd: &mut Vec<u8>, img: &Img) {
    // Sorted by key, as KTX asks.
    kv(kvd, "KTXorientation", b"rd\0");
    kv(kvd, "KTXwriter", WRITER);
    if img.format == PixelFormat::P8 {
        kv(kvd, "OBpalette", &img.palette);
    }
}

#[derive(Clone, Copy, Debug)]
struct Level {
    offset: usize,
    length: usize,
    /// Bytes the level inflates to (equal to what its size and format say).
    plain: usize,
}

/// A KTX 2.0 file checked against the profile; nothing is inflated yet.
#[derive(Debug)]
pub struct View {
    pub format: PixelFormat,
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    /// The 1,024 bytes of `OBpalette` for a palette image, else empty.
    pub palette: Vec<u8>,
    scheme: u32,
    levels: Vec<Level>,
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// Checks `b` against the profile (§3.3). Refuses with `TEX.6` or `TEX.8`; reads no level.
pub fn view(b: &[u8]) -> Result<View, String> {
    if b.len() < HEADER || b[..12] != IDENTIFIER {
        return Err(tex6("not a KTX 2.0 file (identifier or truncated header)"));
    }
    let vk = u32_at(b, 12);
    let format = format_of(vk).ok_or_else(|| tex6(format!("the vkFormat {vk} is outside the profile")))?;
    let (type_size, width, height, depth, layers, faces, count, scheme) = (
        u32_at(b, 16),
        u32_at(b, 20),
        u32_at(b, 24),
        u32_at(b, 28),
        u32_at(b, 32),
        u32_at(b, 36),
        u32_at(b, 40),
        u32_at(b, 44),
    );
    if type_size != 1 || depth != 0 || layers != 0 || faces != 1 {
        return Err(tex6(
            "a typeSize, depth, layer count or face count outside the profile (2D, one face, typeSize 1)",
        ));
    }
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err(tex6(format!("a {width} x {height} image (1 to 8,192 a side)")));
    }
    let full = 32 - width.max(height).leading_zeros();
    if count == 0 || count > full {
        return Err(tex6(format!("{count} levels for a {width} x {height} image (1 to {full})")));
    }
    if scheme != SCHEME_NONE && scheme != SCHEME_ZSTD {
        return Err(tex6(format!("supercompression scheme {scheme} (0 and 2 only)")));
    }
    if u64_at(b, 64) != 0 || u64_at(b, 72) != 0 {
        return Err(tex6("global supercompression data in a scheme that has none"));
    }
    let index_end = HEADER + INDEX_ENTRY * count as usize;
    if b.len() < index_end {
        return Err(tex6("the level index lies outside the file"));
    }
    // The exact size of every level, from the image alone: the file's numbers must say the same before any inflating.
    let mut levels = Vec::with_capacity(count as usize);
    let mut total = 0usize;
    for i in 0..count {
        let (w, h) = level_dims(width, height, i);
        let plain = format.level_size(w, h);
        total += plain;
        if total > MAX_CHAIN {
            return Err(tex6("the levels are larger than the reader inflates"));
        }
        let at = HEADER + INDEX_ENTRY * i as usize;
        let (off, len, ulen) = (u64_at(b, at), u64_at(b, at + 8), u64_at(b, at + 16));
        if ulen != plain as u64 {
            return Err(tex6(format!("level {i} says {ulen} bytes where its size needs {plain}")));
        }
        if scheme == SCHEME_NONE && len != ulen {
            return Err(tex6(format!("stored level {i} is {len} bytes, not {ulen}")));
        }
        let end = off.checked_add(len).ok_or_else(|| tex6("a level's offset overflows"))?;
        if end > b.len() as u64 || off < index_end as u64 {
            return Err(tex6(format!("level {i} lies outside the file (truncated?)")));
        }
        levels.push(Level { offset: off as usize, length: len as usize, plain });
    }
    // Levels are stored smallest first and do not overlap.
    let mut spans: Vec<(usize, usize)> = levels.iter().map(|l| (l.offset, l.offset + l.length)).collect();
    spans.sort_unstable();
    if spans.windows(2).any(|w| w[0].1 > w[1].0) {
        return Err(tex6("levels overlap"));
    }
    // The descriptor: its size, its colour model and the bytes per block must match the format.
    let (dfd_off, dfd_len) = (u32_at(b, 48) as usize, u32_at(b, 52) as usize);
    let want = dfd(format);
    let got = b
        .get(dfd_off..dfd_off.saturating_add(dfd_len))
        .ok_or_else(|| tex6("the data format descriptor lies outside the file"))?;
    if got != want.as_slice() {
        return Err(tex6("a data format descriptor that does not match the vkFormat"));
    }
    // The key/value data.
    let (kv_off, kv_len) = (u32_at(b, 56) as usize, u32_at(b, 60) as usize);
    let kvd =
        b.get(kv_off..kv_off.saturating_add(kv_len)).ok_or_else(|| tex6("the key/value data lies outside the file"))?;
    let mut palette = None;
    let mut at = 0;
    while at < kvd.len() {
        if at + 4 > kvd.len() {
            return Err(tex6("a truncated key/value entry"));
        }
        let n = u32_at(kvd, at) as usize;
        let entry = kvd.get(at + 4..at + 4 + n).ok_or_else(|| tex6("a key/value entry past the data"))?;
        let nul = entry.iter().position(|&c| c == 0).ok_or_else(|| tex6("a key without its terminator"))?;
        let (key, value) = (&entry[..nul], &entry[nul + 1..]);
        match key {
            b"OBpalette" => palette = Some(value.to_vec()),
            b"KTXorientation" if value != b"rd\0" && value != b"rd" => {
                return Err(tex6("a KTXorientation other than rd"));
            }
            _ => {}
        }
        at += (4 + n + 3) & !3;
    }
    let palette = match (format == PixelFormat::P8, palette) {
        (true, Some(p)) if p.len() == 1024 => p,
        (false, None) => Vec::new(),
        _ => return Err("TEX.8 OBpalette missing, not 1,024 bytes, or present on a format without a palette".into()),
    };
    Ok(View { format, width, height, mips: count, palette, scheme, levels })
}

/// Inflates `src` into `out`, which is exactly the level's size: the frame's window may not exceed it (at least
/// 1 MiB), and a frame holding more or less is refused. Nothing is allocated here.
fn inflate_into(src: &[u8], out: &mut [u8]) -> Result<(), String> {
    let mut dec = ruzstd::decoding::StreamingDecoder::new_with_max_window_size(src, (out.len() as u64).max(1 << 20))
        .map_err(|e| tex6(format!("a Zstandard frame that cannot start: {e}")))?;
    dec.read_exact(out).map_err(|e| tex6(format!("a level that does not inflate to its length: {e}")))?;
    let mut more = [0u8; 1];
    match dec.read(&mut more) {
        Ok(0) => Ok(()),
        Ok(_) => Err(tex6("a level that inflates to more than its length")),
        Err(e) => Err(tex6(format!("a level with a damaged tail: {e}"))),
    }
}

impl View {
    /// The bytes of level `i` (0 is the largest).
    pub fn level<'a>(&self, b: &'a [u8], i: usize) -> Result<std::borrow::Cow<'a, [u8]>, String> {
        let l = self.levels.get(i).ok_or_else(|| tex6("no such level"))?;
        let src = &b[l.offset..l.offset + l.length];
        if self.scheme == SCHEME_NONE {
            return Ok(src.into());
        }
        let mut out = vec![0u8; l.plain];
        inflate_into(src, &mut out)?;
        Ok(out.into())
    }

    /// Every level, largest first, one buffer: the engine's `Texture::data`. Each level is inflated straight into its
    /// place.
    pub fn data(&self, b: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = vec![0u8; self.plain_size()];
        let mut at = 0;
        for l in &self.levels {
            let src = &b[l.offset..l.offset + l.length];
            let dst = &mut out[at..at + l.plain];
            if self.scheme == SCHEME_NONE {
                dst.copy_from_slice(src);
            } else {
                inflate_into(src, dst)?;
            }
            at += l.plain;
        }
        Ok(out)
    }

    /// Bytes the image holds once inflated.
    pub fn plain_size(&self) -> usize {
        self.levels.iter().map(|l| l.plain).sum()
    }
}

/// Reads a KTX 2.0 image into the engine's form.
pub fn read(b: &[u8]) -> Result<Img, String> {
    let v = view(b)?;
    let data = v.data(b)?;
    Ok(Img { format: v.format, width: v.width, height: v.height, mips: v.mips, data, palette: v.palette })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::textures::image::chain_size;

    /// A noisy-but-compressible image of `format`.
    fn img(format: PixelFormat, w: u32, h: u32, mips: u32) -> Img {
        let n = chain_size(format, w, h, mips);
        let mut x = 0x1234_5678u32;
        let data = (0..n)
            .map(|i| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                if i % 7 < 5 { (i / 64) as u8 } else { x as u8 }
            })
            .collect();
        let palette = if format == PixelFormat::P8 { (0..1024).map(|i| (i * 7) as u8).collect() } else { Vec::new() };
        Img { format, width: w, height: h, mips, data, palette }
    }

    fn all() -> Vec<Img> {
        vec![
            img(PixelFormat::P8, 512, 512, 7),
            img(PixelFormat::P8, 64, 32, 1),
            img(PixelFormat::Bgra8, 128, 64, 4),
            img(PixelFormat::Dxt1, 256, 256, 5),
            img(PixelFormat::Dxt3, 64, 128, 7),
            img(PixelFormat::Dxt5, 32, 32, 6),
            img(PixelFormat::Dxt1, 8, 8, 1),
        ]
    }

    #[test]
    fn every_format_round_trips_stored_and_compressed() {
        for i in all() {
            for z in [false, true] {
                let f = write(&i, z).unwrap();
                assert_eq!(read(&f).unwrap(), i, "{:?} zstd={z}", i.format);
                assert_eq!(f, write(&i, z).unwrap(), "the same bytes every time");
            }
        }
        // The point of it: a vinyl is a small fraction of its pixels.
        let mut v = img(PixelFormat::P8, 512, 512, 7);
        v.data.iter_mut().enumerate().for_each(|(i, b)| *b = (i / 4096) as u8);
        assert!(write(&v, true).unwrap().len() * 8 < v.data.len());
    }

    #[test]
    fn levels_are_stored_smallest_first_and_aligned() {
        let i = img(PixelFormat::P8, 64, 64, 4);
        let f = write(&i, false).unwrap();
        let v = view(&f).unwrap();
        let offs: Vec<usize> = v.levels.iter().map(|l| l.offset).collect();
        assert!(offs.windows(2).all(|w| w[0] > w[1]), "{offs:?}");
        assert!(offs.iter().all(|o| o % ALIGN == 0));
        assert_eq!(&f[..12], &IDENTIFIER);
    }

    fn patch(f: &[u8], at: usize, bytes: &[u8]) -> Vec<u8> {
        let mut g = f.to_vec();
        g[at..at + bytes.len()].copy_from_slice(bytes);
        g
    }

    #[test]
    fn a_file_outside_the_profile_is_refused_with_tex6() {
        let f = write(&img(PixelFormat::P8, 64, 64, 4), true).unwrap();
        for (what, bad) in [
            ("identifier", patch(&f, 0, &[0])),
            ("vkFormat", patch(&f, 12, &99u32.to_le_bytes())),
            ("typeSize", patch(&f, 16, &4u32.to_le_bytes())),
            ("depth", patch(&f, 28, &1u32.to_le_bytes())),
            ("layers", patch(&f, 32, &1u32.to_le_bytes())),
            ("faces", patch(&f, 36, &6u32.to_le_bytes())),
            ("levelCount 0", patch(&f, 40, &0u32.to_le_bytes())),
            ("levelCount too many", patch(&f, 40, &9u32.to_le_bytes())),
            ("scheme 1", patch(&f, 44, &1u32.to_le_bytes())),
            ("scheme 3", patch(&f, 44, &3u32.to_le_bytes())),
            ("sgd", patch(&f, 72, &8u64.to_le_bytes())),
            ("huge width", patch(&f, 20, &100_000u32.to_le_bytes())),
            ("dfd", patch(&f, u32_at(&f, 48) as usize + 12, &[9])),
        ] {
            let e = view(&bad).unwrap_err();
            assert!(e.starts_with("TEX.6") || e.starts_with("TEX.8"), "{what}: {e}");
        }
    }

    #[test]
    fn a_lying_size_is_refused_before_anything_is_inflated() {
        let f = write(&img(PixelFormat::P8, 64, 64, 4), true).unwrap();
        // The uncompressed length of level 0 (the index entry's third number) claims a gigabyte.
        let bad = patch(&f, HEADER + 16, &(1u64 << 30).to_le_bytes());
        assert!(view(&bad).unwrap_err().contains("says"));
        // A level that lies outside the file.
        let bad = patch(&f, HEADER, &(u64::MAX - 4).to_le_bytes());
        assert!(view(&bad).unwrap_err().starts_with("TEX.6"));
        // A stored level whose byte length differs.
        let s = write(&img(PixelFormat::P8, 64, 64, 4), false).unwrap();
        assert!(view(&patch(&s, HEADER + 8, &5u64.to_le_bytes())).is_err());
    }

    #[test]
    fn a_frame_that_holds_more_or_less_than_the_level_says_is_refused() {
        let i = img(PixelFormat::P8, 64, 64, 1);
        let f = write(&i, true).unwrap();
        let v = view(&f).unwrap();
        let l = v.levels[0];
        // Replace the level's frame by one of other content (same declared sizes in the index).
        let other = ruzstd::encoding::compress_to_vec(
            &vec![7u8; l.plain + 100][..],
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        let shorter = ruzstd::encoding::compress_to_vec(
            &vec![7u8; l.plain - 100][..],
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        for frame in [other, shorter] {
            let mut g = f[..l.offset].to_vec();
            g.extend_from_slice(&frame);
            g[HEADER + 8..HEADER + 16].copy_from_slice(&(frame.len() as u64).to_le_bytes());
            let e = read(&g).unwrap_err();
            assert!(e.starts_with("TEX.6"), "{e}");
        }
    }

    #[test]
    fn a_window_larger_than_the_level_is_refused_not_allocated() {
        let i = img(PixelFormat::P8, 8, 8, 1);
        let f = write(&i, true).unwrap();
        let l = view(&f).unwrap().levels[0];
        // A frame header that asks for a 2 TB window (descriptor 0xFF, no single-segment flag).
        let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0x00, 0xFF];
        frame.extend_from_slice(&[0x01, 0x00, 0x00]);
        let mut g = f[..l.offset].to_vec();
        g.extend_from_slice(&frame);
        g[HEADER + 8..HEADER + 16].copy_from_slice(&(frame.len() as u64).to_le_bytes());
        let e = read(&g).unwrap_err();
        assert!(e.starts_with("TEX.6"), "{e}");
    }

    #[test]
    fn palette_rules_are_tex8() {
        let p = img(PixelFormat::P8, 16, 16, 1);
        let mut short = p.clone();
        short.palette.truncate(1000);
        assert!(write(&short, false).unwrap_err().starts_with("TEX.8"));
        let mut extra = img(PixelFormat::Dxt1, 16, 16, 1);
        extra.palette = vec![0; 1024];
        assert!(write(&extra, false).unwrap_err().starts_with("TEX.8"));
    }

    #[test]
    fn every_truncation_is_refused_and_random_damage_never_panics() {
        let f = write(&img(PixelFormat::P8, 32, 32, 3), true).unwrap();
        // Only the padding after the last level may go.
        let end = view(&f).unwrap().levels.iter().map(|l| l.offset + l.length).max().unwrap();
        for n in 0..end {
            assert!(read(&f[..n]).is_err(), "a file cut at {n} of {} was read", f.len());
        }
        let mut x = 0x9E37_79B9u32;
        let mut rnd = move || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x
        };
        for _ in 0..4000 {
            let mut g = f.clone();
            for _ in 0..1 + rnd() % 4 {
                let at = rnd() as usize % g.len();
                g[at] = rnd() as u8;
            }
            // Either an error or a read of the right size; never a panic or a runaway allocation.
            if let Ok(i) = read(&g) {
                assert_eq!(i.data.len(), chain_size(i.format, i.width, i.height, i.mips));
            }
        }
    }
}
