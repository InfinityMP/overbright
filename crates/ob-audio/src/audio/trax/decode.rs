use super::Mpf;
use ob_asset_format::sound_archive::{SoundArchive, StreamFile};

/// How a decoder thread spreads a stream's decode over its playing time
/// instead of decoding it whole at once (a song is 0.6–1.1 s of a full
/// core; on a small machine that burst competes with the frames): the
/// first `lead` seconds of the stream at once, then at most `speed`
/// seconds of the stream per second of wall time. The live mixer plays
/// one second per second, so the decoded part stays ahead of it by the
/// lead and more; the samples and the blocks they are appended in are
/// the same as an unpaced decode's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    /// Seconds of the stream decoded before any wait.
    pub lead: f64,
    /// Seconds of the stream decoded per second of wall time after that.
    pub speed: f64,
}

impl Pace {
    /// The live game's (a device mixer). An offline mix (the harness's
    /// captures) decodes unpaced: it renders faster than real time.
    pub const LIVE: Pace = Pace { lead: 6.0, speed: 4.0 };

    /// How long (s) to wait before decoding further with `decoded` seconds
    /// of the stream decoded `elapsed` seconds after the start (0: go on).
    pub fn wait(&self, decoded: f64, elapsed: f64) -> f64 {
        ((decoded - self.lead - elapsed * self.speed) / self.speed).max(0.0)
    }
}

/// Decode song `i` progressively into `buf` (run on a worker thread).
pub fn decode_song(viv: &SoundArchive, mpf: &Mpf, i: usize, buf: &crate::audio::mixer::TrackBuf) -> Option<()> {
    decode_song_paced(viv, mpf, i, buf, None)
}

/// [`decode_song`], spread over the song's playing time with `pace`.
pub fn decode_song_paced(
    viv: &SoundArchive,
    mpf: &Mpf,
    i: usize,
    buf: &crate::audio::mixer::TrackBuf,
    pace: Option<Pace>,
) -> Option<()> {
    decode_sample_paced(viv, mpf, mpf.song_sample(i)?, buf, pace)
}

/// Decode the `.mus` stream `s` (an index of the `.mpf`'s sample table)
/// progressively into `buf`.
pub fn decode_sample(viv: &SoundArchive, mpf: &Mpf, s: usize, buf: &crate::audio::mixer::TrackBuf) -> Option<()> {
    decode_sample_paced(viv, mpf, s, buf, None)
}

/// [`decode_sample`], spread over the stream's playing time with `pace`.
pub fn decode_sample_paced(
    viv: &SoundArchive,
    mpf: &Mpf,
    s: usize,
    buf: &crate::audio::mixer::TrackBuf,
    pace: Option<Pace>,
) -> Option<()> {
    decode_sample_checked(viv, mpf, s, buf, pace).ok()
}

/// Why a stream's decode ended early ([`decode_sample_checked`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeEnd {
    /// The track was dropped (the song stopped): not a failure.
    Dropped,
    /// The `.mpf` has no such stream.
    NoStream,
    /// The archive holds no `pfdata/MusicSFx.mus`.
    NoMus,
    /// The stream's bytes could not be read from the archive.
    Unreadable,
    /// The stream's bytes are not an EA stream (no "SCHl" header, or its
    /// chunks break off): where it starts in the `.mus` and its first bytes.
    NotAStream { offset: u64, first: [u8; 4] },
    /// The stream names a codec the original has no decoder for.
    Codec(u8),
    /// The stream decoded to no samples.
    Silent,
}

impl std::fmt::Display for DecodeEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            DecodeEnd::NotAStream { offset, first } => {
                return write!(
                    f,
                    "its bytes are not an EA audio stream (damaged or replaced archive; at {offset:#x} of \
                     pfdata/MusicSFx.mus, first bytes \"{}\")",
                    first.escape_ascii()
                );
            }
            DecodeEnd::Codec(c) => return write!(f, "its codec ({c:#x}) is not one the game plays"),
            DecodeEnd::Dropped => "stopped",
            DecodeEnd::NoStream => "pfdata/MusicSFx.mpf has no such stream",
            DecodeEnd::NoMus => "the archive holds no pfdata/MusicSFx.mus",
            DecodeEnd::Unreadable => "its bytes could not be read from the archive (file cut short or unreadable)",
            DecodeEnd::Silent => "it decoded to no samples (damaged or replaced archive)",
        })
    }
}

/// The stream at `off` of the `.mus`, through its "SCEl" chunk: as the
/// original, which hands the stream reader the table entry's offset only
/// (0x73CCC0 → 0x482750, × 0x80 → 0x7227A3 → 0x770E12 with "SCEl"). Where
/// the other streams lie does not matter, so a replaced `.mus` may hold
/// them in any order, or share one. Read a piece at a time, as the file
/// may be hundreds of MB.
fn read_stream(viv: &SoundArchive, e: &StreamFile, off: u64) -> Result<Vec<u8>, DecodeEnd> {
    const PIECE: usize = 8 << 20;
    if off >= e.size {
        return Err(DecodeEnd::Unreadable);
    }
    let mut d: Vec<u8> = Vec::new();
    // The next chunk's start.
    let mut o = 0;
    loop {
        let p = viv.read_range(e, off + d.len() as u64, PIECE).ok_or(DecodeEnd::Unreadable)?;
        let last = p.len() < PIECE;
        d.extend_from_slice(&p);
        let broken =
            || DecodeEnd::NotAStream { offset: off, first: [0, 1, 2, 3].map(|i| d.get(i).copied().unwrap_or(0)) };
        if !d.starts_with(b"SCHl") {
            return Err(broken());
        }
        while let Some(head) = d.get(o..o + 8) {
            let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
            if size < 8 {
                return Err(broken());
            }
            let end = &head[..4] == b"SCEl";
            o += size;
            if end {
                d.truncate(o);
                return Ok(d);
            }
        }
        // A file cut short: what is there.
        if last {
            return Ok(d);
        }
    }
}

/// [`decode_sample_paced`] with the reason it ended early.
pub fn decode_sample_checked(
    viv: &SoundArchive,
    mpf: &Mpf,
    s: usize,
    buf: &crate::audio::mixer::TrackBuf,
    pace: Option<Pace>,
) -> Result<(), DecodeEnd> {
    let started = std::time::Instant::now();
    let (off, _) = *mpf.samples.get(s).ok_or(DecodeEnd::NoStream)?;
    let e = viv.find("pfdata/MusicSFx.mus").ok_or(DecodeEnd::NoMus)?;
    let d = read_stream(viv, e, off)?;
    let bad = DecodeEnd::NotAStream { offset: off, first: [d[0], d[1], d[2], d[3]] };
    let h = crate::audio::schl::header(&d).ok_or(bad)?;
    let ch = h.channels.max(1) as usize;
    // The codec the stream names (0x728DF9): EALayer3 in the game's own
    // `.mus`, any of the original's in a replaced one.
    let mut dec = crate::audio::schl::Blocks::new(&d, &h).ok_or(DecodeEnd::Codec(h.codec))?;
    {
        // The whole song's room up front (the header's sample count and a
        // frame's slack), made outside the lock: a growing buffer would
        // otherwise be moved while the lock is held, which the mixer's
        // callback waits on.
        let room = Vec::with_capacity((h.samples.min(48_000 * 60 * 20) as usize + 2304) * ch);
        let mut b = buf.lock().map_err(|_| DecodeEnd::Dropped)?;
        b.rate = h.rate;
        b.channels = ch;
        if b.samples.is_empty() {
            b.samples = room;
        }
    }
    let mut out = Vec::new();
    for (o, size) in crate::audio::schl::blocks(&d, &h) {
        if dec.block(o, size, &mut out).is_none() {
            break;
        }
        if out.len() >= 32000 * ch {
            let decoded = {
                let mut b = buf.lock().map_err(|_| DecodeEnd::Dropped)?;
                b.samples.extend(out.drain(..).map(|s| s.clamp(-1.0, 1.0)));
                (b.samples.len() / ch) as f64 / f64::from(h.rate.max(1))
            };
            if Arc_strong_one(buf) {
                return Err(DecodeEnd::Dropped);
            }
            if let Some(pace) = pace {
                // In short sleeps, so a dropped song's decoder ends soon.
                loop {
                    let wait = pace.wait(decoded, started.elapsed().as_secs_f64());
                    if wait <= 0.0 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_secs_f64(wait.min(0.05)));
                    if Arc_strong_one(buf) {
                        return Err(DecodeEnd::Dropped);
                    }
                }
            }
        }
    }
    let mut b = buf.lock().map_err(|_| DecodeEnd::Dropped)?;
    b.samples.extend(out.drain(..).map(|s| s.clamp(-1.0, 1.0)));
    b.done = true;
    if b.samples.is_empty() { Err(DecodeEnd::Silent) } else { Ok(()) }
}

/// Nobody else holds the buffer any more: the song was dropped.
#[allow(non_snake_case)]
fn Arc_strong_one(buf: &crate::audio::mixer::TrackBuf) -> bool {
    std::sync::Arc::strong_count(buf) == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::mixer::{TrackBuf, TrackPcm};
    use crate::audio::schl::testing::stream;

    fn decoded(viv: &SoundArchive, mpf: &Mpf, s: usize) -> (Result<(), DecodeEnd>, u32, usize, Vec<f32>) {
        let buf: TrackBuf = std::sync::Arc::new(std::sync::Mutex::new(TrackPcm {
            channels: 2,
            rate: 32000,
            samples: Vec::new(),
            done: false,
        }));
        let end = decode_sample_checked(viv, mpf, s, &buf.clone(), None);
        let b = buf.lock().unwrap();
        (end, b.rate, b.channels, b.samples.clone())
    }

    /// A replaced `.mus` (#413, #418): loose files whose streams are not
    /// in the table's order (or share one place) and not EALayer3 play
    /// whole, as in the original; bytes that are no stream still say so.
    #[test]
    fn a_replaced_mus_plays_in_any_order_and_codec() {
        let dir = ob_testkit::Scratch::new("replaced-mus");
        std::fs::create_dir_all(dir.path().join("pfdata")).unwrap();
        // 28 samples of 4660 (PCM, 16 bit), 40 blocks each.
        let pcm: Vec<u8> = [0x34, 0x12].repeat(28);
        // Nibbles 1, shift 12, no prediction: 28 ones.
        let mut xa = vec![0x0C];
        xa.extend_from_slice(&[0x11; 14]);
        let parts =
            [stream(8, 3, 44100, 28, &pcm, 40), stream(10, 3, 48000, 28, &xa, 40), b"not a stream at all".to_vec()];
        let (mut mus, mut at) = (vec![0u8; 0x80], Vec::new());
        for p in &parts {
            at.push(mus.len() as u64);
            mus.extend_from_slice(p);
            mus.resize(mus.len().next_multiple_of(0x80), 0);
        }
        std::fs::write(dir.path().join("pfdata/MusicSFx.mus"), &mus).unwrap();
        let viv =
            SoundArchive::mount_found(dir.path(), &ob_asset_format::sound_archive::find_sound_archive_in(dir.path(), None)).unwrap();
        // The table: the later stream first, then one twice, then the bad one and one past the end.
        let mpf = Mpf {
            samples: [at[1], at[0], at[0], at[2], mus.len() as u64].map(|o| (o, 1120)).to_vec(),
            ..Default::default()
        };
        let (end, rate, ch, s) = decoded(&viv, &mpf, 0);
        assert_eq!((end, rate, ch, s.len()), (Ok(()), 48000, 2, 2 * 1120));
        assert!(s.iter().all(|&v| v == 1.0 / 32768.0));
        for i in [1, 2] {
            let (end, rate, ch, s) = decoded(&viv, &mpf, i);
            assert_eq!((end, rate, ch, s.len()), (Ok(()), 44100, 2, 2 * 1120), "entry {i}");
            assert!(s.iter().all(|&v| v == 4660.0 / 32768.0));
        }
        let bad = decoded(&viv, &mpf, 3).0.unwrap_err();
        assert_eq!(bad, DecodeEnd::NotAStream { offset: at[2], first: *b"not " });
        let text = bad.to_string();
        assert!(text.starts_with("its bytes are not an EA audio stream (damaged or replaced archive; at 0x"), "{text}");
        assert!(text.ends_with("first bytes \"not \")"), "{text}");
        assert_eq!(decoded(&viv, &mpf, 4).0, Err(DecodeEnd::Unreadable));
    }

    /// Every stream of the game's own `.mus` read from its start alone is
    /// the bytes its table entry and the next bound, so the music is the
    /// same as before for the game's files.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn each_stream_of_the_games_mus_ends_before_the_next() {
        let viv = SoundArchive::mount_game(&crate::testkit::game_root()).expect("mounting the game's archives");
        let mpf = viv.music_map().map(|t| Mpf::from_tables(&t)).expect("pfdata/MusicSFx.mpf");
        let e = viv.find("pfdata/MusicSFx.mus").unwrap();
        assert_eq!(mpf.samples.len(), 43);
        for (i, &(off, _)) in mpf.samples.iter().enumerate() {
            let d = read_stream(&viv, e, off).unwrap();
            let next = mpf.samples.get(i + 1).map_or(e.size, |n| n.0);
            assert!(d[d.len() - 8..].starts_with(b"SCEl"), "stream {i}");
            assert!(off + d.len() as u64 <= next && next - off - (d.len() as u64) < 0x80, "stream {i}");
            assert_eq!(crate::audio::schl::header(&d).unwrap().codec, 0x17, "stream {i}");
        }
    }
}
