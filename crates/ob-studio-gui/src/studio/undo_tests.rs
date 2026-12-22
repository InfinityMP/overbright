//! One history on every page: Ctrl+Z and Ctrl+Y take the step the status bar names wherever the window is; typed
//! text is kept or asked about; every page counts the same problems; a mod that does not read says so everywhere.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::Key;
use ob_map::tools::map::format::MapMod;
use ob_map::tools::map::store;
use ob_studio::history::{self, History};

use super::Studio;
use super::cars::Id;
use super::shell::HomeAct;
use super::shot::{frames, raw_input};
use super::words;
use super::workspace::Workspace;

const FOLDER: &str = "harbour-edits";
const MAP: &str = "overbright-map 1\nname = Harbour\n";
const SIZE: (u32, u32) = (1600, 900);

fn maps(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-studio-undo-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let dir = d.join(FOLDER);
    std::fs::create_dir_all(&dir).unwrap();
    let text = MapMod::parse(MAP).unwrap().write();
    let mut h =
        History::open(&dir, &store::editor_dir(&d, FOLDER), &[store::FILE], "test", Arc::new(history::disk::Real))
            .unwrap();
    h.commit("test", "Make the mod", BTreeMap::from([(store::FILE.to_string(), Some(text))])).unwrap();
    h.save().unwrap();
    d
}

fn read(maps: &Path) -> History {
    let dir = maps.join(FOLDER);
    History::open_read(
        &dir,
        &store::editor_dir(maps, FOLDER),
        &ob_studio::mod_docs(&dir),
        Arc::new(history::disk::Real),
    )
    .unwrap()
}

fn has_car(maps: &Path) -> bool {
    read(maps).doc(ob_studio::cars::FILE).is_some_and(|t| t.contains("MYPUG"))
}

fn mod_name(maps: &Path) -> String {
    MapMod::parse(read(maps).doc(store::FILE).unwrap()).unwrap().name
}

fn key(k: Key, ctrl: bool) -> egui::Event {
    let modifiers = egui::Modifiers { ctrl, command: ctrl, ..Default::default() };
    egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers }
}

fn press(s: &mut Studio, k: Key, ctrl: bool) {
    s.frame(raw_input(SIZE, 1.0, 0, vec![key(k, ctrl)]));
    frames(s, SIZE, 1.0, 1);
}

fn type_in(s: &mut Studio, text: &str) {
    s.frame(raw_input(SIZE, 1.0, 0, vec![egui::Event::Text(text.into())]));
}

/// `word` is in a text the window drew.
fn on_screen(out: &egui::FullOutput, word: &str) -> bool {
    fn has(s: &egui::Shape, word: &str) -> bool {
        match s {
            egui::Shape::Text(t) => t.galley.text().contains(word),
            egui::Shape::Vec(v) => v.iter().any(|s| has(s, word)),
            _ => false,
        }
    }
    out.shapes.iter().any(|s| has(&s.shape, word))
}

fn studio(maps: &Path) -> Studio {
    let mut s = Studio::new(maps.to_path_buf(), Some(FOLDER));
    s.mod_page.set_game(None);
    frames(&mut s, SIZE, 1.0, 1);
    s
}

/// The Cars page's own form makes a car: one step of the history that no page but Cars made.
fn with_a_car(maps: &Path) -> Studio {
    let mut s = studio(maps);
    s.workspace(Workspace::Cars);
    s.cars.cars.feed(vec!["PEUGOT".into(), "TAXI".into()], None, true);
    s.cars.cars.commit_text(Id::Name, "MYPUG");
    s.cars.cars.activate(Id::Make, 0);
    s.cars_asks();
    frames(&mut s, SIZE, 1.0, 1);
    s
}

#[test]
fn ctrl_z_takes_the_step_the_bar_names_on_every_page() {
    let d = maps("pages");
    let mut s = with_a_car(&d);
    assert!(has_car(&d), "the car was made");
    let pages: Vec<Workspace> = Workspace::ALL.into_iter().chain(Workspace::PAGES).collect();
    for w in pages {
        s.workspace(w);
        frames(&mut s, SIZE, 1.0, 1);
        if matches!(w, Workspace::Saves | Workspace::Live) {
            // Nothing of a mod is changed here: the keys do nothing to it and say why.
            assert_eq!(s.next_step(false), None, "{w:?}");
            press(&mut s, Key::Z, true);
            assert!(has_car(&d), "{w:?} took a step of the mod");
            assert_eq!(s.verdict.as_deref(), s.undo_refused(), "{w:?}");
            continue;
        }
        let step = s.next_step(false);
        assert!(step.as_deref().is_some_and(|l| l.contains("MYPUG")), "{w:?} names the step: {step:?}");
        press(&mut s, Key::Z, true);
        assert!(!has_car(&d), "Ctrl+Z on {w:?}");
        assert_eq!(s.next_step(true), step, "{w:?}: Redo names it");
        press(&mut s, Key::Y, true);
        assert!(has_car(&d), "Ctrl+Y on {w:?}");
        assert_eq!(s.next_step(false), step, "{w:?}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// A step's name is its plain words wherever it stands; who made it follows, never the program's own prefix.
#[test]
fn a_step_has_one_name() {
    let d = maps("names");
    let dir = d.join(FOLDER);
    let mut h = History::open(
        &dir,
        &store::editor_dir(&d, FOLDER),
        &ob_studio::mod_docs(&dir),
        "test",
        Arc::new(history::disk::Real),
    )
    .unwrap();
    let text = MapMod::parse("overbright-map 1\nname = Docks\n").unwrap().write();
    h.commit("test", "overbright-studio (cli): Set name", BTreeMap::from([(store::FILE.to_string(), Some(text))]))
        .unwrap();
    h.save().unwrap();
    drop(h);
    let mut s = studio(&d);
    let name = s.next_step(false).unwrap();
    assert!(name.starts_with("Set name") && !name.contains("overbright-studio"), "{name}");
    for w in [Workspace::Home, Workspace::Changes, Workspace::Data, Workspace::Mod] {
        s.workspace(w);
        frames(&mut s, SIZE, 1.0, 1);
        assert_eq!(s.next_step(false).as_deref(), Some(name.as_str()), "{w:?}");
    }
    let c = super::changes::load(&d, FOLDER).unwrap();
    let label = &c.steps.last().unwrap().label;
    assert!(label.starts_with(&name) && !label.contains("overbright-studio"), "the Changes page's list: {label}");
    let _ = std::fs::remove_dir_all(&d);
}

/// Text left in a field of the Mod page does not hold the workspace keys, and is kept as Enter keeps it.
#[test]
fn a_field_left_open_is_kept_and_the_shortcuts_go_on_working() {
    let d = maps("field");
    let mut s = studio(&d);
    press(&mut s, Key::Num0, true);
    assert_eq!(s.nav.workspace, Workspace::Mod);
    s.mod_page.focus = 0;
    press(&mut s, Key::Enter, false);
    assert!(s.mod_page.editing.is_some(), "the name's field is open");
    type_in(&mut s, " docks");
    press(&mut s, Key::Num9, true);
    assert_eq!(s.nav.workspace, Workspace::Cars, "Ctrl+9 with a field open on Mod");
    assert!(s.mod_page.editing.is_none());
    assert!(mod_name(&d).contains("docks"), "kept: {:?}", mod_name(&d));
    press(&mut s, Key::Num1, true);
    assert_eq!(s.nav.workspace, Workspace::Home);
    press(&mut s, Key::Z, true);
    assert_eq!(mod_name(&d), "Harbour", "one step, taken back on Home");
    let _ = std::fs::remove_dir_all(&d);
}

/// Closing the window keeps what the Mod page would keep, and asks about text that is not Studio's to take.
#[test]
fn closing_keeps_or_asks_about_typed_text() {
    let d = maps("close");
    let mut s = studio(&d);
    s.workspace(Workspace::Mod);
    s.mod_page.focus = 0;
    press(&mut s, Key::Enter, false);
    type_in(&mut s, " pier");
    assert!(s.close_requested(), "a name is kept, nothing to ask");
    assert!(mod_name(&d).contains("pier"));
    // A name typed on Cars is not a car yet.
    s.workspace(Workspace::Cars);
    s.cars.cars.feed(vec!["PEUGOT".into()], None, true);
    frames(&mut s, SIZE, 1.0, 1);
    s.cars.editing = Some("HALF A NA".into());
    assert!(!s.close_requested());
    let ask = s.close_ask.clone().expect("the question");
    assert_eq!(ask.places, vec![words::typed_on(Workspace::Cars.name())]);
    let (out, l) = frames(&mut s, SIZE, 1.0, 2);
    for word in [words::CLOSE_ASK, words::KEEP_EDITING, words::CLOSE_ANYWAY, ask.places[0].as_str()] {
        assert!(on_screen(&out, word), "{word:?} is drawn");
    }
    assert!(l.problems().is_empty(), "{:?}", l.problems());
    // Esc: back to the text, the window stays.
    press(&mut s, Key::Escape, false);
    assert!(s.close_ask.is_none() && !s.quit);
    assert!(s.cars.typing(), "the text is still there");
    // Close anyway.
    assert!(!s.close_requested());
    press(&mut s, Key::ArrowRight, false);
    s.frame(raw_input(SIZE, 1.0, 0, vec![key(Key::Enter, false)]));
    assert!(s.quit, "the window closes");
    let _ = std::fs::remove_dir_all(&d);
}

/// A message goes with the next key and does not stand over the page for minutes.
#[test]
fn a_message_goes_with_the_next_key_or_by_itself() {
    let d = maps("banner");
    let mut s = studio(&d);
    for ev in [vec![key(Key::ArrowDown, false)], vec![]] {
        s.verdict = Some("Could not do that".into());
        let (out, _) = frames(&mut s, SIZE, 1.0, 2);
        assert!(on_screen(&out, "Could not do that"), "it is shown");
        if ev.is_empty() {
            // By itself: the clock runs on.
            s.fixed_clock = false;
            let mut raw = raw_input(SIZE, 1.0, 0, vec![]);
            raw.time = Some(1.0e6);
            s.frame(raw);
            let mut raw = raw_input(SIZE, 1.0, 0, vec![]);
            raw.time = Some(1.0e6 + 60.0);
            s.frame(raw);
        } else {
            s.frame(raw_input(SIZE, 1.0, 0, ev));
        }
        assert_eq!(s.verdict, None);
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// A mod whose file does not read says so on Home, in the list, in World's frame and among the problems, and its
/// folder is a button away.
#[test]
fn a_mod_that_does_not_read_looks_like_one_everywhere() {
    let d = maps("unreadable");
    let zero =
        "overbright-map 1\n\n[prop.add]\nregion = L4RA\nsolid = X\nposition = 0 0 0\nrotation = 0 0 0 0 0 0 0 0 0\n";
    std::fs::create_dir_all(d.join("zero")).unwrap();
    std::fs::write(d.join("zero").join(store::FILE), zero).unwrap();
    let mut s = Studio::new(d.clone(), Some("zero"));
    s.mod_page.set_game(None);
    let m = s.open_mod().unwrap().clone();
    let why = m.unreadable().expect("it does not read").to_string();
    assert!(!m.repairable);
    assert!(m.line().starts_with(&words::does_not_read()), "{}", m.line());
    assert_eq!(m.changes_text(), words::CHANGES_NOT_KNOWN);
    assert_eq!(&s.home_targets()[..2], &[HomeAct::ShowFolder, HomeAct::OpenAMod]);
    assert_eq!(s.problem_lines().len(), 1);
    assert!(s.problem_lines()[0].1.contains(&why));
    assert_eq!(s.counts().map(|c| (c.problems, c.warnings)), Some((1, 0)));
    s.workspace(Workspace::Mod);
    frames(&mut s, SIZE, 1.0, 1);
    assert_eq!(s.mod_page.activate(), Some(super::mod_page::Act::ShowFolder));
    for w in [Workspace::Home, Workspace::World, Workspace::Mod] {
        s.workspace(w);
        let (_, l) = frames(&mut s, SIZE, 1.0, 2);
        assert!(l.problems().is_empty(), "{w:?}: {:?}", l.problems());
    }
    // Mended by hand: read again without a click.
    s.workspace(Workspace::Home);
    std::fs::write(d.join("zero").join(store::FILE), "overbright-map 1\nname = Mended\n").unwrap();
    frames(&mut s, SIZE, 1.0, 2);
    assert_eq!(s.open_mod().unwrap().unreadable(), None);
    assert_eq!(s.open_mod().unwrap().name, "Mended");
    let _ = std::fs::remove_dir_all(&d);
}

/// Home counts every kind of change, and Changes names a car as one.
#[test]
fn home_counts_cars_and_changes_names_them() {
    let d = maps("counts");
    let s = with_a_car(&d);
    let m = s.open_mod().unwrap();
    assert_eq!((m.changes(), m.changes_text().as_str()), (1, "1 car"));
    assert_eq!(m.line(), "1 car · off");
    let c = super::changes::load(&d, FOLDER).unwrap();
    let r = c.rows.iter().find(|r| r.kind == ob_studio::cars::KIND).unwrap();
    assert_eq!(super::changes::item_words(&c, r), ("MYPUG".to_string(), "Car · added".to_string()));
    assert_eq!(super::changes::field_name("copy_of"), "Copy of");
    let _ = std::fs::remove_dir_all(&d);
}
