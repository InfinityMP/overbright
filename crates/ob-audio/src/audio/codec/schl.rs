//! EA's streamed audio ("SCHl" files: the speech banks' `.big`, the
//! interactive music's `.mus`), parsed as the audio library's stream
//! reader does and decoded with the codec the header names (0x728DF9:
//! 8 / 9 PCM, 10 EA-XA, 4 / 0x16 MicroTalk, 0x17 EALayer3).
//!
//! A stream is a run of chunks, each `{fourcc, u32 LE size including the
//! 8-byte head}`: "SCHl" (+8 "PT\0\0" then the tags of [`tags`]:
//! 0x80 version, 0x82 channels, 0x83 codec 1, 0x84 rate, 0x85 samples,
//! 0xA0 codec), "SCCl" (+8 the block count), "SCDl" (+8 the block's
//! samples, then per codec), "SCLl" (loop) and "SCEl" (the end).
//!
//! * Each block: +0xC one u32 per channel, the channel's data offset after
//!   that table (0x7228AF).
//! * EA-XA (0xA0 absent → 10, the PC default): each channel is EA-XA (see
//!   [`super::eaxa::decode_eaxa`]), its history carried across blocks. With
//!   a version (tag 0x80) below 2 each channel's data starts with the
//!   block's history, two LE i16 (the newest first; 0x732D0F..0x732D42).
//! * PCM: LE i16 (codec 8, 0x72C480) or i8 (codec 9, 0x734D20) samples.
//! * MicroTalk: +0xC one u32 per channel (the offset), then the data; a
//!   fresh header each block ([`utk`]).

use super::utk::Utk;
use ob_formats::codecs::tags::tags;

#[derive(Clone, Debug, Default)]
pub struct Header {
    pub version: u8,
    pub channels: u8,
    pub codec: u8,
    pub rate: u32,
    pub samples: u32,
    /// Bytes from the stream start to its first block.
    pub header_size: usize,
}

fn u32le(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

/// The "SCHl" chunk at the start of `d`.
pub fn header(d: &[u8]) -> Option<Header> {
    if d.get(..4)? != b"SCHl" || d.get(8..10)? != b"PT" {
        return None;
    }
    let size = u32le(d, 4)? as usize;
    let mut h = Header { version: 0, channels: 1, codec: 10, rate: 22050, samples: 0, header_size: size };
    for (t, v) in tags(&d[..size.min(d.len())], 12) {
        let Some(v) = v else { continue };
        match t {
            0x80 => h.version = v as u8,
            0x82 => h.channels = v as u8,
            // A u16 in the original (0x727A46).
            0x84 => h.rate = u32::from(v as u16),
            0x85 => h.samples = v as u32,
            0xA0 => h.codec = v as u8,
            _ => {}
        }
    }
    Some(h)
}

/// The data blocks after the header: (block start, its size).
pub fn blocks(d: &[u8], h: &Header) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut o = h.header_size;
    while o + 8 <= d.len() {
        let id = &d[o..o + 4];
        let Some(size) = u32le(d, o + 4).map(|s| s as usize) else { break };
        if size < 8 || o + size > d.len() {
            break;
        }
        if id == b"SCDl" {
            out.push((o, size));
        } else if id == b"SCEl" {
            break;
        }
        o += size;
    }
    out
}

/// The whole length of the stream in bytes, through its "SCEl".
pub fn stream_len(d: &[u8]) -> Option<usize> {
    let h = header(d)?;
    let mut o = h.header_size;
    while o + 8 <= d.len() {
        let size = u32le(d, o + 4)? as usize;
        if size < 8 {
            return None;
        }
        let end = &d[o..o + 4] == b"SCEl";
        o += size;
        if end {
            return Some(o.min(d.len()));
        }
    }
    Some(o.min(d.len()))
}

/// A decoded stream: interleaved samples in −1..1.
#[derive(Clone, Debug, Default)]
pub struct Pcm {
    pub rate: u32,
    pub channels: u8,
    pub samples: Vec<f32>,
}

/// EA-XA with the history carried (0x734AFF per block).
fn eaxa_block(d: &[u8], samples: usize, hist: &mut (f32, f32), out: &mut Vec<f32>) {
    let start = out.len();
    let (mut h1, mut h2) = *hist;
    let mut o = 0;
    let be16 = |o: usize| i16::from_be_bytes([d[o], d[o + 1]]) as f32;
    while out.len() - start < samples && o < d.len() {
        if d[o] == 0xEE {
            if o + 61 > d.len() {
                break;
            }
            h1 = be16(o + 1);
            h2 = be16(o + 3);
            for k in 0..28 {
                out.push(be16(o + 5 + k * 2));
            }
            o += 61;
        } else {
            if o + 15 > d.len() {
                break;
            }
            const C1: [f32; 4] = [0.0, 0.9375, 1.796875, 1.53125];
            const C2: [f32; 4] = [0.0, 0.0, -0.8125, -0.859375];
            let k = (d[o] >> 4) as usize;
            let (c1, c2) = (C1.get(k).copied().unwrap_or(0.0), C2.get(k).copied().unwrap_or(0.0));
            let shift = (d[o] & 0xF) as u32;
            for j in 0..14 {
                let b = d[o + 1 + j];
                for nib in [b >> 4, b & 0xF] {
                    let n = ((nib as i8) << 4 >> 4) as f32;
                    let t = if shift <= 12 { n * (1u32 << (12 - shift)) as f32 } else { 0.0 };
                    let s = c1 * h1 + c2 * h2 + t;
                    h2 = h1;
                    h1 = s;
                    out.push(s);
                }
            }
            o += 15;
        }
    }
    out.truncate(start + samples);
    *hist = (h1, h2);
}

/// The most one decoded stream may take (half of `Limits::max_alloc`: a growing Vec doubles).
const MAX_STREAM_BYTES: usize = ob_formats::formats::reader::Limits::DEFAULT.max_alloc / 2;

/// A stream's decoder, block by block, for every codec of the original's
/// table (0x728DF9, filled at 0x72CBB0..0x72CC2A, 0x72CB4B and 0x72428B):
/// the same for the speech banks and the music, whose streams may be any
/// of them (a replaced `.mus`).
pub struct Blocks<'a> {
    d: &'a [u8],
    h: Header,
    ch: usize,
    per: Vec<Vec<f32>>,
    kind: Kind<'a>,
}

enum Kind<'a> {
    Pcm { bytes: usize },
    Xa { hist: Vec<(f32, f32)> },
    Utk(Vec<Option<Utk<'a>>>),
    Layer3(Box<super::ealayer3::Decoder>),
}

impl<'a> Blocks<'a> {
    /// For the stream `d` with the header `h`; `None` for a codec the
    /// original has no decoder for.
    pub fn new(d: &'a [u8], h: &Header) -> Option<Blocks<'a>> {
        let ch = h.channels.max(1) as usize;
        let kind = match h.codec {
            8 => Kind::Pcm { bytes: 2 },
            9 => Kind::Pcm { bytes: 1 },
            10 => Kind::Xa { hist: vec![(0.0, 0.0); ch] },
            4 | 0x16 => Kind::Utk((0..ch).map(|_| None).collect()),
            0x17 => Kind::Layer3(Box::default()),
            _ => return None,
        };
        Some(Blocks { d, h: h.clone(), ch, per: vec![Vec::new(); ch], kind })
    }

    /// Decode the block at `o` (`size` bytes, [`blocks`]); appends its
    /// samples to `out`, interleaved, in −1..1. `None`: not decodable.
    pub fn block(&mut self, o: usize, size: usize, out: &mut Vec<f32>) -> Option<()> {
        let (d, ch) = (self.d, self.ch);
        let b = d.get(o..o + size)?;
        let table = 0xC + 4 * ch;
        if let Kind::Layer3(dec) = &mut self.kind {
            let mut p = table;
            while p < size {
                match dec.frame(&b[p..], ch, out) {
                    Some(n) if n > 0 => p += n,
                    _ => break,
                }
            }
            return Some(());
        }
        let n = u32le(b, 8)? as usize;
        for c in 0..ch {
            let off = table.checked_add(u32le(b, 0xC + 4 * c)? as usize)?;
            let out = &mut self.per[c];
            out.clear();
            match &mut self.kind {
                Kind::Pcm { bytes: 2 } => {
                    out.extend(
                        b.get(off..)?.as_chunks::<2>().0.iter().take(n).map(|s| f32::from(i16::from_le_bytes(*s))),
                    );
                }
                Kind::Pcm { .. } => out.extend(b.get(off..)?.iter().take(n).map(|&s| f32::from(s as i8) * 256.0)),
                Kind::Xa { hist } => {
                    let mut data = b.get(off..)?;
                    if self.h.version < 2 {
                        let i16at = |o: usize| Some(f32::from(i16::from_le_bytes([*data.get(o)?, *data.get(o + 1)?])));
                        hist[c] = (i16at(0)?, i16at(2)?);
                        data = &data[4..];
                    }
                    eaxa_block(data, n, &mut hist[c], out);
                }
                // One decoder per channel, kept across blocks; each block's
                // data starts with a byte that says whether a header follows.
                Kind::Utk(dec) => {
                    let fresh = *b.get(off)? != 0;
                    let data = &d[o + off + 1..o + size];
                    let u = match &mut dec[c] {
                        Some(u) => {
                            u.begin(data, fresh);
                            u
                        }
                        slot => slot.insert(Utk::new(data, utk_rev3(&self.h))),
                    };
                    let mut left = n;
                    while left > 0 {
                        // A frame consumes at least a few bytes: a count that
                        // keeps asking for frames after the block's data ran
                        // out is a lie, so stop before decoding silence.
                        if u.position() > data.len() + 16 {
                            return None;
                        }
                        let f = u.frame();
                        let k = left.min(f.len());
                        // A block's sample count is a file field: a decoded
                        // stream stays within the allocation limit (fuzz).
                        if k == 0 || (out.len() + k) * ch * 4 > MAX_STREAM_BYTES {
                            return None;
                        }
                        out.extend(f[..k].iter().copied());
                        left -= k;
                    }
                }
                Kind::Layer3(_) => return None,
            }
        }
        let len = self.per.iter().map(|p| p.len()).min().unwrap_or(0);
        out.reserve(len * ch);
        for i in 0..len {
            out.extend(self.per.iter().map(|p| p[i] / 32768.0));
        }
        Some(())
    }
}

/// Decode a whole stream ([`Blocks`]; EALayer3 cut to the header's sample
/// count, [`super::ealayer3::decode_stream`]).
pub fn decode(d: &[u8]) -> Option<Pcm> {
    let h = header(d)?;
    if h.codec == 0x17 {
        return super::ealayer3::decode_stream(d, &h);
    }
    let mut dec = Blocks::new(d, &h)?;
    let mut samples = Vec::new();
    for (o, size) in blocks(d, &h) {
        dec.block(o, size, &mut samples)?;
        if samples.len() * 4 > MAX_STREAM_BYTES {
            return None;
        }
    }
    Some(Pcm { rate: h.rate, channels: h.channels.max(1), samples })
}

/// Whether MicroTalk blocks carry the per-frame marker byte (0x73478B).
pub fn utk_rev3(h: &Header) -> bool {
    h.version >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block's history before each channel's data below version 2, a
    /// carried history from there on (0x732D0F), and the PCM codecs.
    #[test]
    fn blocks_decode_with_the_headers_codec_and_version() {
        // Coefficients 1 (0.9375, 0), shift 12, nibbles 0: each sample 0.9375 × the last.
        let mut xa = vec![0x1C];
        xa.extend_from_slice(&[0; 14]);
        let mut with_history = 1600i16.to_le_bytes().to_vec();
        with_history.extend_from_slice(&[0, 0]);
        with_history.extend_from_slice(&xa);
        let first = |codec, version, data: &[u8], n| {
            let s = testing::stream(codec, version, 44100, n, data, 2);
            assert_eq!(header(&s).unwrap().rate, 44100);
            decode(&s).unwrap().samples.iter().map(|v| v * 32768.0).collect::<Vec<_>>()
        };
        let v1 = first(10, 1, &with_history, 28);
        assert_eq!((v1[0], v1[1], v1[2]), (1500.0, 1500.0, 1500.0 * 0.9375));
        assert_eq!(v1[56], 1500.0, "the second block starts from its own history");
        assert!(first(10, 2, &xa, 28).iter().all(|&v| v == 0.0), "from version 2 none is stored");
        assert_eq!(first(8, 3, &[0x34, 0x12, 0xFF, 0xFF], 2)[..4], [4660.0, 4660.0, -1.0, -1.0]);
        assert_eq!(first(9, 3, &[1, 0xFF], 2)[..4], [256.0, 256.0, -256.0, -256.0]);
        assert!(decode(&testing::stream(0x10, 3, 44100, 28, &xa, 1)).is_none(), "no decoder for it in the original");
    }

    /// The rate is a u16 (0x727A46), also when it comes in two bytes.
    #[test]
    fn a_two_byte_rate_above_32767_is_not_negative() {
        let mut h = b"SCHl\x18\0\0\0PT\0\0\x84\x02\xAC\x44\xFF".to_vec();
        h.resize(0x18, 0);
        assert_eq!(header(&h).unwrap().rate, 44100);
    }
}

/// Streams made for the tests.
#[cfg(test)]
pub(crate) mod testing {
    /// A stereo stream of `blocks` equal blocks, both channels `data` (`n` samples).
    pub fn stream(codec: u8, version: u8, rate: u32, n: u32, data: &[u8], blocks: u32) -> Vec<u8> {
        let chunk = |id: &[u8; 4], body: &[u8]| {
            let mut c = id.to_vec();
            c.extend_from_slice(&(8 + body.len() as u32).to_le_bytes());
            c.extend_from_slice(body);
            c
        };
        let mut head = b"PT\0\0".to_vec();
        head.extend_from_slice(&[0x80, 1, version, 0x85, 4]);
        head.extend_from_slice(&(n * blocks).to_be_bytes());
        head.extend_from_slice(&[0x82, 1, 2, 0x84, 3]);
        head.extend_from_slice(&rate.to_be_bytes()[1..]);
        head.extend_from_slice(&[0xA0, 1, codec, 0xFF]);
        head.resize(head.len().next_multiple_of(4), 0);
        let mut s = chunk(b"SCHl", &head);
        s.extend(chunk(b"SCCl", &blocks.to_le_bytes()));
        for _ in 0..blocks {
            let mut b = n.to_le_bytes().to_vec();
            b.extend_from_slice(&0u32.to_le_bytes());
            b.extend_from_slice(&(data.len() as u32).to_le_bytes());
            b.extend_from_slice(data);
            b.extend_from_slice(data);
            b.resize(b.len().next_multiple_of(4), 0);
            s.extend(chunk(b"SCDl", &b));
        }
        s.extend(chunk(b"SCEl", &[]));
        s
    }
}
