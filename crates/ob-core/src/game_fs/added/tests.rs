//! A fake game folder and a fake pack folder made by the test (no game data).

use super::super::{find_in, identity, is_dir, is_file, list, open_file, path, read, read_file};
use super::*;

/// The added units are process-wide: these tests take turns.
static SERIAL: Mutex<()> = Mutex::new(());

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        unmount_added();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A game folder with one original car (`CARS/PEUGOT`) and the shared pack, and a pack folder with the units
/// `OBTEST` (geometry, an empty texture pack, a sub-folder that is no part of it), `PEUGOT` (a base name) and
/// `HALF` (no texture pack).
fn setup() -> (Dir, PathBuf, PathBuf) {
    let d = std::env::temp_dir().join(format!("nfsu2-added-{}", crate::unique_tag()));
    let game = d.join("game");
    let pack = d.join("pack/cars");
    for (f, b) in [
        ("game/CARS/PEUGOT/GEOMETRY.BIN", &b"original peugot"[..]),
        ("game/CARS/TEXTURES.BIN", b"shared"),
        ("pack/cars/OBTEST/GEOMETRY.BIN", b"added geometry"),
        ("pack/cars/OBTEST/Textures.bin", b""),
        ("pack/cars/OBTEST/deeper/GEOMETRY.BIN", b"not part of the unit"),
        ("pack/cars/PEUGOT/GEOMETRY.BIN", b"a pack's peugot"),
        ("pack/cars/PEUGOT/TEXTURES.BIN", b""),
        ("pack/cars/HALF/GEOMETRY.BIN", b"half"),
    ] {
        let p = d.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b).unwrap();
    }
    (Dir(d), game, pack)
}

fn unit(pack: &Path, name: &str) -> AddedUnit {
    AddedUnit { name: name.into(), pack: "test-pack".into(), dir: pack.join(name) }
}

#[test]
fn an_added_unit_is_read_where_the_original_reads_a_car() {
    let _s = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    let (_d, game, pack) = setup();
    let refused = mount_added(&game, vec![unit(&pack, "OBTEST")], &["PEUGOT".into()]);
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(added_names(), ["OBTEST"]);
    // By relative name, by path (the car load's `path(car_dir, …)`), case-blind, mapped and streamed.
    assert_eq!(read(&game, "CARS/OBTEST/GEOMETRY.BIN").unwrap(), b"added geometry");
    assert_eq!(read(&game, "cars\\obtest\\geometry.bin").unwrap(), b"added geometry");
    let car_dir = path(&game, "CARS/OBTEST");
    let geometry = path(&car_dir, "GEOMETRY.BIN");
    assert_eq!(&*open_file(&geometry).unwrap(), b"added geometry");
    assert_eq!(read_file(&geometry).unwrap(), b"added geometry");
    assert_eq!(&*crate::cache::SourceBytes::open(&geometry).unwrap(), b"added geometry");
    // A zero-length texture pack is there and empty (as the original's traffic cars have it).
    assert!(read(&game, "CARS/OBTEST/TEXTURES.BIN").unwrap().is_empty());
    // What the unit does not have is "no such file", never the game folder's.
    assert!(read(&game, "CARS/OBTEST/VINYLS.BIN").is_err());
    assert!(read(&game, "CARS/OBTEST/deeper/GEOMETRY.BIN").is_err());
    assert!(is_dir(&game, "CARS/OBTEST") && is_file(&game, "CARS/OBTEST/GEOMETRY.BIN"));
    assert!(!is_file(&game, "CARS/OBTEST/VINYLS.BIN"));
    assert_eq!(list(&game, "CARS/OBTEST").unwrap(), ["GEOMETRY.BIN", "TEXTURES.BIN"]);
    assert_eq!(find_in(&game, "CARS/OBTEST", "geometry.bin"), Some(geometry.clone()));
    // The cache keys the file by its own bytes.
    let (len, _) = identity(&geometry).expect("an added file has an identity");
    assert_eq!(len, 14);
    // The original's files are the folder's, unchanged.
    assert_eq!(read(&game, "CARS/PEUGOT/GEOMETRY.BIN").unwrap(), b"original peugot");
    assert_eq!(read(&game, "CARS/TEXTURES.BIN").unwrap(), b"shared");
    assert!(identity(&path(&game, "CARS/PEUGOT/GEOMETRY.BIN")).is_none());
    // Another game folder is not answered.
    let other = game.with_file_name("elsewhere");
    assert!(read(&other, "CARS/OBTEST/GEOMETRY.BIN").is_err());
    // Taken down: nothing is answered any more.
    unmount_added();
    assert!(added_names().is_empty());
    assert!(read(&game, "CARS/OBTEST/GEOMETRY.BIN").is_err());
    assert!(!is_dir(&game, "CARS/OBTEST"));
}

#[test]
fn base_names_and_paths_are_refused() {
    let _s = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    let (_d, game, pack) = setup();
    let units = vec![
        unit(&pack, "PEUGOT"),
        unit(&pack, "HALF"),
        AddedUnit { name: "obtest".into(), ..unit(&pack, "OBTEST") },
        AddedUnit { name: "CIVIC".into(), ..unit(&pack, "OBTEST") },
        AddedUnit { name: "TEXTURES.BIN".into(), ..unit(&pack, "OBTEST") },
        unit(&pack, "OBTEST"),
        AddedUnit { pack: "weaker".into(), ..unit(&pack, "OBTEST") },
    ];
    // CIVIC: a base car type with no folder in this install (as the European one).
    let refused = mount_added(&game, units, &["PEUGOT".into(), "CIVIC".into()]);
    let why: Vec<(&str, &str)> = refused.iter().map(|r| (r.name.as_str(), r.why.as_str())).collect();
    assert_eq!(why.len(), 6, "{why:?}");
    assert!(why[0].1.contains("original car type"), "{why:?}");
    assert!(why[1].1.contains("no TEXTURES.BIN"), "{why:?}");
    assert!(why[2].1.contains("not a car type name"), "{why:?}");
    assert!(why[3].1.contains("original car type"), "{why:?}");
    assert!(why[4].1.contains("not a car type name"), "{why:?}");
    assert_eq!(refused[5].pack, "weaker");
    assert!(why[5].1.contains("stronger"), "{why:?}");
    assert_eq!(added_names(), ["OBTEST"]);
    // A folder the game has is refused even when no base type names it.
    let refused = mount_added(&game, vec![unit(&pack, "PEUGOT")], &[]);
    assert!(refused[0].why.contains("game already has CARS/PEUGOT"), "{refused:?}");
    assert!(added_names().is_empty(), "a refused mount leaves nothing mounted");
    assert_eq!(read(&game, "CARS/PEUGOT/GEOMETRY.BIN").unwrap(), b"original peugot");
}

#[test]
fn names() {
    assert!(valid_name("OBTEST") && valid_name("A_1") && valid_name(&"X".repeat(NAME_MAX)));
    for bad in ["", "obtest", "OB TEST", "OB-TEST", "../X", "A/B", "É"] {
        assert!(!valid_name(bad), "{bad}");
    }
    assert!(!valid_name(&"X".repeat(NAME_MAX + 1)));
}
