//! Races with opponents, set up and run with no window: the Quick Race types and a tournament's rounds go through
//! `setup` (the line-up, the grid, the cars seated) and `Session::step`.
use crate::AiData;
use crate::setup::{self, LineupExtras, Roster};
use crate::testkit;
use crate::tests::test_track;
use glam::Vec3;
use ob_assets::car::{Car, CarType, Preset};
use ob_assets::frontend::career::events::{Category, Event, EventKind, Opponent};
use ob_assets::performance::Package;
use ob_core::race_mode::RaceMode;
use ob_formats::formats::bundle::chunks;
use ob_sim::drive::Controls;
use ob_sim::opponents::GridOrder;
use std::path::PathBuf;

/// The game's data the set-up reads, from GLOBALB (as the game reads it at its start).
pub(crate) struct Data {
    pub(crate) root: PathBuf,
    pub(crate) car_types: Vec<CarType>,
    pub(crate) car_records: Vec<(String, Vec<u8>)>,
    pub(crate) parts: ob_formats::formats::part_data::PartDb,
    pub(crate) presets: Vec<Preset>,
    pub(crate) packages: Vec<Package>,
    pub(crate) tricks: Vec<ob_sim::drift::TrickDef>,
    pub(crate) ai: AiData,
}

pub(crate) fn ai_data() -> AiData {
    data().ai
}

pub(crate) fn data() -> Data {
    let root = testkit::game_root();
    let globalb = ob_assets::car::shared_file(&ob_core::game_fs::path(&root, "GLOBAL/GLOBALB.BUN")).unwrap();
    let lzc =
        ob_formats::formats::jdlz::decompress(&ob_core::game_fs::read(&root, "GLOBAL/GlobalB.lzc").unwrap()).unwrap();
    let career = chunks(&lzc, 0).find(|c| c.id == 0x8003_4A10).expect("the career chunk");
    Data {
        car_types: ob_assets::car::parse_car_types(&globalb).unwrap(),
        car_records: ob_assets::car::car_type_records(&globalb).unwrap(),
        parts: ob_formats::formats::part_data::PartDb::load(&globalb).unwrap(),
        presets: ob_assets::car::parse_presets(&globalb),
        packages: career.child(0x34A15).map(|c| ob_assets::performance::parse(c.body)).unwrap_or_default(),
        tricks: ob_sim::drift::parse_tricks(&globalb),
        ai: AiData {
            tuning: ob_sim::ai::route::AiTuning::parse(&globalb).expect("the AI tuning"),
            presets: ob_sim::ai::route::Presets::parse(&globalb),
            bounds: ob_sim::opponents::Bounds::parse(&globalb).expect("the rating bounds"),
            curves: ob_sim::ai::route::ClassCurves::parse(&globalb),
        },
        root,
    }
}

/// An event of `kind` with `rivals` opponents: RANDOM cars (a Quick Race's set-up) or skill-rowed career entries.
pub(crate) fn event(kind: EventKind, track: u16, rivals: usize, career: bool) -> Event {
    let random = ob_formats::formats::hash::bin_hash("RANDOM");
    Event {
        index: 0,
        name: String::new(),
        movie: String::new(),
        won_movie: String::new(),
        kind,
        category: Category::Normal,
        stage: 1,
        track,
        variant: 0,
        laps: 2,
        reward: 0,
        marker: 0,
        unlock: 0,
        tier: 0,
        suv: false,
        requirement: 0,
        always: false,
        traffic: 0,
        throttle: 1,
        races: vec![(track, 0, 2), (track, 0, 2)],
        opponents: (0..rivals)
            .map(|i| Opponent {
                name: format!("RIVAL{i}"),
                mode: if career { 0 } else { 1 },
                skill: 4 + i as u8,
                car: random,
                difficulty: [1, 2, 3],
                block: 1,
            })
            .collect(),
        goals: Vec::new(),
        sender: 0,
    }
}

fn roster<'a>(d: &'a Data, x: LineupExtras) -> Roster<'a> {
    Roster {
        root: &d.root,
        car_types: &d.car_types,
        car_records: &d.car_records,
        parts: &d.parts,
        presets: &d.presets,
        packages: &d.packages,
        tricks: &d.tricks,
        ai: &d.ai,
        x,
    }
}

/// The stock 240SX as the best human racer a Quick Race's rivals are matched to.
fn human(d: &Data, mode: RaceMode) -> ob_sim::ai::route::HumanPerf {
    let (_, record) = d.car_records.iter().find(|(n, _)| n.eq_ignore_ascii_case("240SX")).unwrap();
    let mut h = ob_assets::handling::parse_handling(record);
    ob_assets::handling::setup_performance(&mut h, RaceMode::FreeRoam);
    let none = std::collections::BTreeSet::new();
    ob_sim::ai::route::HumanPerf {
        rating: h.performance_rating,
        score: ob_sim::ai::route::fitted_score(record, &d.packages, &none, &d.ai.bounds, mode),
        nitrous: 0,
    }
}

/// What a race left: the race's clock, the player's and each rival's state bits, and the field's car names.
#[derive(Debug, PartialEq)]
struct Raced {
    clock: f32,
    me: [u32; 7],
    rivals: Vec<[u32; 7]>,
    cars: Vec<String>,
    slots: Vec<usize>,
}

fn bits(s: &ob_sim::drive::CarState) -> [u32; 7] {
    let (p, v) = (s.position, s.velocity);
    [p.x, p.y, p.z, v.x, v.y, v.z, s.orientation.w].map(f32::to_bits)
}

/// A world with a race of `mode` on the event's track through the set-up, at the grid with its countdown to run: the
/// player's car, `rival_count` rivals. `field` carries a tournament's rivals over from the race before.
pub(crate) fn race_world(
    d: &Data,
    event: &Event,
    mode: RaceMode,
    quick: bool,
    rival_count: usize,
    field: Option<crate::Field>,
) -> (crate::World, Vec<usize>) {
    let root = &d.root;
    let track = test_track(event.track);
    let route = ob_map::frontend::career::load_route(root, &track, false).unwrap();
    let (at, heading) = route.grid.first().copied().expect("the route has a grid");
    let laps = if route.loops { 2 } else { 1 };
    let mut w = crate::World::new(
        crate::WorldSetup {
            region: track.region.clone(),
            world: ob_assets::world::World::load(root, &track.region).unwrap(),
            car: Car::load(root, "240SX").unwrap(),
            at,
            heading,
            camera_kind: ob_sim::chase::VIEW_ORDER[0],
            fov_offset: 0.0,
            clock: None,
            lens: None,
        },
        7,
    );
    let z = w.drive.world.grid_height(at);
    w.drive.place(Vec3::new(at.x, at.y, z), heading);
    w.drive.car.set_race(mode);
    w.drive.state.start_race(mode);
    w.drive.state.held = true;
    let class = w.drive.car.car_type.handling.performance_class;
    let mut race = setup::new_race(route, laps, mode, quick, &d.tricks, class, false, at.truncate());
    if let Some(f) = field {
        race.field = f;
    }
    race.racers.ai_routes = ob_sim::ai::route::AiRoutes::load(root, &track, false)
        .ok()
        .map(|r| ob_sim::ai::route::AiRoutes { race_coords: true, ..r });
    let extras = LineupExtras {
        human: Some(human(d, mode)),
        difficulty: 1,
        throttle: event.throttle as usize,
        ..Default::default()
    };
    let order = if quick { GridOrder::Shuffled } else { GridOrder::career(event.kind) };
    let roster = roster(d, extras);
    let plan = setup::plan_field(&roster, event, &mut race, mode, order, quick, &mut w.rng, &mut w.drive, None);
    assert_eq!(plan.fits.len(), rival_count, "the grid has room for the field");
    let cars = setup::load_rivals(root, &roster, &plan.fits);
    setup::seat_rivals(&roster, event, &mut race, mode, &w.drive, &plan, cars).unwrap();
    setup::racing_speeds(&mut race, Some(&d.ai), &track);
    setup::finish_order(&mut race);
    let env = crate::RaceEnv {
        ai: Some(ai_data()),
        route_triggers: ob_assets::frontend::career::triggers::RouteTriggers::load(root),
    };
    w.start_race(race, env);
    (w, plan.slots)
}

/// `ticks` ticks of throttle (the countdown, the green light, then the race).
fn run_ticks(w: &mut crate::World, ticks: u32, dt: f32) {
    let input = crate::TickInputs { controls: Controls { throttle: 1.0, ..Default::default() }, dt };
    for _ in 0..ticks {
        w.step(&input);
    }
}

fn raced(w: &crate::World, slots: Vec<usize>) -> Raced {
    let race = w.race.as_ref().unwrap();
    Raced {
        clock: race.timing.clock,
        me: bits(&w.drive.state),
        rivals: race.racers.rivals.iter().map(|r| bits(&r.state)).collect(),
        cars: race.racers.rivals.iter().map(|r| r.car.car_type.name.clone()).collect(),
        slots,
    }
}

/// A race of `kind` on `track` through the set-up and `World::step`: the countdown, the green light and `secs` of
/// throttle. `field` carries a tournament's rivals over from the race before.
fn race(
    d: &Data,
    event: &Event,
    mode: RaceMode,
    quick: bool,
    rival_count: usize,
    secs: f32,
    dt: f32,
    field: Option<crate::Field>,
) -> (Raced, crate::Field) {
    let (mut w, slots) = race_world(d, event, mode, quick, rival_count, field);
    run_ticks(&mut w, ((crate::race::COUNTDOWN + secs) / dt) as u32, dt);
    let r = raced(&w, slots);
    (r, w.race.unwrap().field)
}

fn travelled(bits: &[u32; 7]) -> f32 {
    Vec3::new(f32::from_bits(bits[3]), f32::from_bits(bits[4]), f32::from_bits(bits[5])).length()
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_quick_race_runs_with_opponents_and_no_window() {
    testkit::game();
    let d = data();
    for (kind, mode) in [
        (EventKind::Circuit, RaceMode::FreeRoam),
        (EventKind::Sprint, RaceMode::FreeRoam),
        (EventKind::Drag, RaceMode::Drag),
        (EventKind::Drift, RaceMode::Drift),
        (EventKind::StreetX, RaceMode::StreetX),
    ] {
        let ev = event(kind, 4705, 3, false);
        let (a, _) = race(&d, &ev, mode, true, 3, 8.0, 1.0 / 60.0, None);
        assert_eq!(a.rivals.len(), 3, "{kind:?}: three rivals");
        assert!(a.clock > 4.0, "{kind:?}: the race clock started: {}", a.clock);
        assert!(
            a.rivals.iter().any(|r| travelled(r) > 5.0),
            "{kind:?}: a rival drove off: {:?}",
            a.rivals.iter().map(travelled).collect::<Vec<_>>()
        );
        let (b, _) = race(&d, &ev, mode, true, 3, 8.0, 1.0 / 60.0, None);
        assert_eq!(a, b, "{kind:?}: the same race gives the same bits");
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_tournament_keeps_its_field_from_round_to_round() {
    testkit::game();
    let d = data();
    // A career tournament: skill-rowed entries (source 0), two races on the one track.
    let ev = event(EventKind::Circuit, 4705, 3, true);
    let (first, field) = race(&d, &ev, RaceMode::FreeRoam, false, 3, 6.0, 1.0 / 60.0, None);
    assert_eq!(first.cars.len(), 3);
    assert_eq!(field.looks.len(), 3, "the set-up left the field's looks");
    assert_eq!(field.slots.len(), 4, "and the grid slots, the player's first");
    // Round two takes the field as it is (no draw): the same cars on the same slots.
    let (second, kept) = race(&d, &ev, RaceMode::FreeRoam, false, 3, 6.0, 1.0 / 60.0, Some(field.clone()));
    assert_eq!(second.cars, first.cars, "the same cars race again");
    assert_eq!(second.slots, first.slots, "from the same slots");
    assert_eq!(kept.looks, field.looks);
    assert_eq!(second, first, "and the same race gives the same bits");
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_straight_run_on_the_drift_track_launches_then_meets_the_wall() {
    testkit::game();
    let d = data();
    // The Test Run's drift and street X cars launch with the minimal set-up (no drive-in is needed): held steering
    // runs them 60 m along track 4708 and into its first corner's wall, which is what a speed read after the first
    // seconds sees as a car that "did not launch".
    for mode in [RaceMode::Drift, RaceMode::StreetX] {
        let ev = event(EventKind::Drift, 4708, 0, false);
        let (early, _) = race(&d, &ev, mode, true, 0, 3.0, 1.0 / 60.0, None);
        let (late, _) = race(&d, &ev, mode, true, 0, 8.0, 1.0 / 60.0, None);
        assert!(travelled(&early.me) > 10.0, "{mode:?}: the car launched: {}", travelled(&early.me));
        assert!(travelled(&late.me) < 2.0, "{mode:?}: and stands at the wall: {}", travelled(&late.me));
    }
}

/// Everything of the world that a tick changes and the game reads back, as one hash: the cars (the player's, the
/// rivals', the traffic's), the camera, the clocks and the generator.
pub(crate) fn world_hash(w: &crate::World) -> u64 {
    use ob_map::tools::map::sim::format::StateHash;
    let mut h = StateHash::default();
    let d = &w.drive;
    h.car(0, d.state.position, d.state.orientation, d.state.velocity, d.state.spin);
    let mut words = vec![
        d.clock.to_bits(),
        d.world_clock.tick,
        d.camera.position.x.to_bits(),
        d.camera.position.y.to_bits(),
        d.camera.position.z.to_bits(),
        w.rng.0,
    ];
    if let Some(r) = w.race.as_ref() {
        for (i, rv) in r.racers.rivals.iter().enumerate() {
            h.car(1 + i as u32, rv.state.position, rv.state.orientation, rv.state.velocity, rv.state.spin);
            words.push(rv.rng.0);
            words.push(rv.progress.along.to_bits());
        }
        if let Some(t) = r.racers.traffic.as_ref() {
            for (i, c) in t.cars.iter().enumerate() {
                h.car(100 + i as u32, c.state.position, c.state.orientation, c.state.velocity, c.state.spin);
            }
            words.push(t.field.rng.0);
        }
        words.push(r.timing.clock.to_bits());
        words.push(r.racers.me.along.to_bits());
        words.push(r.racers.ai_frames as u32);
    }
    if let Some(r) = w.roam.as_ref() {
        for (i, c) in r.traffic.iter().flat_map(|t| t.cars.iter()).enumerate() {
            h.car(100 + i as u32, c.state.position, c.state.orientation, c.state.velocity, c.state.spin);
        }
        words.extend(r.traffic.as_ref().map(|t| t.field.rng.0));
        if let Some(e) = r.encounters.as_ref() {
            for (i, c) in e.cars.iter().enumerate() {
                h.car(200 + i as u32, c.state.position, c.state.orientation, c.state.velocity, c.state.spin);
            }
            words.extend([u32::from(e.state), u32::from(e.career), e.timer.to_bits(), e.clock.to_bits()]);
            words.extend(e.outrun.as_ref().map(|o| o.clock.to_bits()));
        }
    }
    for x in words {
        h.tick(u64::from(x));
    }
    h.0
}

/// `ticks` ticks of the race's throttle, each tick's hash after it.
fn hashes(w: &mut crate::World, ticks: u32, dt: f32) -> Vec<u64> {
    let input = crate::TickInputs { controls: Controls { throttle: 1.0, ..Default::default() }, dt };
    (0..ticks)
        .map(|_| {
            w.step(&input);
            world_hash(w)
        })
        .collect()
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_race_snapshot_restores_into_a_new_world_and_runs_on_identically() {
    testkit::game();
    let d = data();
    let dt = 1.0 / 60.0;
    // A race with three rivals; the snapshot is taken in the race's first seconds, with the cars
    // moving and the rivals thinking.
    for (kind, mode, at_tick) in [
        (EventKind::Circuit, RaceMode::FreeRoam, 330),
        (EventKind::Sprint, RaceMode::FreeRoam, 480),
        (EventKind::Drift, RaceMode::Drift, 330),
    ] {
        let ev = event(kind, 4705, 3, false);
        let (mut a, _) = race_world(&d, &ev, mode, true, 3, None);
        hashes(&mut a, at_tick, dt);
        let snap = a.snapshot().expect("a snapshot of a race with no scene");
        assert!(a.race.as_ref().unwrap().timing.clock > 0.0, "{kind:?}: the green light has passed");
        let straight = hashes(&mut a, 300, dt);
        // A new world in the same process, run another way first so a restore has something to overwrite.
        let (mut b, _) = race_world(&d, &ev, mode, true, 3, None);
        let input = crate::TickInputs { controls: Controls { brake: 1.0, steer: 0.5, ..Default::default() }, dt };
        for _ in 0..200 {
            b.step(&input);
        }
        assert_ne!(world_hash(&b), snap_hash(&snap, &d, &ev, mode));
        b.restore(&snap).unwrap();
        assert_eq!(hashes(&mut b, 300, dt), straight, "{kind:?}: the restored run is the uninterrupted one");
        // The same world restored in place (a rollback) gives the same run again.
        a.restore(&snap).unwrap();
        assert_eq!(hashes(&mut a, 300, dt), straight, "{kind:?}: restored in place");
    }
}

/// Every race type run some ticks, its snapshot restored into a new world in the same process, and both run on: every
/// tick's root hash (`state_hash`, the one a run file's `H` record carries) is the uninterrupted run's.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_race_of_every_type_goes_on_from_its_snapshot_with_every_ticks_root_hash() {
    testkit::game();
    let d = data();
    let dt = 1.0 / 60.0;
    let roots = |w: &mut crate::World, n: u32, controls: Controls| -> Vec<u64> {
        (0..n)
            .map(|_| {
                w.step(&crate::TickInputs { controls, dt });
                w.root_hash()
            })
            .collect()
    };
    for (kind, mode, track, rivals) in [
        (EventKind::Circuit, RaceMode::FreeRoam, 4705, 3),
        (EventKind::Sprint, RaceMode::FreeRoam, 4705, 3),
        (EventKind::Drag, RaceMode::Drag, 4709, 0),
        (EventKind::Drift, RaceMode::Drift, 4705, 3),
        (EventKind::StreetX, RaceMode::StreetX, 4705, 3),
        (EventKind::Special, RaceMode::FreeRoam, 4705, 3),
    ] {
        let ev = event(kind, track, rivals, false);
        let new = || race_world(&d, &ev, mode, true, rivals, None).0;
        let mut a = new();
        // Steering changes lanes in a drag race, into its wall.
        let steer = if kind == EventKind::Drag { 0.0 } else { 0.05 };
        let go = Controls { throttle: 1.0, steer, ..Default::default() };
        let before = roots(&mut a, 420, go);
        let snap = a.snapshot().expect("a snapshot of a race with no scene");
        // Each tick of the running race changes the hash; a race that is over (a drag car's engine given up) stands.
        let mut running = 0;
        let straight: Vec<u64> = (0..300)
            .map(|_| {
                let last = a.root_hash();
                let root = roots(&mut a, 1, go)[0];
                if a.outcome.is_none() {
                    running += 1;
                    assert_ne!(root, last, "{kind:?}: tick {running} after the snapshot left the hash as it was");
                }
                root
            })
            .collect();
        assert!(running >= 60, "{kind:?}: the race ran on after its snapshot: {running} ticks");
        // A new world, driven another way first so the restore has something to overwrite.
        let mut b = new();
        let other = roots(&mut b, 150, Controls { brake: 1.0, steer: -0.6, ..Default::default() });
        assert_ne!(other.last(), before.get(149), "{kind:?}: another run");
        b.restore(&snap).unwrap();
        assert_eq!(Some(&b.root_hash()), before.last(), "{kind:?}: the restored state's hash");
        let on = roots(&mut b, 300, go);
        let first = on.iter().zip(&straight).position(|(x, y)| x != y);
        assert_eq!(first, None, "{kind:?}: the first tick after the snapshot whose root hash differs");
    }
}

/// The hash of the world a snapshot holds (a fresh world with it restored).
fn snap_hash(snap: &crate::WorldSnapshot, d: &Data, ev: &Event, mode: RaceMode) -> u64 {
    let (mut w, _) = race_world(d, ev, mode, true, 3, None);
    w.restore(snap).unwrap();
    world_hash(&w)
}

/// A race of the crate's own world written as a run file by the shared writer: the same lines every run, with the cars'
/// frames and a state hash each tick.
fn streamed(d: &Data, ev: &Event, ticks: u32) -> String {
    use crate::stream::{Channels, Streamer};
    use ob_map::tools::map::sim::format::SimMode;
    let (mut w, _) = race_world(d, ev, RaceMode::FreeRoam, true, 3, None);
    let mut s = Streamer::with_channels(Vec::new(), Channels { hash: true, ..Default::default() });
    let input = crate::TickInputs { controls: Controls { throttle: 1.0, ..Default::default() }, dt: 1.0 / 60.0 };
    for _ in 0..ticks {
        w.step(&input);
        s.step(&w.stream_in(), SimMode::Race, input.dt).unwrap();
    }
    s.end("limit").unwrap();
    String::from_utf8(s.out).unwrap()
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_world_streams_its_race_as_a_run_file() {
    testkit::game();
    let d = data();
    let ev = event(EventKind::Sprint, 4705, 3, false);
    let a = streamed(&d, &ev, 300);
    assert_eq!(a.lines().filter(|l| l.starts_with("F ")).count(), 300, "a frame a tick");
    assert!(a.lines().filter(|l| l.starts_with("H ")).count() >= 300, "a hash a tick");
    assert!(a.lines().any(|l| l.starts_with("C ")), "the cars are named");
    assert_eq!(a, streamed(&d, &ev, 300), "the same race writes the same file");
}

/// A whole race on the world alone, as the map editor's simulation runs it: the start scene picked and loaded
/// (`setup::start_scene`), the player's slot on the AI racer controller, then `world_loop::run` through the scene, the
/// countdown, the green light, the race and every racer's finish to the results, at a display of `fps`.
fn whole_race(d: &Data, ev: &Event, fps: u32) -> (String, &'static str, crate::race::RaceOutcome, u64) {
    let (run, why, outcome, hash, _) = whole_race_with(d, ev, fps, None);
    (run, why, outcome, hash)
}

/// [`whole_race`]; `perturb`: None runs `world_loop::run`; Some runs its loop here and writes the state hash's parts
/// of every frame with the shared generator held aside (`shared_rng_tests::parts_but_the_generator`), Some(true) with
/// the shared generator (`World::rng`) changed after every drawn frame of the run (a stand-in for the game's sound
/// draws on it, `shared_rng_tests`).
fn whole_race_with(
    d: &Data,
    ev: &Event,
    fps: u32,
    perturb: Option<bool>,
) -> (String, &'static str, crate::race::RaceOutcome, u64, Vec<[u64; 6]>) {
    use crate::stream::{Channels, Streamer};
    let (mut w, _) = race_world(d, ev, RaceMode::FreeRoam, true, 3, None);
    let race = w.race.as_mut().unwrap();
    setup::clear_scene_slots(race, Some(&mut w.drive));
    // The bare test track has no start kind of its own: the first kind with a scene for it.
    let s = (0..4)
        .find_map(|kind| {
            let track = ob_map::frontend::career::Track { start_kind: kind, ..test_track(ev.track) };
            let mut rng = ob_core::game_rng::GameRng(w.rng.0);
            let s = setup::start_scene(&d.root, &track, race, Some(&w.drive), &mut rng, None, 0.0)?;
            w.rng = rng;
            Some(s)
        })
        .expect("a start scene for the sprint");
    w.scene = Some(s.run);
    w.crowd = s.crowd;
    let routes = race.racers.ai_routes.as_ref().expect("the race's routes");
    let mut a = crate::Autopilot::new(&w.drive, routes, false);
    a.racing = true;
    race.autopilot = Some(a);
    let mut clock = ob_core::frame_clock::TickClock::default();
    let mut s = Streamer::with_channels(Vec::new(), Channels { hash: true, ..Default::default() });
    let input = crate::world_loop::LoopInput::default();
    let mut parts = Vec::new();
    let why = if let Some(perturb) = perturb {
        // `world_loop::run`'s loop, the generator changed after each frame.
        let mut time = 0.0f32;
        let mut frames = 0u64;
        loop {
            if time >= 900.0 {
                break "limit";
            }
            let dt = w.advance_frame(&mut clock, 1_000_000_000 / u64::from(fps), &input);
            time += dt.max(1.0 / 120.0);
            let step = s.step(&w.stream_in(), ob_map::tools::map::sim::format::SimMode::Race, dt).unwrap();
            parts.push(crate::shared_rng_tests::parts_but_the_generator(&w));
            if perturb {
                w.rng.0 ^= crate::shared_rng_tests::perturbation(frames);
            }
            frames += 1;
            if let Some(why) = step {
                break why;
            }
        }
    } else {
        crate::world_loop::run(&mut w, &mut clock, &input, &mut s, 1_000_000_000 / u64::from(fps), 900.0, &|| false)
            .unwrap()
    };
    s.end(why).unwrap();
    let race = w.race.as_ref().unwrap();
    let outcome = w.outcome.clone().unwrap_or_else(|| race.outcome(race.racers.me.finished.unwrap_or(0.0)));
    (String::from_utf8(s.out).unwrap(), why, outcome, world_hash(&w), parts)
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_whole_race_runs_on_the_world_alone_to_its_results_at_any_frame_rate() {
    testkit::game();
    let d = data();
    let ev = event(EventKind::Sprint, 4705, 3, false);
    let (run, why, outcome, hash) = whole_race(&d, &ev, 60);
    assert_eq!(why, "finish", "the race runs to its end");
    let results: Vec<&str> = run.lines().filter(|l| l.starts_with("R ")).collect();
    assert_eq!(results.len(), 4, "a result for each racer: {results:?}");
    assert_eq!(outcome.order.len(), 4);
    let mut places = outcome.places.clone();
    places.sort();
    assert_eq!(places, [1, 2, 3, 4], "every racer placed once");
    assert!(outcome.time > 10.0, "the player's slot raced to the line: {}", outcome.time);
    assert_eq!(whole_race(&d, &ev, 60).0, run, "the same race writes the same file");
    // The display's rate cuts the frames differently, the ticks and the race are the same.
    for fps in [30, 120, 200] {
        let (_, other_why, other, other_hash) = whole_race(&d, &ev, fps);
        assert_eq!((other_why, &other, other_hash), (why, &outcome, hash), "{fps} fps");
    }
}

/// A whole race (its start scene, countdown, race and results) with the shared generator changed after every frame
/// writes the same run file at 30, 60, 120 and 200 fps, as a run is compared (`shared_rng_tests::without_root`):
/// nothing a run compares reads it (`shared_rng_tests`; the camera director and the weather do, and neither is in the
/// file). The root column covers the generator itself and moves with nothing else: every part of the state hash is the
/// same every frame with the generator held aside.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_whole_race_is_the_same_file_whatever_the_shared_generator_holds() {
    use crate::shared_rng_tests::without_root;
    testkit::game();
    let d = data();
    let ev = event(EventKind::Sprint, 4705, 3, false);
    for fps in [30, 60, 120, 200] {
        let (plain, why, outcome, _, _) = whole_race_with(&d, &ev, fps, None);
        let (_, _, _, _, plain_parts) = whole_race_with(&d, &ev, fps, Some(false));
        let (perturbed, pwhy, poutcome, _, perturbed_parts) = whole_race_with(&d, &ev, fps, Some(true));
        assert_eq!(why, "finish", "{fps} fps: the race runs to its end");
        assert_ne!(plain, perturbed, "{fps} fps: the root column covers the shared generator");
        let (plain, perturbed) = (without_root(&plain), without_root(&perturbed));
        let first = plain.lines().zip(perturbed.lines()).position(|(a, b)| a != b);
        assert_eq!(first.map(|i| (plain.lines().nth(i), perturbed.lines().nth(i))), None, "{fps} fps: the first line");
        assert_eq!((plain.lines().count(), pwhy, &poutcome), (perturbed.lines().count(), why, &outcome), "{fps} fps");
        assert_eq!(plain_parts.len(), perturbed_parts.len(), "{fps} fps: the frames");
        let first = plain_parts.iter().zip(&perturbed_parts).position(|(a, b)| a != b);
        let moved = first.map(|t| {
            let names = crate::state_hash::PARTS.iter().enumerate();
            (t, names.filter(|(i, _)| plain_parts[t][*i] != perturbed_parts[t][*i]).map(|(_, n)| *n).collect::<Vec<_>>())
        });
        assert_eq!(moved, None, "{fps} fps: the first frame and the parts of the root the shared generator moved");
    }
}
