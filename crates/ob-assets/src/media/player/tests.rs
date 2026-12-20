use super::*;
use crate::media::CAUGHT_PANICS;
use crate::media::audio::tests::{fixture, rng, tone_share};
use crate::media::av1::tests::{COLORS, near, pixel};

fn opts() -> Options {
    Options { threads: 2, frame_delay: 1, limits: Limits::MOVIE, stall: STALL_LIMIT, open: STALL_LIMIT }
}

/// The index of the frame shown, read from the left half's colour (-1 when none matches).
fn shown(rgba: &[u8], w: usize, h: usize) -> i32 {
    let left = pixel(rgba, w, w / 4, h / 2, true, h);
    // Colours repeat every 8 frames; the right half (offset 3) tells apart the two that look alike.
    let right = pixel(rgba, w, w * 3 / 4, h / 2, true, h);
    (0..8)
        .find(|&i| near(left, COLORS[i], 14) && near(right, COLORS[(i + 3) % 8], 14))
        .map_or(-1, |i| i as i32)
}

/// Plays `name` at `fps` game ticks a second for `seconds`, in exact mode, returning (clock, frame index mod 8) per tick.
fn play(name: &str, fps: f64, seconds: f64) -> Vec<(f64, i32)> {
    let mut m = Av1Movie::open_bytes(fixture(name), None, &opts()).unwrap();
    m.set_lockstep(true);
    let mut rgba = Vec::new();
    let (mut clock, dt) = (0.0, 1.0 / fps);
    let mut out = Vec::new();
    while clock < seconds {
        m.advance(clock, &mut rgba);
        out.push((clock, shown(&rgba, m.width, m.height)));
        clock += dt;
    }
    out
}

#[test]
fn the_picture_shown_depends_on_the_clock_alone_at_every_game_frame_rate() {
    // Frame k shows from k/25 s to (k+1)/25 s; whatever the game's tick, the picture at time t is floor(t · 25).
    for fps in [30.0, 60.0, 120.0, 200.0] {
        for (t, idx) in play("bars.ivf", fps, 0.7) {
            let want = ((t * 25.0 + 1e-9).floor() as i32).min(15);
            assert_eq!(idx, want % 8, "at {fps} fps, t = {t}");
        }
    }
}

#[test]
fn other_frame_rates_of_the_movie_follow_their_time_stamps() {
    for (name, rate) in [("bars_ntsc.ivf", 30000.0 / 1001.0), ("bars_60.ivf", 60.0)] {
        for (t, idx) in play(name, 144.0, 0.5) {
            let want = ((t * rate + 1e-6).floor() as i32).min(if name.contains("60") { 23 } else { 15 });
            assert_eq!(idx, want % 8, "{name} at t = {t}");
        }
    }
}

#[test]
fn the_movie_ends_when_its_last_picture_has_been_shown_for_its_time() {
    let mut m = Av1Movie::open_bytes(fixture("bars.ivf"), None, &opts()).unwrap();
    m.set_lockstep(true);
    let mut rgba = Vec::new();
    m.advance(0.0, &mut rgba);
    assert!(!m.finished(0.0));
    m.advance(0.62, &mut rgba);
    assert!(!m.finished(0.62));
    // 16 frames at 25 fps: 0.64 s.
    m.advance(0.639, &mut rgba);
    assert!(!m.finished(0.639));
    m.advance(0.65, &mut rgba);
    assert!(m.finished(0.65));
    assert_eq!(m.failure(), None);
}

/// The sound a movie gives over a simulated run (the game's ticks, 0.5 s ahead as `movie_tick` asks).
fn sound(name: &str, sidecar: Option<&str>, fps: f64) -> (u32, usize, Vec<f32>) {
    let mut m = Av1Movie::open_bytes(fixture(name), sidecar.map(fixture), &opts()).unwrap();
    m.set_lockstep(true);
    let mut rgba = Vec::new();
    let mut out = Vec::new();
    let (mut rate, mut ch) = (0, 0);
    let mut clock = 0.0;
    while clock < 1.0 {
        m.advance(clock, &mut rgba);
        // Give the soundtrack thread a moment to decode (it runs on its own).
        if let Some((c, r, v)) = m.audio(clock, 0.5) {
            (rate, ch) = (r, usize::from(c));
            out.extend(v.iter().map(|s| s / 32768.0));
        }
        clock += 1.0 / fps;
        std::thread::sleep(std::time::Duration::from_micros(300));
    }
    (rate, ch, out)
}

#[test]
fn the_soundtrack_of_webm_and_matroska_plays_in_full_at_the_mixers_scale() {
    for (name, rate) in [("bars.webm", 48000), ("bars.mkv", 44100), ("bars_flac.mkv", 48000)] {
        let (r, ch, v) = sound(name, None, 60.0);
        assert_eq!(ch, 2, "{name}");
        assert!(r == rate || r == 48000, "{name}: {r}");
        let frames = v.len() / ch;
        let want = (0.64 * f64::from(r)) as usize;
        assert!(frames.abs_diff(want) < r as usize / 10, "{name}: {frames} frames, want about {want}");
        assert!(tone_share(&v, ch, r, 440.0) > 0.7, "{name}: tone {}", tone_share(&v, ch, r, 440.0));
        let peak = v.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.3 && peak <= 1.0, "{name}: peak {peak}");
    }
}

#[test]
fn an_ivf_takes_its_sound_from_the_file_next_to_it() {
    for side in ["tone.opus", "tone.flac", "tone.ogg", "tone.mp3"] {
        let (r, ch, v) = sound("bars.ivf", Some(side), 120.0);
        assert!(r >= 22050 && ch >= 1, "{side}");
        assert!(tone_share(&v, ch, r, 440.0) > 0.7, "{side}");
    }
    // Without a sound file the movie is silent.
    let m = Av1Movie::open_bytes(fixture("bars.ivf"), None, &opts()).unwrap();
    assert!(!m.has_audio());
    let mut m = m;
    assert!(m.audio(0.0, 0.5).is_none());
}

#[test]
fn an_unreadable_sound_file_leaves_the_movie_silent_not_broken() {
    let m = Av1Movie::open_bytes(fixture("bars.ivf"), Some(b"not a sound".to_vec()), &opts());
    let mut m = m.unwrap();
    assert!(!m.has_audio());
    let mut rgba = Vec::new();
    m.set_lockstep(true);
    assert!(m.advance(0.0, &mut rgba));
}

#[test]
fn the_decoder_being_slow_never_stops_the_clock() {
    // Asked for a time far ahead of what is decoded (not exact mode), the picture shown is the newest one due and the call
    // returns at once; the stalls are counted.
    let mut m = Av1Movie::open_bytes(fixture("bars.ivf"), None, &opts()).unwrap();
    let mut rgba = Vec::new();
    let t0 = std::time::Instant::now();
    for k in 0..200 {
        m.advance(f64::from(k) * 0.001, &mut rgba);
    }
    assert!(t0.elapsed() < std::time::Duration::from_secs(1), "{:?}", t0.elapsed());
}

#[test]
fn a_file_that_does_not_open_says_why_and_a_cut_one_plays_what_it_has() {
    assert!(Av1Movie::open_bytes(b"not a movie".to_vec(), None, &opts()).err().unwrap().contains("not an IVF"));
    // Garbage frames: no first picture.
    let junk = crate::media::container::write_ivf(64, 36, 25, 1, &[(&[0xFFu8; 40], 0), (&[0xFFu8; 40], 1)]);
    let e = Av1Movie::open_bytes(junk, None, &opts()).err().unwrap();
    assert!(e.contains("first picture") || e.contains("holds no picture"), "{e}");
    // Cut in half: the pictures that are there play, then the movie ends.
    let good = fixture("bars.ivf");
    let cut = good[..good.len() * 3 / 4].to_vec();
    let mut m = Av1Movie::open_bytes(cut, None, &opts()).unwrap();
    m.set_lockstep(true);
    let mut rgba = Vec::new();
    let mut t = 0.0;
    while !m.finished(t) && t < 3.0 {
        m.advance(t, &mut rgba);
        t += 0.01;
    }
    assert!(m.finished(t), "a cut movie ends");
    assert!(m.failure().is_some());
}

/// The soundtracks of the valid movies decode to exactly the samples they did before the Opus decoder's collapse mask was
/// made explicit (hashes taken from the unchanged decoder). A movie's sound is hashed whole; the run is long enough
/// that the soundtrack thread has delivered all of it.
#[test]
fn valid_movie_soundtracks_decode_to_the_same_samples() {
    let mut got = Vec::new();
    for name in ["bars.webm", "bars.mkv", "bars_flac.mkv"] {
        let (r, ch, v) = sound(name, None, 60.0);
        eprintln!("PCMHASH {name} {:#018x} {}", crate::media::audio::tests::sample_hash(r, ch, &v), v.len());
        got.push(crate::media::audio::tests::sample_hash(r, ch, &v));
    }
    assert_eq!(got, [0x8000_e7aa_5719_3fc7, 0xd048_ba9f_60ee_658f, 0xe4b7_5627_6788_a607]);
}

/// Damaged Opus packets of a movie's soundtrack decode to samples or an error on this thread, and no decoder panic is
/// caught (debug builds check overflow: the CELT collapse mask used to shift past its eighth bit there, and wrapped to
/// a wrong bit in release).
#[test]
fn damaged_opus_soundtrack_packets_never_panic() {
    let mut d = crate::media::container::open_bytes(fixture("bars.webm"), &Limits::MOVIE).unwrap();
    let info = d.audio().cloned().expect("bars.webm has a soundtrack");
    let mut packets = Vec::new();
    while let Some(p) = d.next().unwrap() {
        if p.track == crate::media::container::Track::Audio {
            packets.push(p.data);
        }
    }
    assert!(packets.len() > 10);
    let desc = || crate::media::audio::TrackDesc { codec: &info.codec, private: &info.private, rate: info.rate, channels: info.channels, bits: info.bits };
    let before = crate::media::caught_panics_here();
    let mut next = rng(0xC011);
    let (mut ok, mut err) = (0, 0);
    for _ in 0..300 {
        let mut dec = crate::media::audio::PacketDecoder::new(&desc(), &Limits::MOVIE).unwrap();
        for p in &packets {
            let mut bad = p.clone();
            for _ in 0..1 + next() % 3 {
                let at = (next() as usize) % bad.len();
                bad[at] = next() as u8;
            }
            if dec.decode(&bad).is_ok() { ok += 1 } else { err += 1 }
        }
    }
    eprintln!("damaged opus packets: {ok} decoded, {err} errors");
    assert_eq!(crate::media::caught_panics_here(), before, "the Opus decoder panicked on a damaged packet");
}

#[test]
fn damaged_movies_never_panic_or_hang() {
    let all_before = CAUGHT_PANICS.load(std::sync::atomic::Ordering::Relaxed);
    let mut next = rng(0xFACE);
    for name in ["bars.ivf", "bars.webm"] {
        let good = fixture(name);
        for _ in 0..40 {
            let mut bad = good.clone();
            for _ in 0..1 + next() % 6 {
                let at = (next() as usize) % bad.len();
                bad[at] = next() as u8;
            }
            let Ok(mut m) = Av1Movie::open_bytes(bad, None, &opts()) else { continue };
            m.set_lockstep(true);
            let mut rgba = Vec::new();
            let mut t = 0.0;
            let start = std::time::Instant::now();
            while !m.finished(t) && t < 2.0 && start.elapsed() < std::time::Duration::from_secs(20) {
                m.advance(t, &mut rgba);
                let _ = m.audio(t, 0.5);
                t += 0.02;
            }
        }
    }
    // A decoder bug that a damaged file reaches is caught (`media::guarded`, and rav1d's own patch) and ends that file's
    // sound or picture: the test is that every file above returned and nothing aborted. The movie's decoders run on its
    // own threads, so the per-thread count cannot show a panic here; `damaged_opus_soundtrack_packets_never_panic` decodes
    // damaged soundtrack packets on the test's thread and asserts there are none.
    let caught = CAUGHT_PANICS.load(std::sync::atomic::Ordering::Relaxed) - all_before;
    eprintln!("damaged movies: {caught} decoder panics caught (process-wide: other tests raise it too)");
}

#[test]
fn dropping_a_playing_movie_stops_its_threads() {
    let m = Av1Movie::open_bytes(fixture("bars.webm"), None, &opts()).unwrap();
    let shared = m.shared.clone();
    drop(m);
    for _ in 0..200 {
        if shared.done.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the worker did not stop after the movie was dropped");
}

// --- The watchdog: a decoder that does not return, one that is slow, one that panics ---------------------------------

use std::sync::atomic::AtomicBool as Flag;

enum Fault {
    /// Does not return from the packet after this many (until `release`).
    Hang(usize),
    /// Takes this long over every packet, then decodes it.
    Slow(Duration),
    /// Panics on the packet after this many (a decoder thread of its own that dies).
    Panic(usize),
    /// Reports a failure inside, as rav1d's patched entry points do after a caught panic.
    Inside(usize),
}

struct Stub {
    real: Decoder,
    fault: Fault,
    n: usize,
    release: Arc<Flag>,
    inside: bool,
}

impl PictureSource for Stub {
    fn decode(&mut self, packet: &[u8], tag: i64, out: &mut dyn FnMut(Picture)) -> Res<()> {
        self.n += 1;
        match self.fault {
            Fault::Hang(k) if self.n > k => {
                while !self.release.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                return Err("released".into());
            }
            Fault::Slow(d) => std::thread::sleep(d),
            Fault::Panic(k) if self.n > k => panic!("a stub decoder thread died"),
            Fault::Inside(k) if self.n > k => {
                self.inside = true;
                return Err("the AV1 decoder failed on this file (it is damaged or not valid)".into());
            }
            _ => {}
        }
        self.real.decode(packet, tag, out)
    }
    fn finish(&mut self, out: &mut dyn FnMut(Picture)) -> Res<()> {
        self.real.finish(out)
    }
    fn failed_inside(&self) -> bool {
        self.inside
    }
}

fn stubbed(fault: Fault, stall_ms: u64) -> (Res<Av1Movie>, Arc<Flag>) {
    let release = Arc::new(Flag::new(false));
    let r2 = release.clone();
    // The stall limit is for the hung step alone; the open of a healthy movie waits as long as a starved machine needs
    // (it must not race the limit), and only a decoder that hangs before the first picture is given the short one.
    let open = if matches!(fault, Fault::Hang(0)) { Duration::from_millis(stall_ms) } else { Duration::from_secs(60) };
    let o = Options { stall: Duration::from_millis(stall_ms), open, ..opts() };
    let make: MakeSource = Box::new(move |cfg| Ok(Box::new(Stub { real: Decoder::new(cfg, true)?, fault, n: 0, release: r2, inside: false }) as Box<dyn PictureSource>));
    (Av1Movie::open_bytes_with(fixture("bars.ivf"), &o, make), release)
}

/// Asks for the movie at its own pace until it ends or is broken; the longest a single call took.
fn run_out(m: &mut Av1Movie, lockstep: bool) -> (f64, Duration, Duration) {
    m.set_lockstep(lockstep);
    let mut rgba = Vec::new();
    let (mut t, mut worst) = (0.0, Duration::ZERO);
    let start = Instant::now();
    while !m.finished(t) && m.broken().is_none() && start.elapsed() < Duration::from_secs(20) {
        let t0 = Instant::now();
        m.advance(t, &mut rgba);
        worst = worst.max(t0.elapsed());
        t += 0.02;
        std::thread::sleep(Duration::from_millis(2));
    }
    (t, worst, start.elapsed())
}

#[test]
fn a_decoder_that_never_returns_ends_the_movie_as_broken_and_nothing_waits_for_it() {
    for lockstep in [false, true] {
        // The limit counts from the start of the hung decoder step, which can begin while the movie opens, on a clock of
        // whole milliseconds: so the time is taken from before the open, and one millisecond of that rounding is allowed.
        let opened = Instant::now();
        let (m, release) = stubbed(Fault::Hang(4), 300);
        let mut m = m.unwrap();
        let (_, worst, _) = run_out(&mut m, lockstep);
        let took = opened.elapsed();
        let why = m.broken().expect("a hung decoder is broken");
        assert!(why.contains("stopped answering"), "{why}");
        // Not before the limit, and not long after it; in the game's mode no call waited for the decoder at all.
        assert!(took >= Duration::from_millis(299) && took < Duration::from_secs(5), "{took:?}");
        if !lockstep {
            assert!(worst < Duration::from_millis(100), "a call waited {worst:?}");
        }
        // The movie ends (the game moves on) and the picture it had stays; the sound stops.
        let mut rgba = Vec::new();
        m.advance(0.5, &mut rgba);
        assert!(m.finished(100.0));
        assert!(m.audio(0.1, 0.5).is_none());
        // Dropping it does not wait for the stuck thread (it is still stuck: `release` has not been set).
        let t0 = Instant::now();
        drop(m);
        assert!(t0.elapsed() < Duration::from_millis(200), "{:?}", t0.elapsed());
        release.store(true, Ordering::Release);
    }
}

#[test]
fn time_limits_are_told_in_seconds_from_one_second_and_milliseconds_below() {
    assert_eq!(show_limit(Duration::from_secs(10)), "10 seconds");
    assert_eq!(show_limit(Duration::from_millis(1500)), "2 seconds");
    assert_eq!(show_limit(Duration::from_millis(300)), "300 ms");
}

#[test]
fn a_decoder_that_hangs_before_the_first_picture_is_no_movie() {
    let (m, release) = stubbed(Fault::Hang(0), 100);
    let t0 = Instant::now();
    let e = m.err().expect("no first picture");
    assert!(e.contains("does not answer"), "{e}");
    // A sub-second limit is told in milliseconds, never as "0 seconds".
    assert!(e.contains("in 100 ms"), "{e}");
    assert!(t0.elapsed() < Duration::from_secs(3), "{:?}", t0.elapsed());
    release.store(true, Ordering::Release);
}

#[test]
fn a_slow_decoder_is_not_taken_for_a_hung_one() {
    // 80 ms a packet against a 300 ms limit: the whole movie takes longer than the limit, no single step does.
    let (m, _release) = stubbed(Fault::Slow(Duration::from_millis(80)), 300);
    let mut m = m.unwrap();
    let (_, _, took) = run_out(&mut m, true);
    assert!(took > Duration::from_millis(300), "{took:?}");
    assert!(m.broken().is_none() && m.failure().is_none());
    assert!(m.finished(100.0));
    assert_eq!(m.stats().decoded, 16, "every picture was decoded");
}

#[test]
fn waiting_for_the_game_is_not_a_stall() {
    // The game takes no picture for three times the limit: the queue is full, the worker waits, and the watchdog is quiet.
    let (m, _release) = stubbed(Fault::Slow(Duration::ZERO), 150);
    let mut m = m.unwrap();
    std::thread::sleep(Duration::from_millis(600));
    assert!(m.broken().is_none());
    let (_, _, _) = run_out(&mut m, true);
    assert!(m.broken().is_none());
    assert_eq!(m.stats().decoded, 16);
}

#[test]
fn a_decoder_thread_that_panics_or_fails_inside_falls_back_like_a_hung_one() {
    for fault in [Fault::Panic(5), Fault::Inside(5)] {
        let (m, _release) = stubbed(fault, 5000);
        let mut m = m.unwrap();
        let (_, _, took) = run_out(&mut m, true);
        assert!(took < Duration::from_secs(5), "{took:?}");
        let why = m.broken().expect("a decoder that died is broken");
        assert!(why.contains("failed"), "{why}");
        assert!(m.audio(0.1, 0.5).is_none());
        // The movie ends where it was; the player says the same through `movie::Player`.
        let mut p = crate::movie::Player::from_av1(m);
        assert_eq!(p.broken().as_deref(), Some(why.as_str()));
    }
    // A movie that simply ends, or a damaged file's early end, is not "broken": the picture stream's own end.
    let (m, _r) = stubbed(Fault::Slow(Duration::ZERO), 5000);
    let mut m = m.unwrap();
    run_out(&mut m, true);
    assert!(m.broken().is_none());
}

fn lazy(fault: Fault, stall_ms: u64, movie: Vec<u8>) -> (Av1Movie, Arc<Flag>) {
    let release = Arc::new(Flag::new(false));
    let r2 = release.clone();
    let o = Options { stall: Duration::from_millis(stall_ms), ..opts() };
    let make: MakeSource = Box::new(move |cfg| Ok(Box::new(Stub { real: Decoder::new(cfg, true)?, fault, n: 0, release: r2, inside: false }) as Box<dyn PictureSource>));
    let demux = container::open_bytes(movie, &o.limits).unwrap();
    (Av1Movie::start_with(demux, None, &o, make, false).unwrap(), release)
}

#[test]
fn a_lazily_opened_movie_never_holds_the_caller_up_and_a_hung_or_bad_first_picture_shows_as_broken() {
    // Hung before its first picture: the open returns at once, the game's thread stays free, the movie breaks after the limit.
    let t0 = Instant::now();
    let (mut m, release) = lazy(Fault::Hang(0), 200, fixture("bars.ivf"));
    assert!(t0.elapsed() < Duration::from_millis(150), "{:?}", t0.elapsed());
    let mut rgba = Vec::new();
    let mut worst = Duration::ZERO;
    while m.broken().is_none() && t0.elapsed() < Duration::from_secs(5) {
        let c = Instant::now();
        m.advance(0.0, &mut rgba);
        worst = worst.max(c.elapsed());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(m.broken().is_some_and(|w| w.contains("stopped answering")));
    assert!(worst < Duration::from_millis(50), "{worst:?}");
    release.store(true, Ordering::Release);
    // A first picture that does not decode: broken, not an error at open.
    let junk = crate::media::container::write_ivf(64, 36, 25, 1, &[(&[0xFFu8; 40], 0), (&[0xFFu8; 40], 1)]);
    let (mut m, _r) = lazy(Fault::Slow(Duration::ZERO), 5000, junk);
    let t0 = Instant::now();
    while m.broken().is_none() && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(m.broken().is_some_and(|w| w.contains("first picture")), "{:?}", m.broken());
    // A good file plays as always.
    let (mut m, _r) = lazy(Fault::Slow(Duration::ZERO), 5000, fixture("bars.ivf"));
    m.set_lockstep(true);
    assert!(m.advance(0.0, &mut rgba) && m.broken().is_none());
}
