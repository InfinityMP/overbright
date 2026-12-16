use crate::*;

pub(crate) use ob_world::player::world_steps;

/// The drawn traffic cars (placed in a lane, as the frame draws them) for
/// the chase lift.
pub(crate) fn traffic_lift_cars(traffic: Option<&Traffic>) -> Vec<ob_sim::chase::LiftCar> {
    traffic
        .into_iter()
        .flat_map(|t| t.cars.iter().filter(|c| c.lane.is_some()))
        .filter_map(|c| lift_car(&c.car, &c.state))
        .collect()
}
