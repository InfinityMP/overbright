//! The add-on parts' rules on a made-up part database (no game data).

use super::*;

const SLOT: u8 = 9;

fn part(hash: u32, kind: u8, level: u8, group: u8) -> Part {
    Part { hash, slot: kind, kind: 0, level, group, flag: 1, name: 0, attributes: 0xFFFF, model: 0xFFFF }
}

/// PEUGOT and FOCUS with two parts each for slot 9 (own group), a shared group with one part, and a model.
fn db() -> PartDb {
    let kind = SLOT_TYPES[SLOT as usize];
    let mut db = PartDb::default();
    db.groups = vec![bin_hash("PEUGOT"), bin_hash("FOCUS"), 0x0377_653B];
    db.parts = vec![part(0xA1, kind, 0, 0), part(0xA2, kind, 1, 0), part(0xB1, kind, 0, 1), part(0xC1, kind, 1, 2)];
    db.slot_groups = vec![[0xFFFF_FFFF, 0x0377_653B]; SLOTS];
    db.strings = b"STOCK\0\0\0".to_vec();
    db.models.push(ob_formats::formats::part_data::Model {
        named: false,
        middle: 0xFFFF,
        names: [[0xDEAD, 0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF], [0xFFFF_FFFF; 4]],
    });
    db.parts[1].model = 0;
    db
}

fn decl(source: &str, car: &str, name: &str, copy_of: u32) -> NewPart {
    NewPart {
        source: source.into(),
        car: car.into(),
        slot: SLOT,
        name: name.into(),
        copy_of,
        level: None,
        solids: None,
    }
}

fn walk(db: &PartDb, car: &str) -> Vec<u32> {
    db.slot_parts(car, SLOT as usize).iter().map(|p| p.hash).collect()
}

#[test]
fn a_declaration_file_reads() {
    let t = "[[part]]\ncar = \"PEUGOT\"\nslot = 0x09\nname = \"OB WING\"\ncopy_of = \"0xA2\"\nlevel = 2\nsolids = [\"OB_WING_A\"]\n\n\
             [[part]]\ncar = \"*\"\nslot = 9\nname = \"OB LIP\"\ncopy_of = \"SOME_PART\"\n";
    let d = read_declarations(t, "pk").unwrap();
    assert_eq!(d.len(), 2);
    assert_eq!((d[0].car.as_str(), d[0].slot, d[0].copy_of, d[0].level), ("PEUGOT", 9, 0xA2, Some(2)));
    assert_eq!(d[0].solids, Some(vec!["OB_WING_A".to_string()]));
    assert_eq!(d[1].copy_of, bin_hash("SOME_PART"), "a name is hashed");
    assert_eq!(d[1].car_hash(), 0);
    assert_eq!(d[0].hash(), part_hash("pk", "OB WING"));
    assert_ne!(d[0].hash(), part_hash("other", "OB WING"), "the pack is part of the hash");
    assert!(
        read_declarations("[[part]]\ncar = \"A\"\nslot = 300\nname = \"X\"\ncopy_of = \"1\"\n", "pk")
            .unwrap_err()
            .contains("slot 300")
    );
    assert!(read_declarations("[[part]]\nslot = 1\n", "pk").is_err());
    assert!(read_declarations("[[part\n", "pk").is_err());
    assert_eq!(read_declarations("", "pk").unwrap(), vec![]);
}

#[test]
fn an_added_part_sits_last_in_its_cars_walk_and_no_other_walk_moves() {
    let mut d = db();
    let before: Vec<Vec<u32>> = ["PEUGOT", "FOCUS"].iter().map(|c| walk(&d, c)).collect();
    assert_eq!(before[0], vec![0xA1, 0xA2, 0xC1]);
    let r = apply(&mut d, &[decl("pk", "PEUGOT", "OB WING", 0xA2)]);
    assert_eq!((r.parts.len(), r.refused.len()), (1, 0), "{:?}", r.refused);
    let added = r.parts[0].hash;
    // The original parts keep their places (their owned bits); the new one is last, in PEUGOT's walk only.
    assert_eq!(walk(&d, "PEUGOT"), vec![0xA1, 0xA2, 0xC1, added]);
    assert_eq!(walk(&d, "FOCUS"), before[1]);
    let hashes = |v: Vec<&Part>| v.iter().map(|p| p.hash).collect::<Vec<_>>();
    assert_eq!(
        hashes(d.slot_parts("PEUGOT", SLOT as usize)),
        hashes(d.slot_parts_scan("PEUGOT", SLOT as usize)),
        "the indexed walk is the scan"
    );
    // Found by hash and in the order walk, with its name, level and model of hashes (the source's solids).
    let p = d.find("PEUGOT", SLOT as usize, Some(added), None).unwrap();
    assert_eq!(p.level, 1);
    assert_eq!(d.string(p.name as u32).as_deref(), Some("OB WING"));
    assert_eq!(d.solids(p, "PEUGOT"), vec![vec![0xDEAD]]);
    assert!(d.find("FOCUS", SLOT as usize, Some(added), None).is_none());
    assert_eq!(d.find_after("PEUGOT", SLOT as usize, Some(&d.parts[3])).map(|p| p.hash), Some(added));
    assert_eq!(d.stock("PEUGOT", SLOT as usize).map(|p| p.hash), Some(0xA1), "the stock part is the same");
    // Its group is after the last.
    assert_eq!(d.groups.len(), 4);
    assert_eq!(d.groups[3], decl("pk", "PEUGOT", "x", 0).group());
}

#[test]
fn a_part_for_every_car_is_in_every_walk_and_a_second_pack_comes_after() {
    let mut d = db();
    let r = apply(&mut d, &[decl("one", "*", "ALL", 0xC1), decl("two", "FOCUS", "ONLY FOCUS", 0xC1)]);
    assert_eq!(r.parts.len(), 2);
    let (all, focus) = (r.parts[0].hash, r.parts[1].hash);
    assert_eq!(walk(&d, "PEUGOT"), vec![0xA1, 0xA2, 0xC1, all]);
    assert_eq!(walk(&d, "FOCUS"), vec![0xB1, 0xC1, all, focus]);
}

#[test]
fn what_cannot_be_added_is_left_out_with_a_reason() {
    let mut d = db();
    let mut level0 = decl("pk", "PEUGOT", "L0", 0xA1);
    level0.level = None; // the source is stock (level 0)
    let mut long = decl("pk", "PEUGOT", &"X".repeat(NAME_MAX + 1), 0xA2);
    long.name = "X".repeat(NAME_MAX + 1);
    let mut solids = decl("pk", "PEUGOT", "OWN", 0xA2);
    solids.solids = Some(vec![]);
    let r = apply(
        &mut d,
        &[
            level0,
            long,
            decl("pk", "NOCAR", "NC", 0xA2),
            decl("pk", "PEUGOT", "NOSRC", 0x1234),
            solids,
            decl("pk", "PEUGOT", "OK", 0xA2),
            decl("pk", "PEUGOT", "OK", 0xA2),
        ],
    );
    let why: Vec<(&str, &str)> = r.refused.iter().map(|x| (x.name.as_str(), x.why.as_str())).collect();
    assert_eq!(r.parts.len(), 1, "{why:?}");
    assert_eq!(r.parts[0].name, "OK");
    assert!(why.iter().any(|(n, w)| *n == "L0" && w.contains("level 0")), "{why:?}");
    assert!(why.iter().any(|(_, w)| w.contains("plain characters")));
    assert!(why.iter().any(|(n, w)| *n == "NC" && w.contains("no car NOCAR")));
    assert!(why.iter().any(|(n, w)| *n == "NOSRC" && w.contains("to copy")));
    assert!(why.iter().any(|(n, w)| *n == "OWN" && w.contains("empty")));
    assert!(why.iter().any(|(n, w)| *n == "OK" && w.contains("twice")));
    // A part of the game's hash is refused.
    let mut d = db();
    d.parts.push(part(part_hash("pk", "TAKEN"), SLOT_TYPES[SLOT as usize], 1, 2));
    let r = apply(&mut d, &[decl("pk", "PEUGOT", "TAKEN", 0xA2)]);
    assert!(r.parts.is_empty() && r.refused[0].why.contains("a part the game has"));
}

#[test]
fn solids_by_name_make_a_model_of_hashes() {
    let mut d = db();
    let mut p = decl("pk", "PEUGOT", "OWN", 0xA2);
    p.solids = Some(vec!["OBTEST_WING_A".into(), "OBTEST_WING_B".into()]);
    p.level = Some(3);
    let r = apply(&mut d, &[p]);
    let part = d.find("PEUGOT", SLOT as usize, Some(r.parts[0].hash), None).unwrap();
    assert_eq!(part.level, 3);
    assert_eq!(d.solids(part, "PEUGOT"), vec![vec![bin_hash("OBTEST_WING_A"), bin_hash("OBTEST_WING_B")]]);
    assert_eq!(r.parts[0].solids, vec![bin_hash("OBTEST_WING_A"), bin_hash("OBTEST_WING_B")]);
}

#[test]
fn the_sidecar_text_round_trips_and_keeps_parts_of_a_pack_that_is_off() {
    let e = |at: &str, car: &str, installed: &[(u8, u32)], owned: &[(u8, u32)]| Entry {
        at: at.into(),
        car: car.into(),
        installed: installed.iter().copied().collect(),
        owned: owned.iter().copied().collect(),
    };
    let entries = vec![
        e("career:0", "PEUGOT", &[(9, 111)], &[(9, 111), (9, 222)]),
        e("mycar:0000002a", "FOCUS", &[(7, 333)], &[]),
        e("career:1", "X", &[], &[]),
    ];
    let text = entries_text(&entries);
    assert!(!text.contains("career:1"), "an empty entry is not written");
    assert_eq!(parse_entries(&text), entries[..2].to_vec());
    assert_eq!(parse_entries(&format!("format = 1\n{text}")), entries[..2].to_vec(), "after the sidecar's own tables");
    assert_eq!(entries_text(&[]), "");
    assert_eq!(parse_entries("not toml ["), vec![]);
    // A save while no pack declares 111 and 222 keeps them for the car still in its place, and drops the rest.
    let none = declared_in(&[]);
    let place = |at: &str, car: &str| (at.to_string(), car.to_string());
    let places = [place("career:0", "PEUGOT"), place("mycar:0000002a", "FOCUS"), place("career:1", "X")];
    let kept = merged(&entries, vec![e("career:0", "PEUGOT", &[], &[])], &none, &places);
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0].installed.get(&9), Some(&111));
    assert_eq!(kept[0].owned.len(), 2);
    assert_eq!(kept[1].at, "mycar:0000002a");
}

/// The parts kept for a car whose pack is off go with the car: a save after the car was sold (its place empty, or
/// another car there) drops them, so the same car type bought again in that place starts without them.
#[test]
fn kept_parts_of_a_sold_car_do_not_come_back_with_a_new_one() {
    let e = |at: &str, car: &str, installed: &[(u8, u32)], owned: &[(u8, u32)]| Entry {
        at: at.into(),
        car: car.into(),
        installed: installed.iter().copied().collect(),
        owned: owned.iter().copied().collect(),
    };
    let none = declared_in(&[]);
    let place = |at: &str, car: &str| (at.to_string(), car.to_string());
    let old = vec![e("career:2", "PEUGOT", &[(9, 111)], &[(9, 111)]), e("mycar:00000007", "FOCUS", &[(7, 333)], &[])];
    // Both still in their places: kept.
    let all = [place("career:2", "PEUGOT"), place("mycar:00000007", "FOCUS")];
    assert_eq!(merged(&old, Vec::new(), &none, &all), old);
    // The 206 sold (its slot empty) and the My Cars record holding another car: nothing kept.
    assert!(merged(&old, Vec::new(), &none, &[place("mycar:00000007", "RX8")]).is_empty());
    // Saved once without it: the sidecar no longer has the parts, so the 206 bought again there has none.
    let after_sale = entries_text(&merged(&old, Vec::new(), &none, &[]));
    let rebought = merged(&parse_entries(&after_sale), Vec::new(), &none, &[place("career:2", "PEUGOT")]);
    assert!(rebought.is_empty(), "{rebought:?}");
}
