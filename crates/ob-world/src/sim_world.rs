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
use crate::player::Drive;
use crate::replay::snapshot::WorldSnapshot;
use crate::session::{RaceTick, Session, TickEvents, TickInput, WorldMode};
use crate::{AiData, Race, SceneCrowd, ShopRun};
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
}

/// What the AI racers and the route's triggers a race reads (`TickInput::ai`, `TickInput::route_triggers`).
pub struct RaceEnv {
    /// The AI racers' data.
    pub ai: Option<AiData>,
    /// The region's route triggers.
    pub route_triggers: RouteTriggers,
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
    /// The generator [`World::step`] draws on (the rain's gusts and lens drops). The game steps with its shared
    /// generator ([`step_drive`]) until the races move into the crate.
    pub rng: GameRng,
    /// The options a race's tick reads.
    pub settings: RaceSettings,
    /// The race is over (its tick ended `RaceTick::Finished` and [`Race::finish`] ran): how it ended. The world then
    /// stands at its results; the race is kept as it ended.
    pub outcome: Option<crate::race::RaceOutcome>,
    /// The world's collision stamp counters (the pair list's order, the contact records' identities), lent to each
    /// [`World::step`]: only this world's collisions advance them, whatever other worlds share the process.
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
            None => WorldView::Roam { drive, traffic: None, street: Vec::new() },
        };
        StreamIn { world, sound: false, root: None }
    }

    /// The world's state now; None while a scene is playing or a replay is watched.
    pub fn snapshot(&self) -> Option<WorldSnapshot> {
        WorldSnapshot::take(
            &self.drive,
            self.race.as_ref(),
            self.scene.is_some() || self.crowd.is_some(),
            &self.rng,
            self.stamps,
            self.settings,
            self.outcome.as_ref(),
        )
    }

    /// The world's setup, as a snapshot names it (`WorldSnapshot::setup`).
    pub fn setup_key(&self) -> crate::replay::snapshot::SetupKey {
        crate::replay::snapshot::SetupKey::of(&self.drive, self.race.as_ref())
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
        );
        Ok(())
    }

    /// One tick of the player's car on its own: the step, the world clock and the saved places. The tick's
    /// collisions number their pairs and records from the world's own counters ([`World::stamps`]).
    pub fn step(&mut self, input: &TickInputs) -> TickReport {
        let mut stamps = self.stamps;
        let report = ob_sim::drive::with_collision_stamps(&mut stamps, || {
            if self.race.is_some() {
                return self.step_race(input);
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
    /// One tick of a race (the session's, as the game's update runs it); at its end the race's end on the world's
    /// side ([`Race::finish`], the game's `finish_race` before its screens). A race over stands: its ticks run the
    /// results' world (the menus' tick: no race update).
    fn step_race(&mut self, input: &TickInputs) -> TickReport {
        let env = self.race_env.as_ref().expect("a race with its environment");
        let tick = TickInput {
            dt: input.dt,
            world: if self.outcome.is_some() { WorldMode::Menus } else { WorldMode::Race },
            controls: input.controls,
            lap_info: self.settings.lap_info,
            camera: self.settings.camera,
            fov_offset: self.settings.fov_offset.unwrap_or(self.drive.fov_offset),
            free_purge: self.settings.free_purge,
            ai: env.ai.as_ref(),
            route_triggers: &env.route_triggers,
        };
        let mut s = Session {
            drive: &mut self.drive.0,
            race: if self.outcome.is_some() { None } else { self.race.as_mut() },
            scene: &mut self.scene,
            crowd: &mut self.crowd,
            rng: &mut self.rng,
        };
        let (mut events, _) = s.step(&tick);
        let contacts = std::mem::take(&mut events.contacts);
        if let (Some(RaceTick::Finished { time }), Some(race)) = (events.race, self.race.as_mut()) {
            self.outcome = Some(race.finish(time));
        }
        TickReport { contacts, race: events.race, events: Some(events) }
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
