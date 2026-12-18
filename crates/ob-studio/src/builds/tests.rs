//! Car builds: the file, what it needs, and that a build saved on one install loads the same on another.

use std::path::{Path, PathBuf};

use super::*;
use crate::cars::{Added, AddedCar, StubRegistry};
use crate::saves::view::Place;
use ob_map::tools::map::format::MapMod;
use ob_map::tools::map::store;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-studio-builds-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sample() -> CarBuild {
    CarBuild {
        name: "Harbour Peugot".into(),
        car: "PEUGOT".into(),
        pack: None,
        base: None,
        parts: vec![(0x09, 0xE643_0012), (0x3F, 0xC0FFEE), (0x40, 0xD1)],
        upgrade: (0..UPGRADE_DWORDS as u32).collect(),
    }
}

fn reg(others: Vec<AddedCar>) -> StubRegistry {
    let mut r = StubRegistry::new(vec!["PEUGOT".into(), "TAXI".into()], Added::default());
    r.others = others;
    r
}

#[test]
fn the_file_round_trips_and_refuses_what_it_does_not_understand() {
    let b = sample();
    assert_eq!(CarBuild::read(&b.write()).unwrap(), b);
    assert_eq!(b.levels().unwrap().len(), 10);
    let newer = b.write().replace("version = 1", "version = 2");
    assert!(CarBuild::read(&newer).unwrap_err().contains("newer"));
    assert!(CarBuild::read("format = \"x\"\n").unwrap_err().contains("not a car build"));
    let bad = b.write().replace("type_hash = \"0x", "type_hash = \"0x1");
    assert!(CarBuild::read(&bad).unwrap_err().contains("type_hash"));
    assert!(CarBuild::read(&b.write().replace("\"0x09\"", "\"0xFF\"")).unwrap_err().contains("part slot"));
    assert_eq!(id_of("Harbour Peugot!"), "harbour-peugot");
    assert!(name_problem(" ").is_some());
}

#[test]
fn a_build_of_a_missing_pack_says_which() {
    let mut b = sample();
    assert!(status(&b, &reg(vec![])).is_ready());
    b.car = "OBTEST".into();
    assert_eq!(status(&b, &reg(vec![])), Status::UnknownCar("OBTEST".into()));
    b.pack = Some("obtest-car".into());
    let s = status(&b, &reg(vec![]));
    assert!(s.text().contains("needs the pack `obtest-car`") && s.text().contains("OBTEST"), "{}", s.text());
    // With the pack installed (its cars/added.toml in a pack folder) the build is ready.
    let pack = scratch("pack");
    std::fs::create_dir_all(pack.join("cars")).unwrap();
    std::fs::write(pack.join("cars/added.toml"), "[[added]]\nname = \"OBTEST\"\ncopy_of = \"PEUGOT\"\n").unwrap();
    let cars = installed_cars(&[("obtest-car".into(), pack.clone())]);
    assert_eq!(cars[0].pack.as_deref(), Some("obtest-car"));
    assert!(status(&b, &reg(cars)).is_ready());
    let _ = std::fs::remove_dir_all(&pack);
}

fn put(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// Install A saves a build into its mod and exports it; install B imports the copy and reads the same build.
#[test]
fn a_build_saved_on_one_install_loads_the_same_on_another() {
    let (a, b) = (scratch("install-a"), scratch("install-b"));
    let dir = a.join("harbour");
    put(&dir.join(store::FILE), &MapMod { name: "Harbour".into(), ..Default::default() }.write());
    let mut added = sample();
    added.name = "Own car".into();
    added.car = "OBTEST".into();
    added.pack = Some("obtest-car".into());
    added.base = Some("PEUGOT".into());
    save(&dir, &sample()).unwrap();
    save(&dir, &added).unwrap();
    // The share check lists the pack the other player needs.
    let points = share_points(&dir);
    assert!(points.iter().any(|p| !p.ok && p.text.contains("obtest-car")), "{points:?}");
    let zip = a.join("out/harbour.zip");
    crate::share::export(&a, "harbour", &zip, false).unwrap();
    let folder = crate::share::import(&b, &zip).unwrap();
    let there = list(&b.join(&folder));
    assert_eq!(there.len(), 2);
    let got: Vec<CarBuild> = there.into_iter().map(|(_, x)| x.unwrap()).collect();
    assert!(got.contains(&sample()) && got.contains(&added));
    // B has no obtest-car pack: the build says which pack it needs.
    let s = status(got.iter().find(|x| x.car == "OBTEST").unwrap(), &reg(vec![]));
    assert!(s.text().contains("obtest-car"));
    assert!(status(got.iter().find(|x| x.car == "PEUGOT").unwrap(), &reg(vec![])).is_ready());
    remove(&b.join(&folder), "own-car").unwrap();
    assert_eq!(list(&b.join(&folder)).len(), 1);
    let _ = (std::fs::remove_dir_all(&a), std::fs::remove_dir_all(&b));
}

#[test]
fn a_broken_file_is_a_share_check_error() {
    let d = scratch("broken");
    put(&d.join("builds/bad.toml"), "format = 1 =");
    let p = share_points(&d);
    assert!(p.iter().any(|p| !p.ok && p.level == crate::session::Level::Error && p.text.contains("bad")));
    assert!(share_points(&scratch("none")).is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

fn career_save(cat: &Catalogue, car: &str) -> NativeSave {
    let mut s = NativeSave { payload: vec![0; ns::PAYLOAD_LEN] };
    let slot = s.slot(0);
    s.set_u32(slot + ns::SLOT_ID, 0x1111);
    s.set_u8(slot + ns::SLOT_HAS_CAR, 1);
    let new = cat.built(bin_hash(car)).unwrap();
    s.payload[slot + ns::SLOT_RECORD..slot + ns::SLOT_RECORD + ns::RECORD_LEN].copy_from_slice(&new.record);
    s
}

/// A build captured from one save goes into another save's slot with the same car through the draft; into a slot
/// with another car it first takes the car; an added car's build goes in as its stand-in.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_build_goes_into_a_slot_through_the_draft() {
    let cat = Catalogue::load(&crate::testkit::game_root()).unwrap();
    let r = StubRegistry::new(vec!["PEUGOT".into(), "240SX".into()], Added::default());
    let peugot = bin_hash("PEUGOT");
    // The source: a Peugeot with the COBRA hood, a changed level and a fitted flag.
    let mut src = career_save(&cat, "PEUGOT");
    let rec = Place::Career(0).record(&src);
    src.set_u32(rec + ns::REC_PARTS + 4 * 9, 0xE643_0012);
    src.set_u32(rec + ns::REC_UPGRADE, 2);
    src.set_u8(rec + ns::REC_UPGRADE + ns::UPGRADE_FITTED + 3, 1);
    let b = capture(&src, Place::Career(0), &cat, "Cobra").unwrap();
    assert_eq!((b.car.as_str(), b.upgrade.len()), ("PEUGOT", UPGRADE_DWORDS));
    assert!(b.parts.contains(&(9, 0xE643_0012)));
    let b = CarBuild::read(&b.write()).unwrap();

    let dst = career_save(&cat, "PEUGOT");
    let p = plan(&dst, Place::Career(0), &b, &cat, &r).unwrap();
    assert!(!p.second_step && p.skipped.is_empty(), "{:?}", p.skipped);
    let out = p.draft.applied(&dst).unwrap();
    let (a, c) = (Place::Career(0).record(&src), Place::Career(0).record(&out));
    assert_eq!(
        src.payload[a + ns::REC_PARTS..a + ns::REC_UPGRADE + 0x94],
        out.payload[c + ns::REC_PARTS..c + ns::REC_UPGRADE + 0x94]
    );
    assert!(p.draft.has_experimental(), "the upgrade state is experimental");

    // Another car in the slot: the car first, then the same build for its parts.
    let other = career_save(&cat, "240SX");
    let p = plan(&other, Place::Career(0), &b, &cat, &r).unwrap();
    assert!(p.second_step);
    let mid = p.draft.applied(&other).unwrap();
    assert_eq!(Field::Car(0).read(&mid), Value::U(peugot));
    let p2 = plan(&mid, Place::Career(0), &b, &cat, &r).unwrap();
    assert!(!p2.second_step);
    assert_eq!(p2.draft.applied(&mid).unwrap().u32(Place::Career(0).record(&mid) + ns::REC_PARTS + 36), 0xE643_0012);
    // A My Cars slot with another car is refused.
    assert!(plan(&other, Place::MyCar(0), &b, &cat, &r).is_err());

    // An added car's build is put in as its stand-in (the car it copies), with the added car noted in the draft.
    let mut mine = StubRegistry::new(vec!["PEUGOT".into(), "240SX".into()], Added::default());
    mine.others.push(AddedCar { name: "OBTEST".into(), copy_of: "PEUGOT".into(), pack: Some("obtest-car".into()), unlock: None, tables: Default::default() });
    let mut added = b.clone();
    added.car = "OBTEST".into();
    added.pack = Some("obtest-car".into());
    added.base = Some("PEUGOT".into());
    let p = plan(&dst, Place::Career(0), &added, &cat, &mine).unwrap();
    assert!(!p.second_step && p.skipped.is_empty(), "{:?}", p.skipped);
    assert_eq!(p.draft.added.len(), 1);
    assert_eq!((p.draft.added[0].car.as_str(), p.draft.added[0].native.as_str()), ("OBTEST", "PEUGOT"));
    let out = p.draft.applied(&dst).unwrap();
    assert_eq!(Field::Car(0).read(&out), Value::U(peugot), "the save names the stand-in");
    // A slot with another car first takes the stand-in (the trade-in), and no added car is noted yet.
    let p = plan(&other, Place::Career(0), &added, &cat, &mine).unwrap();
    assert!(p.second_step && p.draft.added.is_empty());
    // Only a career slot keeps an added car; a copy chain that does not reach a game car has no stand-in.
    let e = plan(&dst, Place::MyCar(0), &added, &cat, &mine).unwrap_err().to_string();
    assert!(e.contains("OBTEST") && e.contains("career slot"), "{e}");
    let mut lost = added.clone();
    lost.base = None;
    let none = StubRegistry::new(vec!["PEUGOT".into()], Added::default());
    assert!(plan(&dst, Place::Career(0), &lost, &cat, &none).unwrap_err().to_string().contains("stand in"));

    // The first build of an added car starts from the car it copies, and names its pack.
    let st = stock(&cat, &mine, "OBTEST", "Test car").unwrap();
    assert_eq!((st.pack.as_deref(), st.base.as_deref()), (Some("obtest-car"), Some("PEUGOT")));
    assert!(!st.parts.is_empty());
}

/// The apply of a build of an added car writes the stand-in into the save copy and the added car into the copy's
/// sidecar: the copy's file never names the added car; the sidecar's slot digest is the slot as written; a later
/// draft that gives the slot another car drops the entry.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_build_of_an_added_car_is_written_as_stand_in_and_sidecar() {
    use crate::saves::copy::{self, Origin};
    use ob_assets::mod_packs::sidecar;
    let cat = Catalogue::load(&crate::testkit::game_root()).unwrap();
    let mut mine = StubRegistry::new(vec!["PEUGOT".into(), "240SX".into()], Added::default());
    mine.others.push(AddedCar { name: "OBTEST".into(), copy_of: "PEUGOT".into(), pack: Some("obtest-car".into()), unlock: None, tables: Default::default() });
    let base = scratch("sidecar");
    let (profiles, studio) = (base.join("profiles"), base.join("studio"));
    let save = career_save(&cat, "240SX");
    let file = profiles.join("RACER");
    std::fs::create_dir_all(&profiles).unwrap();
    std::fs::write(&file, save.to_bytes()).unwrap();
    let work = copy::make(&studio, &profiles, &Origin { name: "RACER".into(), file }).unwrap();

    // The build: the stock Peugeot with the COBRA hood and level 2 in the first category.
    let mut b = stock(&cat, &mine, "OBTEST", "Cobra test").unwrap();
    b.parts.retain(|p| p.0 != 9);
    b.parts.push((9, 0xE643_0012));
    b.upgrade[0] = 2;
    // Step one: the slot holds the 240SX, so it first takes the stand-in. No sidecar yet.
    let p = plan(&work.read().unwrap(), Place::Career(0), &b, &cat, &mine).unwrap();
    assert!(p.second_step);
    copy::apply(&work, &p.draft).unwrap();
    assert!(!sidecar::path_in(&work.dir, "RACER").exists());
    // Step two: the parts, and the added car in the sidecar.
    let p = plan(&work.read().unwrap(), Place::Career(0), &b, &cat, &mine).unwrap();
    assert!(!p.second_step);
    copy::apply(&work, &p.draft).unwrap();
    let after = work.read().unwrap();
    let bytes = std::fs::read(&work.file).unwrap();
    assert!(!bytes.windows(6).any(|w| w == b"OBTEST"), "the save copy never names the added car");
    assert_eq!(Field::Car(0).read(&after), Value::U(bin_hash("PEUGOT")));
    let text = std::fs::read_to_string(sidecar::path_in(&work.dir, "RACER")).unwrap();
    let cars = sidecar::parse_cars(&text);
    assert_eq!(cars.len(), 1, "{text}");
    let c = &cars[0];
    assert_eq!((c.slot, c.name.as_str(), c.native.as_str()), (0, "OBTEST", "PEUGOT"));
    let o = after.slot(0);
    assert_eq!(c.check, sidecar::slot_check(&after.payload[o..o + ns::SLOT_LEN]), "the digest is the slot as written");
    assert!(c.installed.contains(&(9, 0xE643_0012)) && c.owned.contains(&(9, 0xE643_0012)), "{:?}", c.installed);
    assert_eq!(c.levels.unwrap()[0], 2);
    // The parts the car is born with are not repeated.
    let stock_parts = stock(&cat, &mine, "OBTEST", "x").unwrap().parts;
    assert!(stock_parts.iter().filter(|p| p.0 != 9).all(|p| !c.installed.contains(p)));
    // Another slot's draft keeps the entry; a draft that gives slot 0 another car drops it.
    let mut d = Draft::default();
    d.set(&after, Change { field: Field::Cash, value: Value::U(777) }).unwrap();
    copy::apply(&work, &d).unwrap();
    assert_eq!(sidecar::parse_cars(&std::fs::read_to_string(sidecar::path_in(&work.dir, "RACER")).unwrap()).len(), 1);
    let other = Draft {
        changes: vec![],
        ..Draft::default()
    };
    let mut other = other;
    other.set_checked(&work.read().unwrap(), Change { field: Field::Car(0), value: Value::U(bin_hash("240SX")) }, Some(&cat)).unwrap();
    copy::apply(&work, &other).unwrap();
    assert!(!sidecar::path_in(&work.dir, "RACER").exists(), "no added car left: no sidecar");
    let _ = std::fs::remove_dir_all(&base);
}

/// The copy back: a build of an added car applied to a working copy, the copy written out as the profile folder of a
/// test run, and the game's own profile load there. The save sidecar goes beside that folder, where the game reads
/// it, and the load puts the added car back in its slot with the build's part and level; the profile file names only
/// the stand-in. The player's folder (the copy's origin) is only read: no sidecar appears beside it.
#[test]
#[cfg(feature = "dev-harness")]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_added_cars_build_comes_back_when_the_game_loads_the_copy() {
    use crate::saves::copy::{self, Origin};
    use ob_asset_format::modpack;
    use ob_assets::mod_packs::{self as mp, sidecar};
    use ob_core::platform::dirs::{PROFILES_FOLDER, set_thread_data_home};
    use ob_menus::frontend::career::{CareerData, NativeContext, Profile};
    use ob_menus::frontend::profiles;

    let _packs = mp::test_lock();
    let base = scratch("copy-back");
    let root = crate::testkit::game_root();
    let data = CareerData::load(&root).unwrap();
    NativeContext::init(&root, &data);
    // The test car's pack (placeholder geometry of our own, a copy of the 206), on in the data home in force.
    let pack_on = || {
        let mods = mp::mods_dir();
        let dir = mods.join("obtest-career");
        std::fs::create_dir_all(dir.join("cars")).unwrap();
        std::fs::write(
            dir.join("pack.toml"),
            "format = 2\nkind = \"mod\"\nid = \"obtest-career\"\nname = \"Test car\"\nversion = \"1.0.0\"\nauthors = [\"Test\"]\n\
             licence = \"CC0-1.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"cars\"]\n",
        )
        .unwrap();
        ob_assets::car::sample_unit::write(&dir.join("cars/OBTEST"), "OBTEST").unwrap();
        std::fs::write(dir.join(ob_assets::car::added::FILE), "[[added]]\nname = \"OBTEST\"\ncopy_of = \"PEUGOT\"\n").unwrap();
        modpack::set_enabled(&mods, "obtest-career", true).unwrap();
        mp::mount(&[]);
        assert!(ob_assets::car::added::is_added("OBTEST"));
    };

    // The player's data home: a career with the Focus, saved by the game's own writer.
    let player = ob_menus::frontend::profiles::sandbox::enter(&base.join("player"));
    pack_on();
    let mut p = Profile::new("RACER");
    p.skip_intro(&data, &root, "FOCUS", &mut ob_core::game_rng::GameRng::seeded(1));
    let slot = p.slot;
    p.save().unwrap();
    let theirs = player.join(PROFILES_FOLDER);
    let file = theirs.join("RACER").join("RACER");
    let before = std::fs::read(&file).unwrap();
    let player_side = sidecar::path_in(&player.join(sidecar::FOLDER), "RACER");
    let side_before = std::fs::read(&player_side).ok();

    // Studio: a working copy, the build of the added car (the COBRA hood, level 2), applied in its two steps.
    let cat = Catalogue::load(&root).unwrap();
    let mut mine = StubRegistry::new(vec!["PEUGOT".into(), "FOCUS".into()], Added::default());
    mine.others.push(AddedCar { name: "OBTEST".into(), copy_of: "PEUGOT".into(), pack: Some("obtest-career".into()), unlock: None, tables: Default::default() });
    let work = copy::make(&base.join("studio"), &theirs, &Origin { name: "RACER".into(), file: file.clone() }).unwrap();
    let mut b = stock(&cat, &mine, "OBTEST", "Cobra test").unwrap();
    b.parts.retain(|p| p.0 != 9);
    b.parts.push((9, 0xE643_0012));
    b.upgrade[0] = 2;
    for _ in 0..2 {
        let p = plan(&work.read().unwrap(), Place::Career(slot as u8), &b, &cat, &mine).unwrap();
        copy::apply(&work, &p.draft).unwrap();
    }
    assert!(copy::sidecar_of(&work.file, "RACER").is_some(), "the copy keeps the added car beside it");

    // Out as a test run's profile folder: the sidecar beside it, where the game reads it.
    let trial = base.join("trial");
    let out = copy::export(&work, &trial.join(PROFILES_FOLDER), &theirs).unwrap();
    assert_eq!(out, trial.join(PROFILES_FOLDER).join("RACER").join("RACER"));
    let side = sidecar::path_in(&trial.join(sidecar::FOLDER), "RACER");
    assert!(side.is_file(), "the sidecar is beside the exported profile folder");
    assert!(!std::fs::read(&out).unwrap().windows(6).any(|w| w == b"OBTEST"), "the profile file names only the stand-in");

    // The game, run on that folder, loads the profile with the added car back in its slot.
    set_thread_data_home(trial.clone());
    pack_on();
    profiles::clear_current();
    profiles::load("RACER").unwrap();
    let l = Profile::load().unwrap();
    let s = &l.slots[slot];
    assert_eq!(s.car.as_deref(), Some("OBTEST"), "the added car is back");
    assert_eq!(s.installed.get(&9), Some(&0xE643_0012), "with the build's hood");
    assert_eq!(s.record_levels.map(|v| v[0]), Some(f32::from_bits(2)), "and its level");

    // The player's profile and its sidecar are as they were.
    set_thread_data_home(player.clone());
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert_eq!(std::fs::read(&player_side).ok(), side_before);
    let _ = std::fs::remove_file(mp::mods_dir().join(modpack::ORDER_FILE));
    mp::mount(&[]);
    let _ = std::fs::remove_dir_all(&base);
}
