use super::*;
use crate::media::audio::tests::{fixture, rng};
use std::sync::atomic::Ordering;

fn all(mut d: Box<dyn Demuxer>) -> (Vec<Packet>, Option<String>) {
    let mut v = Vec::new();
    loop {
        match d.next() {
            Ok(Some(p)) => v.push(p),
            Ok(None) => return (v, None),
            Err(e) => return (v, Some(e)),
        }
    }
}

#[test]
fn an_ivf_file_gives_its_frames_with_their_times() {
    let d = open_bytes(fixture("bars.ivf"), &Limits::MOVIE).unwrap();
    assert_eq!((d.video().width, d.video().height), (64, 36));
    assert!((d.video().fps - 25.0).abs() < 1e-9);
    assert!(d.audio().is_none());
    let (p, err) = all(d);
    assert_eq!(err, None);
    assert_eq!(p.len(), 16);
    assert!(p.iter().all(|p| p.track == Track::Video && !p.data.is_empty()));
    for (i, p) in p.iter().enumerate() {
        assert!((p.pts - i as f64 / 25.0).abs() < 1e-9, "{i}: {}", p.pts);
    }
    // NTSC: 30000/1001.
    let (p, _) = all(open_bytes(fixture("bars_ntsc.ivf"), &Limits::MOVIE).unwrap());
    assert!((p[1].pts - 1001.0 / 30000.0).abs() < 1e-6, "{}", p[1].pts);
}

#[test]
fn a_bad_ivf_header_is_named() {
    let ok = write_ivf(64, 36, 25, 1, &[(b"x", 0)]);
    assert!(open_bytes(ok.clone(), &Limits::MOVIE).is_ok());
    let mut vp9 = ok.clone();
    vp9[8..12].copy_from_slice(b"VP90");
    assert!(open_bytes(vp9, &Limits::MOVIE).err().unwrap().contains("VP90, not AV1"));
    let mut zero = ok.clone();
    zero[16..20].copy_from_slice(&0u32.to_le_bytes());
    assert!(open_bytes(zero, &Limits::MOVIE).err().unwrap().contains("time base"));
    let huge = write_ivf(60000, 60000, 25, 1, &[(b"x", 0)]);
    assert!(open_bytes(huge, &Limits::MOVIE).err().unwrap().contains("60000x60000"));
    let none = write_ivf(0, 36, 25, 1, &[]);
    assert!(open_bytes(none, &Limits::MOVIE).is_err());
    assert!(open_bytes(b"DKIF".to_vec(), &Limits::MOVIE).is_err());
    assert!(open_bytes(b"nothing like a movie".to_vec(), &Limits::MOVIE).err().unwrap().contains("not an IVF"));
    let small = Limits { max_file_bytes: 10, ..Limits::MOVIE };
    assert!(open_bytes(ok, &small).err().unwrap().contains("over the"));
}

#[test]
fn a_frame_that_claims_more_than_the_file_or_the_limit_holds_does_not_allocate_it() {
    // A frame header claiming 4 GiB in a file of a few bytes, and one over the packet limit.
    let mut f = write_ivf(64, 36, 25, 1, &[]);
    f.extend(0xFFFF_FFF0u32.to_le_bytes());
    f.extend(0u64.to_le_bytes());
    f.extend(b"short");
    let (p, err) = all(open_bytes(f, &Limits::MOVIE).unwrap());
    assert!(p.is_empty() && err.unwrap().contains("limit"));
    let mut g = write_ivf(64, 36, 25, 1, &[]);
    g.extend(1000u32.to_le_bytes());
    g.extend(0u64.to_le_bytes());
    g.extend(b"short");
    let (_, err) = all(open_bytes(g, &Limits::MOVIE).unwrap());
    assert!(err.unwrap().contains("cut short"));
}

#[cfg(feature = "av1")]
#[test]
fn webm_and_matroska_give_video_and_audio_packets_in_file_order() {
    for (name, codec, rate, ch) in [("bars.webm", "A_OPUS", 48000, 2), ("bars.mkv", "A_VORBIS", 44100, 2), ("bars_flac.mkv", "A_FLAC", 48000, 2)] {
        let d = open_bytes(fixture(name), &Limits::MOVIE).unwrap_or_else(|e| panic!("{name}: {e}"));
        let a = d.audio().unwrap_or_else(|| panic!("{name}: no audio")).clone();
        assert_eq!((a.codec.as_str(), a.channels), (codec, ch), "{name}");
        assert!(a.rate == rate || a.rate == 48000, "{name}: {}", a.rate);
        assert_eq!((d.video().width, d.video().height), (64, 36));
        assert!(!d.config_obus().is_empty(), "{name}: the av1C record");
        let (p, err) = all(d);
        assert_eq!(err, None, "{name}");
        let v: Vec<&Packet> = p.iter().filter(|p| p.track == Track::Video).collect();
        assert_eq!(v.len(), 16, "{name}");
        assert!(v.windows(2).all(|w| w[0].pts <= w[1].pts));
        assert!((v[1].pts - 0.04).abs() < 0.002, "{name}: {}", v[1].pts);
        assert!(p.iter().any(|p| p.track == Track::Audio), "{name}");
    }
}

#[test]
fn damaged_and_cut_containers_are_errors_never_panics() {
    let before = crate::media::CAUGHT_PANICS.load(Ordering::Relaxed);
    let mut next = rng(0xC0FFEE);
    let names: &[&str] = if cfg!(feature = "av1") { &["bars.ivf", "bars.webm", "bars.mkv"] } else { &["bars.ivf"] };
    for name in names {
        let good = fixture(name);
        for i in 0..60 {
            let cut = good.len() * i / 60;
            if let Ok(d) = open_bytes(good[..cut].to_vec(), &Limits::MOVIE) {
                let _ = all(d);
            }
        }
        for _ in 0..200 {
            let mut bad = good.clone();
            for _ in 0..1 + next() % 6 {
                let at = (next() as usize) % bad.len();
                bad[at] = next() as u8;
            }
            if let Ok(d) = open_bytes(bad, &Limits::MOVIE) {
                let _ = all(d);
            }
        }
    }
    assert_eq!(crate::media::CAUGHT_PANICS.load(Ordering::Relaxed), before, "a container reader panicked on a damaged file");
}
