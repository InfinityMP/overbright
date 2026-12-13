//! The window gaps closed after 0.7.1: Data and Changes reachable, Repair, Convert and the edit report in the
//! window, and the Browser in the right dock of every tool workspace.

use std::path::PathBuf;

use ob_look::legends::InputKind;

use super::Studio;
use super::focus::{RightTab, Spot};
use super::layout::Dock;
use super::matrix;
use super::mod_page::{Act, Line};
use super::nav::{Area, Command, Pad};
use super::shell::{HomeAct, PLACES};
use super::shot::frames;
use super::workspace::Workspace;
use super::world_tests::studio as world_studio;
use crate::testkit::Scratch;
use ob_studio::history;
use ob_studio::history::History;
use ob_map::tools::map::format::MapMod;
use ob_map::tools::map::store;

const BROKEN: &str = "overbright-map 1\nname = Broken\n\n[race]\nid = s1\ntrack = 4001\nmode = sprint\nlaps = 3\n";

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-studio-gaps-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A mods folder with one mod a writer bug left unreadable (a sprint with three laps), which has a safe repair.
fn damaged(name: &str) -> PathBuf {
    let d = temp(name);
    std::fs::create_dir_all(d.join("broken")).unwrap();
    std::fs::write(d.join("broken").join(store::FILE), BROKEN).unwrap();
    d
}

/// `modpack report` and `convert` unpack packs into the asset cache, which would be the player's: this test binary's
/// own, once (as the command line's tests do).
fn private_cache() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let d = std::env::temp_dir().join(format!("ob-studio-gaps-cache-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::mem::forget(ob_core::cache::override_dir(d));
    });
    let dir = ob_core::cache::dir().expect("the cache is on");
    assert!(dir.starts_with(std::env::temp_dir()), "not the player's cache: {}", dir.display());
}

#[test]
fn home_lists_every_place() {
    let listed: Vec<Workspace> = PLACES.to_vec();
    // Conflicts and Extensions are reached from the Go menu, Ctrl+M and Ctrl+H (the Mod page's Version control row
    // says when conflicts wait); Home lists the places that make or look at things.
    let on_the_mod_page = [Workspace::Conflicts, Workspace::Extensions];
    for w in Workspace::ALL.into_iter().chain(Workspace::PAGES) {
        assert!(
            w == Workspace::Home || on_the_mod_page.contains(&w) || listed.contains(&w),
            "{w:?} is not in Home's list of places"
        );
    }
    // With the room, every one of them is a control on Home (so the keys and the pad reach it).
    let d = damaged("places");
    std::fs::create_dir_all(d.join("ok")).unwrap();
    std::fs::write(d.join("ok").join(store::FILE), "overbright-map 1\nname = Ok\n").unwrap();
    let mut s = Studio::new(d.clone(), Some("ok"));
    frames(&mut s, (1920, 1200), 1.25, 3);
    let on_home: Vec<Workspace> = s
        .home_targets()
        .into_iter()
        .filter_map(|a| if let HomeAct::Place(w) = a { Some(w) } else { None })
        .collect();
    for w in [Workspace::Browser, Workspace::Runs, Workspace::Data, Workspace::Changes, Workspace::Mod] {
        assert!(on_home.contains(&w), "{w:?} not on Home: {on_home:?}");
    }
    // Going there by the key or the pad works as for the others.
    s.home_act(HomeAct::Place(Workspace::Data));
    assert_eq!(s.nav.workspace, Workspace::Data);
    s.home_act(HomeAct::Place(Workspace::Changes));
    assert_eq!(s.nav.workspace, Workspace::Changes);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_damaged_mod_is_repaired_in_the_window_as_one_step() {
    let d = damaged("repair");
    let mut s = Studio::new(d.clone(), Some("broken"));
    let m = s.open_mod().unwrap().clone();
    assert!(m.repairable, "{m:?}");
    // No command-line hint in the window.
    let super::home::Saved::Error(why) = &m.saved else { panic!("{m:?}") };
    assert!(!why.contains("overbright-studio-cli") && why.contains("does not read"), "{why}");
    // Home's card offers Repair first, and the Mod page the same button.
    assert_eq!(s.home_targets()[0], HomeAct::Repair);
    s.workspace(Workspace::Mod);
    assert!(s.mod_page.repairable);
    assert_eq!(s.mod_page.activate(), Some(Act::Repair));
    for size in [(960, 600), (1920, 1080)] {
        let (_, l) = frames(&mut s, size, 1.0, 2);
        assert!(l.problems().is_empty(), "{:?}", l.problems());
    }
    s.mod_act(Act::Repair);
    let report = s.repair_report.clone().expect("the report");
    assert_eq!(report.0, ob_look::lamp::Mark::Ok, "{report:?}");
    assert!(!s.open_mod().unwrap().repairable);
    assert_eq!(s.open_mod().unwrap().saved, super::home::Saved::Saved);
    let text = std::fs::read_to_string(d.join("broken").join(store::FILE)).unwrap();
    assert!(MapMod::parse(&text).is_ok());
    // One undo step, named Repair mod.
    let edir = store::editor_dir(&d, "broken");
    let h = History::open_read(&d.join("broken"), &edir, ob_studio::MOD_DOCS, std::sync::Arc::new(history::disk::Real)).unwrap();
    assert_eq!(h.steps().iter().filter(|s| s.label == "Repair mod").count(), 1, "{:?}", h.steps());
    // Home says what it did.
    s.workspace(Workspace::Home);
    let (_, l) = frames(&mut s, (1920, 1080), 1.0, 2);
    assert!(l.problems().is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_mod_with_no_safe_repair_offers_none() {
    let d = temp("norepair");
    std::fs::create_dir_all(d.join("zero")).unwrap();
    let zero = "overbright-map 1\n\n[prop.add]\nregion = L4RA\nsolid = X\nposition = 0 0 0\nrotation = 0 0 0 0 0 0 0 0 0\n";
    std::fs::write(d.join("zero").join(store::FILE), zero).unwrap();
    let mut s = Studio::new(d.clone(), Some("zero"));
    assert!(!s.open_mod().unwrap().repairable);
    assert_ne!(s.home_targets()[0], HomeAct::Repair);
    s.repair_open();
    assert!(s.repair_report.is_none());
    assert_eq!(std::fs::read_to_string(d.join("zero").join(store::FILE)).unwrap(), zero);
    frames(&mut s, (1280, 800), 1.0, 2);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn convert_and_the_edit_report_work_in_the_window() {
    private_cache();
    let d = temp("convert");
    let sc = std::env::temp_dir().join(format!("ob-studio-gaps-convert-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&sc);
    std::fs::create_dir_all(d.join("old-mod")).unwrap();
    std::fs::write(d.join("old-mod").join(store::FILE), "overbright-map 1\nname = Old mod\nauthor = Sam\n").unwrap();
    let zip = sc.join("old-mod.zip");
    std::fs::create_dir_all(&sc).unwrap();
    ob_studio::share::export(&d, "old-mod", &zip, false).unwrap();
    let mut s = Studio::new(d.clone(), Some("old-mod"));
    s.workspace(Workspace::Mod);
    s.mod_page.set_game(None);
    s.mod_page.convert_into = sc.join("packs");
    // Nothing named: said, nothing written.
    assert_eq!(s.mod_page.line(), Line::Name);
    s.mod_act(Act::Convert);
    assert_eq!(s.mod_page.note.as_ref().unwrap().0, ob_look::lamp::Mark::Error);
    s.mod_page.convert_from = zip.display().to_string();
    s.mod_act(Act::Convert);
    let note = s.mod_page.note.clone().unwrap();
    assert_eq!(note.0, ob_look::lamp::Mark::Ok, "{note:?}");
    let made: Vec<_> = std::fs::read_dir(sc.join("packs")).unwrap().flatten().collect();
    assert!(made.iter().any(|e| e.file_name().to_string_lossy().ends_with(".obpk")), "{made:?}");
    // The edit report of the open mod: shown as lines, the scratch pack removed after.
    s.mod_page.report_open = true;
    s.mod_act(Act::Report);
    let rep = s.mod_page.report.clone().expect("the report");
    assert!(rep.first().is_some_and(|l| l.starts_with("Edit report: ")), "{rep:?}");
    assert!(!d.join("old-mod").join(store::EDITOR_DIR).join("report").exists());
    for size in [(960, 600), (1280, 800), (1920, 1080)] {
        let (_, l) = frames(&mut s, size, 1.0, 2);
        assert!(l.problems().is_empty(), "{:?}", l.problems());
    }
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::remove_dir_all(&sc);
}

#[test]
fn convert_refuses_the_game_folder() {
    // The command line's own rule (`modpack convert` through the window's runner): a game folder is neither the
    // old mod nor where the pack goes.
    let game = temp("game");
    std::fs::create_dir_all(game.join("GLOBAL")).unwrap();
    let to = game.join("packs").display().to_string();
    let from = game.display().to_string();
    let elsewhere = temp("elsewhere").display().to_string();
    let run = |from: &str, to: &str| ob_studio::cli::run_for_window(&["modpack", "convert", "--from", from, "--to", to, "--game", &game.display().to_string()]);
    let (code, lines) = run(&elsewhere, &to);
    assert_ne!(code, ob_studio::cli::OK, "{lines:?}");
    assert!(lines.join(" ").contains("game's own folder"), "{lines:?}");
    let (code, lines) = run(&from, &elsewhere);
    assert_ne!(code, ob_studio::cli::OK, "{lines:?}");
    assert!(lines.join(" ").contains("game's own folder"), "{lines:?}");
    assert!(!game.join("packs").exists());
    let _ = std::fs::remove_dir_all(&game);
}

/// The Browser tab in the right dock of World, Races, Runs and Mod, at the review sizes with the mouse, the keys and the
/// pad: its search, chips and rows lie inside the dock (or the drawer), none over another part.
#[test]
fn the_browser_dock_fits_every_tool_workspace_at_every_size() {
    for ws in [Workspace::World, Workspace::Races, Workspace::Runs, Workspace::Mod] {
        let mut keep = Vec::new();
        let mut n = 0;
        let drawn = matrix::page(
            &format!("browser dock {ws:?}"),
            3,
            |size, input| {
                n += 1;
                let sc = Scratch::new(&format!("studio-dock-{}-{ws:?}-{input:?}-{n}", size.label()));
                let mut s = world_studio(&sc);
                keep.push(sc);
                s.nav.workspace = ws;
                s.right_tab = RightTab::Browser;
                // The drawer is open where the dock is one.
                s.nav.drawer_open = true;
                s.nav.area = Area::Right;
                s
            },
            |s, l, size, _| {
                let mut bad = l.problems();
                let dock = l.drawer.or_else(|| matches!(l.right_dock, Dock::Open(_)).then_some(l.right).flatten());
                let d = &s.browser.last;
                match (dock, d.search) {
                    (Some(dock), Some(search)) => {
                        let inside = dock.expand(1.0);
                        for r in d.chips.iter().chain(&d.rows).chain(d.viewer.iter()).chain(std::iter::once(&search)) {
                            if !inside.contains_rect(*r) {
                                bad.push(format!("{}: {r:?} outside the dock {dock:?}", size.label()));
                            }
                        }
                        if d.area_button.is_some() {
                            bad.push("the dock has no title line, so no Export area button".into());
                        }
                    }
                    (Some(_), None) => bad.push(format!("{}: the dock is open but the Browser was not drawn", size.label())),
                    _ => {}
                }
                bad
            },
        );
        assert!(drawn >= 12, "{ws:?}: {drawn}");
    }
}

#[test]
fn the_browser_dock_has_the_keys_and_the_pad() {
    let sc = Scratch::new("studio-dock-keys");
    let mut s = world_studio(&sc);
    let size = (1920, 1080);
    s.go(&super::address::Address::view("harbour-edits", "@world")).unwrap();
    frames(&mut s, size, 1.0, 2);
    // F6 round to the right dock, ← → to the Browser tab, Enter goes in.
    s.nav.area = Area::Right;
    s.right_tab = RightTab::Help;
    frames(&mut s, size, 1.0, 2);
    s.spot_act(Spot::RightTab(RightTab::Browser));
    assert_eq!(s.right_tab, RightTab::Browser);
    assert!(!s.browser_dock_in);
    s.spot_act(Spot::RightTab(RightTab::Browser));
    assert!(s.browser_dock_in && s.on_browser_rows());
    frames(&mut s, size, 1.0, 2);
    assert!(s.browser_dock_in, "it stays while the dock has the focus");
    // The pad walks its lines: Up goes to the chips, Down back.
    let before = s.browser.focus;
    s.pad(Pad::Up, InputKind::Xbox);
    assert_eq!(s.browser.focus, before - 1);
    s.pad(Pad::Down, InputKind::Xbox);
    assert_eq!(s.browser.focus, before);
    // Esc / B goes back to the tabs, not out of the workspace.
    s.command(Command::Back, None);
    assert!(!s.browser_dock_in);
    assert_eq!(s.nav.workspace, Workspace::World);
    assert_eq!(s.right_tab, RightTab::Browser);
    // Leaving the dock for another area lets go of the keys.
    s.spot_act(Spot::RightTab(RightTab::Browser));
    assert!(s.browser_dock_in);
    s.nav.area = Area::View;
    frames(&mut s, size, 1.0, 1);
    assert!(!s.browser_dock_in);
}
