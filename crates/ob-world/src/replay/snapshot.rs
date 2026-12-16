use crate::*;

/// What a race frame changes: the player's car and camera, every racer's
/// run, the rivals' AI (route, speed target, driver, unstuck, random
/// numbers), the shared collision state, the knock-over props and the
/// drift scoring.
#[derive(Clone)]
pub struct RaceSnapshot {
    /// The race's world-update count (the racers' think schedule).
    pub ai_frames: u64,
    /// The world update counter (the DUMMY_SNAPSHOT's cadence).
    pub world_updates: u64,
    /// The world time (the snapshot's "WorldTime" chunk, 0x57BBB0: the
    /// tick 0x865188, the clock 0x7FB718 and the counters beside them):
    /// the cars' grip reads the rain through the clock (0x5ED5E0), so a
    /// replay runs it again from here.
    pub world_clock: f32,
    pub world_tick: ob_sim::ai::encounter_controller::WorldClock,
    /// The race's traffic as it was (its cars keep their models).
    pub traffic: Option<TrafficSnapshot>,
    pub player: CarState,
    pub chase: ChaseCamera,
    pub me: Progress,
    pub clock: f32,
    pub over: f32,
    pub wrong_way: bool,
    pub cars: ob_sim::drive::CarField,
    pub props: Props,
    pub style: Option<ob_sim::drift::StyleManager>,
    pub drift: Option<ob_sim::drift::DriftManager>,
    pub announce: Option<(u32, f32)>,
    pub drift_angle: f32,
    pub style_base: f32,
    pub misc: ob_sim::style::Misc,
    pub order: Vec<usize>,
    pub rivals: Vec<RivalSnapshot>,
    pub board: Vec<ob_sim::drift::BoardEntry>,
    pub dragger: Option<DragSteer>,
    pub autopilot: Option<Autopilot>,
    /// The human's line-speed mean and timer, and last frame's
    /// velocities (they feed the next frame's catch-up and road entries).
    pub human_line: ob_sim::ai::driver::RunningMean,
    pub human_line_timer: f32,
    pub road_prev: std::collections::HashMap<usize, Vec3>,
    /// The human controller's road (node and walk): the traffic placer
    /// starts from its node (0x42E9F0).
    pub human_road: ob_sim::ai::route::HumanRoad,
}

#[derive(Clone)]
pub struct RivalSnapshot {
    pub think: ob_sim::ai::encounter_controller::ThinkSchedule,
    pub retained: Option<ob_sim::ai::actions::Steer>,
    pub state: CarState,
    pub progress: Progress,
    pub route: Option<ob_sim::ai::route::RacerRoute>,
    pub speed: ob_sim::ai::route::SpeedTarget,
    pub driver: ob_sim::ai::driver::AiDriver,
    pub controls: ob_sim::drive::AiControls,
    pub rng: ob_core::game_rng::GameRng,
    pub unstuck: ob_sim::ai::driver::Unstuck,
    pub actions: ob_sim::ai::actions::Actions,
    pub lane: ob_sim::ai::drag::DragLane,
    pub drift: Option<ob_sim::ai::driver::DriftDriver>,
    pub style: Option<ob_sim::drift::StyleManager>,
    pub scorer: Option<ob_sim::drift::DriftManager>,
    pub refill: (f32, f32),
    /// The controller's physics hold (+0x734): 5 s from the green.
    pub hold: i32,
    pub belt: BeltState,
}

/// A race's traffic in a replay snapshot: each car's state, lane, driver,
/// mover, last plan and stop (+0x710), and the placer's and intersections' state.
#[derive(Clone)]
pub struct TrafficSnapshot {
    pub cars: Vec<(
        CarState,
        Option<ob_sim::ai::traffic::TrafficLane>,
        ob_sim::ai::driver::AiDriver,
        ob_sim::drive::AiControls,
        Option<ob_sim::ai::traffic::TrafficMover>,
        Option<(Vec<Vec3>, f32)>,
        bool,
        BeltState,
        // The paused car's walk, +0x550, +0x77D and the race coordinate
        // (+0x8FC): its road locator (car +0x8D8).
        (Option<ob_sim::ai::traffic::TrafficLane>, bool, bool, Option<ob_formats::formats::roads::Locator>),
    )>,
    pub rng: ob_core::game_rng::GameRng,
    pub clock: f32,
    pub timer: f32,
    pub cursor: usize,
    /// 0x42E9F0's cursor over the walk's starts (placer +0x0C, 0x417D80).
    pub start: usize,
    pub crossings: ob_sim::ai::traffic::Crossings,
    pub updates: u64,
}

impl TrafficSnapshot {
    pub fn take(t: &Traffic) -> TrafficSnapshot {
        TrafficSnapshot {
            cars: t
                .cars
                .iter()
                .map(|c| {
                    (
                        c.state.clone(),
                        c.lane.clone(),
                        c.driver.clone(),
                        c.controls,
                        c.mover,
                        c.plan.clone(),
                        c.stopped,
                        c.belt.clone(),
                        (c.coast.clone(), c.active, c.held, c.coord),
                    )
                })
                .collect(),
            rng: t.field.rng.clone(),
            clock: t.clock,
            timer: t.timer,
            cursor: t.cursor,
            start: t.start,
            crossings: t.crossings.clone(),
            updates: t.updates,
        }
    }

    pub fn restore(&self, t: &mut Traffic) {
        for (c, s) in t.cars.iter_mut().zip(&self.cars) {
            (c.state, c.lane, c.driver, c.controls, c.mover, c.plan, c.stopped, c.belt) =
                (s.0.clone(), s.1.clone(), s.2.clone(), s.3, s.4, s.5.clone(), s.6, s.7.clone());
            (c.coast, c.active, c.held, c.coord) = s.8.clone();
        }
        t.field.rng = self.rng.clone();
        t.clock = self.clock;
        t.timer = self.timer;
        t.cursor = self.cursor;
        t.start = self.start;
        t.crossings = self.crossings.clone();
        t.updates = self.updates;
    }
}

impl RaceSnapshot {
    pub fn take(d: &Drive, race: &Race) -> RaceSnapshot {
        RaceSnapshot {
            ai_frames: race.racers.ai_frames,
            world_updates: race.replay.world_updates,
            world_clock: d.clock,
            world_tick: d.world_clock.clone(),
            traffic: race.racers.traffic.as_ref().map(TrafficSnapshot::take),
            player: d.state.clone(),
            chase: d.chase.clone(),
            me: race.racers.me.clone(),
            clock: race.timing.clock,
            over: race.over,
            wrong_way: race.wrong_way,
            cars: race.racers.cars.clone(),
            props: d.props.clone(),
            style: race.scoring.style.clone(),
            drift: race.scoring.drift.clone(),
            announce: race.scoring.announce,
            drift_angle: race.scoring.drift_angle,
            style_base: race.scoring.style_base,
            misc: race.scoring.misc.clone(),
            order: race.order.clone(),
            dragger: race.dragger.clone(),
            autopilot: race.autopilot.clone(),
            rivals: race
                .racers.rivals
                .iter()
                .map(|r| RivalSnapshot {
                    think: r.think.clone(),
                    retained: r.retained.clone(),
                    state: r.state.clone(),
                    progress: r.progress.clone(),
                    route: r.route.clone(),
                    speed: r.speed.clone(),
                    driver: r.driver.clone(),
                    controls: r.controls,
                    rng: r.rng.clone(),
                    unstuck: r.unstuck.clone(),
                    actions: r.actions.clone(),
                    lane: r.lane.clone(),
                    drift: r.drift.clone(),
                    style: r.style.clone(),
                    scorer: r.scorer.clone(),
                    refill: r.refill,
                    hold: r.hold,
                    belt: r.belt.clone(),
                })
                .collect(),
            board: race.scoring.board.clone(),
            human_line: race.human_line.clone(),
            human_line_timer: race.human_line_timer,
            road_prev: race.replay.road_prev.clone(),
            human_road: d.human_road.clone(),
        }
    }

    pub fn restore(&self, d: &mut Drive, race: &mut Race) {
        if let (Some(t), Some(s)) = (race.racers.traffic.as_mut(), self.traffic.as_ref()) {
            s.restore(t);
        }
        d.state = self.player.clone();
        d.clock = self.world_clock;
        d.world_clock = self.world_tick.clone();
        ob_sim::weather::set_clock(&d.world, d.clock);
        race.racers.ai_frames = self.ai_frames;
        race.replay.world_updates = self.world_updates;
        d.chase = self.chase.clone();
        d.chase_view(0.0);
        race.racers.me = self.me.clone();
        race.timing.clock = self.clock;
        race.over = self.over;
        race.wrong_way = self.wrong_way;
        race.racers.cars = self.cars.clone();
        // The props as they were, and every one drawn so (a prop knocked
        // later goes back to its rest pose).
        d.props = self.props.clone();
        let posed = std::mem::take(&mut d.posed);
        d.posed = d
            .props
            .poses(&d.world)
            .into_iter()
            .filter(|&(p, _, woken)| woken || posed.contains_key(&p))
            .map(|(p, t, _)| (p, t))
            .collect();
        race.scoring.style = self.style.clone();
        race.scoring.drift = self.drift.clone();
        race.scoring.announce = self.announce;
        race.scoring.drift_angle = self.drift_angle;
        race.scoring.style_base = self.style_base;
        race.scoring.misc = self.misc.clone();
        race.order = self.order.clone();
        for (r, s) in race.racers.rivals.iter_mut().zip(&self.rivals) {
            r.think = s.think.clone();
            r.retained = s.retained.clone();
            r.state = s.state.clone();
            r.progress = s.progress.clone();
            r.route = s.route.clone();
            r.speed = s.speed.clone();
            r.driver = s.driver.clone();
            r.controls = s.controls;
            r.rng = s.rng.clone();
            r.unstuck = s.unstuck.clone();
            r.actions = s.actions.clone();
            r.lane = s.lane.clone();
            r.drift = s.drift.clone();
            r.style = s.style.clone();
            r.scorer = s.scorer.clone();
            r.refill = s.refill;
            r.hold = s.hold;
            r.belt = s.belt.clone();
        }
        race.scoring.board = self.board.clone();
        race.human_line = self.human_line.clone();
        race.human_line_timer = self.human_line_timer;
        race.replay.road_prev = self.road_prev.clone();
        d.human_road = self.human_road.clone();
        race.dragger = self.dragger.clone();
        race.autopilot = self.autopilot.clone();
    }
}

/// What a [`World`](crate::World) is at one tick, to put back into the same world or a new one built from the same
/// setup ([`World::snapshot`](crate::World::snapshot) / [`World::restore`](crate::World::restore)). It is the race
/// frame the replay and its lap markers keep ([`RaceSnapshot`]: native, DUMMY_SNAPSHOT's content, and what a race's
/// replay restores) plus what continuing a run from a restore also needs and a native replay does not touch: the rest
/// of the drive's state, the race's clocks, cameras and flags, and the world's random numbers.
///
/// Not part of it: the replay's recording and playback (output and a viewer, not the world's state), the shop and
/// start scenes with their crowd (a world with one running has no snapshot), the world animations' poses (they only
/// move drawn objects), and the loaded assets (a restore needs the same setup).
#[derive(Clone)]
pub struct WorldSnapshot {
    /// The race frame (None in free roam).
    pub race: Option<RaceSnapshot>,
    pub drive: DriveSnapshot,
    pub race_extra: Option<RaceExtra>,
    pub rng: ob_core::game_rng::GameRng,
}

/// The drive's state: all the dynamic fields (a [`RaceSnapshot`] has only some of them).
#[derive(Clone)]
pub struct DriveSnapshot {
    pub state: CarState,
    pub chase: ChaseCamera,
    pub clock: f32,
    pub world_clock: ob_sim::ai::encounter_controller::WorldClock,
    pub props: Props,
    pub human_road: ob_sim::ai::route::HumanRoad,
    pub fov_offset: f32,
    pub camera: ob_core::draw::camera::Camera,
    pub screen_flash: ob_sim::screen_flash::ScreenFlash,
    pub time_of_day: ob_sim::sky::TimeOfDay,
    pub weather: ob_sim::weather::Weather,
    pub event_mover: u32,
    pub node_counts: (u32, u32),
    pub hydro: ob_sim::hydraulics::Controller,
    pub steer_ramp: ob_sim::pad::ramp::SteerRamp,
    pub placed_stamp: Option<u32>,
    pub roam: Progress,
    pub impact: crate::player::Impact,
}

/// The race's state a [`RaceSnapshot`] leaves out.
#[derive(Clone)]
pub struct RaceExtra {
    pub timing: RaceClock,
    pub camera: RaceCamera,
    pub knockout: bool,
    pub ko_seen: Vec<i32>,
    pub reference: ob_sim::standings::LapReference,
    pub field: Field,
    pub scene_start: bool,
    pub scene_camera: bool,
}

impl WorldSnapshot {
    /// The world's state; None while a scene is playing (a scene's state is not kept).
    pub fn take(
        d: &Drive,
        race: Option<&Race>,
        scene_running: bool,
        rng: &ob_core::game_rng::GameRng,
    ) -> Option<WorldSnapshot> {
        if scene_running {
            return None;
        }
        Some(WorldSnapshot {
            race: race.map(|r| RaceSnapshot::take(d, r)),
            drive: DriveSnapshot {
                state: d.state.clone(),
                chase: d.chase.clone(),
                clock: d.clock,
                world_clock: d.world_clock.clone(),
                props: d.props.clone(),
                human_road: d.human_road.clone(),
                fov_offset: d.fov_offset,
                camera: d.camera,
                screen_flash: d.screen_flash,
                time_of_day: d.time_of_day.clone(),
                weather: d.weather.clone(),
                event_mover: d.event_mover,
                node_counts: d.node_counts,
                hydro: d.hydro.clone(),
                steer_ramp: d.steer_ramp,
                placed_stamp: d.placed_stamp,
                roam: d.roam.clone(),
                impact: d.impact,
            },
            race_extra: race.map(|r| RaceExtra {
                timing: r.timing.clone(),
                camera: r.camera.clone(),
                knockout: r.scoring.knockout,
                ko_seen: r.scoring.ko_seen.clone(),
                reference: r.reference.clone(),
                field: r.field.clone(),
                scene_start: r.scene_start,
                scene_camera: r.scene_camera,
            }),
            rng: rng.clone(),
        })
    }

    /// Put the state back: the drive, the race (when the snapshot has one) and the generator.
    pub fn restore(&self, d: &mut Drive, race: Option<&mut Race>, rng: &mut ob_core::game_rng::GameRng) {
        let s = &self.drive;
        d.state = s.state.clone();
        d.chase = s.chase.clone();
        d.clock = s.clock;
        d.world_clock = s.world_clock.clone();
        ob_sim::weather::set_clock(&d.world, d.clock);
        d.props = s.props.clone();
        d.human_road = s.human_road.clone();
        d.fov_offset = s.fov_offset;
        d.camera = s.camera;
        d.screen_flash = s.screen_flash;
        d.time_of_day = s.time_of_day.clone();
        d.weather = s.weather.clone();
        d.event_mover = s.event_mover;
        d.node_counts = s.node_counts;
        d.hydro = s.hydro.clone();
        d.steer_ramp = s.steer_ramp;
        d.placed_stamp = s.placed_stamp;
        d.roam = s.roam.clone();
        d.impact = s.impact;
        if race.is_none() || self.race.is_none() {
            // The props as they were, and every one drawn so (a prop knocked later goes back to its rest pose).
            let posed = std::mem::take(&mut d.posed);
            d.posed = d
                .props
                .poses(&d.world)
                .into_iter()
                .filter(|&(p, _, woken)| woken || posed.contains_key(&p))
                .map(|(p, t, _)| (p, t))
                .collect();
        }
        if let (Some(r), Some(snap), Some(x)) = (race, self.race.as_ref(), self.race_extra.as_ref()) {
            snap.restore(d, r);
            r.timing = x.timing.clone();
            r.camera = x.camera.clone();
            r.scoring.knockout = x.knockout;
            r.scoring.ko_seen = x.ko_seen.clone();
            r.reference = x.reference.clone();
            r.field = x.field.clone();
            r.scene_start = x.scene_start;
            r.scene_camera = x.scene_camera;
        }
        *rng = self.rng.clone();
    }
}
