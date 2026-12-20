//! An AV1 movie playing: a worker thread reads the container, decodes the pictures (rav1d) and the soundtrack, converts
//! the pictures to RGBA and keeps a few ahead in a bounded queue; the game's thread only picks the picture due at the
//! movie's clock and hands out the sound due. Slow decoding drops pictures (the newest due one shows), it never stalls
//! the game; the clock is the game's (`advance(dt)` in `movie::Player`), so a skip or a pause is the player's alone and
//! any frame rate of the game gives the same pictures: a picture shows from its own time stamp until the next one's.
//!
//! Sound comes from the container's audio track (Opus, Vorbis, FLAC or PCM in WebM / Matroska) or, for IVF (which has
//! none), from a file next to the movie with the same name (`Name.ivf` + `Name.opus`, `.ogg`, `.flac`, `.wav`, `.mp3`).
//! A soundtrack that cannot be read leaves the movie silent (the log says why); a picture stream that cannot be read at
//! all is no movie ([`Av1Movie::open`] fails and the original plays).

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::audio::{PacketDecoder, Stream, TrackDesc};
use super::av1::{Config, Decoder, Picture};
use super::container::{self, Demuxer, Track};
use super::yuv::{Layout, Matrix};
use super::{Limits, Res};

/// How much decoded picture data the queue may hold, in bytes.
const QUEUE_BYTES: usize = 96 << 20;
/// How far ahead of the clock the soundtrack is decoded, in seconds.
const AUDIO_AHEAD: f64 = 3.0;
/// The longest the decoder may spend on one step (a packet read, a packet decoded, the stream's end) before the movie is
/// taken as hung and stops, and the original plays. The time the worker spends waiting for the game (a full queue, a full
/// sound buffer) does not count, and neither does a stretch where the game itself did not run: only the worker's own
/// step does. The worst picture measured is 71 ms (one thread, 1080p, 37 Mbit/s of noise), so ten seconds is 140 times
/// that: a machine 100 times slower than the test machine, or a decoder starved by other work for ten seconds, still
/// plays; a decoder that does not return does not.
pub const STALL_LIMIT: Duration = Duration::from_secs(10);

/// A time limit for a message: whole seconds from one second up, milliseconds below (never "0 seconds").
fn show_limit(d: Duration) -> String {
    if d >= Duration::from_secs(1) { format!("{} seconds", d.as_secs_f64().round()) } else { format!("{} ms", d.as_millis()) }
}

/// The decoding options.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub threads: i32,
    pub frame_delay: i32,
    pub limits: Limits,
    /// See [`STALL_LIMIT`] (the tests use a short one).
    pub stall: Duration,
    /// How long the open waits for the first picture (the worker's start, the stream's facts, the first decode). It is a
    /// limit of its own so that a sub-second stall limit (tests, the developer harness) never makes a healthy open race it.
    pub open: Duration,
}

impl Default for Options {
    fn default() -> Options {
        // Half the cores (2..8): the game's own threads need the rest.
        let cpus = std::thread::available_parallelism().map_or(4, |n| n.get());
        Options { threads: (cpus / 2).clamp(2, 8) as i32, frame_delay: (cpus / 2).clamp(2, 8) as i32, limits: Limits::MOVIE, stall: STALL_LIMIT, open: STALL_LIMIT }
    }
}

/// What a movie file is.
#[derive(Clone, Debug, PartialEq)]
pub struct MovieInfo {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: Option<f64>,
    pub bits: u32,
    pub layout: Layout,
    pub matrix: Matrix,
    pub full_range: bool,
    /// The soundtrack: codec, rate, channels; `None` without sound.
    pub audio: Option<(String, u32, usize)>,
}

struct VFrame {
    pts: f64,
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

#[derive(Default)]
struct AudioBuf {
    chunks: VecDeque<Vec<f32>>,
    /// Frames pushed so far (the soundtrack's own length).
    pushed: u64,
    done: bool,
    rate: u32,
    channels: usize,
}

struct Shared {
    stop: AtomicBool,
    done: AtomicBool,
    /// The first picture has been handed to the opener.
    first_sent: AtomicBool,
    /// Why the stream ended early, when it did.
    failed: Mutex<Option<String>>,
    /// Decode and convert time of every picture, in nanoseconds, and their number.
    decode_ns: AtomicU64,
    decoded: AtomicU64,
    decode_max_ns: AtomicU64,
    audio: Mutex<AudioBuf>,
    audio_cv: Condvar,
    /// When the worker's current step began, in milliseconds since `epoch` plus one; 0 while it is not in a step (it is
    /// waiting for the game, or done). The game's thread reads it to tell a decoder that does not return.
    step: AtomicU64,
    epoch: Instant,
    /// Why the movie is no movie any more (the decoder hung, or failed inside): the game plays the original instead.
    broken: Mutex<Option<String>>,
}

impl Shared {
    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64 + 1
    }
    fn begin(&self) {
        self.step.store(self.now_ms(), Ordering::Release);
    }
    fn end(&self) {
        self.step.store(0, Ordering::Release);
    }
    fn set_broken(&self, why: String) {
        let mut b = self.broken.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        b.get_or_insert(why);
    }
}

/// What the worker decodes pictures with: rav1d ([`Decoder`]); the tests put a stub in its place.
pub(crate) trait PictureSource: Send {
    fn decode(&mut self, packet: &[u8], tag: i64, out: &mut dyn FnMut(Picture)) -> Res<()>;
    fn finish(&mut self, out: &mut dyn FnMut(Picture)) -> Res<()>;
    /// The decoder failed inside (rav1d caught a panic of its own): it is not used again.
    fn failed_inside(&self) -> bool;
}

impl PictureSource for Decoder {
    fn decode(&mut self, packet: &[u8], tag: i64, out: &mut dyn FnMut(Picture)) -> Res<()> {
        Decoder::decode(self, packet, tag, out)
    }
    fn finish(&mut self, out: &mut dyn FnMut(Picture)) -> Res<()> {
        Decoder::finish(self, out)
    }
    fn failed_inside(&self) -> bool {
        Decoder::failed_inside(self)
    }
}

pub(crate) type MakeSource = Box<dyn FnOnce(&Config) -> Res<Box<dyn PictureSource>> + Send>;

/// Decoding statistics (the timing checks read them).
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub decoded: u64,
    pub mean_ms: f64,
    pub max_ms: f64,
}

pub struct Av1Movie {
    rx: Receiver<VFrame>,
    shared: Arc<Shared>,
    info: MovieInfo,
    cur: Option<VFrame>,
    next: Option<VFrame>,
    /// The size of the picture now shown.
    pub width: usize,
    pub height: usize,
    /// The end of the last picture shown, known once the stream is read to its end.
    end: Option<f64>,
    last_pts: f64,
    prev_pts: f64,
    audio_sent: u64,
    audio_started: bool,
    lockstep: bool,
    /// The worker is done and the queue has been read empty.
    over: bool,
    stalled: u64,
    stall: Duration,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Av1Movie {
    /// Opens the movie at `path`; `sidecar` is the soundtrack file for a container without sound. The first picture is
    /// decoded before this returns, so a file that cannot play is an error here.
    pub fn open(path: &Path, sidecar: Option<&Path>, opts: &Options) -> Res<Av1Movie> {
        let demux = container::open(path, &opts.limits)?;
        let side = sidecar.map(|p| p.to_path_buf());
        let limits = opts.limits;
        Av1Movie::start(
            demux,
            side.map(|p| Box::new(move || Stream::open(&p, &Limits { max_file_bytes: limits.max_file_bytes, ..Limits::SOUND })) as SideOpen),
            opts,
        )
    }

    /// Opens a movie held in memory (tests, tools), with an optional soundtrack file's bytes.
    pub fn open_bytes(movie: Vec<u8>, sidecar: Option<Vec<u8>>, opts: &Options) -> Res<Av1Movie> {
        let demux = container::open_bytes(movie, &opts.limits)?;
        Av1Movie::start(demux, sidecar.map(|b| Box::new(move || Stream::from_bytes(b, &Limits::SOUND)) as SideOpen), opts)
    }

    /// Opens the movie without waiting for its first picture: the game's thread is never held up by a file. A file whose first
    /// picture does not decode (or never comes) shows as [`Av1Movie::broken`] within the stall limit, and the game plays the
    /// original. (`open` is for the tools that must know at once.)
    pub fn open_lazy(path: &Path, sidecar: Option<&Path>, opts: &Options) -> Res<Av1Movie> {
        let demux = container::open(path, &opts.limits)?;
        let limits = opts.limits;
        let side = sidecar.map(|p| p.to_path_buf()).map(|p| Box::new(move || Stream::open(&p, &Limits { max_file_bytes: limits.max_file_bytes, ..Limits::SOUND })) as SideOpen);
        #[cfg(feature = "dev-harness")]
        if let Some((fault, opts)) = dev_fault(opts) {
            return Av1Movie::start_with(
                demux,
                side,
                &opts,
                Box::new(move |cfg| Ok(Box::new(DevFault { real: Decoder::new(cfg, true)?, fault, n: 0 }) as Box<dyn PictureSource>)),
                false,
            );
        }
        Av1Movie::start_with(demux, side, opts, Box::new(|cfg| Ok(Box::new(Decoder::new(cfg, true)?) as Box<dyn PictureSource>)), false)
    }

    fn start(demux: Box<dyn Demuxer>, side: Option<SideOpen>, opts: &Options) -> Res<Av1Movie> {
        Av1Movie::start_with(demux, side, opts, Box::new(|cfg| Ok(Box::new(Decoder::new(cfg, true)?) as Box<dyn PictureSource>)), true)
    }

    /// Opens a movie held in memory with another picture source (the watchdog's tests).
    #[cfg(test)]
    pub(crate) fn open_bytes_with(movie: Vec<u8>, opts: &Options, make: MakeSource) -> Res<Av1Movie> {
        let demux = container::open_bytes(movie, &opts.limits)?;
        Av1Movie::start_with(demux, None, opts, make, true)
    }

    fn start_with(demux: Box<dyn Demuxer>, side: Option<SideOpen>, opts: &Options, make: MakeSource, wait: bool) -> Res<Av1Movie> {
        let v = demux.video().clone();
        let cap = (QUEUE_BYTES / (v.width as usize * v.height as usize * 4).max(1)).clamp(3, 12);
        let (tx, rx) = sync_channel::<VFrame>(cap);
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            done: AtomicBool::new(false),
            first_sent: AtomicBool::new(false),
            failed: Mutex::new(None),
            decode_ns: AtomicU64::new(0),
            decoded: AtomicU64::new(0),
            decode_max_ns: AtomicU64::new(0),
            audio: Mutex::new(AudioBuf::default()),
            audio_cv: Condvar::new(),
            step: AtomicU64::new(0),
            epoch: Instant::now(),
            broken: Mutex::new(None),
        });
        let audio_desc = demux.audio().cloned();
        let cfg = Config { threads: opts.threads, frame_delay: opts.frame_delay, limits: opts.limits };
        let sh = shared.clone();
        // The first picture's facts come back through a one-shot channel with the first picture.
        let (itx, irx) = sync_channel::<Res<(Layout, Matrix, bool, u32, Option<(String, u32, usize)>)>>(1);
        let thread = std::thread::Builder::new()
            .name("movie-av1".into())
            .spawn(move || worker(demux, side, cfg, make, tx, sh, itx))
            .map_err(|e| format!("the movie's decoder thread did not start ({e})"))?;
        let mut m = Av1Movie {
            rx,
            shared,
            info: MovieInfo {
                width: v.width,
                height: v.height,
                fps: v.fps,
                duration: v.duration,
                bits: 8,
                layout: Layout::I420,
                matrix: Matrix::Bt709,
                full_range: false,
                audio: audio_desc.map(|a| (a.codec, a.rate, a.channels)),
            },
            cur: None,
            next: None,
            width: v.width as usize,
            height: v.height as usize,
            end: None,
            last_pts: 0.0,
            prev_pts: 0.0,
            audio_sent: 0,
            audio_started: false,
            lockstep: false,
            over: false,
            stalled: 0,
            stall: opts.stall,
            thread: Some(thread),
        };
        // The first picture: the worker's facts, then the picture; a stream with none is an error.
        if !wait {
            return Ok(m);
        }
        match irx.recv_timeout(opts.open.max(Duration::from_millis(100))) {
            Ok(Ok((layout, matrix, full, bits, audio))) => {
                m.info.layout = layout;
                m.info.matrix = matrix;
                m.info.full_range = full;
                m.info.bits = bits;
                m.info.audio = audio;
            }
            Ok(Err(e)) => return Err(e),
            Err(_) => return Err(format!("the first picture did not decode in {} (the decoder does not answer)", show_limit(opts.open.max(Duration::from_millis(100))))),
        }
        Ok(m)
    }

    pub fn info(&self) -> &MovieInfo {
        &self.info
    }

    /// Whether the movie waits for each picture (tests and frame-exact captures): the game never does.
    pub fn set_lockstep(&mut self, on: bool) {
        self.lockstep = on;
    }

    /// Pictures that were due but not decoded yet when asked (the decoder is slower than the movie).
    pub fn stalls(&self) -> u64 {
        self.stalled
    }

    pub fn stats(&self) -> Stats {
        let n = self.shared.decoded.load(Ordering::Relaxed);
        let total = self.shared.decode_ns.load(Ordering::Relaxed) as f64 / 1e6;
        Stats { decoded: n, mean_ms: if n == 0 { 0.0 } else { total / n as f64 }, max_ms: self.shared.decode_max_ns.load(Ordering::Relaxed) as f64 / 1e6 }
    }

    /// Why the movie cannot go on and the original movie should play instead (the decoder hung, or failed inside); `None`
    /// while it plays or ended on its own. A damaged file's early end is [`Av1Movie::failure`], not this.
    pub fn broken(&mut self) -> Option<String> {
        self.watch();
        self.shared.broken.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// The decoder hung: its step has gone on longer than the limit. The movie ends here (the worker is told to stop and is
    /// left to finish or not on its own: nothing waits for it).
    fn watch(&mut self) {
        let began = self.shared.step.load(Ordering::Acquire);
        if began == 0 || self.over {
            return;
        }
        let ms = self.shared.now_ms().saturating_sub(began);
        if Duration::from_millis(ms) > self.stall {
            self.shared.set_broken(format!("the decoder stopped answering (no picture for {:.1} seconds)", self.stall.as_secs_f64()));
            self.shared.stop.store(true, Ordering::Release);
            self.over = true;
            self.next = None;
        }
    }

    /// The error that ended the stream early (a damaged file), if one did.
    pub fn failure(&self) -> Option<String> {
        self.shared.failed.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Fills `next` from the queue. With `wait` it waits while the worker is still decoding; once the worker is done and
    /// the queue is empty the stream is over.
    fn refill(&mut self, wait: bool) {
        if self.next.is_some() || self.over {
            return;
        }
        loop {
            // The flag is read before the queue: a worker that is done has queued everything it made.
            let done = self.shared.done.load(Ordering::Acquire);
            self.watch();
            if self.over {
                return;
            }
            match self.rx.try_recv() {
                Ok(f) => {
                    self.next = Some(f);
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.over = true;
                    return;
                }
                Err(TryRecvError::Empty) if done => {
                    self.over = true;
                    return;
                }
                Err(TryRecvError::Empty) if !wait => return,
                Err(TryRecvError::Empty) => match self.rx.recv_timeout(Duration::from_millis(20)) {
                    Ok(f) => {
                        self.next = Some(f);
                        return;
                    }
                    Err(_) => {}
                },
            }
        }
    }

    /// Takes the pictures due at `clock` (seconds): the newest one whose time has come becomes the picture shown, its RGBA
    /// is swapped into `rgba`. Returns whether the picture changed.
    pub fn advance(&mut self, clock: f64, rgba: &mut Vec<u8>) -> bool {
        let mut changed = false;
        loop {
            self.refill(false);
            if self.next.is_none() && self.lockstep && !self.stream_over() {
                // Exact mode: the picture due may still be in the decoder; wait for it.
                self.refill(true);
            }
            let Some(n) = self.next.as_ref() else {
                if !self.stream_over() && self.cur.is_some() {
                    self.stalled += 1;
                }
                break;
            };
            if n.pts > clock + 1e-9 && self.cur.is_some() {
                break;
            }
            let f = self.next.take().unwrap();
            self.prev_pts = self.last_pts;
            self.last_pts = f.pts;
            self.width = f.w;
            self.height = f.h;
            if let Some(old) = self.cur.replace(f) {
                // The picture before is dropped; its buffer is reused for the next swap.
                drop(old);
            }
            changed = true;
        }
        if changed {
            if let Some(c) = self.cur.as_mut() {
                std::mem::swap(rgba, &mut c.rgba);
                // The picture keeps a copy only if it is asked again (it is not: `fresh` marks it used).
                c.rgba = Vec::new();
            }
        }
        if self.next.is_none() && self.stream_over() && self.end.is_none() {
            let dur = (self.last_pts - self.prev_pts).max(0.0);
            let dur = if dur > 0.0 { dur } else if self.info.fps > 0.0 { 1.0 / self.info.fps } else { 1.0 / 30.0 };
            self.end = Some(self.last_pts + dur);
        }
        changed
    }

    /// The worker is done (or failed) and every picture it made has been taken.
    fn stream_over(&self) -> bool {
        self.over && self.next.is_none()
    }

    /// Whether the movie has ended at `clock`.
    pub fn finished(&self, clock: f64) -> bool {
        self.end.is_some_and(|e| clock >= e)
    }

    /// The sound due before `clock + ahead` seconds: its channels, rate and interleaved samples at the mixer's 16-bit scale.
    pub fn audio(&mut self, clock: f64, ahead: f64) -> Option<(u8, u32, Vec<f32>)> {
        if self.shared.broken.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_some() {
            return None;
        }
        let mut a = self.shared.audio.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if a.rate == 0 || a.channels == 0 {
            return None;
        }
        let until = ((clock + ahead) * f64::from(a.rate)) as u64;
        let mut out = Vec::new();
        while self.audio_sent < until {
            let Some(c) = a.chunks.pop_front() else { break };
            self.audio_sent += (c.len() / a.channels) as u64;
            out.extend(c.into_iter().map(|s| s * 32768.0));
        }
        self.audio_started |= !out.is_empty();
        let (ch, rate) = (a.channels as u8, a.rate);
        drop(a);
        self.shared.audio_cv.notify_all();
        Some((ch, rate, out))
    }

    pub fn has_audio(&self) -> bool {
        let a = self.shared.audio.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        a.rate != 0
    }
}

/// A decoder that stops on purpose (developer harness only): `NFSU2_DEV_MOVIE_FAULT=hang:N` stops answering after N packets,
/// `die:N` panics after N; `NFSU2_DEV_MOVIE_STALL_MS` shortens the stall limit so a check does not wait ten seconds.
#[cfg(feature = "dev-harness")]
fn dev_fault(opts: &Options) -> Option<((bool, usize), Options)> {
    let v = std::env::var("NFSU2_DEV_MOVIE_FAULT").ok()?;
    let (kind, n) = v.split_once(':')?;
    let n = n.parse().ok()?;
    let mut o = *opts;
    if let Some(ms) = std::env::var("NFSU2_DEV_MOVIE_STALL_MS").ok().and_then(|m| m.parse().ok()) {
        o.stall = Duration::from_millis(ms);
        o.open = o.stall;
    }
    Some(((kind == "hang", n), o))
}

#[cfg(feature = "dev-harness")]
struct DevFault {
    real: Decoder,
    /// (hang, after this many packets).
    fault: (bool, usize),
    n: usize,
}

#[cfg(feature = "dev-harness")]
impl PictureSource for DevFault {
    fn decode(&mut self, packet: &[u8], tag: i64, out: &mut dyn FnMut(Picture)) -> Res<()> {
        self.n += 1;
        if self.n > self.fault.1 {
            if self.fault.0 {
                loop {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            panic!("NFSU2_DEV_MOVIE_FAULT: the decoder was made to die");
        }
        self.real.decode(packet, tag, out)
    }
    fn finish(&mut self, out: &mut dyn FnMut(Picture)) -> Res<()> {
        self.real.finish(out)
    }
    fn failed_inside(&self) -> bool {
        false
    }
}

type SideOpen = Box<dyn FnOnce() -> Res<Stream> + Send>;

impl Drop for Av1Movie {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        // Frees a worker blocked on the full queue or the full sound buffer; it ends on its own (not joined here: the
        // game's thread does not wait for a decoder that is mid-picture).
        while self.rx.try_recv().is_ok() {}
        self.shared.audio_cv.notify_all();
        if let Some(t) = self.thread.take() {
            if std::thread::panicking() {
                return;
            }
            drop(t);
        }
    }
}

// --- The worker ----------------------------------------------------------------------------------------------------

fn worker(
    mut demux: Box<dyn Demuxer>,
    side: Option<SideOpen>,
    cfg: Config,
    make: MakeSource,
    tx: SyncSender<VFrame>,
    sh: Arc<Shared>,
    first: SyncSender<Res<(Layout, Matrix, bool, u32, Option<(String, u32, usize)>)>>,
) {
    sh.begin();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut *demux, side, cfg, make, &tx, &sh, &first)));
    let end = match result {
        Ok(r) => r,
        Err(_) => {
            let why = "the movie's decoder failed on this file (it is damaged or not valid)".to_string();
            sh.set_broken(why.clone());
            Err(why)
        }
    };
    sh.end();
    if let Err(e) = end {
        // Before the first picture the opener is waiting for the facts; afterwards the stream just ends early.
        if sh.first_sent.load(Ordering::Acquire) {
            *sh.failed.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(e);
        } else {
            // A movie opened lazily has nobody waiting for the facts: the game learns it from `broken`.
            sh.set_broken(e.clone());
            let _ = first.try_send(Err(e));
        }
    }
    sh.done.store(true, Ordering::Release);
    let mut a = sh.audio.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    a.done = true;
}

fn run(
    demux: &mut dyn Demuxer,
    side: Option<SideOpen>,
    cfg: Config,
    make: MakeSource,
    tx: &SyncSender<VFrame>,
    sh: &Arc<Shared>,
    first: &SyncSender<Res<(Layout, Matrix, bool, u32, Option<(String, u32, usize)>)>>,
) -> Res<()> {
    let mut dec = make(&cfg)?;
    // The soundtrack: the container's track, else the file next to the movie (decoded by its own thread).
    let mut track_dec: Option<PacketDecoder> = None;
    let mut audio_info: Option<(String, u32, usize)> = None;
    if let Some(a) = demux.audio().cloned() {
        match PacketDecoder::new(&TrackDesc { codec: &a.codec, private: &a.private, rate: a.rate, channels: a.channels, bits: a.bits }, &cfg.limits) {
            Ok(d) => {
                audio_info = Some((a.codec.clone(), d.rate, d.channels));
                let mut b = sh.audio.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                b.rate = d.rate;
                b.channels = d.channels;
                track_dec = Some(d);
            }
            Err(e) => log::warn!("movie soundtrack: {e}; the movie plays without sound"),
        }
    } else if let Some(open) = side {
        match open() {
            Ok(stream) => {
                audio_info = Some((stream.format.name().to_string(), stream.rate, stream.channels));
                {
                    let mut b = sh.audio.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    b.rate = stream.rate;
                    b.channels = stream.channels;
                }
                let sh2 = sh.clone();
                let _ = std::thread::Builder::new().name("movie-audio".into()).spawn(move || side_audio(stream, sh2));
            }
            Err(e) => log::warn!("movie soundtrack file: {e}; the movie plays without sound"),
        }
    }
    let config = demux.config_obus().to_vec();
    let mut pts_of: HashMap<i64, f64> = HashMap::new();
    let mut tag = 0i64;
    let mut sent_first = false;
    let mut aborted = false;
    let emit = |pic: Picture, pts_of: &mut HashMap<i64, f64>, sent_first: &mut bool| -> bool {
        let pts = pts_of.remove(&pic.tag).unwrap_or(0.0);
        if !*sent_first {
            *sent_first = true;
            sh.first_sent.store(true, Ordering::Release);
            let _ = first.send(Ok((pic.layout, pic.matrix, pic.full_range, pic.bits, audio_info.clone())));
        }
        let mut f = Some(VFrame { pts, w: pic.width, h: pic.height, rgba: pic.rgba });
        // A full queue waits for the game to take a picture, in short turns so a stop is noticed (the wait is not the
        // decoder's step: the watchdog does not count it).
        sh.end();
        loop {
            if sh.stop.load(Ordering::Acquire) {
                return false;
            }
            match tx.try_send(f.take().unwrap()) {
                Ok(()) => {
                    sh.begin();
                    return true;
                }
                Err(std::sync::mpsc::TrySendError::Full(back)) => {
                    f = Some(back);
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => return false,
            }
        }
    };
    if !config.is_empty() {
        // The sequence header from the container's configuration record (a packet's own header is read again).
        let _ = dec.decode(&config, -1, &mut |_| {});
    }
    let mut stream_err: Option<String> = None;
    'read: loop {
        if sh.stop.load(Ordering::Acquire) {
            aborted = true;
            break;
        }
        sh.begin();
        let p = match demux.next() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(e) => {
                stream_err = Some(e);
                break;
            }
        };
        match p.track {
            Track::Video => {
                pts_of.insert(tag, p.pts);
                let t0 = Instant::now();
                let mut keep = true;
                let r = dec.decode(&p.data, tag, &mut |pic| {
                    let ns = t0.elapsed().as_nanos() as u64;
                    sh.decode_ns.fetch_add(ns, Ordering::Relaxed);
                    sh.decoded.fetch_add(1, Ordering::Relaxed);
                    sh.decode_max_ns.fetch_max(ns, Ordering::Relaxed);
                    if keep && !emit(pic, &mut pts_of, &mut sent_first) {
                        keep = false;
                    }
                });
                if !keep {
                    aborted = true;
                    break 'read;
                }
                tag += 1;
                if let Err(e) = r {
                    if dec.failed_inside() {
                        // rav1d caught a panic in its own threads (or here): its state is gone, so this is no movie.
                        sh.set_broken(e.clone());
                    }
                    if !sent_first {
                        return Err(format!("the first picture cannot be decoded ({e})"));
                    }
                    stream_err = Some(e);
                    break;
                }
            }
            Track::Audio => {
                if let Some(d) = track_dec.as_mut() {
                    match d.decode(&p.data) {
                        Ok(v) if !v.is_empty() => {
                            if !push_audio(sh, v, true) {
                                aborted = true;
                                break 'read;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    sh.begin();
    if !aborted {
        let mut keep = true;
        let r = dec.finish(&mut |pic| {
            if keep && !emit(pic, &mut pts_of, &mut sent_first) {
                keep = false;
            }
        });
        if let Err(e) = r {
            stream_err.get_or_insert(e);
        }
    }
    if !sent_first {
        return Err(stream_err.map_or_else(|| "the file holds no picture".to_string(), |e| format!("the first picture cannot be decoded ({e})")));
    }
    match stream_err {
        Some(e) => {
            // After pictures: the movie ends there (and says why in the log).
            log::warn!("movie: {e}; it ends here");
            *sh.failed.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(e);
            Ok(())
        }
        None => Ok(()),
    }
}

/// Queues decoded sound; waits while more than [`AUDIO_AHEAD`] seconds are queued. False when the movie was stopped.
fn push_audio(sh: &Arc<Shared>, v: Vec<f32>, in_step: bool) -> bool {
    let mut a = sh.audio.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut waited = false;
    loop {
        if sh.stop.load(Ordering::Acquire) {
            return false;
        }
        let queued: usize = a.chunks.iter().map(Vec::len).sum();
        if (queued / a.channels.max(1)) as f64 <= AUDIO_AHEAD * f64::from(a.rate.max(1)) {
            break;
        }
        // Waiting for the game to play the sound is not a step of the decoder (the side file's own thread has no step).
        if in_step && !waited {
            waited = true;
            sh.end();
        }
        a = sh.audio_cv.wait_timeout(a, Duration::from_millis(20)).unwrap_or_else(std::sync::PoisonError::into_inner).0;
    }
    a.pushed += (v.len() / a.channels.max(1)) as u64;
    a.chunks.push_back(v);
    if waited {
        sh.begin();
    }
    true
}

/// A soundtrack file read on its own thread.
fn side_audio(mut s: Stream, sh: Arc<Shared>) {
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match s.next(&mut buf) {
            Ok(true) => {
                if !buf.is_empty() && !push_audio(&sh, std::mem::take(&mut buf), false) {
                    return;
                }
            }
            Ok(false) => break,
            Err(e) => {
                log::warn!("movie soundtrack: {e}; the sound ends here");
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests;
