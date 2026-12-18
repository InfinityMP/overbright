//! The registry's rules on made-up records (no game data): slots, records, clashes, refusals, presets, part groups.

use super::*;

fn record(name: &str, index: u32, fill: u8) -> Vec<u8> {
    let mut r = vec![fill; CAR_TYPE_SIZE];
    put_name(&mut r, 0, name);
    put_name(&mut r, 0x20, name);
    put_name(&mut r, 0x40, &format!("CARS\\{name}\\GEOMETRY.BIN"));
    r[0xD0..0xD4].copy_from_slice(&bin_hash(name).to_le_bytes());
    r[0x840..0x844].copy_from_slice(&index.to_le_bytes());
    r
}

fn preset(name: &str, car: &str) -> Vec<u8> {
    let mut r = vec![7u8; PRESET_SIZE];
    put_name(&mut r, 0x08, car);
    put_name(&mut r, 0x28, name);
    r
}

fn part(hash: u32, slot: u8, group: u8) -> Part {
    Part { hash, slot, kind: 0, level: 0, group, flag: 1, name: 0, attributes: 0xFFFF, model: 0xFFFF }
}

/// Two base cars (PEUGOT 0, FOCUS 1), one shared group, PEUGOT's own parts and a slot override of its.
fn base() -> (Vec<(String, Vec<u8>)>, PartDb, Vec<Vec<u8>>) {
    let base = vec![("PEUGOT".to_string(), record("PEUGOT", 0, 0x11)), ("FOCUS".to_string(), record("FOCUS", 1, 0x22))];
    let mut db = PartDb::default();
    db.groups = vec![bin_hash("PEUGOT"), bin_hash("FOCUS"), 0x0377_653B];
    db.parts = vec![part(0xA, 5, 0), part(0xB, 1, 1), part(0xC, 5, 2), part(0xD, 9, 0)];
    db.group_overrides =
        vec![(bin_hash("PEUGOT"), 0x1D, [bin_hash("PEUGOT"), 0x0377_653B]), (bin_hash("FOCUS"), 3, [1, 2])];
    (base, db, vec![preset("PEUGOT_STREET", "PEUGOT")])
}

fn car(name: &str, copy_of: &str, source: &str) -> NewCar {
    NewCar { name: name.into(), copy_of: copy_of.into(), source: source.into(), record: None, presets: vec![], unlock: None, tables: Tables::default() }
}

#[test]
fn slots_are_appended_after_the_no_car_index() {
    let (b, db, p) = base();
    let mut r = Registry::new(b, &db, p);
    assert!(r.is_empty());
    assert_eq!(FIRST_ADDED_SLOT, 47, "46 (0x2E) is the original's no-car index");
    assert_eq!(r.add(car("OBTEST", "PEUGOT", "a")), Ok(47));
    assert_eq!(r.add(car("OBTWO", "FOCUS", "a")), Ok(48));
    assert_eq!(r.base_names(), ["PEUGOT", "FOCUS"], "the base list is never changed");
    assert_eq!(r.added().iter().map(|a| a.slot).collect::<Vec<_>>(), [47, 48]);
}

#[test]
fn the_record_is_the_copy_with_its_own_name_paths_hash_and_slot() {
    let (b, db, p) = base();
    let peugot = b[0].1.clone();
    let mut r = Registry::new(b, &db, p);
    r.add(car("OBTEST", "PEUGOT", "a")).unwrap();
    let a = r.get("OBTEST").unwrap();
    let rec = &a.record;
    assert_eq!(cstr(rec, 0), "OBTEST");
    assert_eq!(cstr(rec, 0x20), "OBTEST");
    assert_eq!(cstr(rec, 0x40), "CARS\\OBTEST\\GEOMETRY.BIN");
    assert_eq!(cstr(rec, 0x60), "CARS\\OBTEST\\GEOMETRY.LZC");
    assert_eq!(&rec[0xD0..0xD4], &bin_hash("OBTEST").to_le_bytes());
    assert_eq!(&rec[0x840..0x844], &47u32.to_le_bytes());
    // Every other byte is the source's.
    for (i, (x, y)) in rec.iter().zip(&peugot).enumerate() {
        if !(i < 0x80 || (0xD0..0xD4).contains(&i) || (0x840..0x844).contains(&i)) {
            assert_eq!(x, y, "byte {i:#x}");
        }
    }
    assert_eq!((a.base.as_str(), a.copy_of.as_str()), ("PEUGOT", "PEUGOT"));
    // A long name's path is cut to the field (31 bytes and its terminator).
    r.add(car("A_VERY_LONG_ADDED_CAR_NAME_X", "FOCUS", "a")).unwrap();
    let long = &r.get("A_VERY_LONG_ADDED_CAR_NAME_X").unwrap().record;
    assert_eq!(cstr(long, 0x40).len(), 31);
    assert_eq!(long[0x5F], 0);
}

#[test]
fn an_importer_record_replaces_the_copy_but_not_the_identity() {
    let (b, db, p) = base();
    let mut r = Registry::new(b, &db, p);
    let mut c = car("OBIMP", "PEUGOT", "importer");
    c.record = Some(vec![0x5A; CAR_TYPE_SIZE]);
    r.add(c).unwrap();
    let rec = &r.get("OBIMP").unwrap().record;
    assert_eq!((rec[0x100], cstr(rec, 0)), (0x5A, "OBIMP".to_string()));
    let mut bad = car("OBBAD", "PEUGOT", "importer");
    bad.record = Some(vec![0; 12]);
    assert!(r.add(bad).unwrap_err().contains("12 bytes"));
}

#[test]
fn a_copy_of_an_added_car_keeps_the_chain_to_its_base() {
    let (b, db, p) = base();
    let mut r = Registry::new(b, &db, p);
    r.add(car("OBONE", "FOCUS", "a")).unwrap();
    r.add(car("OBTWO", "OBONE", "b")).unwrap();
    let two = r.get("OBTWO").unwrap();
    assert_eq!((two.base.as_str(), two.slot), ("FOCUS", 48));
    assert_eq!(cstr(&two.record, 0), "OBTWO");
    assert_eq!(two.record[0x100], 0x22, "FOCUS's values through OBONE");
}

#[test]
fn two_sources_adding_one_name_clash_and_the_first_is_kept() {
    let (b, db, p) = base();
    let mut r = Registry::new(b, &db, p);
    assert_eq!(r.add(car("OBTEST", "PEUGOT", "strong")), Ok(47));
    assert!(r.add(car("OBTEST", "FOCUS", "weak")).unwrap_err().contains("strong"));
    assert!(r.add(car("OBTEST", "FOCUS", "weaker")).is_err());
    assert_eq!(
        r.clashes(),
        [Clash { name: "OBTEST".into(), kept: "strong".into(), left_out: vec!["weak".into(), "weaker".into()] }]
    );
    assert!(r.refused().is_empty(), "a clash is in the clash list, not among the refusals");
    assert_eq!(r.added().len(), 1);
    assert_eq!(r.get("OBTEST").unwrap().copy_of, "PEUGOT");
    // The next car still takes the next slot: a left-out car takes none.
    assert_eq!(r.add(car("OBNEXT", "PEUGOT", "weak")), Ok(48));
}

#[test]
fn refusals() {
    let (b, db, p) = base();
    let mut r = Registry::new(b, &db, p);
    let why = |r: &mut Registry, c: NewCar| r.add(c).unwrap_err();
    assert!(why(&mut r, car("PEUGOT", "FOCUS", "a")).contains("the game has"));
    assert!(why(&mut r, car("peugot", "FOCUS", "a")).contains("not a car type name"));
    assert!(why(&mut r, car("Obtest", "FOCUS", "a")).contains("not a car type name"));
    assert!(why(&mut r, car(&"X".repeat(32), "FOCUS", "a")).contains("not a car type name"));
    assert!(why(&mut r, car("OBTEST", "NOSUCH", "a")).contains("no car NOSUCH"));
    r.add(car("OBTEST", "FOCUS", "a")).unwrap();
    assert!(why(&mut r, car("OBTEST", "FOCUS", "a")).contains("twice"));
    assert_eq!(r.refused().len(), 6);
    assert!(r.clashes().is_empty());
}

#[test]
fn presets_are_copies_under_new_names() {
    let (b, db, p) = base();
    let mut r = Registry::new(b, &db, p);
    let mut c = car("OBTEST", "PEUGOT", "a");
    c.presets = vec![NewPreset { name: "OBTEST_STREET".into(), copy_of: "PEUGOT_STREET".into() }];
    r.add(c).unwrap();
    assert_eq!(r.preset_records().len(), 1);
    let pr = &r.preset_records()[0];
    assert_eq!((cstr(pr, 0x08), cstr(pr, 0x28)), ("OBTEST".to_string(), "OBTEST_STREET".to_string()));
    assert_eq!(pr[0x100], 7, "the rest is the copied preset's");
    assert_eq!(r.get("OBTEST").unwrap().presets, ["OBTEST_STREET"]);
    // A name taken (a base preset's or an added one's), or no such preset: the car is left out.
    for (name, copy_of) in [("PEUGOT_STREET", "PEUGOT_STREET"), ("OBTEST_STREET", "PEUGOT_STREET"), ("OBX", "NOSUCH")] {
        let mut c = car("OBMORE", "PEUGOT", "a");
        c.presets = vec![NewPreset { name: name.into(), copy_of: copy_of.into() }];
        assert!(r.add(c).is_err(), "{name}");
    }
    assert!(r.get("OBMORE").is_none());
    assert_eq!(r.preset_records().len(), 1);
}

#[test]
fn parts_go_in_a_new_group_after_the_last() {
    let (b, db, p) = base();
    let mut r = Registry::new(b, &db, p);
    r.add(car("OBTEST", "PEUGOT", "a")).unwrap();
    r.add(car("OBTWO", "OBTEST", "a")).unwrap();
    assert_eq!(r.get("OBTEST").unwrap().parts, 2);
    let mut ext = db.clone();
    r.extend_part_db(&mut ext);
    // The base groups, parts and overrides keep their places; the added ones come after.
    assert_eq!(&ext.groups[..3], &db.groups[..]);
    assert_eq!(&ext.groups[3..], &[bin_hash("OBTEST"), bin_hash("OBTWO")]);
    for (x, y) in ext.parts.iter().zip(&db.parts) {
        assert_eq!((x.hash, x.slot, x.group), (y.hash, y.slot, y.group));
    }
    let added: Vec<(u32, u8, u8)> = ext.parts[4..].iter().map(|p| (p.hash, p.slot, p.group)).collect();
    assert_eq!(added, [(0xA, 5, 3), (0xD, 9, 3), (0xA, 5, 4), (0xD, 9, 4)]);
    assert_eq!(&ext.group_overrides[..2], &db.group_overrides[..]);
    // PEUGOT's override for slot 0x1D, for each copy (its own group standing for the copy's).
    assert_eq!(
        &ext.group_overrides[2..],
        &[
            (bin_hash("OBTEST"), 0x1D, [bin_hash("OBTEST"), 0x0377_653B]),
            (bin_hash("OBTWO"), 0x1D, [bin_hash("OBTWO"), 0x0377_653B])
        ]
    );
    assert_eq!(ext.own_parts(bin_hash("OBTWO")).len(), 2);
    assert_eq!(ext.own_parts(bin_hash("FOCUS")).len(), 1);
}

#[test]
fn a_full_part_database_refuses_a_new_group() {
    let (b, mut db, p) = base();
    db.groups.extend((0..253).map(|i| 0x1000 + i));
    assert_eq!(db.groups.len(), 256);
    let mut r = Registry::new(b, &db, p);
    assert!(r.add(car("OBTEST", "PEUGOT", "a")).unwrap_err().contains("no free part group"));
    let mut d = db.clone();
    assert_eq!(d.append_group(0x42, &[], &[]), None);
    assert_eq!(d.groups.len(), 256);
}

/// A car's own engine and 0–60 factors: none given is none kept (the base car's are read), a given one is kept as the
/// game spells the car, a copy of an added car starts from its values, and an engine the game does not have leaves
/// the car in the list with its base's sound.
#[test]
fn own_engine_and_factors_are_kept_inherited_and_checked() {
    let (mut b, db, p) = base();
    let mut taxi = record("TAXI", 2, 0);
    taxi[0x844..0x848].copy_from_slice(&2u32.to_le_bytes());
    b.push(("TAXI".into(), taxi));
    let mut r = Registry::new(b, &db, p);
    assert_eq!(r.engine_cars(), ["PEUGOT", "FOCUS"], "a traffic car has no engine set");
    let own = |engine: Option<&str>, z60, z100| Tables { engine: engine.map(str::to_string), zero_60_factor: z60, zero_100_factor: z100 };
    let mut add = |name: &str, copy: &str, t: Tables| r.add(NewCar { tables: t, ..car(name, copy, "a") }).unwrap();
    add("OBPLAIN", "PEUGOT", Tables::default());
    add("OBOWN", "PEUGOT", own(Some("focus"), Some(0.9), None));
    add("OBCOPY", "OBOWN", own(None, None, Some(1.2)));
    add("OBTRAFFIC", "PEUGOT", own(Some("TAXI"), None, None));
    add("OBNOPE", "OBOWN", own(Some("NOPE"), None, None));
    let of = |n: &str| r.get(n).unwrap().clone();
    assert!(of("OBPLAIN").tables.is_empty());
    assert_eq!(of("OBOWN").tables, own(Some("FOCUS"), Some(0.9), None));
    assert_eq!(of("OBCOPY").tables, own(Some("FOCUS"), Some(0.9), Some(1.2)));
    assert_eq!((of("OBCOPY").base.as_str(), of("OBCOPY").unknown_engine), ("PEUGOT", None));
    assert_eq!((of("OBTRAFFIC").tables.engine, of("OBTRAFFIC").unknown_engine.as_deref()), (None, Some("TAXI")));
    assert_eq!((of("OBNOPE").tables.engine.as_deref(), of("OBNOPE").unknown_engine.as_deref()), (Some("FOCUS"), Some("NOPE")));
}

#[test]
fn the_declared_engine_and_factors_read_and_write_back() {
    let entry = |t: &str| toml::Value::Table(t.parse().unwrap());
    let t = Tables::read(&entry("engine = \" RX7 \"\nzero_60_factor = 0.95\nzero_100_factor = 1\n")).unwrap();
    assert_eq!(t, Tables { engine: Some("RX7".into()), zero_60_factor: Some(0.95), zero_100_factor: Some(1.0) });
    assert_eq!(Tables::read(&entry(&t.write())).unwrap(), t);
    assert_eq!(Tables::read(&entry("name = \"X\"")).unwrap().write(), "", "no key without a value");
    for bad in ["engine = 3", "engine = \"\"", "zero_60_factor = 0", "zero_60_factor = \"fast\"", "zero_100_factor = 11.0", "zero_100_factor = nan"] {
        let why = Tables::read(&entry(bad)).unwrap_err();
        assert!(why.contains(bad.split(' ').next().unwrap()), "{bad}: {why}");
    }
}
