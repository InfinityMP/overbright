use super::*;

#[test]
fn globs_match_and_meet() {
    assert!(glob("cars-*", "cars-PEUGOT", false));
    assert!(!glob("cars-*", "cars", false));
    assert!(glob("TRACKS/*/Paths*.bin", "tracks/ROUTESL4RA/paths4001.BIN", true));
    assert!(!glob("cars-*", "CARS-X", false));
    assert!(glob_meet(b"world-*", b"world-l4ra"));
    assert!(glob_meet(b"a*c", b"*bc"));
    assert!(!glob_meet(b"cars-*", b"world-*"));
    assert!(!glob_meet(b"x*y", b"x*z"));
}

#[test]
fn scopes_overlap_by_unit_file_and_chunk() {
    let a = Scope::new(&["world-*"]).files(&["TRACKS/*.BUN"]).chunks(Chunks::Ids(&[1, 2]));
    let b = Scope::new(&["world-*"]).files(&["TRACKS/*.BUN"]).chunks(Chunks::Ids(&[3]));
    assert!(!overlap(&a, &b), "other chunks");
    assert!(overlap(&a, &b.chunks(Chunks::Ids(&[2, 3]))));
    assert!(!overlap(&a, &b.files(&["TRACKS/ROUTES*/*.bin"]).chunks(Chunks::All)), "other files");
    assert!(!overlap(&a, &b.chunks(Chunks::All).units_except(&[]).files(&["CARS/*"])));
    assert!(!overlap(&a, &Scope::new(&["cars-*"]).files(&["TRACKS/*.BUN"]).chunks(Chunks::All)), "other units");
    assert!(overlap(&a, &Scope::new(&["world-L4RA"]).chunks(Chunks::Whole)), "a whole-file kind meets everyone");
    // An exception that names a unit takes it out of the other's patterns.
    let cars = Scope::new(&["cars-*"]).units_except(&["cars-common"]);
    assert!(!overlap(&cars, &Scope::new(&["cars-common"])));
    assert!(overlap(&cars, &Scope::new(&["cars-BMW"])));
}

#[test]
fn chunk_ids_are_read_from_node_paths() {
    assert_eq!(chunk_id("0x80034147/0x0003414A"), Some(0x3414A));
    assert_eq!(chunk_id("0x0003414A#2"), Some(0x3414A));
    assert_eq!(chunk_id("file"), None);
}
