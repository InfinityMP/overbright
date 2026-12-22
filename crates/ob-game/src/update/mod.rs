#![deny(clippy::disallowed_methods)] // order audit (docs/developing/determinism.md)
use crate::*;
use ob_world::race::RaceOutcome;
use ob_world::session::{RaceTick, SimSound};

mod explore;
mod fe;
mod input;
mod lend;

/// What the frame's input phase hands the later phases (`tick_input`;
/// the simulation's own input is `ob_world::session::TickInput`).
#[derive(Clone, Copy)]
pub(crate) struct TickControls {
    /// This frame's driving controls (the script's hold and the
    /// hydraulics applied).
    pub(crate) controls: Controls,
}

/// Whether `update_world` goes on after a phase, or ends the update there
/// (the body's early `return`s, which skip the camera's velocity at its
/// end).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Go,
    Stop,
}

impl Game {
    /// A simulation update (`update_world`), and its state hash line when
    /// `NFSU2_STATE_HASH` is set (the parity harness's state gate; `state_hash`).
    pub fn update(&mut self, dt: f32) -> Result<()> {
        let ran = self.update_begin(dt);
        // Online sprint: the race waits on its grid for the server's go time (never without Online).
        // The tick's collisions number their pairs and records from the
        // world's own counters (`SimSession::collision_stamps`).
        let r = if self.online_play.holds_race() && matches!(self.mode, Mode::Race(_)) {
            Ok(())
        } else {
            let mut stamps = self.sim.collision_stamps;
            let r = ob_sim::drive::with_collision_stamps(&mut stamps, || self.update_world(dt));
            self.sim.collision_stamps = stamps;
            r
        };
        // The skid marks the movers laid in the world's update (0x59DBC0)
        // and the draw's list touches on it.
        if ran.0 {
            self.skid_marks();
        }
        self.update_end(dt, ran);
        r
    }

    /// The update's start, before anything of the world's tick (a tick on the game, or one a run's replay steps on
    /// the world alone with its sound here, `enh::side`). Returns whether the world runs this tick and whether one
    /// is loaded, for [`Game::update_end`].
    pub(crate) fn update_begin(&mut self, dt: f32) -> (bool, bool) {
        // Every dt a tick's (dev-harness and test builds).
        dev_hooks::check_tick_dt(self, dt);
        // The real-time clock and the quantised dt as this tick reads
        // them, from its first step (the input's key handlers open screens
        // whose C++ timers stamp 0x8651A8; `GameClock::real_tick`).
        self.pacing.clocks.real_tick = self.pacing.clocks.real;
        self.pacing.clocks.dt = dt;
        // The window's key and mouse events due at this
        // tick, in their order, before anything of the tick runs (the
        // original reads its input after the frame clock, before the world
        // update: 0x5811D0 → 0x5809D0).
        self.apply_input_queue();
        // The world ran this tick unless a menu stands over a loaded
        // world with no scene stepping (the pause: 0x601A70(0) sets the
        // world dt 0x865150 = 0, so 0x57A0F0 steps neither the sim clock
        // nor the world counter). The front end
        // without a world sets 0x865150 = 0x865194 (0x581469): it runs.
        let world_loaded = self.sim.drive.is_some();
        let world_ran = !(world_loaded && matches!(self.mode, Mode::Menu(_)) && self.sim.scene.is_none());
        self.pacing.clocks.begin();
        // The audio's tick clock: the lines' "over" reads it.
        self.audio_tick_begin(dt);
        (world_ran, world_loaded)
    }

    /// The update's end, after the world's tick.
    pub(crate) fn update_end(&mut self, dt: f32, (world_ran, world_loaded): (bool, bool)) {
        self.online_net_tick();
        self.online_world_tick();
        self.world_chat_tick();
        // The EA Trax caption's tick (0x4DB9C0): its GO and end on
        // the real-time clock.
        let (real, now) = (self.real_now(), self.now());
        if let Some(c) = self.platform.chyron.as_mut()
            && !c.step(real, now)
        {
            self.platform.chyron = None;
        }
        dev_hooks::record_state(self, dt);
        // The game's clocks at the tick's end (0x5663C0 the package clock,
        // 0x57A060 / 0x57A0F0 the 4000 Hz clocks): the package
        // step and the counters are the next tick's and the draw's.
        self.pacing.clocks.tick(dt, world_ran, world_loaded && self.sim.drive.is_some());
        // The Enhanced effects' simulations, once per tick from
        // the tick's state (the window's ticks and the harness's alike).
        let span = ob_core::prof::acc::span("tick: enhanced fx");
        self.enh_fx_tick(dt);
        drop(span);
        // A headless audio capture (`NFSU2_AUDIO_WAV`; `dev_hooks`) driven
        // by `update` alone: the tick's sounds as `step` posts them after
        // the update, then its frames rendered (under `step` its
        // `audio_frame` does both).
        dev_hooks::audio_capture_frame(self, dt);
    }

    /// The world's update: its phases in order. A phase
    /// returning `Flow::Stop` ends the update there.
    fn update_world(&mut self, dt: f32) -> Result<()> {
        let input = self.tick_input(dt)?;
        // The settings this tick reads, once, with ALL of the tick's input
        // applied (`sim::TickSettings`): the key queue above, and the pads
        // and the mouse in `tick_input`. An option changed by any of them
        // is in force in this same tick.
        self.pacing.tick_settings = crate::sim::TickSettings::take(&self.settings.custom);
        // Free Nitrous Purge and Outrun Road Gap are never in force in an online session; one whose connection
        // ended is none (#786): the player's own choice is back.
        if self.online_play.net.as_ref().is_some_and(|n| n.live()) || self.online.active() {
            self.pacing.tick_settings.free_purge = false;
            self.pacing.tick_settings.outrun_road_gap = false;
        }
        self.tick_fe_lines();
        self.tick_showcase(dt, &input);
        // The world's tick runs on the world crate in every mode (`ob_world::World`, the game's state lent for the
        // tick: `update::lend`): the world's animations, the camera director's draw (in the world update before the
        // frame's rain: 0x5FB060 in the world's update, 0x61F130 in the draw), then a race's update, free roam's
        // with the career's side between its phases (`RoamCareer`), or the race's ending scene behind the post-race
        // screens; its events handed on where the update acted on them before, in their order.
        let span = ob_core::prof::acc::span("tick:   sim step");
        let (report, outcome) = self.world_tick(dt, input.controls);
        drop(span);
        let (race, scene) = self.take_report(report);
        if matches!(self.mode, Mode::Explore) {
            return self.update_roam(dt, scene);
        }
        let flow = match race {
            Some(tick) => self.race_flow_event(tick, outcome),
            None => {
                self.update_menus(dt)?;
                Flow::Go
            }
        };
        if flow == Flow::Stop {
            return Ok(());
        }
        self.tick_camera_motion(dt);
        Ok(())
    }

    /// What the rest of the game takes from a world's tick: its contact sounds into the session's queues (the
    /// audio's `impact_sounds` takes them) and the sounds it asked for, in their order. Returns how a race's tick
    /// ended and free roam's shop scene frame, for the flow.
    pub(crate) fn take_report(
        &mut self,
        report: ob_world::TickReport,
    ) -> (Option<RaceTick>, Option<ob_world::session::SceneTick>) {
        self.sim.contact_sounds.append(report.contacts);
        let events = report.events.unwrap_or_default();
        self.sim_sounds(&events.sounds);
        (events.race, events.scene)
    }

    /// A race tick's end handed to the flow where the race's update
    /// called it before: the race over (`finish_race`, with the outcome
    /// the world ended it with), a replay left (`end_replay`).
    fn race_flow_event(&mut self, tick: RaceTick, outcome: Option<RaceOutcome>) -> Flow {
        match tick {
            RaceTick::Go => Flow::Go,
            RaceTick::Stop => Flow::Stop,
            RaceTick::Finished { .. } => self.finish_race(outcome.expect("the world ended the race")),
            RaceTick::ReplayLeft => {
                self.end_replay();
                Flow::Stop
            }
        }
    }

    /// The front end's update: the dyno, the menus' ticks and the movies
    /// (the ending scene behind the post-race screens is the session's).
    fn update_menus(&mut self, dt: f32) -> Result<()> {
        // The race's ending scene behind the post-race screens ran
        // in the session (`Session::ending_scene`); it never ends there.
        self.dyno_tick(dt);
        self.menu_tick();
        self.movie_tick(dt)?;
        Ok(())
    }

    /// The sounds the simulation asked for in the tick, handed to
    /// the audio where the update set them before (the tick's sound list
    /// posts them, `audio_sounds`).
    fn sim_sounds(&mut self, sounds: &[SimSound]) {
        for sound in sounds {
            match sound {
                SimSound::CrashCamera => {
                    if let Some(a) = self.audio.as_mut() {
                        a.soundfx.crash_camera = true;
                    }
                }
            }
        }
    }

    /// The camera's velocity, at the update's end.
    pub(crate) fn tick_camera_motion(&mut self, dt: f32) {
        // The camera's velocity (camera +0x1E0, 0x4474A4).
        if let (Some(d), Some(v)) = (self.sim.drive.as_ref(), self.sim.view.as_mut()) {
            v.motion.camera(d.camera.position, dt);
        }
    }
}

/// What the encounters read of the career profile and its data (`ob_world::encounters::CareerView`): the stage, the
/// intro flags and the stage's outrun wins against its cap (the same as `Profile::outruns_offered` reads).
fn career_view(p: &Profile, data: &CareerData) -> ob_world::encounters::CareerView {
    ob_world::encounters::CareerView {
        stage: p.stage,
        intro_closed: p.intro_closed,
        owns_car: !p.car.is_empty(),
        outrun_wins: p.outrun_wins.get(&p.stage).copied().unwrap_or(0),
        outrun_cap: data.stages.get(p.stage as usize).map_or(0, |d| d.required),
    }
}
