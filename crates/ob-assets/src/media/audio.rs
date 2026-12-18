//! Open audio files (WAV, FLAC, Ogg Vorbis, Ogg Opus, MP3): the formats pack sounds, speech lines and movie soundtracks
//! come in. [`Stream`] decodes a file packet by packet, [`decode_file`] whole under [`Limits`]; [`PacketDecoder`] decodes
//! the audio packets a movie container hands over (Opus, Vorbis, FLAC, PCM). Samples are `f32` in −1..1, interleaved,
//! one or two channels (more channels play their first two). The decoders are Symphonia (WAV, FLAC, Ogg Vorbis, MP3) and
//! `opus-decoder`; see docs/developing/media-licences.md.

use std::path::Path;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, CodecParameters, Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, Packet};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use super::{Limits, Res, guarded, ogg};

/// The file endings a pack's sound may have (the content decides how a file is read, not the ending).
pub const EXTENSIONS: [&str; 6] = ["wav", "flac", "ogg", "oga", "opus", "mp3"];

/// Whether `name` ends as a sound file does.
pub fn is_audio_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Wav,
    Flac,
    OggVorbis,
    OggOpus,
    Mp3,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Wav => "WAV",
            Format::Flac => "FLAC",
            Format::OggVorbis => "Ogg Vorbis",
            Format::OggOpus => "Ogg Opus",
            Format::Mp3 => "MP3",
        }
    }
}

/// The format a file's first bytes show (at least 64 bytes are needed for Ogg's codec), `None` when it is none of them.
pub fn sniff(head: &[u8]) -> Option<Format> {
    if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WAVE" {
        Some(Format::Wav)
    } else if head.starts_with(b"fLaC") {
        Some(Format::Flac)
    } else if head.starts_with(b"OggS") {
        let find = |n: &[u8]| head.windows(n.len()).any(|w| w == n);
        if find(b"OpusHead") {
            Some(Format::OggOpus)
        } else if find(b"\x01vorbis") {
            Some(Format::OggVorbis)
        } else {
            None
        }
    } else if head.starts_with(b"ID3") || (head.len() >= 2 && head[0] == 0xFF && head[1] & 0xE0 == 0xE0) {
        Some(Format::Mp3)
    } else {
        None
    }
}

/// Interleaved samples in −1..1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pcm {
    pub rate: u32,
    pub channels: usize,
    pub samples: Vec<f32>,
}

impl Pcm {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1)
    }

    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / f64::from(self.rate.max(1))
    }

    /// One channel at the game's bank scale (16-bit values as floats: −32768..32768); two channels are averaged.
    pub fn mono_16bit_scale(&self) -> Vec<f32> {
        let ch = self.channels.max(1);
        self.samples.chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32 * 32768.0).collect()
    }
}

/// What a file is, from its header.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub format: Format,
    pub rate: u32,
    pub channels: usize,
    /// The length in frames when the header says it.
    pub frames: Option<u64>,
}

// --- Opus ----------------------------------------------------------------------------------------------------------

/// An Opus stream's decoder: the header's channel count, pre-skip and gain applied.
pub struct OpusCore {
    dec: opus_decoder::OpusDecoder,
    pub channels: usize,
    pre_skip: usize,
    /// The header's pre-skip, kept for the stream's end.
    pre_skip_header: u64,
    gain: f32,
    buf: Vec<i16>,
}

impl OpusCore {
    /// From an `OpusHead` packet (RFC 7845 §5.1; Matroska's CodecPrivate is the same bytes).
    pub fn from_head(head: &[u8]) -> Res<OpusCore> {
        if head.len() < 19 || &head[..8] != b"OpusHead" {
            return Err("an Opus stream without its OpusHead".into());
        }
        if head[8] >> 4 != 0 {
            return Err(format!("Opus header version {}", head[8]));
        }
        let channels = head[9] as usize;
        let mapping = head[18];
        if !(1..=2).contains(&channels) || mapping != 0 {
            return Err(format!("Opus with {channels} channels and mapping {mapping} (mono and stereo are read)"));
        }
        let pre_skip = u16::from_le_bytes([head[10], head[11]]) as usize;
        let gain_q8 = i16::from_le_bytes([head[16], head[17]]);
        let dec = opus_decoder::OpusDecoder::new(48_000, channels).map_err(|e| format!("Opus: {e}"))?;
        let buf = vec![0i16; dec.max_frame_size_per_channel() * channels];
        Ok(OpusCore { dec, channels, pre_skip, pre_skip_header: pre_skip as u64, gain: 10f32.powf(f32::from(gain_q8) / 256.0 / 20.0), buf })
    }

    pub const RATE: u32 = 48_000;

    /// One packet's frames (interleaved, the pre-skip dropped). A damaged packet is an error; the caller goes on.
    pub fn decode(&mut self, packet: &[u8]) -> Res<Vec<f32>> {
        let n = self.dec.decode(packet, &mut self.buf, false).map_err(|e| format!("Opus: {e}"))?;
        let ch = self.channels;
        let skip = self.pre_skip.min(n);
        self.pre_skip -= skip;
        let g = self.gain / 32768.0;
        Ok(self.buf[skip * ch..n * ch].iter().map(|&s| (f32::from(s) * g).clamp(-1.0, 1.0)).collect())
    }
}

// --- Symphonia packets --------------------------------------------------------------------------------------------

/// Symphonia's decoder behind one track of packets.
struct SymPackets {
    dec: Box<dyn Decoder>,
    buf: Option<SampleBuffer<f32>>,
    track: u32,
    ts: u64,
}

impl SymPackets {
    fn decode(&mut self, data: &[u8], limits: &Limits) -> Res<(u32, usize, Vec<f32>)> {
        let packet = Packet::new_from_slice(self.track, self.ts, 0, data);
        let decoded = match self.dec.decode(&packet) {
            Ok(d) => d,
            Err(SymError::DecodeError(e)) => return Err(format!("a damaged packet ({e})")),
            Err(e) => return Err(format!("cannot be decoded ({e})")),
        };
        let spec = *decoded.spec();
        let ch = spec.channels.count();
        if ch == 0 || spec.rate < limits.rate.0 || spec.rate > limits.rate.1 {
            return Err(format!("{ch} channels at {} Hz", spec.rate));
        }
        let b = self.buf.get_or_insert_with(|| SampleBuffer::new(decoded.capacity() as u64, spec));
        if b.capacity() < decoded.capacity() * ch {
            *b = SampleBuffer::new(decoded.capacity() as u64, spec);
        }
        b.copy_interleaved_ref(decoded);
        self.ts += (b.samples().len() / ch) as u64;
        let keep = ch.min(2);
        let out = b.samples().chunks(ch).flat_map(|f| f[..keep].iter().map(|s| s.clamp(-1.0, 1.0))).collect();
        Ok((spec.rate, keep, out))
    }
}

/// An audio track of a movie container: its codec and the bytes the container keeps for the decoder.
#[derive(Clone, Debug)]
pub struct TrackDesc<'a> {
    /// Matroska's codec id (`A_OPUS`, `A_VORBIS`, `A_FLAC`, `A_PCM/INT/LIT`).
    pub codec: &'a str,
    pub private: &'a [u8],
    pub rate: u32,
    pub channels: usize,
    pub bits: u32,
}

/// Decodes the audio packets of a movie container.
pub struct PacketDecoder {
    kind: PacketKind,
    pub rate: u32,
    pub channels: usize,
    limits: Limits,
}

enum PacketKind {
    Opus(Box<OpusCore>),
    Sym(Box<SymPackets>),
    Pcm { bits: u32 },
}

fn xiph_lacing(private: &[u8]) -> Res<(Vec<u8>, Vec<u8>)> {
    // Matroska's Vorbis CodecPrivate: the packet count − 1 (2), the sizes of the first two packets in 255-runs, then the
    // identification, comment and setup headers. The decoder takes the identification and the setup header joined.
    let bad = || "the Vorbis headers of the movie's soundtrack are damaged".to_string();
    if private.first() != Some(&2) {
        return Err(bad());
    }
    let mut at = 1;
    let mut sizes = [0usize; 2];
    for s in &mut sizes {
        loop {
            let b = *private.get(at).ok_or_else(bad)?;
            at += 1;
            *s += b as usize;
            if b != 255 {
                break;
            }
        }
    }
    let ident = private.get(at..at + sizes[0]).ok_or_else(bad)?;
    let setup = private.get(at + sizes[0] + sizes[1]..).ok_or_else(bad)?;
    Ok((ident.to_vec(), setup.to_vec()))
}

impl PacketDecoder {
    pub fn new(t: &TrackDesc, limits: &Limits) -> Res<PacketDecoder> {
        let sym = |params: CodecParameters| -> Res<Box<SymPackets>> {
            let dec = symphonia::default::get_codecs()
                .make(&params, &DecoderOptions::default())
                .map_err(|e| format!("the movie's soundtrack codec is not read ({e})"))?;
            Ok(Box::new(SymPackets { dec, buf: None, track: 0, ts: 0 }))
        };
        let (kind, rate, channels) = match t.codec {
            "A_OPUS" => {
                let core = OpusCore::from_head(t.private)?;
                let ch = core.channels;
                (PacketKind::Opus(Box::new(core)), OpusCore::RATE, ch)
            }
            "A_VORBIS" => {
                let (ident, setup) = xiph_lacing(t.private)?;
                let mut params = CodecParameters::new();
                let mut extra = ident;
                extra.extend(setup);
                params.for_codec(symphonia::core::codecs::CODEC_TYPE_VORBIS).with_extra_data(extra.into_boxed_slice());
                (PacketKind::Sym(sym(params)?), t.rate, t.channels.min(2))
            }
            "A_FLAC" => {
                // "fLaC", then metadata blocks: the first is STREAMINFO (4 bytes of header, 34 of payload).
                let info = t.private.get(8..42).ok_or("the FLAC headers of the movie's soundtrack are damaged")?;
                let mut params = CodecParameters::new();
                params.for_codec(symphonia::core::codecs::CODEC_TYPE_FLAC).with_extra_data(info.to_vec().into_boxed_slice());
                (PacketKind::Sym(sym(params)?), t.rate, t.channels.min(2))
            }
            "A_PCM/INT/LIT" if matches!(t.bits, 16 | 24) && (1..=2).contains(&t.channels) => {
                (PacketKind::Pcm { bits: t.bits }, t.rate, t.channels)
            }
            other => return Err(format!("the movie's soundtrack is {other}; Opus, Vorbis, FLAC and PCM are read")),
        };
        if rate < limits.rate.0 || rate > limits.rate.1 || channels == 0 {
            return Err(format!("the movie's soundtrack has {channels} channels at {rate} Hz"));
        }
        Ok(PacketDecoder { kind, rate, channels, limits: *limits })
    }

    /// One packet's frames, interleaved. An error is one damaged packet.
    pub fn decode(&mut self, data: &[u8]) -> Res<Vec<f32>> {
        let limits = self.limits;
        guarded("the movie's soundtrack", || match &mut self.kind {
            PacketKind::Opus(o) => o.decode(data),
            PacketKind::Sym(s) => s.decode(data, &limits).map(|(_, _, v)| v),
            PacketKind::Pcm { bits } => Ok(match bits {
                16 => data.chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect(),
                _ => data.chunks_exact(3).map(|b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0).collect(),
            }),
        })
    }
}

// --- Whole files and streams --------------------------------------------------------------------------------------

/// A sound file decoded packet by packet.
pub struct Stream {
    inner: Inner,
    pub format: Format,
    pub rate: u32,
    pub channels: usize,
    pub frames: Option<u64>,
    pending: Vec<f32>,
    limits: Limits,
}

enum Inner {
    Sym { format: Box<dyn FormatReader>, packets: Box<SymPackets>, track: u32 },
    Opus { reader: ogg::Reader<Box<dyn MediaSource>>, core: Box<OpusCore>, emitted: u64, ended: bool },
}

impl Stream {
    /// Opens the file at `path` (its size within `limits`).
    pub fn open(path: &Path, limits: &Limits) -> Res<Stream> {
        let size = std::fs::metadata(path).map_err(|e| format!("cannot be read ({e})"))?.len();
        if size > limits.max_file_bytes {
            return Err(format!("{size} bytes, over the {}-byte limit", limits.max_file_bytes));
        }
        let file = std::fs::File::open(path).map_err(|e| format!("cannot be read ({e})"))?;
        Stream::from_source(Box::new(file), limits)
    }

    /// Opens a sound held in memory (tests, tools).
    pub fn from_bytes(bytes: Vec<u8>, limits: &Limits) -> Res<Stream> {
        if bytes.len() as u64 > limits.max_file_bytes {
            return Err(format!("{} bytes, over the {}-byte limit", bytes.len(), limits.max_file_bytes));
        }
        Stream::from_source(Box::new(std::io::Cursor::new(bytes)), limits)
    }

    fn from_source(mut src: Box<dyn MediaSource>, limits: &Limits) -> Res<Stream> {
        use std::io::{Read, Seek, SeekFrom};
        let mut head = [0u8; 256];
        let mut n = 0;
        while n < head.len() {
            match src.read(&mut head[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) => return Err(format!("cannot be read ({e})")),
            }
        }
        src.seek(SeekFrom::Start(0)).map_err(|e| format!("cannot be read ({e})"))?;
        let format = sniff(&head[..n]).ok_or("not a WAV, FLAC, Ogg Vorbis, Ogg Opus or MP3 file")?;
        let limits = *limits;
        guarded("the sound", move || {
            let mut s = if format == Format::OggOpus { open_opus(src, limits)? } else { open_symphonia(src, format, limits)? };
            // The first piece with samples fixes the rate and the channels (an MP3 does not say before).
            let mut tries = 0;
            while s.pending.is_empty() {
                let mut piece = Vec::new();
                if !s.decode_next(&mut piece)? {
                    return Err("it decodes to no samples".into());
                }
                s.pending = piece;
                tries += 1;
                if tries > 64 && s.pending.is_empty() {
                    return Err("it decodes to no samples".into());
                }
            }
            if s.rate < limits.rate.0 || s.rate > limits.rate.1 {
                return Err(format!("a rate of {} Hz ({}..{} Hz are read)", s.rate, limits.rate.0, limits.rate.1));
            }
            if s.channels == 0 {
                return Err("no channels".into());
            }
            Ok(s)
        })
    }

    /// Appends the next piece's samples to `out`; false at the end of the file.
    pub fn next(&mut self, out: &mut Vec<f32>) -> Res<bool> {
        if !self.pending.is_empty() {
            out.append(&mut self.pending);
            return Ok(true);
        }
        guarded("the sound", || self.decode_next(out))
    }

    fn decode_next(&mut self, out: &mut Vec<f32>) -> Res<bool> {
        let limits = self.limits;
        match &mut self.inner {
            Inner::Sym { format, packets, track } => loop {
                let packet = match format.next_packet() {
                    Ok(p) => p,
                    Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(false),
                    Err(SymError::ResetRequired) => return Ok(false),
                    Err(e) => return Err(format!("cannot be read ({e})")),
                };
                if packet.track_id() != *track {
                    continue;
                }
                match packets.decode(&packet.data, &limits) {
                    Ok((rate, ch, v)) => {
                        self.rate = rate;
                        self.channels = ch;
                        out.extend(v);
                        return Ok(true);
                    }
                    // A damaged packet is skipped, as players do.
                    Err(e) if e.starts_with("a damaged") => continue,
                    Err(e) => return Err(e),
                }
            },
            Inner::Opus { reader, core, emitted, ended } => {
                if *ended {
                    return Ok(false);
                }
                loop {
                    let Some(p) = reader.next_packet()? else {
                        *ended = true;
                        return Ok(false);
                    };
                    let mut v = match core.decode(&p.data) {
                        Ok(v) => v,
                        Err(_) => continue,
                    };
                    let ch = core.channels;
                    // The end of the stream: the last page's granule position says how many frames there are.
                    if p.last && p.granule >= 0 {
                        let total = (p.granule as u64).saturating_sub(core.pre_skip_header);
                        let room = total.saturating_sub(*emitted) as usize;
                        v.truncate(room * ch);
                        *ended = true;
                    }
                    *emitted += (v.len() / ch) as u64;
                    if v.is_empty() && *ended {
                        return Ok(false);
                    }
                    out.extend(v);
                    return Ok(true);
                }
            }
        }
    }
}

fn open_opus(src: Box<dyn MediaSource>, limits: Limits) -> Res<Stream> {
    let mut reader = ogg::Reader::new(src);
    let head = reader.next_packet()?.ok_or("an empty Ogg file")?;
    let core = OpusCore::from_head(&head.data)?;
    let tags = reader.next_packet()?.ok_or("an Ogg Opus file without its tags")?;
    if !tags.data.starts_with(b"OpusTags") {
        return Err("an Ogg Opus file without its OpusTags".into());
    }
    let channels = core.channels;
    Ok(Stream {
        inner: Inner::Opus { reader, core: Box::new(core), emitted: 0, ended: false },
        format: Format::OggOpus,
        rate: OpusCore::RATE,
        channels,
        frames: None,
        pending: Vec::new(),
        limits,
    })
}

fn open_symphonia(src: Box<dyn MediaSource>, format: Format, limits: Limits) -> Res<Stream> {
    let mss = MediaSourceStream::new(src, Default::default());
    let mut hint = Hint::new();
    hint.with_extension(match format {
        Format::Wav => "wav",
        Format::Flac => "flac",
        Format::OggVorbis => "ogg",
        _ => "mp3",
    });
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|e| format!("not readable as {} ({e})", format.name()))?;
    let reader = probed.format;
    let track = reader
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or("there is no audio in it")?
        .clone();
    let p = &track.codec_params;
    let dec = symphonia::default::get_codecs()
        .make(p, &DecoderOptions::default())
        .map_err(|e| format!("its codec is not read ({e})"))?;
    let channels = p.channels.map_or(0, |c| c.count().min(2));
    Ok(Stream {
        inner: Inner::Sym { format: reader, packets: Box::new(SymPackets { dec, buf: None, track: track.id, ts: 0 }), track: track.id },
        format,
        rate: p.sample_rate.unwrap_or(0),
        channels,
        frames: p.n_frames,
        pending: Vec::new(),
        limits,
    })
}

/// The header facts of the sound at `path` (it is opened and its first piece decoded).
pub fn probe(path: &Path, limits: &Limits) -> Res<Info> {
    let s = Stream::open(path, limits)?;
    Ok(Info { format: s.format, rate: s.rate, channels: s.channels, frames: s.frames })
}

/// The sound in `bytes`, decoded whole; refused beyond `limits.max_seconds`.
pub fn decode_bytes(bytes: Vec<u8>, limits: &Limits) -> Res<Pcm> {
    collect(Stream::from_bytes(bytes, limits)?, limits)
}

/// The sound at `path`, decoded whole; refused beyond `limits.max_seconds`.
pub fn decode_file(path: &Path, limits: &Limits) -> Res<Pcm> {
    collect(Stream::open(path, limits)?, limits)
}

fn collect(mut s: Stream, limits: &Limits) -> Res<Pcm> {
    let mut samples: Vec<f32> = Vec::new();
    loop {
        let max = (limits.max_seconds * f64::from(s.rate)) as usize * s.channels;
        if samples.len() > max {
            return Err(format!("longer than {} seconds", limits.max_seconds));
        }
        if !s.next(&mut samples)? {
            break;
        }
    }
    if samples.is_empty() {
        return Err("it decodes to no samples".into());
    }
    Ok(Pcm { rate: s.rate, channels: s.channels, samples })
}

#[cfg(test)]
pub(crate) mod tests;
