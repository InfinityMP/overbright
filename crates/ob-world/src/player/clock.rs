use glam::Vec3;
use ob_sim::sky::TimeOfDay;

use super::Drive;

impl Drive {
    /// A world load's clock: 0x576D00 (from the world object's ctor
    /// 0x5FF4A0 and dtor 0x5FF700) sets the tick 0x865188 to 4000, the
    /// clock 0x7FB718 to 1.0 s, and the unload 0x5815D0 resets the sky
    /// cycle (0x60F750). A drive-in that keeps this drive (same region and
    /// car) is a load in the game all the same (the race's track switch
    /// 0x581830 → 0x5815D0 → 0x60A9B0 → 0x5FF700, then World_Start), so it
    /// starts them as a new drive does. Observed under Wine: resuming a
    /// career read 1.93 s on the first in-world frame.
    pub fn restart_clock(&mut self, start: Option<f32>) {
        self.clock = start.unwrap_or(1.0);
        self.world_clock = Default::default();
        // The human controller is rebuilt with the world (node +0x0C 0,
        // way flag 1: 0x40F630).
        self.human_road = Default::default();
        self.time_of_day = start.map_or_else(TimeOfDay::default, |c| TimeOfDay::default().after(c - 1.0));
        ob_sim::weather::set_clock(&self.world, self.clock);
    }

    /// `rng`: the shared generator (0x7EA624) the rain's gusts and lens
    /// drops draw from (0x6136C0, 0x614100), stepped here on the
    /// fixed update.
    pub fn tick_clock(&mut self, dt: f32, rng: &mut ob_core::game_rng::GameRng) {
        self.world_clock.finish_update(dt);
        // 0x5728D0 (0x5814C2): the shake steps once a world frame, after
        // the cameras.
        self.impact.shake.step(dt);
        self.clock += dt;
        self.time_of_day.update(self.clock, dt);
        ob_sim::weather::set_clock(&self.world, self.clock);
        let frame = self.weather_frame();
        self.weather.update(&self.world, &frame, dt, rng);
    }

    /// The camera and car as the weather object reads them (the camera's
    /// velocity, camera +0x1E0, taken as the car's: **inferred**).
    pub fn weather_frame(&self) -> ob_sim::weather::Frame {
        ob_sim::weather::Frame {
            camera: self.camera.position,
            camera_forward: self.camera.forward(),
            camera_velocity: self.state.velocity,
            car: self.state.position,
            forward: self.state.orientation * Vec3::X,
            clock: self.clock,
        }
    }
}
