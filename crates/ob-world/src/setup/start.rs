use crate::*;
use ob_core::game_rng::GameRng;
use ob_map::frontend::career::Track;
use ob_sim::drift::BoardEntry;
use std::path::Path;

/// A race on `route` at its set-up: every local human racer has a style manager (0x5FC3A6), a drift race also the
/// drift manager (0x5F7A10) on the player's car class, and the player's racer is placed on the road at `at`.
#[allow(clippy::too_many_arguments)]
pub fn new_race(
    route: Route,
    laps: u32,
    mode: RaceMode,
    quick: bool,
    tricks: &[ob_sim::drift::TrickDef],
    class: usize,
    jump_camera: bool,
    at: Vec2,
) -> Race {
    let style = Some(ob_sim::drift::StyleManager::new(tricks.to_vec(), ob_sim::drift::mode_mask(mode, !route.loops)));
    let drift = mode.drift().then(|| ob_sim::drift::DriftManager::new(class, 1.0));
    let mut race = Race::new(route, laps, mode, quick, style, drift, jump_camera);
    race.racers.me.place_on_road(&race.route, at);
    race
}

/// The race's traffic (0x4FE9F0 from the set-up, 0x42F910 each frame) at `level` (1..=3) on the race's own route
/// file, whose records carry the same traffic lanes as free roam's. No seed of its own: its models draw on the shared
/// generator (0x412C9A), its placements on the world's.
pub fn load_traffic(
    race: &mut Race,
    root: &Path,
    car_types: &[ob_assets::car::CarType],
    track: &Track,
    ai: Option<&AiData>,
    at: Vec3,
    level: usize,
) {
    let files = (
        format!("Routes{}{}.bin", track.number, if race.reversed { "B" } else { "F" }),
        format!("Paths{}.bin", track.number),
    );
    let _t = ob_core::prof::span("start_round: Traffic::load");
    race.racers.traffic = Traffic::load(
        root,
        &track.region,
        (&files.0, &files.1),
        car_types,
        Some(track),
        ai.map(|a| &a.tuning),
        ai.map(|a| &a.bounds),
        at,
        level.min(3),
        race.reversed,
        0,
    )
    .map_err(|e| eprintln!("race traffic: {e:#}"))
    .ok();
    // The placer's constructor (0x4179F0, with the world: 0x5FF600) starts its countdown (+0) at the pass interval,
    // 0.3 s in a drag race and 1 s otherwise (0x417A1C..0x417A51), and 0x42F910 counts it down only in race status 4
    // (0x42F967): the first pass comes one interval after the green (observed in the Quick Race drag: the set-up's
    // cars beyond 250 m stand placed at the first reads past the green and are parked between 0.2 and 0.5 s).
    if let Some(t) = race.racers.traffic.as_mut() {
        use ob_sim::ai::traffic::{PLACE_INTERVAL, PLACE_INTERVAL_DRAG};
        t.timer = if race.drag { PLACE_INTERVAL_DRAG } else { PLACE_INTERVAL };
    }
}

/// The racing lines' speeds for the field (0x5E9E90): the field's class ([`ob_sim::ai::route::field_class`]), an AI
/// SUV, the track's speed mode; then the race's traffic reads the same route manager (0x88A320): the network as the
/// race load left it, which in a race is the file itself — 0x5E9E90 prunes only with g_RouteCoordRace clear or
/// 0x88A330 = 1, and 0x88A330 is never set (its one writer, the constructor 0x5E3FA0, clears it; observed 0 in a
/// race, the junction table's live count equal to its length) — plus the racing speeds.
pub fn racing_speeds(race: &mut Race, ai: Option<&AiData>, track: &Track) {
    if let (Some(routes), Some(curves)) = (race.racers.ai_routes.as_mut(), ai.and_then(|a| a.curves.as_ref())) {
        let class = ob_sim::ai::route::field_class(
            !race.quick,
            race.racers.rivals.iter().map(|r| r.car.car_type.handling.performance_class).min(),
        );
        let suv = race.racers.rivals.iter().any(|r| r.car.car_type.suv);
        // The race road is built (0x88F2BE): its lap (0x88F2B0) and loop flag (0x88F2BC) feed the junction-type
        // adjustment on a track without +0x94 bit 1 (0x5E9328).
        let lap = (track.flags & 2 == 0)
            .then_some(ob_sim::ai::route::RaceLap { length: race.route.road.length, wrap: race.route.loops });
        let _t = ob_core::prof::span("start_round: racing_speeds");
        routes.racing_speeds(curves, class, suv, ob_sim::ai::route::speed_mode(track.flags, track.number), lap);
        // Bench aid: NFSU2_BENCH_ROUTEDUMP=file writes the processed network (each record's points' lane speeds,
        // each junction's flags) for comparisons with the original's memory.
        if let Some(path) = debug_env().bench_routedump.clone() {
            let mut out = format!("class {class} suv {suv}\n");
            for (i, r) in routes.file.records.iter().enumerate() {
                for (k, c) in r.points.iter().enumerate() {
                    out += &format!("p {i} {} {k} {:?} {:.1} {:.1}\n", r.id, c.lane_speed, c.position.x, c.position.y);
                }
            }
            for (k, j) in routes.file.junctions.iter().enumerate() {
                out += &format!("j {k} {:08x}\n", j.flags);
            }
            let _ = std::fs::write(path, out);
        }
    }
    if let (Some(t), Some(routes)) = (race.racers.traffic.as_mut(), race.racers.ai_routes.as_ref()) {
        t.routes = routes.file.clone();
    }
}

/// The racers in race order (the player, then the rivals) and the reference lap the gaps are read through.
pub fn finish_order(race: &mut Race) {
    race.order = (0..=race.racers.rivals.len()).collect();
    race.reference = race.lap_reference();
}

/// A drift race's standings at the start (0x56D860, from the first 0x5F7A10 once the list is empty; verified): a node
/// for the human (flag set) and, off the downhill tracks (0x104E–0x1053), one per AI racer (score 0, flag set). On a
/// downhill track (offline, one human) no AI racer is listed; instead three virtual rivals: names from 0x4FE970 (4
/// drawn, 3 used: `draw_names`), a RANDOM car each (0x4FEAF0 with racer numbers 100–102 and the human's car record),
/// the fixed scores of [`ob_sim::drift::virtual_scores`] at the human's class and the difficulty, flag clear.
#[allow(clippy::too_many_arguments)]
pub fn drift_board(
    race: &Race,
    track: u16,
    name: String,
    d: &Drive,
    difficulty: usize,
    car_types: &[ob_assets::car::CarType],
    ai: Option<&AiData>,
    rng: &mut GameRng,
    draw_names: &dyn Fn(&mut GameRng, usize) -> Vec<String>,
) -> Vec<BoardEntry> {
    let car = d.car.car_type.name.clone();
    let mut board = vec![BoardEntry { racer: Some(0), name, car, score: 0.0, flag: true }];
    if !ob_sim::drift::downhill(track) {
        board.extend(race.racers.rivals.iter().enumerate().map(|(i, r)| BoardEntry {
            racer: Some(i + 1),
            name: r.name.clone(),
            car: r.car.car_type.name.clone(),
            score: 0.0,
            flag: true,
        }));
        return board;
    }
    let class = d.car.car_type.handling.performance_class;
    let Some(scores) = ob_sim::drift::virtual_scores(track, class, difficulty) else { return board };
    let player_car = car_types.iter().position(|t| t.name.eq_ignore_ascii_case(&d.car.car_type.name)).unwrap_or(0);
    let rating = |c: usize| ai.map_or(0.0, |a| a.bounds.scale(car_types[c].handling.performance_rating));
    let player_rating = rating(player_car);
    let names = draw_names(rng, 4);
    for (score, name) in scores.into_iter().zip(names) {
        let pool = ob_sim::opponents::car_pool(d.car.car_type.suv);
        let car = ob_sim::opponents::pick_car(rng, pool, player_car, true, player_rating, &|c| {
            if c < car_types.len() { rating(c) } else { 0.0 }
        });
        let car = car.and_then(|c| car_types.get(c as usize)).map_or_else(String::new, |t| t.name.clone());
        board.push(BoardEntry { racer: None, name, car, score, flag: false });
    }
    // The list is sorted each frame (0x56DDE0); the virtual rivals' scores lead from the start.
    ob_sim::drift::sort_board(&mut board);
    board
}
