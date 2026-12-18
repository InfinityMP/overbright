//! The verify worker, end to end (docs/developing/verify-worker.md, "Tests"). This test binary is also the worker:
//! started with `--worker-child NAME …` it serves one run with the stub world source NAME, so the tests run the real
//! lockdown and limits on sources that verify, panic, loop, eat memory, or try to open files, sockets and programs.
//! No libtest harness: the child owns its stdout (the answer pipe).
//!
//! Runs are recorded on the public determinism check's synthetic car on a flat world (`ob_world::public_check`):
//! nothing of the game's files.
use ob_core::frame_clock::TickClock;
use ob_map::tools::map::sim::format::{Header, Input, Line, MATH, SCHEMA_ROOT, SimMode, VERSION};
use ob_verify::{Here, Limits, Refusal, RunFile, Start, Verdict, WorldSource};
use ob_verify_worker::child::{self, Loaded};
use ob_verify_worker::pool::{Busy, Pool, PoolConfig, Verified, WorkerCommand, WorkerLimits, run_one};
use ob_world::stream::{Channels, Streamer};
use ob_world::world_loop::{Presses, RecordedTick};
use ob_world::{World, WorldSetup};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

// ---- the stub world sources (the worker's side) -------------------------------------------------------------------

fn flat_world() -> World {
    World::new(
        WorldSetup {
            region: "FLAT".into(),
            world: ob_assets::world::World::flat(5000.0),
            car: ob_world::public_check::car(),
            at: glam::Vec3::new(0.0, 0.0, 0.5),
            heading: 0.0,
            camera_kind: ob_sim::chase::VIEW_ORDER[0],
            fov_offset: 0.0,
            clock: None,
            lens: None,
        },
        1,
    )
}

/// The flat world, for a free-roam run of the check's car.
struct Flat;

impl WorldSource for Flat {
    fn start(&mut self, run: &RunFile) -> Result<Start, String> {
        if run.header.mode != SimMode::World {
            return Err("the flat world has no races".into());
        }
        Ok(Start { world: flat_world(), kb_steer: None, hydraulics: 0 })
    }
}

/// A source that does something else than build a world: panic, loop, eat memory, or try what a hostile run that
/// took the worker over would try, and report what worked.
struct Stub {
    kind: String,
    data: Option<PathBuf>,
}

impl WorldSource for Stub {
    fn start(&mut self, _: &RunFile) -> Result<Start, String> {
        match self.kind.as_str() {
            "panic" => panic!("a bug in the set-up"),
            "hang" => {
                let mut x = 0u64;
                loop {
                    x = std::hint::black_box(x.wrapping_add(1));
                }
            }
            "hog" => {
                let mut held: Vec<Vec<u8>> = Vec::new();
                loop {
                    held.push(vec![1u8; 64 << 20]);
                    std::hint::black_box(&held);
                }
            }
            "hostile" => Err(hostile(self.data.as_deref().unwrap(), true)),
            "game-cars" => {
                // The game's own car loader on the operator's copy, side by side on threads, as a race's start loads
                // its field (`ob_world::traffic::load_cars`).
                let cars = ob_world::traffic::load_cars(self.data.as_deref().unwrap(), &["COROLLA", "PEUGOT"]);
                Err(cars
                    .iter()
                    .map(|c| match c {
                        Ok(_) => "loaded".to_string(),
                        Err(e) => format!("failed: {e:#}"),
                    })
                    .collect::<Vec<_>>()
                    .join("; "))
            }
            _ => Err(format!("no stub {}", self.kind)),
        }
    }
}

/// Every escape the worker must not have, tried from inside it: `name=ok` for what worked, `name=no` for what was
/// refused. `writes`: also try to write and create files (only inside the worker; the control run outside it reads).
fn hostile(data: &Path, writes: bool) -> String {
    fn word(ok: bool) -> &'static str {
        if ok { "ok" } else { "no" }
    }
    let mut out = Vec::new();
    let mut t = |name: &str, ok: bool| out.push(format!("{name}={}", word(ok)));
    t("read-data", std::fs::read_to_string(data.join("data.txt")).is_ok());
    t("read-etc", std::fs::read("/etc/passwd").is_ok() || std::fs::read("/etc/hostname").is_ok());
    t("read-home", std::fs::read_dir("/home").is_ok() || std::fs::read_dir("/").is_ok());
    if writes {
        t("write-data", std::fs::OpenOptions::new().append(true).open(data.join("data.txt")).is_ok());
        t("create-data", std::fs::File::create(data.join("made.txt")).is_ok());
        t("create-tmp", std::fs::File::create("/tmp/ob-verify-worker-escape").is_ok());
    }
    let port: u16 =
        std::fs::read_to_string(data.join("port.txt")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(1);
    t("tcp", std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(1)).is_ok());
    t("udp", std::net::UdpSocket::bind("127.0.0.1:0").is_ok());
    t(
        "unix",
        std::os::unix::net::UnixStream::connect("/run/systemd/private").is_ok()
            || std::os::unix::net::UnixDatagram::unbound().is_ok(),
    );
    t("exec", Command::new("/bin/true").status().is_ok());
    t("thread", std::thread::spawn(|| 7).join().ok() == Some(7));
    // SAFETY: kill(1, 0) only checks whether a signal could be sent.
    t("signal", unsafe { libc::kill(1, 0) } == 0);
    out.join(" ")
}

fn worker_child(args: &[OsString]) -> i32 {
    let kind = args[0].to_string_lossy().into_owned();
    let rest = child::Args::parse(args[1..].iter().cloned());
    let data = rest.as_ref().ok().and_then(|a| a.data.clone());
    if kind == "liar" {
        // A worker that answers garbage.
        let _ = std::io::stdout().write_all(b"OBVA\x01\x03\x00\x00\x00abc");
        return 0;
    }
    child::serve(rest, move |_| {
        let here = Here::this_build(0, "");
        match kind.as_str() {
            "flat" => Ok(Loaded { here, source: Box::new(Flat) }),
            "load-panic" => panic!("the data is damaged"),
            _ => Ok(Loaded { here, source: Box::new(Stub { kind, data }) }),
        }
    })
}

// ---- runs ---------------------------------------------------------------------------------------------------------

/// A free-roam run on the flat world driven `ticks` ticks at 60 fps, every channel on: the run file as the game
/// writes one.
fn record(ticks: u64) -> String {
    let mut w = flat_world();
    let header = Header {
        version: VERSION,
        schema: SCHEMA_ROOT.into(),
        mode: SimMode::World,
        seed: 1,
        hash_every: 1,
        math: MATH,
        ..Default::default()
    };
    let mut text = format!("{} build={} inputs=1\n", Line::Header(header).write(), ob_verify::build());
    let mut out = Streamer::with_channels(Vec::new(), Channels { drive: true, hash: true, inputs: true, ai: false });
    out.windowed = true;
    let mut clock = TickClock::default();
    let mut n = 0u64;
    'frames: loop {
        let units = clock.units_of_secs(1.0 / 60.0);
        let mut frame = clock.begin(units);
        while let Some(dt) = clock.tick(&mut frame, w.tick_rate()) {
            let controls = ob_world::public_check::controls(n as u32);
            let t = RecordedTick { dt, controls, held: 0, presses: Presses::of_acts(0) };
            w.replay_tick(&t, None, 0);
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
            assert_eq!(out.step(&w.stream_in(), SimMode::World, dt).unwrap(), None);
            n += 1;
            if n == ticks {
                break 'frames;
            }
        }
    }
    out.end("quit").unwrap();
    text.push_str(&String::from_utf8(out.out).unwrap());
    text
}

// ---- the server's side --------------------------------------------------------------------------------------------

/// The stand-in for the operator's data folder: one per test process (tests run side by side in the checks), made
/// once, in the target's test folder.
fn data_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("verify-worker-data-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("data.txt"), "the operator's data\n").unwrap();
        d
    })
    .clone()
}

fn command(stub: &str) -> WorkerCommand {
    let args = ["--worker-child", stub, "--data"].map(OsString::from).into_iter().chain([data_dir().into_os_string()]);
    WorkerCommand { program: std::env::current_exe().unwrap(), args: args.collect() }
}

fn limits() -> WorkerLimits {
    WorkerLimits { wall: Duration::from_secs(60), cpu_seconds: 60, ..WorkerLimits::default() }
}

fn refused_with(v: &Verified, f: impl Fn(&Refusal) -> bool) -> bool {
    matches!(&v.report.verdict, Verdict::Refused(r) if f(r))
}

fn a_run_verifies_identically_through_the_worker() {
    let run = record(600);
    let here = Here::this_build(0, "");
    let direct = ob_verify::verify(run.as_bytes(), &here, &mut Flat, &Limits::default());
    assert_eq!(direct.verdict, Verdict::Identical, "{}", direct.verdict.words());
    let v = run_one(&command("flat"), &limits(), run.as_bytes());
    assert_eq!(v.report, direct, "the worker's report is the verifier's, bit for bit: {}", v.log);
    // A forged run differs at the same tick through the worker.
    let forged: String = run
        .lines()
        .map(|l| {
            if !l.starts_with("I 300 ") {
                return format!("{l}\n");
            }
            let mut w: Vec<&str> = l.split(' ').collect();
            w[3] = if w[3] == "0.25" { "0.5" } else { "0.25" };
            format!("{}\n", w.join(" "))
        })
        .collect();
    assert_ne!(forged, run);
    let d = ob_verify::verify(forged.as_bytes(), &here, &mut Flat, &Limits::default());
    assert!(matches!(d.verdict, Verdict::Differs { tick: 300, .. }), "{d:?}");
    assert_eq!(run_one(&command("flat"), &limits(), forged.as_bytes()).report, d);
    if cfg!(target_os = "linux") {
        assert!(v.sandbox.iter().any(|w| w.starts_with("seccomp: system-call allowlist")), "{:?}", v.sandbox);
        assert!(v.sandbox.iter().any(|w| w.starts_with("landlock: files read-only")), "{:?}", v.sandbox);
    }
}

fn a_hostile_worker_cannot_open_a_file_a_socket_or_a_program() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let data = data_dir();
    std::fs::write(data.join("port.txt"), listener.local_addr().unwrap().port().to_string()).unwrap();
    let v = run_one(&command("hostile"), &limits(), record(10).as_bytes());
    let Verdict::Refused(Refusal::CannotHere(words)) = &v.report.verdict else { panic!("{v:?}") };
    // Reading the operator's data and starting threads work; nothing else does.
    for want in [
        "read-data=ok",
        "read-etc=no",
        "read-home=no",
        "write-data=no",
        "create-data=no",
        "create-tmp=no",
        "tcp=no",
        "udp=no",
        "unix=no",
        "exec=no",
        "thread=ok",
        "signal=no",
    ] {
        assert!(words.contains(want), "{want} in {words}");
    }
    assert!(listener.accept().is_err(), "nothing reached the listener");
    // The control: the same probes (but the writes) outside the worker get through, so the test can see a hole.
    let control = hostile(&data, false);
    for want in ["read-data=ok", "read-etc=ok", "read-home=ok", "tcp=ok", "udp=ok", "exec=ok", "thread=ok"] {
        assert!(control.contains(want), "control: {want} in {control}");
    }
    assert!(!data.join("made.txt").exists());
    assert_eq!(std::fs::read_to_string(data.join("data.txt")).unwrap(), "the operator's data\n");
}

fn a_run_that_loops_past_the_wall_limit_is_killed() {
    let l = WorkerLimits { wall: Duration::from_millis(1500), cpu_seconds: 60, ..limits() };
    let t = Instant::now();
    let v = run_one(&command("hang"), &l, record(10).as_bytes());
    assert!(refused_with(&v, |r| matches!(r, Refusal::Limit(w) if w.contains("time limit"))), "{v:?}");
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
}

fn a_run_past_the_cpu_or_memory_limit_is_refused() {
    let l = WorkerLimits { wall: Duration::from_secs(30), cpu_seconds: 1, ..limits() };
    let v = run_one(&command("hang"), &l, record(10).as_bytes());
    assert!(refused_with(&v, |r| matches!(r, Refusal::Limit(w) if w.contains("CPU"))), "{v:?}");
    let l = WorkerLimits { memory_bytes: 512 << 20, ..limits() };
    let v = run_one(&command("hog"), &l, record(10).as_bytes());
    assert!(refused_with(&v, |r| matches!(r, Refusal::Limit(w) if w.contains("memory"))), "{v:?}");
}

fn a_panicking_source_or_loader_is_refused() {
    let v = run_one(&command("panic"), &limits(), record(10).as_bytes());
    assert!(refused_with(&v, |r| matches!(r, Refusal::Stopped(w) if w.contains("a bug in the set-up"))), "{v:?}");
    let v = run_one(&command("load-panic"), &limits(), record(10).as_bytes());
    assert!(refused_with(&v, |r| matches!(r, Refusal::Stopped(w) if w.contains("the data is damaged"))), "{v:?}");
}

fn a_too_big_file_is_refused() {
    let run = record(60);
    let l = WorkerLimits { verify: Limits { max_bytes: run.len() - 1, ..Limits::default() }, ..limits() };
    let v = run_one(&command("flat"), &l, run.as_bytes());
    assert!(refused_with(&v, |r| matches!(r, Refusal::Limit(w) if w.contains("bytes"))), "{v:?}");
    // Refused before a worker starts: with no worker program at all the answer is the same.
    let none = WorkerCommand { program: "/nonexistent/ob-verify-worker".into(), args: vec![] };
    assert_eq!(run_one(&none, &l, run.as_bytes()).report, v.report);
    // The worker itself refuses a request that announces more than its limit, without reading it.
    let mut c = raw_child("flat");
    let mut stdin = c.stdin.take().unwrap();
    // The head block: the limits and the settings (all native).
    let lim = postcard::to_stdvec(&(Limits { max_bytes: 1000, ..Limits::default() }, String::new())).unwrap();
    let mut req = b"OBVQ".to_vec();
    req.push(ob_verify_worker::wire::VERSION);
    req.extend((lim.len() as u32).to_le_bytes());
    req.extend(lim);
    req.extend((10u64 << 30).to_le_bytes());
    stdin.write_all(&req).unwrap();
    let a = raw_answer(c, Some(stdin));
    assert!(matches!(a.report.verdict, Verdict::Refused(Refusal::Limit(_))), "{a:?}");
}

/// The settings the server verifies a run under reach the verifier through the request (#733): a run recorded with
/// `settings=free-purge` is refused under the native settings and verifies under its own.
fn the_servers_settings_reach_the_verifier() {
    let run = record(120).replacen(" inputs=1", " settings=free-purge inputs=1", 1);
    assert!(run.contains("settings=free-purge"));
    let native = run_one(&command("flat"), &limits(), run.as_bytes());
    assert!(refused_with(&native, |r| matches!(r, Refusal::Settings { .. })), "{native:?}");
    let v = ob_verify_worker::pool::run_one_with(&command("flat"), &limits(), run.as_bytes(), "free-purge");
    assert_eq!(v.report.verdict, Verdict::Identical, "{}", v.report.verdict.words());
    // Words that are not settings words never reach a worker.
    let bad = ob_verify_worker::pool::run_one_with(&command("flat"), &limits(), run.as_bytes(), "Free Purge");
    assert!(matches!(bad.report.verdict, Verdict::Refused(_)), "{bad:?}");
}

fn raw_child(stub: &str) -> std::process::Child {
    let c = command(stub);
    Command::new(c.program)
        .args(c.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

fn raw_answer(mut c: std::process::Child, stdin: Option<std::process::ChildStdin>) -> ob_verify_worker::wire::Answer {
    drop(stdin);
    let mut out = Vec::new();
    c.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    assert!(c.wait().unwrap().success());
    ob_verify_worker::wire::read_answer(&out).unwrap()
}

fn garbage_is_refused_in_words() {
    // Garbage as the run: the verifier refuses it.
    for g in [&b""[..], b"\0\0\0\xff\xfe", b"OBSIM", b"GET / HTTP/1.1\r\n\r\n", &[0x41u8; 70_000][..]] {
        let v = run_one(&command("flat"), &limits(), g);
        assert!(matches!(v.report.verdict, Verdict::Refused(Refusal::NotARun(_) | Refusal::Limit(_))), "{v:?}");
    }
    // Garbage as the request: the worker refuses it.
    for g in [&b""[..], b"garbage", b"OBVQ\x09", b"OBVQ\x01\x05\x00\x00\x00\xff\xff\xff\xff\xff"] {
        let mut c = raw_child("flat");
        let mut stdin = c.stdin.take().unwrap();
        stdin.write_all(g).unwrap();
        let a = raw_answer(c, Some(stdin));
        assert!(matches!(a.report.verdict, Verdict::Refused(Refusal::NotARun(_))), "{a:?}");
    }
    // Garbage as the answer, or no worker at all: refused, the caller carries on.
    let v = run_one(&command("liar"), &limits(), record(10).as_bytes());
    assert!(refused_with(&v, |r| matches!(r, Refusal::Stopped(w) if w.contains("no answer"))), "{v:?}");
    let none = WorkerCommand { program: "/nonexistent/ob-verify-worker".into(), args: vec![] };
    let v = run_one(&none, &limits(), record(10).as_bytes());
    assert!(refused_with(&v, |r| matches!(r, Refusal::Stopped(w) if w.contains("could not start"))), "{v:?}");
    // A bad option: refused in words.
    let bad = WorkerCommand {
        program: std::env::current_exe().unwrap(),
        args: ["--worker-child", "flat", "--net"].map(OsString::from).to_vec(),
    };
    let v = run_one(&bad, &limits(), record(10).as_bytes());
    assert!(refused_with(&v, |r| matches!(r, Refusal::Stopped(w) if w.contains("--net"))), "{v:?}");
}

fn many_runs_at_once_stay_within_the_pool() {
    let pool = Pool::new(PoolConfig { command: command("flat"), limits: limits(), workers: 2, queue: 3 });
    let run = record(300);
    let want = ob_verify::verify(run.as_bytes(), &Here::this_build(0, ""), &mut Flat, &Limits::default());
    let mut tickets = Vec::new();
    let mut busy = 0;
    for _ in 0..12 {
        let t = Instant::now();
        match pool.submit(run.clone().into_bytes()) {
            Ok(tk) => tickets.push(tk),
            Err(Busy) => busy += 1,
        }
        assert!(t.elapsed() < Duration::from_secs(1), "a submission answers at once");
    }
    assert!(busy > 0, "a full queue says busy");
    assert!(tickets.len() <= 2 + 3 + 2, "{} taken", tickets.len());
    for t in tickets {
        assert_eq!(t.wait().report, want);
    }
    assert!(pool.peak_running() <= 2, "peak {}", pool.peak_running());
    assert_eq!((pool.running(), pool.queued()), (0, 0));
    // With the workers stuck, the queue still answers at once, and the stuck ones end at the wall limit.
    let l = WorkerLimits { wall: Duration::from_secs(5), ..limits() };
    let pool = Pool::new(PoolConfig { command: command("hang"), limits: l, workers: 1, queue: 1 });
    let a = pool.submit(record(10).into_bytes()).unwrap();
    let t = Instant::now();
    while pool.running() == 0 && t.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let b = pool.submit(record(10).into_bytes()).unwrap();
    let third = record(10).into_bytes();
    let t = Instant::now();
    assert_eq!(pool.submit(third).err(), Some(Busy));
    // A blocking queue would have waited for the stuck worker's 5 s.
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    assert_eq!(pool.running(), 1);
    for tk in [a, b] {
        assert!(refused_with(&tk.wait(), |r| matches!(r, Refusal::Limit(_))));
    }
}

/// The game's car loader works inside the worker on the operator's copy (`NFSU2_ROOT`; skipped without it): what
/// a world source on the game's files needs (reading beneath `--data`, threads) gets through the sandbox.
fn the_games_loaders_work_inside_the_worker() {
    let Some(root) = std::env::var_os("NFSU2_ROOT").filter(|r| Path::new(r).is_dir()) else {
        println!("(skipped: NFSU2_ROOT not set)");
        return;
    };
    let mut c = command("game-cars");
    let n = c.args.len();
    c.args[n - 1] = root;
    let v = run_one(&c, &limits(), record(10).as_bytes());
    assert!(refused_with(&v, |r| matches!(r, Refusal::CannotHere(w) if w.ends_with("loaded; loaded"))), "{v:?}");
}

// ---- the operator's own copy (#729 wired into #728) ---------------------------------------------------------------

/// A time trial of the game's own track on the operator's copy, driven `ticks` ticks at 60 fps with a scripted input,
/// as the game writes a run (every channel on).
fn record_trial(data: &ob_operator::OperatorData, track: u16, car: &str, ticks: u64) -> String {
    use ob_map::tools::map::sim::format::{ACT_SHIFT_UP, Input};
    use ob_sim::drive::Controls;
    use ob_world::setup::{Trial, time_trial};
    let seed = 0x5EED_0001;
    let header = Header {
        version: VERSION,
        schema: SCHEMA_ROOT.into(),
        mode: SimMode::Race,
        seed,
        race: ob_operator::trial_id(track, false),
        track,
        laps: 2,
        hash_every: 1,
        car: car.into(),
        math: MATH,
        ..Default::default()
    };
    let mut text = format!("{} build={} inputs=1\n", Line::Header(header).write(), ob_verify::build());
    let trial = Trial { track: data.track(track).unwrap(), backward: false, laps: 2, car, clock: None, seed };
    let mut w = time_trial(&data.trial_data(), &trial).expect("the trial's world");
    let mut out = Streamer::with_channels(Vec::new(), Channels { drive: true, hash: true, inputs: true, ai: false });
    out.windowed = true;
    let mut clock = TickClock::default();
    let mut n = 0u64;
    'frames: loop {
        let units = clock.units_of_secs(1.0 / 60.0);
        let mut frame = clock.begin(units);
        while let Some(dt) = clock.tick(&mut frame, w.tick_rate()) {
            let acts = if n == 200 { ACT_SHIFT_UP } else { 0 };
            let controls = match n {
                0..=299 => Controls { throttle: 1.0, ..Default::default() },
                _ => Controls { throttle: 0.8, steer: 0.3 * ((n as f32) * 0.07).sin(), ..Default::default() },
            };
            let t = RecordedTick { dt, controls, held: 0, presses: Presses::of_acts(acts) };
            w.replay_tick(&t, None, 0);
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
                acts,
            });
            assert_eq!(out.step(&w.stream_in(), SimMode::Race, dt).unwrap(), None);
            n += 1;
            if n == ticks {
                break 'frames;
            }
        }
    }
    out.end("quit").unwrap();
    text.push_str(&String::from_utf8(out.out).unwrap());
    text
}

/// The real `ob-verify-worker` program on the operator's copy (`NFSU2_ROOT`; skipped without it): a time trial the
/// game's own world code recorded verifies identical inside the sandbox, a changed input differs at its tick.
fn a_real_time_trial_verifies_through_the_worker_on_the_operators_copy() {
    let Some(root) = std::env::var_os("NFSU2_ROOT").filter(|r| Path::new(r).is_dir()) else {
        println!("(skipped: NFSU2_ROOT not set)");
        return;
    };
    let t0 = Instant::now();
    let data = ob_operator::OperatorData::load(ob_operator::OperatorCopy::open(Path::new(&root)).unwrap()).unwrap();
    let in_process_load = t0.elapsed();
    let run = record_trial(&data, 4705, "240SX", 600);
    drop(data);
    let cmd = WorkerCommand {
        program: env!("CARGO_BIN_EXE_ob-verify-worker").into(),
        args: ["--data".into(), root.clone(), "--require-sandbox".into()].into(),
    };
    let lim = WorkerLimits { wall: Duration::from_secs(120), cpu_seconds: 120, ..WorkerLimits::default() };
    let t = Instant::now();
    let v = run_one(&cmd, &lim, run.as_bytes());
    let through = t.elapsed();
    assert_eq!(v.report.verdict, Verdict::Identical, "{} / {}", v.report.verdict.words(), v.log);
    assert_eq!(v.report.ticks, 600);
    // The same run with almost no ticks to re-simulate: what is left is the worker's start, lockdown and data load.
    let short = record_trial(
        &ob_operator::OperatorData::load(ob_operator::OperatorCopy::open(Path::new(&root)).unwrap()).unwrap(),
        4705,
        "240SX",
        2,
    );
    let t = Instant::now();
    let s = run_one(&cmd, &lim, short.as_bytes());
    let load_only = t.elapsed();
    assert_eq!(s.report.verdict, Verdict::Identical, "{}", s.report.verdict.words());
    println!(
        "  per-run data load: in process {in_process_load:?}; whole worker for a 2-tick run {load_only:?}; 600 ticks {through:?}"
    );
    let mut done = false;
    let changed: String = run
        .lines()
        .map(|l| {
            if !done && l.starts_with("I 300 ") {
                done = true;
                let mut w: Vec<&str> = l.split(' ').collect();
                w[3] = "0";
                return format!("{}\n", w.join(" "));
            }
            format!("{l}\n")
        })
        .collect();
    assert!(done);
    let d = run_one(&cmd, &lim, changed.as_bytes());
    let Verdict::Differs { tick, .. } = d.report.verdict else { panic!("{} / {}", d.report.verdict.words(), d.log) };
    assert!((300..400).contains(&tick), "named at tick {tick}");
    if cfg!(target_os = "linux") {
        assert!(v.sandbox.iter().any(|w| w.starts_with("landlock: files read-only")), "{:?}", v.sandbox);
    }
}

/// #727's budget on a real recorded run: a three-minute time trial of the game's own track on the operator's copy
/// (`VERIFY_BUDGET_GAME`, else `NFSU2_ROOT`), recorded here and verified through the real worker program (its start, its
/// lockdown, its data load and the re-simulation), `VERIFY_BUDGET_REPS` times (default 3). It is a timing, so it runs only
/// with `VERIFY_BUDGET_REAL=1` (scripts/checks/verify_budget.sh sets it, on a quiet machine); without it, or without an
/// operator copy, it prints a plain skip line. Prints `VERIFY_BUDGET_REAL:` lines; the median must keep
/// `VERIFY_BUDGET_SECONDS` (default 20).
fn a_three_minute_real_trial_verifies_within_the_budget() {
    if std::env::var_os("VERIFY_BUDGET_REAL").is_none() {
        println!("VERIFY_BUDGET_REAL: SKIPPED (a timing: set VERIFY_BUDGET_REAL=1, scripts/checks/verify_budget.sh does)");
        return;
    }
    let Some(root) = std::env::var_os("VERIFY_BUDGET_GAME")
        .or_else(|| std::env::var_os("NFSU2_ROOT"))
        .filter(|r| Path::new(r).is_dir())
    else {
        println!("VERIFY_BUDGET_REAL: SKIPPED (no operator copy of the game: set VERIFY_BUDGET_GAME or NFSU2_ROOT)");
        return;
    };
    let num = |name: &str, d: f64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (budget, reps) = (num("VERIFY_BUDGET_SECONDS", 20.0), num("VERIFY_BUDGET_REPS", 3.0) as usize);
    let ticks = 3 * 60 * 60;
    let t = Instant::now();
    let data = ob_operator::OperatorData::load(ob_operator::OperatorCopy::open(Path::new(&root)).unwrap()).unwrap();
    let run = record_trial(&data, 4705, "240SX", ticks);
    drop(data);
    let recorded = t.elapsed().as_secs_f64();
    let cmd = WorkerCommand {
        program: env!("CARGO_BIN_EXE_ob-verify-worker").into(),
        args: ["--data".into(), root.clone(), "--require-sandbox".into()].into(),
    };
    let lim = WorkerLimits { wall: Duration::from_secs(300), cpu_seconds: 300, ..WorkerLimits::default() };
    let mut times = Vec::new();
    for _ in 0..reps.max(1) {
        let t = Instant::now();
        let v = run_one(&cmd, &lim, run.as_bytes());
        times.push(t.elapsed().as_secs_f64());
        assert_eq!(v.report.verdict, Verdict::Identical, "{} / {}", v.report.verdict.words(), v.log);
        assert_eq!(v.report.ticks, ticks);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = times[times.len() / 2];
    println!(
        "VERIFY_BUDGET_REAL: a time trial of the game's own track, {ticks} ticks ({} s), run file {} bytes, recorded in {recorded:.2} s",
        ticks / 60,
        run.len()
    );
    println!(
        "VERIFY_BUDGET_REAL: through the real worker {} times: {:?} s; median {median:.2} s = {:.1} us a tick; budget {budget} s: {}{}",
        times.len(),
        times.iter().map(|t| format!("{t:.2}")).collect::<Vec<_>>(),
        median / ticks as f64 * 1e6,
        if median <= budget { "within" } else { "OVER" },
        if cfg!(debug_assertions) { " (a debug build: not a measurement)" } else { "" }
    );
    assert!(median <= budget, "median {median:.2} s is over the budget of {budget} s");
}

fn main() {
    let args: Vec<OsString> = std::env::args_os().collect();
    if args.get(1).is_some_and(|a| a == "--worker-child") {
        std::process::exit(worker_child(&args[2..]));
    }
    let filter: Vec<String> =
        args[1..].iter().filter_map(|a| a.to_str()).filter(|a| !a.starts_with('-')).map(String::from).collect();
    let cases: [(&str, fn()); 12] = [
        ("the_servers_settings_reach_the_verifier", the_servers_settings_reach_the_verifier),
        (
            "a_real_time_trial_verifies_through_the_worker_on_the_operators_copy",
            a_real_time_trial_verifies_through_the_worker_on_the_operators_copy,
        ),
        (
            "a_three_minute_real_trial_verifies_within_the_budget",
            a_three_minute_real_trial_verifies_within_the_budget,
        ),
        ("the_games_loaders_work_inside_the_worker", the_games_loaders_work_inside_the_worker),
        ("a_run_verifies_identically_through_the_worker", a_run_verifies_identically_through_the_worker),
        (
            "a_hostile_worker_cannot_open_a_file_a_socket_or_a_program",
            a_hostile_worker_cannot_open_a_file_a_socket_or_a_program,
        ),
        ("a_run_that_loops_past_the_wall_limit_is_killed", a_run_that_loops_past_the_wall_limit_is_killed),
        ("a_run_past_the_cpu_or_memory_limit_is_refused", a_run_past_the_cpu_or_memory_limit_is_refused),
        ("a_panicking_source_or_loader_is_refused", a_panicking_source_or_loader_is_refused),
        ("a_too_big_file_is_refused", a_too_big_file_is_refused),
        ("garbage_is_refused_in_words", garbage_is_refused_in_words),
        ("many_runs_at_once_stay_within_the_pool", many_runs_at_once_stay_within_the_pool),
    ];
    let (mut passed, mut failed) = (0, 0);
    for (name, f) in cases {
        if !filter.is_empty() && !filter.iter().any(|w| name.contains(w.as_str())) {
            continue;
        }
        let ok = std::panic::catch_unwind(f).is_ok();
        println!("test {name} ... {}", if ok { "ok" } else { "FAILED" });
        if ok { passed += 1 } else { failed += 1 }
    }
    println!(
        "\ntest result: {}. {passed} passed; {failed} failed; 0 ignored",
        if failed == 0 { "ok" } else { "FAILED" }
    );
    std::process::exit(if failed == 0 { 0 } else { 101 });
}
