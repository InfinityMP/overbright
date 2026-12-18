//! The original's movies as open files: kind `movies` (docs/modding/asset-format/movies.md). Each `MOVIES/<stem>.vp6`
//! is `movies/<stem>/movie.toml` (`ob.movie/1.0`), `video.ivf` (the VP6 frames, unchanged, in IVF framing) and
//! `audio.bin` (the sound chunks unchanged, then the interleave as `chunk_order`), and the encoder puts the original
//! file back byte for byte (Eq2). Nothing is re-encoded: VP6 is lossy and has no free encoder, so the bitstreams are
//! kept as they are and the pictures and the sound are what the game decodes today.
//!
//! [`OpenMovie`] is the reader of the open form: header, the frames as slices of the IVF, the sound chunks as slices
//! of `audio.bin`, the interleave. A player that reads it needs no container parser of the original; it still needs a
//! VP6 decoder for the frames and the EA-XA decoder for the sound blocks.
//!
//! The movie table (`GLOBALB.BUN` chunks 0x39020) is [`MOVIE_TABLE`], a plug-in of the cars kind.

use crate::digest::{Alg, Digest};
use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{Decoded, DecodedFile, InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{ChunkInfo, Claim, Container, Fate, Layout, Node, Proof};
use crate::roads_text::{BytesModel, Tab};
use crate::text::{self, Supported};
use crate::{Refusal, Rule};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;

pub const SCHEMA: &str = "ob.movie/1.0";
pub const TABLE_SCHEMA: &str = "ob.movie-table/1.0";
pub const DIR: &str = "movies/";
pub const TABLE_ITEM: &str = "movies/table.toml";
/// The table's chunk in `GLOBALB.BUN`.
pub const TABLE_CHUNK: u32 = 0x0003_9020;
/// Rows of the table the engine reads (the chunk's body: 8 bytes of fill, then the 32-byte record).
const ROW_FILL: usize = 8;
const RECORD: usize = 32;
const NAME_MAX: usize = 30;

const SUPPORTED: &[Supported] = &[Supported { kind: "movie", major: 1, minor: 0 }];
const TABLE_SUPPORTED: &[Supported] = &[Supported { kind: "movie-table", major: 1, minor: 0 }];

/// The IVF framing (movies.md §3.1).
const IVF_HEAD: usize = 32;
const IVF_FRAME_HEAD: usize = 12;
/// The most frames and sound chunks one movie may hold (the longest original has 2,800 frames).
const MAX_FRAMES: usize = 1 << 20;
const MAX_FILE: usize = 1 << 31;
/// The sound chunks' tags, in the order a stream holds them.
const SOUND_TAGS: [&[u8; 4]; 4] = [b"SCHl", b"SCCl", b"SCDl", b"SCEl"];

fn le32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at.checked_add(4)?).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn le16(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at.checked_add(2)?).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn mov(rule: Rule, msg: impl Into<String>) -> Refusal {
    Refusal::new(rule, msg)
}

/// The key of a movie file: its name without `.vp6`, when it is a name the format keys (`[A-Za-z0-9_]{1,63}`).
pub fn stem_of(path: &str) -> Option<&str> {
    let name = path.rsplit('/').next()?;
    let (stem, ext) = name.rsplit_once('.')?;
    (ext.eq_ignore_ascii_case("vp6")
        && (1..=63).contains(&stem.len())
        && stem.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
    .then_some(stem)
}

fn item_path(stem: &str, file: &str) -> String {
    format!("{DIR}{stem}/{file}")
}

fn num<'a>(t: &mut Tab<'a>, k: &'a str, hi: i64, d: Option<i64>) -> Result<i64, Refusal> {
    t.int(k, 0, hi, d)
}

/// An array descriptor of `audio.bin`: (offset, count).
fn descriptor<'a>(at: &mut Tab<'a>, k: &'a str, layout: &str) -> Result<(usize, usize), Refusal> {
    let d = at.table(k)?.ok_or_else(|| mov(Rule::Conv5, format!("audio: `{k}` missing")))?;
    let mut dt = Tab::new(d, k);
    let f = dt.str("file")?.unwrap_or("").to_string();
    let off = dt.int("offset", 0, MAX_FILE as i64, None)? as usize;
    let count = dt.int("count", 0, MAX_FILE as i64, None)? as usize;
    let l = dt.str("layout")?.unwrap_or("").to_string();
    dt.finish()?;
    if f != "audio.bin" || l != layout {
        return Err(mov(Rule::Mov4, format!("audio.{k}: file {f:?} layout {l:?}, expected audio.bin {layout}")));
    }
    Ok((off, count))
}

// ---- the open form ------------------------------------------------------------------------------------------------

/// The header words of a movie (`MVhd`, movies.md §3.3): every byte of the chunk's payload.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Head {
    /// `MVhd` +0: **open**, zero in every original.
    pub u_0x00: u32,
    pub width: u16,
    pub height: u16,
    pub frames: u32,
    pub largest_frame: u32,
    pub rate: u32,
    pub scale: u32,
}

/// What the sound's `SCHl` says (checked against the TOML).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound {
    pub channels: u8,
    pub rate_hz: u32,
    pub frames: u32,
}

/// One movie of the open form, over the bytes of its `video.ivf` and `audio.bin`.
pub struct OpenMovie<'a> {
    pub name: String,
    pub head: Head,
    pub sound: Option<Sound>,
    ivf: &'a [u8],
    audio: &'a [u8],
    /// Per frame: the payload's range in the IVF.
    frames: Vec<(usize, usize)>,
    /// Per sound chunk: (tag, range in `audio.bin` of the whole chunk, video frames before it in the original).
    chunks: Vec<([u8; 4], usize, usize, u32)>,
}

impl<'a> OpenMovie<'a> {
    /// The movie the three files hold. Refused with the rule the movie page names (`MOV.1`–`MOV.5`, `CONV.*`).
    pub fn parse(toml_text: &[u8], ivf: &'a [u8], audio: Option<&'a [u8]>) -> Result<OpenMovie<'a>, Refusal> {
        let src = text::decode(toml_text, 1 << 20, Rule::Conv1)?;
        let doc = text::parse_toml(src)?;
        text::check_schema(&doc, SUPPORTED)?;
        let mut t = Tab::new(&doc, "movie.toml");
        t.str("schema")?;
        let name = t.str("name")?.ok_or_else(|| mov(Rule::Conv5, "movie.toml: `name` missing"))?.to_string();
        let head = Head {
            u_0x00: num(&mut t, "u_0x00", u32::MAX.into(), Some(0))? as u32,
            width: num(&mut t, "width", 65535, None)? as u16,
            height: num(&mut t, "height", 65535, None)? as u16,
            frames: num(&mut t, "frames", MAX_FRAMES as i64, None)? as u32,
            largest_frame: num(&mut t, "largest_frame", u32::MAX.into(), None)? as u32,
            rate: num(&mut t, "rate", u32::MAX.into(), None)? as u32,
            scale: num(&mut t, "scale", u32::MAX.into(), None)? as u32,
        };
        let video = t.table("video")?.ok_or_else(|| mov(Rule::Conv5, "movie.toml: `video` missing"))?;
        let mut v = Tab::new(video, "video");
        let (file, codec) = (v.str("file")?.unwrap_or(""), v.str("codec")?.unwrap_or(""));
        let digest = v.str("digest")?.map(str::to_string);
        v.finish()?;
        if file != "video.ivf" || codec != "vp6" {
            return Err(mov(Rule::Mov7, format!("video: file {file:?}, codec {codec:?}: this reader reads video.ivf with vp6")));
        }
        if let Some(d) = digest
            && Digest::parse(&d)?.alg().of(ivf) != Digest::parse(&d)?
        {
            return Err(mov(Rule::Mov1, "video.ivf does not have the digest movie.toml records"));
        }
        let audio_table = t.table("audio")?;
        let (sound, order_desc, stream_desc) = match audio_table {
            None => (None, None, None),
            Some(a) => {
                let mut at = Tab::new(a, "audio");
                let stream = descriptor(&mut at, "stream", "ea_stream")?;
                let order = descriptor(&mut at, "order", "chunk_order")?;
                let codec = at.str("codec")?.unwrap_or("");
                let s = Sound {
                    channels: at.int("channels", 1, 8, None)? as u8,
                    rate_hz: at.int("rate_hz", 1, 400_000, None)? as u32,
                    frames: at.int("frames", 0, u32::MAX.into(), None)? as u32,
                };
                at.finish()?;
                if codec != "ea_xa" {
                    return Err(mov(Rule::Mov7, format!("audio.codec {codec:?}: this reader reads ea_xa")));
                }
                (Some(s), Some(order), Some(stream))
            }
        };
        t.finish()?;
        // The IVF.
        if ivf.len() < IVF_HEAD || &ivf[..4] != b"DKIF" || le16(ivf, 4) != Some(0) || le16(ivf, 6) != Some(32) {
            return Err(mov(Rule::Mov1, "video.ivf is not an IVF with a 32-byte header"));
        }
        if !matches!(&ivf[8..12], b"VP60" | b"VP61" | b"VP62") {
            return Err(mov(Rule::Mov1, "video.ivf: the FourCC is not VP60, VP61 or VP62"));
        }
        let same = le16(ivf, 12) == Some(head.width)
            && le16(ivf, 14) == Some(head.height)
            && le32(ivf, 16) == Some(head.rate)
            && le32(ivf, 20) == Some(head.scale)
            && le32(ivf, 24) == Some(head.frames);
        if !same {
            return Err(mov(Rule::Mov1, "video.ivf: size, time base or frame count differ from movie.toml"));
        }
        let mut frames = Vec::with_capacity(head.frames as usize);
        let mut at = IVF_HEAD;
        for i in 0..head.frames as u64 {
            let size = le32(ivf, at).ok_or_else(|| mov(Rule::Mov3, format!("video.ivf ends inside frame {i}'s header")))? as usize;
            let pts = ivf.get(at + 4..at + 12).map(|s| u64::from_le_bytes(s.try_into().unwrap()));
            if pts != Some(i) || size == 0 {
                return Err(mov(Rule::Mov3, format!("frame {i}: timestamp {pts:?}, size {size}")));
            }
            let start = at + IVF_FRAME_HEAD;
            let end = start.checked_add(size).filter(|&e| e <= ivf.len()).ok_or_else(|| mov(Rule::Mov3, format!("frame {i} runs past video.ivf")))?;
            frames.push((start, end));
            at = end;
        }
        if at != ivf.len() {
            return Err(mov(Rule::Mov3, "video.ivf has bytes after its last frame"));
        }
        if frames.first().is_some_and(|&(s, _)| ivf[s] & 0x80 != 0) {
            return Err(mov(Rule::Mov2, "the first frame is not a key frame"));
        }
        // The sound.
        let mut chunks = Vec::new();
        let mut audio_bytes: &[u8] = &[];
        if let (Some(audio), Some((o_off, o_count)), Some((s_off, s_len))) = (audio, order_desc, stream_desc) {
            audio_bytes = audio;
            let stream = audio.get(s_off..s_off.saturating_add(s_len)).ok_or_else(|| mov(Rule::Mov4, "the stream lies outside audio.bin"))?;
            let order_end = o_off.checked_add(o_count.checked_mul(4).ok_or_else(|| mov(Rule::Mov5, "chunk_order too long"))?);
            let order = order_end.and_then(|e| audio.get(o_off..e)).ok_or_else(|| mov(Rule::Mov5, "chunk_order lies outside audio.bin"))?;
            let mut p = 0;
            while p < stream.len() {
                let size = le32(stream, p + 4).map(|s| s as usize).filter(|&s| s >= 8 && p + s <= stream.len());
                let (Some(size), Some(tag)) = (size, stream.get(p..p + 4)) else {
                    return Err(mov(Rule::Mov4, format!("the sound stream has a bad chunk at {p}")));
                };
                if !SOUND_TAGS.iter().any(|t| t[..] == *tag) {
                    return Err(mov(Rule::Mov4, format!("the sound stream holds a chunk {:?}", String::from_utf8_lossy(tag))));
                }
                chunks.push(([tag[0], tag[1], tag[2], tag[3]], s_off + p, s_off + p + size, 0u32));
                p += size;
            }
            if chunks.len() != o_count {
                return Err(mov(Rule::Mov5, format!("chunk_order has {o_count} entries for {} chunks", chunks.len())));
            }
            let mut prev = 0u32;
            for (c, w) in chunks.iter_mut().zip(order.chunks_exact(4)) {
                let v = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
                if v < prev || v > head.frames {
                    return Err(mov(Rule::Mov5, "chunk_order decreases or exceeds the frame count"));
                }
                c.3 = v;
                prev = v;
            }
            let first = chunks.first().map(|c| (c.0, c.1, c.2));
            let schl = first.filter(|c| &c.0 == b"SCHl").ok_or_else(|| mov(Rule::Mov4, "the sound stream does not start with SCHl"))?;
            let h = ob_formats::formats::movie::parse_audio_header(&audio[schl.1 + 8..schl.2])
                .ok_or_else(|| mov(Rule::Mov4, "SCHl is neither GSTR nor PT"))?;
            let want = sound.ok_or_else(|| mov(Rule::Mov4, "no sound table"))?;
            if h.codec != 10 || h.channels != want.channels || h.rate != want.rate_hz || h.samples != want.frames {
                return Err(mov(Rule::Mov4, "the sound header differs from movie.toml"));
            }
        }
        Ok(OpenMovie { name, head, sound, ivf, audio: audio_bytes, frames, chunks })
    }

    /// Frame `i`'s VP6 payload and whether it is a key frame (the first bit of its header is 0).
    pub fn frame(&self, i: usize) -> Option<(bool, &'a [u8])> {
        let &(s, e) = self.frames.get(i)?;
        let b = &self.ivf[s..e];
        Some((b[0] & 0x80 == 0, b))
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// The sound chunks in file order: (tag, payload without the 8-byte head, video frames before it).
    pub fn sound_chunks(&self) -> impl Iterator<Item = ([u8; 4], &'a [u8], u32)> + '_ {
        self.chunks.iter().map(|&(tag, s, e, before)| (tag, &self.audio[s + 8..e], before))
    }

    /// The `SCDl` blocks' payloads in order (what the EA-XA decoder takes).
    pub fn sound_blocks(&self) -> impl Iterator<Item = &'a [u8]> + '_ {
        self.sound_chunks().filter(|c| &c.0 == b"SCDl").map(|c| c.1)
    }

    /// The original `.vp6` file: `MVhd`, then for each frame the sound chunks that precede it and the frame, then the
    /// sound chunks that follow the last frame (movies.md §6).
    pub fn rebuild(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.ivf.len() + self.audio.len());
        out.extend_from_slice(b"MVhd");
        out.extend_from_slice(&32u32.to_le_bytes());
        out.extend_from_slice(&self.head.u_0x00.to_le_bytes());
        out.extend_from_slice(&self.head.width.to_le_bytes());
        out.extend_from_slice(&self.head.height.to_le_bytes());
        out.extend_from_slice(&self.head.frames.to_le_bytes());
        out.extend_from_slice(&self.head.largest_frame.to_le_bytes());
        out.extend_from_slice(&self.head.rate.to_le_bytes());
        out.extend_from_slice(&self.head.scale.to_le_bytes());
        let mut next = 0;
        for i in 0..=self.frames.len() {
            while next < self.chunks.len() && self.chunks[next].3 as usize == i {
                let (_, s, e, _) = self.chunks[next];
                out.extend_from_slice(&self.audio[s..e]);
                next += 1;
            }
            if let Some((key, b)) = self.frame(i) {
                out.extend_from_slice(if key { b"MV0K" } else { b"MV0F" });
                out.extend_from_slice(&(b.len() as u32 + 8).to_le_bytes());
                out.extend_from_slice(b);
            }
        }
        // Chunks whose count is below the previous one cannot occur (parse refuses them), so none are left.
        out
    }
}

// ---- the importer -------------------------------------------------------------------------------------------------

/// The three files of one original movie.
pub struct Split {
    pub toml: String,
    pub ivf: Vec<u8>,
    pub audio: Option<Vec<u8>>,
}

/// Splits an original `.vp6` into its open files. `Err` (the reason) when the file is not exactly what the format
/// holds: a chunk other than the seven tags, bytes after the last chunk, a key bit that disagrees with the tag, a
/// frame count other than the header's. The importer then keeps the file whole.
pub fn split(stem: &str, file: &[u8]) -> Result<Split, String> {
    let mut head = None;
    let mut frames: Vec<(bool, &[u8])> = Vec::new();
    let mut sound: Vec<(&[u8], u32)> = Vec::new();
    let mut at = 0;
    while at < file.len() {
        let size = le32(file, at + 4).map(|s| s as usize).filter(|&s| s >= 8 && at + s <= file.len());
        let (Some(size), Some(tag)) = (size, file.get(at..at + 4)) else { return Err(format!("a bad chunk at {at}")) };
        let body = &file[at + 8..at + size];
        match tag {
            b"MVhd" if at == 0 && body.len() == 24 => {
                head = Some(Head {
                    u_0x00: le32(body, 0).unwrap(),
                    width: le16(body, 4).unwrap(),
                    height: le16(body, 6).unwrap(),
                    frames: le32(body, 8).unwrap(),
                    largest_frame: le32(body, 12).unwrap(),
                    rate: le32(body, 16).unwrap(),
                    scale: le32(body, 20).unwrap(),
                });
            }
            b"MV0K" | b"MV0F" => {
                let key = tag == b"MV0K";
                if body.is_empty() || (body[0] & 0x80 == 0) != key {
                    return Err(format!("frame {}: the key bit disagrees with the chunk tag, or it is empty", frames.len()));
                }
                frames.push((key, body));
            }
            t if SOUND_TAGS.iter().any(|s| &s[..] == t) => sound.push((&file[at..at + size], frames.len() as u32)),
            t => return Err(format!("a chunk {:?} at {at}", String::from_utf8_lossy(t))),
        }
        at += size;
    }
    let head = head.ok_or("no MVhd chunk first")?;
    if head.frames as usize != frames.len() || frames.is_empty() {
        return Err(format!("the header says {} frames, the file holds {}", head.frames, frames.len()));
    }
    let mut ivf = Vec::with_capacity(file.len());
    ivf.extend_from_slice(b"DKIF");
    ivf.extend_from_slice(&0u16.to_le_bytes());
    ivf.extend_from_slice(&32u16.to_le_bytes());
    ivf.extend_from_slice(b"VP61");
    ivf.extend_from_slice(&head.width.to_le_bytes());
    ivf.extend_from_slice(&head.height.to_le_bytes());
    ivf.extend_from_slice(&head.rate.to_le_bytes());
    ivf.extend_from_slice(&head.scale.to_le_bytes());
    ivf.extend_from_slice(&head.frames.to_le_bytes());
    ivf.extend_from_slice(&0u32.to_le_bytes());
    for (i, (_, b)) in frames.iter().enumerate() {
        ivf.extend_from_slice(&(b.len() as u32).to_le_bytes());
        ivf.extend_from_slice(&(i as u64).to_le_bytes());
        ivf.extend_from_slice(b);
    }
    let mut toml = String::new();
    let _ = writeln!(toml, "schema = \"{SCHEMA}\"\nname = \"{stem}\"\nwidth = {}\nheight = {}\nframes = {}", head.width, head.height, head.frames);
    let _ = writeln!(toml, "largest_frame = {}\nrate = {}\nscale = {}", head.largest_frame, head.rate, head.scale);
    if head.u_0x00 != 0 {
        let _ = writeln!(toml, "u_0x00 = {}", head.u_0x00);
    }
    let _ = writeln!(toml, "video = {{ file = \"video.ivf\", codec = \"vp6\", digest = \"{}\" }}", Alg::Xxh3_128.of(&ivf));
    let audio = if sound.is_empty() {
        None
    } else {
        let schl = sound.first().filter(|c| &c.0[..4] == b"SCHl").ok_or("the sound does not start with SCHl")?;
        let h = ob_formats::formats::movie::parse_audio_header(&schl.0[8..]).ok_or("the SCHl header is neither GSTR nor PT")?;
        if h.codec != 10 {
            return Err(format!("sound codec {} (only EA-XA, 10, is written)", h.codec));
        }
        let mut a: Vec<u8> = sound.iter().flat_map(|c| c.0.iter().copied()).collect();
        let stream_len = a.len();
        a.resize(stream_len.next_multiple_of(16), 0);
        let order_at = a.len();
        for c in &sound {
            a.extend_from_slice(&c.1.to_le_bytes());
        }
        let _ = writeln!(toml, "\n[audio]");
        let _ = writeln!(toml, "stream = {{ file = \"audio.bin\", offset = 0, count = {stream_len}, layout = \"ea_stream\" }}");
        let _ = writeln!(toml, "order = {{ file = \"audio.bin\", offset = {order_at}, count = {}, layout = \"chunk_order\" }}", sound.len());
        let _ = writeln!(toml, "codec = \"ea_xa\"\nchannels = {}\nrate_hz = {}\nframes = {}", h.channels, h.rate, h.samples);
        Some(a)
    };
    Ok(Split { toml, ivf, audio })
}

/// The original file the three files stand for.
pub fn rebuild(toml: &[u8], ivf: &[u8], audio: Option<&[u8]>) -> Result<Vec<u8>, Refusal> {
    Ok(OpenMovie::parse(toml, ivf, audio)?.rebuild())
}

/// What a decoder sees of a movie, as text: the header words the player reads, the sound header, every frame by its
/// key flag and digest, every sound block by its digest. Eq1 compares it for the engine's parse of the original and
/// for the reader of the open files.
struct Seen {
    out: String,
}

impl Seen {
    fn new(width: u16, height: u16, frames: u32, largest: u32, rate: u32, scale: u16, audio: Option<(u8, u32, u32, u8, bool)>) -> Seen {
        let mut out = format!("{width}x{height} frames {frames} largest {largest} rate {rate} scale {scale}\n");
        let _ = writeln!(out, "audio {audio:?}");
        Seen { out }
    }
    fn frame(&mut self, key: bool, b: &[u8]) {
        let _ = writeln!(self.out, "F {key} {} {}", b.len(), Alg::Xxh3_128.of(b));
    }
    fn block(&mut self, b: &[u8]) {
        let _ = writeln!(self.out, "B {} {}", b.len(), Alg::Xxh3_128.of(b));
    }
}

fn seen_original(bytes: &[u8]) -> Result<Seen, String> {
    let m = ob_formats::formats::movie::Movie::parse(bytes.to_vec()).map_err(|e| format!("{e:#}"))?;
    let h = m.header;
    let a = m.audio.map(|a| (a.channels, a.rate, a.samples, a.codec, a.big_endian));
    let mut s = Seen::new(h.width, h.height, h.frames, h.largest, h.rate, h.scale, a);
    for (key, c) in &m.frames {
        s.frame(*key, m.payload(c));
    }
    for c in &m.blocks {
        s.block(m.payload(c));
    }
    Ok(s)
}

fn seen_open(m: &OpenMovie) -> Seen {
    let h = m.head;
    let a = m.sound.map(|s| {
        let big = m.sound_chunks().next().is_some_and(|c| c.1.starts_with(b"GSTR"));
        (s.channels, s.rate_hz, s.frames, 10u8, big)
    });
    let mut s = Seen::new(h.width, h.height, h.frames, h.largest_frame, h.rate, h.scale as u16, a);
    for i in 0..m.frame_count() {
        let (key, b) = m.frame(i).unwrap();
        s.frame(key, b);
    }
    for b in m.sound_blocks() {
        s.block(b);
    }
    s
}

pub struct Movies;
pub static MOVIES: Movies = Movies;

impl Kind for Movies {
    fn name(&self) -> &'static str {
        "movies"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], 1050)
    }
    fn since_epoch(&self) -> u32 {
        10
    }
    fn version(&self) -> u32 {
        1
    }
    fn scope(&self) -> Scope {
        Scope::new(&["movies"]).files(&["MOVIES/*.vp6"])
    }

    fn decode(&self, input: &UnitInput) -> Result<Decoded, String> {
        let mut d = Decoded::default();
        for f in &input.files {
            let size = f.bytes.len() as u64;
            let content_digest = Alg::Xxh3_128.of(&f.bytes);
            let mut nodes = Vec::new();
            let mut kept = Vec::new();
            let items = stem_of(f.path).and_then(|stem| {
                let s = split(stem, &f.bytes).ok()?;
                // Only a file the encoder gives back byte for byte is decoded.
                (rebuild(s.toml.as_bytes(), &s.ivf, s.audio.as_deref()).ok()? == *f.bytes).then_some((stem, s))
            });
            match items {
                Some((stem, s)) => {
                    let mut n = Node::new("file", 0, size, Fate::Decoded);
                    n.proof = Some(Proof::Bytes);
                    n.items.push(item_path(stem, "movie.toml"));
                    n.items.push(item_path(stem, "video.ivf"));
                    d.items.push(Item { path: item_path(stem, "movie.toml"), bytes: s.toml.into_bytes(), stored: false });
                    d.items.push(Item { path: item_path(stem, "video.ivf"), bytes: s.ivf, stored: true });
                    if let Some(a) = s.audio {
                        n.items.push(item_path(stem, "audio.bin"));
                        d.items.push(Item { path: item_path(stem, "audio.bin"), bytes: a, stored: true });
                    }
                    nodes.push(n);
                }
                None => {
                    if size > 0 {
                        let mut n = Node::new("file", 0, size, Fate::Kept);
                        n.kept = Some(crate::residual::KeptRef { file: "kept".into(), offset: 0, count: size, layout: Layout::RawU8 });
                        n.reason = Some("a movie file the open form does not reproduce byte for byte".into());
                        nodes.push(n);
                        kept = f.bytes.to_vec();
                    }
                }
            }
            d.files.push(DecodedFile {
                original: f.path.to_string(),
                container: Container::Plain,
                content_size: size,
                content_digest,
                nodes,
                kept,
            });
        }
        Ok(d)
    }

    fn encode(&self, _unit: &str, items: &dyn ItemSet, _original: &str, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        let toml = node.items.first().ok_or("a movie node names its items")?;
        let ivf = node.items.get(1).ok_or("a movie node names its video")?;
        let t = items.get(toml).ok_or_else(|| format!("no item {toml}"))?;
        let v = items.get(ivf).ok_or_else(|| format!("no item {ivf}"))?;
        let a = node.items.get(2).map(|p| items.get(p).ok_or_else(|| format!("no item {p}"))).transpose()?;
        out.extend(rebuild(&t, &v, a.as_deref()).map_err(|r| format!("{} {}", r.rule.id(), r.message))?);
        Ok(())
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in &input.files {
            if let Some(stem) = stem_of(f.path)
                && let Ok(s) = seen_original(&f.bytes)
            {
                m.insert(stem.to_string(), s.out.into_bytes());
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for p in items.paths().iter().filter(|p| p.starts_with(DIR) && p.ends_with("/movie.toml")) {
            let stem = p[DIR.len()..p.len() - "/movie.toml".len()].to_string();
            let t = items.get(p).ok_or("movie.toml vanished")?;
            let v = items.get(&item_path(&stem, "video.ivf")).ok_or_else(|| format!("{stem}: no video.ivf"))?;
            let a = items.get(&item_path(&stem, "audio.bin"));
            let movie = OpenMovie::parse(&t, &v, a.as_deref()).map_err(|r| format!("{} {}: {}", r.rule.id(), stem, r.message))?;
            m.insert(stem, seen_open(&movie).out.into_bytes());
        }
        Ok(Box::new(BytesModel(m)))
    }
}

// ---- the movie table ----------------------------------------------------------------------------------------------

/// One row: the name the game asks for and the sound's volume byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub volume: u8,
}

fn row_of(body: &[u8]) -> Option<Row> {
    if body.len() != ROW_FILL + RECORD || body[..ROW_FILL].iter().any(|&b| b != 0x11) {
        return None;
    }
    let r = &body[ROW_FILL..];
    let n = r[..=NAME_MAX].iter().position(|&b| b == 0)?;
    (n >= 1
        && r[..n].iter().all(|&b| (0x20..0x7F).contains(&b) && b != b'"' && b != b'\\')
        && r[n..RECORD - 1].iter().all(|&b| b == 0)
        && r[RECORD - 1] <= 127)
        .then(|| Row { name: String::from_utf8_lossy(&r[..n]).into_owned(), volume: r[RECORD - 1] })
}

fn row_bytes(r: &Row, out: &mut Vec<u8>) {
    out.extend_from_slice(&TABLE_CHUNK.to_le_bytes());
    out.extend_from_slice(&((ROW_FILL + RECORD) as u32).to_le_bytes());
    out.extend_from_slice(&[0x11; ROW_FILL]);
    let at = out.len();
    out.resize(at + RECORD, 0);
    out[at..at + r.name.len()].copy_from_slice(r.name.as_bytes());
    out[at + RECORD - 1] = r.volume;
}

pub fn table_text(rows: &[Row]) -> String {
    let mut s = format!("schema = \"{TABLE_SCHEMA}\"\n");
    for r in rows {
        let _ = write!(s, "\n[[movie]]\nname = {}\nvolume = {}\n", text::toml_string(&r.name), r.volume);
    }
    s
}

/// The rows a table file holds, in order (`MOV.6` for a name or volume out of range).
pub fn parse_table(bytes: &[u8]) -> Result<Vec<Row>, Refusal> {
    let src = text::decode(bytes, 1 << 20, Rule::Conv1)?;
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, TABLE_SUPPORTED)?;
    let mut t = Tab::new(&doc, "table.toml");
    t.str("schema")?;
    let mut rows = Vec::new();
    for r in t.tables("movie", 4096)? {
        let mut rt = Tab::new(r, "movie");
        let name = rt.str("name")?.ok_or_else(|| mov(Rule::Conv5, "movie: `name` missing"))?.to_string();
        let volume = rt.int("volume", 0, 255, None)?;
        rt.finish()?;
        if name.is_empty() || name.len() > NAME_MAX || !name.is_ascii() || name.contains(['"', '\\']) || volume > 127 {
            return Err(mov(Rule::Mov6, format!("movie {name:?}, volume {volume}")));
        }
        rows.push(Row { name, volume: volume as u8 });
    }
    t.finish()?;
    Ok(rows)
}

/// The table's rows as the original's chunks are laid down.
pub fn table_chunks(rows: &[Row]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rows.len() * (8 + ROW_FILL + RECORD));
    rows.iter().for_each(|r| row_bytes(r, &mut out));
    out
}

/// The movie table of a whole `GLOBALB.BUN`, as the engine reads it today ([`ob_formats::formats::bundle`]'s walk
/// of the chunks 0x39020, name at +0, volume at +0x1F of the record).
fn engine_table(globalb: &[u8]) -> Vec<(String, u8)> {
    let mut out = Vec::new();
    ob_formats::formats::bundle::walk(ob_formats::formats::bundle::chunks(globalb, 0), &mut |c| {
        if c.id == TABLE_CHUNK {
            let p = c.payload();
            if p.len() >= 0x20 {
                out.push((ob_formats::formats::bundle::read_cstr(p, 0, 0x1F), p[0x1F]));
            }
        }
    });
    out
}

/// The consecutive top-level chunks 0x39020 starting at `offset` of `file`, as rows; `None` unless every one reads
/// as a row and the run is the whole of the file's such chunks.
fn run_at(file: &[u8], offset: usize) -> Option<Vec<Row>> {
    let mut rows = Vec::new();
    let mut at = offset;
    while at + 8 <= file.len() && le32(file, at) == Some(TABLE_CHUNK) {
        let size = le32(file, at + 4)? as usize;
        rows.push(row_of(file.get(at + 8..at + 8 + size)?)?);
        at += 8 + size;
    }
    (!rows.is_empty()).then_some(rows)
}

struct TableSession {
    done: bool,
}

impl Session for TableSession {
    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        if c.id != TABLE_CHUNK || c.path != format!("0x{TABLE_CHUNK:08X}") {
            return None;
        }
        // The first chunk of the run takes the rest; a second run or a row that does not read stays whole.
        let decline = || Taken { claim: Claim::Keep("a movie-table chunk the writer does not reproduce byte for byte"), items: Vec::new() };
        if self.done {
            return Some(decline());
        }
        let Some(rows) = run_at(&file.bytes, c.offset as usize) else { return Some(decline()) };
        self.done = true;
        let text = table_text(&rows);
        Some(Taken {
            claim: Claim::Decode { count: rows.len() as u32, items: vec![TABLE_ITEM.to_string()], proof: Proof::Bytes, patches: vec![] },
            items: vec![Item { path: TABLE_ITEM.to_string(), bytes: text.into_bytes(), stored: false }],
        })
    }
}

pub struct MovieTable;
pub static MOVIE_TABLE: MovieTable = MovieTable;

impl Kind for MovieTable {
    fn name(&self) -> &'static str {
        "movie-table"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], 0)
    }
    fn since_epoch(&self) -> u32 {
        10
    }
    fn version(&self) -> u32 {
        1
    }
    fn scope(&self) -> Scope {
        Scope::new(&["global"]).files(&["GLOBAL/GLOBALB.BUN"]).chunks(Chunks::Ids(&[TABLE_CHUNK])).within("cars")
    }
    fn session<'a>(&'a self, _input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(TableSession { done: false }))
    }
    fn encode(&self, _unit: &str, items: &dyn ItemSet, _original: &str, _node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        let t = items.get(TABLE_ITEM).ok_or("no item movies/table.toml")?;
        out.extend(table_chunks(&parse_table(&t).map_err(|r| format!("{} {}", r.rule.id(), r.message))?));
        Ok(())
    }
    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in &input.files {
            if f.path.eq_ignore_ascii_case("GLOBAL/GLOBALB.BUN") && run_at_any(&f.bytes) {
                m.insert("table".to_string(), format!("{:?}", engine_table(&f.bytes)).into_bytes());
            }
        }
        Ok(Box::new(BytesModel(m)))
    }
    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        if let Some(t) = items.get(TABLE_ITEM) {
            let rows = parse_table(&t).map_err(|r| format!("{} {}", r.rule.id(), r.message))?;
            // The engine's walk over the chunks the rows make.
            let bytes = table_chunks(&rows);
            m.insert("table".to_string(), format!("{:?}", engine_table(&bytes)).into_bytes());
        }
        Ok(Box::new(BytesModel(m)))
    }
}

/// Whether the file's table chunks read as a run (the model is made only for a file the kind decodes).
fn run_at_any(file: &[u8]) -> bool {
    let mut at = 0;
    while at + 8 <= file.len() {
        let size = le32(file, at + 4).unwrap_or(0) as usize;
        if le32(file, at) == Some(TABLE_CHUNK) {
            return run_at(file, at).is_some();
        }
        at += 8 + size;
    }
    false
}

/// The movie table of the mounted set or the game folder: the volume of a movie by name, as the game asks it. The
/// reader of the open form, with the original's chunks as the fallback.
pub fn volume_table(globalb: Option<&[u8]>, open: Option<&[u8]>) -> Vec<(String, u8)> {
    if let Some(t) = open.and_then(|t| parse_table(t).ok()) {
        return t.into_iter().map(|r| (r.name, r.volume)).collect();
    }
    globalb.map(engine_table).unwrap_or_default()
}

/// The shared bytes of an item (kept for readers that hold the movie while it plays).
pub type Shared = Arc<[u8]>;

#[cfg(test)]
mod tests;
