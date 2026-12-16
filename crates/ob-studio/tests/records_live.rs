//! The record kinds on the real game: every record of the game's files reads back as the values the game itself
//! uses, and the record names are unique, so an overlay names exactly one record (needs the player's game files).

use ob_asset_format::records as rec;

mod testkit {
    #![allow(dead_code)]
    ob_testkit::bind!();
}

fn field(kind: &str, key: &str) -> &'static rec::Field {
    rec::field(kind, key).unwrap_or_else(|| panic!("{kind} {key}"))
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_record_kinds_read_back_as_the_games_own_values() {
    let root = testkit::game_root();
    for kind in ob_studio::records::KINDS {
        let records = ob_studio::records::originals(&root, kind).unwrap();
        assert!(!records.is_empty(), "{kind}");
        let mut names: Vec<String> = records.iter().map(|r| rec::record_name(kind, r)).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n, "{kind}: two records share a name");
        // With no overlay the rows hold the original's values and nothing else.
        let rows = ob_studio::records::rows(&records, &rec::File::new(kind), &rec::Stack::new());
        assert_eq!(rows.len(), n);
        assert!(rows.iter().all(|r| r.values.iter().all(|v| v.yours.is_none() && v.game == v.original)), "{kind}");
    }
    let globalb = std::fs::read(root.join("GLOBAL/GLOBALB.BUN")).unwrap();
    // Cars: the mass the physics reads (no part fitted) is the record's field.
    let cars = ob_studio::records::originals(&root, rec::CAR).unwrap();
    let types = ob_assets::car::parse_car_types(&globalb).unwrap();
    assert_eq!(types.len(), cars.len());
    let stock = ob_assets::car::car_type_records(&globalb).unwrap();
    for (r, (name, s)) in cars.iter().zip(&stock) {
        assert_eq!((&rec::record_name(rec::CAR, r), r), (name, s), "the records as the game reads them");
    }
    // Parts: the prices and gains the shops use.
    let parts = ob_studio::records::originals(&root, rec::PART).unwrap();
    let body: Vec<u8> = parts.concat();
    let packages = ob_assets::performance::parse(&body);
    assert_eq!(packages.len(), parts.len());
    for (r, p) in parts.iter().zip(&packages) {
        for (k, part) in p.parts.iter().enumerate() {
            assert_eq!(rec::read(field(rec::PART, &format!("part.{k}.price")), r), f64::from(part.price));
            for (g, gain) in part.gains.iter().enumerate() {
                assert_eq!(rec::read(field(rec::PART, &format!("part.{k}.gain.{g}")), r), f64::from(*gain));
            }
        }
    }
    // Preset rides: the level and the parts the front end fits.
    let presets = ob_studio::records::originals(&root, rec::PRESET).unwrap();
    let parsed = ob_assets::car::parse_presets(&globalb);
    assert_eq!(parsed.len(), presets.len());
    for (r, p) in presets.iter().zip(&parsed) {
        assert_eq!(rec::record_name(rec::PRESET, r), p.name);
        assert_eq!(rec::read(field(rec::PRESET, "perf_level"), r), f64::from(p.perf_level));
        assert_eq!(rec::read(field(rec::PRESET, "slot.3"), r), f64::from(p.parts[3]));
        assert_eq!(rec::read(field(rec::PRESET, "perf.5"), r), f64::from(p.perf_parts[5] as i8));
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_magazines_read_the_same_with_no_overlay() {
    use ob_formats::formats::magazines::{Magazines, Showcase};
    let root = testkit::game_root();
    let (a, b) = (ob_assets::magazines::load(&root), Magazines::load(&root));
    assert!(a.is_some());
    assert_eq!(format!("{a:?}"), format!("{b:?}"));
    let (a, b) = (ob_assets::magazines::load_showcase(&root), Showcase::load(&root));
    assert!(a.is_some());
    assert_eq!(format!("{a:?}"), format!("{b:?}"));
    // Each magazine kind has the slots the files' headers count.
    for (kind, n) in [("magazine-camera", 37), ("magazine-envmap", 3), ("magazine-setup", 16), ("showcase-camera", 42), ("showcase-light", 1), ("showcase-setup", 14)] {
        assert_eq!(ob_studio::records::originals(&root, kind).unwrap().len(), n, "{kind}");
    }
}
