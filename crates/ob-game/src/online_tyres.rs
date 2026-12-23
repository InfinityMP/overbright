//! What another player's tyres are doing (online play), for their smoke and their sound: a pose says how a car moves, its
//! engine's speed and its gear, not how its tyres slip, so that is worked out here from the car's own handling record.
//! Across the wheel it is the hub's speed sideways, as the game's tyres have it; along the wheel it is how much faster
//! the driven wheels turn through the gears than the car rolls. **Inferred**, not sent: the first moments after a gear
//! change (the clutch is open) and an engine near idle count as gripping, and a wheel locked by the brakes while the car
//! goes straight on is not seen.
//!
//! The result goes into the render-only state's wheels (`exported_slip`, `lateral_slip`), which the game's own ground
//! effects (`GroundFx`) and tyre sounds (`skid_input`) read as they read a rival's.

use crate::*;
use std::collections::BTreeMap;

/// Tyres are worked out for cars within the range the game's tyre smoke has (0x5F5740: 150 m), the nearest this many.
const RANGE_M: f32 = 150.0;
const TYRES_MAX: usize = 6;
/// The clutch is taken as closed this long after a gear change, seconds.
const CLUTCH_S: f64 = 0.35;
/// Engine speeds this little over idle say nothing about the wheels, rpm.
const OVER_IDLE_RPM: f32 = 1200.0;
/// A slip under this is a gripping tyre (0x7FC704), m/s.
const GRIPS: f32 = 0.5;

/// One car's last drawn moment.
#[derive(Clone, Copy)]
struct Seen {
    at: f64,
    heading: f32,
    /// Turning, radians a second.
    turn: f32,
    gear: i8,
    geared: f64,
}

/// The nearest other players' tyres; each keeps its place while it stays near, so its smoke stays its own.
#[derive(Default)]
pub(crate) struct Tyres {
    slots: [Option<u32>; TYRES_MAX],
    seen: BTreeMap<u32, Seen>,
}

/// What the pose says of the driving.
#[derive(Clone, Copy)]
pub(crate) struct Driven {
    pub rpm: f32,
    pub throttle: f32,
    /// -1 reverse, 0 neutral, 1.. gears.
    pub gear: i8,
}

impl Tyres {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The player in each place.
    pub fn slots(&self) -> &[Option<u32>; TYRES_MAX] {
        &self.slots
    }

    /// Chooses the places: `near` is each drawn car's distance.
    pub fn choose(&mut self, near: &[(u32, f32)]) {
        let at = |id: u32| near.iter().find(|n| n.0 == id).map(|n| n.1);
        for s in &mut self.slots {
            *s = s.filter(|id| at(*id).is_some_and(|d| d <= RANGE_M * 1.1));
        }
        let mut rest: Vec<_> = near.iter().filter(|n| n.1 <= RANGE_M && !self.slots.contains(&Some(n.0))).collect();
        rest.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        for (s, n) in self.slots.iter_mut().filter(|s| s.is_none()).zip(rest) {
            *s = Some(n.0);
        }
        self.seen.retain(|id, _| self.slots.contains(&Some(*id)));
    }

    /// Sets the wheels of `id`'s state at `now`; `ground` gives the height and surface under a point.
    pub fn set(
        &mut self,
        id: u32,
        now: f64,
        car: &Car,
        state: &mut CarState,
        driven: Driven,
        mut ground: impl FnMut(Vec3) -> Option<(f32, u8)>,
    ) {
        let heading = state.heading();
        let fresh = Seen { at: now, heading, turn: 0.0, gear: driven.gear, geared: now };
        let seen = self.seen.entry(id).or_insert(fresh);
        let dt = (now - seen.at) as f32;
        if dt > 0.5 {
            *seen = fresh;
        } else if dt > 0.0 {
            let by = (heading - seen.heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            // Eased over a twentieth of a second: the poses between two updates turn evenly, the updates do not.
            seen.turn += ((by / dt).clamp(-4.0, 4.0) - seen.turn) * (1.0 - (-dt / 0.05).exp());
            seen.heading = heading;
            seen.at = now;
        }
        if seen.gear != driven.gear {
            seen.gear = driven.gear;
            seen.geared = now;
        }
        let turn = seen.turn;
        let closed = now - seen.geared >= CLUTCH_S;
        let h = &car.car_type.handling;
        let (rows, com) = (glam::Mat3::from_quat(state.orientation), Vec3::from(h.centre_of_mass));
        for i in 0..4 {
            let spec = &car.car_type.wheels[i];
            let arm = rows * (spec.position - com);
            let hub = state.velocity + Vec3::new(-turn * arm.y, turn * arm.x, 0.0);
            let steer = if i < 2 { state.steer_degrees.to_radians() } else { 0.0 };
            let forward = rows * Vec3::new(steer.cos(), steer.sin(), 0.0);
            let left = rows * Vec3::new(-steer.sin(), steer.cos(), 0.0);
            let (along, across) = (hub.dot(forward), hub.dot(left));
            let slip = if closed { turned(car, i, driven).map_or(0.0, |v| v - along) } else { 0.0 };
            let w = &mut state.wheels[i];
            let foot = ground(state.position + rows * spec.position);
            let hub_z = (state.position + rows * spec.position).z;
            w.on_ground = foot.is_some_and(|(z, _)| hub_z - z < spec.radius + 0.35);
            w.surface = foot.map_or(0, |f| f.1);
            w.exported_slip = if slip > GRIPS { slip } else { 0.0 };
            w.slip = w.exported_slip;
            w.lateral_slip = across;
            w.spin = (along + w.exported_slip) / spec.radius.max(0.1);
        }
    }
}

/// How fast the engine turns wheel `i` over the ground, m/s: none when it does not drive the wheel (the axle is not driven,
/// neutral, reverse, a closed throttle or an engine near idle).
fn turned(car: &Car, i: usize, driven: Driven) -> Option<f32> {
    let (g, e) = (&car.car_type.handling.gearbox, &car.car_type.handling.engine);
    let (share, last) =
        if i < 2 { (1.0 - g.rear_split, g.final_drive_front) } else { (g.rear_split, g.final_drive_rear) };
    if share <= 0.01 || driven.gear < 1 || driven.throttle < 0.3 || driven.rpm < e.idle_rpm + OVER_IDLE_RPM {
        return None;
    }
    let ratio = g.ratios.get(driven.gear as usize + ob_assets::handling::NEUTRAL)? * last;
    (ratio > 0.1).then(|| driven.rpm * std::f32::consts::TAU / 60.0 / ratio * car.car_type.wheels[i].radius)
}
