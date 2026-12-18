//! A time trial's world with no window, graphics or audio: one car alone on a track's route, from the game's data and
//! nothing else (docs/developing/operator-data.md). A server builds the world a recorded trial starts in from its
//! operator's copy of the game with [`time_trial`]; the game's trial (#734) is meant to start through the same function,
//! so a run recorded by one re-simulates on the other.
//!
//! What a trial is: the track's route in one direction, the car stock (its parts and tuning at the game's defaults), no
//! opponents, no traffic and no start scene (the grid, the countdown's 0.9 s steps, the green light), at the world clock
//! the run says, on the game's native player options (difficulty Medium, automatic gearbox, Stability Control as the
//! game's defaults have it). The random draws follow the game's own order for a race load (`Game::boot_draws`,
//! `Game::world_build`, the player car's render info), so the shared generator's state at the first tick is the game's.
use crate::*;
use ob_assets::car::{Car, CarType};
use ob_assets::world::BarrierSetup;
use ob_core::game_rng::GameRng;
use ob_core::race_mode::RaceMode;
use ob_formats::formats::part_data::PartDb;
use ob_map::frontend::career::Track;
use ob_sim::rng_sites;
use std::path::Path;

/// The game's own data a trial reads, as the game reads it at its start (GLOBALB's tables).
pub struct TrialData<'a> {
    /// The game folder.
    pub root: &'a Path,
    pub parts: &'a PartDb,
    pub car_types: &'a [CarType],
    pub tricks: &'a [ob_sim::drift::TrickDef],
    pub packages: &'a [ob_assets::performance::Package],
    pub tuning: &'a [ob_assets::tuning::Unlock],
}

/// What a trial is asked for (a run's header names it).
#[derive(Clone, Debug)]
pub struct Trial<'a> {
    /// The track (a race track of the game's table).
    pub track: &'a Track,
    /// The route is driven backward (the track must run both ways).
    pub backward: bool,
    /// Laps; a route that does not loop is one lap whatever is asked.
    pub laps: u32,
    /// The car's name (one of the game's car types).
    pub car: &'a str,
    /// The world clock the drive starts at (seconds); None: the game's own.
    pub clock: Option<f32>,
    /// The run's seed: the generator's state at the process start.
    pub seed: u64,
}

/// The player's difficulty option's default (Medium, 0x515B15).
pub const DIFFICULTY: usize = 1;

/// The world of `trial`, at the grid with its countdown to run.
pub fn time_trial(data: &TrialData, trial: &Trial) -> Result<World> {
    let Trial { track, backward, car: car_name, .. } = *trial;
    if backward && !track.reversible {
        anyhow::bail!("track {} does not run backward", track.number);
    }
    let car_type = data
        .car_types
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(car_name))
        .with_context(|| format!("no car {car_name}"))?;
    // The start-up's draws (`Game::boot_draws`, no sound): the boot seed, the lens set-up, the input binding, the
    // traffic model slots, the main menu car's render info.
    let mut rng = GameRng::boot(trial.seed);
    let paints = rng_sites::traffic_paints(data.parts, data.car_types);
    let lens = ob_sim::weather::LensSetup::boot(&mut rng);
    rng_sites::input_bind(&mut rng);
    rng_sites::model_slots(&mut rng, None, &paints);
    rng_sites::render_info(&mut rng);

    // The route and the grid (`Game::drive_to_grid`).
    let route = ob_map::frontend::career::load_route(data.root, track, backward)?;
    let (at, heading) = route.grid.first().copied().unwrap_or_else(|| {
        let a = route.checkpoints[0];
        let b = route.checkpoints[1];
        (a.extend(0.0), ob_core::detmath::atan2((b - a).y, (b - a).x))
    });
    let barriers = BarrierSetup {
        track: track.number as i16 as i32,
        free_roam: false,
        career: false,
        stage: 0,
        reversed: backward,
        owns_car: false,
    };
    let region = track.region.as_str();
    let world = ob_assets::world::World::load(data.root, region)?;
    let car = Car::load_tuned(
        data.root,
        &car_type.name,
        &Default::default(),
        data.packages,
        &|_| false,
        Some((data.tuning, &Default::default())),
    )?;
    let mode = RaceMode::FreeRoam;
    let mut drive = Drive::new(WorldSetup {
        region: region.into(),
        world,
        car,
        at,
        heading,
        camera_kind: ob_sim::chase::VIEW_ORDER[3],
        fov_offset: 0.0,
        clock: trial.clock,
        lens: Some(lens),
    });
    drive.state.stability_off = true;
    drive.barriers = barriers;
    drive.world.set_up_barriers(&barriers);
    let race_track = Some(barriers.track as u32);
    drive.weather.set_covers([5, 6].map(|k| {
        ob_assets::frontend::career::triggers::RouteTriggers::load_kind_for(data.root, region, race_track, k)
    }));
    drive.world.set_track(barriers.track as u32);
    drive.car.set_race(mode);
    drive.state.ground.barriers = drive.world.racer_barriers(&barriers);
    drive.place(at, heading);
    drive.roam = Default::default();
    drive.state.start_race(mode);
    let z = drive.world.grid_height(at);
    drive.place(glam::Vec3::new(at.x, at.y, z), heading);
    drive.state.held = true;
    drive.car.car_type.handling.shift_window_scale = ob_assets::handling::drag_shift_scale(false, false, DIFFICULTY);
    drive.car.car_type.handling.difficulty = DIFFICULTY;

    // The race (`Game::start_round`).
    let laps = if route.loops { trial.laps.max(1) } else { 1 };
    let class = drive.car.car_type.handling.performance_class;
    let mut race = crate::setup::new_race(route, laps, mode, true, data.tricks, class, true, at.truncate());
    race.reversed = backward;
    race.start_gap = track.start_gap[usize::from(backward)];
    race.start_kind = track.start_kind;
    // The world build's draws, then the player car's render info (`Game::race_world_cars`).
    race.racers.cars.rng = {
        let mut world = rng_sites::world_seed(&mut rng);
        rng_sites::model_slots(&mut rng, Some(&mut world), &paints);
        drive.weather.rain_init(&mut rng);
        world
    };
    rng_sites::render_info(&mut rng);
    crate::setup::finish_order(&mut race);

    let settings = RaceSettings { lap_info: false, camera: 3, fov_offset: Some(0.0), free_purge: false };
    Ok(World::from_parts(
        drive,
        race,
        RaceEnv { ai: None, route_triggers: ob_assets::frontend::career::triggers::RouteTriggers::load(data.root) },
        None,
        None,
        rng,
        Default::default(),
        settings,
    ))
}
