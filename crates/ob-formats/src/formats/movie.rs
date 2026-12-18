//! EA's movie files (`MOVIES/*.vp6`) as a chunk container: the headers, the video frames and the sound blocks, as
//! the AV library walks them (0x700AFF) and the sound header is read (0x727A46, 0x72ABB0). The VP6 decoder is
//! [`super::vp6`], the playback is the asset crate's; the open-file form (`movies.md`) is `ob-asset-format`'s.

use anyhow::{Context as _, Result, bail};

/// MVhd (0x700AFF reads +0xC width, +0xE height, +0x18 rate, +0x1C the
/// rate's divisor as a u16).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Header {
    pub width: u16,
    pub height: u16,
    pub frames: u32,
    pub largest: u32,
    pub rate: u32,
    pub scale: u16,
}

impl Header {
    /// Frames per second: rate / scale, in f32 as the player divides.
    pub fn fps(&self) -> f32 {
        self.rate as f32 / self.scale.max(1) as f32
    }
}

/// The audio stream's header (SCHl): "GSTR" (0x72ABB0, big-endian data)
/// or "PT" tags (0x727A46). Only the GSTR form's defaults are taken from
/// the parser (channels 1, 48000 Hz, codec 10 unless tagged).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioHeader {
    pub channels: u8,
    pub rate: u32,
    pub samples: u32,
    /// The codec (tag 0xA0): 10 = EA-XA.
    pub codec: u8,
    /// GSTR streams store their SCDl counts and offsets big-endian.
    pub big_endian: bool,
}

/// One chunk: tag and payload range in the file.
#[derive(Clone, Copy, Debug)]
pub struct Chunk {
    pub tag: [u8; 4],
    pub at: usize,
    pub len: usize,
}

/// A movie file split into its chunks.
pub struct Movie {
    pub data: Vec<u8>,
    pub header: Header,
    pub audio: Option<AudioHeader>,
    /// The video frames (MV0K key, MV0F inter) in order: (key, chunk).
    pub frames: Vec<(bool, Chunk)>,
    /// The audio blocks (SCDl) in order.
    pub blocks: Vec<Chunk>,
}

fn be(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}

fn le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// The audio header tags: a tag byte, a length byte (0xFF: a 4-byte
/// length follows), a big-endian value of up to 4 bytes (0x72AAF8).
/// 0xFC is padding, 0xFD / 0xFE carry no length, 0xFF ends.
fn audio_tags(b: &[u8]) -> Vec<(u8, u32)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let tag = b[i];
        i += 1;
        match tag {
            0xFC => continue,
            0xFF => break,
            0xFD | 0xFE => {
                out.push((tag, 0));
                continue;
            }
            _ => {}
        }
        let Some(&n) = b.get(i) else { break };
        i += 1;
        let mut n = n as usize;
        if n == 0xFF {
            if i + 4 > b.len() {
                break;
            }
            n = be(b, i) as usize;
            i += 4;
        }
        let v = if n <= 4 { b.get(i..i + n).map_or(0, |s| s.iter().fold(0u32, |v, &c| v << 8 | c as u32)) } else { 0 };
        out.push((tag, v));
        i += n;
    }
    out
}

/// SCHl's payload (0x727A46): GSTR streams skip 8 bytes ("GSTR" and a
/// word) before the tags; channels (0x82), rate (0x84), samples (0x85)
/// and codec (0xA0) default to 1, 48000, 0 and 10 (0x72ABB0). A "PT"
/// header takes 22050 Hz and the same codec default (0x727A46: 0x5622).
pub fn parse_audio_header(p: &[u8]) -> Option<AudioHeader> {
    if p.len() >= 4 && &p[..4] == b"GSTR" {
        let tags = audio_tags(p.get(8..)?);
        let get = |t: u8, d: u32| tags.iter().rev().find(|(k, _)| *k == t).map_or(d, |(_, v)| *v);
        Some(AudioHeader { channels: get(0x82, 1) as u8, rate: get(0x84, 48000), samples: get(0x85, 0), codec: get(0xA0, 10) as u8, big_endian: true })
    } else if p.len() >= 2 && &p[..2] == b"PT" {
        let tags = audio_tags(p.get(4..)?);
        let get = |t: u8, d: u32| tags.iter().rev().find(|(k, _)| *k == t).map_or(d, |(_, v)| *v);
        Some(AudioHeader { channels: get(0x82, 1) as u8, rate: get(0x84, 0x5622), samples: get(0x85, 0), codec: get(0xA0, 10) as u8, big_endian: false })
    } else {
        None
    }
}

/// The video and sound headers of a movie from its first bytes (the chunks that fit in `head`; a chunk cut off at
/// the end is not read): what a listing needs without reading the file whole.
pub fn read_headers(head: &[u8]) -> Option<(Header, Option<AudioHeader>)> {
    let (mut header, mut audio) = (None, None);
    let mut at = 0;
    while at + 8 <= head.len() {
        let size = le(head, at + 4) as usize;
        if size < 8 || at + size > head.len() {
            break;
        }
        let p = &head[at + 8..at + size];
        match &head[at..at + 4] {
            b"MVhd" if p.len() >= 24 => {
                header = Some(Header {
                    width: u16::from_le_bytes([p[4], p[5]]),
                    height: u16::from_le_bytes([p[6], p[7]]),
                    frames: le(p, 8),
                    largest: le(p, 12),
                    rate: le(p, 16),
                    scale: u16::from_le_bytes([p[20], p[21]]),
                });
            }
            b"SCHl" => audio = parse_audio_header(p),
            b"MV0K" | b"MV0F" | b"SCDl" => break,
            _ => {}
        }
        at += size;
    }
    Some((header?, audio))
}

impl Movie {
    /// Split a movie into chunks: a 4-byte tag and a little-endian size
    /// that counts the 8-byte head.
    pub fn parse(data: Vec<u8>) -> Result<Movie> {
        let mut header = None;
        let mut audio = None;
        let mut frames = Vec::new();
        let mut blocks = Vec::new();
        let mut at = 0;
        while at + 8 <= data.len() {
            let tag: [u8; 4] = data[at..at + 4].try_into().unwrap();
            let size = le(&data, at + 4) as usize;
            if size < 8 || at + size > data.len() {
                bail!("bad movie chunk {:?} at {at}", String::from_utf8_lossy(&tag));
            }
            let chunk = Chunk { tag, at: at + 8, len: size - 8 };
            let p = &data[chunk.at..chunk.at + chunk.len];
            match &tag {
                b"MVhd" if p.len() >= 24 => {
                    header = Some(Header {
                        width: u16::from_le_bytes([p[4], p[5]]),
                        height: u16::from_le_bytes([p[6], p[7]]),
                        frames: le(p, 8),
                        largest: le(p, 12),
                        rate: le(p, 16),
                        scale: u16::from_le_bytes([p[20], p[21]]),
                    });
                }
                b"MV0K" => frames.push((true, chunk)),
                b"MV0F" => frames.push((false, chunk)),
                b"SCHl" => audio = parse_audio_header(p),
                b"SCDl" => blocks.push(chunk),
                _ => {}
            }
            at += size;
        }
        let header = header.context("no MVhd chunk")?;
        Ok(Movie { data, header, audio, frames, blocks })
    }

    pub fn payload(&self, c: &Chunk) -> &[u8] {
        &self.data[c.at..c.at + c.len]
    }
}

