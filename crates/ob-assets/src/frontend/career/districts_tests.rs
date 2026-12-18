use super::*;
use crate::frontend::career::triggers::neighbourhood_hash;
use crate::mod_packs;

struct Pack(std::path::PathBuf);

impl Pack {
    /// A test mod whose `records/district.toml` holds `entries` (`record`, `field`, `value`).
    fn with(tag: &str, entries: &[(&str, &str, &str)]) -> Pack {
        let dir = std::env::temp_dir().join(format!("ob-districts-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("records")).unwrap();
        let mut text = String::from("schema = \"ob.record-overlay/1.0\"\nkind = \"district\"\n");
        for (r, f, v) in entries {
            text += &format!("[[set]]\nrecord = \"{r}\"\nfield = \"{f}\"\nvalue = {v}\n");
        }
        std::fs::write(dir.join("records/district.toml"), text).unwrap();
        mod_packs::set_test_mod(Some(("districts".into(), dir.clone())));
        crate::car::reload_overlays();
        Pack(dir)
    }
}

impl Drop for Pack {
    fn drop(&mut self) {
        mod_packs::set_test_mod(None);
        crate::car::reload_overlays();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn zone(name: &str, corners: &[(f32, f32)]) -> Trigger {
    let mut t = Trigger {
        name: if name.is_empty() { 0 } else { bin_hash(name) },
        position: glam::Vec3::ZERO,
        gps: glam::Vec3::ZERO,
        min: Vec2::ZERO,
        max: Vec2::new(10.0, 10.0),
        polygon: Default::default(),
        points: corners.len() as u8,
    };
    for (i, (x, y)) in corners.iter().enumerate() {
        t.polygon[i] = Vec2::new(*x, *y);
    }
    t
}

#[test]
fn the_overlays_names_are_the_games_and_tell_records_apart() {
    let z = [zone("AIRPORT", &[]), zone("", &[]), zone("AIRPORT", &[]), zone("SOMETHING", &[]), zone("", &[])];
    let h = bin_hash("SOMETHING");
    assert_eq!(names(&z), ["AIRPORT", "UNNAMED", "AIRPORT#2", &format!("ZONE_{h:08X}"), "UNNAMED#2"]);
    assert!(names(&z).iter().all(|n| n.len() < SIZE - NAME_AT));
    // The word list is the game's table.
    let table = crate::frontend::career::triggers::NEIGHBOURHOODS.map(|n| n.0);
    assert_eq!(&NAMES[1..], &table[..]);
}

#[test]
fn an_edited_outline_takes_a_new_box_and_a_box_alone_becomes_corners() {
    let t = zone("AIRPORT", &[]);
    let before = original_record(&t, "AIRPORT");
    assert_eq!(corners_of(&before).len(), 4, "the box's corners");
    // Nothing changed: the trigger keeps its box and stays without a polygon.
    assert_eq!(format!("{:?}", edited(&t, &before, &before)), format!("{t:?}"));
    let mut after = before.clone();
    rec::write(rec::field(rec::DISTRICT, "p.2.x").unwrap(), &mut after, 40.0);
    let e = edited(&t, &before, &after);
    assert_eq!((e.points, e.min, e.max, e.name), (4, Vec2::ZERO, Vec2::new(40.0, 10.0), t.name));
    assert!(e.contains(Vec2::new(25.0, 8.0)) && !t.contains(Vec2::new(25.0, 8.0)));
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_pack_changes_the_districts_it_names_and_nothing_else() {
    let _l = mod_packs::test_lock();
    crate::car::reload_overlays();
    let root = crate::testkit::game_root();
    let whole = |r: &RouteTriggers| {
        let rest = (r.iter().collect::<Vec<_>>(), r.tips().collect::<Vec<_>>(), r.banks().collect::<Vec<_>>());
        (format!("{:?}", r.zones()), format!("{rest:?}"))
    };
    let native = RouteTriggers::load(&root);
    let own = originals(&root);
    assert_eq!(own.len(), 13);
    assert_eq!(format!("{:?}", own.iter().map(|o| o.1).collect::<Vec<_>>()), whole(&native).0, "no pack: the file's");
    // The built record gives the trigger back.
    for (name, t) in &own {
        let r = original_record(t, name);
        assert_eq!((rec::record_name(rec::DISTRICT, &r), corners_of(&r)), (name.clone(), outline(t)));
        let (lo, hi) =
            (t.polygon[..usize::from(t.points)].iter()).fold((t.max, t.min), |(a, b), p| (a.min(*p), b.max(*p)));
        assert_eq!((lo, hi), (t.min, t.max), "{name}: the box is the corners'");
    }
    let airport = own.iter().position(|o| o.0 == "AIRPORT").unwrap();
    let far = Vec2::new(9000.0, 9000.0);
    assert_eq!(native.zone_at(far), None);
    {
        // A triangle far outside the city, and the Airport's name on the unnamed district.
        let _p = Pack::with(
            "edit",
            &[
                ("AIRPORT", "points", "3"),
                ("AIRPORT", "p.0.x", "8900.0"),
                ("AIRPORT", "p.0.y", "8900.0"),
                ("AIRPORT", "p.1.x", "9200.0"),
                ("AIRPORT", "p.1.y", "8900.0"),
                ("AIRPORT", "p.2.x", "8900.0"),
                ("AIRPORT", "p.2.y", "9200.0"),
                ("UNNAMED", "name", "\"HOTELS\""),
                ("GONE", "name", "\"HOTELS\""),
            ],
        );
        let r = RouteTriggers::load(&root);
        assert_eq!(r.zone_at(far), Some(airport));
        assert_eq!(r.zone_name(airport), bin_hash("AIRPORT"));
        let unnamed = own.iter().position(|o| o.0 == UNNAMED).unwrap();
        assert_eq!(neighbourhood_hash(native.zone_name(unnamed)), 0);
        assert_eq!(neighbourhood_hash(r.zone_name(unnamed)), bin_hash("NEIGHBOURHOOD_HOTELS"));
        assert_eq!(whole(&r).1, whole(&native).1, "the places, tips and pickups are not touched");
        for (i, (a, b)) in r.zones().iter().zip(native.zones()).enumerate() {
            assert!(i == airport || i == unnamed || format!("{a:?}") == format!("{b:?}"), "district {i} changed");
        }
    }
    assert_eq!(whole(&RouteTriggers::load(&root)), whole(&native), "the pack gone: the game's own districts");
}
