//! Free roam with traffic and the career's encounters, driven with no window: the same set-up as the game's free-roam
//! load (the traffic and its fill, the encounter racers) and `RoamSession`'s two phases, with the career's side
//! answered by the test.
use crate::encounters::{CareerView, Encounters, RouteCache};
use crate::session::{EncounterTick, RoamInput, RoamSession, Session, TickInput, WorldMode};
use crate::setup_tests::data;
use crate::testkit;
use crate::{Roam, RoamCareer, RoamEnv, Traffic, World, WorldSetup};
use glam::Vec3;
use ob_assets::car::Car;
use ob_assets::world::World as Region;
use ob_core::game_rng::GameRng;
use ob_sim::drive::Controls;
use std::sync::Arc;

/// The route files as the game memoises them, made each time.
struct Routes(std::path::PathBuf);

impl RouteCache for Routes {
    fn free_roam(&self, stage: u32) -> anyhow::Result<Arc<ob_formats::formats::route_data::RouteFile>> {
        let path = ob_core::game_fs::path(&self.0, "TRACKS/ROUTESL4RA/RoutesFreeRoam.bin");
        let mut file = ob_formats::formats::route_data::RouteFile::parse(&ob_core::game_fs::read_file(&path)?);
        let paths = ob_core::game_fs::path(&self.0, "TRACKS/ROUTESL4RA/PathsFreeRoam.bin");
        file.finalize_free_roam_paths(&ob_core::game_fs::read_file(&paths)?, 4000, stage);
        Ok(Arc::new(file))
    }
    fn encounter(
        &self,
        stage: u32,
        curves: Option<&ob_sim::ai::route::ClassCurves>,
        speeds: Option<(usize, bool, usize)>,
    ) -> anyhow::Result<Arc<ob_sim::ai::route::AiRoutes>> {
        let file = (*self.free_roam(stage)?).clone();
        let mut routes = ob_sim::ai::route::AiRoutes {
            file,
            track: 4000,
            backward: false,
            race_coords: false,
            resets: Vec::new(),
            blocks: Vec::new(),
        };
        if let (Some(curves), Some((class, suv, mode))) = (curves.filter(|_| speeds.is_some()), speeds) {
            routes.racing_speeds(curves, class, suv, mode, None);
        }
        Ok(Arc::new(routes))
    }
}

/// What a drive left: the player's car bits, the traffic's and encounter racers' placed cars, the encounter ticks seen.
#[derive(Debug, PartialEq)]
struct Drove {
    me: [u32; 7],
    placed: usize,
    traffic: Vec<[u32; 3]>,
    racers: usize,
    timers: Vec<u32>,
}

fn drive(secs: f32, dt: f32, encounters: bool) -> Drove {
    drive_on(secs, dt, encounters, false)
}

/// A career side that answers every encounter frame with nothing (no outrun's end pays here) and counts them.
struct Career(CareerView, std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl RoamCareer for Career {
    fn view(&self) -> Option<CareerView> {
        Some(self.0)
    }
    fn encounter_tick(&mut self, _: EncounterTick, _: &mut GameRng) -> Option<i32> {
        self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        None
    }
}

/// Free roam as the game's free-roam load sets it up (track 4000's traffic at level 3 placed by its fill, and with
/// `encounters` the career's three encounter racers, their cars joined), the player on the network's first road, handed
/// to a [`World`] (`World::from_roam`) with a career side answering `view` and counting its frames into `frames`.
pub(crate) fn roam_world(
    d: &crate::setup_tests::Data,
    encounters: bool,
    view: CareerView,
    frames: Arc<std::sync::atomic::AtomicUsize>,
) -> World {
    let root = d.root.clone();
    // Track 4000's record as free roam reads it: a pool of 16 cars at level 3.
    let mut track = crate::tests::test_track(4000);
    track.traffic[6] = 16;
    let mut rng = GameRng::seeded(7);
    let mut traffic = Traffic::load(
        &root,
        crate::EXPLORE_REGION,
        ("RoutesFreeRoam.bin", "PathsFreeRoam.bin"),
        &d.car_types,
        Some(&track),
        Some(&d.ai.tuning),
        Some(&d.ai.bounds),
        Vec3::ZERO,
        ob_sim::ai::traffic::FREE_ROAM_LEVEL,
        false,
        0,
    )
    .expect("the free-roam traffic loads");
    traffic.routes = (*Routes(root.clone()).free_roam(1).unwrap()).clone();
    traffic.stage = Some(1);
    // The player starts on the network's first road.
    let (at3, next) = traffic
        .routes
        .records
        .iter()
        .find(|r| r.points.len() > 2)
        .map(|r| (r.points[0].position, r.points[2].position))
        .expect("a road");
    let heading = ob_core::detmath::atan2(next.y - at3.y, next.x - at3.x);
    let region = Region::load(&root, crate::EXPLORE_REGION).unwrap();
    let mut w = World::new(
        WorldSetup {
            region: crate::EXPLORE_REGION.into(),
            world: region,
            car: Car::load(&root, "240SX").unwrap(),
            at: at3,
            heading,
            camera_kind: ob_sim::chase::VIEW_ORDER[0],
            fov_offset: 0.0,
            clock: None,
            lens: None,
        },
        7,
    );
    let z = w.drive.world.grid_height(at3);
    w.drive.place(Vec3::new(at3.x, at3.y, z), heading);
    let pool = traffic.pool_len();
    let plan = crate::traffic::place::traffic_fill_plan(&traffic, pool, at3.truncate(), &[], None, false, &mut rng);
    traffic.populate(&root, &d.car_types, &mut rng).expect("the traffic's models");
    crate::traffic::place::traffic_fill_apply(&w.drive.world, &mut traffic, plan, false, None);
    let mut enc: Option<Encounters> = None;
    if encounters {
        let routes: Arc<dyn RouteCache> = Arc::new(Routes(root.clone()));
        let names = |rng: &mut GameRng, n: usize| (0..n).map(|_| rng.below(53).to_string()).collect::<Vec<_>>();
        let mut ahead = Vec::new();
        let mut e = Encounters::new(
            &root,
            &routes,
            &names,
            &d.car_types,
            &d.parts,
            (&d.packages, &d.car_records, None),
            &d.ai,
            Some(&track),
            &w.drive.car,
            (1, 1),
            1,
            &mut rng,
            &mut ahead,
        )
        .expect("the encounter racers set up");
        e.timer = 1.0;
        e.ready();
        enc = Some(e);
    }
    let roam = Roam {
        traffic: Some(traffic),
        encounters: enc,
        style: None,
        camera: None,
        env: RoamEnv {
            ai: Some(crate::setup_tests::ai_data()),
            route_triggers: ob_assets::frontend::career::triggers::RouteTriggers::load(&root),
            tricks: d.tricks.clone(),
            metric: false,
            challenge: false,
            outrun_road_gap: false,
            career: Some(Box::new(Career(view, frames))),
            resets: Default::default(),
        },
    };
    let stamps = w.stamps;
    World::from_roam(w.drive.into_inner(), roam, None, None, rng, stamps, Default::default())
}

/// The career view of the drives: stage 1, a car owned, no outrun won and the stage's outrun cap 0.
const CAREER: CareerView = CareerView { stage: 1, intro_closed: false, owns_car: true, outrun_wins: 0, outrun_cap: 0 };

/// [`drive`]: the session's two phases lent each tick (as the game's update runs them), or `on_world` the same
/// free roam handed to a [`World`] (`World::from_roam`) and run by `World::step`.
fn drive_on(secs: f32, dt: f32, encounters: bool, on_world: bool) -> Drove {
    let d = data();
    let frames = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut w = roam_world(&d, encounters, CAREER, frames.clone());
    let placed = w.roam.as_ref().unwrap().traffic.as_ref().unwrap().cars.iter().filter(|c| c.lane.is_some()).count();
    let roam =
        RoamInput { career: Some(CAREER), tricks: &d.tricks, metric: false, challenge: false, outrun_road_gap: false };
    if on_world {
        let mut timers = Vec::new();
        let controls = Controls { throttle: 1.0, ..Default::default() };
        for _ in 0..(secs / dt) as u32 {
            let report = w.step(&crate::TickInputs { controls, dt });
            if let Some(EncounterTick { timer: Some(t), .. }) = report.events.and_then(|e| e.encounters) {
                timers.push(t.to_bits());
            }
        }
        assert_eq!(
            frames.load(std::sync::atomic::Ordering::Relaxed),
            (secs / dt) as usize,
            "the career saw each frame"
        );
        let roam = w.roam.as_ref().unwrap();
        let s = &w.drive.state;
        let (p, v) = (s.position, s.velocity);
        return Drove {
            me: [p.x, p.y, p.z, v.x, v.y, v.z, s.orientation.w].map(f32::to_bits),
            placed,
            traffic: roam
                .traffic
                .iter()
                .flat_map(|t| t.cars.iter().filter(|c| c.lane.is_some()))
                .map(|c| [c.state.position.x, c.state.position.y, c.state.position.z].map(f32::to_bits))
                .collect(),
            racers: roam.encounters.as_ref().map_or(0, |e| e.cars.len()),
            timers,
        };
    }
    // The same free roam's parts lent to the session each tick.
    let Roam { traffic, encounters: mut enc, env, .. } = w.roam.take().unwrap();
    let triggers = env.route_triggers;
    let (drive, _, _, _, _, mut rng, _, _) = w.into_parts();
    let mut drive = Some(drive);
    let (mut scene, mut crowd, mut traffic, mut style, mut camera) = (None, None, traffic, None, None);
    let mut timers = Vec::new();
    for _ in 0..(secs / dt) as u32 {
        let mut s = RoamSession {
            world: Session { drive: &mut drive, race: None, scene: &mut scene, crowd: &mut crowd, rng: &mut rng },
            encounters: &mut enc,
            traffic: &mut traffic,
            roam_style: &mut style,
            roam_camera: &mut camera,
        };
        let input = TickInput {
            dt,
            world: WorldMode::Explore,
            controls: Controls { throttle: 1.0, ..Default::default() },
            lap_info: false,
            camera: 0,
            fov_offset: 0.0,
            free_purge: false,
            ai: Some(&d.ai),
            route_triggers: &triggers,
            roam: Some(&roam),
        };
        let events = s.step(&input);
        if let Some(EncounterTick { timer: Some(t), .. }) = events.encounters {
            timers.push(t.to_bits());
        }
        s.step_roam(&input, None);
    }
    let s = &drive.unwrap().state;
    let (p, v) = (s.position, s.velocity);
    Drove {
        me: [p.x, p.y, p.z, v.x, v.y, v.z, s.orientation.w].map(f32::to_bits),
        placed,
        traffic: traffic
            .iter()
            .flat_map(|t| t.cars.iter().filter(|c| c.lane.is_some()))
            .map(|c| [c.state.position.x, c.state.position.y, c.state.position.z].map(f32::to_bits))
            .collect(),
        racers: enc.as_ref().map_or(0, |e| e.cars.len()),
        timers,
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_free_roam_drive_with_traffic_runs_with_no_window() {
    testkit::game();
    let a = drive(12.0, 1.0 / 60.0, false);
    assert!(a.placed > 3, "the fill placed traffic: {}", a.placed);
    let moved = Vec3::new(f32::from_bits(a.me[3]), f32::from_bits(a.me[4]), f32::from_bits(a.me[5])).length();
    assert!(moved > 2.0, "the car drove off: {moved}");
    assert!(!a.traffic.is_empty(), "the traffic is still on the road");
    assert_eq!(drive(12.0, 1.0 / 60.0, false), a, "the same drive gives the same bits");
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_free_roam_drive_with_the_careers_encounters_runs_with_no_window() {
    testkit::game();
    let a = drive(12.0, 1.0 / 60.0, true);
    assert_eq!(a.racers, ob_sim::outrun::CARS, "the encounter racers are set up");
    assert!(a.timers.len() > 600, "the encounter manager's frame ran every tick: {}", a.timers.len());
    assert!(f32::from_bits(*a.timers.last().unwrap()) < 0.0, "its timer ran out");
    assert_eq!(drive(12.0, 1.0 / 60.0, true), a, "the same drive gives the same bits");
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn free_roam_handed_to_the_world_runs_as_the_session_lent_each_tick() {
    testkit::game();
    // The traffic alone, then with the career's encounters (their frame, the career's side, then the cars).
    assert_eq!(drive_on(12.0, 1.0 / 60.0, false, true), drive(12.0, 1.0 / 60.0, false));
    assert_eq!(drive_on(12.0, 1.0 / 60.0, true, true), drive(12.0, 1.0 / 60.0, true));
}
