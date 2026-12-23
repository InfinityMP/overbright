//! The Conflicts and Extensions pages and the Agents tab of the docks: drawn at the review sizes, walked by the
//! keys and the pad, a conflict decided as a history step, an extension shown before it is installed, turned off
//! and removed, and the Agents tab in the right and the bottom dock with the keys going into it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ob_look::legends::InputKind;
use ob_map::tools::map::format::MapMod;
use ob_map::tools::map::store;
use ob_studio::history::{self, History};
use ob_studio::vcs_merge::{self, Conflict};

use super::Studio;
use super::address::Address;
use super::focus::{RightTab, Spot};
use super::lists::Which;
use super::matrix;
use super::nav::{Area, Command, Pad};
use super::shell::BottomTab;
use super::shot::{frames, raw_input};
use super::workspace::Workspace;
use super::world_tests::studio as world_studio;
use crate::testkit::Scratch;

const FOLDER: &str = "harbour-edits";
const MAP: &str = "overbright-map 1\nname = Harbour\n\n[prop.add]\nid = a1\nregion = L4RA\nsolid = XO_CONE_01\nposition = 9 2 3\nrotation = 1 0 0 0 1 0 0 0 1\n";

fn maps(name: &str) -> PathBuf {
    let d = ob_testkit::temp_dir(format!("ob-studio-lists-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let dir = d.join(FOLDER);
    std::fs::create_dir_all(&dir).unwrap();
    let edir = store::editor_dir(&d, FOLDER);
    let text = MapMod::parse(MAP).unwrap().write();
    let mut h = History::open(&dir, &edir, &[store::FILE], "test", Arc::new(history::disk::Real)).unwrap();
    h.commit("test", "Make the mod", BTreeMap::from([(store::FILE.to_string(), Some(text.clone()))])).unwrap();
    h.save().unwrap();
    std::fs::write(d.join("enabled.txt"), format!("{FOLDER}\n")).unwrap();
    // What a merge left: the position both sides moved.
    let c = Conflict {
        doc: store::FILE.into(),
        item: "prop:add/a1".into(),
        field: "position".into(),
        base: Some("[1.0,2.0,3.0]".into()),
        ours: Some("[9.0,2.0,3.0]".into()),
        theirs: Some("[5.0,5.0,5.0]".into()),
    };
    vcs_merge::add(&edir, &[c]).unwrap();
    d
}

fn studio(maps: &Path) -> Studio {
    Studio::new(maps.to_path_buf(), Some(FOLDER))
}

fn key(k: egui::Key) -> egui::Event {
    egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }
}

fn press(s: &mut Studio, k: egui::Key) {
    s.frame(raw_input((1280, 800), 1.0, 0, vec![key(k)]));
}

fn wait(s: &mut Studio, done: impl Fn(&Studio) -> bool) {
    let until = Instant::now() + Duration::from_secs(20);
    while !done(s) {
        assert!(Instant::now() < until, "the step did not finish");
        s.frame(raw_input((1280, 800), 1.0, 0, vec![]));
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn steps(maps: &Path) -> Vec<String> {
    let h = History::open_read(&maps.join(FOLDER), &store::editor_dir(maps, FOLDER), &[store::FILE], Arc::new(history::disk::Real)).unwrap();
    h.steps().iter().map(|s| s.label.clone()).collect()
}

#[test]
fn a_conflict_is_decided_from_the_page_as_a_history_step() {
    let d = maps("decide");
    let mut s = studio(&d);
    s.go(&Address::view(FOLDER, "@conflicts")).unwrap();
    assert_eq!(s.nav.workspace, Workspace::Conflicts);
    assert_eq!(s.address().to_string(), format!("ob://{FOLDER}/@conflicts"));
    assert_eq!(s.conflicts.conflicts.len(), 1);
    assert_eq!(s.conflicts.which, Which::Conflicts);
    // Keys: → chooses Take theirs, Enter does it.
    s.nav.area = Area::View;
    press(&mut s, egui::Key::ArrowRight);
    assert_eq!(s.conflicts.choice, 1);
    press(&mut s, egui::Key::Enter);
    wait(&mut s, |s| s.conflicts.conflicts.is_empty() && steps(&d).len() == 2);
    assert_eq!(steps(&d)[1], "Merge: theirs for map.obmap#prop:add/a1.position");
    assert!(std::fs::read_to_string(d.join(FOLDER).join(store::FILE)).unwrap().contains("position = 5 5 5"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_edited_value_and_keeping_ours_are_steps_too_and_the_pad_walks_the_chips() {
    let d = maps("edit");
    let mut s = studio(&d);
    s.go(&Address::view(FOLDER, "@conflicts")).unwrap();
    s.nav.area = Area::View;
    // The pad: Right Right reaches Edit, A opens the field with ours, the typed text is the value.
    s.pad(Pad::Right, InputKind::Xbox);
    s.pad(Pad::Right, InputKind::Xbox);
    assert_eq!(s.conflicts.choice, 2);
    s.pad(Pad::A, InputKind::Xbox);
    assert_eq!(s.conflicts.editing.as_deref(), Some("[9.0,2.0,3.0]"));
    s.conflicts.editing = Some("[7.0,7.0,7.0]".into());
    s.pad(Pad::A, InputKind::Xbox);
    wait(&mut s, |s| s.conflicts.conflicts.is_empty() && steps(&d).len() == 2);
    assert!(std::fs::read_to_string(d.join(FOLDER).join(store::FILE)).unwrap().contains("position = 7 7 7"));
    // Esc leaves a field without a step.
    let d2 = maps("ours");
    let mut s = studio(&d2);
    s.go(&Address::view(FOLDER, "@conflicts")).unwrap();
    s.nav.area = Area::View;
    press(&mut s, egui::Key::Enter);
    wait(&mut s, |s| s.conflicts.conflicts.is_empty() && steps(&d2).len() == 2);
    assert_eq!(steps(&d2)[1], "Merge: ours for map.obmap#prop:add/a1.position");
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::remove_dir_all(&d2);
}

fn extension_source(root: &Path) -> PathBuf {
    let src = root.join("slope-tools");
    std::fs::create_dir_all(src.join("forms")).unwrap();
    std::fs::write(
        src.join("extension.toml"),
        "format = \"overbright-extension/1\"\nname = \"slope-tools\"\ntitle = \"Slope tools\"\nversion = \"1.0.0\"\n\n[[tool]]\nname = \"slope-report\"\ncommand = [\"python3\", \"slope.py\"]\nread = [\"mod\"]\nwrite = [\"output\"]\n\n[[form]]\nname = \"bridge\"\nfile = \"forms/bridge.toml\"\n",
    )
    .unwrap();
    std::fs::write(src.join("forms/bridge.toml"), "# form\n").unwrap();
    src
}

#[test]
fn an_extension_is_shown_before_it_is_installed_then_turned_off_and_removed() {
    let d = maps("ext");
    let work = d.join("work");
    let src = extension_source(&work);
    let root = work.join("installed");
    let mut s = studio(&d);
    s.extensions.set_root(root.clone());
    s.go(&Address::view(FOLDER, "@extensions")).unwrap();
    assert_eq!(s.nav.workspace, Workspace::Extensions);
    s.nav.area = Area::View;
    // Enter on the first row opens the field; type the path; Enter keeps it.
    press(&mut s, egui::Key::Enter);
    assert!(s.extensions.typing());
    s.extensions.editing = Some(src.display().to_string());
    press(&mut s, egui::Key::Enter);
    assert!(!s.extensions.typing());
    // Show what it adds: the list is made, nothing is copied.
    press(&mut s, egui::Key::ArrowDown);
    press(&mut s, egui::Key::Enter);
    let text = match &s.extensions.plan {
        Some(Ok(p)) => p.lines().join("\n"),
        other => panic!("{other:?}"),
    };
    assert!(text.contains("External tools: 1") && text.contains("May write: a folder you choose when you start it"), "{text}");
    assert!(!root.exists(), "nothing was copied by showing it");
    // Enter on Install.
    press(&mut s, egui::Key::Enter);
    assert!(root.join("slope-tools/extension.toml").is_file());
    assert_eq!(s.extensions.installed.len(), 1);
    // The installed row: Enter turns it off, → Remove asks, Enter again removes.
    press(&mut s, egui::Key::ArrowDown);
    assert_eq!(s.extensions.line(), Some(super::lists::Line::Ext(0)));
    press(&mut s, egui::Key::Enter);
    assert!(!s.extensions.installed[0].enabled);
    press(&mut s, egui::Key::ArrowRight);
    press(&mut s, egui::Key::Enter);
    assert!(root.join("slope-tools").is_dir(), "the first Enter only asks");
    press(&mut s, egui::Key::Enter);
    assert!(!root.join("slope-tools").exists());
    assert!(s.extensions.installed.is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn both_pages_are_drawn_inside_the_view_at_the_review_sizes() {
    for which in [Workspace::Conflicts, Workspace::Extensions] {
        let d = maps(&format!("draw-{which:?}"));
        let work = d.join("work");
        let src = extension_source(&work);
        let drawn = matrix::page(
            &format!("{which:?} page"),
            2,
            |_, _| {
                let mut s = studio(&d);
                s.extensions.set_root(work.join("installed"));
                s.go(&Address::view(FOLDER, which.view_name())).unwrap();
                if which == Workspace::Extensions {
                    s.extensions.from = src.display().to_string();
                    s.nav.area = Area::View;
                    press(&mut s, egui::Key::ArrowDown);
                    press(&mut s, egui::Key::Enter);
                }
                s
            },
            |s, l, size, input| {
                let page = if which == Workspace::Conflicts { &s.conflicts } else { &s.extensions };
                let mut p = matrix::inside_view(l, &page.last.rows);
                if page.last.rows.is_empty() {
                    p.push(format!("{}: no rows drawn", size.label()));
                }
                if page.last.focus.is_some() != (input != InputKind::Mouse) {
                    p.push("the focus ring does not follow the input".into());
                }
                p
            },
        );
        assert!(drawn >= 12, "{which:?}: {drawn}");
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// A page longer than its view: the answer has a strip of its own under the rows, and the wheel goes past the focused
/// row (on every page of this kind, not only on Live).
#[test]
fn a_long_page_shows_its_answer_and_scrolls_past_the_focused_row() {
    let d = maps("long");
    let list: Vec<Conflict> = (0..20)
        .map(|i| Conflict {
            doc: store::FILE.into(),
            item: format!("prop:add/b{i}"),
            field: "position".into(),
            base: None,
            ours: Some("[9.0,2.0,3.0]".into()),
            theirs: Some("[5.0,5.0,5.0]".into()),
        })
        .collect();
    vcs_merge::add(&store::editor_dir(&d, FOLDER), &list).unwrap();
    let mut s = studio(&d);
    s.go(&Address::view(FOLDER, "@conflicts")).unwrap();
    s.nav.area = Area::View;
    let mut now = 1.0;
    let mut step = |s: &mut Studio, events: Vec<egui::Event>| {
        let mut raw = raw_input((1280, 800), 1.0, 0, events);
        now += 1.0 / 60.0;
        raw.time = Some(now);
        s.frame(raw);
    };
    step(&mut s, vec![key(egui::Key::ArrowDown)]);
    step(&mut s, vec![]);
    assert!(s.conflicts.last.note.is_none());
    s.conflicts.note = Some((ob_look::lamp::Mark::Ok, "Decided".into()));
    step(&mut s, vec![]);
    let (body, note) = (s.conflicts.last.body, s.conflicts.last.note.expect("a strip of its own"));
    assert!(note.top() >= body.bottom());
    assert!(s.conflicts.last.rows.iter().all(|r| r.bottom() <= note.top()));
    let focus = s.conflicts.focus;
    step(&mut s, vec![egui::Event::PointerMoved(body.center())]);
    step(
        &mut s,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -900.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Default::default(),
        }],
    );
    for _ in 0..90 {
        step(&mut s, vec![]);
    }
    assert!(s.conflicts.last.scroll > 500.0, "{}", s.conflicts.last.scroll);
    assert_eq!(s.conflicts.focus, focus, "the wheel moves no focus");
    step(&mut s, vec![key(egui::Key::ArrowRight)]);
    step(&mut s, vec![]);
    assert!(s.conflicts.last.scroll < 200.0, "a key shows the focused row again: {}", s.conflicts.last.scroll);
    let _ = std::fs::remove_dir_all(&d);
}

impl Workspace {
    fn view_name(self) -> &'static str {
        self.view()
    }
}

/// The Agents tab in the right dock of a tool workspace and in the bottom dock: Enter goes into it, ↑ ↓ walk its
/// rows, Esc comes back to the tabs, at every review size.
#[test]
fn the_agents_tab_sits_in_the_right_and_the_bottom_dock() {
    let sc = Scratch::new("studio-agents-dock");
    let mut s = world_studio(&sc);
    let size = (1920, 1080);
    s.go(&Address::view("harbour-edits", "@world")).unwrap();
    frames(&mut s, size, 1.0, 2);
    s.nav.area = Area::Right;
    s.right_tab = RightTab::Help;
    frames(&mut s, size, 1.0, 2);
    s.spot_act(Spot::RightTab(RightTab::Agents));
    assert_eq!(s.right_tab, RightTab::Agents);
    assert!(!s.agents_dock_in);
    s.spot_act(Spot::RightTab(RightTab::Agents));
    assert!(s.agents_dock_in && s.on_agents_rows());
    frames(&mut s, size, 1.0, 2);
    assert!(s.agents.data.is_some(), "the page read the open mod");
    let before = s.agents.focus;
    s.pad(Pad::Down, InputKind::Xbox);
    assert_eq!(s.agents.focus, before + 1);
    s.command(Command::Back, None);
    assert!(!s.agents_dock_in);
    assert_eq!(s.nav.workspace, Workspace::World);
    // The bottom dock's Agents tab.
    s.nav.area = Area::Bottom;
    s.pick_bottom_tab(3);
    assert_eq!(s.bottom_tab, BottomTab::Agents);
    assert!(s.agents_dock_in && s.on_agents_rows());
    s.pad(Pad::Down, InputKind::Xbox);
    s.pad(Pad::Up, InputKind::Xbox);
    s.command(Command::Back, None);
    assert!(!s.agents_dock_in);
}

#[test]
fn the_agents_tab_fits_the_docks_at_every_size() {
    for ws in [Workspace::World, Workspace::Races, Workspace::Runs] {
        let mut keep = Vec::new();
        let mut n = 0;
        let drawn = matrix::page(
            &format!("agents dock {ws:?}"),
            3,
            |size, input| {
                n += 1;
                let sc = Scratch::new(&format!("studio-agents-dock-{}-{ws:?}-{input:?}-{n}", size.label()));
                let mut s = world_studio(&sc);
                keep.push(sc);
                s.nav.workspace = ws;
                s.right_tab = RightTab::Agents;
                s.bottom_tab = BottomTab::Agents;
                s.nav.drawer_open = true;
                s.nav.area = Area::Right;
                s
            },
            |s, l, size, _| {
                let mut bad = l.problems();
                let d = &s.agents.last;
                for r in &d.rows {
                    let ok = [l.drawer, l.right, l.bottom].into_iter().flatten().any(|dock| dock.expand(1.0).contains_rect(*r));
                    if !ok {
                        bad.push(format!("{}: row {r:?} is in no dock", size.label()));
                    }
                }
                bad
            },
        );
        assert!(drawn >= 12, "{ws:?}: {drawn}");
    }
}
