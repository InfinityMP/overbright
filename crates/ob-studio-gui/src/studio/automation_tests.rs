//! The Automation page on a mod that declares a tool, a template, a form and rules: what it lists, drawn at the review
//! sizes, walked by keyboard and by pad, a tool run only on the second Enter, a template and a form made as one step
//! each, a step copied as a script line and run again, a pasted line run, and the rules' findings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ob_look::legends::InputKind;
use ob_map::tools::map::format::{CollisionEdit, CustomRace, MapMod, RaceKind};
use ob_map::tools::map::store;
use ob_studio::history::{self, History};
use serde_json::json;

use super::Studio;
use super::address::Address;
use super::automation::{Act, Line, What};
use super::matrix;
use super::nav::{Area, Pad};
use super::shot::{frames, raw_input};
use super::workspace::Workspace;

const FOLDER: &str = "harbour";

fn put(dir: &Path, rel: &str, text: &str) {
    let p = dir.join("studio").join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A mod with a sprint race and a tall wall, a tool, a template of its own and two rules; Studio's own folder is empty.
fn maps(name: &str) -> PathBuf {
    let d = ob_testkit::temp_dir(format!("ob-studio-automation-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let dir = d.join(FOLDER);
    std::fs::create_dir_all(&dir).unwrap();
    let edir = store::editor_dir(&d, FOLDER);
    let mut race = CustomRace::new("dash", 4001, RaceKind::Sprint);
    race.name = "Dock dash".into();
    let mut m = MapMod { name: "Harbour".into(), author: "Sam".into(), races: vec![race], ..Default::default() };
    m.collision.push(CollisionEdit::Wall {
        id: "tall".into(),
        region: "L4RA".into(),
        from: glam::Vec3::ZERO,
        to: glam::Vec3::new(30.0, 0.0, 0.0),
        height: 12.0,
        surface: 1,
    });
    let mut h = History::open(&dir, &edir, &[store::FILE], "test", Arc::new(history::disk::Real)).unwrap();
    h.commit("test", "Make the mod", BTreeMap::from([(store::FILE.to_string(), Some(m.write()))])).unwrap();
    h.save().unwrap();
    std::fs::write(d.join("enabled.txt"), format!("{FOLDER}\n")).unwrap();
    put(
        &dir,
        "tools/rename.toml",
        "[tool]\nname = \"Rename the mod\"\nsummary = \"Writes Quay over Harbour.\"\ncommand = [\"sh\", \"-c\", \"sed 's/Harbour/Quay/' \\\"$1\\\" > \\\"$1.new\\\" && mv \\\"$1.new\\\" \\\"$1\\\"\", \"sh\", \"{file}\"]\nwrites = [\"map.obmap\"]\noutput = \"step\"\n",
    );
    put(
        &dir,
        "templates/two-laps.toml",
        "[template]\ntitle = \"Two-lap circuit\"\nsummary = \"A circuit with two laps.\"\nkind = \"race\"\nlabel = \"New circuit {name}\"\nform = \"race\"\n[[op]]\nop = \"new_race\"\ntrack = \"{track}\"\nkind = \"circuit\"\nid = \"{id}\"\n[[op]]\nop = \"rename_race\"\nrace = \"{id}\"\nname = \"{name}\"\n",
    );
    put(&dir, "rules/limits.toml", "[[rule]]\nid = \"low-walls\"\ntitle = \"Walls are at most 8 m tall\"\nmeasure = \"wall.height\"\nmax = 8\n");
    d
}

fn studio(maps: &Path) -> Studio {
    let mut s = Studio::new(maps.to_path_buf(), Some(FOLDER));
    s.automation.studio = maps.join("studio-own");
    s
}

fn open(maps: &Path) -> Studio {
    let mut s = studio(maps);
    s.go(&Address::view(FOLDER, "@automation")).unwrap();
    frames(&mut s, (1280, 800), 1.0, 1);
    s
}

fn key(k: egui::Key) -> egui::Event {
    egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }
}

fn press(s: &mut Studio, k: egui::Key) {
    s.frame(raw_input((1280, 800), 1.0, 0, vec![key(k)]));
}

fn history_of(maps: &Path) -> History {
    History::open_read(&maps.join(FOLDER), &store::editor_dir(maps, FOLDER), ob_studio::MOD_DOCS, Arc::new(history::disk::Real)).unwrap()
}

fn labels(maps: &Path) -> Vec<String> {
    history_of(maps).steps().iter().map(|s| s.label.clone()).collect()
}

/// Wait for the command the page started (it runs on a thread of its own).
fn settle(s: &mut Studio) {
    let until = Instant::now() + Duration::from_secs(20);
    while s.automation.is_running() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
        frames(s, (1280, 800), 1.0, 1);
    }
    frames(s, (1280, 800), 1.0, 2);
    assert!(!s.automation.is_running(), "the command did not finish");
}

fn focus_on(s: &mut Studio, line: Line) {
    let at = s.automation.lines().iter().position(|l| *l == line).unwrap_or_else(|| panic!("{line:?} is not a row: {:?}", s.automation.lines()));
    s.automation.focus = at;
}

fn act(s: &mut Studio, a: Option<Act>) {
    if let Some(a) = a {
        s.automation_act(a);
    }
}

#[test]
fn ctrl_u_opens_the_page_and_it_lists_what_the_mod_declares() {
    let d = maps("lists");
    let mut s = studio(&d);
    s.frame(raw_input((1280, 800), 1.0, 0, vec![egui::Event::Key {
        key: egui::Key::U,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers { ctrl: true, command: true, ..Default::default() },
    }]));
    assert_eq!(s.nav.workspace, Workspace::Automation);
    assert_eq!(s.address().to_string(), format!("ob://{FOLDER}/@automation"));
    let data = s.automation.data.clone().unwrap();
    assert_eq!(data.tools.items.len(), 1);
    let templates: Vec<&str> = data.templates.items.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(templates, ["circuit", "sprint", "two-laps"], "the built-in templates and the mod's");
    assert_eq!(data.forms.items.len(), 1);
    assert_eq!(data.rules.items.len(), 1);
    // Rows: the tool, three templates, the race form on the one race, the rules, the step, the pasted line and its button.
    let lines = s.automation.lines();
    assert!(lines.contains(&Line::Tool(0)) && lines.contains(&Line::Form(0, Some(0))), "{lines:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn drawn_at_the_review_sizes_inside_the_page() {
    let d = maps("draw");
    let drawn = matrix::page(
        "automation page",
        2,
        |_, _| open(&d),
        |s, l, size, input| {
            let last = &s.automation.last;
            let mut p = matrix::inside_view(l, &last.rows);
            if last.rows.len() < 3 {
                p.push(format!("{}: {} rows drawn", size.label(), last.rows.len()));
            }
            if last.focus.is_some() != (input != InputKind::Mouse) {
                p.push("the focus ring does not follow the input".into());
            }
            p
        },
    );
    assert!(drawn >= 12, "{drawn}");
    let _ = std::fs::remove_dir_all(&d);
}

#[cfg(unix)]
#[test]
fn a_tool_runs_only_on_the_second_enter_and_its_step_is_one_undo_step() {
    let d = maps("tool");
    let mut s = open(&d);
    focus_on(&mut s, Line::Tool(0));
    press(&mut s, egui::Key::Enter);
    // The first Enter asks: nothing ran, and the page says what the tool may do.
    assert_eq!(s.automation.armed.as_deref(), Some("rename"));
    assert!(!s.automation.is_running());
    assert_eq!(labels(&d), ["Make the mod"]);
    // Moving away takes the question back.
    press(&mut s, egui::Key::ArrowDown);
    assert_eq!(s.automation.armed, None);
    press(&mut s, egui::Key::ArrowUp);
    press(&mut s, egui::Key::Enter);
    press(&mut s, egui::Key::Enter);
    settle(&mut s);
    assert_eq!(labels(&d), ["Make the mod", "Rename the mod"], "{:?} {:?}", s.automation.note, s.automation.output);
    assert!(history_of(&d).doc(store::FILE).unwrap().contains("Quay"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_template_opens_the_form_editor_and_makes_one_step() {
    let d = maps("template");
    let mut s = open(&d);
    let tpl = s.automation.data.as_ref().unwrap().templates.items.iter().position(|t| t.id == "two-laps").unwrap();
    focus_on(&mut s, Line::Template(tpl));
    press(&mut s, egui::Key::Enter);
    let e = s.automation.edit.clone().expect("the form editor is open");
    assert_eq!(e.what, What::Template("two-laps".into()));
    assert_eq!(e.fields.len(), 4, "the race form's fields");
    assert!(e.problems.is_empty());
    // An id that is no id: the field says why and nothing is made.
    s.automation.edit.as_mut().unwrap().values.insert("id".into(), json!("Bad Id"));
    s.automation.edit.as_mut().unwrap().check();
    assert!(s.automation.edit.as_ref().unwrap().problems.contains_key("id"));
    // ↓ to the Id field, Enter types, the text is replaced, Enter keeps it.
    press(&mut s, egui::Key::ArrowDown);
    assert_eq!(s.automation.focus, 1);
    press(&mut s, egui::Key::Enter);
    assert!(s.automation.is_typing());
    s.automation.typing = Some("quay-run".into());
    press(&mut s, egui::Key::Enter);
    assert!(!s.automation.is_typing());
    assert!(s.automation.edit.as_ref().unwrap().problems.is_empty());
    // A number that is no number stays in its row, with why.
    press(&mut s, egui::Key::ArrowDown);
    press(&mut s, egui::Key::Enter);
    s.automation.typing = Some("many".into());
    press(&mut s, egui::Key::Enter);
    assert!(s.automation.is_typing(), "the row is not left with a value that is not a number");
    assert!(s.automation.note.as_ref().unwrap().1.contains("not a whole number"), "{:?}", s.automation.note);
    press(&mut s, egui::Key::Escape);
    assert!(s.automation.edit.is_some(), "Esc leaves the text first");
    // Laps with ← →: a step on, kept inside the form's limits.
    press(&mut s, egui::Key::ArrowDown);
    assert_eq!(s.automation.focus, 3);
    press(&mut s, egui::Key::ArrowRight);
    assert_eq!(s.automation.edit.as_ref().unwrap().values["laps"], json!(3));
    press(&mut s, egui::Key::ArrowDown);
    press(&mut s, egui::Key::Enter);
    settle(&mut s);
    assert_eq!(labels(&d).len(), 2, "{:?}", s.automation.note);
    assert!(s.automation.edit.is_none(), "the editor closes when the step is made");
    let made = history_of(&d);
    let map = MapMod::parse(made.doc(store::FILE).unwrap()).unwrap();
    let r = map.races.iter().find(|r| r.id == "quay-run").expect("the race is there");
    assert_eq!((r.kind, r.name.as_str()), (RaceKind::Circuit, "My race"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_form_editor_edits_a_race_and_esc_goes_back() {
    let d = maps("form");
    let mut s = open(&d);
    focus_on(&mut s, Line::Form(0, Some(0)));
    press(&mut s, egui::Key::Enter);
    let e = s.automation.edit.clone().unwrap();
    assert_eq!(e.what, What::Race { form: "race".into(), race: "dash".into() });
    assert_eq!(e.values["name"], json!("Dock dash"), "the form starts from the race's own values");
    // Esc leaves the editor and puts the focus back on the row it was opened from.
    press(&mut s, egui::Key::Escape);
    assert!(s.automation.edit.is_none());
    assert_eq!(s.automation.line(), Some(Line::Form(0, Some(0))));
    press(&mut s, egui::Key::Enter);
    press(&mut s, egui::Key::Enter);
    s.automation.typing = Some("Quay dash".into());
    press(&mut s, egui::Key::Enter);
    focus_on_edit_button(&mut s);
    press(&mut s, egui::Key::Enter);
    settle(&mut s);
    let map = MapMod::parse(history_of(&d).doc(store::FILE).unwrap()).unwrap();
    assert_eq!(map.races[0].name, "Quay dash", "{:?}", s.automation.note);
    assert_eq!(labels(&d).len(), 2);
    let _ = std::fs::remove_dir_all(&d);
}

fn focus_on_edit_button(s: &mut Studio) {
    s.automation.focus = s.automation.edit.as_ref().unwrap().button();
}

#[test]
fn a_step_is_copied_as_a_line_and_runs_again_and_a_pasted_line_runs() {
    let d = maps("script");
    // Make a step the way the command line does.
    let (code, lines) = ob_studio::cli::run_for_window(&["race", "set", "--mod", &d.join(FOLDER).to_string_lossy(), "--race", "dash", "--name", "Quay dash"]);
    assert_eq!(code, 0, "{lines:?}");
    let mut s = open(&d);
    let steps = s.automation.data.as_ref().unwrap().steps.clone();
    assert_eq!(steps[0].label, "Rename race");
    assert!(steps[0].line.is_some(), "{steps:?}");
    assert!(steps[1].line.is_none(), "the step made without a command has no line");
    focus_on(&mut s, Line::Step(0));
    let Some(Act::Copy(line)) = s.automation.activate() else { panic!("Enter copies first") };
    assert!(line.starts_with("overbright-studio-cli race set ") && line.contains("Quay dash"), "{line}");
    // The step with no line says so.
    focus_on(&mut s, Line::Step(1));
    assert_eq!(s.automation.activate(), None);
    assert!(s.automation.note.as_ref().unwrap().1.contains("No command line"));
    // → chooses Run again: the line runs as a new step (an unchanged edit makes none).
    focus_on(&mut s, Line::Step(0));
    press(&mut s, egui::Key::ArrowRight);
    assert_eq!(s.automation.choice, 1);
    // A pasted line: typed into its row, then run as one step.
    focus_on(&mut s, Line::Pasted);
    press(&mut s, egui::Key::Enter);
    s.automation.typing = Some(line.replace("Quay dash", "Pier dash"));
    press(&mut s, egui::Key::Enter);
    focus_on(&mut s, Line::RunPasted);
    press(&mut s, egui::Key::Enter);
    settle(&mut s);
    let map = MapMod::parse(history_of(&d).doc(store::FILE).unwrap()).unwrap();
    assert_eq!(map.races[0].name, "Pier dash", "{:?} {:?}", s.automation.note, s.automation.output);
    assert_eq!(labels(&d).len(), 3);
    // A line that is no edit is refused with why.
    focus_on(&mut s, Line::Pasted);
    press(&mut s, egui::Key::Enter);
    s.automation.typing = Some("pack export --to /tmp/nowhere".into());
    press(&mut s, egui::Key::Enter);
    focus_on(&mut s, Line::RunPasted);
    press(&mut s, egui::Key::Enter);
    settle(&mut s);
    assert!(s.automation.note.as_ref().unwrap().1.contains("not an edit"), "{:?}", s.automation.note);
    assert_eq!(labels(&d).len(), 3);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_rules_run_from_the_page_and_list_what_they_find() {
    let d = maps("rules");
    let mut s = open(&d);
    focus_on(&mut s, Line::RunRules);
    press(&mut s, egui::Key::Enter);
    frames(&mut s, (1280, 800), 1.0, 2);
    let out: Vec<String> = s.automation.output.iter().map(|(_, t)| t.clone()).collect();
    assert!(out.iter().any(|t| t.contains("tall is 12 m")), "{out:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn pad_walks_the_rows_and_a_does_what_enter_does() {
    let d = maps("pad");
    let mut s = open(&d);
    for _ in 0..5 {
        s.pad(Pad::Down, InputKind::Xbox);
    }
    assert_eq!(s.automation.focus, 5);
    s.pad(Pad::Up, InputKind::Xbox);
    assert_eq!(s.automation.focus, 4);
    focus_on(&mut s, Line::Template(0));
    s.pad(Pad::A, InputKind::Xbox);
    assert!(s.automation.edit.is_some(), "A opens the form editor");
    s.pad(Pad::Down, InputKind::Xbox);
    s.pad(Pad::Right, InputKind::Xbox);
    s.pad(Pad::B, InputKind::Xbox);
    assert!(s.automation.edit.is_none(), "B goes back");
    let (_, l) = frames(&mut s, (1024, 768), 1.0, 1);
    assert!(l.legend.is_some(), "the pad brings the legend row");
    assert_eq!(s.nav.area, Area::View);
    let _ = std::fs::remove_dir_all(&d);
}
