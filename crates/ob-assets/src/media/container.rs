//! Movie containers: IVF (AV1 only, no sound) always, WebM and Matroska with the `av1` feature. A [`Demuxer`] hands over
//! the packets of the file's AV1 video track and of its first audio track in file order, with their times in seconds.
//! Nothing here decodes: [`super::av1`] and [`super::audio`] do. All reads are bounded by [`Limits`].

use std::io::{BufReader, Read};
use std::path::Path;

use super::{Limits, Res};

/// The video track.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    /// The frame rate the file states (frames per second); 0 when it states none. Playback goes by the packets' times.
    pub fps: f64,
    /// The length in seconds when the container states it.
    pub duration: Option<f64>,
}

/// An audio track, as the container describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioInfo {
    /// Matroska's codec id (`A_OPUS`, `A_VORBIS`, `A_FLAC`, `A_PCM/INT/LIT`, ...).
    pub codec: String,
    pub private: Vec<u8>,
    pub rate: u32,
    pub channels: usize,
    pub bits: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    Video,
    Audio,
}

/// One packet of the file.
#[derive(Clone, Debug)]
pub struct Packet {
    pub track: Track,
    pub data: Vec<u8>,
    /// The presentation time in seconds.
    pub pts: f64,
    pub key: bool,
}

pub trait Demuxer: Send {
    fn video(&self) -> &VideoInfo;
    fn audio(&self) -> Option<&AudioInfo>;
    /// The AV1 decoder's configuration OBUs (Matroska's `av1C` after its 4 bytes), sent before the first packet.
    fn config_obus(&self) -> &[u8] {
        &[]
    }
    /// The next packet; `None` at the end of the file. An error is a damaged file (what was read is still played).
    fn next(&mut self) -> Res<Option<Packet>>;
}

/// The container a file's first bytes show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ivf,
    Matroska,
}

pub fn sniff(head: &[u8]) -> Option<Kind> {
    if head.starts_with(b"DKIF") {
        Some(Kind::Ivf)
    } else if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        Some(Kind::Matroska)
    } else {
        None
    }
}

/// The file endings a pack's movie may have besides `.vp6`.
pub const EXTENSIONS: [&str; 3] = ["ivf", "webm", "mkv"];

/// Opens the movie file at `path` (its size within `limits`).
pub fn open(path: &Path, limits: &Limits) -> Res<Box<dyn Demuxer>> {
    let size = std::fs::metadata(path).map_err(|e| format!("cannot be read ({e})"))?.len();
    if size > limits.max_file_bytes {
        return Err(format!("{size} bytes, over the {}-byte limit", limits.max_file_bytes));
    }
    let mut file = std::fs::File::open(path).map_err(|e| format!("cannot be read ({e})"))?;
    let mut head = [0u8; 4];
    let n = file.read(&mut head).map_err(|e| format!("cannot be read ({e})"))?;
    match sniff(&head[..n]) {
        Some(Kind::Ivf) => {
            use std::io::Seek;
            file.rewind().map_err(|e| e.to_string())?;
            Ok(Box::new(Ivf::open(BufReader::with_capacity(1 << 16, file), limits)?))
        }
        #[cfg(feature = "av1")]
        Some(Kind::Matroska) => {
            use std::io::Seek;
            file.rewind().map_err(|e| e.to_string())?;
            Ok(Box::new(mkv::Matroska::open(BufReader::with_capacity(1 << 16, file), limits)?))
        }
        #[cfg(not(feature = "av1"))]
        Some(Kind::Matroska) => Err("this build has no WebM / Matroska reader".into()),
        None => Err("not an IVF, WebM or Matroska file".into()),
    }
}

/// Opens a movie held in memory (tests, tools).
pub fn open_bytes(bytes: Vec<u8>, limits: &Limits) -> Res<Box<dyn Demuxer>> {
    if bytes.len() as u64 > limits.max_file_bytes {
        return Err(format!("{} bytes, over the {}-byte limit", bytes.len(), limits.max_file_bytes));
    }
    match sniff(&bytes) {
        Some(Kind::Ivf) => Ok(Box::new(Ivf::open(std::io::Cursor::new(bytes), limits)?)),
        #[cfg(feature = "av1")]
        Some(Kind::Matroska) => Ok(Box::new(mkv::Matroska::open(std::io::Cursor::new(bytes), limits)?)),
        #[cfg(not(feature = "av1"))]
        Some(Kind::Matroska) => Err("this build has no WebM / Matroska reader".into()),
        None => Err("not an IVF, WebM or Matroska file".into()),
    }
}

// --- IVF -----------------------------------------------------------------------------------------------------------

/// An IVF file: a 32-byte header ("DKIF", the version, the header size, the codec "AV01", the size, the time base and the
/// frame count), then frames of a 12-byte header (size, time stamp) and their data.
pub struct Ivf<R: Read + Send> {
    r: R,
    video: VideoInfo,
    /// Seconds per time-stamp unit.
    unit: f64,
    last: f64,
    max_packet: usize,
    done: bool,
}

impl<R: Read + Send> Ivf<R> {
    pub fn open(mut r: R, limits: &Limits) -> Res<Ivf<R>> {
        let mut h = [0u8; 32];
        r.read_exact(&mut h).map_err(|_| "an IVF file cut short before its header ends".to_string())?;
        if &h[..4] != b"DKIF" {
            return Err("not an IVF file".into());
        }
        let header_size = u16::from_le_bytes([h[6], h[7]]) as usize;
        if header_size < 32 || header_size > 4096 {
            return Err(format!("an IVF header of {header_size} bytes"));
        }
        if &h[8..12] != b"AV01" {
            let fourcc: String = h[8..12].iter().map(|&c| if c.is_ascii_graphic() { c as char } else { '?' }).collect();
            return Err(format!("the video is {fourcc}, not AV1 (AV01)"));
        }
        let (w, hgt) = (u32::from(u16::from_le_bytes([h[12], h[13]])), u32::from(u16::from_le_bytes([h[14], h[15]])));
        let (den, num) = (u32::from_le_bytes(h[16..20].try_into().unwrap()), u32::from_le_bytes(h[20..24].try_into().unwrap()));
        if den == 0 || num == 0 {
            return Err("an IVF time base of zero".into());
        }
        check_size(w, hgt, limits)?;
        if header_size > 32 {
            let mut skip = vec![0u8; header_size - 32];
            r.read_exact(&mut skip).map_err(|_| "an IVF file cut short before its header ends".to_string())?;
        }
        let unit = f64::from(num) / f64::from(den);
        Ok(Ivf {
            r,
            video: VideoInfo { width: w, height: hgt, fps: f64::from(den) / f64::from(num), duration: None },
            unit,
            last: 0.0,
            max_packet: limits.max_packet_bytes,
            done: false,
        })
    }
}

/// A picture size within the limits.
pub fn check_size(w: u32, h: u32, limits: &Limits) -> Res<()> {
    if w == 0 || h == 0 {
        return Err("a video with no size".into());
    }
    if w > limits.max_side || h > limits.max_side || u64::from(w) * u64::from(h) > limits.max_pixels {
        return Err(format!("a video of {w}x{h} pixels (at most {} per side and {} pixels)", limits.max_side, limits.max_pixels));
    }
    Ok(())
}

impl<R: Read + Send> Demuxer for Ivf<R> {
    fn video(&self) -> &VideoInfo {
        &self.video
    }
    fn audio(&self) -> Option<&AudioInfo> {
        None
    }
    fn next(&mut self) -> Res<Option<Packet>> {
        if self.done {
            return Ok(None);
        }
        let mut fh = [0u8; 12];
        let mut got = 0;
        while got < fh.len() {
            match self.r.read(&mut fh[got..]) {
                Ok(0) => {
                    self.done = true;
                    // A clean end, or cut inside a frame header: what came before plays.
                    return if got == 0 { Ok(None) } else { Err("the IVF file is cut short".into()) };
                }
                Ok(n) => got += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => {
                    self.done = true;
                    return Err(format!("the IVF file cannot be read ({e})"));
                }
            }
        }
        let size = u32::from_le_bytes(fh[..4].try_into().unwrap()) as usize;
        let pts = u64::from_le_bytes(fh[4..].try_into().unwrap());
        if size > self.max_packet {
            self.done = true;
            return Err(format!("an IVF frame of {size} bytes (over the {}-byte limit)", self.max_packet));
        }
        // Read through `take`: a frame size past the end of the file does not allocate the size it claims.
        let mut data = Vec::new();
        let n = (&mut self.r).take(size as u64).read_to_end(&mut data).map_err(|e| e.to_string())?;
        if n < size {
            self.done = true;
            return Err("the IVF file is cut short".into());
        }
        // Times never go back: a stamp below the last is taken as the last.
        let t = (pts as f64 * self.unit).max(self.last);
        self.last = t;
        // IVF has no keyframe flag; the decoder finds them (the first frame is the one that must be).
        Ok(Some(Packet { track: Track::Video, data, pts: t, key: false }))
    }
}

/// An IVF file of `frames` (data, time stamp) for tests and tools: `fps` frames per second as the time base.
pub fn write_ivf(w: u16, h: u16, rate: u32, scale: u32, frames: &[(&[u8], u64)]) -> Vec<u8> {
    let mut o = b"DKIF".to_vec();
    o.extend(0u16.to_le_bytes());
    o.extend(32u16.to_le_bytes());
    o.extend(b"AV01");
    o.extend(w.to_le_bytes());
    o.extend(h.to_le_bytes());
    o.extend(rate.to_le_bytes());
    o.extend(scale.to_le_bytes());
    o.extend((frames.len() as u32).to_le_bytes());
    o.extend(0u32.to_le_bytes());
    for (d, pts) in frames {
        o.extend((d.len() as u32).to_le_bytes());
        o.extend(pts.to_le_bytes());
        o.extend(*d);
    }
    o
}

// --- Matroska / WebM -------------------------------------------------------------------------------------------------

#[cfg(feature = "av1")]
pub mod mkv {
    use std::io::{Read, Seek};

    use matroska_demuxer::{Frame, MatroskaFile, TrackType};

    use super::*;

    pub struct Matroska<R: Read + Seek + Send> {
        file: MatroskaFile<R>,
        video: VideoInfo,
        audio: Option<AudioInfo>,
        config: Vec<u8>,
        vtrack: u64,
        atrack: Option<u64>,
        /// Seconds per time-stamp unit.
        unit: f64,
        frame: Frame,
        max_packet: usize,
        done: bool,
        /// Opus's codec delay is in the OpusHead; Matroska's own is not needed.
        last: f64,
    }

    impl<R: Read + Seek + Send> Matroska<R> {
        pub fn open(r: R, limits: &Limits) -> Res<Matroska<R>> {
            super::super::guarded("the movie", || {
                let file = MatroskaFile::open(r).map_err(|e| format!("not a readable WebM / Matroska file ({e})"))?;
                let tracks = file.tracks();
                let v = tracks
                    .iter()
                    .find(|t| t.track_type() == TrackType::Video)
                    .ok_or("the file has no video track")?;
                if v.codec_id() != "V_AV1" {
                    return Err(format!("the video is {}, not AV1 (V_AV1)", v.codec_id()));
                }
                let vid = v.video().ok_or("the video track has no picture size")?;
                let (w, h) = (vid.pixel_width().get(), vid.pixel_height().get());
                let (w, h) = (u32::try_from(w).unwrap_or(u32::MAX), u32::try_from(h).unwrap_or(u32::MAX));
                check_size(w, h, limits)?;
                // The av1C record: 4 bytes, then the configuration OBUs (the sequence header).
                let config = v.codec_private().and_then(|p| p.get(4..)).unwrap_or(&[]).to_vec();
                let fps = v.default_duration().map_or(0.0, |d| 1e9 / d.get() as f64);
                let a = tracks.iter().find(|t| t.track_type() == TrackType::Audio);
                let audio = a.and_then(|t| {
                    let au = t.audio()?;
                    Some(AudioInfo {
                        codec: t.codec_id().to_string(),
                        private: t.codec_private().unwrap_or(&[]).to_vec(),
                        rate: au.sampling_frequency() as u32,
                        channels: au.channels().get() as usize,
                        bits: au.bit_depth().map_or(0, |b| b.get() as u32),
                    })
                });
                let unit = file.info().timestamp_scale().get() as f64 / 1e9;
                let duration = file.info().duration().map(|d| d * unit).filter(|d| d.is_finite() && *d > 0.0);
                let (vtrack, atrack) = (v.track_number().get(), a.map(|t| t.track_number().get()));
                Ok(Matroska {
                    file,
                    video: VideoInfo { width: w, height: h, fps, duration },
                    audio,
                    config,
                    vtrack,
                    atrack,
                    unit,
                    frame: Frame::default(),
                    max_packet: limits.max_packet_bytes,
                    done: false,
                    last: 0.0,
                })
            })
        }
    }

    impl<R: Read + Seek + Send> Demuxer for Matroska<R> {
        fn video(&self) -> &VideoInfo {
            &self.video
        }
        fn audio(&self) -> Option<&AudioInfo> {
            self.audio.as_ref()
        }
        fn config_obus(&self) -> &[u8] {
            &self.config
        }
        fn next(&mut self) -> Res<Option<Packet>> {
            loop {
                if self.done {
                    return Ok(None);
                }
                let (vtrack, atrack, max, unit) = (self.vtrack, self.atrack, self.max_packet, self.unit);
                let more = {
                    let (file, frame) = (&mut self.file, &mut self.frame);
                    super::super::guarded("the movie", || file.next_frame(frame).map_err(|e| format!("the movie file is damaged ({e})")))
                };
                let more = match more {
                    Ok(m) => m,
                    Err(e) => {
                        self.done = true;
                        return Err(e);
                    }
                };
                if !more {
                    self.done = true;
                    return Ok(None);
                }
                let f = &mut self.frame;
                let track = if f.track == vtrack {
                    Track::Video
                } else if Some(f.track) == atrack {
                    Track::Audio
                } else {
                    continue;
                };
                if f.data.len() > max {
                    self.done = true;
                    return Err(format!("a packet of {} bytes (over the {max}-byte limit)", f.data.len()));
                }
                // Invisible frames carry pictures that are not shown (rav1d handles them itself).
                let pts = (f.timestamp as f64 * unit).max(0.0);
                let pts = if track == Track::Video { pts.max(self.last) } else { pts };
                if track == Track::Video {
                    self.last = pts;
                }
                return Ok(Some(Packet { track, data: std::mem::take(&mut f.data), pts, key: f.is_keyframe.unwrap_or(false) }));
            }
        }
    }
}

#[cfg(test)]
mod tests;
