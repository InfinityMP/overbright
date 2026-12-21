//! `flow::race_setup`'s unit tests and the map tests' helpers (`sprint_mod`, for the tests of live_apply.rs and
//! saved_races.rs; were `crates/ob-game/src/flow/race_setup.rs`'s `mod map_test_tests`; docs/developing/game-crate-split.md,
//! step 4).
use crate::*;
use ob_map::tools::map::format::{CustomRace, MapMod, RaceKind};
use ob_map::tools::map::store;

/// The mod `m` as the player gets it from a friend: exported to a pack, imported into the mods folder, switched on
/// and read back through the mounting the game uses (`mount_all`). The test thread's sandbox holds it all.
pub(crate) fn through_pack(m: &MapMod, id: &str) -> MapMod {
    use ob_assets::mod_packs as packs;
    let maps = store::maps_dir();
    assert!(maps.starts_with(std::env::temp_dir()), "not the test's own maps folder: {}", maps.display());
    // Saved as a folder that is not switched on (so the pack, not the folder, is what the game reads).
    store::save(&maps, id, m).unwrap();
    let out = maps.join("pack-out");
    std::fs::create_dir_all(&out).unwrap();
    let o = packs::ExportOpts {
        version: semver::Version::new(1, 0, 0),
        licence: None,
        derived_ok: true,
        build: "test".into(),
    };
    let e = packs::export_map_mod(&maps, id, &out, None, &o).unwrap();
    packs::set_base(None);
    ob_asset_format::modpack::import(&packs::mods_dir(), &e.to, &packs::engine()).unwrap();
    ob_asset_format::modpack::set_enabled(&packs::mods_dir(), id, true).unwrap();
    let got = packs::mount_all(&maps).into_iter().find(|x| x.0 == id).expect("the pack is mounted").1;
    // Switched off again: the caller runs what it was given, once.
    ob_asset_format::modpack::set_enabled(&packs::mods_dir(), id, false).unwrap();
    got
}

/// A custom race's AI line goes through a pack and the opponents get the same route from it: the line as the pack
/// gives it is the line as it was drawn (bit for bit), so the route file the race set-up makes from it is the same.
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod and a pack)"
)]
fn a_pack_gives_the_opponents_the_same_route_as_the_map_mod() {
    use glam::Vec2;
    let _game = Game::new().unwrap(); // puts this test thread into its own data folder
    let mut race = CustomRace::new("lined", 4001, RaceKind::Circuit);
    race.checkpoints = vec![Vec2::new(0.0, 0.0), Vec2::new(50.0, 0.1)];
    race.ai_line = vec![Vec2::new(0.1, 0.2), Vec2::new(200.3, -0.7), Vec2::new(200.0, 199.9), Vec2::new(-0.25, 200.5)];
    let m = MapMod { name: "Lined".into(), races: vec![race.clone()], ..Default::default() };
    let back = through_pack(&m, "lined-pack");
    let got = &back.races[0];
    assert_eq!(got.ai_line, race.ai_line);
    for loops in [true, false] {
        let (mut a, mut b) = (
            ob_formats::formats::route_data::RouteFile::default(),
            ob_formats::formats::route_data::RouteFile::default(),
        );
        ob_sim::ai::route::custom_line::apply(&mut a, &race.ai_line, loops);
        ob_sim::ai::route::custom_line::apply(&mut b, &got.ai_line, loops);
        assert!(!a.records.is_empty());
        assert_eq!(format!("{a:?}"), format!("{b:?}"), "loops {loops}: the same route");
    }
}

/// A mod in this test's data folder holding a short sprint over the
/// first three checkpoints of a career sprint's track. The data folder
/// is the test thread's sandbox (`test_isolation`, only with
/// `dev-harness`): without it these tests would write into the
/// player's maps folder, so they are ignored then.
pub fn sprint_mod(game: &Game, folder: &str) -> (CustomRace, career::Route) {
    let event = game
        .game_data
        .career
        .events
        .iter()
        .find(|e| e.kind == career::EventKind::Sprint && e.races.first().is_none_or(|r| r.1 & 1 == 0))
        .expect("a sprint")
        .clone();
    let number = event.races.first().map_or(event.track, |r| r.0);
    let track = game.game_data.career.tracks[&number].clone();
    let native = career::load_route(&game.game_data.root, &track, false).unwrap();
    let mut race = CustomRace::new("short", number, RaceKind::Sprint);
    race.checkpoints = native.checkpoints[..3].to_vec();
    let m = MapMod { name: "Test".into(), races: vec![race.clone()], ..Default::default() };
    let dir = store::maps_dir();
    assert!(dir.starts_with(std::env::temp_dir()), "not the test's own maps folder: {}", dir.display());
    store::save(&dir, folder, &m).unwrap();
    store::set_enabled(&dir, folder, true).unwrap();
    ob_assets::tools::map::reload_active();
    (race, native)
}

#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn a_test_run_races_the_custom_race_without_the_save() {
    let mut game = Game::new().unwrap();
    let (race, native) = sprint_mod(&game, "test-run");
    let mut profile = Profile::new("MAP_TEST_RUN");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    let car = profile.car.clone();
    game.profile = Some(profile);
    let t = crate::shell::cli::MapTest { folder: "test-run".into(), race: Some("short".into()), ..Default::default() };
    game.start_map_test(&t).unwrap();
    assert!(game.profile.is_none(), "the save let go: nothing in the run writes it");
    assert_eq!(game.quick.car.as_deref(), Some(car.as_str()), "the save's car");
    let Mode::Race(r) = &game.mode else { panic!("on the grid") };
    assert_eq!(r.route.checkpoints, race.checkpoints);
    assert!(r.route.road.length < native.road.length);
    assert!(r.quick, "a race outside the career");
    assert!(matches!(game.test_view(), crate::shell::cli::TestView::Racing { laps: 1 }));
    for _ in 0..60 {
        game.advance(1.0 / 60.0).unwrap();
    }
    // An unknown race is refused, not raced.
    let mut game = Game::new().unwrap();
    let bad = crate::shell::cli::MapTest { race: Some("nope".into()), ..t };
    assert!(game.start_map_test(&bad).is_err());
}

#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn a_test_run_drives_from_the_spot() {
    let mut game = Game::new().unwrap();
    let (_, route) = sprint_mod(&game, "test-roam");
    game.profile = None;
    // A spot on a city sprint's grid (on the road), heading 90°.
    let at = route.grid.first().map(|g| g.0).unwrap_or(route.checkpoints[0].extend(0.0));
    let t = crate::shell::cli::MapTest { folder: "test-roam".into(), at: Some((at, 90.0)), ..Default::default() };
    game.start_map_test(&t).unwrap();
    assert!(matches!(game.mode, Mode::Explore));
    assert!(game.quick.car.is_some(), "a stock car without a save");
    let d = game.sim.drive.as_ref().unwrap();
    assert!(d.state.position.truncate().distance(at.truncate()) < 5.0, "{} vs {at}", d.state.position);
    assert!((d.state.heading().to_degrees() - 90.0).abs() < 5.0, "{}", d.state.heading().to_degrees());
}

/// Studio's link starts the run over with the mod read again: a race
/// point added in the mod file shows in the run (the world loaded anew,
/// the race on its grid); a race the mod no longer has leaves the run
/// as it was.
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn a_run_starts_over_with_the_mod_read_again() {
    let mut game = Game::new().unwrap();
    let (mut race, native) = sprint_mod(&game, "test-link");
    game.profile = None;
    let t = crate::shell::cli::MapTest { folder: "test-link".into(), race: Some("short".into()), ..Default::default() };
    game.start_map_test(&t).unwrap();
    assert_eq!(game.sim.map_race.as_ref().unwrap().checkpoints.len(), 3);
    race.checkpoints = native.checkpoints[..4].to_vec();
    let m = MapMod { name: "Test".into(), races: vec![race], ..Default::default() };
    store::save(&store::maps_dir(), "test-link", &m).unwrap();
    ob_assets::tools::map::reload_active();
    game.restart_map_test(&t).unwrap();
    assert!(matches!(game.mode, Mode::Race(_)));
    assert_eq!(game.sim.map_race.as_ref().unwrap().checkpoints.len(), 4, "the edit is in the run");
    assert!(game.sim.drive.is_some());
    let gone = crate::shell::cli::MapTest { race: Some("nope".into()), ..t };
    assert!(game.restart_map_test(&gone).is_err());
    assert!(game.sim.drive.is_some() && matches!(game.mode, Mode::Race(_)), "the run as it was");
}

/// The focus: the run starts with the car and the world clock it names,
/// over the link too (a start over with another car), and a car the
/// game does not have leaves the run as it was.
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn a_run_starts_with_the_focus_car_and_clock() {
    let mut game = Game::new().unwrap();
    let (_, route) = sprint_mod(&game, "test-focus");
    game.profile = None;
    let at = route.grid.first().map(|g| g.0).unwrap_or(route.checkpoints[0].extend(0.0));
    let names: Vec<String> = game.game_data.car_types.iter().map(|c| c.name.clone()).collect();
    let (first, other) = (names[0].clone(), names.iter().find(|n| **n != names[0]).unwrap().clone());
    let t = crate::shell::cli::MapTest {
        folder: "test-focus".into(),
        at: Some((at, 90.0)),
        car: Some(first.clone()),
        clock: Some(600.0),
        ..Default::default()
    };
    game.start_map_test(&t).unwrap();
    assert_eq!(game.quick.car.as_deref(), Some(first.as_str()));
    let c = game.sim.drive.as_ref().unwrap().clock;
    assert!(c >= 600.0, "the world clock starts at the focus's: {c}");
    // Over the link: another car, another clock; a start over.
    let t2 = crate::shell::cli::MapTest { car: Some(other.to_lowercase()), clock: Some(900.0), ..t.clone() };
    game.restart_map_test(&t2).unwrap();
    assert_eq!(game.quick.car.as_deref(), Some(other.as_str()), "the game's own spelling of the name");
    assert!(game.sim.drive.as_ref().unwrap().clock >= 900.0);
    let bad = crate::shell::cli::MapTest { car: Some("NOSUCHCAR".into()), ..t2 };
    assert!(game.restart_map_test(&bad).is_err());
    assert_eq!(game.quick.car.as_deref(), Some(other.as_str()));
    assert!(game.sim.drive.is_some(), "the run as it was");
}

/// Every car's heading at the green light relative to `heading`
/// (degrees, −180..180) by grid slot, after the race's start scene
/// (whose cars it places from the start line) at `fps`.
fn at_green(game: &mut Game, heading: f32, fps: f32) -> Vec<(usize, f32)> {
    let mut frames = 0;
    while game.sim.drive.as_ref().is_some_and(|d| d.state.held) && frames < 30 * fps as usize {
        game.advance(1.0 / fps).unwrap();
        frames += 1;
    }
    assert!(frames > 0 && frames < 30 * fps as usize, "{fps} fps: no green light after {frames} frames");
    let Mode::Race(r) = &game.mode else { panic!("on the grid") };
    let off = |h: f32| (h.to_degrees() - heading + 540.0).rem_euclid(360.0) - 180.0;
    let mut cars = vec![(r.grid_slot, off(game.sim.drive.as_ref().unwrap().state.heading()))];
    cars.extend(r.racers.rivals.iter().map(|x| (x.slot, off(x.state.heading()))));
    cars.sort_by_key(|x| x.0);
    cars
}

/// The distance from `p` to the nearest point of a polyline.
fn off_line(line: &[glam::Vec2], p: glam::Vec2) -> f32 {
    ob_map::tools::map::race::polyline_distance(line, p).0
}

/// The opponents of a custom race with an AI line drive that line, not the base track's racing line, and do so
/// the same at any frame rate: the line is the track's own road shifted 3 m to the left of the way of travel
/// (a line the base track does not have, still on the road), and with it the rivals' paths stay within a
/// couple of metres of it at 30, 60, 120 and 200 fps while the same race without the line drives the base
/// track's own line (more than that off the shifted one), and the rivals' places at one time agree between the
/// frame rates.
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn the_opponents_drive_the_drawn_ai_line() {
    use glam::Vec2;
    // The rivals' places 10 s after the green light, with and without a line, at each frame rate.
    let mut places: Vec<(f32, bool, Vec<Vec2>)> = Vec::new();
    for with_line in [false, true] {
        for fps in [30.0f32, 60.0, 120.0, 200.0] {
            let mut game = Game::new().unwrap();
            let folder = format!("test-ai-line-{with_line}-{fps}");
            let (mut race, native) = sprint_mod(&game, &folder);
            // The road's first 450 m, in steps of 30 m, 3 m to the left of the way of travel; the road the
            // race is built on runs through the first checkpoints, so the line is on it.
            let road = &native.road.points;
            let mut shifted: Vec<Vec2> = Vec::new();
            let mut gone = 0.0;
            for w in road.windows(2) {
                let d = (w[1] - w[0]).normalize_or_zero();
                if gone == 0.0 || gone >= 30.0 {
                    shifted.push(w[0] + d.perp() * 3.0);
                    gone = 0.0;
                }
                gone += w[0].distance(w[1]);
                if shifted.len() > 15 {
                    break;
                }
            }
            // Behind the grid too, so the cars are on the line before the start.
            let d = (shifted[1] - shifted[0]).normalize();
            shifted.insert(0, shifted[0] - d * 40.0);
            if with_line {
                race.ai_line = shifted.clone();
                // The race reaches the game through an exported and imported pack, as a friend's copy would: the
                // map folder is then written from what the pack gave (the same race), not from the drawn one.
                let m = MapMod { name: "Test".into(), races: vec![race.clone()], ..Default::default() };
                let given = through_pack(&m, &format!("pack-{folder}"));
                assert_eq!(given.races[0].ai_line, shifted, "the pack keeps the drawn line");
                store::save(&store::maps_dir(), &folder, &given).unwrap();
                ob_assets::tools::map::reload_active();
            }
            game.profile = None;
            let t = crate::shell::cli::MapTest { folder, race: Some("short".into()), ..Default::default() };
            game.start_map_test(&t).unwrap();
            let heading = native.grid[0].1.to_degrees();
            at_green(&mut game, heading, fps);
            let edited = ob_map::tools::map::ai_line::curve(&shifted, false);
            {
                let Mode::Race(r) = &game.mode else { panic!("racing") };
                let routes = r.racers.ai_routes.as_ref().expect("routes");
                let has = routes.file.records.iter().any(|r| r.name == "ObAiLine");
                assert_eq!(has, with_line, "the line is in the route file exactly when the race has one");
            }
            let mut seen: Vec<f32> = Vec::new();
            let frames = (10.0 * fps) as usize;
            for k in 0..frames {
                game.advance(1.0 / fps).unwrap();
                if k % (fps as usize / 2) == 0 {
                    let Mode::Race(r) = &game.mode else { panic!("racing") };
                    for rival in &r.racers.rivals {
                        let p = rival.state.position.truncate();
                        // Past the start line only (the grid is off the line's first stretch).
                        if p.distance(road[0]) > 60.0 {
                            seen.push(off_line(&edited, p));
                        }
                    }
                }
            }
            let Mode::Race(r) = &game.mode else { panic!("racing") };
            let at: Vec<Vec2> = r.racers.rivals.iter().map(|x| x.state.position.truncate()).collect();
            assert!(at.len() > 1, "opponents");
            assert!(seen.len() > 8, "{fps} fps: the rivals got going ({})", seen.len());
            seen.sort_by(f32::total_cmp);
            let median = seen[seen.len() / 2];
            eprintln!("ai line {with_line} {fps} fps: {} samples, median {median:.2} m off the drawn line", seen.len());
            if with_line {
                assert!(median < 1.5, "{fps} fps: the rivals drive the drawn line ({median:.2} m off)");
            } else {
                assert!(
                    median > 2.0,
                    "{fps} fps: without a line the base line is not the drawn one ({median:.2} m off)"
                );
            }
            places.push((fps, with_line, at));
        }
    }
    for with_line in [false, true] {
        let runs: Vec<&(f32, bool, Vec<Vec2>)> = places.iter().filter(|p| p.1 == with_line).collect();
        for run in &runs[1..] {
            for (a, b) in runs[0].2.iter().zip(&run.2) {
                let gap = a.distance(*b);
                eprintln!(
                    "line {with_line}: a rival {gap:.2} m apart at {} fps and {} fps after 10 s",
                    runs[0].0, run.0
                );
                assert!(
                    gap < 1.5,
                    "line {with_line}: a rival is {gap:.1} m apart at {} fps and {} fps",
                    runs[0].0,
                    run.0
                );
            }
        }
    }
}

/// The heading a start line is given in the editor (degrees around +z
/// from +x, the way the cars face) is the way the cars on its grid face
/// in the game, at any frame rate: a custom race started where a track's
/// own race starts, facing its grid's way, ends its start scene with
/// every car turned as that track's own race does (the scene's authored
/// poses leave them up to about 2° off the grid's heading), not a
/// quarter turn off (the start line's heading taken for the original's
/// line marker, which is a quarter turn less).
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn the_grid_faces_the_start_lines_heading() {
    use ob_map::tools::map::format::Spot;
    for fps in [30.0f32, 60.0, 120.0, 200.0] {
        let mut game = Game::new().unwrap();
        let folder = format!("test-heading-{fps}");
        let (mut race, native) = sprint_mod(&game, &folder);
        // The start where the track's own pole is, facing the way its
        // grid faces (down the road), as the editor stores it.
        let (pole, facing) = native.grid[0];
        let heading = facing.to_degrees();
        race.start = Some(Spot { position: pole, heading });
        let m = MapMod { name: "Test".into(), races: vec![race.clone()], ..Default::default() };
        store::save(&store::maps_dir(), &folder, &m).unwrap();
        ob_assets::tools::map::reload_active();
        game.profile = None;
        let t = crate::shell::cli::MapTest { folder, race: Some("short".into()), ..Default::default() };
        game.start_map_test(&t).unwrap();
        let custom = at_green(&mut game, heading, fps);
        // The same track's own race, on the same set-up.
        let mut own = Game::new().unwrap();
        own.profile = None;
        let event = ob_game::flow::race_setup::map_race_event(&own.game_data.career, &race).unwrap();
        own.start_race(event, true, false).unwrap();
        let original = at_green(&mut own, heading, fps);
        assert!(custom.len() > 1, "opponents on the grid");
        assert_eq!(custom.len(), original.len());
        for (&(slot, h), &(other, o)) in custom.iter().zip(&original) {
            assert_eq!(slot, other, "the same grid slots");
            assert!(
                (h - o).abs() < 1.0 && h.abs() < 3.0,
                "{fps} fps: grid slot {slot} faces {h:.1}° off the start line's heading (the track's own race: {o:.1}°)"
            );
        }
    }
}
