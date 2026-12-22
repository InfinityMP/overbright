//! What the skid marks' lay reads of a car's wheels (0x59DBC0), from the
//! state the world update left.
use super::force::{wheel_hub_arm, wheel_hub_velocity};
use super::*;

impl CarState {
    /// Each wheel as the lay reads it ([`crate::skidmarks::WheelIn`]): the
    /// tyre flags and load the last sub-step left, the wheel matrix's
    /// translation (the hub: rest point plus the compression, the same
    /// arm 0x5A8A1D measures the hub's velocity on) and its y row (the
    /// axle, the front ones turned by their steer angle: observed in the
    /// original's wheel +0x70 matrix at full lock, 2026-12-21), and the
    /// world velocity there (+0xF0; **inferred** the hub's, as the force
    /// pass takes it).
    pub fn skid_wheels(&self, car: &Car) -> [crate::skidmarks::WheelIn; 4] {
        let table = &car.car_type.wheels;
        let rot = self.body_rows();
        let com_local = Vec3::from(car.car_type.handling.centre_of_mass);
        let com = self.com_world(com_local);
        std::array::from_fn(|i| {
            let w = &self.wheels[i];
            let arm = wheel_hub_arm(rot, self.mount(table[i].position, i), com_local, w.compression);
            let angle = if i < 2 { self.front_wheel_angle(table, i) } else { 0.0 };
            let (sa, ca) = ob_core::detmath::sin_cos(angle);
            crate::skidmarks::WheelIn {
                sliding: w.sliding,
                circle: w.circle,
                load: w.load,
                on_ground: w.on_ground,
                masked: false,
                velocity: wheel_hub_velocity(self.velocity, self.spin, arm),
                axle: rot * Vec3::new(-sa, ca, 0.0),
                hub: com + arm,
                width: table[i].width,
                surface: w.surface,
            }
        })
    }
}
