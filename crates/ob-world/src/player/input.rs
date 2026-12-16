//! The player's driving controls as the tick's input phase finishes them on the drive's own state: the opt-in
//! Keyboard Steering ramp and the hydraulics (the game's `Game::tick_input` and a headless world loop both call these,
//! in this order).
use super::Drive;
use ob_sim::drive::Controls;

impl Drive {
    /// Keyboard Steering (an opt-in extra, `PadOptions::kb_steer`): a steer key or d-pad (`held`) ramps the digital
    /// steer in and out on the fixed tick (`ob_sim::pad::ramp`). A stick or a wheel steering, or the original level
    /// (`times` None): the value stays as the driving input made it.
    pub fn steer_ramp_controls(
        &mut self,
        mut controls: Controls,
        times: Option<(f32, f32)>,
        held: u64,
        dt: f32,
    ) -> Controls {
        let target = ob_sim::pad::ramp::digital_target(held);
        let Some(times) = times.filter(|_| controls.wheel.is_none()) else {
            self.steer_ramp.reset();
            return controls;
        };
        // No digital key: the ramp lets go toward 0 unless a stick is off
        // its rest (the analog rest reads 1/128), which then steers.
        if target == 0.0 && (controls.steer.abs() > 0.02 || self.steer_ramp.value == 0.0) {
            self.steer_ramp.reset();
            return controls;
        }
        controls.steer = self.steer_ramp.step(target, times, dt);
        controls
    }

    /// The human input's hydraulics for the tick (0x4078A0's events, then 0x407400) at the car's hydraulics `level`
    /// (car record +0x581): the keyboard's throttle / brake keys are its up / down axis, the steering keys left /
    /// right (`held`). A mode on drops the throttle, brake and steering.
    pub fn hydraulics_controls(&mut self, mut controls: Controls, level: u8, held: u64, dt: f32) -> Controls {
        use ob_sim::pad::act;
        let on = |a: u8| held & (1u64 << a) != 0;
        let keys = ob_sim::hydraulics::Keys {
            bounce: on(act::HYD_BOUNCE),
            pressure: on(act::HYD_PRESSURE),
            ud: ob_sim::hydraulics::axis(on(act::THROTTLE), on(act::BRAKE)),
            lr: ob_sim::hydraulics::axis(on(act::STEER_LEFT), on(act::STEER_RIGHT)),
        };
        let race = self.car.car_type.handling.race;
        let ctx = ob_sim::hydraulics::Context {
            barred: race.drift() || race.street_x(),
            mph: self.state.velocity.length() * 2.237,
            states: self.state.hydraulics.state,
        };
        controls.hydraulics = self.hydro.update(level, keys, &ctx, dt);
        if self.hydro.holds_driving() {
            controls.throttle = 0.0;
            controls.brake = 0.0;
            controls.steer = 0.0;
        }
        controls
    }
}
