//! A trial day end to end on loopback (#733, docs/developing/trials.md): the verified-play server with its trials
//! and the real locked-down verify worker, bot players over real QUIC. Each bot takes an attempt, records a time
//! trial on the world crate the way the game does (`ob_world::setup::time_trial`, its controls as the run's inputs,
//! the attempt token in the header), submits it and waits for its verdict; the board is read at the end.
//!
//! Needs the operator's copy of the game (`NFSU2_ROOT`); without it every case says it was skipped and passes. No
//! libtest harness: this binary is also the verify worker (`--worker-child …`), so the worker's stdout is the answer
//! pipe.
use ob_core::frame_clock::TickClock;
use ob_map::tools::map::sim::format::{Header, Input, Line, MATH, SCHEMA_ROOT, SimMode, VERSION};
use ob_net::player_key::PlayerKey;
use ob_net::LinkProfile;
use ob_net::verified::{Feed, Streamed, VpConnection, VpError, connect, stream_witness};
use ob_net_proto::verified::{Mark, RunState, VpRefusal, attempt_word};
use ob_operator::{OperatorCopy, OperatorData};
use ob_server::run_store::RunStore;
use ob_server::trials::{Catalog, DAY_S, TrialSpec};
use ob_server::verified::{Trials, VerifiedHandle, VerifiedServer, VpConfig};
use ob_sim::drive::Controls;
use ob_verify_worker::pool::{Pool, PoolConfig, WorkerCommand, WorkerLimits};
use ob_world::setup::{Trial, time_trial};
use ob_world::stream::{Channels, Streamer};
use ob_world::world_loop::{Presses, RecordedTick};
use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

/// The day the test plays (2026-12-16), at noon.
const DAY: u32 = 20_803;
const TRIAL: &str = "tt-4701-f.c3";

// ---- the bots ------------------------------------------------------------------------------------------------------

/// How a bot drives: how far ahead on the route it aims and how hard it pushes.
#[derive(Clone, Copy)]
struct Style {
    ahead: f32,
    per_speed: f32,
    throttle: f32,
    gain: f32,
}

const STYLES: [Style; 4] = [
    Style { ahead: 12.0, per_speed: 0.6, throttle: 1.0, gain: 2.0 },
    Style { ahead: 16.0, per_speed: 0.5, throttle: 0.92, gain: 1.8 },
    Style { ahead: 10.0, per_speed: 0.7, throttle: 0.96, gain: 2.2 },
    Style { ahead: 14.0, per_speed: 0.55, throttle: 0.88, gain: 2.0 },
];

/// A pure-pursuit driver along the race's route: aims at a point ahead on the road route, steers towards it, lifts
/// and brakes for sharp turns.
fn bot(w: &ob_world::World, s: Style) -> Controls {
    let race = w.race.as_ref().expect("a trial's race");
    let road = &race.route.road;
    let p = w.drive.state.position.truncate();
    let f = w.drive.state.forward();
    let speed = w.drive.state.velocity.length();
    let bi = (0..road.points.len())
        .min_by(|&a, &b| road.points[a].distance_squared(p).total_cmp(&road.points[b].distance_squared(p)))
        .unwrap_or(0);
    let (n, len) = (road.points.len(), road.length);
    let ahead = road.at[bi] + s.ahead + speed * s.per_speed;
    let mut j = bi;
    while j <= bi + n && road.at[j % n] + if j >= n { len } else { 0.0 } < ahead {
        j += 1;
    }
    let to = (road.points[j % n] - p).normalize_or_zero();
    let fwd = glam::Vec2::new(f.x, f.y).normalize_or_zero();
    let ang = (fwd.x * to.y - fwd.y * to.x).atan2(fwd.dot(to));
    let (throttle, brake) = match ang.abs() {
        a if a > 0.5 && speed > 25.0 => (0.0, 0.6),
        a if a > 0.25 => (0.6 * s.throttle, 0.0),
        _ => (s.throttle, 0.0),
    };
    Controls { throttle, brake, steer: -(ang * s.gain).clamp(-1.0, 1.0), ..Default::default() }
}

/// A recorded trial: the run file and the finish time the recording world reached (ms).
struct Recorded {
    text: String,
    ms: Option<u64>,
    /// The ticks each drawn frame took, in order (a live stream sends a frame's input lines when it is drawn).
    frames: Vec<usize>,
}

impl Recorded {
    /// Every line but the header, as a re-simulation compares them (`ob-verify`'s `comparable`: the `H` records
    /// without their root column, which covers the shared generator the sound's stand-in moves): the same drive
    /// recorded at another rate, with sound or under another attempt.
    fn body(&self) -> String {
        let lines = self.text.lines().skip(1).map(|l| match l.starts_with("H ") {
            true => l.match_indices(' ').nth(2).map_or(l, |(i, _)| &l[..i]),
            false => l,
        });
        lines.collect::<Vec<_>>().join("\n")
    }
}

/// A time trial driven by a bot at a display rate of `fps`, recorded as the game writes a run: every channel on, the
/// portable keys, the attempt token. `sound`: recorded with sound under the verified rules (`sound=1 rules=1`): the
/// sound's draws move the shared generator between ticks, here a different value every tick stands in for them.
fn record(
    data: &OperatorData,
    t: &TrialSpec,
    car: &str,
    token: &[u8; 32],
    fps: u32,
    sound: bool,
    s: Style,
) -> Recorded {
    let seed = 0x5EED_0733;
    let header = Header {
        version: VERSION,
        schema: SCHEMA_ROOT.into(),
        mode: SimMode::Race,
        seed,
        race: t.route.clone(),
        track: t.track,
        laps: t.laps,
        hash_every: 1,
        car: car.into(),
        math: MATH,
        sound: sound.then_some(true),
        ..Default::default()
    };
    let mut text = format!(
        "{} build={}{} inputs=1 {}\n",
        Line::Header(header).write(),
        ob_verify::build(),
        if sound { " rules=1" } else { "" },
        attempt_word(token)
    );
    let trial =
        Trial { track: data.track(t.track).unwrap(), backward: t.backward, laps: t.laps, car, clock: None, seed };
    let mut w = time_trial(&data.trial_data(), &trial).expect("the trial's world");
    let mut out = Streamer::with_channels(Vec::new(), Channels { drive: true, hash: true, inputs: true, ai: false });
    out.windowed = true;
    let mut clock = TickClock::default();
    let mut n = 0u64;
    let mut frames = Vec::new();
    let why = 'frames: loop {
        let units = clock.units_of_secs(1.0 / fps as f32);
        let mut frame = clock.begin(units);
        frames.push(0);
        while let Some(dt) = clock.tick(&mut frame, w.tick_rate()) {
            *frames.last_mut().unwrap() += 1;
            if sound {
                w.rng.0 ^= (n as u32).wrapping_add(1).wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
            }
            let controls = bot(&w, s);
            w.replay_tick(&RecordedTick { dt, controls, held: 0, presses: Presses::of_acts(0) }, None, 0);
            out.input = Some(Input {
                tick: n,
                dt,
                throttle: controls.throttle,
                brake: controls.brake,
                handbrake: controls.handbrake,
                steer: controls.steer,
                wheel: None,
                nitrous: controls.nitrous,
                held: 0,
                acts: 0,
            });
            n += 1;
            if let Some(why) = out.step(&w.stream_in(), SimMode::Race, dt).unwrap() {
                break 'frames why;
            }
            if n > 60 * 300 {
                break 'frames "limit";
            }
        }
    };
    out.end(why).unwrap();
    text.push_str(&String::from_utf8(out.out).unwrap());
    let ms = w.race.as_ref().and_then(|r| r.racers.me.finished).map(|t| (f64::from(t) * 1000.0).round() as u64);
    Recorded { text, ms, frames }
}

// ---- the server and its players -------------------------------------------------------------------------------------

fn game_root() -> Option<PathBuf> {
    std::env::var_os("NFSU2_ROOT").map(PathBuf::from).filter(|r| r.is_dir())
}

fn load(root: &Path) -> OperatorData {
    OperatorData::load(OperatorCopy::open(root).unwrap()).unwrap()
}

/// The server on loopback with the trials of the operator's copy, this binary as its verify worker and a clock the
/// test sets.
fn start(root: &Path, data: &OperatorData, clock: Arc<AtomicI64>) -> VerifiedHandle {
    start_over(root, data, clock, None)
}

/// [`start`], the server sending through a seeded lossy link (each side of a connection shapes what it sends).
fn start_over(root: &Path, data: &OperatorData, clock: Arc<AtomicI64>, link: Option<LinkProfile>) -> VerifiedHandle {
    let mut args: Vec<OsString> = vec!["--worker-child".into(), "--data".into(), root.into()];
    if cfg!(target_os = "linux") {
        args.push("--require-sandbox".into());
    }
    let pool = Pool::new(PoolConfig {
        command: WorkerCommand { program: std::env::current_exe().unwrap(), args },
        limits: WorkerLimits { wall: Duration::from_secs(150), ..WorkerLimits::default() },
        workers: 3,
        queue: 16,
    });
    // Both ends of every connection live in this test process: a machine that does not run it for a few seconds stops
    // both, which a lost peer cannot be told from. So the connections' waits get patience (the product's stay as they are).
    let patience = Duration::from_secs(600);
    ob_net::set_test_idle(Some(patience));
    ob_net::verified::set_test_witness_stall(Some(patience));
    let cfg = VpConfig {
        connect_burst: 1000,
        connects_per_minute: 60_000,
        sign_in_timeout: patience,
        idle_timeout: patience,
        quic_idle: patience,
        ..VpConfig::default()
    };
    let mut s = VerifiedServer::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config = cfg;
    s.link = link;
    s.trials = Some(Trials {
        catalog: Catalog::from_operator(data, [0x33; 32]),
        config: Default::default(),
        verifier: Arc::new(pool),
    });
    s.clock = Some(Arc::new(move || clock.load(Ordering::SeqCst)));
    s.start(RunStore::in_memory(cfg.store).unwrap()).expect("server starts")
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
}

async fn player(h: &VerifiedHandle, key: &PlayerKey, name: &str) -> VpConnection {
    // Each answer may take as long as the server's own join budget (`CONNECT_TIMEOUT`): a loaded machine starves the
    // server's thread for seconds, and a status query is no less valid for being slow.
    let mut c =
        connect(h.local_addr(), Some(h.fingerprint()), None, ob_net::CONNECT_TIMEOUT).await.expect("connects");
    c.sign_in(key, name).await.expect("signs in");
    c
}

/// Waits for a run's verdict.
async fn verdict(c: &mut VpConnection, hash: &[u8; 32]) -> RunState {
    let t = Instant::now();
    loop {
        match c.run_status(hash).await.unwrap() {
            RunState::Queued if t.elapsed() < Duration::from_secs(300) => {
                tokio::time::sleep(Duration::from_millis(250)).await
            }
            s => return s,
        }
    }
}

/// Waits for a run's verdict as the game does: a status query is idempotent, so a link that broke or went silent
/// (a loaded machine can starve either end of the connection past its idle time, `ob_net::IDLE_TIMEOUT`) is
/// answered with a new connection and the same question, until the verdict is in or the wait is over. A refusal or
/// an answer that is no status is a real failure.
async fn verdict_over_any_link(
    h: &VerifiedHandle,
    key: &PlayerKey,
    name: &str,
    c: &mut VpConnection,
    hash: &[u8; 32],
) -> RunState {
    let t = Instant::now();
    loop {
        match c.run_status(hash).await {
            Ok(RunState::Queued) if t.elapsed() < Duration::from_secs(300) => {
                tokio::time::sleep(Duration::from_millis(250)).await
            }
            Ok(s) => return s,
            Err(e @ (VpError::Net(_) | VpError::Protocol("timed out"))) if t.elapsed() < Duration::from_secs(300) => {
                println!("  {name}: the link broke ({e:?}) {:.1} s into the wait; asking on a new connection", t.elapsed().as_secs_f32());
                *c = player(h, key, name).await;
            }
            Err(e) => panic!("{name}: the status of a run: {e:?}"),
        }
    }
}

fn refused<T: std::fmt::Debug>(r: Result<T, VpError>) -> VpRefusal {
    match r {
        Err(VpError::Refused(r)) => r,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// `run` with the attempt token of its header swapped for `token`.
fn with_token(run: &str, token: &[u8; 32]) -> String {
    let (head, rest) = run.split_once('\n').unwrap();
    let head: Vec<String> =
        head.split(' ').map(|w| if w.starts_with("attempt=") { attempt_word(token) } else { w.to_string() }).collect();
    format!("{}\n{rest}", head.join(" "))
}

// ---- the cases ------------------------------------------------------------------------------------------------------

/// A test day: four bots at 30, 60 (with sound), 120 and 200 fps each take an attempt, record and submit; every run
/// verifies identical through the worker, at the time its own world reached, and the board orders them. A changed
/// input, a slowed clock, a ghost claimed under another attempt, a leaked run under another key, a free-roam run and
/// a daily attempt after its day are refused.
fn a_trial_day_runs_end_to_end_through_the_verify_worker() {
    let Some(root) = game_root() else {
        println!("  (skipped: NFSU2_ROOT not set)");
        return;
    };
    let data = load(&root);
    let clock = Arc::new(AtomicI64::new(i64::from(DAY) * DAY_S + 12 * 3600));
    let h = start(&root, &data, clock.clone());
    let spec = h.shared().trials().unwrap().catalog.find(TRIAL).expect("the trial");
    let car = "240SX";
    let rt = rt();
    let keys: Vec<PlayerKey> = (0..5).map(|_| PlayerKey::generate().unwrap()).collect();
    let names = ["Ann", "Bob", "Cy", "Di", "Eve"];
    // The four bots: each at its own rate, each compared with the same drive at 60 fps. Recorded before any
    // connection opens: a recording is many seconds of synchronous work under load, and a connection whose runtime
    // is not being polled lets its keep-alive lapse, so the server drops it after its idle time
    // (`ob_net::IDLE_TIMEOUT`) and the next request on it fails. The attempt token is only a header word, so each
    // run takes its own token below.
    let fps = [30, 60, 120, 200];
    let drives: Vec<Recorded> = (0..4)
        .map(|i| {
            let sound = fps[i] == 60;
            let r = record(&data, &spec, car, &[0; 32], fps[i], sound, STYLES[i]);
            let plain = record(&data, &spec, car, &[0; 32], 60, false, STYLES[i]);
            assert!(r.text.contains("\nEND finish"), "bot {i} finished the trial");
            assert_eq!(
                r.body(),
                plain.body(),
                "bot {i}: the same run at {} fps{}",
                fps[i],
                if sound { " with sound" } else { "" }
            );
            assert_eq!(r.ms, plain.ms);
            r
        })
        .collect();
    rt.block_on(async {
        let mut c: Vec<VpConnection> = Vec::new();
        for (k, n) in keys.iter().zip(names) {
            c.push(player(&h, k, n).await);
        }
        let (day, list) = c[0].trials().await.unwrap();
        assert_eq!(day, DAY);
        assert!(list.iter().any(|t| t.id == TRIAL) && list[0].daily, "the daily run first, then the time trials");
        assert!(
            c[0].classes().await.unwrap().iter().any(|cl| cl.class == spec.class && cl.cars.iter().any(|n| n == car))
        );

        let mut runs: Vec<(Recorded, [u8; 32])> = Vec::new();
        for (i, drive) in drives.into_iter().enumerate() {
            let (token, _) = c[i].start_attempt(TRIAL).await.unwrap();
            let r = Recorded { text: with_token(&drive.text, &token), ..drive };
            let receipt = c[i].submit_run(&keys[i], r.text.as_bytes()).await.unwrap();
            runs.push((r, receipt.hash));
        }
        // Forged: Ann's drive with one input changed, under a new attempt of hers.
        let (tok, _) = c[0].start_attempt(TRIAL).await.unwrap();
        let mut done = false;
        let forged: String = with_token(&runs[0].0.text, &tok)
            .lines()
            .map(|l| {
                if !done && l.starts_with("I 900 ") {
                    done = true;
                    let mut w: Vec<&str> = l.split(' ').collect();
                    w[3] = "0";
                    return format!("{}\n", w.join(" "));
                }
                format!("{l}\n")
            })
            .collect();
        assert!(done);
        let forged = c[0].submit_run(&keys[0], forged.as_bytes()).await.unwrap().hash;
        // Slowed: Bob's drive with every tick 10% shorter (a game run slowed down to drive it).
        let (tok, _) = c[1].start_attempt(TRIAL).await.unwrap();
        let slowed: String = with_token(&runs[1].0.text, &tok)
            .lines()
            .map(|l| {
                if l.starts_with("I ") {
                    let mut w: Vec<String> = l.split(' ').map(String::from).collect();
                    let dt: f32 = w[2].parse().unwrap();
                    w[2] = format!("{}", dt * 0.9);
                    return format!("{}\n", w.join(" "));
                }
                format!("{l}\n")
            })
            .collect();
        let slowed = c[1].submit_run(&keys[1], slowed.as_bytes()).await.unwrap().hash;

        for (i, (r, hash)) in runs.iter().enumerate() {
            let expect = r.ms.expect("the bot's world finished");
            assert_eq!(
                verdict_over_any_link(&h, &keys[i], names[i], &mut c[i], hash).await,
                RunState::Verified { ms: expect, mark: ob_net_proto::verified::Mark::Verified },
                "bot {i}"
            );
        }
        for (what, hash) in [("forged", forged), ("slowed", slowed)] {
            match verdict_over_any_link(&h, &keys[0], names[0], &mut c[0], &hash).await {
                RunState::Refused { note } => println!("  {what}: {note}"),
                other => panic!("{what}: {other:?}"),
            }
        }

        // Eve claims Di's run: the ghost from the board under her own attempt, the run itself under her own attempt,
        // and the run as it is (Di's attempt).
        let ghost = c[4].ghost(&runs[3].1).await.unwrap();
        let ghost = String::from_utf8(ghost).unwrap();
        assert!(!ghost.contains("\nI ") && ghost.contains("inputs=0"), "a ghost carries no inputs");
        let (tok, _) = c[4].start_attempt(TRIAL).await.unwrap();
        let ghost_claim = format!(
            "{} {}\n{}",
            ghost.split_once('\n').unwrap().0,
            attempt_word(&tok),
            ghost.split_once('\n').unwrap().1
        );
        match refused(c[4].submit_run(&keys[4], ghost_claim.as_bytes()).await) {
            VpRefusal::NotTheTrial { why } => assert!(why.contains("no inputs"), "{why}"),
            r => panic!("{r:?}"),
        }
        assert_eq!(refused(c[4].submit_run(&keys[4], runs[3].0.text.as_bytes()).await), VpRefusal::AttemptUnknown);
        let leaked = c[4].submit_run(&keys[4], with_token(&runs[3].0.text, &tok).as_bytes()).await.unwrap().hash;
        match verdict_over_any_link(&h, &keys[4], names[4], &mut c[4], &leaked).await {
            RunState::Refused { note } => assert!(note.contains("another player's earlier run"), "{note}"),
            other => panic!("{other:?}"),
        }
        // A free-roam run: refused plainly before anything is queued.
        let (tok, _) = c[4].start_attempt(TRIAL).await.unwrap();
        let roam = with_token(&runs[3].0.text, &tok).replacen("mode=race", "mode=world", 1);
        match refused(c[4].submit_run(&keys[4], roam.as_bytes()).await) {
            VpRefusal::NotTheTrial { why } => assert!(why.contains("free-roam"), "{why}"),
            r => panic!("{r:?}"),
        }
        // The board: four players, ordered by the re-simulated time, whatever rate each recorded at.
        let board = c[0].board(TRIAL).await.unwrap();
        let mut want: Vec<(u64, [u8; 32])> = runs.iter().map(|(r, h)| (r.ms.unwrap(), *h)).collect();
        want.sort();
        assert_eq!(board.iter().map(|r| (r.ms, r.run)).collect::<Vec<_>>(), want);
        println!(
            "  board: {}",
            board.iter().map(|r| format!("{}. {} {} ms", r.place, r.name, r.ms)).collect::<Vec<_>>().join(", ")
        );

        // A daily attempt ends with its day: past midnight and the grace, its run is refused.
        let daily = h.shared().trials().unwrap().catalog.daily(DAY).unwrap();
        let (tok, expires) = c[2].start_attempt(&daily.id).await.unwrap();
        assert_eq!(expires, i64::from(DAY + 1) * DAY_S + 15 * 60);
        clock.store(expires + 1, Ordering::SeqCst);
        let late = with_token(&runs[2].0.text, &tok);
        assert_eq!(refused(c[2].submit_run(&keys[2], late.as_bytes()).await), VpRefusal::AttemptExpired);
        assert_eq!(refused(c[2].start_attempt(&daily.id).await), VpRefusal::UnknownTrial);
        for x in c {
            x.close().await;
        }
    });
    let st = h.shared().store();
    assert_eq!(st.players().unwrap(), 5);
    drop(st);
    h.stop();
}

// ---- witnessed runs (#732) ----------------------------------------------------------------------------------------

/// Notes when the machine stops running this test (a loaded machine's scheduler, swapping, a debugger): a thread that
/// wakes every 10 ms and records each wake that came late by [`StallMeter::NOTED`] or more. A live stream is judged
/// against the server's clock; a stall of this process lets the "game" (the feeding thread), the client and the server
/// all fall behind that clock at once, which the pacing rule cannot tell from a paused game, and rightly calls not
/// witnessed. The tests judge a bot's witness with the stalls of its own stream in mind ([`StallMeter::explains`]).
struct StallMeter {
    stalls: Arc<std::sync::Mutex<Vec<(Instant, Duration)>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl StallMeter {
    const NOTED: Duration = Duration::from_millis(250);
    /// What a lossy link alone may add to a stream's lag range on top of a stall: its jitter, QUIC's retransmissions
    /// after a lost burst and (Di200) a 1 s outage. The pacing rule's own slack is 3 s; a stream that was not witnessed
    /// is put down to a stall only when the stall covers all but this much of the lag the server reported.
    const LINK: f64 = 1.5;

    fn start() -> Self {
        let stalls = Arc::new(std::sync::Mutex::new(Vec::new()));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (s, st) = (stalls.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut due = Instant::now();
            while !st.load(Ordering::Relaxed) {
                due += Duration::from_millis(10);
                if let Some(wait) = due.checked_duration_since(Instant::now()) {
                    std::thread::sleep(wait);
                }
                let now = Instant::now();
                let late = now.saturating_duration_since(due);
                if late >= Self::NOTED {
                    s.lock().unwrap().push((now - late, late));
                    due = now;
                }
            }
        });
        Self { stalls, stop, thread: Some(thread) }
    }

    /// The longest stall that overlapped `from..to`.
    fn worst(&self, from: Instant, to: Instant) -> Duration {
        let stalls = self.stalls.lock().unwrap();
        stalls.iter().filter(|(at, d)| *at < to && *at + *d > from).map(|(_, d)| *d).max().unwrap_or_default()
    }

    /// Whether a stream driven in time with the clock over `from..to` and not witnessed (`why`) is explained by this
    /// process stalling: the server says it fell behind (never ahead, never a broken stream), by no more than the
    /// longest stall in the stream plus [`Self::LINK`]. A stream that falls behind with no stall to explain it (a real
    /// lag in the client's sending or the server's stamping) is not.
    fn explains(&self, why: &str, from: Instant, to: Instant) -> Option<Duration> {
        let behind: f64 = why.split(" it was ").nth(1)?.split(" s behind the clock").next()?.parse().ok()?;
        let worst = self.worst(from, to);
        (worst >= Self::NOTED && behind <= worst.as_secs_f64() + Self::LINK).then_some(worst)
    }
}

impl Drop for StallMeter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A bot driving live: the recorded drive's input lines handed to the stream frame by frame, each frame `1/fps` of wall
/// clock after the one before times `pace` (1: real time; 2: the game slowed to half speed), on a connection over
/// `link`. Returns the witness verdict (Ok, or why not) and the run's verdict.
fn drive_live(
    h: &VerifiedHandle,
    key: &PlayerKey,
    name: &str,
    link: LinkProfile,
    recorded: Recorded,
    fps: u32,
    pace: f64,
) -> (Result<(), String>, RunState, Recorded, (Instant, Instant)) {
    let rt = rt();
    rt.block_on(async {
        // 20 s for each answer: the upload of a whole run after the finish takes a while on the lossiest link.
        let mut c = connect(h.local_addr(), Some(h.fingerprint()), Some(link), Duration::from_secs(20))
            .await
            .expect("connects");
        c.sign_in(key, name).await.expect("signs in");
        let (token, _) = c.start_attempt(TRIAL).await.unwrap();
        // Recorded beforehand (a debug build records slower than the server's idle time); the token is only a header
        // word, the drive is the same under any.
        let r = Recorded { text: with_token(&recorded.text, &token), ..recorded };
        assert!(r.text.contains("\nEND finish"), "{name} finished the trial");
        let slack = c.witness(&token).await.expect("the server watches");
        assert_eq!(slack, 3000);
        let (tx, feed) = std::sync::mpsc::channel();
        // The game's side: each frame's input lines when the frame is done, at the frame's wall-clock time.
        let lines: Vec<String> = r.text.lines().filter(|l| l.starts_with("I ")).map(String::from).collect();
        let (frames, text) = (r.frames.clone(), r.text.clone());
        let streamed_from = Instant::now();
        let game = std::thread::spawn(move || {
            let t0 = Instant::now();
            let mut next = lines.into_iter();
            for (k, n) in frames.iter().enumerate() {
                let due = t0 + Duration::from_secs_f64((k + 1) as f64 * pace / f64::from(fps));
                if let Some(wait) = due.checked_duration_since(Instant::now()) {
                    std::thread::sleep(wait);
                }
                for _ in 0..*n {
                    let _ = tx.send(Feed::Line(next.next().expect("a line for every tick")));
                }
            }
            assert!(next.next().is_none());
            let _ = tx.send(Feed::Finish(text.into_bytes()));
        });
        let Streamed::Finished { run, witness } = stream_witness(&mut c, &feed).await else { panic!("abandoned") };
        let streamed = (streamed_from, Instant::now());
        game.join().unwrap();
        assert_eq!(run, r.text.as_bytes());
        // The game's fallback: a link that broke on the way gets the run through a new connection.
        let state = match c.submit_run(key, &run).await {
            Ok(receipt) => {
                let s = verdict(&mut c, &receipt.hash).await;
                c.close().await;
                s
            }
            Err(VpError::Refused(r)) => panic!("{name}: refused {r:?}"),
            Err(e) => {
                println!("  {name}: the link broke ({e}); submitted on a new connection");
                let mut c2 = player(h, key, name).await;
                let receipt = c2.submit_run(key, &run).await.unwrap();
                let s = verdict(&mut c2, &receipt.hash).await;
                c2.close().await;
                s
            }
        };
        (witness, state, r, streamed)
    })
}

/// Bots drive a trial live over seeded lossy links (#732): at 30, 60, 120 and 200 fps in time with the clock, the runs
/// are witnessed, over links with loss, jitter and a 1 s outage; driven at half speed, or with an outage of 4 s (past
/// the 3 s allowance once QUIC's retransmission backs off, or past the link's idle time: the run then goes through a
/// new connection), the stream says why and the run is verified only. Real time: about two minutes.
fn witnessed_runs_on_lossy_links_at_any_frame_rate() {
    let Some(root) = game_root() else {
        println!("  (skipped: NFSU2_ROOT not set)");
        return;
    };
    let data = Arc::new(load(&root));
    let clock = Arc::new(AtomicI64::new(i64::from(DAY) * DAY_S + 12 * 3600));
    let h = Arc::new(start(&root, &data, clock));
    let spec = h.shared().trials().unwrap().catalog.find(TRIAL).expect("the trial");
    let car = "240SX";
    let meter = StallMeter::start();
    // The `linux-netem` case's link: 40 ms, 10 ms of jitter, 2 % loss.
    let netem = |seed| LinkProfile {
        latency_ms: 40.0,
        jitter_ms: 10.0,
        loss: 0.02,
        ..LinkProfile::perfect(seed)
    };
    // (name, fps, pace, link, witnessed)
    let bots: Vec<(&str, u32, f64, LinkProfile, bool)> = vec![
        ("Ann30", 30, 1.0, netem(30), true),
        ("Bob60", 60, 1.0, LinkProfile::broadband(60), true),
        ("Cy120", 120, 1.0, LinkProfile::poor(120), true),
        ("Di200", 200, 1.0, netem(200).with_outage(20_000.0, 1000.0), true),
        ("Eve60slow", 60, 2.0, netem(61), false),
        ("Fay60drop", 60, 1.0, netem(62).with_outage(20_000.0, 4000.0), false),
    ];
    let threads: Vec<_> = bots
        .into_iter()
        .enumerate()
        .map(|(i, (name, fps, pace, link, want))| {
            let (h, data, spec) = (h.clone(), data.clone(), spec.clone());
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn(move || {
                    let key = PlayerKey::generate().unwrap();
                    // Each bot its own drive (the same drive at another rate is the same inputs: a copy).
                    let mut style = STYLES[i % STYLES.len()];
                    style.throttle *= 1.0 - 0.03 * (i / STYLES.len()) as f32;
                    let rec = record(&data, &spec, car, &[0; 32], fps, false, style);
                    let (witness, state, r, streamed) = drive_live(&h, &key, name, link, rec, fps, pace);
                    println!("  {name}: {fps} fps, pace {pace}, live inputs: {witness:?}; verdict {state:?}");
                    (name, want, witness, state, r.ms, streamed)
                })
                .unwrap()
        })
        .collect();
    let (mut failed, mut witnessed) = (Vec::new(), 0);
    for t in threads {
        let (name, mut want, witness, state, ms, (from, to)) = t.join().unwrap();
        // A bot in time with the clock whose stream fell behind only by what this process stalled: the server judged
        // the stall as it judges a paused game (verified, not witnessed); anything else is the product's fault.
        if let (true, Err(why)) = (want, &witness) {
            if let Some(stall) = meter.explains(why, from, to) {
                println!(
                    "  {name}: this process stalled {:.1} s during the stream; not witnessed, as for a paused game",
                    stall.as_secs_f32()
                );
                want = false;
            }
        }
        witnessed += usize::from(want);
        let mark = if want { Mark::Witnessed } else { Mark::Verified };
        let ok_witness = witness.is_ok() == want;
        let ok_state = state == RunState::Verified { ms: ms.expect("finished"), mark };
        if !ok_witness || !ok_state {
            failed.push(format!("{name}: {witness:?} {state:?}"));
        }
        if let (false, Err(why), true) = (want, &witness, name.ends_with("slow")) {
            assert!(why.contains("behind the clock"), "{name}: {why}");
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
    // The board shows each row's mark.
    let rt = rt();
    rt.block_on(async {
        let mut c = player(&h, &PlayerKey::generate().unwrap(), "Reader").await;
        let board = c.board(TRIAL).await.unwrap();
        let marks: Vec<(String, Mark)> = board.iter().map(|r| (r.name.clone(), r.mark)).collect();
        println!("  board: {marks:?}");
        assert_eq!(board.iter().filter(|r| r.mark == Mark::Witnessed).count(), witnessed, "{marks:?}");
        c.close().await;
    });
    Arc::try_unwrap(h).ok().expect("the bots are done").stop();
}

/// One whole verified session on ONE connection over a lossy link, both directions shaped (#736): sign in, the trial and
/// class lists, an attempt, the live witness stream, the run's upload, the verdict polled to its end and the board, with
/// no fall-back to a second connection. Returns the verdict, the board's row of this player and the recorded time.
fn whole_session(
    h: &VerifiedHandle,
    key: &PlayerKey,
    name: &str,
    link: LinkProfile,
    recorded: Recorded,
    fps: u32,
) -> (Result<(), String>, RunState, Option<ob_net_proto::verified::BoardRow>, Recorded, (Instant, Instant)) {
    let rt = rt();
    rt.block_on(async {
        let mut c = connect(h.local_addr(), Some(h.fingerprint()), Some(link), Duration::from_secs(20))
            .await
            .expect("connects over the lossy link");
        c.sign_in(key, name).await.expect("signs in");
        let (day, list) = c.trials().await.expect("the trial list");
        assert_eq!(day, DAY);
        assert!(list.iter().any(|t| t.id == TRIAL));
        // Both directions are shaped: one question and its answer take at least two one-way delays (30 ms each at the least).
        let asked = Instant::now();
        assert!(!c.classes().await.expect("the class list").is_empty());
        let round = asked.elapsed();
        assert!(round >= Duration::from_millis(60), "{name}: a round trip of {round:?} over a 40 ms ± 10 ms link each way");
        let (token, _) = c.start_attempt(TRIAL).await.expect("an attempt");
        let r = Recorded { text: with_token(&recorded.text, &token), ..recorded };
        assert!(r.text.contains("\nEND finish"), "{name} finished the trial");
        assert_eq!(c.witness(&token).await.expect("the server watches"), 3000);
        let (tx, feed) = std::sync::mpsc::channel();
        let lines: Vec<String> = r.text.lines().filter(|l| l.starts_with("I ")).map(String::from).collect();
        let (frames, text) = (r.frames.clone(), r.text.clone());
        let streamed_from = Instant::now();
        let game = std::thread::spawn(move || {
            let t0 = Instant::now();
            let mut next = lines.into_iter();
            for (k, n) in frames.iter().enumerate() {
                let due = t0 + Duration::from_secs_f64((k + 1) as f64 / f64::from(fps));
                if let Some(wait) = due.checked_duration_since(Instant::now()) {
                    std::thread::sleep(wait);
                }
                for _ in 0..*n {
                    let _ = tx.send(Feed::Line(next.next().expect("a line for every tick")));
                }
            }
            let _ = tx.send(Feed::Finish(text.into_bytes()));
        });
        let Streamed::Finished { run, witness } = stream_witness(&mut c, &feed).await else { panic!("abandoned") };
        let streamed = (streamed_from, Instant::now());
        game.join().unwrap();
        let receipt = c.submit_run(key, &run).await.expect("the run goes up on the same connection");
        let t = Instant::now();
        let state = loop {
            match c.run_status(&receipt.hash).await.expect("the verdict is asked on the same connection") {
                RunState::Queued if t.elapsed() < Duration::from_secs(300) => {
                    tokio::time::sleep(Duration::from_millis(250)).await
                }
                s => break s,
            }
        };
        let board = c.board(TRIAL).await.expect("the board");
        let mine = board.into_iter().find(|b| b.run == receipt.hash);
        c.close().await;
        (witness, state, mine, r, streamed)
    })
}

/// A whole session over a link of 40 ms ± 10 ms and 2 % loss, in both directions (the `linux-netem` case's link, #736):
/// three bots at 30, 60 and 200 fps sign in, take an attempt, stream their inputs live, submit, wait for the verdict and
/// read the board, each on one connection that never falls back to another. Every run is verified and witnessed at the
/// time its own world reached, and the board has each bot's row marked witnessed. Real time: about a minute.
fn a_whole_session_over_a_lossy_link() {
    let Some(root) = game_root() else {
        println!("  (skipped: NFSU2_ROOT not set)");
        return;
    };
    let data = Arc::new(load(&root));
    let clock = Arc::new(AtomicI64::new(i64::from(DAY) * DAY_S + 12 * 3600));
    let netem = |seed| LinkProfile { latency_ms: 40.0, jitter_ms: 10.0, loss: 0.02, ..LinkProfile::perfect(seed) };
    let h = Arc::new(start_over(&root, &data, clock, Some(netem(700))));
    let spec = h.shared().trials().unwrap().catalog.find(TRIAL).expect("the trial");
    let meter = StallMeter::start();
    let threads: Vec<_> = [("Ann30", 30u32), ("Bob60", 60), ("Cy200", 200)]
        .into_iter()
        .enumerate()
        .map(|(i, (name, fps))| {
            let (h, data, spec) = (h.clone(), data.clone(), spec.clone());
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn(move || {
                    let key = PlayerKey::generate().unwrap();
                    let rec = record(&data, &spec, "240SX", &[0; 32], fps, false, STYLES[i]);
                    let (witness, state, row, r, streamed) =
                        whole_session(&h, &key, name, netem(710 + i as u64), rec, fps);
                    println!("  {name}: {fps} fps, live inputs {witness:?}, verdict {state:?}, board row {row:?}");
                    (name, witness, state, row, r.ms, streamed)
                })
                .unwrap()
        })
        .collect();
    let (mut failed, mut witnessed) = (Vec::new(), 0);
    for t in threads {
        let (name, witness, state, row, ms, (from, to)) = t.join().unwrap();
        let ms = ms.expect("finished");
        // As in `witnessed_runs_on_lossy_links_at_any_frame_rate`: only a stall of this process excuses the mark.
        let stalled = witness.as_ref().err().and_then(|why| meter.explains(why, from, to));
        if let Some(stall) = stalled {
            println!(
                "  {name}: this process stalled {:.1} s during the stream; not witnessed, as for a paused game",
                stall.as_secs_f32()
            );
        }
        let mark = if stalled.is_some() { Mark::Verified } else { Mark::Witnessed };
        witnessed += usize::from(mark == Mark::Witnessed);
        let ok_row = row.as_ref().is_some_and(|r| r.ms == ms && r.mark == mark && r.name == name);
        if (witness.is_err() && stalled.is_none()) || state != (RunState::Verified { ms, mark }) || !ok_row {
            failed.push(format!("{name}: {witness:?} {state:?} {row:?}"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
    let rt = rt();
    rt.block_on(async {
        let mut c = player(&h, &PlayerKey::generate().unwrap(), "Reader").await;
        let board = c.board(TRIAL).await.unwrap();
        assert_eq!(board.iter().filter(|r| r.mark == Mark::Witnessed).count(), witnessed, "{board:?}");
        c.close().await;
    });
    Arc::try_unwrap(h).ok().expect("the bots are done").stop();
}

/// The patience [`start_over`] gives the connections reaches the client's side too: QUIC takes the shorter idle time of
/// the two ends, and a plain `connect` used to keep the product's 6 s while the server had patience, so a stall of this
/// process past 6 s still ended the sessions above ("connection lost" on the upload after the live stream, on a loaded
/// gate). A connection made with `connect` after `set_test_idle` lives through a stall longer than the product's idle
/// time; the control, made with the product's idle time, does not, so the stall is real. No game data needed.
fn a_plain_connect_takes_the_test_idle_time() {
    let patience = Duration::from_secs(60);
    ob_net::set_test_idle(Some(patience));
    let cfg = VpConfig { connect_burst: 1000, connects_per_minute: 60_000, quic_idle: patience, ..VpConfig::default() };
    let mut s = VerifiedServer::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config = cfg;
    let h = s.start(RunStore::in_memory(cfg.store).unwrap()).expect("server starts");
    rt().block_on(async {
        let mut patient = connect(h.local_addr(), Some(h.fingerprint()), None, patience).await.expect("connects");
        let mut control = ob_net::verified::connect_idle(
            h.local_addr(),
            Some(h.fingerprint()),
            None,
            patience,
            ob_net::IDLE_TIMEOUT,
        )
        .await
        .expect("connects");
        patient.sign_in(&PlayerKey::generate().unwrap(), "Ann").await.unwrap();
        control.sign_in(&PlayerKey::generate().unwrap(), "Bob").await.unwrap();
        // Nothing of the clients' side runs for longer than the product's idle time: no keep-alive goes out.
        std::thread::sleep(ob_net::IDLE_TIMEOUT + Duration::from_secs(2));
        let q = patient.run_status(&[7; 32]).await;
        assert!(q.is_ok(), "a plain connect in a patient test process survives the stall: {q:?}");
        assert!(control.run_status(&[7; 32]).await.is_err(), "a connection with the product's idle time does not");
        patient.close().await;
    });
    h.stop();
}

/// The worker's side of this binary: one run on the operator's copy, as `ob-verify-worker` does it.
fn worker_child(args: &[OsString]) -> i32 {
    ob_verify_worker::child::serve(
        ob_verify_worker::child::Args::parse(args.iter().cloned()),
        ob_verify_worker::operator_data,
    )
}

fn main() {
    let args: Vec<OsString> = std::env::args_os().collect();
    if args.get(1).is_some_and(|a| a == "--worker-child") {
        std::process::exit(worker_child(&args[2..]));
    }
    let filter: Vec<String> =
        args[1..].iter().filter_map(|a| a.to_str()).filter(|a| !a.starts_with('-')).map(String::from).collect();
    let cases: [(&str, fn()); 4] = [
        ("a_plain_connect_takes_the_test_idle_time", a_plain_connect_takes_the_test_idle_time),
        ("a_trial_day_runs_end_to_end_through_the_verify_worker", a_trial_day_runs_end_to_end_through_the_verify_worker),
        ("witnessed_runs_on_lossy_links_at_any_frame_rate", witnessed_runs_on_lossy_links_at_any_frame_rate),
        ("a_whole_session_over_a_lossy_link", a_whole_session_over_a_lossy_link),
    ];
    let (mut passed, mut failed) = (0, 0);
    for (name, f) in cases {
        if !filter.is_empty() && !filter.iter().any(|w| name.contains(w.as_str())) {
            continue;
        }
        let t = Instant::now();
        let ok = std::panic::catch_unwind(f).is_ok();
        println!("test {name} ... {} ({:.1} s)", if ok { "ok" } else { "FAILED" }, t.elapsed().as_secs_f32());
        if ok { passed += 1 } else { failed += 1 }
    }
    println!(
        "\ntest result: {}. {passed} passed; {failed} failed; 0 ignored",
        if failed == 0 { "ok" } else { "FAILED" }
    );
    std::process::exit(if failed == 0 { 0 } else { 101 });
}
