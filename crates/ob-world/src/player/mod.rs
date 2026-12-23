use glam::Vec3;
use ob_assets::car::Car;
use ob_assets::world::{BarrierSetup, World};
use ob_core::draw::camera::Camera;
use ob_sim::chase::ChaseCamera;
use ob_sim::drive::{CarState, Controls};
use ob_sim::sky::TimeOfDay;
use ob_sim::smackable::Props;

use crate::draw_id::CarId;
use crate::progress::Progress;

mod camera;
mod clock;
mod input;
mod step;
pub use camera::{Impact, lift_car};
pub use step::world_steps;

/// A loaded region with the player's car in it.
pub struct Drive {
    pub region: String,
    pub world: World,
    pub car: Car,
    /// The car's id (its renderer: `RenderState.cars[car_id]`; the
    /// world's renderer is `RenderState.world`).
    pub car_id: CarId,
    pub state: CarState,
    pub chase: ChaseCamera,
    /// The Field Of View offset the chase camera is stepped with (radians):
    /// the tick's (`sim::TickSettings`, set as each tick starts), the
    /// settings' at the drive's load.
    pub fov_offset: f32,
    pub camera: Camera,
    /// Effect controller slot 0 as the NIS SCREEN_FLASH drives it
    /// (0x5DBD80(1), drawn by the tint pass 0x5C7870). The session's scene
    /// phase steps it, so it stays with the simulation state.
    pub screen_flash: ob_sim::screen_flash::ScreenFlash,
    /// The sky cycle (0x60FAB0) and the world clock it reads (0x7FB718:
    /// 1.0 s at track load).
    pub time_of_day: TimeOfDay,
    pub clock: f32,
    pub world_clock: ob_sim::ai::encounter_controller::WorldClock,
    /// The rain (the view's weather object, `ob_sim::weather`).
    pub weather: ob_sim::weather::Weather,
    /// The human controller's road node and walk (0x42CAA0 → 0x42A190,
    /// traced) and its entry counts (0x411490, 0x40F180) since the drive began.
    pub human_road: ob_sim::ai::route::HumanRoad,
    /// Free roam's crash / jump camera mover type when its shot is drawn
    /// (Camera_Factory 0x0F / 0x10; 0 none), set by `event_shot`.
    pub event_mover: u32,
    pub node_counts: (u32, u32),
    /// Knock-over props, and every knocked one's pose for the renderer
    /// (kept, so a new renderer gets them too).
    pub props: Props,
    pub posed: std::collections::HashMap<usize, glam::Mat4>,
    /// What the track's barriers are set up for (0x578070).
    pub barriers: BarrierSetup,
    /// The human input's hydraulics (0x407400, 0x4078A0).
    pub hydro: ob_sim::hydraulics::Controller,
    /// Keyboard Steering's ramp on the digital steer (`Game::kb_steer_controls`).
    pub steer_ramp: ob_sim::pad::ramp::SteerRamp,
    /// The world tick of the car's last stamped placement (car +0x974;
    /// the hold +0x978 is `racer_reset::PLACE_HOLD`), None when the last
    /// placement was not stamped (0x5FBD70 / 0x5FBEE0 with the flag clear
    /// write +0x974 = 0).
    pub placed_stamp: Option<u32>,
    /// The free-roam racer's saved places (racer +0xBC / +0xC0, saved each
    /// update by 0x602AEE as in a race; `Progress::save_place`); a new
    /// drive-in starts them empty.
    pub roam: Progress,
    /// The player's impact shake (0x865360 slot 0) and what the cameras
    /// read of the world with it (`camera::Impact`).
    pub impact: Impact,
}

impl Drive {
    pub fn place(&mut self, at: Vec3, heading: f32) {
        self.place_body(at, heading);
        // A new chase mover (0x5FA830 with its reset flag) clears the
        // shake slots (0x5729F0).
        self.impact.shake = Default::default();
        self.chase = ChaseCamera::new(&self.car, self.chase.kind());
        self.chase_view(0.0);
    }

    /// A stamped placement of the human's car (the reset key 0x6009B0, a
    /// race's blocked road 0x5FBE10): `Car_PlaceAt` / `Car_PlaceOnRoad` →
    /// 0x5F52D0 keep the player's camera mover and re-aim it
    /// (**verified**, 0x5F5414…0x5F546E: player +0x238 vt+0x38 = 0x445B20
    /// sets every ease of the mover — eye, look-at, field of view, lean,
    /// chase direction — to its current target with its slope, and idles
    /// it; then vt+0x14 the look-back again). The targets are the last
    /// frame's, so the next update eases from the old chase direction to
    /// the new heading: the swing of about 0.3 s **observed** under Wine,
    /// no cut. The clone restarts the acceleration history (the jump of
    /// the velocity is no acceleration; **inferred**, as `resume`). Then
    /// the stamp ([`Drive::stamp_placement`]).
    pub fn place_reset(&mut self, at: Vec3, heading: f32) {
        self.place_body(at, heading);
        self.impact.shake = Default::default();
        self.chase.settle();
        self.chase_view(0.0);
    }

    fn place_body(&mut self, at: Vec3, heading: f32) {
        let road = self.world.road_height_below(at + Vec3::Z * 3.0).unwrap_or(at.z);
        // The car keeps its own barrier groups (its collision context's
        // list, set by the car set-up 0x604270).
        let barriers = std::mem::take(&mut self.state.ground.barriers);
        // The racer's settings stay: its transmission (racer +0x20, the
        // input's mode +0x2C0) and the race start's hold (+0x2B4) belong to
        // the driver, not the car's placement.
        let (manual, held, stability_off, drift_event) = (self.state.manual, self.state.held, self.state.stability_off, self.state.drift_event);
        // Set on its four wheels' ground as the racer set-up does
        // (0x604270 → 0x5F5020 → 0x5F4A00).
        self.state = CarState::placed(&self.car.car_type, &self.world, Vec3::new(at.x, at.y, road), heading);
        self.state.ground.barriers = barriers;
        self.state.manual = manual;
        self.state.held = held;
        self.state.stability_off = stability_off;
        self.state.drift_event = drift_event;
        // A placement without the stamp flag clears +0x974 (0x5FBDF2).
        self.placed_stamp = None;
    }

    /// A placement with the stamp flag (0x5FBD70 at 0x5FBDD9 / 0x5FBEE0
    /// → 0x5EBF80): car +0x974 = the sim clock, +0x978 the 2 s hold: the
    /// reset key's gate, and for the hold the car is ghosted against the
    /// other cars (0x5EBFB0, `CarState::ghost_timer`) and drawn blinking
    /// (0x60D500, `racer_reset::PlaceBlink`).
    pub fn stamp_placement(&mut self) {
        self.placed_stamp = Some(self.world_clock.tick);
        self.state.ghost_timer = ob_sim::racer_reset::PLACE_HOLD;
    }

    pub fn step(
        &mut self,
        controls: Controls,
        dt: f32,
        rng: &mut ob_core::game_rng::GameRng,
        sounds: &mut ob_sim::drive::ContactSounds,
    ) {
        let world_sample = self.state.begin_world_update(dt);
        let steps = world_steps(dt);
        for _ in 0..steps {
            self.posed.extend(self.state.step_with_props(
                &self.car,
                &self.world,
                &mut self.props,
                controls,
                dt / steps as f32,
                sounds,
            ));
        }
        self.state.finish_world_update(world_sample);
        self.impact_trigger();
        self.chase_view(dt);
        self.tick_clock(dt, rng);
    }

    /// The car's footprint for a free view of the car (held still).
    pub fn hold(&mut self, dt: f32, rng: &mut ob_core::game_rng::GameRng) {
        self.chase_view(dt);
        self.tick_clock(dt, rng);
    }
}
