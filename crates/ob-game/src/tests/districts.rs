//! #183, edited districts (record overlay `district`): the outline and the name a pack gives a neighbourhood of free
//! roam are what the zone lookup, the name on the HUD and Rachel's line use, at every frame rate; a career save
//! keeps nothing of the pack but the last neighbourhood's name, and nothing once the pack is gone. Real assets, no GPU.
use crate::*;
use ob_assets::frontend::career::districts::{self, UNNAMED};
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::native_save::{self, NativeSave};
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// The pack's folder while it is the test mod; gone (and nothing mounted) when dropped.
struct Pack(std::path::PathBuf);

impl Pack {
    fn new(tag: &str) -> Pack {
        let dir = std::env::temp_dir().join(format!("ob-game-districts-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("records")).unwrap();
        Pack(dir)
    }

    /// The overlay with `sets` (`record`, `field`, TOML value), mounted.
    fn write(&self, sets: &[(&str, &str, String)]) {
        let mut text = String::from("schema = \"ob.record-overlay/1.0\"\nkind = \"district\"\n");
        for (r, f, v) in sets {
            text += &format!("[[set]]\nrecord = \"{r}\"\nfield = \"{f}\"\nvalue = {v}\n");
        }
        std::fs::write(self.0.join("records/district.toml"), text).unwrap();
    }

    fn mount(&self, on: bool) {
        ob_assets::mod_packs::set_test_mod(on.then(|| ("districts".to_string(), self.0.clone())));
        ob_assets::car::reload_overlays();
    }
}

impl Drop for Pack {
    fn drop(&mut self) {
        self.mount(false);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Free roam with a career past the intro.
fn roam() -> Game {
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("DISTRICTS");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.explore(None).unwrap();
    game
}

/// Where a car can stand in a district of the game's own: a shop's road point, and the district's name.
fn spot(game: &Game) -> (Vec3, String) {
    let own = districts::originals(&game.game_data.root);
    let points =
        game.game_data.career.shops.iter().filter_map(|s| game.sim.route_triggers.find(s.trigger)).map(|t| t.gps);
    points
        .filter_map(|p| own.iter().find(|(_, t)| t.contains(p.truncate())).map(|(n, _)| (p, n.clone())))
        .find(|(_, n)| n != UNNAMED)
        .expect("a shop in a named district")
}

/// The title the HUD shows with the car held at `at` for a second at `hz`.
fn title(game: &mut Game, at: Vec3, hz: f32) -> Option<String> {
    for _ in 0..hz as usize {
        let d = game.sim.drive.as_mut().unwrap();
        d.state.position = at + Vec3::Z * 0.5;
        d.state.velocity = Vec3::ZERO;
        game.advance(1.0 / hz).unwrap();
        game.frame_drawn();
    }
    game.hud_state.hud.text_of("Region_Message").map(str::to_string)
}

fn words(game: &Game, name: &str) -> String {
    game.game_data.assets.strings.get(bin_hash(&format!("NEIGHBOURHOOD_{name}"))).unwrap().to_string()
}

/// A small square round `at` as the district `name`'s whole outline.
fn square(name: &'static str, at: Vec2, half: f32) -> Vec<(&'static str, &'static str, String)> {
    let c = [(-half, -half), (half, -half), (half, half), (-half, half)];
    let keys = [("p.0.x", "p.0.y"), ("p.1.x", "p.1.y"), ("p.2.x", "p.2.y"), ("p.3.x", "p.3.y")];
    let mut out = vec![(name, "points", "4".to_string())];
    for ((x, y), (kx, ky)) in c.into_iter().zip(keys) {
        out.push((name, kx, format!("{:?}", at.x + x)));
        out.push((name, ky, format!("{:?}", at.y + y)));
    }
    out
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_edited_district_is_announced_at_every_frame_rate() {
    testkit::game();
    let _l = crate::tests::test_isolation::exclusive_with_packs();
    let pack = Pack::new("title");
    let (at, name) = spot(&roam());
    for hz in [30.0f32, 60.0, 120.0, 200.0] {
        pack.mount(false);
        let mut game = roam();
        assert_eq!(title(&mut game, at, hz), Some(words(&game, &name)), "{hz} Hz: the game's own name");
        // The same place under another of the game's names.
        let other = if name == "EL_NORTE" { "HOTELS" } else { "EL_NORTE" };
        let own = districts::originals(&game.game_data.root);
        let key: &'static str = own.iter().find(|o| o.0 == name).map(|o| o.0.clone().leak() as &str).unwrap();
        pack.write(&[(key, "name", format!("\"{other}\""))]);
        pack.mount(true);
        let mut game = roam();
        assert_eq!(title(&mut game, at, hz), Some(words(&game, other)), "{hz} Hz: the pack's name");
        // The first district of the file drawn round the place takes it from the one that held it.
        let first: &'static str = own[0].0.clone().leak();
        pack.write(&square(first, at.truncate(), 40.0));
        ob_assets::car::reload_overlays();
        let mut game = roam();
        assert_eq!(game.sim.route_triggers.zone_at(at.truncate()), Some(0), "{hz} Hz");
        assert_eq!(title(&mut game, at, hz), Some(words(&game, first)), "{hz} Hz: the pack's outline");
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_running_test_drive_takes_an_edited_district() {
    testkit::game();
    let _l = crate::tests::test_isolation::exclusive_with_packs();
    let pack = Pack::new("live");
    let mut game = roam();
    let (at, name) = spot(&game);
    let key: &'static str = name.clone().leak();
    pack.mount(true);
    let mut seen = Vec::new();
    assert!(!game.apply_records_live(&mut seen).unwrap());
    assert_eq!(title(&mut game, at, 60.0), Some(words(&game, &name)));
    let other = if name == "EL_NORTE" { "HOTELS" } else { "EL_NORTE" };
    pack.write(&[(key, "name", format!("\"{other}\""))]);
    assert!(game.apply_records_live(&mut seen).unwrap());
    assert_eq!(title(&mut game, at, 60.0), Some(words(&game, other)), "announced again without a restart");
}

/// Every city start builds the player and its HUD anew: back from a shop or a race in the same neighbourhood, its name
/// is shown again (seen in the original under Wine).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_new_city_start_announces_the_same_district_again() {
    testkit::game();
    let _l = crate::tests::test_isolation::exclusive_with_packs();
    let mut game = roam();
    let (at, name) = spot(&game);
    let shown = Some(words(&game, &name));
    assert_eq!(title(&mut game, at, 60.0), shown);
    assert_ne!(game.sim.zone.2, 0);
    game.explore(Some((at, 0.0))).unwrap();
    assert_eq!(game.sim.zone, (None, None, 0), "no zone until the first look");
    assert_eq!(title(&mut game, at, 60.0), shown);
}

/// Rachel's line names the district an open event's marker stands in: it follows the pack. Nothing else of the
/// career does: the open events, the stage and every place are the same with the pack.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn rachels_line_follows_a_district_and_the_career_does_not() {
    testkit::game();
    let _l = crate::tests::test_isolation::exclusive_with_packs();
    let pack = Pack::new("line");
    pack.mount(false);
    let career = |game: &mut Game| {
        let ctx = career::NativeContext::get().unwrap();
        let save = NativeSave::parse(&testkit::private("tests/fixtures/native_saves/stage5_start.sav")).unwrap();
        let mut p = Profile::from_native(&save, ctx);
        let mut rng = ob_core::game_rng::GameRng::seeded(7);
        p.refresh_open(&game.game_data.career, &mut rng);
        let mut lines = Vec::new();
        for _ in 0..40 {
            p.hints.zone = 0;
            lines.push(p.neighbourhood_line(&game.game_data.career, &game.sim.route_triggers, true, &mut rng));
        }
        let places: Vec<String> = game.sim.route_triggers.iter().map(|t| format!("{t:?}")).collect();
        (lines, (p.stage, p.open.clone(), places))
    };
    let mut game = roam();
    let native = career(&mut game);
    assert!(native.0.iter().any(Option::is_some), "some lines are said");
    // Every district under one name: every line is that neighbourhood's.
    let own = districts::originals(&game.game_data.root);
    let keys: Vec<&'static str> = own.iter().map(|o| o.0.clone().leak() as &str).collect();
    pack.write(&keys.iter().map(|k| (*k, "name", "\"STADIUM\"".to_string())).collect::<Vec<_>>());
    pack.mount(true);
    let mut game = roam();
    let edited = career(&mut game);
    assert_eq!(edited.1, native.1, "stage, open events and places are not the districts' business");
    let stadium = [8, 0x10].map(|n| ob_audio::audio::speech::lines::intro_events(0x80, n));
    assert!(edited.0.iter().flatten().count() > 0);
    assert!(edited.0.iter().flatten().all(|l| stadium.contains(l)), "{:?}", edited.0);
    assert_ne!(edited.0, native.0);
}

/// An existing career save (a copy of the fixture) loaded and driven with no pack, with the pack and after the pack
/// is gone gives the same save each time but for the name of the neighbourhood last entered, which no load reads; saved
/// again without the pack it is byte for byte the save of a career that never had it.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_career_save_is_the_same_with_the_pack_without_it_and_after_it() {
    testkit::game();
    let _l = crate::tests::test_isolation::exclusive_with_packs();
    let pack = Pack::new("save");
    let save = NativeSave::parse(&testkit::private("tests/fixtures/native_saves/stage5_start.sav")).unwrap();
    let drive = |save: &NativeSave| {
        let mut game = Game::new().unwrap();
        let ctx = career::NativeContext::get().unwrap();
        game.profile = Some(Profile::from_native(save, ctx));
        game.explore(None).unwrap();
        let (at, _) = spot(&game);
        title(&mut game, at, 60.0);
        let shown = game.sim.zone.2;
        (game.profile.as_ref().unwrap().to_native(save, ctx), shown)
    };
    pack.mount(false);
    let (native, zone) = drive(&save);
    let own = districts::originals(&testkit::game_root());
    let keys: Vec<&'static str> = own.iter().map(|o| o.0.clone().leak() as &str).collect();
    pack.write(&keys.iter().map(|k| (*k, "name", "\"EL_NORTE\"".to_string())).collect::<Vec<_>>());
    pack.mount(true);
    let (with, edited) = drive(&save);
    assert_eq!(edited, bin_hash("NEIGHBOURHOOD_EL_NORTE"));
    assert_ne!(zone, edited);
    // The one thing a save has of a district is the name of the neighbourhood last entered (the hints' +0x1C), which
    // the original's loader zeroes (0x529240): always one of the game's own thirteen, and no other byte differs.
    let last = native_save::HINTS + 0x1C;
    assert!(native_save::HINTS_ZEROED_ON_LOAD.contains(&0x1C));
    assert_eq!((native.u32(last), with.u32(last)), (zone, edited));
    let differ: Vec<usize> = (0..native.payload.len())
        .filter(|&o| native.payload[o] != with.payload[o] && !(last..last + 4).contains(&o))
        .collect();
    assert!(with.payload.len() == native.payload.len() && differ.is_empty(), "other bytes differ: {differ:x?}");
    // Saved with the pack, then loaded once the pack is gone.
    pack.mount(false);
    let (after, back) = drive(&NativeSave::parse(&with.to_bytes()).unwrap());
    let (control, _) = drive(&NativeSave::parse(&native.to_bytes()).unwrap());
    assert_eq!(back, zone, "the game's own district again");
    assert!(after.to_bytes() == control.to_bytes(), "the pack left nothing in the save");
}
