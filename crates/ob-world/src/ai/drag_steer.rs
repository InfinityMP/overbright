use ob_core::detmath;
use crate::*;

/// The player's DragCarController (0x4299C0, controller type 2 while the
/// player's input mode +0x22C is 3, 0x602A68): an AI racer controller with
/// its route, the DragDriver (0x427F20: the AI driver 0x421030 for the
/// steering, the player's pedals over its own, 0x4220A0) and the lane
/// change state.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct DragSteer {
    pub route: Option<ob_sim::ai::route::RacerRoute>,
    pub driver: ob_sim::ai::driver::AiDriver,
    pub lane: ob_sim::ai::drag::DragLane,
    /// The car's acceleration curve: its handling's, not state; a controller read back from a state file has none
    /// until [`DragSteer::bind`] gives it its car's.
    #[serde(skip, default = "unbound")]
    pub accel: std::rc::Rc<dyn Fn(f32) -> f32>,
}

/// A curve for a controller not yet bound to its car (NaN: a missed bind shows at once).
fn unbound() -> std::rc::Rc<dyn Fn(f32) -> f32> {
    std::rc::Rc::new(|_| f32::NAN)
}

impl DragSteer {
    pub fn new(car: &Car, state: &CarState, routes: &ob_sim::ai::route::AiRoutes) -> DragSteer {
        let h = &car.car_type.handling;
        let heading = state.heading();
        DragSteer {
            // The player's car (number 0): no start hold (0x5EF000); the
            // route's clock is never set here, so a 12 s hold blocked every
            // branch for good.
            route: ob_sim::ai::route::RacerRoute::start_in(routes, state.position, Vec2::new(detmath::cos(heading), detmath::sin(heading)), true)
                .map(|mut r| {
                    r.branch_hold = ob_sim::ai::route::start_hold(0);
                    r
                }),
            driver: ob_sim::ai::driver::AiDriver::new(h, car.car_type.suv, 1.0),
            lane: Default::default(),
            accel: std::rc::Rc::new(ob_assets::handling::acceleration(h)),
        }
    }

    /// The controller with `car`'s acceleration curve (as [`DragSteer::new`] gives it).
    pub fn bind(mut self, car: &Car) -> DragSteer {
        self.accel = std::rc::Rc::new(ob_assets::handling::acceleration(&car.car_type.handling));
        self
    }

    /// One frame: the lane requests from the steering input (inferred
    /// binding of the lane events 0xB8–0xBB), the route, the lane path
    /// (0x42DF10) and the AI driver's front-wheel angle on it, degrees.
    pub fn steer(
        &mut self,
        car: &Car,
        state: &CarState,
        routes: &ob_sim::ai::route::AiRoutes,
        player: Controls,
        (clock, tick): (f32, u32),
        dt: f32,
    ) -> Option<f32> {
        use ob_sim::ai::driver::DriverInputs;
        let h = &car.car_type.handling;
        self.lane.input(player.steer < -0.5, player.steer > 0.5);
        let route = self.route.as_mut()?;
        route.update(
            routes,
            state.position,
            state.speed(),
            ob_sim::ai::route::travel(state.speed(), state.velocity, state.forward()),
            h.performance_class,
            car.car_type.suv,
            &*self.accel,
        );
        let path = self.lane.player_path(route, routes, state.position, state.velocity.length(), ob_sim::ai::traffic::Other::half_box(&car.hull).y);
        // `NFSU2_DRAG_LANE_LOG=1` (a harness knob, not the game's, the
        // parity harness's lane plans): the player's lane, the lanes its
        // point's record has and where each ends along the list, per frame.
        if debug_env().drag_lane_log.is_some() {
            let has: Vec<usize> = (2..=5).filter(|&l| route.has_lane(routes, l)).collect();
            let ends: Vec<i32> = (2..=5).map(|l| route.lane_end(routes, l) as i32).collect();
            let side: Vec<String> =
                has.iter().map(|&l| format!("{l}:{:.2}", route.lane_lateral(routes, state.position, l))).collect();
            let f = state.forward();
            eprintln!(
                "LANE t {clock:.3} d {:.1} coord {:.1} pos {:.1} {:.1} fwd {:.3} {:.3} steer {} lane {:?} has {has:?} ends {ends:?} lat {}",
                route.distance(),
                route.race_coord.unwrap_or(f32::NAN),
                state.position.x,
                state.position.y,
                f.x,
                f.y,
                player.steer,
                self.lane,
                side.join(",")
            );
        }
        let target = route.speed_at(route.distance());
        let input = DriverInputs {
            path: &path,
            target_speed: target,
            enabled: true,
            green: clock >= 0.0,
            countdown: clock < 0.0,
            since_green: clock,
            clock: f64::from(clock),
            tick,
        };
        Some(self.driver.update(state, h, car.car_type.suv, &input, dt).steer_degrees)
    }
}
