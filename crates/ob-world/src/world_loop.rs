//! A whole race run headless on the world alone: the frames of the 60 fps cadence cut into ticks
//! (`ob_core::frame_clock::TickClock`, the scene's 1/30 s while a start scene holds the cars), each tick's input
//! phase ([`LoopInput`]), the world's step ([`World::step`]: the start scene, the countdown and the green light, the
//! race, the race-over hold and the race's end) and a frame of the run file ([`Streamer`]) after each drawn frame.
//! The map editor's `--simulate` of a race is a caller of [`run`]: it sets the race up, hands its world over and
//! writes what comes back.
use crate::{SessionRules, Verdict, World};
use crate::stream::Streamer;
use anyhow::Result;
use ob_core::frame_clock::{RACE, SCENE, TickClock};
use ob_map::tools::map::sim::format::SimMode;
use ob_sim::drive::Controls;

/// The player's input phase of a tick with no one at the controls: the driving controls from the actions held and
/// the pad's report (none: the rest), then the opt-in Keyboard Steering ramp and the hydraulics on the drive's state,
/// the look-back let go (the game's `tick_input` with no keys, pads or wheel).
#[derive(Clone, Debug, Default)]
pub struct LoopInput {
    /// The actions held (the keyboard's and the pads').
    pub held: u64,
    /// The driving pad's report, when one is plugged in.
    pub pad: Option<ob_sim::pad::Report>,
    /// A wheel drives: its Wheel Range.
    pub wheel: Option<f32>,
    /// Keyboard Steering's ramp times (`PadOptions::kb_steer_times`); None: the original level.
    pub kb_steer: Option<(f32, f32)>,
    /// The driven car's hydraulics level (car record +0x581).
    pub hydraulics: u8,
}

impl LoopInput {
    /// The tick's driving controls, finished on the world's drive.
    pub fn controls(&self, w: &mut World, dt: f32) -> Controls {
        let d = &mut *w.drive;
        // The car's gear +0x434 = 1 (neutral) for 0x416DE0's throttle.
        let neutral = d.state.drivetrain.as_ref().is_some_and(|t| t.gear == 1);
        let p = ob_sim::pad::driving(self.held, self.pad.as_ref(), neutral);
        let controls = Controls {
            throttle: p.throttle,
            brake: p.brake,
            handbrake: p.ebrake,
            steer: -p.steer,
            nitrous: self.held & (1 << ob_sim::pad::act::NITROUS) != 0,
            wheel: self.wheel,
            ..Default::default()
        };
        let controls = d.steer_ramp_controls(controls, self.kb_steer, self.held, dt);
        let controls = d.hydraulics_controls(controls, self.hydraulics, self.held, dt);
        // Look Back is not held.
        d.chase.set_look_back(false);
        controls
    }
}

/// What the run ended with: the run file's end word (`finish`, `limit`, `quit`).
pub type End = &'static str;

impl World {
    /// The tick rate now: a start scene holding the cars runs at its 1/30 s limiter (`frame_clock::SCENE`), else the
    /// original's 60 fps (the game's `scene_frame_cap` with no load under way).
    pub fn tick_rate(&self) -> ob_core::frame_clock::Rate {
        if self.scene.as_ref().is_some_and(|r| r.shop.is_none() && r.holds_cars()) { SCENE } else { RACE }
    }

    /// One drawn frame of `ns` nanoseconds: its ticks on `clock` (at most the rate's cap), each with its input phase
    /// and the world's step. Returns the frame's world time (the sum of its ticks' dt).
    pub fn advance_frame(&mut self, clock: &mut TickClock, ns: u64, input: &LoopInput) -> f32 {
        self.advance_frame_full(clock, ns, input, &SessionRules::OFF, &mut Verdict::default(), |_| {})
    }

    /// [`World::advance_frame`] under `rules` (verified play: the catch-up cap of [`SessionRules::cap_of`]; a frame
    /// that passes it is noted in `verdict`). With [`SessionRules::OFF`] it is the offline frame exactly.
    pub fn advance_frame_under(
        &mut self,
        clock: &mut TickClock,
        ns: u64,
        input: &LoopInput,
        rules: &SessionRules,
        verdict: &mut Verdict,
    ) -> f32 {
        self.advance_frame_full(clock, ns, input, rules, verdict, |_| {})
    }

    /// [`World::advance_frame`], `each` called with the world after each of the frame's ticks (the snapshot gate's
    /// per-tick hashes).
    pub(crate) fn advance_frame_each(
        &mut self,
        clock: &mut TickClock,
        ns: u64,
        input: &LoopInput,
        each: impl FnMut(&World),
    ) -> f32 {
        self.advance_frame_full(clock, ns, input, &SessionRules::OFF, &mut Verdict::default(), each)
    }

    /// The frame under `rules`, `each` called after each tick.
    fn advance_frame_full(
        &mut self,
        clock: &mut TickClock,
        ns: u64,
        input: &LoopInput,
        rules: &SessionRules,
        verdict: &mut Verdict,
        mut each: impl FnMut(&World),
    ) -> f32 {
        let units = clock.units_of_ns(ns);
        let mut frame = clock.begin(units);
        let mut world = 0.0f32;
        while let Some(dt) = clock.tick(&mut frame, rules.cap_of(self.tick_rate())) {
            world += dt;
            self.loop_tick(dt, input);
            each(self);
        }
        verdict.note_frame(rules, frame.dropped);
        world
    }

    /// One tick: the input phase, then the step.
    fn loop_tick(&mut self, dt: f32, input: &LoopInput) {
        // At the results (the menus) the input phase drives nothing; the look-back is let go all the same.
        let controls = if self.outcome.is_some() {
            self.drive.chase.set_look_back(false);
            Controls::default()
        } else {
            input.controls(self, dt)
        };
        self.step(&crate::TickInputs { controls, dt });
    }
}

/// A run of the world to its end: drawn frames of `frame_ns` on `clock` until the run file's writer sees the race
/// through (`finish`), `limit` seconds of world time have passed (`limit`) or `quit` says so (`quit`). Each frame
/// goes to `out` after its ticks.
pub fn run<W: std::io::Write>(
    world: &mut World,
    clock: &mut TickClock,
    input: &LoopInput,
    out: &mut Streamer<W>,
    frame_ns: u64,
    limit: f32,
    quit: &dyn Fn() -> bool,
) -> Result<End> {
    run_under(world, clock, input, out, frame_ns, limit, quit, &SessionRules::OFF, &mut Verdict::default())
}

/// [`run`] under `rules`: the verified session's catch-up, its verdict in `verdict`.
#[allow(clippy::too_many_arguments)]
pub fn run_under<W: std::io::Write>(
    world: &mut World,
    clock: &mut TickClock,
    input: &LoopInput,
    out: &mut Streamer<W>,
    frame_ns: u64,
    limit: f32,
    quit: &dyn Fn() -> bool,
    rules: &SessionRules,
    verdict: &mut Verdict,
) -> Result<End> {
    let mut time = 0.0f32;
    loop {
        if quit() {
            return Ok("quit");
        }
        if time >= limit {
            return Ok("limit");
        }
        let dt = world.advance_frame_under(clock, frame_ns, input, rules, verdict);
        time += dt.max(1.0 / 120.0);
        let mode = if world.race.is_some() { SimMode::Race } else { SimMode::World };
        if let Some(why) = out.step(&world.stream_in(), mode, dt)? {
            return Ok(why);
        }
    }
}
