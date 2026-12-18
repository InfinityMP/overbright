use std::path::PathBuf;

use ob_assets::car::sample_unit;

use super::*;
use crate::import::{self, importable};

fn base() -> Vec<String> {
    ["PEUGOT", "TAXI", "350Z"].iter().map(|s| s.to_string()).collect()
}

/// A scratch `maps` folder with the mod `mine`, and a community car folder `<name>` made by the sample writer
/// (our own placeholder geometry, no art of anyone).
fn scratch(tag: &str, name: &str) -> (PathBuf, PathBuf, PathBuf) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("ob-studio-car-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let maps = root.join("maps");
    let m = maps.join("mine");
    std::fs::create_dir_all(&m).unwrap();
    let car = root.join("download").join(name);
    sample_unit::write(&car, name).unwrap();
    (maps, m, car)
}

fn importer() -> Car {
    Car::with_base(base())
}

fn texts(v: &[Verdict]) -> String {
    v.iter().map(|x| format!("{:?}: {}", x.level, x.text)).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_car_folder_is_read_checked_and_brought_in_unchanged() {
    let (_maps, m, car) = scratch("ok", "OBFIX");
    let c = importer();
    assert!(c.detect(&car) && c.detect(&car.join("GEOMETRY.BIN")) && c.detect(&car.join("textures.bin")));
    let v = c.verdicts(&car, &m);
    assert!(importable(&v), "{}", texts(&v));
    assert!(texts(&v).contains("2 models, 2 named OBFIX_"), "{}", texts(&v));
    assert!(texts(&v).contains("TEXTURES.BIN: 1 textures"), "{}", texts(&v));
    // Nothing is written before Import.
    assert!(!m.join("cars").exists());
    let written = c.import(&car.join("GEOMETRY.BIN"), &m).unwrap();
    let names: Vec<String> = written.iter().map(|p| p.display().to_string()).collect();
    assert_eq!(names, ["cars/OBFIX/GEOMETRY.BIN", "cars/OBFIX/TEXTURES.BIN", "cars/added.toml"]);
    for f in ["GEOMETRY.BIN", "TEXTURES.BIN"] {
        assert_eq!(std::fs::read(m.join("cars/OBFIX").join(f)).unwrap(), std::fs::read(car.join(f)).unwrap());
    }
    let added = cars::read(std::fs::read_to_string(m.join(cars::FILE)).ok().as_deref()).unwrap();
    assert_eq!(added.cars, [AddedCar { name: "OBFIX".into(), copy_of: DEFAULT_COPY.into(), pack: None, unlock: None, tables: Default::default() }]);
    // The second time: refused, and nothing it had is touched.
    let again = c.verdicts(&car, &m);
    assert!(!importable(&again), "{}", texts(&again));
    assert!(texts(&again).contains("already"));
    assert!(c.import(&car, &m).is_err());
}

#[test]
fn the_dialogs_entry_points_find_the_car_importer() {
    let (_maps, m, car) = scratch("entry", "OBFIX");
    let (name, v) = import::inspect(&car, &m);
    assert_eq!(name, Some("Car folder"));
    assert!(v.iter().all(|x| x.level != Level::Error) || texts(&v).contains("PEUGOT"), "{}", texts(&v));
    assert_eq!(import::inspect(&m.join("cars"), &m).0, None, "an empty folder is no car");
    let note = car.join("notes.txt");
    std::fs::write(&note, "x").unwrap();
    assert_eq!(import::inspect(&note, &m).0, None);
}

#[test]
fn a_note_picks_the_car_to_copy_and_a_missing_car_is_refused() {
    let (_maps, m, car) = scratch("note", "OBFIX");
    std::fs::write(car.join("car.toml"), "copy_of = \"taxi\"\n").unwrap();
    let c = importer();
    let v = c.verdicts(&car, &m);
    assert!(importable(&v), "{}", texts(&v));
    assert!(texts(&v).contains("Takes TAXI's record"));
    c.import(&car, &m).unwrap();
    assert!(std::fs::read_to_string(m.join(cars::FILE)).unwrap().contains("copy_of = \"TAXI\""));
    assert!(!m.join("cars/OBFIX/car.toml").exists(), "the note is not part of the unit");

    let (_maps, m, car) = scratch("note-bad", "OBFIX");
    std::fs::write(car.join("car.toml"), "copy_of = \"NOPE\"\n").unwrap();
    assert!(texts(&c.verdicts(&car, &m)).contains("There is no car NOPE"));
    std::fs::write(car.join("car.toml"), "copy_of = [").unwrap();
    assert!(!importable(&c.verdicts(&car, &m)));
}

#[test]
fn what_cannot_be_a_car_is_refused_and_writes_nothing() {
    let c = importer();
    // An original car's name.
    let (_maps, m, car) = scratch("orig", "TAXI");
    let v = c.verdicts(&car, &m);
    assert!(!importable(&v) && texts(&v).contains("a car the game has"), "{}", texts(&v));
    assert!(c.import(&car, &m).is_err());
    assert!(!m.join("cars").exists());
    // Models that do not carry the car's name.
    let (_maps, m, car) = scratch("prefix", "OBFIX");
    std::fs::write(car.join("GEOMETRY.BIN"), sample_unit::geometry("OTHER")).unwrap();
    let v = c.verdicts(&car, &m);
    assert!(!importable(&v) && texts(&v).contains("No model is named OBFIX_"), "{}", texts(&v));
    // Broken geometry, a missing texture file, a name the game cannot have.
    std::fs::write(car.join("GEOMETRY.BIN"), b"not a bundle").unwrap();
    assert!(!importable(&c.verdicts(&car, &m)));
    let (_maps, m, car) = scratch("tex", "OBFIX");
    std::fs::remove_file(car.join("TEXTURES.BIN")).unwrap();
    assert!(texts(&c.verdicts(&car, &m)).contains("TEXTURES.BIN is missing"));
    std::fs::write(car.join("TEXTURES.BIN"), b"").unwrap();
    let v = c.verdicts(&car, &m);
    assert!(importable(&v) && texts(&v).contains("TEXTURES.BIN is empty"), "{}", texts(&v));
    std::fs::write(car.join("TEXTURES.BIN"), b"junk").unwrap();
    assert!(!importable(&c.verdicts(&car, &m)));
    let (_maps, m, car) = scratch("name", "my car!");
    assert!(!importable(&c.verdicts(&car, &m)));
    assert!(!m.join("cars").exists());
}

#[test]
fn an_existing_declaration_is_kept_and_a_broken_one_stops_the_import() {
    let (_maps, m, car) = scratch("append", "OBFIX");
    std::fs::create_dir_all(m.join("cars")).unwrap();
    let before = "# mine\n[[added]]\nname = \"FIRST\"\ncopy_of = \"TAXI\"\n\n[[added.preset]]\nname = \"FIRST_P\"\ncopy_of = \"X\"\n";
    std::fs::write(m.join(cars::FILE), before).unwrap();
    let c = importer();
    c.import(&car, &m).unwrap();
    let after = std::fs::read_to_string(m.join(cars::FILE)).unwrap();
    assert!(after.starts_with(before), "what was there stays as it was");
    let list = cars::read(Some(&after)).unwrap();
    assert_eq!(list.cars.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["FIRST", "OBFIX"]);
    assert!(ob_assets::car::added::read_declarations(&after, "mine").unwrap().iter().any(|n| n.name == "OBFIX"));
    // A car the mod lists already.
    let (_maps, m, car) = scratch("listed", "OBFIX");
    std::fs::create_dir_all(m.join("cars")).unwrap();
    std::fs::write(m.join(cars::FILE), "[[added]]\nname = \"OBFIX\"\ncopy_of = \"TAXI\"\n").unwrap();
    assert!(texts(&c.verdicts(&car, &m)).contains("already one of this mod's cars"));
    // A declaration that does not read.
    std::fs::write(m.join(cars::FILE), "[[added]\n").unwrap();
    assert!(!importable(&c.verdicts(&car, &m)));
    assert!(c.import(&car, &m).is_err());
    assert!(!m.join("cars/OBFIX").exists());
}

#[test]
fn two_packs_adding_one_car_are_flagged_in_the_verdicts_and_in_the_checks() {
    let (maps, m, car) = scratch("clash", "OBFIX");
    // Another enabled pack adds OBFIX already; a pack that is off does not count.
    let other = maps.join("other-pack");
    std::fs::create_dir_all(other.join("cars")).unwrap();
    std::fs::write(other.join(cars::FILE), "[[added]]\nname = \"OBFIX\"\ncopy_of = \"TAXI\"\n").unwrap();
    let off = maps.join("off-pack");
    std::fs::create_dir_all(off.join("cars")).unwrap();
    std::fs::write(off.join(cars::FILE), "[[added]]\nname = \"OBFIX\"\ncopy_of = \"TAXI\"\n").unwrap();
    std::fs::write(maps.join("enabled.txt"), "other-pack\nmine\n").unwrap();
    let c = importer();
    let v = c.verdicts(&car, &m);
    let warned: Vec<&Verdict> = v
        .iter()
        .filter(|x| x.level == Level::Warning && x.text.contains("other-pack adds a car named OBFIX"))
        .collect();
    assert_eq!(warned.len(), 1, "{}", texts(&v));
    assert!(!texts(&v).contains("off-pack"));
    assert!(importable(&v), "a clash is a warning: the registry keeps one of the two");
    c.import(&car, &m).unwrap();
    // The Cars workspace's checks list, from the same registry stand-in the page uses.
    let mut reg = cars::StubRegistry::new(
        base(),
        cars::read(std::fs::read_to_string(m.join(cars::FILE)).ok().as_deref()).unwrap(),
    );
    reg.others = cars::others_of(&m);
    let all = cars::all_checks(&reg);
    assert_eq!(all.iter().filter(|k| k.text.contains("other-pack adds a car")).count(), 1, "said once: {all:?}");
    assert!(
        all.iter().any(|k| k.car == "OBFIX"
            && k.level == Level::Error
            && k.text.contains("other-pack adds a car with the same name")),
        "{all:?}"
    );
}

#[test]
fn an_imported_car_loads_in_the_game_as_an_added_car() {
    // The mounted added cars are process-wide, shared with every test that mounts packs (the career test in
    // `builds` mounts one): take the same lock they take, not a private one.
    let _g = ob_assets::mod_packs::test_lock();
    let (maps, m, car) = scratch("load", "OBFIX");
    importer().import(&car, &m).unwrap();
    // The mod is a pack: its folder is what the game mounts.
    let game = maps.parent().unwrap().join("game");
    std::fs::create_dir_all(&game).unwrap();
    assert!(ob_core::game_fs::added_names().is_empty());
    let mounted = ob_assets::mod_packs::added_cars::mount(&game, &[("mine".into(), m.clone())]);
    assert_eq!(mounted, ["OBFIX"]);
    let rel = "CARS/OBFIX/GEOMETRY.BIN";
    assert_eq!(ob_core::game_fs::read(&game, rel).unwrap(), sample_unit::geometry("OBFIX"));
    let unit = ob_assets::car::UnitFiles::load(&game, "OBFIX").unwrap();
    let names: Vec<&str> = unit.solids.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, sample_unit::solid_names("OBFIX"));
    assert_eq!(unit.textures.len(), 1);
    // The pack's declaration reads through the registry's own reader.
    let decl = ob_assets::car::added::read_declarations(&std::fs::read_to_string(m.join(cars::FILE)).unwrap(), "mine")
        .unwrap();
    assert_eq!((decl[0].name.as_str(), decl[0].copy_of.as_str()), ("OBFIX", DEFAULT_COPY));
    // Off again: nothing mounted, nothing read.
    ob_assets::mod_packs::added_cars::mount(&game, &[]);
    assert!(ob_core::game_fs::added_names().is_empty());
    assert!(ob_core::game_fs::read(&game, rel).is_err());
}

#[test]
fn a_folder_left_by_a_removed_car_is_taken_over_again() {
    let (_maps, m, car) = scratch("orphan", "OBFIX");
    let c = importer();
    c.import(&car, &m).unwrap();
    // The car is removed from the list; Studio keeps its files.
    std::fs::remove_file(m.join(cars::FILE)).unwrap();
    std::fs::write(m.join("cars/OBFIX/MINE.TXT"), "keep").unwrap();
    std::fs::write(m.join("cars/OBFIX/GEOMETRY.BIN"), "old").unwrap();
    let v = c.verdicts(&car, &m);
    assert!(importable(&v), "{}", texts(&v));
    assert!(texts(&v).contains("left from a car that was removed"), "{}", texts(&v));
    c.import(&car, &m).unwrap();
    assert_eq!(std::fs::read(m.join("cars/OBFIX/GEOMETRY.BIN")).unwrap(), std::fs::read(car.join("GEOMETRY.BIN")).unwrap());
    assert_eq!(std::fs::read(m.join("cars/OBFIX/MINE.TXT")).unwrap(), b"keep", "files the import does not write stay");
    // Listed again: a third import is refused as before.
    assert!(!importable(&c.verdicts(&car, &m)));
    assert!(c.import(&car, &m).is_err());
}
