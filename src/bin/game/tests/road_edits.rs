//! #93, a map mod's roads in the running game: a road added over an empty lot beside a sprint, where the original has
//! no road within 14 m, carries the race's opponents (one result at every frame rate), the traffic and the GPS, and none
//! of them goes there without it; a road taken out carries none of them; with no mod the route files are the original's. Real assets, no GPU.
use std::path::PathBuf;

use crate::*;
use glam::{Vec2, Vec3};
use ob_formats::formats::route_data::RouteFile;
use ob_formats::formats::route_edit::{Lanes, NEW_WIDTH, RoadEdit, RoadKey, RoadPoint, nearest};
use ob_map::tools::map::format::{CustomRace, MapMod, RaceKind};
use ob_map::tools::map::roads::RoadChange;
use ob_map::tools::map::store;

/// The sprint that runs past the lot, and the added road: off the sprint's road, over the lot and back on it.
const TRACK: u16 = 4142;
const CUT: [Vec2; 8] = [
    Vec2::new(-1393.4, -1538.9),
    Vec2::new(-1424.0, -1535.0),
    Vec2::new(-1440.0, -1510.0),
    Vec2::new(-1454.0, -1476.0),
    Vec2::new(-1455.0, -1444.0),
    Vec2::new(-1440.0, -1414.0),
    Vec2::new(-1414.0, -1390.0),
    Vec2::new(-1375.3, -1396.5),
];
/// For the traffic, which the sprint's road has none of: a road over a lot beside a street of four lanes.
const LOT: [Vec2; 8] = [
    Vec2::new(-1321.9, 637.8),
    Vec2::new(-1309.0, 648.0),
    Vec2::new(-1308.0, 674.0),
    Vec2::new(-1314.0, 700.0),
    Vec2::new(-1338.0, 708.0),
    Vec2::new(-1350.0, 720.0),
    Vec2::new(-1355.0, 740.0),
    Vec2::new(-1375.0, 745.5),
];
const REGION: &str = "L4RA";

fn routes(game: &Game, name: &str) -> PathBuf {
    ob_core::game_fs::path(&game.game_data.root, &format!("TRACKS/ROUTES{REGION}/{name}"))
}

/// The original road at `p`, and its first point.
fn road_at(f: &RouteFile, p: Vec2) -> (u16, Vec2) {
    let line = |r: &ob_formats::formats::route_data::RouteRecord| {
        r.points.iter().map(|c| c.position.truncate()).collect::<Vec<_>>()
    };
    let far = |r| nearest(&line(r), p).map_or(f32::INFINITY, |n| n.2);
    let r = f.records.iter().min_by(|a, b| far(a).total_cmp(&far(b))).expect("roads");
    assert!(far(r) < 12.0, "no road at {p}");
    (r.id, r.points[0].position.truncate())
}

/// The added road over `path`, its points on the ground.
fn added(game: &mut Game, path: &[Vec2]) -> RoadChange {
    let (from, to) = (path[0], path[path.len() - 1]);
    let data = ob_core::game_fs::read_original_route(&routes(game, "RoutesFreeRoam.bin")).unwrap();
    let f = RouteFile::parse(&data);
    let z = |p: Vec2| {
        f.records
            .iter()
            .flat_map(|r| &r.points)
            .min_by(|a, b| a.position.truncate().distance(p).total_cmp(&b.position.truncate().distance(p)))
            .unwrap()
            .position
            .z
    };
    game.profile = None;
    let t = crate::shell::cli::MapTest { at: Some((from.extend(z(from)), 0.0)), ..Default::default() };
    game.start_map_test(&t).unwrap();
    let world = &game.sim.drive.as_ref().unwrap().world;
    let mut last = z(from);
    let points = path
        .iter()
        .map(|p| {
            last = world.grid_ground(p.extend(last + 2.0)).unwrap_or(last);
            RoadPoint { position: [p.x, p.y, last], width: [NEW_WIDTH; 2] }
        })
        .collect();
    let end = |p| Some(RoadKey::Original(road_at(&f, p).0));
    RoadChange {
        region: REGION.into(),
        edit: RoadEdit::Road { id: "cut".into(), points, lanes: Lanes::two_way(), start: end(from), end: end(to) },
    }
}

/// The mod `m` as the only one in use, in the test's own data folder.
fn put(folder: &str, m: &MapMod) {
    let dir = store::maps_dir();
    assert!(dir.starts_with(std::env::temp_dir()), "not the test's own maps folder: {}", dir.display());
    for other in store::enabled(&dir) {
        store::set_enabled(&dir, &other, false).unwrap();
    }
    store::save(&dir, folder, m).unwrap();
    store::set_enabled(&dir, folder, true).unwrap();
    ob_assets::tools::map::reload_active();
}

/// How far `p` is from the middle of the added road `path`, when it is beside its part on the lot (14 m and more from
/// every road of the original).
fn on_lot(path: &[Vec2], p: Vec2) -> Option<f32> {
    let (k, _, d) = nearest(path, p)?;
    ((2..5).contains(&k) && d < 2.0 * NEW_WIDTH).then_some(d)
}

/// The race over the added road: the sprint's course to it, over it and on.
fn race(game: &Game) -> CustomRace {
    let track = game.game_data.career.tracks[&TRACK].clone();
    let native = career::load_route(&game.game_data.root, &track, false).unwrap();
    let road = &native.road;
    let (a, b) = (road.locate_once(CUT[0]), road.locate_once(CUT[7]));
    let at = |m: f32| {
        let i = road.at.iter().position(|&x| x >= m).unwrap_or(road.at.len() - 1).max(1);
        road.points[i - 1]
            .lerp(road.points[i], ((m - road.at[i - 1]) / (road.at[i] - road.at[i - 1]).max(0.01)).clamp(0.0, 1.0))
    };
    let mut race = CustomRace::new("over-the-cut", TRACK, RaceKind::Sprint);
    race.checkpoints =
        vec![at((a - 200.0).max(60.0)), CUT[3].lerp(CUT[4], 0.5), at((b + 150.0).min(road.length - 20.0))];
    race
}

/// What a run of the race came to: each opponent's finish time by name, and how many samples of them lay on the road.
#[derive(Debug, PartialEq)]
struct Run {
    finished: Vec<(String, Option<f32>)>,
    on_cut: usize,
    off: f32,
}

fn run(fps: f32, change: Option<&RoadChange>) -> Run {
    let mut game = Game::new().unwrap();
    let folder = format!("{}-{fps}", if change.is_some() { "cut" } else { "uncut" });
    let m = MapMod {
        name: "Cut".into(),
        races: vec![race(&game)],
        roads: change.cloned().into_iter().collect(),
        ..Default::default()
    };
    put(&folder, &m);
    game.profile = None;
    let t = crate::shell::cli::MapTest { folder, race: Some("over-the-cut".into()), ..Default::default() };
    // One boot seed, as the original takes one at its start: the same field and the same luck in every run.
    game.rng = ob_core::game_rng::GameRng::boot(5);
    game.boot_draws();
    game.start_map_test(&t).unwrap();
    let (mut on, mut off) = (0, 0.0f32);
    for k in 0..(120.0 * fps) as usize {
        game.advance(1.0 / fps).unwrap();
        let Mode::Race(r) = &game.mode else { panic!("racing") };
        if k % fps as usize == 0 {
            for d in r.racers.rivals.iter().filter_map(|x| on_lot(&CUT, x.state.position.truncate())) {
                on += 1;
                off = off.max(d);
            }
        }
        if r.racers.rivals.iter().all(|x| x.progress.finished.is_some()) {
            break;
        }
    }
    let Mode::Race(r) = &game.mode else { panic!("racing") };
    Run { finished: r.racers.rivals.iter().map(|x| (x.name.clone(), x.progress.finished)).collect(), on_cut: on, off }
}

#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT and the dev-harness test sandbox (it writes a map mod)"
)]
fn opponents_finish_a_race_over_an_added_road_the_same_at_every_frame_rate() {
    let change = added(&mut Game::new().unwrap(), &CUT);
    let runs: Vec<(f32, Run)> = [60.0, 30.0, 120.0, 200.0].map(|fps| (fps, run(fps, Some(&change)))).into();
    for (fps, r) in &runs {
        println!("{fps} fps: {r:?}");
        assert!(
            r.finished.len() > 1 && r.finished.iter().all(|f| f.1.is_some()),
            "{fps} fps: every opponent finishes: {r:?}"
        );
        assert!(r.on_cut >= r.finished.len() && r.off < 2.0 * NEW_WIDTH, "{fps} fps: over the added road: {r:?}");
        assert_eq!(r.finished, runs[0].1.finished, "{fps} fps: the result of 60 fps");
    }
    let plain = run(60.0, None);
    println!("without the road: {plain:?}");
    assert_eq!(plain.on_cut, 0, "nobody drives there without the road");
}

/// What free roam beside the lot came to: the traffic cars seen on the added road and on the original's, and the GPS's
/// ways to the middle of the lot and to the added road's far end.
struct Roam {
    lot_cars: usize,
    road_cars: usize,
    to_lot: Vec<Vec3>,
    along: Vec<Vec3>,
}

/// The original road that the added one starts on: its id, first point and line.
fn old_road(game: &Game) -> (u16, Vec2, Vec<Vec2>) {
    let f = RouteFile::parse(&ob_core::game_fs::read_original_route(&routes(game, "RoutesFreeRoam.bin")).unwrap());
    let (id, at) = road_at(&f, LOT[0]);
    (id, at, f.records[f.record(id as i16).unwrap()].points.iter().map(|c| c.position.truncate()).collect())
}

/// Whether `p` is on the original's road `line`, away from the lot.
fn on_road(line: &[Vec2], p: Vec2) -> bool {
    on_lot(&LOT, p).is_none() && nearest(line, p).is_some_and(|n| n.2 < NEW_WIDTH)
}

fn roam(folder: &str, roads: Vec<RoadChange>, height: f32) -> Roam {
    let mut game = Game::new().unwrap();
    put(folder, &MapMod { name: "Roam".into(), roads, ..Default::default() });
    game.profile = None;
    let old = old_road(&game).2;
    // On the original's road, some 25 m before the added one starts.
    let before = LOT[0] + (LOT[0] - LOT[7]).normalize() * 25.0;
    let (k, t, _) = nearest(&old, before).unwrap();
    let here = old[k].lerp(old[k + 1], t);
    let way = LOT[0] - here;
    let t = crate::shell::cli::MapTest {
        folder: folder.into(),
        at: Some((here.extend(height), way.y.atan2(way.x).to_degrees())),
        ..Default::default()
    };
    game.rng = ob_core::game_rng::GameRng::boot(5);
    game.boot_draws();
    game.start_map_test(&t).unwrap();
    // The GPS runs in a career's free roam.
    let mut profile = Profile::new("ROADS");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    let gps = |game: &mut Game, to: Vec2| {
        let (zero, to) = (Vec2::ZERO, to.extend(height));
        let aim = ob_assets::frontend::career::triggers::Trigger {
            name: 1,
            position: to,
            gps: to,
            min: zero,
            max: zero,
            polygon: [zero; 16],
            points: 0,
        };
        game.career_world.gps =
            Some(ob_menus::frontend::dday::Gps::engage(1, &aim, Some((here.extend(height), way.normalize()))));
        for _ in 0..600 {
            game.advance(1.0 / 60.0).unwrap();
            if game.career_world.gps.as_ref().is_some_and(|g| g.follower.state == 1) {
                break;
            }
        }
        game.career_world.gps.take().map(|g| g.route(&game.sim.traffic.as_ref().unwrap().routes)).unwrap_or_default()
    };
    let to_lot = gps(&mut game, LOT[3]);
    let along = gps(&mut game, LOT[7]);
    let (mut lot, mut road) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    for _ in 0..60 * 120 {
        game.advance(1.0 / 60.0).unwrap();
        for (k, c) in game.sim.traffic.as_ref().expect("traffic").cars.iter().enumerate().filter(|c| c.1.lane.is_some())
        {
            let p = c.state.position.truncate();
            if on_lot(&LOT, p).is_some_and(|d| d < NEW_WIDTH) {
                lot.insert(k);
            } else if on_road(&old, p) {
                road.insert(k);
            }
        }
    }
    Roam { lot_cars: lot.len(), road_cars: road.len(), to_lot, along }
}

#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT and the dev-harness test sandbox (it writes a map mod)"
)]
fn traffic_and_the_gps_take_an_added_road_and_leave_a_removed_one() {
    let change = added(&mut Game::new().unwrap(), &LOT);
    let RoadEdit::Road { points, .. } = &change.edit else { unreachable!() };
    let height = points[0].position[2];
    let (id, at, old) = old_road(&Game::new().unwrap());
    let gone =
        RoadChange { region: REGION.into(), edit: RoadEdit::Remove { road: RoadKey::Original(id), at: at.to_array() } };
    let over = |w: &[Vec3]| w.iter().filter(|p| on_lot(&LOT, p.truncate()).is_some_and(|d| d < NEW_WIDTH)).count();
    let on_old = |w: &[Vec3]| w.iter().filter(|p| on_road(&old, p.truncate())).count();
    let runs = [("added", vec![change]), ("original", vec![]), ("removed", vec![gone])].map(|(name, roads)| {
        let r = roam(&format!("roam-{name}"), roads, height);
        println!("{name}: traffic cars on the lot {}, on road {id} {}; GPS to the lot: {} points, {} on the lot; along the road: {} points, {} on road {id}", r.lot_cars, r.road_cars, r.to_lot.len(), over(&r.to_lot), r.along.len(), on_old(&r.along));
        r
    });
    let [added, original, removed] = &runs;
    assert!(added.lot_cars > 0 && over(&added.to_lot) > 0, "traffic and the GPS take the added road");
    assert!(original.lot_cars == 0 && over(&original.to_lot) == 0, "neither goes there without it");
    assert!(original.road_cars > 0 && on_old(&original.along) > 0, "both use the original's road");
    assert!(removed.road_cars == 0 && on_old(&removed.along) == 0, "neither uses a road taken out");
}

#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT and the dev-harness test sandbox (it writes a map mod)"
)]
fn without_road_edits_every_route_file_is_the_originals() {
    let game = Game::new().unwrap();
    let files: Vec<PathBuf> = std::fs::read_dir(routes(&game, "RoutesFreeRoam.bin").parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert!(files.len() > 100);
    let same = || files.iter().all(|f| ob_core::game_fs::read_route(f).unwrap() == std::fs::read(f).unwrap());
    assert!(same(), "no mod");
    put("no-roads", &MapMod { name: "Plain".into(), ..Default::default() });
    assert!(same(), "a mod without road edits");
    let f = RouteFile::parse(&std::fs::read(routes(&game, "RoutesFreeRoam.bin")).unwrap());
    let (road, at) = road_at(&f, LOT[0]);
    let edit = RoadEdit::Lanes {
        road: RoadKey::Original(road),
        at: at.to_array(),
        lanes: Lanes { forward: vec![3.5], ..Lanes::default() },
    };
    put(
        "no-roads",
        &MapMod { name: "Plain".into(), roads: vec![RoadChange { region: REGION.into(), edit }], ..Default::default() },
    );
    let changed =
        files.iter().filter(|f| ob_core::game_fs::read_route(f).unwrap() != std::fs::read(f).unwrap()).count();
    println!("{changed} of {} route files hold the road", files.len());
    assert!(changed > 1, "an edit reaches the open world's file and the races'");
}
