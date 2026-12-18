use super::*;
use crate::media::audio::tests::fixture;
use crate::media::container::{self, Track};

/// The test pictures' colours (tests/media/make_fixtures.py): frame i is COLORS[i % 8] on the left half and
/// COLORS[(i + 3) % 8] on the right.
pub(crate) const COLORS: [[u8; 3]; 8] = [[0, 0, 0], [255, 255, 255], [255, 0, 0], [0, 255, 0], [0, 0, 255], [128, 128, 128], [255, 128, 0], [0, 200, 200]];

pub(crate) fn pixel(rgba: &[u8], w: usize, x: usize, y: usize, flipped: bool, h: usize) -> [u8; 3] {
    let row = if flipped { h - 1 - y } else { y };
    let at = (row * w + x) * 4;
    [rgba[at], rgba[at + 1], rgba[at + 2]]
}

pub(crate) fn near(a: [u8; 3], b: [u8; 3], tol: i32) -> bool {
    (0..3).all(|i| (i32::from(a[i]) - i32::from(b[i])).abs() <= tol)
}

fn cfg() -> Config {
    Config { threads: 2, frame_delay: 1, limits: Limits::MOVIE }
}

/// Every picture of a movie fixture, in the order the decoder gives them, with the time of the packet each came from.
pub(crate) fn decode_all(name: &str) -> Vec<(f64, Picture)> {
    let mut d = container::open_bytes(fixture(name), &Limits::MOVIE).unwrap();
    let mut dec = Decoder::new(&cfg(), true).unwrap();
    let cfgobus = d.config_obus().to_vec();
    if !cfgobus.is_empty() {
        let _ = dec.decode(&cfgobus, -1, &mut |_| {});
    }
    let mut pts = Vec::new();
    let mut out = Vec::new();
    while let Some(p) = d.next().unwrap() {
        if p.track != Track::Video {
            continue;
        }
        pts.push(p.pts);
        dec.decode(&p.data, pts.len() as i64 - 1, &mut |pic| out.push((0.0, pic))).unwrap();
    }
    dec.finish(&mut |pic| out.push((0.0, pic))).unwrap();
    for (t, pic) in &mut out {
        *t = pts[pic.tag as usize];
    }
    out
}

fn check(name: &str, w: usize, h: usize, tol: i32) {
    let frames = decode_all(name);
    assert_eq!(frames.len(), 16, "{name}");
    for (i, (t, p)) in frames.iter().enumerate() {
        assert_eq!((p.width, p.height), (w, h), "{name}");
        assert_eq!(p.rgba.len(), w * h * 4);
        assert_eq!(p.tag as usize, i, "{name}: pictures come in order");
        let left = pixel(&p.rgba, w, w / 4, h / 2, true, h);
        let right = pixel(&p.rgba, w, w * 3 / 4, h / 2, true, h);
        assert!(near(left, COLORS[i % 8], tol), "{name} frame {i} at {t}: left {left:?}, want {:?}", COLORS[i % 8]);
        assert!(near(right, COLORS[(i + 3) % 8], tol), "{name} frame {i}: right {right:?}, want {:?}", COLORS[(i + 3) % 8]);
        assert_eq!(p.rgba[3], 255);
    }
}

#[test]
fn av1_pictures_decode_to_the_colours_that_were_encoded_in_every_variant() {
    // BT.709 limited 4:2:0 8-bit: the default of the encoders.
    check("bars.ivf", 64, 36, 14);
    // BT.601 in full range, 10-bit, 4:4:4, odd sizes, other rates: the same colours, so range, matrix, depth and
    // layout are read from the stream and not assumed.
    check("bars_601_full.ivf", 64, 36, 14);
    check("bars_10bit.ivf", 64, 36, 14);
    check("bars_444.ivf", 64, 36, 14);
    check("bars_422.ivf", 64, 36, 14);
    check("bars_ntsc.ivf", 64, 36, 14);
}

#[test]
fn the_stream_says_what_it_is() {
    let a = decode_all("bars.ivf");
    assert_eq!((a[0].1.matrix, a[0].1.full_range, a[0].1.bits, a[0].1.layout), (Matrix::Bt709, false, 8, Layout::I420));
    let b = decode_all("bars_601_full.ivf");
    assert_eq!((b[0].1.matrix, b[0].1.full_range), (Matrix::Bt601, true));
    assert_eq!(decode_all("bars_10bit.ivf")[0].1.bits, 10);
    assert_eq!(decode_all("bars_444.ivf")[0].1.layout, Layout::I444);
    assert_eq!(decode_all("bars_422.ivf")[0].1.layout, Layout::I422);
    // Odd sizes keep their size.
    let o = decode_all("odd.ivf");
    assert_eq!((o[0].1.width, o[0].1.height), (65, 37));
    assert_eq!(o[0].1.rgba.len(), 65 * 37 * 4);
}

#[test]
fn a_damaged_packet_is_an_error_and_the_decoder_goes_on_to_the_next_key_frame_or_stops() {
    let mut dec = Decoder::new(&cfg(), false).unwrap();
    let mut n = 0;
    let r = dec.decode(&[0xFF; 64], 0, &mut |_| n += 1);
    assert!(r.is_err() || n == 0, "garbage gives no picture");
    assert!(dec.decode(&[], 1, &mut |_| n += 1).is_ok());
    // A packet over the limit is refused before it reaches the decoder.
    let small = Config { limits: Limits { max_packet_bytes: 10, ..Limits::MOVIE }, ..cfg() };
    let mut dec = Decoder::new(&small, false).unwrap();
    assert!(dec.decode(&[0u8; 11], 0, &mut |_| {}).unwrap_err().contains("limit"));
}

#[test]
fn a_frame_size_over_the_limit_is_refused() {
    // The sequence header of bars.ivf says 64x36; a limit below 2304 pixels refuses the picture.
    let tiny = Config { limits: Limits { max_pixels: 1000, ..Limits::MOVIE }, ..cfg() };
    let mut d = container::open_bytes(fixture("bars.ivf"), &Limits::MOVIE).unwrap();
    let mut dec = Decoder::new(&tiny, false).unwrap();
    let mut pics = 0;
    let mut err = None;
    while let Some(p) = d.next().unwrap() {
        if let Err(e) = dec.decode(&p.data, 0, &mut |_| pics += 1) {
            err = Some(e);
            break;
        }
    }
    assert!(err.is_some() && pics == 0, "{err:?} {pics}");
}

#[test]
fn a_damaged_stream_is_an_error_and_never_the_end_of_the_process() {
    // Packets of a good stream with bytes changed: any result but an abort. (Without the patch to rav1d, third_party/rav1d,
    // the error path of a frame that fails early panics inside an `extern "C"` function and ends the process.)
    let mut next = crate::media::audio::tests::rng(0xAB1D);
    let mut packets = Vec::new();
    let mut d = container::open_bytes(fixture("bars.ivf"), &Limits::MOVIE).unwrap();
    while let Some(p) = d.next().unwrap() {
        packets.push(p.data);
    }
    let (mut errors, mut pictures) = (0, 0);
    for round in 0..60 {
        let mut dec = Decoder::new(&cfg(), false).unwrap();
        for (i, p) in packets.iter().enumerate() {
            let mut p = p.clone();
            if round % 3 != 0 || i > 0 {
                for _ in 0..1 + next() % 4 {
                    let at = (next() as usize) % p.len();
                    p[at] = next() as u8;
                }
            }
            match dec.decode(&p, i as i64, &mut |_| pictures += 1) {
                Ok(()) => {}
                Err(_) => errors += 1,
            }
            if dec.failed_inside() {
                break;
            }
        }
        let _ = dec.finish(&mut |_| pictures += 1);
    }
    assert!(errors > 0, "damage was never noticed ({pictures} pictures)");
}

/// The decode time per picture of a movie file, for the numbers in docs/modding/replacement-movies.md. Not part of the normal
/// run: `OB_AV1_BENCH=<file> cargo test --release -p ob-assets --features av1 --lib -- --ignored --nocapture av1_decode_time`
/// (nothing else should be running). `OB_AV1_THREADS` lists the rav1d thread counts to try (default 1,2,4,8).
#[test]
#[ignore = "a measurement, not a test"]
fn av1_decode_time_per_picture() {
    let Ok(path) = std::env::var("OB_AV1_BENCH") else { return };
    let threads: Vec<i32> = std::env::var("OB_AV1_THREADS").unwrap_or("1,2,4,8".into()).split(',').filter_map(|t| t.parse().ok()).collect();
    for t in threads {
        for delay in [1, t.max(1)] {
            let mut d = container::open(std::path::Path::new(&path), &Limits::MOVIE).unwrap();
            let mut dec = Decoder::new(&Config { threads: t, frame_delay: delay, limits: Limits::MOVIE }, true).unwrap();
            let cfg = d.config_obus().to_vec();
            if !cfg.is_empty() {
                let _ = dec.decode(&cfg, -1, &mut |_| {});
            }
            let mut times = Vec::new();
            let (mut pics, mut size) = (0usize, (0, 0));
            let start = std::time::Instant::now();
            let mut last = start;
            while let Some(p) = d.next().unwrap() {
                if p.track != Track::Video {
                    continue;
                }
                dec.decode(&p.data, 0, &mut |pic| {
                    pics += 1;
                    size = (pic.width, pic.height);
                    let now = std::time::Instant::now();
                    times.push(now.duration_since(last).as_secs_f64() * 1000.0);
                    last = now;
                })
                .unwrap();
            }
            dec.finish(&mut |pic| {
                pics += 1;
                size = (pic.width, pic.height);
                let now = std::time::Instant::now();
                times.push(now.duration_since(last).as_secs_f64() * 1000.0);
                last = now;
            })
            .unwrap();
            let total = start.elapsed().as_secs_f64() * 1000.0;
            times.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let q = |f: f64| times[((times.len() as f64 * f) as usize).min(times.len() - 1)];
            eprintln!(
                "BENCH {path}: {}x{} threads {t} frame_delay {delay}: {pics} pictures in {total:.0} ms = {:.2} ms/picture ({:.1} fps); gaps median {:.2} p95 {:.2} max {:.2} ms",
                size.0, size.1, total / pics as f64, pics as f64 * 1000.0 / total, q(0.5), q(0.95), times[times.len() - 1]
            );
        }
    }
}
