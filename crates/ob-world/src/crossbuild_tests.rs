//! The cross-build runner (docs/developing/checks.md "Cross-build determinism gate", `scripts/checks/crossbuild.sh`,
//! issue #704): one headless world run in this process, every tick's hashes written to a file. The gate builds this
//! test binary three ways (Linux against glibc, Linux against musl, Windows run under Wine) and compares the files:
//! a run re-simulates on another PC only when every build gives every tick the same hashes.
//!
//! A run is a world flow of the rate gate at one display schedule (the snapshot gate's flows, `restore_tests`: the
//! straight run from the world's start to the end of the snapshot gate's run) or a recorded run (a file of the
//! player's held actions per drawn frame at 60 fps, `scripts/checks/crossbuild-runs/`). One world per process: the
//! collision stamps' counters are process-wide, so a second world in the same process would start from the first
//! one's counters.
//!
//! Each tick's line: its number, the world's state hash (`setup_tests::world_hash`), the root hash (the one state
//! hash, `crate::state_hash`, as run files carry it) and the snapshot's checksum (xxh3 of every field of the world's
//! snapshot, the state file's body; `-` while a start scene holds the world and it has none). The last line: `end`,
//! the root hash and the snapshot's checksum of the state at the end.
use crate::restore_tests::{FLOWS, Frames, ON_SECS, input};
use crate::setup_tests::{data, world_hash};
use crate::state_tests::{Kind, build};
use crate::world_loop::LoopInput;
use crate::{World, testkit};
use ob_core::frame_clock::TickClock;
use std::fmt::Write as _;

/// The snapshot's checksum: xxh3 over its encoding (None while it has no snapshot).
fn snap(w: &World) -> Option<u64> {
    let snap = w.snapshot()?;
    Some(xxhash_rust::xxh3::xxh3_64(&postcard::to_stdvec(&snap).expect("the snapshot encodes")))
}

/// `OB_CROSSBUILD_DUMP=<tick>`: that tick's snapshot as JSON in `<OB_CROSSBUILD_OUT>.<tick>.json`, to find the field
/// where two builds part (crossbuild.py names the tick).
fn dump(tick: usize, w: &World) {
    let Some(at) = std::env::var("OB_CROSSBUILD_DUMP").ok().and_then(|t| t.parse::<usize>().ok()) else { return };
    if at == tick {
        let out = format!("{}.{tick}.json", std::env::var("OB_CROSSBUILD_OUT").unwrap());
        let json = serde_json::to_string_pretty(&w.snapshot()).expect("the snapshot as JSON");
        std::fs::write(&out, json).unwrap_or_else(|e| panic!("{out}: {e}"));
    }
}

fn hex(h: Option<u64>) -> String {
    h.map_or_else(|| "-".into(), |h| format!("{h:016x}"))
}

/// The run's output: a line per tick, `end` at the end.
#[derive(Default)]
struct Out {
    text: String,
    ticks: usize,
}

impl Out {
    fn frame(&mut self, w: &mut World, clock: &mut TickClock, ns: u64, input: &LoopInput) {
        let Out { text, ticks } = self;
        w.advance_frame_each(clock, ns, input, |w| {
            *ticks += 1;
            let _ = writeln!(text, "{}\t{:016x}\t{:016x}\t{}", ticks, world_hash(w), w.root_hash(), hex(snap(w)));
            dump(*ticks, w);
        });
    }

    fn end(mut self, w: &World) -> String {
        let _ = writeln!(self.text, "end\t{:016x}\t{}", w.root_hash(), hex(snap(w)));
        self.text
    }
}

/// A flow of the rate gate at a schedule (`<flow>@<schedule>`): the snapshot gate's straight run, every tick hashed.
fn flow_run(spec: &str) -> String {
    let (name, sched) = spec.split_once('@').expect("a flow run is <flow>@<schedule>");
    let flow = *FLOWS.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("{name}: not a flow of the gate"));
    let d = data();
    let input = input(&flow);
    let mut frames = Frames::new(sched);
    let mut w = build(&d, flow.kind);
    let mut clock = TickClock::default();
    let mut out = Out::default();
    match flow.write_after {
        Some(secs) => {
            for ns in frames.frames_of(secs) {
                out.frame(&mut w, &mut clock, ns, &input);
            }
        }
        None => {
            let (mut n, mut end) = (0usize, None);
            while end.is_none_or(|e| n < e) {
                assert!(n < 400 * 200, "{name}: the race ran to its end");
                out.frame(&mut w, &mut clock, frames.next(), &input);
                n += 1;
                if end.is_none() && w.outcome.is_some() {
                    end = Some(n + Frames::new(sched).frames_of(1).len());
                }
            }
        }
    }
    let on = Frames::new(if frames.hz.is_some() { sched } else { "60" }).frames_of(ON_SECS).len();
    for _ in 0..on {
        out.frame(&mut w, &mut clock, frames.next(), &input);
    }
    out.end(&w)
}

/// A recorded run's world: `roam` (free roam), `drag`, `sprint` (the test track's sprint with three rivals) or
/// `city` (the city sprint with rivals and traffic); the races with the player's own controls (no autopilot).
fn recorded_world(world: &str) -> World {
    let d = data();
    let kind = match world {
        "roam" => Kind::Roam,
        "drag" => Kind::Drag,
        "sprint" => Kind::Finished,
        "city" => Kind::Traffic,
        _ => panic!("{world}: not a recorded run's world (roam, drag, sprint, city)"),
    };
    let mut w = build(&d, kind);
    if let Some(r) = w.race.as_mut() {
        r.autopilot = None;
    }
    w
}

/// A recorded run (`scripts/checks/crossbuild-runs/*.run`): `world <name>`, `frames <n>`, then `<frame> <held>` lines
/// (the actions held from that drawn frame on, a hex bit set of `ob_sim::pad::act`), played at 60 fps.
fn recorded_run(text: &str) -> String {
    let (mut world, mut frames, mut keys) = (None, None, Vec::new());
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let mut w = line.split_whitespace();
        match (w.next(), w.next()) {
            (Some("world"), Some(v)) => world = Some(v.to_string()),
            (Some("frames"), Some(v)) => frames = Some(v.parse::<usize>().expect("frames <n>")),
            (Some(f), Some(h)) => keys.push((
                f.parse::<usize>().expect("<frame> <held>"),
                u64::from_str_radix(h, 16).expect("<held> in hex"),
            )),
            _ => panic!("a recorded run's line: {line}"),
        }
    }
    let (world, frames) = (world.expect("a `world` line"), frames.expect("a `frames` line"));
    let mut w = recorded_world(&world);
    let mut clock = TickClock::default();
    let mut out = Out::default();
    let mut input = LoopInput::default();
    let mut next = keys.iter().peekable();
    let mut sched = Frames::new("60");
    for f in 0..frames {
        while let Some(&&(at, held)) = next.peek() {
            if at > f {
                break;
            }
            input.held = held;
            next.next();
        }
        out.frame(&mut w, &mut clock, sched.next(), &input);
    }
    out.end(&w)
}

#[test]
#[ignore = "the cross-build gate's runner (scripts/checks/crossbuild.sh): needs NFSU2_ROOT, OB_CROSSBUILD_RUN and OB_CROSSBUILD_OUT"]
fn crossbuild_run() {
    testkit::game();
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is set for the gate's runs"));
    let (run, path) = (var("OB_CROSSBUILD_RUN"), var("OB_CROSSBUILD_OUT"));
    let text = match run.strip_prefix("run:") {
        Some(file) => recorded_run(&std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{file}: {e}"))),
        None => flow_run(&run),
    };
    std::fs::write(&path, text).unwrap_or_else(|e| panic!("{path}: {e}"));
    println!("crossbuild run {run}: written");
}
