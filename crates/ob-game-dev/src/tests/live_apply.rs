//! The live apply of a map mod's edits (crates/ob-game/src/flow/live_apply.rs): its unit tests, moved out of the
//! shipped file with the developer harness (docs/developing/game-crate-split.md, step 3).
use crate::flow::live_apply::*;
use crate::*;
use ob_map::tools::map::format::MapMod;
use crate::flow::race_setup::map_test_tests::sprint_mod;
use ob_map::tools::map::ops::PropKey;
use ob_menus::tools::map::{PropLook, TextureSwap};
use ob_map::tools::map::format::{CollisionEdit, PropEdit};
use ob_map::tools::map::store;
use glam::{Mat3, Mat4};

/// The races are the run's start, not its world: only a change of the run's own race starts it over.
#[test]
fn only_the_runs_own_race_starts_it_over() {
    let race = |id: &str, laps: u32| {
        let mut r = ob_map::tools::map::format::CustomRace::new(id, 1, ob_map::tools::map::format::RaceKind::Circuit);
        r.laps = laps;
        r
    };
    let m = |a: u32, b: u32| MapMod { races: vec![race("a", a), race("b", b)], ..Default::default() };
    assert!(needs_restart(&m(1, 1), &m(1, 1), Some("a")).is_none(), "nothing changed");
    assert!(needs_restart(&m(1, 1), &m(2, 1), Some("a")).is_some(), "the run's own race");
    assert!(needs_restart(&m(1, 1), &m(1, 2), Some("a")).is_none(), "another race");
    assert!(needs_restart(&m(1, 1), &m(2, 2), None).is_none(), "a free-roam run");
    let gone = MapMod { races: vec![race("b", 1)], ..Default::default() };
    assert!(needs_restart(&m(1, 1), &gone, Some("a")).is_some(), "the run's race removed");
    assert!(needs_restart(&gone, &m(1, 1), Some("a")).is_some(), "the run's race added");
    let edit = ob_formats::formats::route_edit::RoadEdit::Remove { road: ob_formats::formats::route_edit::RoadKey::Original(4), at: [0.0; 2] };
    let road = MapMod { roads: vec![ob_map::tools::map::roads::RoadChange { region: "L4RA".into(), edit }], ..m(1, 1) };
    assert!(needs_restart(&m(1, 1), &road, None).is_some(), "the roads");
}

const FOLDER: &str = "test-live";
/// The link switch and the run's one mod are process-wide: these tests take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The nearest original placement to `at` that is plain scenery (no
/// knock-over prop): its reference and position.
fn scenery_near(world: &World, region: &str, at: Vec3) -> (ob_map::tools::map::format::PropRef, Mat4, String) {
    let n = world.map_overlay.first_added.unwrap_or(world.placements.len());
    let i = (0..n)
        .filter(|&i| {
            let p = &world.placements[i];
            p.flags & ob_assets::world::HIDDEN_FLAG == 0
                && !world.smackables.iter().any(|s| s.placement == i)
                && world.solids.get(p.solid).is_some_and(|s| !s.name.is_empty())
        })
        .min_by(|&a, &b| {
            let d = |i: usize| world.placements[i].transform.w_axis.truncate().distance(at);
            d(a).total_cmp(&d(b))
        })
        .expect("scenery");
    let p = &world.placements[i];
    (world.placement_ref(region, i).expect("a name"), p.transform, world.solids[p.solid].name.clone())
}

fn save(m: &MapMod) {
    store::save(&store::maps_dir(), FOLDER, m).unwrap();
    ob_assets::tools::map::reload_active();
}

/// What a frame would draw and the car would hit: every placement (but
/// for the scenery a drive's set-up hides, which a plain load has not
/// done), the
/// knock-over props' rest poses and the static collision's size.
fn world_of(w: &World) -> (Vec<(usize, [u32; 16], u16)>, Vec<(usize, [u32; 16], [u32; 6])>, usize) {
    (
        w.placements.iter().map(|p| (p.solid, p.transform.to_cols_array().map(f32::to_bits), p.flags & !ob_assets::world::HIDDEN_FLAG)).collect(),
        props_of(w),
        w.collision().triangle_count(),
    )
}

/// What the props with a look are drawn with: the placement, the textures and colours of the model it has.
fn looks_of(w: &World) -> Vec<(usize, Vec<u32>, Vec<[u8; 4]>)> {
    (0..w.placements.len())
        .filter(|&i| w.has_look(i))
        .map(|i| {
            let s = &w.solids[w.placements[i].solid];
            (i, s.textures.clone(), s.vertices.iter().map(|v| v.color).collect())
        })
        .collect()
}

/// The world a load of `m` makes (the plain way, no link).
fn fresh(game: &Game, region: &str, m: &MapMod) -> World {
    save(m);
    ob_assets::tools::map::set_live(false);
    let w = ob_assets::tools::map::load_world(&game.game_data.root, region).unwrap();
    assert!(!w.has_live_base(), "without the link a world keeps nothing for live edits");
    ob_assets::tools::map::set_live(true);
    assert_eq!(ob_assets::tools::map::active().len(), 1, "the edited mod is the run's mod (it passed its checks)");
    w
}

/// An edit from Studio moves, adds and takes back props in the running
/// world without a load: the world is, at each step, the world a fresh
/// load of the edited mod makes, and the car does not move.
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn an_edit_applies_in_place_and_matches_a_fresh_load() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    ob_assets::tools::map::set_live(true);
    let mut game = Game::new().unwrap();
    let (race, route) = sprint_mod(&game, FOLDER);
    game.profile = None;
    let at = route.grid.first().map(|g| g.0).unwrap_or(route.checkpoints[0].extend(0.0));
    let t = crate::shell::cli::MapTest { folder: FOLDER.into(), at: Some((at, 90.0)), ..Default::default() };
    game.start_map_test(&t).unwrap();
    let d = game.sim.drive.as_ref().unwrap();
    let region = d.region.clone();
    assert!(d.world.has_live_base(), "a linked run's world keeps its originals");
    let (target, was, solid) = scenery_near(&d.world, &region, at);
    let car = d.state.position;
    // A texture of the scenery's model and another of the region that keeps its edges.
    let (surface, other) = {
        let w = &d.world;
        let i = w.find_placement(&target).expect("the placement");
        w.look_surfaces(i)
            .into_iter()
            .find_map(|f| w.swap_choices(&f).into_iter().next().map(|t| (f, t)))
            .expect("a texture of the model with another to swap it for")
    };
    let base = MapMod { name: "Test".into(), races: vec![race.clone()], ..Default::default() };
    let moved = |dx: f32| PropEdit::Move {
        target: target.clone(),
        position: was.w_axis.truncate() + Vec3::new(dx, 0.0, 0.0),
        rotation: Mat3::from_rotation_z(0.3),
    };
    let added = PropEdit::Add { section: None,
        id: "a1".into(),
        region: region.clone(),
        solid,
        position: at + Vec3::new(0.0, 8.0, 0.0),
        rotation: Mat3::IDENTITY,
    };
    let steps = [
        MapMod { props: vec![moved(4.0)], ..base.clone() },
        MapMod { props: vec![moved(-3.0)], ..base.clone() },
        MapMod { props: vec![moved(-3.0), added.clone()], ..base.clone() },
        MapMod { props: vec![PropEdit::Delete { target: target.clone() }, added], ..base.clone() },
        // A drawn wall in the road ahead of the car.
        MapMod {
            collision: vec![CollisionEdit::Wall {
                id: "w1".into(),
                region: region.clone(),
                from: at + Vec3::new(5.0, 10.0, 0.0),
                to: at + Vec3::new(12.0, 10.0, 0.0),
                height: 3.0,
                surface: 0,
            }],
            ..base.clone()
        },
        base.clone(),
        // A texture swapped and a tint on the original, then a tint on an added prop, then none.
        MapMod {
            looks: vec![PropLook {
                region: region.clone(),
                key: PropKey::Original(target.clone()),
                swaps: vec![TextureSwap { from: surface.clone(), to: other.clone() }],
                tint: Some([0.5, 0.75, 1.0]),
            }],
            ..base.clone()
        },
        MapMod { props: vec![moved(2.0)], looks: vec![PropLook { region: region.clone(), key: PropKey::Original(target.clone()), swaps: Vec::new(), tint: Some([0.25, 1.0, 1.0]) }], ..base.clone() },
        base.clone(),
    ];
    let mut old = base.clone();
    let mut tris = 0;
    for (k, m) in steps.iter().enumerate() {
        let hid_before = game.sim.drive.as_ref().unwrap().world.placements.iter().filter(|p| p.flags & ob_assets::world::HIDDEN_FLAG != 0).count();
        let looks_before = looks_of(&game.sim.drive.as_ref().unwrap().world);
        save(m);
        let how = game.apply_map_live(&old, m, FOLDER, Some(&race.id)).unwrap_or_else(|e| panic!("step {k}: {e}"));
        // A moved or added prop drawn with its neighbours' light is another model too (`World::neighbour_light`).
        let relit = looks_of(&game.sim.drive.as_ref().unwrap().world) != looks_before;
        let expect_rebuilt = matches!(k, 2 | 4 | 6 | 7 | 8) || relit;
        assert_eq!(how.contains("rebuilt"), expect_rebuilt, "step {k}: {how}");
        let mut wf = fresh(&game, &region, m);
        let want = world_of(&wf);
        let d = game.sim.drive.as_mut().unwrap();
        let got = world_of(&d.world);
        assert_eq!(got.0.len(), want.0.len(), "step {k}: placements");
        let diff: Vec<usize> = (0..got.0.len()).filter(|&i| got.0[i] != want.0[i]).collect();
        if let Some(&i) = diff.first() {
            let w = &d.world.placements[i].transform;
            eprintln!("target placement {:?} got {w:?} want {:?}", d.world.find_placement(&target), wf.placements[i].transform);
        }
        assert!(diff.is_empty(), "step {k}: placements differ at {diff:?} ({:?} vs {:?})", got.0.get(diff[0]), want.0.get(diff[0]));
        assert!(got.1 == want.1, "step {k}: knock-over props");
        assert_eq!(got.2, want.2, "step {k}: collision triangles");
        assert_eq!(looks_of(&d.world), looks_of(&wf), "step {k}: the looks");
        // The props with a look: the mod's own (steps 6 and 7) and the moved and added ones their
        // neighbours' light tints.
        let mut want_looked: Vec<usize> = (0..wf.placements.len())
            .filter(|&i| wf.neighbour_light(i).is_some_and(|l| l.tint != [1.0; 3]))
            .collect();
        if matches!(k, 6 | 7) {
            want_looked.push(wf.find_placement(&target).expect("the placement"));
        }
        want_looked.sort_unstable();
        want_looked.dedup();
        let looked: Vec<usize> = looks_of(&d.world).iter().map(|l| l.0).collect();
        assert_eq!(looked, want_looked, "step {k}: the looked props");
        if matches!(k, 4 | 5 | 8) {
            assert!(looked.is_empty(), "step {k}: no moved or added prop, no look");
        }
        if k == 4 {
            assert!(got.2 != tris, "the drawn wall is in the collision");
        }
        tris = got.2;
        assert_eq!(d.state.position, car, "step {k}: the car stays");
        let hidden = |w: &World| w.placements.iter().filter(|p| p.flags & ob_assets::world::HIDDEN_FLAG != 0).count();
        let deleted = m.props.iter().any(|e| matches!(e, PropEdit::Delete { .. }));
        if deleted {
            assert_eq!(hidden(&d.world), hid_before + 1, "step {k}: the deleted prop is hidden");
        }
        let _ = d.world.take_changed();
        old = m.clone();
    }
    // A changed race is not applied in place.
    let mut other = base.clone();
    other.races[0].checkpoints.pop();
    assert!(game.apply_map_live(&base, &other, FOLDER, Some(&race.id)).is_err(), "the run's own race");
    // A free-roam run, or another race's run, takes it as it is.
    assert!(game.apply_map_live(&base, &other, FOLDER, None).is_ok());
    assert!(game.apply_map_live(&other, &base, FOLDER, Some("another")).is_ok());
    ob_assets::tools::map::set_live(false);
}

/// The same drive over a second at each frame rate: an edit applied in
/// place at the start, and a fresh start with the edit, end at the same
/// car state.
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn an_applied_edit_drives_as_a_fresh_start_at_any_frame_rate() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    ob_assets::tools::map::set_live(true);
    for fps in [30.0f32, 60.0, 120.0, 200.0] {
        let run = |in_place: bool| {
            let mut game = Game::new().unwrap();
            let (race, route) = sprint_mod(&game, FOLDER);
            game.profile = None;
            let at = route.grid.first().map(|g| g.0).unwrap_or(route.checkpoints[0].extend(0.0));
            let t = crate::shell::cli::MapTest { folder: FOLDER.into(), at: Some((at, 90.0)), ..Default::default() };
            let base = MapMod { name: "Test".into(), races: vec![race], ..Default::default() };
            let probe = {
                game.start_map_test(&t).unwrap();
                let d = game.sim.drive.as_ref().unwrap();
                scenery_near(&d.world, &d.region, at)
            };
            let edit = MapMod {
                props: vec![PropEdit::Move {
                    target: probe.0.clone(),
                    position: probe.1.w_axis.truncate() + Vec3::new(2.0, 0.0, 0.0),
                    rotation: Mat3::from_rotation_z(0.3),
                }],
                ..base.clone()
            };
            save(&base);
            game.start_map_test(&t).unwrap();
            save(&edit);
            if in_place {
                game.apply_map_live(&base, &edit, FOLDER, None).unwrap();
            } else {
                game.restart_map_test(&t).unwrap();
            }
            for _ in 0..fps as usize {
                game.advance(1.0 / fps).unwrap();
            }
            let d = game.sim.drive.as_ref().unwrap();
            (d.state.position.to_array().map(f32::to_bits), d.state.heading().to_bits(), world_of(&d.world))
        };
        assert!(run(true) == run(false), "{fps} fps: in place and fresh differ");
    }
    ob_assets::tools::map::set_live(false);
}

/// A knock-over prop added from Studio in the road ahead of the car is
/// hit and knocked over there: applied live to the running test drive,
/// and on a fresh start of the drive with the mod.
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn an_added_knock_over_prop_is_knocked_over_live_and_on_a_fresh_start() {
    use winit::keyboard::KeyCode;
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    ob_assets::tools::map::set_live(true);
    let mut game = Game::new().unwrap();
    let (race, route) = sprint_mod(&game, FOLDER);
    game.profile = None;
    let at = route.grid.first().map(|g| g.0).unwrap_or(route.checkpoints[0].extend(0.0));
    let t = crate::shell::cli::MapTest { folder: FOLDER.into(), at: Some((at, 90.0)), ..Default::default() };
    let base = MapMod { name: "Test".into(), races: vec![race], ..Default::default() };
    save(&base);
    game.start_map_test(&t).unwrap();
    let (region, solid, spot) = {
        let d = game.sim.drive.as_ref().unwrap();
        let k = d.world.smackables.iter().find(|p| p.info.break_impulse == 0.0 && p.info.mass < 0.3).expect("a light prop");
        let solid = d.world.solids[d.world.placements[k.placement].solid].name.clone();
        let f = d.state.forward();
        let spot = d.state.position + Vec3::new(f.x, f.y, 0.0).normalize() * 12.0;
        let z = d.world.road_height_below(spot + Vec3::Z * 2.0).unwrap_or(spot.z);
        (d.region.clone(), solid, Vec3::new(spot.x, spot.y, z))
    };
    let added = MapMod {
        props: vec![PropEdit::Add { section: None, id: "p1".into(), region, solid: solid.clone(), position: spot, rotation: Mat3::IDENTITY }],
        ..base.clone()
    };
    let knocked = |game: &mut Game| {
        game.platform.keys.insert(KeyCode::ArrowUp);
        game.advance_for(3.0).unwrap();
        game.platform.keys.clear();
        let d = game.sim.drive.as_ref().unwrap();
        let i = d.world.map_overlay.placement_of_add(FOLDER, "p1").expect("the add");
        let k = d.world.smackables.iter().position(|p| p.placement == i).expect("the add is a knock-over prop");
        d.props.knocked_poses(&d.world).iter().any(|(j, _)| *j == k)
    };
    save(&added);
    game.apply_map_live(&base, &added, FOLDER, None).unwrap();
    assert!(knocked(&mut game), "{solid} added live is knocked over");
    game.restart_map_test(&t).unwrap();
    assert!(knocked(&mut game), "{solid} on a fresh start is knocked over");
    ob_assets::tools::map::set_live(false);
}

/// What the game does with an edit of the races, or with a car or clock, over the link (`studio_link::apply`):
/// another race's edit goes in place; the run's own race, the car and the clock start the run over and say
/// why; and the run after a start over drives as a fresh start at every frame rate.
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn races_apply_in_place_or_start_over_with_a_reason() {
    use crate::shell::studio_link::apply;
    use ob_map::tools::map::link::{Command, Focus, Op};
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    ob_assets::tools::map::set_live(true);
    let mut game = Game::new().unwrap();
    let (race, _) = sprint_mod(&game, FOLDER);
    game.profile = None;
    let known_now = || ob_assets::tools::map::active().first().map(|m| m.1.clone());
    let cmd = |focus: Option<Focus>| Command { seq: 1, op: Op::Apply, aim: None, focus };
    let mut other = race.clone();
    other.id = "second".into();
    let base = MapMod { name: "Test".into(), races: vec![race.clone(), other.clone()], ..Default::default() };
    // A race run: the run's own race starts it over, another race's edit does not.
    save(&base);
    let mut t = crate::shell::cli::MapTest { folder: FOLDER.into(), race: Some(race.id.clone()), ..Default::default() };
    game.start_map_test(&t).unwrap();
    let (mut known, mut done) = (known_now(), String::new());
    let mut other2 = other.clone();
    other2.name = "Edited".into();
    save(&MapMod { races: vec![race.clone(), other2], ..base.clone() });
    assert_eq!(apply(&mut game, &mut t, &cmd(None), &mut known, &mut Vec::new(), &mut done), Ok(false), "another race: in place");
    assert!(done.starts_with("applied live") || done.starts_with("nothing changed"), "{done}");
    let mut own = race.clone();
    own.name = "Edited".into();
    let edited = MapMod { races: vec![own, other.clone()], ..base.clone() };
    save(&edited);
    assert_eq!(apply(&mut game, &mut t, &cmd(None), &mut known, &mut Vec::new(), &mut done), Ok(true), "the run's own race: start over");
    assert_eq!(done, "reloaded: the race under test changed");
    // A clock: start over, and say so.
    let clock = Some(Focus { car: None, clock: Some(600.0) });
    assert_eq!(apply(&mut game, &mut t, &cmd(clock), &mut known, &mut Vec::new(), &mut done), Ok(true));
    assert_eq!(done, "reloaded: the car or clock changed");
    // The run after the start over is the fresh start's, at every frame rate.
    for fps in [30.0f32, 60.0, 120.0, 200.0] {
        let drive = |over_link: bool| {
            let mut game = Game::new().unwrap();
            game.profile = None;
            save(&base);
            let mut t = crate::shell::cli::MapTest { folder: FOLDER.into(), race: Some(race.id.clone()), ..Default::default() };
            game.start_map_test(&t).unwrap();
            save(&edited);
            if over_link {
                let (mut known, mut done) = (Some(base.clone()), String::new());
                assert_eq!(apply(&mut game, &mut t, &cmd(None), &mut known, &mut Vec::new(), &mut done), Ok(true));
            } else {
                game.restart_map_test(&t).unwrap();
            }
            for _ in 0..fps as usize {
                game.advance(1.0 / fps).unwrap();
            }
            let d = game.sim.drive.as_ref().unwrap();
            (d.state.position.to_array().map(f32::to_bits), d.state.heading().to_bits())
        };
        assert!(drive(true) == drive(false), "{fps} fps: after the start over the run differs");
    }
    ob_assets::tools::map::set_live(false);
}

/// A menu package edited in the test mod's folder is in the running game without a start over: the one object
/// changes, the run goes on, and taking the file away brings the original back. A file that is not TOML is refused.
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox"
)]
fn a_menu_edit_reaches_the_running_game() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _packs = ob_game::test_isolation::exclusive_with_packs();
    let mut game = Game::new().unwrap();
    let native = game.game_data.assets.packages["HUD_SingleRace"].clone();
    let mod_dir = std::env::temp_dir().join(format!("ob-live-menus-{}", std::process::id()));
    std::fs::create_dir_all(mod_dir.join("frontend/ui/packages")).unwrap();
    ob_assets::mod_packs::set_test_mod(Some((FOLDER.into(), mod_dir.clone())));
    let file = mod_dir.join("frontend/ui/packages/HUD_SingleRace.toml");
    let mut seen = record_files();
    assert!(!game.apply_records_live(&mut seen).unwrap(), "no file, nothing to do");
    let id = native.objects[3].guid;
    std::fs::write(&file, format!("schema = \"ob.fe-package/1.1\"\nname = \"HUD_SingleRace.fng\"\n[[object]]\nid = {id}\ndisabled = true\n")).unwrap();
    assert!(game.apply_records_live(&mut seen).unwrap());
    let mut want = native.clone();
    want.objects[3].disabled = true;
    assert!(game.game_data.assets.packages["HUD_SingleRace"] == want, "the one object is left out");
    std::fs::write(&file, "not toml [").unwrap();
    assert!(game.apply_records_live(&mut seen).is_err());
    assert!(game.game_data.assets.packages["HUD_SingleRace"] == want, "the run keeps what it has");
    std::fs::remove_file(&file).unwrap();
    assert!(game.apply_records_live(&mut seen).unwrap());
    assert!(game.game_data.assets.packages["HUD_SingleRace"] == native);
    ob_assets::mod_packs::set_test_mod(None);
    let _ = std::fs::remove_dir_all(&mod_dir);
}

/// A text and a world animation edited in the test mod's folder are in the running game without a start over, and
/// taking the files away brings the originals back. A file that does not read is refused and changes nothing.
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn a_text_and_an_animation_edit_reach_the_running_game() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _packs = ob_game::test_isolation::exclusive_with_packs();
    ob_assets::tools::map::set_live(true);
    let mut game = Game::new().unwrap();
    let (_, route) = sprint_mod(&game, FOLDER);
    game.profile = None;
    let at = route.grid.first().map(|g| g.0).unwrap_or(route.checkpoints[0].extend(0.0));
    let t = crate::shell::cli::MapTest { folder: FOLDER.into(), at: Some((at, 90.0)), ..Default::default() };
    game.start_map_test(&t).unwrap();
    let mod_dir = std::env::temp_dir().join(format!("ob-live-texts-{}", std::process::id()));
    ob_assets::mod_packs::set_test_mod(Some((FOLDER.into(), mod_dir.clone())));
    let (region, door) = {
        let d = game.sim.drive.as_ref().unwrap();
        (d.region.clone(), d.world.doors.iter().find_map(|d| d.pieces.first().copied()).expect("a door"))
    };
    let put = |rel: &str, text: &str| {
        std::fs::create_dir_all(mod_dir.join(rel).parent().unwrap()).unwrap();
        std::fs::write(mod_dir.join(rel), text).unwrap();
    };
    let label = ob_formats::formats::hash::bin_hash("DEFAULT_STRING");
    let text = |g: &Game| g.game_data.assets.strings.get(label).map(str::to_string);
    let place = |g: &Game| g.sim.drive.as_ref().unwrap().world.placements[door.0].transform;
    let (was_text, was_place, car) = (text(&game), place(&game), game.sim.drive.as_ref().unwrap().state.position);
    let mut seen = record_files();
    assert!(!game.apply_records_live(&mut seen).unwrap(), "no file, nothing to do");

    let o = ob_assets::mod_packs::anims::original(&game.game_data.root, &format!("world/{region}")).unwrap();
    let named = |n: &str| n.strip_suffix("_t").is_some_and(|b| ob_formats::formats::hash::bin_hash(b) == door.1);
    let (name, mut keys) = o.channels.into_iter().find(|c| named(&c.0)).expect("the door's path");
    keys.values.chunks_exact_mut(keys.width).for_each(|r| r[2] += 3.0);
    let bank = format!("world/{region}/anim/mine.banks.toml");
    let strings = "text/english/strings.toml";
    put(&bank, &ob_asset_format::anim::keys::write(&[(name, keys)]));
    put(strings, "schema = \"ob.strings/1.0\"\n[[string]]\nlabel = \"DEFAULT_STRING\"\ntext = \"Edited\"\n");
    assert!(game.apply_records_live(&mut seen).unwrap());
    assert_eq!(text(&game).as_deref(), Some("Edited"));
    let moved = (place(&game).w_axis - was_place.w_axis).length();
    assert!((moved - 3.0).abs() < 1e-2, "the door's slat moved {moved} m");
    assert_eq!(game.sim.drive.as_ref().unwrap().state.position, car, "the car stays where it is");
    for (file, bad) in [(&bank[..], "not toml ["), (strings, "not toml [")] {
        let good = std::fs::read_to_string(mod_dir.join(file)).unwrap();
        put(file, bad);
        assert!(game.apply_records_live(&mut seen).is_err(), "{file}");
        assert_eq!(text(&game).as_deref(), Some("Edited"));
        assert_ne!(place(&game), was_place);
        put(file, &good);
    }
    std::fs::remove_file(mod_dir.join(&bank)).unwrap();
    std::fs::remove_file(mod_dir.join(strings)).unwrap();
    assert!(game.apply_records_live(&mut seen).unwrap());
    assert_eq!((text(&game), place(&game)), (was_text, was_place));
    ob_assets::mod_packs::set_test_mod(None);
    ob_assets::tools::map::set_live(false);
    let _ = std::fs::remove_dir_all(&mod_dir);
}

/// A region's world file edited in the test mod's folder is in the running drive without a start over: the one fog
/// source changes and the car stays; taking the file away brings the region's own back.
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn a_fog_and_emitter_edit_reaches_the_running_drive() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _packs = ob_game::test_isolation::exclusive_with_packs();
    let mut game = Game::new().unwrap();
    let (race, _) = sprint_mod(&game, FOLDER);
    game.profile = None;
    save(&MapMod { name: "Test".into(), races: vec![race.clone()], ..Default::default() });
    let t = crate::shell::cli::MapTest { folder: FOLDER.into(), race: Some(race.id.clone()), ..Default::default() };
    game.start_map_test(&t).unwrap();
    let now = |g: &Game| {
        let d = g.sim.drive.as_ref().unwrap();
        (d.region.clone(), d.world.horizon_fog.clone(), d.world.placed_emitters.clone(), d.state.position)
    };
    let (region, fog, emitters, at) = now(&game);
    assert!(!fog.is_empty() && !emitters.is_empty(), "{region}");
    let mod_dir = std::env::temp_dir().join(format!("ob-live-world-{}", std::process::id()));
    let dir = mod_dir.join("world").join(&region);
    std::fs::create_dir_all(&dir).unwrap();
    ob_assets::mod_packs::set_test_mod(Some((FOLDER.into(), mod_dir.clone())));
    let mut seen = record_files();
    assert!(!game.apply_records_live(&mut seen).unwrap(), "no file, nothing to do");
    let e = &emitters[0];
    let write = |name: &str, text: String| std::fs::write(dir.join(name), text).unwrap();
    write("horizon.toml", "schema = \"ob.horizon/1.0\"\n[[source]]\nindex = 0\ncolour = [255.0, 0.0, 0.0]\n".into());
    let (section, index) = (e.section, e.index);
    write("emitters.toml", format!("schema = \"ob.emitters/1.0\"\n[[pack]]\nsection = {section}\nemitter = [{{ index = {index}, disabled = true }}]\n"));
    assert!(game.apply_records_live(&mut seen).unwrap());
    let (_, f, p, a) = now(&game);
    assert_eq!((f[0].colour, &f[1..], a), ([255.0, 0.0, 0.0], &fog[1..], at));
    assert_eq!(p, emitters[1..]);
    write("horizon.toml", "not toml [".into());
    assert!(game.apply_records_live(&mut seen).is_err());
    assert_eq!(now(&game).1[0].colour, [255.0, 0.0, 0.0], "the run keeps what it has");
    for f in ["horizon.toml", "emitters.toml"] {
        std::fs::remove_file(dir.join(f)).unwrap();
    }
    assert!(game.apply_records_live(&mut seen).unwrap());
    assert_eq!((now(&game).1, now(&game).2), (fog, emitters));
    ob_assets::mod_packs::set_test_mod(None);
    let _ = std::fs::remove_dir_all(&mod_dir);
}

/// A car value edited in the test mod's `records/car.toml` reaches the running car without a start over: the
/// car type is the one a fresh read makes, the car stays where it is, and taking the file away brings back the
/// original's value. A file that does not read changes nothing.
#[test]
#[cfg_attr(
    any(not(ob_game), not(feature = "dev-harness")),
    ignore = "needs NFSU2_ROOT (the player's own game files) and the dev-harness test sandbox (it writes a map mod)"
)]
fn a_car_value_edit_reaches_the_running_car() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    // The test mod's record overlays are process-wide: every car type read while it is set (any test's
    // `Game::new`, any car load) takes the edited mass. So this test runs alone: after the turn (the other
    // tests here take it before their game), before the packs' lock.
    let _packs = ob_game::test_isolation::exclusive_with_packs();
    ob_assets::tools::map::set_live(true);
    let mut game = Game::new().unwrap();
    let (_, route) = sprint_mod(&game, FOLDER);
    game.profile = None;
    let mod_dir = std::env::temp_dir().join(format!("ob-live-values-{}", std::process::id()));
    std::fs::create_dir_all(mod_dir.join("records")).unwrap();
    ob_assets::mod_packs::set_test_mod(Some((FOLDER.into(), mod_dir.clone())));
    let at = route.grid.first().map(|g| g.0).unwrap_or(route.checkpoints[0].extend(0.0));
    let t = crate::shell::cli::MapTest { folder: FOLDER.into(), at: Some((at, 90.0)), ..Default::default() };
    game.start_map_test(&t).unwrap();
    let (name, position, stock) = {
        let d = game.sim.drive.as_ref().unwrap();
        (d.car.name.clone(), d.state.position, d.car.car_type.handling.mass)
    };
    let write = |text: &str| std::fs::write(mod_dir.join("records/car.toml"), text).unwrap();
    let overlay = |mass: f32| {
        format!("schema = \"ob.record-overlay/1.0\"\nkind = \"car\"\n[[set]]\nrecord = \"{name}\"\nfield = \"mass\"\nvalue = {mass}\n")
    };
    let mut seen = record_files();
    assert!(seen.is_empty() && !game.apply_records_live(&mut seen).unwrap(), "no file, nothing to do");
    // Edited: the running car has it, and so has what a fresh read makes.
    write(&overlay(stock * 1.5));
    assert!(game.apply_records_live(&mut seen).unwrap());
    let d = game.sim.drive.as_ref().unwrap();
    assert_eq!(d.car.car_type.handling.mass, stock * 1.5);
    assert_eq!(d.state.position, position, "the car stays where it is");
    let fresh = ob_assets::car::parse_car_types(&ob_assets::car::shared_file(&ob_core::game_fs::path(&game.game_data.root, "GLOBAL/GLOBALB.BUN")).unwrap()).unwrap();
    let mass = |types: &[ob_assets::car::CarType]| types.iter().find(|c| c.name == name).unwrap().handling.mass;
    assert_eq!(mass(&game.game_data.car_types), mass(&fresh), "the game's car list is the fresh read");
    assert!(!game.apply_records_live(&mut seen).unwrap(), "the same file again does nothing");
    // A file that does not read leaves the run as it was.
    write("not toml [");
    assert!(game.apply_records_live(&mut seen).is_err());
    assert_eq!(game.sim.drive.as_ref().unwrap().car.car_type.handling.mass, stock * 1.5);
    // Taken away: the original's value.
    std::fs::remove_file(mod_dir.join("records/car.toml")).unwrap();
    assert!(game.apply_records_live(&mut seen).unwrap());
    assert_eq!(game.sim.drive.as_ref().unwrap().car.car_type.handling.mass, stock);
    ob_assets::mod_packs::set_test_mod(None);
    ob_assets::car::reload_overlays();
    let _ = std::fs::remove_dir_all(&mod_dir);
}
