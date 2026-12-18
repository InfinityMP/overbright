//! The snapshot gate (docs/developing/state-file.md "The snapshot gate", `scripts/checks/snapshot.sh`): a world state
//! file restored in a NEW process continues the run bit for bit. For every flow of the rate gate that runs a world
//! and every display schedule of it (30, 60, 120, 200 fps and a jittered one), one process runs the world by drawn
//! frames, writes the state file and runs on (the uninterrupted run); a second, fresh process builds a world of the
//! same setup, reads the file, restores it and runs on with the same frames. Every tick's hash after the write (the
//! world's state hash and a hash of every field of its snapshot) and the whole state at the end must be equal, bit
//! for bit, the collision stamps too (each world's own counters).
//!
//! The test re-runs its own test binary for each run (`OB_SNAPSHOT_GATE_RUN`), so each world lives in a process of
//! its own, as on another PC. It is ignored by `cargo test`; the gate runs it (`--ignored`).
use crate::replay::state_file::StateFile;
use crate::setup_tests::{data, world_hash};
use crate::state_tests::{Kind, build, differ};
use crate::world_loop::LoopInput;
use crate::{World, testkit};
use ob_core::frame_clock::TickClock;
use std::path::{Path, PathBuf};
use std::process::Command;

/// This test's path in the test binary (for the runs it starts).
const NAME: &str = "restore_tests::a_state_file_restores_in_a_new_process_bit_for_bit";

/// A flow of the gate: a rate gate flow's world, how long it runs before the state is written, and its input.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Flow {
    /// The rate gate's flow it stands for (`perf.sh rate`, RATE_FLOWS), or `drift`.
    pub(crate) name: &'static str,
    pub(crate) kind: Kind,
    /// Seconds of drawn frames before the state is written; None: until the race has ended, and a second more.
    pub(crate) write_after: Option<u64>,
    /// The throttle held (the flows whose player's car has no AI controller).
    pub(crate) throttle: bool,
}

pub(crate) const FLOWS: [Flow; 7] = [
    // The first race: a sprint with three rivals, the player's car on the AI racer controller.
    Flow { name: "firstrace", kind: Kind::Finished, write_after: Some(12), throttle: false },
    // The drag race: the player's DragCarController.
    Flow { name: "firstdrag", kind: Kind::Drag, write_after: Some(8), throttle: true },
    // After the race: the sprint run to its end, the results standing.
    Flow { name: "postrace", kind: Kind::Finished, write_after: None, throttle: false },
    // The racing bench: a city sprint with rivals, traffic and the replay's recording.
    Flow { name: "racing", kind: Kind::Traffic, write_after: Some(12), throttle: false },
    // The explore bench: free roam.
    Flow { name: "explore", kind: Kind::Roam, write_after: Some(8), throttle: true },
    // The outrun: career free roam with its traffic and encounter racers, an outrun running against one of them.
    Flow { name: "outrun", kind: Kind::Outrun, write_after: Some(4), throttle: true },
    // Not a rate gate flow: the drift race (its style and drift managers, the drift board).
    Flow { name: "drift", kind: Kind::Drift, write_after: Some(12), throttle: false },
];

/// The rate gate's flows with no world state of their own, and why.
pub(crate) const NO_WORLD: [(&str, &str); 4] = [
    ("menus", "the front end, no world"),
    ("garage", "the front end, no world"),
    ("scenes", "a scene running has no snapshot"),
    ("replay", "a replay being watched has no snapshot; the recording is in racing's state"),
];

/// Display schedules (the rate gate's RATES and a jittered one).
pub(crate) const SCHEDS: [&str; 5] = ["30", "60", "120", "200", "jitter:7"];

/// Seconds the runs go on after the write.
pub(crate) const ON_SECS: u64 = 4;

/// A schedule's drawn frames (ns), from the run's first frame: `<hz>` exactly 1/hz s each; `jitter:<seed>` 4–40 ms
/// (xorshift from the seed) and a 120 ms stall every 4–6 s, as the rate gate's jittered schedule.
pub(crate) struct Frames {
    pub(crate) hz: Option<u64>,
    x: u64,
    stall_in: u64,
}

impl Frames {
    pub(crate) fn new(sched: &str) -> Frames {
        match sched.strip_prefix("jitter:") {
            Some(seed) => {
                let mut f = Frames { hz: None, x: seed.parse::<u64>().unwrap().max(1), stall_in: 0 };
                f.stall_in = f.stall_gap();
                f
            }
            None => Frames { hz: Some(sched.parse().unwrap()), x: 0, stall_in: 0 },
        }
    }

    fn next_x(&mut self) -> u64 {
        self.x ^= self.x << 13;
        self.x ^= self.x >> 7;
        self.x ^= self.x << 17;
        self.x
    }

    fn stall_gap(&mut self) -> u64 {
        4_000 + self.next_x() % 2_001
    }

    /// The next frame's length.
    pub(crate) fn next(&mut self) -> u64 {
        if let Some(hz) = self.hz {
            return 1_000_000_000 / hz;
        }
        let ms = 4 + self.next_x() % 37;
        if ms >= self.stall_in {
            self.stall_in = self.stall_gap();
            return 120_000_000;
        }
        self.stall_in -= ms;
        ms * 1_000_000
    }

    /// The first frames' lengths over a run of `secs` seconds (at least one frame).
    pub(crate) fn frames_of(&mut self, secs: u64) -> Vec<u64> {
        let mut out = Vec::new();
        let mut t = 0;
        while t < secs * 1_000_000_000 {
            let ns = self.next();
            t += ns;
            out.push(ns);
        }
        out
    }
}

/// The flow's input.
pub(crate) fn input(flow: &Flow) -> LoopInput {
    LoopInput { held: if flow.throttle { 1 << ob_sim::pad::act::THROTTLE } else { 0 }, ..Default::default() }
}

/// A tick's line: its number after the write, the world's state hash, the root hash (`crate::state_hash`, the run
/// file's) and a hash of every field of its snapshot.
fn tick_line(n: usize, w: &World) -> String {
    let snap = w.snapshot().expect("a world with no scene has a snapshot");
    let bytes = postcard::to_stdvec(&snap).expect("the snapshot encodes");
    format!("{n}\t{:016x}\t{:016x}\t{:016x}\n", world_hash(w), w.root_hash(), xxhash_rust::xxh3::xxh3_64(&bytes))
}

/// `frames` drawn frames from `w` on `clock`, each tick's line into `out`.
fn run_on(w: &mut World, clock: &mut TickClock, frames: &mut Frames, n: usize, input: &LoopInput, out: &mut String) {
    let mut ticks = 0;
    for _ in 0..n {
        w.advance_frame_each(clock, frames.next(), input, |w| {
            ticks += 1;
            out.push_str(&tick_line(ticks, w));
        });
    }
}

/// The files of a run (`flow` at `sched`) in the gate's folder.
fn file(dir: &Path, flow: &str, sched: &str, what: &str) -> PathBuf {
    dir.join(format!("{flow}-{}.{what}", sched.replace(':', "-")))
}

/// One run in this process (`OB_SNAPSHOT_GATE_RUN` = `straight` or `restore`, of flow `OB_SNAPSHOT_GATE_FLOW` at
/// schedule `OB_SNAPSHOT_GATE_SCHED`, files in `OB_SNAPSHOT_GATE_DIR`).
fn child(role: &str) {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is set for the gate's runs"));
    let (name, sched, dir) =
        (var("OB_SNAPSHOT_GATE_FLOW"), var("OB_SNAPSHOT_GATE_SCHED"), PathBuf::from(var("OB_SNAPSHOT_GATE_DIR")));
    let flow = *FLOWS.iter().find(|f| f.name == name).expect("a flow of the gate");
    let d = data();
    let input = input(&flow);
    let mut frames = Frames::new(&sched);
    let mut out = String::new();
    let (mut w, mut clock) = match role {
        "straight" => {
            let mut w = build(&d, flow.kind);
            let mut clock = TickClock::default();
            let mut n = 0usize;
            match flow.write_after {
                Some(secs) => {
                    for ns in frames.frames_of(secs) {
                        w.advance_frame(&mut clock, ns, &input);
                        n += 1;
                    }
                }
                None => {
                    let mut end = None;
                    while end.is_none_or(|e| n < e) {
                        assert!(n < 400 * 200, "{name}: the race ran to its end");
                        w.advance_frame(&mut clock, frames.next(), &input);
                        n += 1;
                        if end.is_none() && w.outcome.is_some() {
                            end = Some(n + Frames::new(&sched).frames_of(1).len());
                        }
                    }
                }
            }
            StateFile::new(w.snapshot().expect("a snapshot at the write"), Some(clock))
                .write(&file(&dir, &name, &sched, "state"))
                .unwrap();
            std::fs::write(file(&dir, &name, &sched, "frames"), n.to_string()).unwrap();
            std::fs::write(file(&dir, &name, &sched, "root"), format!("{:016x}", w.root_hash())).unwrap();
            (w, clock)
        }
        "restore" => {
            let read = StateFile::read(&file(&dir, &name, &sched, "state")).unwrap();
            let n: usize = std::fs::read_to_string(file(&dir, &name, &sched, "frames")).unwrap().parse().unwrap();
            for _ in 0..n {
                frames.next();
            }
            let mut w = build(&d, flow.kind);
            w.restore(&read.world).unwrap();
            // Every field in place, the collision stamps' counters included, as written.
            let now = postcard::to_stdvec(&w.snapshot().unwrap()).unwrap();
            if now != postcard::to_stdvec(&read.world).unwrap() {
                let (a, b) =
                    (serde_json::to_value(&read.world).unwrap(), serde_json::to_value(w.snapshot().unwrap()).unwrap());
                panic!("{name} {sched}: the restored world does not hold the state as written:\n{}", differ(&a, &b));
            }
            // The root hash read from the restored world is the written world's: the state hash reads nothing the
            // snapshot does not put back.
            let root = std::fs::read_to_string(file(&dir, &name, &sched, "root")).unwrap();
            assert_eq!(format!("{:016x}", w.root_hash()), root, "{name} {sched}: the restored world's root hash");
            (w, read.clock.expect("the run loop's clock"))
        }
        _ => panic!("OB_SNAPSHOT_GATE_RUN is straight or restore"),
    };
    let n = Frames::new(if frames.hz.is_some() { &sched } else { "60" }).frames_of(ON_SECS).len();
    run_on(&mut w, &mut clock, &mut frames, n, &input, &mut out);
    std::fs::write(file(&dir, &name, &sched, &format!("{role}.tsv")), out).unwrap();
    StateFile::new(w.snapshot().unwrap(), Some(clock))
        .write(&file(&dir, &name, &sched, &format!("{role}.end")))
        .unwrap();
}

/// The verdict of one flow at one schedule: None when every tick and the end are equal, else where they part.
fn compare(dir: &Path, flow: &str, sched: &str) -> (usize, Option<String>) {
    let read = |what: &str| std::fs::read_to_string(file(dir, flow, sched, what)).unwrap_or_default();
    let (a, b) = (read("straight.tsv"), read("restore.tsv"));
    let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    if la.is_empty() {
        return (0, Some("no ticks after the write".into()));
    }
    if let Some(i) = la.iter().zip(&lb).position(|(x, y)| x != y) {
        let col = if la[i].split('\t').nth(1) != lb[i].split('\t').nth(1) {
            "the world's state hash"
        } else if la[i].split('\t').nth(2) != lb[i].split('\t').nth(2) {
            "the root hash"
        } else {
            "a snapshot field"
        };
        return (la.len(), Some(format!("tick {} after the write differs ({col})", i + 1)));
    }
    if la.len() != lb.len() {
        return (la.len(), Some(format!("{} / {} ticks", la.len(), lb.len())));
    }
    let end = |role: &str| std::fs::read(file(dir, flow, sched, &format!("{role}.end"))).unwrap_or_default();
    let (ea, eb) = (end("straight"), end("restore"));
    if ea != eb {
        let json = |b: &[u8]| StateFile::from_bytes(b).map(|f| serde_json::to_value(&f).unwrap()).unwrap_or_default();
        return (la.len(), Some(format!("the state at the end differs:\n{}", differ(&json(&ea), &json(&eb)))));
    }
    (la.len(), None)
}

/// A run of this test binary, in a process of its own; its output into `<flow>-<sched>.<role>.log`.
fn spawn(dir: &Path, flow: &str, sched: &str, role: &str) -> Result<(), String> {
    let log = file(dir, flow, sched, &format!("{role}.log"));
    let out = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    let status = Command::new(std::env::current_exe().unwrap())
        .args([NAME, "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        .env("OB_SNAPSHOT_GATE_RUN", role)
        .env("OB_SNAPSHOT_GATE_FLOW", flow)
        .env("OB_SNAPSHOT_GATE_SCHED", sched)
        .env("OB_SNAPSHOT_GATE_DIR", dir)
        .stdout(out.try_clone().map_err(|e| e.to_string())?)
        .stderr(out)
        .status()
        .map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    if !status.success() || !text.contains("test result: ok. 1 passed") {
        // The panic's message (the line after "panicked at"), else the first error line.
        let lines: Vec<&str> = text.lines().collect();
        let why = match lines.iter().position(|l| l.contains("panicked at")) {
            Some(i) => lines[i + 1..].iter().take(3).copied().collect::<Vec<_>>().join(" / "),
            None => lines.iter().find(|l| l.contains("error")).copied().unwrap_or("no test result").to_string(),
        };
        return Err(format!("the {role} run failed ({status}): {why}; {}", log.display()));
    }
    Ok(())
}

#[test]
#[ignore = "the snapshot gate (scripts/checks/snapshot.sh): needs NFSU2_ROOT, runs its own processes"]
fn a_state_file_restores_in_a_new_process_bit_for_bit() {
    testkit::game();
    if let Ok(role) = std::env::var("OB_SNAPSHOT_GATE_RUN") {
        return child(&role);
    }
    let t0 = std::time::Instant::now();
    let dir = std::env::var_os("OB_SNAPSHOT_GATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("ob-snapshot-gate-{}", std::process::id())));
    std::fs::create_dir_all(&dir).unwrap();
    let jobs: usize = std::env::var("OB_SNAPSHOT_GATE_JOBS").ok().and_then(|j| j.parse().ok()).unwrap_or(4).max(1);
    let only = std::env::var("OB_SNAPSHOT_GATE_FLOWS").ok();
    let runs: Vec<(&str, &str)> = FLOWS
        .iter()
        .filter(|f| only.as_deref().is_none_or(|o| o.split_whitespace().any(|x| x == f.name)))
        .flat_map(|f| SCHEDS.iter().map(move |s| (f.name, *s)))
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..jobs.min(runs.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&(flow, sched)) = runs.get(i) else { break };
                    let r = spawn(&dir, flow, sched, "straight")
                        .and_then(|()| spawn(&dir, flow, sched, "restore"))
                        .map(|()| compare(&dir, flow, sched));
                    results.lock().unwrap().push((i, r));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|r| r.0);
    let (mut ticks, mut bad) = (0, Vec::new());
    for (i, r) in results {
        let (flow, sched) = runs[i];
        let bytes = std::fs::metadata(file(&dir, flow, sched, "state")).map_or(0, |m| m.len());
        match r {
            Ok((n, None)) => {
                ticks += n;
                println!("snapshot {flow} {sched}: {n} ticks after the write equal, and the end (state {bytes} bytes)");
            }
            Ok((_, Some(why))) | Err(why) => {
                println!("FAIL: snapshot {flow} {sched}: {why}");
                bad.push(format!("{flow}@{sched}"));
            }
        }
    }
    for (flow, why) in NO_WORLD {
        println!("snapshot {flow}: n/a ({why})");
    }
    let verdict = if bad.is_empty() {
        format!(
            "PASS ({} runs restored in a new process: {} flows x {} schedules, {ticks} ticks hashed, every one equal; n/a: {})",
            runs.len(),
            runs.len() / SCHEDS.len(),
            SCHEDS.len(),
            NO_WORLD.map(|n| n.0).join(" ")
        )
    } else {
        format!("FAIL ({} of {} runs differ: {})", bad.len(), runs.len(), bad.join(" "))
    };
    println!("SNAPSHOT: {verdict}; {} s; files in {}", t0.elapsed().as_secs(), dir.display());
    assert!(bad.is_empty(), "the snapshot gate failed: {}", bad.join(" "));
}
