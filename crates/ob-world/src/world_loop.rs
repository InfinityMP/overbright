//! A whole race run headless on the world alone: the frames of the 60 fps cadence cut into ticks
//! (`ob_core::frame_clock::TickClock`, the scene's 1/30 s while a start scene holds the cars), each tick's input
//! phase ([`LoopInput`]), the world's step ([`World::step`]: the start scene, the countdown and the green light, the
//! race, the race-over hold and the race's end) and a frame of the run file ([`Streamer`]) after each drawn frame.
//! The map editor's `--simulate` of a race is a caller of [`run`]: it sets the race up, hands its world over and
//! writes what comes back.
use crate::explore::ResetRoads;
use crate::stream::Streamer;
use crate::{Drive, Race, SessionRules, Verdict, World};
use anyhow::Result;
use ob_core::frame_clock::{RACE, SCENE, TickClock};
use ob_map::tools::map::sim::format::{ACT_CAMERA, ACT_RESET, ACT_SHIFT_DOWN, ACT_SHIFT_UP, Input, SimMode};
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
        self.advance_frame_full(clock, ns, input, &SessionRules::OFF, &mut Verdict::default(), &mut (), |_| {})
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
        self.advance_frame_full(clock, ns, input, rules, verdict, &mut (), |_| {})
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
        self.advance_frame_full(clock, ns, input, &SessionRules::OFF, &mut Verdict::default(), &mut (), each)
    }

    /// The frame under `rules`, `side` beside each tick, `each` called after it.
    #[allow(clippy::too_many_arguments)]
    fn advance_frame_full(
        &mut self,
        clock: &mut TickClock,
        ns: u64,
        input: &LoopInput,
        rules: &SessionRules,
        verdict: &mut Verdict,
        side: &mut dyn TickSide,
        mut each: impl FnMut(&World),
    ) -> f32 {
        let units = clock.units_of_ns(ns);
        let mut frame = clock.begin(units);
        let mut world = 0.0f32;
        while let Some(dt) = clock.tick(&mut frame, rules.cap_of(self.tick_rate())) {
            world += dt;
            self.loop_tick(dt, input, side);
            each(self);
        }
        verdict.note_frame(rules, frame.dropped);
        world
    }

    /// One tick: the input phase, then the step.
    fn loop_tick(&mut self, dt: f32, input: &LoopInput, side: &mut dyn TickSide) {
        side.before(self, dt);
        // At the results (the menus) the input phase drives nothing; the look-back is let go all the same.
        let controls = if self.outcome.is_some() {
            self.drive.chase.set_look_back(false);
            Controls::default()
        } else {
            input.controls(self, dt)
        };
        let report = self.step_with(&crate::TickInputs { controls, dt }, side.career());
        side.after(self, report, dt);
    }
}

/// What a caller runs beside the world's ticks: the career's side of free roam, and what else of a game goes with a
/// tick (a run recorded with sound: the sound's draws on the shared generator). `()` is nothing beside them.
pub trait TickSide {
    /// Before the tick's input phase.
    fn before(&mut self, _world: &mut World, _dt: f32) {}
    /// The career's side of free roam's tick ([`World::step_with`]).
    fn career(&mut self) -> Option<&mut dyn crate::RoamCareer> {
        None
    }
    /// After the world's step, before the run file's frame.
    fn after(&mut self, _world: &mut World, _report: crate::TickReport, _dt: f32) {}
}

impl TickSide for () {}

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
    run_beside(world, clock, input, out, frame_ns, limit, quit, &mut ())
}

/// [`run`] with `side` beside each tick.
#[allow(clippy::too_many_arguments)]
pub fn run_beside<W: std::io::Write>(
    world: &mut World,
    clock: &mut TickClock,
    input: &LoopInput,
    out: &mut Streamer<W>,
    frame_ns: u64,
    limit: f32,
    quit: &dyn Fn() -> bool,
    side: &mut dyn TickSide,
) -> Result<End> {
    run_full(world, clock, input, out, frame_ns, limit, quit, &SessionRules::OFF, &mut Verdict::default(), side)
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
    run_full(world, clock, input, out, frame_ns, limit, quit, rules, verdict, &mut ())
}

#[allow(clippy::too_many_arguments)]
fn run_full<W: std::io::Write>(
    world: &mut World,
    clock: &mut TickClock,
    input: &LoopInput,
    out: &mut Streamer<W>,
    frame_ns: u64,
    limit: f32,
    quit: &dyn Fn() -> bool,
    rules: &SessionRules,
    verdict: &mut Verdict,
    side: &mut dyn TickSide,
) -> Result<End> {
    let mut time = 0.0f32;
    loop {
        if quit() {
            return Ok("quit");
        }
        if time >= limit {
            return Ok("limit");
        }
        let dt = world.advance_frame_full(clock, frame_ns, input, rules, verdict, side, |_| {});
        time += dt.max(1.0 / 120.0);
        let mode = if world.race.is_some() { SimMode::Race } else { SimMode::World };
        if let Some(why) = out.step(&world.stream_in(), mode, dt)? {
            return Ok(why);
        }
    }
}

/// What a recorded tick's presses did (a run file's `I` record, `ob_map::tools::map::sim::format::ACT_*`): a tick takes
/// one of them, in this order (the camera, a gear shift, the reset).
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
        Presses {
            camera: acts & ACT_CAMERA != 0,
            reset: acts & ACT_RESET != 0,
            up: acts & ACT_SHIFT_UP != 0,
            down: acts & ACT_SHIFT_DOWN != 0,
        }
    }

    /// The presses done in a race (the game's keys and a run's recorded ones alike): the camera cycles the chase view
    /// (`camera`, the player's Camera option: 0x502540, round to Far, or Super Far in a drift race), a shift changes
    /// the manual gear, the reset puts the car back on the road when its gate allows. Returns the press that took
    /// effect (an `ACT_*` bit; 0: none).
    pub fn in_race(self, d: &mut Drive, race: &mut Race, camera: &mut u8) -> u8 {
        if self.camera || self.up || self.down {
            let acts = self.view_or_shift(d, camera);
            if !self.camera
                && let Some(rec) = race.replay.recording.as_mut()
            {
                rec.shift = Some(self.up);
            }
            acts
        } else if self.reset && reset_allowed(d, Some(race.timing.clock), false, race.camera.events.kind) {
            crate::race::frame::reset_to_road(d, race);
            if let Some(rec) = race.replay.recording.as_mut() {
                rec.reset = true;
            }
            ACT_RESET
        } else {
            0
        }
    }

    /// The presses done in free roam, as [`Presses::in_race`]. The human input's shift handlers (0x407FC0 / 0x4080B0)
    /// are registered by its constructor (0x41E19F…0x41E1F2) on the player car's own event map, so free roam shifts
    /// as a race does (observed under Wine: Left Shift / Left Ctrl move the gear in a new career's first free roam
    /// with Transmission Manual); a shop's drive-in / drive-out scene (`scene`) drives the car itself. 0x602BE0 case
    /// 0xA1 takes no race type: free roam resets as a race does (0x6009B0), behind the same gate (`outrun`: one runs;
    /// `event_kind`: the event camera's), onto the roads `roads` gives.
    pub fn in_roam<'r>(
        self,
        d: &mut Drive,
        camera: &mut u8,
        (scene, outrun, event_kind): (bool, bool, u8),
        roads: impl FnOnce() -> std::borrow::Cow<'r, ResetRoads>,
    ) -> u8 {
        if self.camera || ((self.up || self.down) && !scene) {
            self.view_or_shift(d, camera)
        } else if self.reset && reset_allowed(d, None, outrun, event_kind) {
            crate::explore::reset_in_free_roam(d, &roads());
            ACT_RESET
        } else {
            0
        }
    }

    /// The camera's press, else a shift's.
    fn view_or_shift(self, d: &mut Drive, camera: &mut u8) -> u8 {
        if self.camera {
            let top = if d.car.car_type.handling.race.drift() { 4 } else { 3 };
            *camera = if *camera >= top { 0 } else { *camera + 1 };
            d.chase = ob_sim::chase::ChaseCamera::new(&d.car, ob_sim::chase::VIEW_ORDER[(*camera).min(4) as usize]);
            ACT_CAMERA
        } else {
            d.state.shift(&d.car, self.up);
            if self.up { ACT_SHIFT_UP } else { ACT_SHIFT_DOWN }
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

impl From<&Input> for RecordedTick {
    fn from(i: &Input) -> RecordedTick {
        RecordedTick {
            dt: i.dt,
            controls: Controls {
                throttle: i.throttle,
                brake: i.brake,
                handbrake: i.handbrake,
                steer: i.steer,
                nitrous: i.nitrous,
                wheel: i.wheel,
                ..Default::default()
            },
            held: i.held,
            presses: Presses::of_acts(i.acts),
        }
    }
}

impl World {
    /// The presses of a tick on the world, in a race or free roam ([`Presses::in_race`], [`Presses::in_roam`]);
    /// nothing at the results or in a watched replay. Returns the press that took effect (an `ACT_*` bit).
    pub fn press(&mut self, p: Presses) -> u8 {
        if p == Presses::default() || self.outcome.is_some() {
            return 0;
        }
        let scene = self.scene.is_some();
        let (d, camera) = (&mut *self.drive, &mut self.settings.camera);
        match (self.race.as_mut(), self.roam.as_ref()) {
            (Some(race), _) if race.replay.playback.is_some() => 0,
            (Some(race), _) => p.in_race(d, race, camera),
            (None, Some(roam)) => {
                let outrun = roam.encounters.as_ref().is_some_and(|e| e.outrun.is_some());
                let kind = roam.camera.as_ref().map_or(0, |c| c.events.kind);
                p.in_roam(d, camera, (scene, outrun, kind), || std::borrow::Cow::Borrowed(&roam.env.resets))
            }
            (None, None) => 0,
        }
    }

    /// One recorded tick put back: its presses first, then its controls through Keyboard Steering's ramp
    /// (`kb_steer`: the ramp times, None at the original level) and the hydraulics (`hydraulics`: the car's level),
    /// the look-back let go, and the world's step with the tick's length (the game's input phase with a run's feed).
    pub fn replay_tick(&mut self, t: &RecordedTick, kb_steer: Option<(f32, f32)>, hydraulics: u8) -> crate::TickReport {
        self.replay_tick_with(t, kb_steer, hydraulics, None)
    }

    /// [`World::replay_tick`] with the career's side of free roam lent ([`World::step_with`]).
    fn replay_tick_with(
        &mut self,
        t: &RecordedTick,
        kb_steer: Option<(f32, f32)>,
        hydraulics: u8,
        career: Option<&mut dyn crate::RoamCareer>,
    ) -> crate::TickReport {
        let acts = self.press(t.presses);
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
        let report = self.step_with(&crate::TickInputs { controls, dt: t.dt }, career);
        crate::TickReport { acts, ..report }
    }
}

/// A recorded run to put back on a world of the same set-up ([`replay`]).
pub struct Replay<'a> {
    /// The run's inputs, one a tick from tick 0.
    pub inputs: &'a [Input],
    /// The run's own end word, written when every tick was put back and the race had not ended by itself.
    pub end: &'a str,
    /// The run was recorded with sound (the header's `sound=`, which the replay's file repeats).
    pub sound: bool,
    /// Keyboard Steering's ramp times (None: the original level) and the player's car's hydraulics level.
    pub kb_steer: Option<(f32, f32)>,
    pub hydraulics: u8,
}

/// `run` put back on `world` in drawn frames of `frame_ns` on `clock`, each tick as long as it was recorded, its frame
/// and its inputs written to `out` (with the end word), `side` beside each tick. Returns the drawn frames it took.
#[allow(clippy::too_many_arguments)]
pub fn replay<W: std::io::Write>(
    world: &mut World,
    clock: &mut TickClock,
    run: &Replay,
    out: &mut Streamer<W>,
    frame_ns: u64,
    rules: &SessionRules,
    verdict: &mut Verdict,
    side: &mut dyn TickSide,
) -> Result<u64> {
    /// A run never takes this many frames.
    const FRAMES: u64 = 50_000_000;
    let mode = if world.race.is_some() { SimMode::Race } else { SimMode::World };
    let mut ended = None;
    for frames in 1..=FRAMES {
        let units = clock.units_of_ns(frame_ns);
        let mut frame = clock.begin(units);
        while clock.tick(&mut frame, rules.cap_of(world.tick_rate())).is_some() {
            if ended.is_some() {
                break;
            }
            let Some(input) = run.inputs.get(out.tick() as usize) else {
                ended = Some(run.end);
                break;
            };
            side.before(world, input.dt);
            let report = world.replay_tick_with(&input.into(), run.kb_steer, run.hydraulics, side.career());
            out.input = Some(Input { acts: report.acts, ..*input });
            side.after(world, report, input.dt);
            let view = crate::stream::StreamIn { sound: run.sound, ..world.stream_in() };
            ended = out.step(&view, mode, input.dt)?;
            if ended.is_none() && out.tick() as usize >= run.inputs.len() {
                ended = Some(run.end);
            }
        }
        verdict.note_frame(rules, frame.dropped);
        if let Some(why) = ended {
            out.end(why)?;
            return Ok(frames);
        }
    }
    anyhow::bail!("replay: no end after {FRAMES} frames")
}

/// The reset key's gate (0x602BE0 case 0xA1 → 0x5F3F10, `racer_reset::reset_key`; **verified** 0x60346E…0x6034BA): no
/// engage (0x5012C0 on 0x85EF50 +0x1C: the showcase's Control Car / Show Off, which the clone runs as a menu, so never
/// here); not while the human driver holds the car on the line (car +0x24 = 1 and [car +0x30] +0x2B4: the race start's
/// hold, 0x410430 / 0x41E37E, `CarState::held`); no blocking event camera (0x8020E8 = 0,0,0,1,1,1,1,1 by kind
/// `event_kind`, player +0x58, free roam's director included); at most 60 mph (|v|, car +0x430); not in the first 3 s
/// of racing (race status 4, `racing_clock` from the green) but in an outrun (race type 7: `outrun`); not within the
/// 2 s hold of the last stamped placement ([`Drive::stamp_placement`]).
fn reset_allowed(d: &Drive, racing_clock: Option<f32>, outrun: bool, event_kind: u8) -> bool {
    let check = ob_sim::racer_reset::ResetCheck {
        event_camera: Some(u32::from(event_kind)).filter(|k| (3..=7).contains(k)),
        speed: d.state.velocity.length(),
        racing_clock: racing_clock.filter(|&c| c >= 0.0),
        outrun,
        since_placed: d.placed_stamp.map(|t| {
            (d.world_clock.tick.wrapping_sub(t) as i32 as f32 * 0.00025, ob_sim::racer_reset::PLACE_HOLD)
        }),
    };
    ob_sim::racer_reset::reset_key(true, false, d.state.held, &check)
}
