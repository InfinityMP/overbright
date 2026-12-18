//! The re-simulation (docs/developing/verify.md, "Re-simulation"): the world the run started in, the run's inputs put
//! back tick by tick ([`ob_world::World::replay_tick`]), each tick's length checked against the native frame clock,
//! the re-simulation's own run file written by the world crate's writer and compared line by line with the run's as
//! it is written. Nothing of the run but its header and its inputs reaches the world.
use crate::read::RunFile;
use crate::{Limits, Refusal, Report, Verdict};
use ob_core::frame_clock::{FrameClock, Rate};
use ob_map::tools::map::sim::format::{Frame, Line, ResultRow};
use ob_sim::drive::Controls;
use ob_world::World;
use ob_world::stream::{Channels, Streamer};
use ob_world::world_loop::{Presses, RecordedTick};

/// The world a run starts in, as a [`WorldSource`] builds it.
pub struct Start {
    /// The world at the run's first tick: the same set-up, generator and state the recording game started from.
    pub world: World,
    /// Keyboard Steering's ramp times the run was driven with (None: the original level).
    pub kb_steer: Option<(f32, f32)>,
    /// The player's car's hydraulics level (car record +0x581).
    pub hydraulics: u8,
}

/// Builds the world a run starts in from the operator's own game data (the game's files, the mods in force). The
/// game's test run, Studio and the server each have their own; the verifier trusts only the run's header to say which
/// race, car, clock and seed it is.
pub trait WorldSource {
    /// The world `run` starts in, or why this source cannot build it (in words).
    fn start(&mut self, run: &RunFile) -> Result<Start, String>;
}

/// The result the re-simulation reached (never the run's claim).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Outcome {
    /// The race ended by itself in the re-simulation (every racer through, or the results).
    pub finished: bool,
    /// The player's finish time (s), when the player finished.
    pub time: Option<f32>,
    /// The player's place (1-based; 0: did not finish).
    pub place: u32,
    /// The player's best lap and lap times.
    pub best: Option<f32>,
    pub laps: Vec<f32>,
}

/// The ticks' lengths the run may have started with: the native frame clock's carry runs on from the game's start,
/// so the recording's first tick can meet it at any carry the clock reaches. Every carry reachable from a fresh
/// clock by ticks of the two rates (a small closed set).
fn clock_phases() -> Vec<FrameClock> {
    let rates = [ob_core::frame_clock::RACE, ob_core::frame_clock::SCENE];
    let mut seen = vec![FrameClock::default()];
    let mut i = 0;
    while i < seen.len() && seen.len() < 256 {
        for r in rates {
            let mut c = seen[i];
            c.frame_limited(r.raw, r.limit);
            if !seen.iter().any(|s| s.carry.to_bits() == c.carry.to_bits()) {
                seen.push(c);
            }
        }
        i += 1;
    }
    seen
}

/// The run's lines a re-simulation must give, as compared: the header, the inputs (they are what was put back) and
/// the problem marks (the player's notes, not the simulation's) left out; a state hash without its root column (the
/// recording game's root covers parts of the game the world does not have; the cars' hash is compared).
fn comparable(line: &str) -> Option<&str> {
    let line = line.trim_end_matches('\r');
    if line.trim().is_empty() || line.starts_with("OBSIM") || line.starts_with("I ") {
        return None;
    }
    if line.starts_with("E ") && line.split(' ').nth(3) == Some("mark") {
        return None;
    }
    if line.starts_with("H ") {
        let end = line.match_indices(' ').nth(2).map_or(line.len(), |(i, _)| i);
        return Some(&line[..end]);
    }
    Some(line)
}

/// The tick a line is about (None: a result or the end).
fn tick_of(line: &str) -> Option<u64> {
    let mut w = line.split(' ');
    match w.next()? {
        "F" | "E" | "H" | "A" => w.next()?.parse().ok(),
        _ => None,
    }
}

fn clip(s: &str) -> String {
    let s: String = s.chars().take(160).collect();
    s
}

/// What differs between the run's line `run` and the re-simulation's `got`, in words.
fn what_differs(run: &str, got: &str) -> String {
    let (rt, gt) = (run.split(' ').next().unwrap_or(""), got.split(' ').next().unwrap_or(""));
    if rt != gt {
        return format!("the run has `{}` where the re-simulation has `{}`", clip(run), clip(got));
    }
    match rt {
        "F" => match (Line::parse(run), Line::parse(got)) {
            (Ok(Some(Line::Frame(a))), Ok(Some(Line::Frame(b)))) => frame_differs(&a, &b),
            _ => format!("the frame: run `{}`, re-simulated `{}`", clip(run), clip(got)),
        },
        "H" => format!(
            "the state hash (every car's exact position, rotation, velocity and spin): run {}, re-simulated {}",
            run.split(' ').nth(2).unwrap_or("?"),
            got.split(' ').nth(2).unwrap_or("?")
        ),
        "R" => match (Line::parse(run), Line::parse(got)) {
            (Ok(Some(Line::Result(a))), Ok(Some(Line::Result(b)))) => result_differs(&a, &b),
            _ => format!("a result: run `{}`, re-simulated `{}`", clip(run), clip(got)),
        },
        "E" => format!("an event: run `{}`, re-simulated `{}`", clip(run), clip(got)),
        "END" => format!("the end: run `{}`, re-simulated `{}`", clip(run), clip(got)),
        _ => format!("run `{}`, re-simulated `{}`", clip(run), clip(got)),
    }
}

fn frame_differs(a: &Frame, b: &Frame) -> String {
    if a.time.to_bits() != b.time.to_bits() {
        return format!("the race clock: run {:.3}, re-simulated {:.3}", a.time, b.time);
    }
    if a.cars.len() != b.cars.len() {
        return format!("the cars on the road: run {}, re-simulated {}", a.cars.len(), b.cars.len());
    }
    for (x, y) in a.cars.iter().zip(&b.cars) {
        if x.id != y.id {
            return format!("the cars on the road: run car {}, re-simulated car {}", x.id, y.id);
        }
        let car = x.id;
        let field = |name: &str, r: String, s: String| format!("car {car}'s {name}: run {r}, re-simulated {s}");
        if x.position != y.position {
            return field("position", format!("{:?}", x.position.to_array()), format!("{:?}", y.position.to_array()));
        }
        if x.rotation != y.rotation {
            return field("rotation", format!("{:?}", x.rotation.to_array()), format!("{:?}", y.rotation.to_array()));
        }
        if x.speed != y.speed {
            return field("speed", format!("{:.2}", x.speed), format!("{:.2}", y.speed));
        }
        if (x.lap, x.checkpoint, x.place) != (y.lap, y.checkpoint, y.place) {
            return field(
                "lap, checkpoint and place",
                format!("{} {} {}", x.lap, x.checkpoint, x.place),
                format!("{} {} {}", y.lap, y.checkpoint, y.place),
            );
        }
        if x.wheels != y.wheels {
            return field("wheels and lights", format!("{:?}", x.wheels), format!("{:?}", y.wheels));
        }
        if x.drive != y.drive {
            return field("gear, engine and pedals", format!("{:?}", x.drive), format!("{:?}", y.drive));
        }
    }
    "the frame's text".into()
}

fn result_differs(a: &ResultRow, b: &ResultRow) -> String {
    let t = |v: Option<f32>| v.map_or("none".into(), |t| format!("{t:.3}"));
    if a.car != b.car {
        return format!("the results' order: run car {}, re-simulated car {}", a.car, b.car);
    }
    let car = a.car;
    if a.time != b.time {
        return format!("car {car}'s finish time: run {}, re-simulated {}", t(a.time), t(b.time));
    }
    if a.place != b.place {
        return format!("car {car}'s place: run {}, re-simulated {}", a.place, b.place);
    }
    if a.best != b.best {
        return format!("car {car}'s best lap: run {}, re-simulated {}", t(a.best), t(b.best));
    }
    format!("car {car}'s lap times: run {:?}, re-simulated {:?}", a.laps, b.laps)
}

/// The re-simulation's run file, compared with the run's as it is written: holds only the line being written, the
/// player's result row and the first difference.
struct Compare<'a> {
    expected: std::str::Lines<'a>,
    partial: Vec<u8>,
    /// The last tick a compared line was about.
    tick: u64,
    diff: Option<(u64, String)>,
    /// The re-simulation's own result row of the player's car.
    result: Option<ResultRow>,
}

impl Compare<'_> {
    fn next_expected(&mut self) -> Option<&str> {
        self.expected.by_ref().find_map(comparable)
    }

    fn line(&mut self, got: &str) -> std::io::Result<()> {
        let Some(got) = comparable(got) else { return Ok(()) };
        let got = got.to_string();
        if let Some(t) = tick_of(&got) {
            self.tick = t;
        }
        if got.starts_with("R ")
            && let Ok(Some(Line::Result(r))) = Line::parse(&got)
            && r.car == 0
        {
            self.result = Some(r);
        }
        let tick = self.tick;
        match self.next_expected().map(str::to_string) {
            Some(run) if run == got => Ok(()),
            Some(run) => {
                let at = tick_of(&run).unwrap_or(tick).min(tick_of(&got).unwrap_or(u64::MAX));
                self.diff = Some((at, what_differs(&run, &got)));
                Err(std::io::Error::other("differs"))
            }
            None => {
                self.diff = Some((tick, format!("the run ends where the re-simulation goes on with `{}`", clip(&got))));
                Err(std::io::Error::other("differs"))
            }
        }
    }

    /// After the re-simulation's last line: a line the run has beyond it differs.
    fn finish(&mut self) {
        if self.diff.is_some() {
            return;
        }
        if let Some(run) = self.next_expected().map(str::to_string) {
            let at = tick_of(&run).unwrap_or(self.tick);
            self.diff = Some((at, format!("the run goes on where the re-simulation ended: `{}`", clip(&run))));
        }
    }
}

impl std::io::Write for Compare<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.diff.is_some() {
            return Err(std::io::Error::other("differs"));
        }
        for &b in buf {
            if b == b'\n' {
                let line = String::from_utf8_lossy(&self.partial).into_owned();
                self.partial.clear();
                self.line(&line)?;
            } else {
                self.partial.push(b);
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The run re-simulated on the world `source` builds, compared with what it claims.
pub(crate) fn resimulate(run: &RunFile, source: &mut dyn WorldSource, limits: &Limits) -> Report {
    // A run recorded with sound (`sound=1`) is re-simulated as any other: the sound's random draws reach only the
    // shared generator, which nothing a run compares reads (docs/developing/verify.md "Runs with sound"; guarded by
    // ob-world's `the_shared_generator_reaches_nothing_a_run_compares`).
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_world(run, source, limits)));
    match r {
        Ok(report) => report,
        Err(p) => {
            let why = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "a panic".into());
            Report::refused(Refusal::Stopped(clip(&why)))
        }
    }
}

fn run_world(run: &RunFile, source: &mut dyn WorldSource, limits: &Limits) -> Report {
    let started = std::time::Instant::now();
    let Start { mut world, kb_steer, hydraulics } = match source.start(run) {
        Ok(s) => s,
        Err(why) => return Report::refused(Refusal::CannotHere(why)),
    };
    let channels = Channels { drive: run.drive, hash: run.header.hash_every == 1, inputs: true, ai: run.ai };
    let compare = Compare { expected: run.text.lines(), partial: Vec::new(), tick: 0, diff: None, result: None };
    let mut out = Streamer::with_channels(compare, channels);
    out.windowed = true;
    let mut phases = clock_phases();
    let mut ticks = 0u64;
    let mut finished = false;
    let differs = |out: &Streamer<Compare>, ticks| {
        let (tick, what) = out.out.diff.clone().unwrap_or((ticks, "the re-simulation's file".into()));
        Report { verdict: Verdict::Differs { tick, what }, ticks, outcome: None, root: None }
    };
    for input in &run.inputs {
        if let Some(max) = limits.max_seconds
            && started.elapsed().as_secs_f64() > max
        {
            return Report::refused(Refusal::Limit(format!("the re-simulation took over {max} s (at tick {ticks})")));
        }
        // The tick's length: the one the native frame clock gives at the world's rate now (a run whose ticks were
        // made longer or shorter is not the game's).
        let rate: Rate = world.tick_rate();
        phases.retain_mut(|c| c.frame_limited(rate.raw, rate.limit).0.to_bits() == input.dt.to_bits());
        if phases.is_empty() {
            let what = format!("the tick's length: run {} s, the game's clock does not make it here", input.dt);
            return Report { verdict: Verdict::Differs { tick: input.tick, what }, ticks, outcome: None, root: None };
        }
        let t = RecordedTick {
            dt: input.dt,
            controls: Controls {
                throttle: input.throttle,
                brake: input.brake,
                handbrake: input.handbrake,
                steer: input.steer,
                nitrous: input.nitrous,
                wheel: input.wheel,
                ..Default::default()
            },
            held: input.held,
            presses: Presses::of_acts(input.acts),
        };
        world.replay_tick(&t, kb_steer, hydraulics);
        ticks += 1;
        out.input = Some(*input);
        match out.step(&world.stream_in(), run.header.mode, input.dt) {
            Ok(None) => {}
            Ok(Some(why)) => {
                finished = true;
                if out.end(why).is_err() {
                    return differs(&out, ticks);
                }
                break;
            }
            Err(_) => return differs(&out, ticks),
        }
    }
    if !finished && out.end(&run.end).is_err() {
        return differs(&out, ticks);
    }
    out.out.finish();
    if out.out.diff.is_some() {
        return differs(&out, ticks);
    }
    let r = out.out.result.take();
    let outcome = Outcome {
        finished,
        time: r.as_ref().and_then(|r| r.time),
        place: r.as_ref().map_or(0, |r| r.place),
        best: r.as_ref().and_then(|r| r.best),
        laps: r.map(|r| r.laps).unwrap_or_default(),
    };
    let root = world.snapshot().and_then(|s| postcard::to_stdvec(&s).ok()).map(|b| xxhash_rust::xxh3::xxh3_64(&b));
    Report { verdict: Verdict::Identical, ticks, outcome: Some(outcome), root }
}
