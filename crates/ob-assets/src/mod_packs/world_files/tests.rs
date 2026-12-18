use super::*;
use ob_testkit::Scratch;

fn put(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

const FOG: &str = "schema = \"ob.horizon/1.0\"\n[[source]]\nindex = 1\ncolour = [0.0, 0.0, 255.0]\n";

fn world() -> World {
    let s = |index| HorizonSource { index, colour: [9.0; 3], position: glam::Vec3::ZERO, full: 2.0, start: 1.0 };
    let mut w = World::default();
    w.horizon_fog = vec![s(0), s(1)];
    w.retake_loaded();
    w
}

/// The layers stack in order over the region as loaded, a reload of the track keeps them, and a file that goes takes
/// its change with it.
#[test]
fn packs_stack_over_the_region_as_it_was_loaded() {
    let sc = Scratch::new("world-files");
    let (a, b) = (sc.path().join("a"), sc.path().join("b"));
    let roots = [("a".to_string(), a.clone()), ("b".to_string(), b.clone())];
    let mut w = world();
    assert!(!apply_from(&mut w, "L4RA", &roots), "no file: nothing is touched");
    assert!(w.files_original.is_none());
    put(&a, "world/L4RA/horizon.toml", FOG);
    put(&b, "world/L4RA/horizon.toml", "schema = \"ob.horizon/1.0\"\n[[source]]\nindex = 1\nfull_m = 5.0\n");
    assert!(!apply_from(&mut w, "L4RB", &roots), "another region's files");
    assert!(apply_from(&mut w, "L4RA", &roots));
    let blue = |w: &World| (w.horizon_fog[0].colour, w.horizon_fog[1].colour, w.horizon_fog[1].full);
    assert_eq!(blue(&w), ([9.0; 3], [0.0, 0.0, 255.0], 5.0));
    assert!(!apply_from(&mut w, "L4RA", &roots), "the same files again change nothing");
    w.horizon_fog.clear();
    assert!(w.reset_to_loaded(false));
    assert_eq!(blue(&w), ([9.0; 3], [0.0, 0.0, 255.0], 5.0));
    // The first pack's file goes; the second's stays. Then a file that does not read: as if it were not there.
    put(&a, "world/L4RA/horizon.toml", "not toml at all [");
    assert!(apply_from(&mut w, "L4RA", &roots));
    assert_eq!(blue(&w), ([9.0; 3], [9.0; 3], 5.0));
    assert!(apply_from(&mut w, "L4RA", &[]));
    assert_eq!(blue(&w), ([9.0; 3], [9.0; 3], 2.0));
}

#[test]
fn an_export_carries_the_files_that_read_and_looks_stay_out_of_the_run_hash() {
    let sc = Scratch::new("world-files-carry");
    let d = sc.path().to_path_buf();
    put(&d, "world/L4RA/horizon.toml", FOG);
    put(&d, "world/L4RA/emitters.toml", "schema = \"ob.horizon/1.0\"\n");
    put(&d, "world/horizon.toml", FOG);
    put(&d, "world/L4RA/notes.toml", FOG);
    let carried: Vec<String> = crate::mod_packs::pack_carry::world_files(&d).into_iter().map(|f| f.0).collect();
    assert_eq!(carried, ["world/L4RA/horizon.toml"]);
    assert!(refused("world/L4RA/emitters.toml", b"schema = \"ob.horizon/1.0\"\n").unwrap().starts_with("world/L4RA/emitters.toml: "));
    let roots = [("p".to_string(), d.clone())];
    std::fs::remove_file(d.join("world/L4RA/notes.toml")).unwrap();
    assert_eq!(crate::mod_packs::gameplay::roots_hash(&roots), 0, "fog and effects are looks");
    put(&d, "world/L4RA/visibility.toml", "schema = \"ob.visibility/1.0\"\n");
    assert_ne!(crate::mod_packs::gameplay::roots_hash(&roots), 0, "the outlines decide which ground a car stands on");
}
