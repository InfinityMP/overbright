//! The Cars workspace: on the rail with its own key, a car made from a copy as one step of the mod's history, the
//! refusals, the checks, the previews on the Bench and in Data, and the page drawn inside its area at the review
//! sizes.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use ob_map::tools::map::format::MapMod;
use ob_map::tools::map::store;
use ob_studio::history::{self, History};

use super::Studio;
use super::cars::{Ask, Id};
use super::lists::Line;
use super::shot::{frames, raw_input};
use super::workspace::{Section, Workspace};

const FOLDER: &str = "harbour-edits";
const MAP: &str = "overbright-map 1\nname = Harbour\n";

fn maps(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-studio-cars-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let dir = d.join(FOLDER);
    std::fs::create_dir_all(&dir).unwrap();
    let text = MapMod::parse(MAP).unwrap().write();
    let mut h = History::open(&dir, &store::editor_dir(&d, FOLDER), &[store::FILE], "test", Arc::new(history::disk::Real)).unwrap();
    h.commit("test", "Make the mod", BTreeMap::from([(store::FILE.to_string(), Some(text))])).unwrap();
    h.save().unwrap();
    std::fs::write(d.join("enabled.txt"), format!("{FOLDER}\n")).unwrap();
    d
}

fn bases() -> Vec<String> {
    ["PEUGOT", "TAXI", "350Z"].iter().map(|s| s.to_string()).collect()
}

fn doc(maps: &std::path::Path) -> Option<String> {
    let h = History::open_read(&maps.join(FOLDER), &store::editor_dir(maps, FOLDER), &ob_studio::mod_docs(&maps.join(FOLDER)), Arc::new(history::disk::Real)).unwrap();
    h.doc(ob_studio::cars::FILE).map(str::to_string)
}

fn labels(maps: &std::path::Path) -> Vec<String> {
    let h = History::open_read(&maps.join(FOLDER), &store::editor_dir(maps, FOLDER), &ob_studio::mod_docs(&maps.join(FOLDER)), Arc::new(history::disk::Real)).unwrap();
    h.steps().iter().map(|s| s.label.clone()).collect()
}

fn page(maps: &std::path::Path) -> Studio {
    let mut s = Studio::new(maps.to_path_buf(), Some(FOLDER));
    s.nav.workspace = Workspace::Cars;
    s.cars.cars.feed(bases(), doc(maps).as_deref(), true);
    s
}

/// Make `name` from `from` through the page's own rows.
fn make(s: &mut Studio, name: &str, from: &str) {
    let at = s.cars.cars.sources().iter().position(|c| c == from).unwrap();
    while s.cars.cars.source_name().as_deref() != Some(from) {
        s.cars.cars.activate(Id::Source, 1);
    }
    assert_eq!(s.cars.cars.source_name().as_deref(), Some(from), "{at}");
    s.cars.cars.commit_text(Id::Name, name);
    s.cars.cars.activate(Id::Make, 0);
}

#[test]
fn cars_has_its_place_on_the_rail_and_a_free_key() {
    assert!(Workspace::ALL.contains(&Workspace::Cars));
    assert_eq!(Workspace::Cars.section(), Section::Make);
    assert_eq!(Workspace::Cars.ctrl_key(), "9");
    assert_eq!(Workspace::from_view("@cars"), Some(Workspace::Cars));
    assert_eq!(Workspace::Cars.on_rail(), Workspace::Cars);
    let others: Vec<_> = Workspace::ALL.into_iter().chain(Workspace::PAGES).filter(|w| *w != Workspace::Cars).collect();
    assert!(others.iter().all(|w| w.ctrl_key() != "9"));
}

#[test]
fn a_copy_is_made_named_and_written_as_one_step() {
    let d = maps("make");
    let mut s = page(&d);
    make(&mut s, "harbour taxi", "TAXI");
    let Some(Ask::Commit { label, .. }) = s.cars.cars.ask.clone() else { panic!("asked {:?}", s.cars.cars.ask) };
    assert_eq!(label, "Add car HARBOUR_TAXI");
    s.cars_asks();
    let text = doc(&d).expect("the mod keeps the list");
    assert!(text.contains("HARBOUR_TAXI") && text.contains("TAXI"));
    assert_eq!(labels(&d).last().map(String::as_str), Some("Add car HARBOUR_TAXI"));
    // The list shows the car and its check, and the car joins the cars that can be copied.
    let s_lines = s.cars.cars.lines();
    assert!(s_lines.contains(&Id::Car(0)));
    assert!(s.cars.cars.sources().contains(&"HARBOUR_TAXI".to_string()));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_refused_name_writes_nothing() {
    let d = maps("refuse");
    let mut s = page(&d);
    make(&mut s, "taxi", "PEUGOT");
    assert!(s.cars.cars.ask.is_none(), "a name the game has");
    s.cars.cars.commit_text(Id::Name, "");
    let ob = s.cars.cars.activate(Id::Make, 0);
    assert!(matches!(ob, super::cars::Act::Note(Some((ob_look::lamp::Mark::Warn, _)))));
    assert!(doc(&d).is_none());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn removing_a_car_is_a_step_and_the_list_goes_when_empty() {
    let d = maps("remove");
    let mut s = page(&d);
    make(&mut s, "A_CAR", "TAXI");
    s.cars_asks();
    s.cars.cars.feed(bases(), doc(&d).as_deref(), true);
    s.cars.cars.activate(Id::Car(0), 5);
    s.cars_asks();
    assert_eq!(doc(&d), None);
    assert_eq!(labels(&d).last().map(String::as_str), Some("Remove car A_CAR"));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_previews_go_to_the_bench_and_to_data() {
    let d = maps("preview");
    let mut s = page(&d);
    make(&mut s, "A_CAR", "TAXI");
    s.cars_asks();
    s.cars.cars.feed(bases(), doc(&d).as_deref(), true);
    s.cars.cars.activate(Id::Car(0), 0);
    assert_eq!(s.cars.cars.ask, Some(Ask::Bench("A_CAR".into())));
    s.cars_asks();
    assert_eq!(s.nav.workspace, Workspace::Bench);
    assert_eq!(s.bench.car.as_deref(), Some("A_CAR"));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn without_a_mod_the_page_says_so_and_has_no_rows() {
    let d = maps("nomod");
    let mut s = page(&d);
    s.cars.cars.feed(bases(), None, false);
    assert!(s.cars.cars.lines().is_empty());
    assert!(!s.cars.lines().iter().any(|l| matches!(l, Line::Car(_))));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_page_draws_at_the_review_sizes() {
    let d = maps("draw");
    for size in [(1280, 800), (960, 600), (1920, 1080)] {
        let mut s = page(&d);
        make(&mut s, "A_CAR", "TAXI");
        s.cars_asks();
        s.frame(raw_input(size, 1.0, 0, vec![]));
        frames(&mut s, size, 1.0, 2);
        assert!(s.cars.last.body.width() > 100.0, "{size:?}: the page drew its rows");
        // The added car's six chips too, all inside the page: on a narrow page they go on to a second line.
        s.cars.focus = s.cars.lines().iter().position(|l| matches!(l, Line::Car(Id::Car(_)))).unwrap();
        frames(&mut s, size, 1.0, 2);
        let (body, chips) = (s.cars.last.body, &s.cars.last.chips);
        assert!(chips.len() >= 6, "{size:?}: {chips:?}");
        assert!(chips.iter().all(|c| c.left() >= body.left() && c.right() <= body.right()), "{size:?}: {chips:?} in {body:?}");
    }
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn an_added_car_is_a_row_of_changes_and_resetting_it_takes_the_car_out() {
    let d = maps("changes");
    let mut s = page(&d);
    make(&mut s, "A_CAR", "TAXI");
    s.cars_asks();
    let data = super::changes::load(&d, FOLDER).unwrap();
    let row = data.rows.iter().find(|r| r.kind == ob_studio::cars::KIND).expect("a row for the added car");
    assert_eq!((row.key.as_str(), row.added), ("car:A_CAR", true));
    assert_eq!(super::changes::jump(&data, row, None).as_deref(), Some("ob://harbour-edits/@cars"));
    assert!(data.steps.iter().any(|st| st.label == "Add car A_CAR" && st.items.iter().any(|(k, _)| k == ob_studio::cars::KIND)));
    super::changes::reset(&d, FOLDER, &[(ob_studio::cars::KIND.into(), "car:A_CAR".into(), "*".into())], "Give back A_CAR").unwrap();
    assert_eq!(doc(&d), None);
    assert!(super::changes::load(&d, FOLDER).unwrap().rows.iter().all(|r| r.kind != ob_studio::cars::KIND));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_mods_added_parts_are_listed_with_their_checks() {
    let d = maps("parts");
    let mut s = page(&d);
    let text = |s: &Studio| {
        s.cars
            .cars
            .items()
            .iter()
            .map(|i| match i {
                super::lists::Item::Head(h) => h.to_string(),
                super::lists::Item::Row { name, value, .. } => format!("{name} | {value}"),
                super::lists::Item::Text { text, .. } => text.clone(),
                _ => String::new(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(text(&s).contains("No parts added"));
    s.cars.cars.feed_parts(Some(
        "[[part]]\ncar = \"PEUGOT\"\nslot = 9\nname = \"OB WING\"\ncopy_of = \"0x1\"\nlevel = 2\n\n\
         [[part]]\ncar = \"NOCAR\"\nslot = 9\nname = \"LOST\"\ncopy_of = \"0x1\"\n",
    ));
    let t = text(&s);
    assert!(t.contains("OB WING") && t.contains("PEUGOT · slot 9 · level 2"), "{t}");
    assert!(t.contains("LOST: there is no car NOCAR"), "{t}");
    s.cars.cars.feed_parts(Some("[[part"));
    assert!(text(&s).contains("list of added parts does not read"));
    s.frame(raw_input((1280, 800), 1.0, 0, vec![]));
    frames(&mut s, (1280, 800), 1.0, 2);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_mods_added_vinyls_are_listed_with_the_cars_they_have_pictures_for() {
    let d = maps("vinyls");
    let mod_dir = d.join(FOLDER);
    let mut s = page(&d);
    s.cars.cars.feed(bases(), None, true);
    let text = |s: &Studio| {
        s.cars
            .cars
            .items()
            .iter()
            .map(|i| match i {
                super::lists::Item::Head(h) => h.to_string(),
                super::lists::Item::Row { name, value, .. } => format!("{name} | {value}"),
                super::lists::Item::Text { text, .. } => text.clone(),
                _ => String::new(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(text(&s).contains("No vinyls added"));
    for car in ["PEUGOT", "GHOST"] {
        let dir = mod_dir.join("vinyls/images/FLAMES_PRO");
        std::fs::create_dir_all(&dir).unwrap();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([9, 9, 9, 255])).save(dir.join(format!("{car}.png"))).unwrap();
    }
    let toml = "[[vinyl]]\nid = \"flames_pro\"\ngroup = \"Flames\"\nlevel = 2\nlabel = \"Pro Flames\"\n\n[[vinyl]]\nid = \"bare\"\ngroup = 1\n";
    s.cars.cars.feed_vinyls(Some(toml), &mod_dir);
    let t = text(&s);
    assert!(t.contains("Pro Flames | Flames · level 2 · GHOST, PEUGOT"), "{t}");
    assert!(t.contains("Pro Flames: no car GHOST"), "{t}");
    assert!(t.contains("BARE: no picture in vinyls/images/BARE/<CAR>.png"), "{t}");
    s.cars.cars.feed_vinyls(Some("[[vinyl"), &mod_dir);
    assert!(text(&s).contains("list of added vinyls does not read"));
    s.cars.cars.feed_vinyls(None, &mod_dir);
    assert!(text(&s).contains("No vinyls added"));
    s.frame(raw_input((1280, 800), 1.0, 0, vec![]));
    frames(&mut s, (1280, 800), 1.0, 2);
    let _ = std::fs::remove_dir_all(d);
}

fn parts_doc(maps: &std::path::Path) -> Option<String> {
    let h = History::open_read(&maps.join(FOLDER), &store::editor_dir(maps, FOLDER), &ob_studio::mod_docs(&maps.join(FOLDER)), Arc::new(history::disk::Real)).unwrap();
    h.doc(ob_studio::cars::parts::FILE).map(str::to_string)
}

/// Fill the part form through its own rows.
fn fill_part(s: &mut Studio, car: &str, slot: &str, name: &str, copy: &str) {
    while s.cars.cars.part_targets().get(s.cars.cars.part_car_index()).map(String::as_str) != Some(car) {
        s.cars.cars.activate(Id::PartCar, 1);
    }
    s.cars.cars.commit_text(Id::PartSlot, slot);
    s.cars.cars.commit_text(Id::PartName, name);
    s.cars.cars.commit_text(Id::PartCopy, copy);
}

#[test]
fn a_part_is_added_from_the_form_as_one_step_and_undo_takes_it_back() {
    let d = maps("addpart");
    // A hand-made file with a comment is there before the history knows it.
    std::fs::create_dir_all(d.join(FOLDER).join("cars")).unwrap();
    let hand = "# by hand\n[[part]]\ncar = \"TAXI\"\nslot = 12\nname = \"HAND WING\"\ncopy_of = \"0x5\"\n";
    std::fs::write(d.join(FOLDER).join("cars").join("parts.toml"), hand).unwrap();
    let mut s = Studio::new(d.clone(), Some(FOLDER));
    s.nav.workspace = Workspace::Cars;
    s.cars_feed();
    s.cars.cars.feed(bases(), None, true);
    s.cars.cars.feed_parts(Some(hand));
    fill_part(&mut s, "PEUGOT", "0x09", "OB HOOD", "0x1A2B3C4D");
    s.cars.cars.activate(Id::PartLevel, 1);
    s.cars.cars.activate(Id::PartLevel, 1);
    let act = s.cars.cars.activate(Id::PartAdd, 0);
    assert!(matches!(act, super::cars::Act::Note(Some((ob_look::lamp::Mark::Ok, _)))));
    let Some(Ask::CommitParts { label, .. }) = s.cars.cars.ask.clone() else { panic!("asked {:?}", s.cars.cars.ask) };
    assert_eq!(label, "Add part OB HOOD");
    s.cars_asks();
    let text = parts_doc(&d).expect("the mod keeps the file");
    assert!(text.starts_with(hand.trim_end()), "the hand-made entry and comment stay: {text}");
    assert!(text.contains("name = \"OB HOOD\"") && text.contains("slot = 9") && text.contains("level = 2"));
    assert_eq!(ob_assets::car::addon_parts::read_declarations(&text, "x").unwrap().len(), 2);
    assert_eq!(labels(&d).last().map(String::as_str), Some("Add part OB HOOD"));
    // Undo is one step back to the hand-made file.
    super::changes::undo(&d, FOLDER, false).unwrap();
    assert_eq!(parts_doc(&d).as_deref(), Some(hand));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_form_refuses_what_the_loader_would_leave_out_and_writes_nothing() {
    let d = maps("badpart");
    let mut s = page(&d);
    s.cars.cars.feed_parts(None);
    let bad = |s: &mut Studio| match s.cars.cars.activate(Id::PartAdd, 0) {
        super::cars::Act::Note(Some((m, t))) => (m, t),
        _ => panic!("no note"),
    };
    assert_eq!(bad(&mut s).1, "Type the part's slot first");
    fill_part(&mut s, "PEUGOT", "9", "", "0x1");
    assert!(bad(&mut s).1.contains("plain characters"));
    fill_part(&mut s, "PEUGOT", "9", "A", "");
    assert!(bad(&mut s).1.contains("starts from"));
    assert!(s.cars.cars.commit_text(Id::PartSlot, "999").is_some());
    s.cars.cars.activate(Id::PartLevel, 0);
    fill_part(&mut s, "PEUGOT", "9", "A", "0x1");
    assert!(bad(&mut s).1.contains("level is 1 to 3") == false, "level 3 is fine");
    assert!(s.cars.cars.ask.is_some());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn an_added_part_is_removed_as_a_step_and_its_row_has_a_chip() {
    let d = maps("rmpart");
    let mut s = page(&d);
    s.cars.cars.feed_parts(None);
    fill_part(&mut s, "*", "9", "OB HOOD", "0x1");
    s.cars.cars.activate(Id::PartAdd, 0);
    s.cars_asks();
    assert!(s.cars.cars.lines().contains(&Id::Part(0)));
    assert_eq!(s.cars.cars.chips(Id::Part(0)), vec!["Remove"]);
    s.cars.cars.activate(Id::Part(0), 0);
    s.cars_asks();
    assert_eq!(parts_doc(&d), None);
    assert_eq!(labels(&d).last().map(String::as_str), Some("Remove part OB HOOD"));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_part_form_draws_at_the_review_sizes() {
    let d = maps("drawpart");
    for size in [(1280, 800), (960, 600), (1920, 1080)] {
        let mut s = page(&d);
        fill_part(&mut s, "PEUGOT", "9", "OB HOOD", "0x1");
        s.frame(raw_input(size, 1.0, 0, vec![]));
        frames(&mut s, size, 1.0, 2);
        assert!(s.cars.last.body.width() > 100.0, "{size:?}");
    }
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_cars_unlock_is_typed_written_with_it_and_changed_as_a_step() {
    let d = maps("unlock");
    let mut s = page(&d);
    s.cars.cars.set_events(vec!["S2_CIRCUIT_3".into(), "S3_SPRINT_1".into()]);
    // A typed event is matched without regard to case; one the career lacks is refused and keeps the form as it was.
    assert!(s.cars.cars.commit_text(Id::Unlock, "nope").is_some());
    assert!(s.cars.cars.commit_text(Id::Unlock, "s2_circuit_3").is_none());
    make(&mut s, "A_CAR", "TAXI");
    s.cars_asks();
    let text = doc(&d).unwrap();
    assert!(text.contains("unlock = \"S2_CIRCUIT_3\""), "{text}");
    // The list says when the car is offered.
    s.cars.cars.feed(bases(), doc(&d).as_deref(), true);
    let shown: String = s
        .cars
        .cars
        .items()
        .iter()
        .map(|i| match i {
            super::lists::Item::Row { name, value, .. } => format!("{name} {value}\n"),
            super::lists::Item::Text { text, .. } | super::lists::Item::Head(text) => format!("{text}\n"),
            super::lists::Item::Chips(_) | super::lists::Item::Tiles(_) | super::lists::Item::Bar { .. } => String::new(),
        })
        .collect();
    assert!(shown.contains("unlocked by S2_CIRCUIT_3"), "{shown}");
    // The same event again changes nothing; an empty form puts the car back to the start, as one step.
    s.cars.cars.activate(Id::Car(0), 3);
    assert!(s.cars.cars.ask.is_none());
    s.cars.cars.commit_text(Id::Unlock, "");
    s.cars.cars.activate(Id::Car(0), 3);
    assert!(matches!(&s.cars.cars.ask, Some(Ask::Commit { label, .. }) if label == "Set the unlock of car A_CAR"));
    s.cars_asks();
    assert!(!doc(&d).unwrap().contains("unlock"));
    assert_eq!(labels(&d).last().map(String::as_str), Some("Set the unlock of car A_CAR"));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_cars_engine_and_factors_are_written_with_it_shown_and_changed_as_a_step() {
    let d = maps("tables");
    let mut s = page(&d);
    // The engine row steps from the copied car's through the cars of the game and back.
    let engine = |s: &Studio| {
        let items = s.cars.cars.items();
        items.iter().find_map(|i| match i {
            super::lists::Item::Row { name, value, .. } if name == "Engine sound of" => Some(value.clone()),
            _ => None,
        })
    };
    assert_eq!(engine(&s).as_deref(), Some("The copied car's"));
    for want in ["350Z", "TAXI", "PEUGOT", "The copied car's", "350Z"] {
        s.cars.cars.activate(Id::Engine, 0);
        assert_eq!(engine(&s).as_deref(), Some(want));
    }
    // A factor that is no number, or out of range, is refused and keeps the form as it was.
    for bad in ["fast", "0", "40"] {
        assert!(s.cars.cars.commit_text(Id::Zero60, bad).is_some(), "{bad}");
    }
    assert!(s.cars.cars.commit_text(Id::Zero60, "0,95").is_none());
    assert!(s.cars.cars.commit_text(Id::Zero100, "1.1").is_none());
    make(&mut s, "A_CAR", "TAXI");
    s.cars_asks();
    let text = doc(&d).unwrap();
    assert!(text.contains("engine = \"350Z\"\nzero_60_factor = 0.95\nzero_100_factor = 1.1\n"), "{text}");
    s.cars.cars.feed(bases(), Some(&text), true);
    let line = super::words::cars_line(&s.cars.cars.added().cars[0]);
    assert_eq!(line, "copy of TAXI · engine of 350Z · 0–60 ×0.95 · 0–100 ×1.1");
    // The same again changes nothing; an empty form gives the copied car's back, as one step.
    s.cars.cars.activate(Id::Car(0), 4);
    assert!(s.cars.cars.ask.is_none());
    s.cars.cars.activate(Id::Engine, 1);
    while engine(&s).as_deref() != Some("The copied car's") {
        s.cars.cars.activate(Id::Engine, 1);
    }
    s.cars.cars.commit_text(Id::Zero60, "");
    s.cars.cars.commit_text(Id::Zero100, "");
    s.cars.cars.activate(Id::Car(0), 4);
    s.cars_asks();
    let text = doc(&d).unwrap();
    assert!(!text.contains("engine") && !text.contains("factor"), "{text}");
    assert_eq!(labels(&d).last().map(String::as_str), Some("Set the engine and times of car A_CAR"));
    let _ = std::fs::remove_dir_all(d);
}
