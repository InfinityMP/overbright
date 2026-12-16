use crate::*;

/// What a race frame changes: the player's car and camera, every racer's
/// run, the rivals' AI (route, speed target, driver, unstuck, random
/// numbers), the shared collision state, the knock-over props and the
/// drift scoring.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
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
    #[serde(with = "ob_core::state_serde::entries")]
    pub road_prev: std::collections::HashMap<usize, Vec3>,
    /// The human controller's road (node and walk): the traffic placer
    /// starts from its node (0x42E9F0).
    pub human_road: ob_sim::ai::route::HumanRoad,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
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
#[derive(Clone, serde::Serialize, serde::Deserialize)]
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
        // Its acceleration curve is the car's (a controller read from a state file has none).
        race.dragger = self.dragger.clone().map(|s| s.bind(&d.car));
        race.autopilot = self.autopilot.clone();
    }
}

/// What a [`World`](crate::World) is at one tick, to put back into the same world or a new one built from the same
/// setup ([`World::snapshot`](crate::World::snapshot) / [`World::restore`](crate::World::restore)). It is the race
/// frame the replay and its lap markers keep ([`RaceSnapshot`]: native, DUMMY_SNAPSHOT's content, and what a race's
/// replay restores) plus what continuing a run from a restore also needs and a native replay does not touch: the rest
/// of the drive's state, the race's clocks, cameras, flags and recording, the traffic's whole car field, the race's
/// end, the player's race options and the world's random numbers. It is what the world state file holds
/// ([`super::state_file`], docs/developing/state-file.md).
///
/// Not part of it: the shop and start scenes with their crowd and a replay being watched (a world with one running
/// has no snapshot), the knocked props' drawn poses (they follow from the props), the world animations' poses (they
/// only move drawn objects), and the loaded assets with what the set-up derives from them (the region, the cars and
/// their curves, the routes, the AI's tables: a restore needs the same setup, which [`SetupKey`] names and checks).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct WorldSnapshot {
    /// The setup the state belongs to: a restore into a world of another setup is refused.
    pub setup: SetupKey,
    /// The race frame (None in free roam).
    pub race: Option<RaceSnapshot>,
    pub drive: DriveSnapshot,
    pub race_extra: Option<RaceExtra>,
    pub rng: ob_core::game_rng::GameRng,
    /// The options a race's tick reads (`World::settings`).
    pub settings: crate::RaceSettings,
    /// The race is over: how it ended (`World::outcome`).
    pub outcome: Option<crate::race::RaceOutcome>,
    /// The world's collision stamp counters (`World::stamps`: the pair list's order, the contact records'
    /// identities), pairs then records: a restore puts them back.
    pub stamps: (u64, u64),
}

/// What names a world's setup: its region and the player's car, and in a race the event (or the test run), its laps
/// and direction, the rivals' cars and the traffic's. A state restores only into a world with the same key.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SetupKey {
    pub region: String,
    pub car: String,
    pub race: Option<RaceKey>,
}

/// A race's part of [`SetupKey`].
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RaceKey {
    pub event: usize,
    pub test: Option<(u16, ob_core::race_mode::RaceMode)>,
    pub laps: u32,
    pub reversed: bool,
    /// The rivals' cars, in entry order.
    pub rivals: Vec<String>,
    /// The traffic's cars (their models), None without traffic.
    pub traffic: Option<Vec<String>>,
}

impl SetupKey {
    pub fn of(d: &Drive, race: Option<&Race>) -> SetupKey {
        SetupKey {
            region: d.region.clone(),
            car: d.car.name.clone(),
            race: race.map(|r| RaceKey {
                event: r.event,
                test: r.test,
                laps: r.laps,
                reversed: r.reversed,
                rivals: r.racers.rivals.iter().map(|v| v.car.name.clone()).collect(),
                traffic: r.racers.traffic.as_ref().map(|t| t.cars.iter().map(|c| c.car.name.clone()).collect()),
            }),
        }
    }
}

/// The traffic's state a [`TrafficSnapshot`] leaves out: its whole car field (the race snapshot keeps only the
/// generator), the placer's tries, whether the set-up's fill has run and the scene's pause.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct TrafficExtra {
    pub field: ob_sim::drive::CarField,
    pub tries: (u32, u32),
    pub filled: bool,
    pub paused: bool,
}

/// The drive's state: all the dynamic fields (a [`RaceSnapshot`] has only some of them).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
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
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct RaceExtra {
    pub timing: RaceClock,
    pub camera: RaceCamera,
    pub knockout: bool,
    pub ko_seen: Vec<i32>,
    pub reference: ob_sim::standings::LapReference,
    pub field: Field,
    pub scene_start: bool,
    pub scene_camera: bool,
    /// The traffic's state the race frame leaves out (None without traffic).
    pub traffic: Option<TrafficExtra>,
    /// Each rival's last think's target speed and aim (the run file's `AiView`), in entry order.
    pub rival_views: Vec<crate::ai::AiView>,
    /// The replay's recording so far (None before the green light).
    pub recording: Option<super::record::Recording>,
}

impl WorldSnapshot {
    /// The world's state; None while a scene is playing or a replay is watched (their state is not kept).
    pub fn take(
        d: &Drive,
        race: Option<&Race>,
        scene_running: bool,
        rng: &ob_core::game_rng::GameRng,
        stamps: ob_sim::drive::CollisionStamps,
        settings: crate::RaceSettings,
        outcome: Option<&crate::race::RaceOutcome>,
    ) -> Option<WorldSnapshot> {
        if scene_running || race.is_some_and(|r| r.replay.playback.is_some()) {
            return None;
        }
        Some(WorldSnapshot {
            setup: SetupKey::of(d, race),
            stamps: (stamps.pairs, stamps.records),
            settings,
            outcome: outcome.cloned(),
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
                traffic: r.racers.traffic.as_ref().map(|t| TrafficExtra {
                    field: t.field.clone(),
                    tries: t.tries,
                    filled: t.filled,
                    paused: t.paused,
                }),
                rival_views: r.racers.rivals.iter().map(|v| v.view.clone()).collect(),
                recording: r.replay.recording.clone(),
            }),
            rng: rng.clone(),
        })
    }

    /// Whether this state can go into a world of `setup`: Err says what differs.
    pub fn fits(&self, setup: &SetupKey) -> Result<(), String> {
        if self.setup == *setup {
            return Ok(());
        }
        let (a, b) = (&self.setup, setup);
        let what = if a.region != b.region {
            format!("region {} (the world's: {})", a.region, b.region)
        } else if a.car != b.car {
            format!("car {} (the world's: {})", a.car, b.car)
        } else {
            match (&a.race, &b.race) {
                (Some(_), None) => "a race (the world is in free roam)".to_string(),
                (None, Some(_)) => "free roam (the world runs a race)".to_string(),
                (x, y) => format!("race {x:?} (the world's: {y:?})"),
            }
        };
        Err(format!("the state belongs to another setup: {what}"))
    }

    /// Put the state back: the drive, the race (when the snapshot has one), the generator, the collision stamp
    /// counters, the race options and the race's end. The world must be built from the same setup
    /// ([`WorldSnapshot::fits`]).
    pub fn restore(
        &self,
        d: &mut Drive,
        race: Option<&mut Race>,
        rng: &mut ob_core::game_rng::GameRng,
        stamps: &mut ob_sim::drive::CollisionStamps,
        settings: &mut crate::RaceSettings,
        outcome: &mut Option<crate::race::RaceOutcome>,
    ) {
        *settings = self.settings;
        *outcome = self.outcome.clone();
        *stamps = ob_sim::drive::CollisionStamps { pairs: self.stamps.0, records: self.stamps.1 };
        // The race first: its frame's restore (a replay skip's) steps the chase view once for the view it shows;
        // the drive's own fields then put back the chase camera, the camera and the impact as they were.
        let in_race = race.is_some() && self.race.is_some();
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
            if let (Some(t), Some(tx)) = (r.racers.traffic.as_mut(), x.traffic.as_ref()) {
                t.field = tx.field.clone();
                t.tries = tx.tries;
                t.filled = tx.filled;
                t.paused = tx.paused;
            }
            for (v, view) in r.racers.rivals.iter_mut().zip(&x.rival_views) {
                v.view = view.clone();
            }
            r.replay.recording = x.recording.clone();
        }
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
        if !in_race {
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
        *rng = self.rng.clone();
    }
}
