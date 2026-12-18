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

/// What a recorded tick's presses did (a run file's `I` record, `ob_map::tools::map::sim::format::ACT_*`): the game
/// takes one of them per tick, in this order (its `race_key`: the camera, a gear shift, the reset).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Presses {
    pub camera: bool,
    pub reset: bool,
    pub up: bool,
    pub down: bool,
}

impl Presses {
    /// The presses of a run file's `acts` bits.
    pub fn of_acts(acts: u8) -> Presses {
        use ob_map::tools::map::sim::format::{ACT_CAMERA, ACT_RESET, ACT_SHIFT_DOWN, ACT_SHIFT_UP};
        Presses {
            camera: acts & ACT_CAMERA != 0,
            reset: acts & ACT_RESET != 0,
            up: acts & ACT_SHIFT_UP != 0,
            down: acts & ACT_SHIFT_DOWN != 0,
        }
    }
}

/// One recorded tick of the player, as a re-simulation puts it back ([`World::replay_tick`]): the tick's length,
/// the driving controls the tick handed the car (before Keyboard Steering's ramp and the hydraulics), the actions
/// held and the presses.
#[derive(Clone, Copy, Debug, Default)]
pub struct RecordedTick {
    pub dt: f32,
    pub controls: Controls,
    pub held: u64,
    pub presses: Presses,
}

impl World {
    /// The presses of a race's tick on the world, as the game's race keys do them (`input::dispatch`'s `race_key`
    /// and its reset gate): the camera cycles the chase view (Lap Info's camera option, one more drift view in a
    /// drift car), a shift changes the manual gear, the reset puts the car back on the road when its gate allows.
    /// Only one press a tick, in that order; nothing at the results.
    pub fn press(&mut self, p: Presses) {
        if self.outcome.is_some() {
            return;
        }
        let Some(race) = self.race.as_mut().filter(|r| r.replay.playback.is_none()) else { return };
        let d = &mut *self.drive;
        if p.camera {
            let drift = d.car.car_type.handling.race.drift();
            let top = if drift { 4 } else { 3 };
            let c = &mut self.settings.camera;
            *c = if *c >= top { 0 } else { *c + 1 };
            d.chase = ob_sim::chase::ChaseCamera::new(&d.car, ob_sim::chase::VIEW_ORDER[(*c).min(4) as usize]);
        } else if p.up || p.down {
            d.state.shift(&d.car, p.up);
            if let Some(rec) = race.replay.recording.as_mut() {
                rec.shift = Some(p.up);
            }
        } else if p.reset && reset_allowed(d, race) {
            crate::race::frame::reset_to_road(d, race);
            if let Some(rec) = race.replay.recording.as_mut() {
                rec.reset = true;
            }
        }
    }

    /// One recorded tick put back: its presses first, then its controls through Keyboard Steering's ramp
    /// (`kb_steer`: the ramp times, None at the original level) and the hydraulics (`hydraulics`: the car's level),
    /// the look-back let go, and the world's step with the tick's length (the game's input phase with a run's feed).
    pub fn replay_tick(&mut self, t: &RecordedTick, kb_steer: Option<(f32, f32)>, hydraulics: u8) -> crate::TickReport {
        self.press(t.presses);
        let controls = if self.outcome.is_some() {
            self.drive.chase.set_look_back(false);
            Controls::default()
        } else {
            let d = &mut *self.drive;
            let c = d.steer_ramp_controls(t.controls, kb_steer, t.held, t.dt);
            let c = d.hydraulics_controls(c, hydraulics, t.held, t.dt);
            d.chase.set_look_back(false);
            c
        };
        self.step(&crate::TickInputs { controls, dt: t.dt })
    }
}

/// The reset key's gate in a race (the game's `reset_key_allowed`, 0x602BE0 case 0xA1 → 0x5F3F10): no blocking
/// event camera, at most 60 mph, not in the first 3 s of racing, not within the hold of the last stamped placement,
/// not while the car is held on the line.
fn reset_allowed(d: &crate::Drive, race: &crate::Race) -> bool {
    let event_kind = race.camera.events.kind;
    let check = ob_sim::racer_reset::ResetCheck {
        event_camera: Some(u32::from(event_kind)).filter(|k| (3..=7).contains(k)),
        speed: d.state.velocity.length(),
        racing_clock: Some(race.timing.clock).filter(|&c| c >= 0.0),
        outrun: false,
        since_placed: d.placed_stamp.map(|t| {
            (d.world_clock.tick.wrapping_sub(t) as i32 as f32 * 0.00025, ob_sim::racer_reset::PLACE_HOLD)
        }),
    };
    ob_sim::racer_reset::reset_key(true, false, d.state.held, &check)
}
