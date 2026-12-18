//! The verifier on runs recorded on the world alone, on the public determinism check's synthetic car and flat world
//! (`ob_world::public_check`: nothing of the game's files): a recorded run verifies at any display rate; one changed
//! input, a forged pose or a forged tick length is caught at its tick; a run that needs another build, math, data or
//! settings is refused, one without inputs is a ghost only; damaged files are refused fast and never panic; every
//! limit holds. The game's own recorded races are verified in the game's tests (`enh::verify`).
use super::*;
use ob_core::frame_clock::{RACE, TickClock};
use ob_map::tools::map::sim::format::{Header, Line, MATH, SCHEMA_ROOT, SimMode, VERSION};
use ob_sim::drive::Controls;
use ob_world::stream::{Channels, Streamer};
use ob_world::world_loop::{Presses, RecordedTick};
use ob_world::{World, WorldSetup};

/// The flat world with the check's car at its start.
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

/// The world source of these tests: the flat world, for a free-roam run of the check's car.
struct Flat;

impl WorldSource for Flat {
    fn start(&mut self, run: &RunFile) -> Result<Start, String> {
        if run.header.mode != SimMode::World {
            return Err("the flat world has no races".into());
        }
        Ok(Start { world: flat_world(), kb_steer: None, hydraulics: 0 })
    }
}

/// A source that panics (a bug in the world's set-up).
struct Panics;

impl WorldSource for Panics {
    fn start(&mut self, _: &RunFile) -> Result<Start, String> {
        panic!("a bug in the set-up")
    }
}

/// The player's controls at tick `t`: the check's script, a shift up at tick 200 and a camera press at tick 300.
fn tick_input(t: u64) -> (Controls, u8) {
    let acts = match t {
        200 => ob_map::tools::map::sim::format::ACT_SHIFT_UP,
        300 => ob_map::tools::map::sim::format::ACT_CAMERA,
        _ => 0,
    };
    (ob_world::public_check::controls(t as u32), acts)
}

/// A free-roam run on the flat world driven `ticks` ticks, its frames drawn at `fps` (the tick clock cuts them into
/// ticks), every channel on, the header with this build's portable keys: the run file as the game writes one.
fn record(ticks: u64, fps: u32) -> String {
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
    let mut text = format!("{} build={} inputs=1\n", Line::Header(header).write(), build());
    let mut out = Streamer::with_channels(Vec::new(), Channels { drive: true, hash: true, inputs: true, ai: false });
    out.windowed = true;
    let mut clock = TickClock::default();
    let mut n = 0u64;
    'frames: loop {
        let units = clock.units_of_secs(1.0 / fps as f32);
        let mut frame = clock.begin(units);
        while let Some(dt) = clock.tick(&mut frame, w.tick_rate()) {
            let (controls, acts) = tick_input(n);
            let t = RecordedTick { dt, controls, held: 0, presses: Presses::of_acts(acts) };
            w.replay_tick(&t, None, 0);
            out.input = Some(ob_map::tools::map::sim::format::Input {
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
            assert_eq!(out.step(&w.stream_in(), SimMode::World, dt).unwrap(), None);
            n += 1;
            if n == ticks {
                break 'frames;
            }
        }
    }
    let _ = RACE;
    out.end("quit").unwrap();
    text.push_str(&String::from_utf8(out.out).unwrap());
    text
}

fn here() -> Here {
    Here::this_build(0, "")
}

fn check(text: &str) -> Report {
    verify(text.as_bytes(), &here(), &mut Flat, &Limits::default())
}

/// The line of `text` that starts with `prefix`, changed by `f`.
fn change(text: &str, prefix: &str, f: impl Fn(&str) -> String) -> String {
    let mut done = false;
    let out: Vec<String> = text
        .lines()
        .map(|l| {
            if !done && l.starts_with(prefix) {
                done = true;
                f(l)
            } else {
                l.to_string()
            }
        })
        .collect();
    assert!(done, "no line starts with `{prefix}`");
    out.join("\n") + "\n"
}

#[test]
fn a_recorded_run_verifies_identical_with_its_result_and_root() {
    let run = record(600, 60);
    let r = check(&run);
    assert_eq!(r.verdict, Verdict::Identical, "{}", r.verdict.words());
    assert_eq!(r.ticks, 600);
    assert!(r.root.is_some() && r.outcome.as_ref().is_some_and(|o| !o.finished), "{r:?}");
}

#[test]
fn the_same_run_at_any_display_rate_is_the_same_file_and_verifies() {
    let at60 = record(400, 60);
    for fps in [30, 120, 200, 144] {
        let run = record(400, fps);
        assert_eq!(run, at60, "the run recorded at {fps} fps is the 60 fps run");
        assert!(check(&run).verdict.is_identical());
    }
}

#[test]
fn one_changed_input_is_caught_at_its_tick() {
    let run = record(600, 60);
    let tampered = change(&run, "I 250 ", |l| {
        let mut w: Vec<String> = l.split(' ').map(str::to_string).collect();
        // The steering (I tick dt throttle brake handbrake steer ...).
        w[6] = if w[6] == "0.5" { "0.25".into() } else { "0.5".into() };
        w.join(" ")
    });
    let r = check(&tampered);
    let Verdict::Differs { tick, what } = &r.verdict else { panic!("{r:?}") };
    assert_eq!(*tick, 250, "{what}");
    assert!(what.contains("car 0") || what.contains("state hash"), "{what}");
    eprintln!("{}", r.verdict.words());
}

#[test]
fn a_forged_pose_or_tick_length_is_caught_at_its_tick() {
    let run = record(600, 60);
    // The car's x at tick 420 moved one metre on.
    let forged = change(&run, "F 420 ", |l| {
        let mut w: Vec<String> = l.split(' ').map(str::to_string).collect();
        // F tick time id kind x ...
        let x: f32 = w[5].parse().unwrap();
        w[5] = format!("{:.3}", x + 1.0);
        w.join(" ")
    });
    let r = check(&forged);
    assert!(
        matches!(&r.verdict, Verdict::Differs { tick: 420, what } if what.contains("car 0's position")),
        "{}",
        r.verdict.words()
    );
    // A longer tick (a slowed-down clock) at tick 100.
    let slow = change(&run, "I 100 ", |l| {
        let mut w: Vec<String> = l.split(' ').map(str::to_string).collect();
        w[2] = format!("{}", 31.0f32 * (1.0 / 1800.0) + 0.001);
        w.join(" ")
    });
    let r = check(&slow);
    assert!(
        matches!(&r.verdict, Verdict::Differs { tick: 100, what } if what.contains("tick's length")),
        "{}",
        r.verdict.words()
    );
    // The claimed state hash changed.
    let hash = change(&run, "H 77 ", |l| {
        let mut w: Vec<String> = l.split(' ').map(str::to_string).collect();
        w[2] = "0123456789abcdef".into();
        w.join(" ")
    });
    assert!(matches!(check(&hash).verdict, Verdict::Differs { tick: 77, .. }));
    // A finish the re-simulation never reached, with a result row, is caught after the last tick.
    let row = Line::Result(ob_map::tools::map::sim::format::ResultRow {
        car: 0,
        place: 1,
        time: Some(9.5),
        best: None,
        laps: Vec::new(),
    })
    .write();
    let claimed = run.lines().filter(|l| !l.starts_with("END")).collect::<Vec<_>>().join("\n")
        + &format!("\n{row}\nEND finish\n");
    let r = check(&claimed);
    assert!(
        matches!(&r.verdict, Verdict::Differs { tick: 599, what } if what.contains("R 0 1")),
        "{}",
        r.verdict.words()
    );
}

#[test]
fn a_run_for_another_build_math_data_or_settings_is_refused_in_words() {
    let run = record(120, 60);
    let other = run.replacen(&format!("build={}", build()), "build=0.1.0", 1);
    let r = check(&other);
    assert_eq!(r.verdict, Verdict::Refused(Refusal::Build { run: "0.1.0".into() }));
    assert!(r.verdict.words().contains("0.1.0"));
    let data = run.replacen(" inputs=1", " data=00000000000000ab inputs=1", 1);
    assert_eq!(check(&data).verdict, Verdict::Refused(Refusal::Data));
    let settings = run.replacen(" inputs=1", " settings=free-purge inputs=1", 1);
    let r = check(&settings);
    assert!(
        r.verdict.words().contains("free-purge") && r.verdict.words().contains("all native"),
        "{}",
        r.verdict.words()
    );
    let math = run.replacen(" math=1", " math=2", 1);
    assert_eq!(check(&math).verdict, Verdict::Refused(Refusal::Math { run: 2 }));
    // The same run with the same data verifies with that data here.
    let here_data = Here::this_build(0xab, "");
    assert!(verify(data.as_bytes(), &here_data, &mut Flat, &Limits::default()).verdict.is_identical());
}

#[test]
fn a_run_without_inputs_or_from_an_earlier_release_is_ghost_only() {
    let run = record(120, 60);
    let no_keys = run.replacen(" inputs=1", "", 1);
    assert_eq!(check(&no_keys).verdict, Verdict::GhostOnly(GhostOnly::NoInputs));
    let earlier = run.replacen(&format!(" build={}", build()), "", 1);
    assert_eq!(check(&earlier).verdict, Verdict::GhostOnly(GhostOnly::EarlierRelease));
    let no_math = run.replacen(" math=1", "", 1);
    assert_eq!(check(&no_math).verdict, Verdict::GhostOnly(GhostOnly::EarlierRelease));
    assert!(check(&no_keys).verdict.words().contains("ghost only"));
}

#[test]
fn a_run_with_sound_verifies_and_one_the_source_cannot_start_is_refused() {
    let run = record(60, 60);
    // Sound's draws reach nothing a run compares: a run recorded with sound is re-simulated as any other.
    let sound = run.replacen(" inputs=1", " sound=1 inputs=1", 1);
    assert_eq!(check(&sound).verdict, Verdict::Identical);
    let race = run.replacen(" mode=world", " mode=race", 1);
    assert!(matches!(check(&race).verdict, Verdict::Refused(Refusal::CannotHere(w)) if w.contains("no races")));
    let r = verify(run.as_bytes(), &here(), &mut Panics, &Limits::default());
    assert!(matches!(&r.verdict, Verdict::Refused(Refusal::Stopped(w)) if w.contains("a bug")), "{r:?}");
}

#[test]
fn an_input_the_game_does_not_make_is_refused_at_its_tick() {
    let run = record(120, 60);
    for (word, value) in [(3, "1.5"), (6, "-2"), (2, "NaN"), (2, "0"), (2, "1")] {
        let bad = change(&run, "I 40 ", |l| {
            let mut w: Vec<String> = l.split(' ').map(str::to_string).collect();
            w[word] = value.into();
            w.join(" ")
        });
        let r = check(&bad);
        assert!(matches!(&r.verdict, Verdict::Refused(Refusal::Input { tick: 40, .. })), "{word}={value}: {r:?}");
    }
}

#[test]
fn every_limit_is_enforced() {
    let run = record(300, 60);
    let limited = |l: Limits| verify(run.as_bytes(), &here(), &mut Flat, &l).verdict;
    let d = Limits::default();
    let is_limit = |v: Verdict| matches!(v, Verdict::Refused(Refusal::Limit(_)));
    assert!(is_limit(limited(Limits { max_bytes: run.len() - 1, ..d })));
    assert!(is_limit(limited(Limits { max_line: 40, ..d })));
    assert!(is_limit(limited(Limits { max_lines: 100, ..d })));
    assert!(is_limit(limited(Limits { max_ticks: 299, ..d })));
    assert!(is_limit(limited(Limits { max_seconds: Some(0.0), ..d })));
    assert!(limited(Limits { max_ticks: 300, max_bytes: run.len(), ..d }).is_identical());
}

/// A small deterministic generator for the damaged files.
struct Xs(u64);

impl Xs {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// The run cut, garbled and inflated in many ways (the fuzz seeds of `fuzz/targets.rs`'s `run_verify` as well): every
/// verdict comes back, none panics, and a file that is not a complete run is refused without being re-simulated.
#[test]
fn damaged_files_are_refused_fast_and_never_panic() {
    let run = record(240, 60);
    let bytes = run.as_bytes();
    let mut rng = Xs(0x9E37_79B9_7F4A_7C15);
    let started = std::time::Instant::now();
    let mut refused = 0;
    let mut cases: Vec<Vec<u8>> = vec![
        Vec::new(),
        b"OBSIM".to_vec(),
        b"OBSIM 1\n".to_vec(),
        vec![0xFF; 4096],
        b"OBSIM 1 schema=ob.run/1.4 mode=world seed=1 build=x inputs=1\nI 18446744073709551615 0.016 0 0 0 0 - 0 0 0\nEND quit\n"
            .to_vec(),
        format!("{}\n", "OBSIM 1 ".repeat(100_000)).into_bytes(),
    ];
    for i in 1..200 {
        // Truncated anywhere.
        cases.push(bytes[..(bytes.len() * i / 200)].to_vec());
    }
    for _ in 0..400 {
        let mut b = bytes.to_vec();
        for _ in 0..1 + rng.next() % 4 {
            let at = (rng.next() as usize) % b.len();
            match rng.next() % 5 {
                0 => b[at] ^= 1 << (rng.next() % 8),
                1 => b[at] = b"0123456789-. \n|e"[(rng.next() % 16) as usize],
                2 => {
                    let n = (rng.next() as usize % 64).min(b.len() - at);
                    b.drain(at..at + n);
                }
                3 => {
                    let n = (rng.next() as usize % 200).min(b.len() - at);
                    let block = b[at..at + n].to_vec();
                    b.splice(at..at, block);
                }
                _ => b[at] = 0xC3,
            }
        }
        cases.push(b);
    }
    for (i, c) in cases.iter().enumerate() {
        let t = std::time::Instant::now();
        let r = verify(c, &here(), &mut Flat, &Limits::default());
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        if matches!(r.verdict, Verdict::Refused(Refusal::NotARun(_)) | Verdict::Refused(Refusal::Limit(_))) {
            refused += 1;
            assert!(r.ticks == 0 && ms < 500.0, "case {i}: refused after {ms:.0} ms and {} ticks", r.ticks);
        }
        assert!(!matches!(r.verdict, Verdict::Refused(Refusal::Stopped(_))), "case {i}: {r:?}");
    }
    eprintln!(
        "{} damaged files, {refused} refused as not a run, {:.1} s",
        cases.len(),
        started.elapsed().as_secs_f64()
    );
    assert!(refused > cases.len() / 3);
}

/// The re-simulation budget (#727): a three-minute run verifies in 20 s or less on the reference CPU. A timing, so it is
/// ignored in the ordinary test runs and run alone on a quiet machine by `scripts/checks/verify_budget.sh` (release
/// build): it records a three-minute free-roam run of the check's car (10,800 ticks, every channel on, a hash per tick),
/// verifies it `VERIFY_BUDGET_REPS` times (default 3) and prints the numbers. `VERIFY_BUDGET_SECONDS` (default 20)
/// is the limit the median must keep. The synthetic car on a flat world costs less per tick than a race with traffic
/// and rivals, so the lead's measurement also names a real recorded run's own ticks per second (docs/developing/verify.md).
#[test]
#[ignore = "a timing: run it alone on a quiet machine with scripts/checks/verify_budget.sh"]
fn a_three_minute_run_verifies_within_the_budget() {
    let env_num = |name: &str, default: f64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default);
    let (budget, reps) = (env_num("VERIFY_BUDGET_SECONDS", 20.0), env_num("VERIFY_BUDGET_REPS", 3.0) as usize);
    let ticks = 3 * 60 * 60;
    let t = std::time::Instant::now();
    let run = record(ticks, 60);
    let recorded = t.elapsed().as_secs_f64();
    let mut times = Vec::new();
    for _ in 0..reps.max(1) {
        let t = std::time::Instant::now();
        let r = check(&run);
        times.push(t.elapsed().as_secs_f64());
        assert!(r.verdict.is_identical(), "{}", r.verdict.words());
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = times[times.len() / 2];
    println!(
        "VERIFY_BUDGET: {ticks} ticks ({} s of racing), run file {} bytes {} lines; recorded in {recorded:.2} s",
        ticks / 60,
        run.len(),
        run.lines().count()
    );
    println!(
        "VERIFY_BUDGET: verified {} times in {:?} s; median {median:.2} s = {:.1} us a tick, {:.0} ticks a second; budget {budget} s",
        times.len(),
        times.iter().map(|t| format!("{t:.2}")).collect::<Vec<_>>(),
        median / ticks as f64 * 1e6,
        ticks as f64 / median
    );
    println!(
        "VERIFY_BUDGET: {}{}",
        if median <= budget { "within" } else { "OVER" },
        if cfg!(debug_assertions) { " (a debug build: not a measurement, use --release)" } else { "" }
    );
    assert!(median <= budget, "median {median:.2} s is over the budget of {budget} s");
}
