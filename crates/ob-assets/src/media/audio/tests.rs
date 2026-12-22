use super::*;

pub(crate) fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media").join(name)).unwrap()
}

/// A 16-bit WAV of a 440 Hz sine at `amp` (of full scale).
pub(crate) fn wav(rate: u32, channels: u16, seconds: f32, amp: f32) -> Vec<u8> {
    let n = (rate as f32 * seconds) as usize;
    let mut data = Vec::new();
    for i in 0..n {
        let s = (amp * 32767.0 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin()) as i16;
        for _ in 0..channels {
            data.extend(s.to_le_bytes());
        }
    }
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(channels.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(channels) * 2).to_le_bytes());
    out.extend((channels * 2).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

/// The share of a signal's power at `freq`, 0..1 (Goertzel).
pub(crate) fn tone_share(samples: &[f32], channels: usize, rate: u32, freq: f32) -> f32 {
    let x: Vec<f32> = samples.chunks(channels).map(|f| f[0]).collect();
    let c = 2.0 * (2.0 * std::f32::consts::PI * freq / rate as f32).cos();
    let (mut a, mut b) = (0.0f32, 0.0f32);
    for s in &x {
        let n = s + c * a - b;
        b = a;
        a = n;
    }
    let power = (a * a + b * b - c * a * b) / (x.len() as f32).powi(2) * 4.0;
    let total = x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32;
    if total < 1e-9 { 0.0 } else { power / (2.0 * total) }
}

fn peak(p: &Pcm) -> f32 {
    p.samples.iter().fold(0.0, |m, s| m.max(s.abs()))
}

#[test]
fn a_wav_decodes_to_its_samples() {
    let p = decode_bytes(wav(22050, 1, 0.5, 0.5), &Limits::SOUND).unwrap();
    assert_eq!((p.rate, p.channels, p.frames()), (22050, 1, 11025));
    assert!((peak(&p) - 0.5).abs() < 0.01, "{}", peak(&p));
    assert!(tone_share(&p.samples, 1, p.rate, 440.0) > 0.9);
    // Stereo keeps both channels; the bank scale averages them to one at 16-bit values.
    let s = decode_bytes(wav(48000, 2, 0.25, 0.25), &Limits::SOUND).unwrap();
    assert_eq!((s.rate, s.channels), (48000, 2));
    let m = s.mono_16bit_scale();
    assert_eq!(m.len(), 12000);
    assert!((m.iter().fold(0.0f32, |a, v| a.max(v.abs())) - 0.25 * 32767.0).abs() < 100.0);
}

#[test]
fn flac_vorbis_opus_and_mp3_decode_to_the_tone() {
    for (name, rate, ch, secs) in [("tone.flac", 22050, 1, 0.64), ("tone.ogg", 44100, 2, 0.64), ("tone.opus", 48000, 1, 0.64), ("tone.mp3", 44100, 1, 0.64)] {
        let p = decode_bytes(fixture(name), &Limits::SOUND).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!((p.rate, p.channels), (rate, ch), "{name}");
        assert!((p.seconds() - secs).abs() < 0.08, "{name}: {} s", p.seconds());
        assert!(tone_share(&p.samples, ch, p.rate, 440.0) > 0.8, "{name}: {}", tone_share(&p.samples, ch, p.rate, 440.0));
        assert!(peak(&p) > 0.3 && peak(&p) <= 1.0, "{name}: peak {}", peak(&p));
    }
}

#[test]
fn an_opus_file_ends_where_its_last_page_says() {
    // 0.64 s at 48 kHz: the pre-skip is dropped and the last page's granule position trims the last packet.
    let p = decode_bytes(fixture("tone.opus"), &Limits::SOUND).unwrap();
    assert_eq!(p.frames(), 30720, "{} frames", p.frames());
}

#[test]
fn sniffing_goes_by_the_content_not_the_name() {
    assert_eq!(sniff(&fixture("tone.flac")[..64]), Some(Format::Flac));
    assert_eq!(sniff(&fixture("tone.opus")[..128]), Some(Format::OggOpus));
    assert_eq!(sniff(&fixture("tone.ogg")[..128]), Some(Format::OggVorbis));
    assert_eq!(sniff(&fixture("tone.mp3")[..64]), Some(Format::Mp3));
    assert_eq!(sniff(&wav(8000, 1, 0.1, 0.1)[..64]), Some(Format::Wav));
    assert_eq!(sniff(b"not audio at all, not even close to it"), None);
    assert!(is_audio_name("Rain_Loop.OGG") && is_audio_name("a.opus") && !is_audio_name("a.txt") && !is_audio_name("ogg"));
}

#[test]
fn limits_refuse_what_is_too_long_too_fast_or_not_audio() {
    let long = decode_bytes(wav(8000, 1, 3.0, 0.5), &Limits { max_seconds: 1.0, ..Limits::SOUND });
    assert!(long.unwrap_err().contains("longer than"));
    let big = decode_bytes(wav(8000, 1, 1.0, 0.5), &Limits { max_file_bytes: 1000, ..Limits::SOUND });
    assert!(big.unwrap_err().contains("over the"));
    assert!(decode_bytes(wav(4000, 1, 0.5, 0.5), &Limits::SOUND).unwrap_err().contains("4000 Hz"));
    assert!(decode_bytes(b"hello hello hello hello hello hello".to_vec(), &Limits::SOUND).unwrap_err().contains("not a WAV"));
    assert!(decode_bytes(Vec::new(), &Limits::SOUND).is_err());
    // A WAV that says it holds more samples than the file has is read as far as it goes.
    let mut w = wav(22050, 1, 0.5, 0.5);
    w.truncate(w.len() / 2);
    assert!(decode_bytes(w, &Limits::SOUND).is_ok());
}

/// A deterministic stream of bytes (xorshift) for the damaged-file tests.
pub(crate) fn rng(seed: u64) -> impl FnMut() -> u64 {
    let mut x = seed | 1;
    move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    }
}

#[test]
fn damaged_and_cut_files_are_errors_never_panics() {
    let before = crate::media::caught_panics_here();
    let mut next = rng(0x5EED);
    for name in ["tone.flac", "tone.ogg", "tone.opus", "tone.mp3"] {
        let good = fixture(name);
        let mut cuts: Vec<usize> = (0..40).map(|i| good.len() * i / 40).collect();
        cuts.extend([1, 3, 4, 11, 27, 64, 255]);
        for cut in cuts {
            let _ = decode_bytes(good[..cut.min(good.len())].to_vec(), &Limits::SOUND);
        }
        for _ in 0..120 {
            let mut bad = good.clone();
            for _ in 0..1 + next() % 8 {
                let at = (next() as usize) % bad.len();
                bad[at] = next() as u8;
            }
            let _ = decode_bytes(bad, &Limits::SOUND);
        }
    }
    let w = wav(8000, 1, 0.2, 0.5);
    for i in 0..200 {
        let mut bad = w.clone();
        bad[(next() as usize) % 44] = next() as u8;
        let _ = decode_bytes(bad[..44 + i % 10].to_vec(), &Limits::SOUND);
    }
    assert_eq!(crate::media::caught_panics_here(), before, "a decoder panicked on a damaged file");
}

/// FNV-1a over the bits of every sample (and the format), to pin a decoder's exact output.
pub(crate) fn pcm_hash(p: &Pcm) -> u64 {
    sample_hash(p.rate, p.channels, &p.samples)
}

pub(crate) fn sample_hash(rate: u32, channels: usize, samples: &[f32]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for w in [u64::from(rate), channels as u64].into_iter().chain(samples.iter().map(|s| u64::from(s.to_bits()))) {
        h = (h ^ w).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Valid Opus streams decode to exactly the samples they did before the decoder's collapse mask was made explicit
/// (the fixtures' PCM, hashed; the hashes were taken from the unchanged decoder).
#[test]
fn valid_opus_streams_decode_to_the_same_samples() {
    let mut got = Vec::new();
    for name in ["tone.opus"] {
        let p = decode_bytes(fixture(name), &Limits::SOUND).unwrap();
        eprintln!("PCMHASH {name} {:#018x} {}", pcm_hash(&p), p.samples.len());
        got.push(pcm_hash(&p));
    }
    assert_eq!(got, [0x4d7d_fd1a_6e6b_9bba]);
}

/// Raw Opus packets with every table-of-contents byte, random and damaged payloads, many sizes: the decoder gives
/// samples or an error and never panics (a debug build panics on an overflowing shift or sum; a release build
/// would wrap to garbage).
#[test]
fn damaged_opus_packets_are_errors_never_panics() {
    let mut head = b"OpusHead".to_vec();
    head.extend([1, 2, 0, 0, 0x80, 0xbb, 0, 0, 0, 0, 0]);
    let mut next = rng(0x0badf00d);
    let mut panics = Vec::new();
    for channels in [1u8, 2] {
        head[9] = channels;
        for toc in 0..=255u8 {
            let mut core = OpusCore::from_head(&head).unwrap();
            for round in 0..16 {
                let len = [1usize, 2, 3, 8, 20, 60, 120, 400, 1275][(next() % 9) as usize];
                let mut p: Vec<u8> = (0..len).map(|_| next() as u8).collect();
                p[0] = toc;
                if round % 4 == 0 {
                    p.iter_mut().skip(1).for_each(|b| *b = if round % 8 == 0 { 0xff } else { 0 });
                }
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| core.decode(&p)));
                if r.is_err() {
                    panics.push((toc, channels, len));
                }
            }
        }
    }
    assert!(panics.is_empty(), "the Opus decoder panicked on {} damaged packets, first (toc, channels, len): {:?}", panics.len(), &panics[..panics.len().min(5)]);
}

/// The real packets of the Opus fixture, damaged: bits flipped, bytes overwritten, packets cut and every frame-size
/// and mode code of the first byte tried on their bodies. The decoder returns samples or an error, never panics.
#[test]
fn damaged_real_opus_packets_are_errors_never_panics() {
    let file = fixture("tone.opus");
    let mut reader = crate::media::ogg::Reader::new(std::io::Cursor::new(file));
    let mut packets = Vec::new();
    while let Some(p) = reader.next_packet().unwrap() {
        packets.push(p.data);
    }
    let head = packets.remove(0);
    packets.remove(0); // OpusTags
    assert!(packets.len() > 10, "the fixture has audio packets");
    let mut next = rng(0xdec0de);
    let mut panics = Vec::new();
    for (n, good) in packets.iter().enumerate().take(60) {
        for round in 0..60 {
            let mut core = OpusCore::from_head(&head).unwrap();
            let mut p = good.clone();
            match round % 4 {
                0 => {
                    for _ in 0..1 + next() % 6 {
                        let at = (next() as usize) % p.len();
                        p[at] ^= 1 << (next() % 8);
                    }
                }
                1 => p.truncate(1 + (next() as usize) % p.len()),
                2 => p[0] = next() as u8,
                _ => {
                    let at = (next() as usize) % p.len();
                    p[at] = next() as u8;
                    let at = (next() as usize) % p.len();
                    p[at] = 0xff;
                }
            }
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = core.decode(good);
                let _ = core.decode(&p);
            }))
            .is_err()
            {
                panics.push((n, round));
            }
        }
    }
    assert!(panics.is_empty(), "the Opus decoder panicked on {} damaged packets, first (packet, round): {:?}", panics.len(), &panics[..panics.len().min(5)]);
}
