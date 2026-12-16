use super::lineup::Roster;
use crate::*;
use ob_assets::frontend::career::events::Event;
use ob_core::game_rng::GameRng;
use ob_sim::opponents::GridOrder;
use std::path::Path;

/// What the line-up settled: each rival's car key (looks and performance) and the grid slots (the player's first).
pub struct FieldPlan {
    pub fits: Vec<RivalKey>,
    pub slots: Vec<usize>,
}

/// The grid and the line-up of a race's field before its cars are loaded (0x5260C0 then 0x5264B0): a new field is
/// drawn and dressed (`Roster::lineup_dressed`), a field kept from a race before (Restart, Next Race) keeps its
/// looks and grid slots (no draw). The player moves to the slot the order puts it on. `parity` is the check
/// harness's aim for the player's slot (the original's), None in play.
#[allow(clippy::too_many_arguments)]
pub fn plan_field(
    roster: &Roster,
    event: &Event,
    race: &mut Race,
    mode: RaceMode,
    order: GridOrder,
    quick: bool,
    rng: &mut GameRng,
    drive: &mut Drive,
    parity: Option<Vec2>,
) -> FieldPlan {
    let player = roster.lineup_player(&drive.car);
    let player_car = player.0;
    // A new field: each entrant picked and dressed in turn (`lineup_dressed`); a field kept from a race before is
    // dressed below when its looks are not kept.
    let mut dressed = None;
    if race.field.lineup.is_empty() {
        let mut draw = GameRng(rng.0);
        let limit = race.route.grid.len().saturating_sub(1);
        let (lineup, fits) = roster.lineup_dressed(event, player, quick, mode, limit, &mut draw);
        race.field.lineup = lineup;
        dressed = Some(fits);
        *rng = draw;
    }
    // The rest goes in grid order, so the random draws keep their order.
    let entries = race.field.lineup.len().min(race.route.grid.len().saturating_sub(1));
    // A field that has raced (Restart, Next Race) keeps its looks and grid slots (`Field::slots`): no draw.
    let kept = race.field.looks.len() == entries
        && race.field.slots.len() == entries + 1
        && race.field.slots.iter().all(|&s| s < race.route.grid.len());
    let (fits, slots) = if kept {
        (race.field.looks.clone(), race.field.slots.clone())
    } else {
        let fits = match dressed {
            Some(fits) => fits,
            None => {
                let mut draw = GameRng(rng.0);
                let fits = roster.rival_fits(&race.field.lineup[..entries], quick, mode, player_car, &mut draw);
                *rng = draw;
                fits
            }
        };
        // The grid slots (0x5264B0, after the line-up's and looks' draws): the player moves off slot 0 when the
        // order puts it elsewhere.
        let mut slots = ob_sim::opponents::grid_slots(order, entries, rng);
        if let Some(at) = parity
            && let Some(want) = (0..race.route.grid.len().min(slots.len())).min_by(|&a, &b| {
                race.route.grid[a].0.truncate().distance(at).total_cmp(&race.route.grid[b].0.truncate().distance(at))
            })
            && let Some(k) = slots.iter().position(|&x| x == want)
        {
            // The racer that drew the original's player slot gives it up.
            slots.swap(0, k);
        }
        race.field.looks = fits.clone();
        race.field.slots = slots.clone();
        (fits, slots)
    };
    race.grid_slot = slots[0];
    if slots[0] != 0
        && let Some(&(at, heading)) = race.route.grid.get(slots[0])
    {
        let z = drive.world.grid_height(at);
        drive.place(Vec3::new(at.x, at.y, z), heading);
        drive.state.held = true;
        race.racers.me = Progress::default();
        race.racers.me.place_on_road(&race.route, at.truncate());
    }
    FieldPlan { fits, slots }
}

/// The rivals' cars loaded side by side, as the traffic's are (the game's own load takes loads made ahead first,
/// `Game::line_up_rivals`).
pub fn load_rivals(root: &Path, roster: &Roster, fits: &[RivalKey]) -> Vec<Result<Car>> {
    let packages = roster.packages;
    std::thread::scope(|s| {
        let loads: Vec<_> = fits
            .iter()
            .map(|(name, installed, fitted)| {
                s.spawn(move || Car::load_upgraded(root, name, installed, packages, &|id| fitted.contains(&id)))
            })
            .collect();
        loads.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

/// Seats the loaded `cars` on the grid as the race's rivals, in entry order: each car's race set-up, its place on the
/// four wheels' ground, its AI route, target speed and driver (0x5F4A00, 0x5B6130, 0x5EF000, 0x4260B0).
pub fn seat_rivals(
    roster: &Roster,
    event: &Event,
    race: &mut Race,
    mode: RaceMode,
    d: &Drive,
    plan: &FieldPlan,
    cars: Vec<Result<Car>>,
) -> Result<()> {
    let Some(routes) = race.racers.ai_routes.as_ref() else { return Ok(()) };
    let (ai, slots) = (roster.ai, &plan.slots);
    let (difficulty, throttle) = (roster.x.difficulty, roster.x.throttle);
    for ((i, e), car) in race.field.lineup.iter().enumerate().zip(cars) {
        let &(at, heading) = &race.route.grid[slots[i + 1]];
        let mut car = car?;
        car.set_race(mode);
        // The drift assist reads the race difficulty (0x5AC317).
        car.car_type.handling.difficulty = difficulty;
        // The racer set-up (0x5B6130) of an AI racer in a drag race: the clutch factor outside the career and the
        // skill row's shift offset ranges (the row as below).
        let skill_row = event.opponents.get(i).map_or(0, |o| o.difficulty[difficulty] as usize);
        ob_assets::handling::drag_ai_shift_setup(
            &mut car.car_type.handling,
            roster.x.career,
            ai.tuning.shift_ranges(skill_row),
        );
        // The grid slot's ground (0x5EB5E0), then the racer set-up's placement on the four wheels' ground (0x5F4A00).
        let road = d.world.grid_height(at);
        let mut state = CarState::placed(&car.car_type, &d.world, Vec3::new(at.x, at.y, road), heading);
        // An AI racer (owner kind 2) takes the race's barrier groups too (0x604270 → 0x5F54B0).
        state.ground.barriers = d.world.racer_barriers(&d.barriers);
        // The race start (0x403C20) gives every AI racer player 1's Stability Control byte (car +0x464).
        state.stability_off = roster.x.stability_off;
        // Each racer's shift offsets (0x594720) from its own sequence (fixed per grid entry; no other random state is
        // drawn).
        state.drivetrain = Some(ob_assets::handling::Drivetrain::seeded(
            &car.car_type.handling,
            0x1234_5678 ^ (i as u32 + 1).wrapping_mul(0x9E37_79B9),
        ));
        let mut progress = Progress::default();
        progress.place_on_road(&race.route, at.truncate());
        let h = &car.car_type.handling;
        // The driver tables' skill row: the entry's byte for the difficulty (+0x08 + 0x89E7F4).
        let row = skill_row;
        // Racer number 100 + i (car +0x0A): its start hold (0x5EF000), which returns 0 in a drag race (0x89E7D8 /
        // 0x890108 at 0x5EF000..0x5EF014), so a drag rival holds no GetUnstuck, Block or junction for its first 12 s.
        let route = ob_sim::ai::route::RacerRoute::start_in(
            routes,
            state.position,
            {
                let (sin, cos) = ob_core::detmath::sin_cos(heading);
                Vec2::new(cos, sin)
            },
            car.car_type.handling.race.drag(),
        )
        .map(|mut r| {
            r.branch_hold = if race.drag { f32::NEG_INFINITY } else { ob_sim::ai::route::start_hold(100 + i as i32) };
            r.hold_spares_contacts = race.start_kind == 1;
            r
        });
        let driver = ob_sim::ai::driver::AiDriver::new(h, car.car_type.suv, ob_sim::ai::driver::THROTTLE_CAP[throttle]);
        let accel: Box<dyn Fn(f32) -> f32> = Box::new(ob_assets::handling::acceleration(h));
        // No draw: the racers draw on the world generator; this own generator is never read by a think.
        let rng = GameRng::default();
        // A drift race: the DriftDriver (0x4260B0) and the racer's own style and drift managers (0x5F7A10; 0x56D7E0:
        // the AI's rate 0x79DAF0[0x89E7F4]).
        let drifting = mode.drift();
        let class = h.performance_class;
        let style = drifting.then(|| {
            ob_sim::drift::StyleManager::new(roster.tricks.to_vec(), ob_sim::drift::mode_mask(mode, !race.route.loops))
        });
        let scorer =
            drifting.then(|| ob_sim::drift::DriftManager::new(class, ob_sim::drift::AI_DIFFICULTY[difficulty]));
        race.racers.rivals.push(Rival {
            name: e.name.clone(),
            car,
            id: CarId::new(),
            state,
            progress,
            block_row: event.opponents.get(i).map_or(1, |o| o.block.clamp(0, 2) as usize),
            route,
            speed: ob_sim::ai::route::SpeedTarget::new(row),
            driver,
            controls: Default::default(),
            rng,
            accel,
            unstuck: Default::default(),
            actions: Default::default(),
            lane: Default::default(),
            // Held from the race-state notices before the green (0x429B70: vt+0x1C(state ≠ 4) on the driver, the
            // DriftDriver's +0x23C, 0x405B10: gas and brake 1, the wheels straight, neutral), so a drift rival
            // stands from the scene's cut (state 3) to the green (state 4).
            drift: drifting.then(|| {
                let mut d = ob_sim::ai::driver::DriftDriver::default();
                d.hold = true;
                d
            }),
            style,
            scorer,
            refill: (0.0, 0.0),
            hold: HOLD_TICKS,
            slot: slots[i + 1],
            belt: BeltState::default(),
            think: Default::default(),
            retained: None,
            view: Default::default(),
        });
    }
    Ok(())
}
