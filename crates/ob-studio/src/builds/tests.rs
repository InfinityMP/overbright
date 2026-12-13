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
/// with another car it first takes the car; an added car's build is refused with the reason.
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

    // An added car's build is kept, never put into a save.
    let mut added = b.clone();
    added.car = "OBTEST".into();
    added.pack = Some("obtest-car".into());
    let e = plan(&dst, Place::Career(0), &added, &cat, &r).unwrap_err().to_string();
    assert!(e.contains("OBTEST") && e.contains("cannot hold"), "{e}");

    // The first build of an added car starts from the car it copies, and names its pack.
    let mut mine = StubRegistry::new(vec!["PEUGOT".into()], Added::default());
    mine.others.push(AddedCar { name: "OBTEST".into(), copy_of: "PEUGOT".into(), pack: Some("obtest-car".into()) });
    let st = stock(&cat, &mine, "OBTEST", "Test car").unwrap();
    assert_eq!((st.pack.as_deref(), st.base.as_deref()), (Some("obtest-car"), Some("PEUGOT")));
    assert!(!st.parts.is_empty());
}
