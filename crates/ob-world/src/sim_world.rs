//! The world's one step for the player's car: `World::new(setup, seed)` and `World::step(&TickInputs) -> TickReport`.

use glam::Vec3;
use ob_assets::car::Car;
use ob_assets::world::World as Region;
use ob_core::game_rng::GameRng;
use ob_sim::chase::ChaseCamera;
use ob_sim::drive::{CarState, ContactSounds, Controls};
use ob_sim::sky::TimeOfDay;
use ob_sim::smackable::Props;

use crate::draw_id::CarId;
use crate::player::Drive;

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
}

/// The player's car and its world.
pub struct World {
    /// The drive state (the car, its world, the camera and the clocks).
    pub drive: Drive,
    /// The generator [`World::step`] draws on (the rain's gusts and lens drops). The game steps with its shared
    /// generator ([`step_drive`]) until the races move into the crate.
    pub rng: GameRng,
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
        World { drive: Drive::new(setup), rng: GameRng::seeded(seed) }
    }

    /// One tick of the player's car on its own: the step, the world clock and the saved places.
    pub fn step(&mut self, input: &TickInputs) -> TickReport {
        let mut report = TickReport::default();
        step_drive(&mut self.drive, input, &mut self.rng, &mut report.contacts);
        report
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
