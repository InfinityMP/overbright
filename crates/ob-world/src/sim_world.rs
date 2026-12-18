//! The world's one step for the player's car: `World::new(setup, seed)` and `World::step(&TickInputs) -> TickReport`.

use glam::Vec3;
use ob_assets::car::Car;
use ob_assets::world::World as Region;
use ob_core::game_rng::GameRng;
use ob_sim::chase::ChaseCamera;
use ob_sim::drive::{CarState, CollisionStamps, ContactSounds, Controls};
use ob_sim::sky::TimeOfDay;
use ob_sim::smackable::Props;

use crate::draw_id::CarId;
use crate::encounters::CareerView;
use crate::player::Drive;
use crate::replay::snapshot::WorldSnapshot;
use crate::session::{EncounterTick, RaceTick, RoamInput, RoamSession, Session, TickEvents, TickInput, WorldMode};
use crate::{AiData, Encounters, Race, RaceCamera, SceneCrowd, ShopRun, Traffic};
use ob_assets::frontend::career::triggers::RouteTriggers;

/// What a new drive starts from: the loaded region and car, where the car stands, the camera and the clock.
pub struct WorldSetup {
    /// The region's name.
    pub region: String,
    /// The loaded region.
    pub world: Region,
    /// The loaded car.
    pub car: Car,
    /// Where the car starts and its heading.
    pub at: Vec3,
    pub heading: f32,
    /// The chase camera's kind (an entry of `ob_sim::chase::VIEW_ORDER`).
    pub camera_kind: u16,
    /// The Field Of View offset the chase camera is stepped with (radians).
    pub fov_offset: f32,
    /// The world clock the drive starts at (seconds; the sky cycle starts as it would be that long after a load);
    /// None: 1.0 s, as a track load starts it.
    pub clock: Option<f32>,
    /// The rain's lens drops as the start-up drew them; None: a fresh object's own.
    pub lens: Option<ob_sim::weather::LensSetup>,
}

/// What a tick reads from outside the world.
#[derive(Clone, Copy, Debug, Default)]
pub struct TickInputs {
    /// The player's driving controls for the tick.
    pub controls: Controls,
    /// The tick's dt (s).
    pub dt: f32,
}

/// What the rest of the game takes from a tick.
#[derive(Debug, Default)]
pub struct TickReport {
    /// The impacts and scrapes the tick's collision step posted, in order.
    pub contacts: ContactSounds,
    /// In a race: how its tick ended.
    pub race: Option<RaceTick>,
    /// In a race: the rest of what the tick produced (the sounds asked for, the scene's frame).
    pub events: Option<TickEvents>,
    /// A recorded tick's presses that took effect ([`World::replay_tick`], the run file's `ACT_*` bits).
    pub acts: u8,
}

/// What the AI racers and the route's triggers a race reads (`TickInput::ai`, `TickInput::route_triggers`).
pub struct RaceEnv {
    /// The AI racers' data.
    pub ai: Option<AiData>,
    /// The region's route triggers.
    pub route_triggers: RouteTriggers,
}

/// Free roam's state in the world and what its ticks read: the traffic, the career's encounters and outrun, the
/// free-roam racer's style manager and the event cameras. [`World::step`] runs them through a [`RoamSession`]: the
/// encounter frame, the career's side ([`RoamCareer`]), then the cars.
pub struct Roam {
    /// Free roam's traffic.
    pub traffic: Option<Traffic>,
    /// The career's random encounters and outrun (None in Quick Race's Free Run and the map editor's runs).
    pub encounters: Option<Encounters>,
    /// The free-roam racer's style manager (made at the first tick).
    pub style: Option<(ob_sim::drift::StyleManager, f32, f32, ob_sim::style::Misc)>,
    /// Free roam's event cameras.
    pub camera: Option<RaceCamera>,
    /// What the ticks read.
    pub env: RoamEnv,
}

/// What free roam's ticks read from outside the world (the race's [`RaceEnv`] and the session's [`RoamInput`]).
pub struct RoamEnv {
    /// The AI racers' data.
    pub ai: Option<AiData>,
    /// The region's route triggers.
    pub route_triggers: RouteTriggers,
    /// The style manager's trick definitions.
    pub tricks: Vec<ob_sim::drift::TrickDef>,
    /// The player's units option.
    pub metric: bool,
    /// A world challenge runs in the career's free roam: no outrun is offered or engaged.
    pub challenge: bool,
    /// Outrun Road Gap (`enh.outrun_road_gap`, opt-in, not native).
    pub outrun_road_gap: bool,
    /// The career's side; None: no career (the encounters see none, an outrun's end changes nothing outside).
    pub career: Option<Box<dyn RoamCareer + Send>>,
    /// Where the reset key puts the car ([`World::press`]); empty: the last saved place.
    pub resets: crate::explore::ResetRoads,
}

/// The career's side of free roam, between the encounter frame and the cars' step (the game's profile; a test's own).
pub trait RoamCareer {
    /// What the encounters read of the career this tick; None: no career profile (the encounters see none).
    fn view(&self) -> Option<CareerView>;
    /// The career's rules on the encounter frame (the outrun timer kept, an outrun's start and end: the inbox,
    /// Rachel's lines and the bank, with their draws on the shared generator `rng`). Returns a won outrun's bank for
    /// the race-over message.
    fn encounter_tick(&mut self, tick: EncounterTick, rng: &mut GameRng) -> Option<i32>;
    /// Right after [`RoamCareer::encounter_tick`], before the cars' step, with the encounter racers, the player's
    /// drive and the AI data at hand: the career's own changes to the racers (the game's opt-in Outrun Variety swaps
    /// a parked racer's car). None by default.
    fn encounter_racers(&mut self, _encounters: &mut Encounters, _drive: &Drive, _ai: &AiData) {}
}

/// The world's drive. It reads as the [`Drive`] (dereferences to it); the slot form is what a [`Session`] lends out.
pub struct DriveSlot(Option<Drive>);

impl DriveSlot {
    /// The drive itself.
    pub fn into_inner(self) -> Drive {
        self.0.expect("the world's drive")
    }
}

impl std::ops::Deref for DriveSlot {
    type Target = Drive;
    fn deref(&self) -> &Drive {
        self.0.as_ref().expect("the world's drive")
    }
}

impl std::ops::DerefMut for DriveSlot {
    fn deref_mut(&mut self) -> &mut Drive {
        self.0.as_mut().expect("the world's drive")
    }
}

/// The player's car and its world, and the race it runs in when there is one.
pub struct World {
    /// The drive state (the car, its world, the camera and the clocks).
    pub drive: DriveSlot,
    /// The race running (`World::start_race`), what it reads ([`RaceEnv`]) and the scene holding the cars.
    pub race: Option<Race>,
    pub race_env: Option<RaceEnv>,
    pub scene: Option<ShopRun>,
    pub crowd: Option<SceneCrowd>,
    /// The generator [`World::step`] draws on (the game lends its shared one, 0x7EA624).
    pub rng: GameRng,
    /// The options a race's tick reads.
    pub settings: RaceSettings,
    /// The race is over (its tick ended `RaceTick::Finished` and [`Race::finish`] ran): how it ended. The world then
    /// stands at its results; the race is kept as it ended.
    pub outcome: Option<crate::race::RaceOutcome>,
    /// The world's collision stamp counters (the pair list's order, the contact records' identities), lent to each
    /// [`World::step`]: only this world's collisions advance them, whatever other worlds share the process.
    pub stamps: CollisionStamps,
    /// Free roam's traffic, encounters and their state ([`World::from_roam`]); None: the player's car alone.
    pub roam: Option<Roam>,
}

/// A world taken apart ([`World::into_lent_parts`]).
pub struct LentParts {
    pub drive: Option<Drive>,
    pub race: Option<Race>,
    pub race_env: Option<RaceEnv>,
    pub roam: Option<Roam>,
    pub scene: Option<ShopRun>,
    pub crowd: Option<SceneCrowd>,
    pub rng: GameRng,
    pub settings: RaceSettings,
    /// The race is over: how it ended (its tick was `RaceTick::Finished`).
    pub outcome: Option<crate::race::RaceOutcome>,
    pub stamps: CollisionStamps,
}

/// The options a race's tick reads (`TickInput`'s), constant over a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RaceSettings {
    /// The player's Lap Info option (the race's lap snapshots).
    pub lap_info: bool,
    /// The player's camera option (`VIEW_ORDER` index before `min(4)`).
    pub camera: u8,
    /// The chase camera's Field Of View offset; None: the drive's own (`Drive::fov_offset`).
    pub fov_offset: Option<f32>,
    /// The nitrous purge setting the car's state takes.
    pub free_purge: bool,
}

impl Drive {
    /// A drive on `setup`'s region with its car placed at its start: its chase camera, state and props.
    pub fn new(setup: WorldSetup) -> Drive {
        let WorldSetup { region, world, car, at, heading, camera_kind, fov_offset, clock, lens } = setup;
        let chase = ChaseCamera::new(&car, camera_kind);
        let state = CarState::new(at, heading);
        let camera = chase.clone().update(&state, 0.0, fov_offset);
        let mut drive = Drive {
            region,
            world,
            car,
            car_id: CarId::new(),
            state,
            chase,
            fov_offset,
            camera,
            screen_flash: Default::default(),
            time_of_day: clock.map_or_else(TimeOfDay::default, |c| TimeOfDay::default().after(c - 1.0)),
            clock: clock.unwrap_or(1.0),
            world_clock: Default::default(),
            weather: lens.as_ref().map_or_else(ob_sim::weather::Weather::new, ob_sim::weather::Weather::with_lens),
            human_road: Default::default(),
            event_mover: 0,
            node_counts: (0, 0),
            props: Props::default(),
            posed: Default::default(),
            barriers: Default::default(),
            hydro: Default::default(),
            steer_ramp: Default::default(),
            placed_stamp: None,
            roam: Default::default(),
            impact: Default::default(),
        };
        drive.props = Props::new(&drive.world);
        drive
    }
}

impl World {
    /// A world with the player's car at `setup`'s start; `seed` starts its generator (`GameRng::seeded`).
    pub fn new(setup: WorldSetup, seed: u32) -> World {
        World {
            drive: DriveSlot(Some(Drive::new(setup))),
            race: None,
            race_env: None,
            scene: None,
            crowd: None,
            rng: GameRng::seeded(seed),
            settings: RaceSettings::default(),
            outcome: None,
            stamps: CollisionStamps::default(),
            roam: None,
        }
    }

    /// A world from a race the game's flow has set up (its drive, its race and what the race reads, the start scene
    /// and its characters, the shared generator and the collision stamp counters as the set-up left them).
    #[allow(clippy::too_many_arguments)]
    pub fn from_parts(
        drive: Drive,
        race: Race,
        env: RaceEnv,
        scene: Option<ShopRun>,
        crowd: Option<SceneCrowd>,
        rng: GameRng,
        stamps: CollisionStamps,
        settings: RaceSettings,
    ) -> World {
        World {
            drive: DriveSlot(Some(drive)),
            race: Some(race),
            race_env: Some(env),
            scene,
            crowd,
            rng,
            settings,
            outcome: None,
            stamps,
            roam: None,
        }
    }

    /// A world in free roam the game's flow has set up (its drive, the traffic and the encounters with what they read,
    /// a shop scene if one runs, the shared generator and the collision stamp counters as the set-up left them).
    #[allow(clippy::too_many_arguments)]
    pub fn from_roam(
        drive: Drive,
        roam: Roam,
        scene: Option<ShopRun>,
        crowd: Option<SceneCrowd>,
        rng: GameRng,
        stamps: CollisionStamps,
        settings: RaceSettings,
    ) -> World {
        World {
            drive: DriveSlot(Some(drive)),
            race: None,
            race_env: None,
            scene,
            crowd,
            rng,
            settings,
            outcome: None,
            stamps,
            roam: Some(roam),
        }
    }

    /// A world lent the game's state for one of its ticks ([`World::step_lent`]): the drive slot as the game holds it
    /// (a menu or a free roam with no drive yet steps only what needs none), in a race or the menus what their ticks
    /// read (`env`, the race in [`World::race`]), in free roam its state (`roam`), and the collision stamps left to
    /// the caller's lend. [`World::into_lent_parts`] hands everything back.
    pub fn lend(
        drive: Option<Drive>,
        (race, env): (Option<Race>, Option<RaceEnv>),
        roam: Option<Roam>,
        (scene, crowd): (Option<ShopRun>, Option<SceneCrowd>),
        rng: GameRng,
        settings: RaceSettings,
    ) -> World {
        World {
            drive: DriveSlot(drive),
            race,
            race_env: env,
            scene,
            crowd,
            rng,
            settings,
            outcome: None,
            stamps: CollisionStamps::default(),
            roam,
        }
    }

    /// The world's parts handed back, the drive slot as it is ([`World::lend`]'s).
    pub fn into_lent_parts(self) -> LentParts {
        LentParts {
            drive: self.drive.0,
            race: self.race,
            race_env: self.race_env,
            roam: self.roam,
            scene: self.scene,
            crowd: self.crowd,
            rng: self.rng,
            settings: self.settings,
            outcome: self.outcome,
            stamps: self.stamps,
        }
    }

    /// The world's parts handed back ([`World::from_parts`]'s, the outcome last).
    #[allow(clippy::type_complexity)]
    pub fn into_parts(
        self,
    ) -> (
        Drive,
        Option<Race>,
        Option<RaceEnv>,
        Option<ShopRun>,
        Option<SceneCrowd>,
        GameRng,
        CollisionStamps,
        Option<crate::race::RaceOutcome>,
    ) {
        (self.drive.into_inner(), self.race, self.race_env, self.scene, self.crowd, self.rng, self.stamps, self.outcome)
    }

    /// Run `race` from here: its ticks go through the session ([`Session::step`]).
    pub fn start_race(&mut self, race: Race, env: RaceEnv) {
        self.race = Some(race);
        self.race_env = Some(env);
    }

    /// What the run file's writer ([`crate::stream::Streamer`]) reads of the world after a tick.
    pub fn stream_in(&self) -> crate::stream::StreamIn<'_> {
        use crate::stream::{StreamIn, WorldView};
        let drive = Some(&*self.drive);
        let world = match self.race.as_ref() {
            // Over: the results stand over the race as it ended.
            Some(race) if self.outcome.is_some() => WorldView::Menu { results: true, race: Some(race) },
            Some(race) => WorldView::Race { race, drive },
            None => WorldView::Roam {
                drive,
                traffic: self.roam.as_ref().and_then(|r| r.traffic.as_ref()),
                street: self
                    .roam
                    .iter()
                    .flat_map(|r| r.encounters.iter())
                    .flat_map(|e| e.cars.iter().map(|c| (&*c.car, &c.state)))
                    .collect(),
            },
        };
        StreamIn { world, sound: false, root: Some(self.root_hash()) }
    }

    /// What the state hash reads of the world ([`crate::state_hash`]: the same view the game builds of its own).
    pub fn state_view(&self) -> crate::state_hash::StateView<'_> {
        crate::state_hash::StateView {
            rng: self.rng.0,
            drive: Some(&*self.drive),
            race: self.race.as_ref(),
            scene_frame: self.scene.as_ref().map(|s| s.frame),
            roam_traffic: self.roam.as_ref().filter(|_| self.race.is_none()).and_then(|r| r.traffic.as_ref()),
            roam_encounters: self.roam.as_ref().filter(|_| self.race.is_none()).and_then(|r| r.encounters.as_ref()),
        }
    }

    /// The root hash of the world now ([`crate::state_hash::root_of`]): what a run file's `H` record carries.
    pub fn root_hash(&self) -> u64 {
        crate::state_hash::root_of(&self.state_view())
    }

    /// The world's state now; None while a scene is playing or a replay is watched, and in free roam while the
    /// encounter racers' cars are still loading.
    pub fn snapshot(&self) -> Option<WorldSnapshot> {
        WorldSnapshot::take(
            &self.drive,
            self.race.as_ref(),
            self.scene.is_some() || self.crowd.is_some(),
            &self.rng,
            self.stamps,
            self.settings,
            self.outcome.as_ref(),
            self.roam.as_ref(),
        )
    }

    /// The world's setup, as a snapshot names it (`WorldSnapshot::setup`).
    pub fn setup_key(&self) -> crate::replay::snapshot::SetupKey {
        crate::replay::snapshot::SetupKey::of(&self.drive, self.race.as_ref(), self.roam.as_ref())
    }

    /// The state of `snapshot` put back (a world built from the same setup, with the same race started); refused,
    /// with what differs, for a world of another setup.
    pub fn restore(&mut self, snapshot: &WorldSnapshot) -> Result<(), String> {
        snapshot.fits(&self.setup_key())?;
        snapshot.restore(
            &mut self.drive,
            self.race.as_mut(),
            &mut self.rng,
            &mut self.stamps,
            &mut self.settings,
            &mut self.outcome,
            self.roam.as_mut(),
        );
        Ok(())
    }

    /// One tick of the player's car on its own: the step, the world clock and the saved places. The tick's
    /// collisions number their pairs and records from the world's own counters ([`World::stamps`]).
    pub fn step(&mut self, input: &TickInputs) -> TickReport {
        self.step_with(input, None)
    }

    /// [`World::step`] with the career's side of free roam lent for the tick (`career`, in place of
    /// [`RoamEnv::career`]).
    pub fn step_with(&mut self, input: &TickInputs, career: Option<&mut dyn RoamCareer>) -> TickReport {
        let mut stamps = self.stamps;
        let report = ob_sim::drive::with_collision_stamps(&mut stamps, || {
            if self.race.is_some() {
                return self.step_race(input);
            }
            if self.roam.is_some() {
                return self.step_roam(input, career);
            }
            let mut report = TickReport::default();
            step_drive(&mut self.drive, input, &mut self.rng, &mut report.contacts);
            report
        });
        self.stamps = stamps;
        report
    }
}

impl World {
    /// One tick of a race; at its end the race's end on the world's side ([`Race::finish`], the outcome the game's
    /// post-race screens read). With no race, or a race over, the menus' tick: no race update, the race's ending
    /// scene if one plays.
    fn step_race(&mut self, input: &TickInputs) -> TickReport {
        let env = self.race_env.as_ref().expect("a race with its environment");
        let racing = self.race.is_some() && self.outcome.is_none();
        let own_fov = || self.drive.0.as_ref().map_or(0.0, |d| d.fov_offset);
        let tick = TickInput {
            dt: input.dt,
            world: if racing { WorldMode::Race } else { WorldMode::Menus },
            controls: input.controls,
            lap_info: self.settings.lap_info,
            camera: self.settings.camera,
            fov_offset: self.settings.fov_offset.unwrap_or_else(own_fov),
            free_purge: self.settings.free_purge,
            ai: env.ai.as_ref(),
            route_triggers: &env.route_triggers,
            roam: None,
        };
        let mut s = Session {
            drive: &mut self.drive.0,
            race: if racing { self.race.as_mut() } else { None },
            scene: &mut self.scene,
            crowd: &mut self.crowd,
            rng: &mut self.rng,
        };
        let (mut events, _) = s.step(&tick);
        let contacts = std::mem::take(&mut events.contacts);
        if let (Some(RaceTick::Finished { time }), Some(race)) = (events.race, self.race.as_mut()) {
            self.outcome = Some(race.finish(time));
        }
        TickReport { contacts, race: events.race, events: Some(events), acts: 0 }
    }
}

impl World {
    /// One tick of the game's own ([`World::lend`]): [`World::step`]'s tick of a race or of free roam (with the
    /// career's side `career`, the game's profile), and the menus' when the world was lent neither. Its collisions
    /// number from the stamps the caller has lent ([`ob_sim::drive::with_collision_stamps`]: the game's update lends
    /// its session's around the whole tick), not from [`World::stamps`].
    pub fn step_lent(&mut self, input: &TickInputs, career: &mut dyn RoamCareer) -> TickReport {
        if self.roam.is_some() { self.step_roam(input, Some(career)) } else { self.step_race(input) }
    }

    /// A frame of the scene holding the cars outside a tick (a scene's start, its skip): `Session::scene_frame`.
    pub fn scene_frame(&mut self, dt: f32) -> Option<crate::session::SceneTick> {
        let camera = self.settings.camera;
        let mut s = Session {
            drive: &mut self.drive.0,
            race: self.race.as_mut(),
            scene: &mut self.scene,
            crowd: &mut self.crowd,
            rng: &mut self.rng,
        };
        s.scene_frame(dt, camera)
    }

    /// One tick of free roam, as the game's update runs it: the session's first phase (the world's animations, the
    /// director's draw, the event cameras' slow motion and the encounter frame), the career's side on the encounter
    /// frame ([`RoamCareer::encounter_tick`]), then the second phase (a won outrun's bank, the player's car, the
    /// encounter racers, the traffic and the style manager) on the tick's dt under the slow motion. A shop scene's
    /// frame runs in place of both phases; its end is the caller's ([`TickReport::events`]).
    fn step_roam(&mut self, input: &TickInputs, lent: Option<&mut dyn RoamCareer>) -> TickReport {
        let own_fov = || self.drive.0.as_ref().map_or(0.0, |d| d.fov_offset);
        let fov_offset = self.settings.fov_offset.unwrap_or_else(own_fov);
        let settings = self.settings;
        let Roam { traffic, encounters, style, camera, env } = self.roam.as_mut().expect("free roam");
        let RoamEnv { ai, route_triggers, tricks, metric, challenge, outrun_road_gap, career, resets: _ } = env;
        let mut career: Option<&mut dyn RoamCareer> = match lent {
            Some(c) => Some(c),
            None => career.as_deref_mut().map(|c| c as &mut dyn RoamCareer),
        };
        let roam_input = |career: &Option<&mut dyn RoamCareer>| RoamInput {
            career: career.as_ref().and_then(|c| c.view()),
            tricks,
            metric: *metric,
            challenge: *challenge,
            outrun_road_gap: *outrun_road_gap,
        };
        let (ai, route_triggers): (Option<&AiData>, &RouteTriggers) = (ai.as_ref(), route_triggers);
        fn tick<'a>(
            dt: f32,
            controls: ob_sim::drive::Controls,
            settings: RaceSettings,
            fov_offset: f32,
            (ai, route_triggers): (Option<&'a AiData>, &'a RouteTriggers),
            roam: &'a RoamInput<'a>,
        ) -> TickInput<'a> {
            TickInput {
                dt,
                world: WorldMode::Explore,
                controls,
                lap_info: settings.lap_info,
                camera: settings.camera,
                fov_offset,
                free_purge: settings.free_purge,
                ai,
                route_triggers,
                roam: Some(roam),
            }
        }
        let data = (ai, route_triggers);
        let mut s = RoamSession {
            world: Session {
                drive: &mut self.drive.0,
                race: None,
                scene: &mut self.scene,
                crowd: &mut self.crowd,
                rng: &mut self.rng,
            },
            encounters,
            traffic,
            roam_style: style,
            roam_camera: camera,
        };
        let first = roam_input(&career);
        let mut events = s.step(&tick(input.dt, input.controls, settings, fov_offset, data, &first));
        let mut contacts = std::mem::take(&mut events.contacts);
        if let Some(frame) = events.encounters {
            let world_dt = events.roam_dt.unwrap_or(input.dt);
            let bank = career.as_mut().and_then(|c| c.encounter_tick(frame, s.world.rng));
            if let (Some(c), Some(e), Some(d), Some(ai)) =
                (career.as_mut(), s.encounters.as_mut(), s.world.drive.as_ref(), ai)
            {
                c.encounter_racers(e, d, ai);
            }
            let second = roam_input(&career);
            let later = s.step_roam(&tick(world_dt, input.controls, settings, fov_offset, data, &second), bank);
            contacts.append(later.contacts);
            events.sounds.extend(later.sounds);
        }
        TickReport { contacts, race: None, events: Some(events), acts: 0 }
    }
}

/// A tick of the player's car with nothing else on the road (free roam without traffic or encounters): the car's near
/// list cleared, the drive's step (the car, the chase view, the world clock) and the racer's saved places. `rng` is the
/// generator the rain draws on and `sounds` the queue the collision step posts its impacts to.
pub fn step_drive(d: &mut Drive, input: &TickInputs, rng: &mut GameRng, sounds: &mut ContactSounds) {
    d.state.near.clear();
    d.step(input.controls, input.dt, rng, sounds);
    d.roam.save_place(&d.state, &d.world);
}
