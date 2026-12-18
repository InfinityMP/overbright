use super::*;

fn base() -> Vec<String> {
    ["PEUGOT", "TAXI", "350Z"].iter().map(|s| s.to_string()).collect()
}

fn stub(mine: Added) -> StubRegistry {
    StubRegistry::new(base(), mine)
}

#[test]
fn a_copy_is_named_and_listed() {
    let reg = stub(Added::default());
    let now = add_copy(&reg, &Added::default(), "HARBOUR_TAXI", "TAXI").unwrap();
    assert_eq!(now.cars.len(), 1);
    let text = now.write().unwrap();
    assert_eq!(read(Some(&text)).unwrap(), now);
    assert_eq!(rows(&now)[0].key, "car:HARBOUR_TAXI");
    assert!(rows(&now)[0].added);
}

#[test]
fn names_follow_the_games_rules() {
    assert!(name_problem("HARBOUR_TAXI").is_none());
    assert!(name_problem("").is_some());
    assert!(name_problem("taxi").is_some());
    assert!(name_problem("1TAXI").is_some());
    assert!(name_problem("TAXI 2").is_some());
    assert!(name_problem(&"A".repeat(NAME_MAX + 1)).is_some());
    assert!(name_problem(&"A".repeat(NAME_MAX)).is_none());
    assert_eq!(tidy("  harbour taxi-2 "), "HARBOUR_TAXI_2");
}

#[test]
fn a_clash_or_a_missing_source_is_refused_with_every_reason() {
    let mine = add_copy(&stub(Added::default()), &Added::default(), "MINE", "TAXI").unwrap();
    let mut reg = stub(mine.clone());
    reg.others.push(AddedCar { name: "THEIRS".into(), copy_of: "TAXI".into(), pack: Some("big-pack".into()), unlock: None, tables: Default::default() });
    let e = add_copy(&reg, &mine, "TAXI", "NOPE").unwrap_err();
    assert_eq!(e.len(), 2, "{e:?}");
    assert!(e[0].contains("game has"));
    assert!(add_copy(&reg, &mine, "THEIRS", "TAXI").unwrap_err()[0].contains("big-pack"));
    assert!(add_copy(&reg, &mine, "MINE", "TAXI").unwrap_err()[0].contains("this mod"));
    // A copy of an added car is fine.
    assert!(add_copy(&reg, &mine, "MINE_2", "MINE").is_ok());
}

#[test]
fn removing_a_car_takes_its_copies_too() {
    let a = add_copy(&stub(Added::default()), &Added::default(), "A", "TAXI").unwrap();
    let b = add_copy(&stub(a.clone()), &a, "B", "A").unwrap();
    let c = add_copy(&stub(b.clone()), &b, "C", "PEUGOT").unwrap();
    let (left, gone) = remove(&c, "A").unwrap();
    assert_eq!(gone, ["A", "B"]);
    assert_eq!(left.cars.len(), 1);
    assert!(remove(&c, "TAXI").is_none());
}

#[test]
fn checks_name_what_is_wrong_and_the_stub_says_what_it_cannot_know() {
    let ok = add_copy(&stub(Added::default()), &Added::default(), "A", "TAXI").unwrap();
    let c = stub(ok).checks("A");
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].level, Level::Info);
    // A hand-edited file: a copy of a car this game lacks.
    let bad = read(Some("[[added]]\nname = \"X\"\ncopy_of = \"GONE\"\n")).unwrap();
    let c = stub(bad).checks("X");
    assert_eq!(c[0].level, Level::Error);
    assert!(c[0].text.contains("GONE"));
}

#[test]
fn the_preview_follows_a_chain_to_a_game_car_and_never_loops() {
    let a = add_copy(&stub(Added::default()), &Added::default(), "A", "TAXI").unwrap();
    let b = add_copy(&stub(a.clone()), &a, "B", "A").unwrap();
    assert_eq!(stub(b).preview_source("B").as_deref(), Some("TAXI"));
    let looped = read(Some("[[added]]\nname=\"P\"\ncopy_of=\"Q\"\n[[added]]\nname=\"Q\"\ncopy_of=\"P\"\n")).unwrap();
    assert_eq!(stub(looped).preview_source("P"), None);
    assert_eq!(stub(Added::default()).preview_source("TAXI"), None);
}

#[test]
fn no_file_adds_nothing() {
    assert_eq!(read(None).unwrap(), Added::default());
    assert!(Added::default().write().is_none());
    assert!(read(Some("added = 3")).is_err());
}

#[test]
fn an_unlock_is_written_read_back_judged_and_cleared() {
    let events: Vec<String> = ["S2_CIRCUIT_3", "S3_SPRINT_1"].iter().map(|s| s.to_string()).collect();
    let a = add_copy(&stub(Added::default()), &Added::default(), "OBCAR", "TAXI").unwrap();
    assert!(!a.write().unwrap().contains("unlock"), "native text: no key without an unlock");
    let b = set_unlock(&a, "OBCAR", Some(" s2_circuit_3 "), &events).unwrap();
    assert_eq!(b.get("OBCAR").unwrap().unlock.as_deref(), Some("S2_CIRCUIT_3"));
    let text = b.write().unwrap();
    assert!(text.contains("unlock = \"S2_CIRCUIT_3\""));
    assert_eq!(read(Some(&text)).unwrap(), b);
    // The game's own loader reads the same key.
    let decl = ob_assets::car::added::read_declarations(&text, "p").unwrap();
    assert_eq!(decl[0].unlock.as_deref(), Some("S2_CIRCUIT_3"));
    // An event the career lacks is refused; without the career's names any name is taken as typed.
    assert!(set_unlock(&a, "OBCAR", Some("NOPE"), &events).unwrap_err().contains("no event NOPE"));
    assert_eq!(set_unlock(&a, "OBCAR", Some("NOPE"), &[]).unwrap().get("OBCAR").unwrap().unlock.as_deref(), Some("NOPE"));
    assert!(set_unlock(&a, "NOCAR", None, &events).is_err());
    // Cleared: the car is offered from the start again and the key is gone.
    let c = set_unlock(&b, "OBCAR", None, &events).unwrap();
    assert_eq!(c, a);
    assert!(!c.write().unwrap().contains("unlock"));
    // The Changes view shows it; a bad value is a reading error in both readers.
    assert_eq!(rows(&b)[0].values.len(), 2);
    assert!(read(Some("[[added]]\nname = \"X\"\ncopy_of = \"TAXI\"\nunlock = 3\n")).is_err());
    assert!(ob_assets::car::added::read_declarations("[[added]]\nname = \"X\"\ncopy_of = \"TAXI\"\nunlock = \"\"\n", "p").is_err());
}

#[test]
fn an_engine_and_factors_are_written_read_back_inherited_and_refused() {
    let a = add_copy(&stub(Added::default()), &Added::default(), "OBCAR", "TAXI").unwrap();
    let engines = base();
    let t = Tables { engine: Some(" peugot".into()), zero_60_factor: Some(0.95), zero_100_factor: None };
    let b = set_tables(&a, "OBCAR", &t, &engines).unwrap();
    let text = b.write().unwrap();
    assert!(text.contains("engine = \"PEUGOT\"\nzero_60_factor = 0.95\n") && !text.contains("zero_100"), "{text}");
    assert_eq!(read(Some(&text)).unwrap(), b);
    // The game's loader reads the same.
    assert_eq!(ob_assets::car::added::read_declarations(&text, "p").unwrap()[0].tables, b.cars[0].tables);
    assert_eq!(rows(&b)[0].values.iter().map(|v| v.field.as_str()).collect::<Vec<_>>(), ["copy_of", "engine", "zero_60_factor"]);
    // A copy of it starts from its values; its base is the game's car.
    let c = add_copy(&stub(b.clone()), &b, "OBTWO", "OBCAR").unwrap();
    let c = set_tables(&c, "OBTWO", &Tables { zero_100_factor: Some(1.2), ..Tables::default() }, &engines).unwrap();
    let two = tables_of(&c, "OBTWO");
    assert_eq!((two.engine.as_deref(), two.zero_60_factor, two.zero_100_factor), (Some("PEUGOT"), Some(0.95), Some(1.2)));
    assert_eq!((base_of(&c, "OBTWO").as_deref(), base_of(&c, "TAXI")), (Some("TAXI"), None));
    // Refused, with the reason.
    let engine = |e: &str| Tables { engine: Some(e.into()), ..Tables::default() };
    let why = set_tables(&a, "OBCAR", &engine("NOPE"), &engines).unwrap_err();
    assert!(why.contains("no car NOPE") && why.contains("PEUGOT, TAXI, 350Z"), "{why}");
    assert!(set_tables(&a, "NOCAR", &engine("TAXI"), &engines).is_err());
    assert!(set_tables(&a, "OBCAR", &Tables { zero_60_factor: Some(0.0), ..Tables::default() }, &engines).is_err());
    assert_eq!((factor_of(" "), factor_of("0,9")), (Ok(None), Ok(Some(0.9))));
    assert!(factor_of("fast").is_err() && factor_of("99").is_err());
    assert_eq!(set_tables(&b, "OBCAR", &Tables::default(), &engines).unwrap(), a);
}
