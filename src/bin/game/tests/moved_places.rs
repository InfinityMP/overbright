//! #183, moved places: a pack that moves a place (record overlay `place`) moves everything the game builds the place from;
//! with no pack the places are the original's. Real assets, no GPU.
use crate::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// What the player meets at the garage in one run.
#[derive(Debug, PartialEq)]
struct Garage {
    /// The trigger the prompt tests against (its box centre) and its GPS point.
    prompt: Vec2,
    gps: Vec3,
    /// The minimap's and the World Map's icons.
    minimap: Vec2,
    world_map: Vec2,
    /// The drive-in scene's origin and where the car stands a few frames in.
    origin: Vec3,
    car: Vec3,
    /// The garage's emitters (`XEE_Event_GARAGE_*`): their places.
    effects: Vec<Vec3>,
}

fn garage(pack: Option<&std::path::Path>) -> Garage {
    ob_assets::mod_packs::set_test_mod(pack.map(|p| ("moved".to_string(), p.to_path_buf())));
    ob_assets::car::reload_overlays();
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("MOVED_PLACES");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.explore(None).unwrap();
    let shop = game.game_data.career.shops.iter().position(|s| s.name == "CRIB_1").expect("the garage");
    let hash = game.game_data.career.shops[shop].hash;
    let t = game.sim.route_triggers.find(game.game_data.career.shops[shop].trigger).expect("the garage's trigger");
    let minimap =
        game.world_entries().iter().find(|e| e.3.is_some_and(|x| x.0 == hash)).expect("garage on the minimap").1;
    let world_map =
        game.map_icons().iter().find(|i| i.target.is_some_and(|x| x.0 == hash)).expect("garage on the World Map").at;
    assert!(game.start_shop_scene(ob_sim::shop_scene::SceneKind::Enter, shop));
    let origin = game.sim.scene.as_ref().unwrap().origin.w_axis.truncate();
    for _ in 0..4 {
        game.advance_for(1.0 / 30.0).unwrap();
    }
    let car = game.sim.drive.as_ref().unwrap().state.position;
    let library = &game.sim.drive.as_ref().unwrap().world.emitters;
    let places = game.sim.route_triggers.places();
    let mut effects = Vec::new();
    for p in &game.sim.drive.as_ref().unwrap().world.placed_emitters {
        let Some(i) = library.by_hash(p.description) else { continue };
        if library.descriptions[i].name.starts_with("XEE_Event_GARAGE_") {
            let mut at = p.transform.w_axis.truncate();
            if let Some(by) = places.emitter_delta(&library.descriptions[i].name, p.switch, at.truncate()) {
                at += by;
            }
            effects.push(at);
        }
    }
    Garage { prompt: (t.min + t.max) * 0.5, gps: t.gps, minimap, world_map, origin, car, effects }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_pack_that_moves_the_garage_moves_prompt_icons_gps_and_car() {
    testkit::game();
    let _l = crate::tests::test_isolation::exclusive_with_packs();
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            ob_assets::mod_packs::set_test_mod(None);
            ob_assets::car::reload_overlays();
        }
    }
    let _clear = Clear;
    let native = garage(None);
    // Run it twice: the original is the same every time, and the effects list holds the garage's eight.
    assert_eq!(native, garage(None));
    assert_eq!(native.effects.len(), 8);
    let dir = std::env::temp_dir().join(format!("ob-moved-garage-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("records")).unwrap();
    // A garage 150 m east and 90 m south of its original place.
    let (dx, dy) = (150.0f32, -90.0f32);
    let was = ob_assets::frontend::career::triggers::RouteTriggers::original_records(&native_root())
        .into_iter()
        .find(|(_, t)| t.name == ob_formats::formats::hash::bin_hash("TRIGGER_CRIB"))
        .unwrap()
        .1;
    std::fs::write(
        dir.join("records/place.toml"),
        format!(
            "schema = \"ob.record-overlay/1.0\"\nkind = \"place\"\n[[set]]\nrecord = \"CRIB_1\"\nfield = \"x\"\nvalue = {}\n[[set]]\nrecord = \"CRIB_1\"\nfield = \"y\"\nvalue = {}\n",
            was.position.x + dx,
            was.position.y + dy
        ),
    )
    .unwrap();
    let moved = garage(Some(&dir));
    let by = Vec2::new(dx, dy);
    let near = |a: Vec2, b: Vec2| a.distance(b) < 0.01;
    assert!(near(moved.prompt, native.prompt + by), "the prompt's box: {:?} vs {:?}", moved.prompt, native.prompt);
    assert!(near(moved.minimap, native.minimap + by), "the minimap icon");
    assert!(near(moved.world_map, native.world_map + by), "the World Map icon");
    assert_eq!(moved.gps, (native.gps + by.extend(0.0)).round(), "the GPS point keeps its offset");
    assert!(near(moved.origin.truncate(), native.origin.truncate() + by), "the drive-in scene's origin");
    // The car is placed by the scene's origin: a few frames in, it stands the same way from the new origin.
    let drift = (moved.car.truncate() - native.car.truncate() - by).length();
    assert!(drift < 0.5, "the car stands {drift} m from where the moved origin puts it");
    assert_eq!(moved.effects.len(), 8);
    for (m, n) in moved.effects.iter().zip(&native.effects) {
        assert!(near(m.truncate(), n.truncate() + by), "a garage emitter follows");
    }
    let _ = std::fs::remove_dir_all(&dir);
    // With the pack off again, everything is back, to the bit.
    assert_eq!(garage(None), native);
}

/// #183, moving places: a move written the way Studio writes it (`ob_assets::...::places::move_icon`, the one function the World
/// overlay's drag and the overlay's tests use, rendered with `records::render` as the history does) is what the game
/// sees: the garage's prompt, icons and GPS follow the dragged icon; the overlay Studio leaves after Ctrl+Z (an empty
/// file) puts everything back, to the bit.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_move_written_the_way_studio_writes_it_is_seen_by_the_game_and_undone() {
    use ob_asset_format::records::{self as rec, File};
    use ob_assets::frontend::career::places::{move_icon, original_places};
    testkit::game();
    let _l = crate::tests::test_isolation::exclusive_with_packs();
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            ob_assets::mod_packs::set_test_mod(None);
            ob_assets::car::reload_overlays();
        }
    }
    let _clear = Clear;
    let native = garage(None);
    let o = original_places(&native_root(), &["CRIB_1".to_string()]).pop().expect("the garage");
    let t = o.trigger;
    let icon = (t.min + t.max) * 0.5;
    let by = Vec2::new(150.0, -90.0);
    let moved_file = move_icon(&File::new(rec::PLACE), "CRIB_1", &o.record, icon, icon + by).unwrap();
    let dir = std::env::temp_dir().join(format!("ob-studio-move-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("records")).unwrap();
    std::fs::write(dir.join("records/place.toml"), rec::render(&moved_file)).unwrap();
    let moved = garage(Some(&dir));
    let near = |a: Vec2, b: Vec2| a.distance(b) < 0.01;
    assert!(near(moved.minimap, native.minimap + by), "the minimap icon follows the dragged icon");
    assert!(near(moved.world_map, native.world_map + by), "the World Map icon");
    assert!(near(moved.prompt, native.prompt + by), "the prompt's box");
    assert_eq!(moved.gps, (native.gps + by.extend(0.0)).round());
    // Ctrl+Z in Studio leaves the overlay with no entries: it writes an empty file (or none).
    std::fs::write(dir.join("records/place.toml"), "").unwrap();
    assert_eq!(garage(Some(&dir)), native, "undone: the game's own garage, to the bit");
    let _ = std::fs::remove_dir_all(&dir);
}

fn native_root() -> std::path::PathBuf {
    testkit::game_root()
}
