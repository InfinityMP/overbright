//! The test target that stays (F5 tests what was last chosen, from any workspace) and the Stack chip (how many
//! enabled mods change the same value, opening that value's rows on the Changes page), docs/modding/studio.md.

use std::path::{Path, PathBuf};

use glam::Vec2;

use super::Studio;
use super::shot::{frames, raw_input};
use super::workspace::Workspace;
use crate::editor::app::App;
use crate::editor::menu;
use crate::editor::testplay::{self, Target};
use crate::testkit::Scratch;
use ob_map::tools::map::format::{CustomRace, RaceKind};
use ob_assets::world::World;

const SIZE: (u32, u32) = (1280, 800);

fn texts(out: &egui::FullOutput) -> Vec<String> {
    fn walk(s: &egui::Shape, v: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => v.push(t.galley.text().to_string()),
            egui::Shape::Vec(list) => list.iter().for_each(|s| walk(s, v)),
            _ => {}
        }
    }
    let mut v = vec![];
    for c in &out.shapes {
        walk(&c.shape, &mut v);
    }
    v
}

/// A stand-in game: it writes its arguments (one per line, after a line naming the run) beside itself and a result.
/// It starts no other process (no `dirname`): a process that cannot be forked on a loaded machine used to leave the
/// arguments unwritten while the result still was. The arguments go in one write, and a write that fails ends the
/// game without a result, so a run that left nothing is never taken for one that finished.
#[cfg(unix)]
fn stand_in(dir: &Path) -> PathBuf {
    let exe = dir.join("game");
    crate::testkit::write_script(
        &exe,
        "#!/bin/sh\nd=${0%/*}\nfor a in \"$@\"; do [ \"$prev\" = --map-result ] && r=$a; prev=$a; done\nprintf '%s\\n' --run \"$@\" >> \"$d/args\" || exit 3\necho 'finished=yes place=1 of=4 time=61.5 laps=1' > \"$r\" || exit 4\n",
    );
    exe
}

/// "Harbour edits" with two races, Casino sprint and Docks sprint, and Studio on it with the editor attached.
fn studio(sc: &Scratch) -> Studio {
    let maps = sc.path().join("maps");
    std::fs::create_dir_all(&maps).unwrap();
    {
        let mut a = App::new(sc.path().join("game"), maps.clone(), Box::new(|_, _| Ok(World::default())));
        a.new_mod("harbour-edits", "Harbour edits", "L4RA").unwrap();
        let st = a.state.as_mut().unwrap();
        for (id, name) in [("casino", "Casino sprint"), ("docks", "Docks sprint")] {
            let mut r = CustomRace::new(id, 4001, RaceKind::Sprint);
            r.name = name.into();
            r.checkpoints = vec![Vec2::new(20.0, 0.0), Vec2::new(380.0, 0.0)];
            st.session.map.races.push(r);
        }
        crate::editor::commit(st, "New races");
        assert!(a.close_requested());
    }
    let mut s = Studio::new(maps, Some("harbour-edits"));
    let e = App::new_in(s.ctx.clone(), sc.path().join("game"), sc.path().join("maps"), Box::new(|_, _| Ok(World::default())));
    s.attach_editor(e);
    // Open on the mod now, with the straight test road under it before the race checks first look.
    s.open_in_editor();
    give_roads(&mut s);
    s
}

/// The straight test road under the races (the game's own roads are not here), so a race can be tested.
fn give_roads(s: &mut Studio) {
    use ob_menus::tools::map::assets::{GivenAssets, TrackInfo};
    let st = s.editor.as_mut().unwrap().app.state.as_mut().unwrap();
    st.nets.clear();
    st.assets = Box::new(GivenAssets {
        tracks: vec![TrackInfo { number: 4001, name: "Test road".into(), modes: vec![], area: String::new() }],
        nets: [(4001, crate::editor::validate::tests::straight(false))].into(),
        ..Default::default()
    });
}

fn f5(s: &mut Studio) {
    let key = egui::Event::Key {
        key: egui::Key::F5,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    s.frame(raw_input(SIZE, 1.0, 0, vec![key]));
}

/// Frames until the stand-in game has been started and its run has ended; the arguments of the runs so far.
fn finish(s: &mut Studio, dir: &Path) -> String {
    let t = std::time::Instant::now();
    loop {
        frames(s, SIZE, 1.0, 1);
        let args = std::fs::read_to_string(dir.join("args")).unwrap_or_default();
        if !args.is_empty() && testplay::strip(&s.ctx).is_none() {
            return args;
        }
        let status = s.editor.as_ref().and_then(|h| h.app.state.as_ref()).map(|st| st.status.clone());
        assert!(t.elapsed().as_secs() < 8, "the stand-in game did not run: {args:?} {status:?}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn target_of(s: &Studio) -> Option<Target> {
    s.editor.as_ref()?.app.state.as_ref()?.test_target.clone()
}

/// F5 from every workspace starts the same target: the race last chosen with Test race, not the race that happens to
/// be selected; Drive here replaces it with its spot; the status bar names it.
#[cfg(unix)]
#[test]
fn f5_tests_the_chosen_target_from_every_workspace() {
    let sc = Scratch::new("sticky-f5");
    let dir = sc.path().to_path_buf();
    let mut s = studio(&sc);
    testplay::use_game(&s.ctx, stand_in(&dir));
    // Choose Docks sprint with Test race in Races.
    s.workspace(Workspace::Races);
    frames(&mut s, SIZE, 1.0, 2);
    frames(&mut s, SIZE, 1.0, 3);
    s.editor.as_mut().unwrap().app.state.as_mut().unwrap().race = Some(1);
    menu::post(&s.ctx, menu::Command::TestRace);
    let args = finish(&mut s, &dir);
    assert!(args.contains("--map-race\ndocks\n"), "{args}");
    assert_eq!(target_of(&s), Some(Target::Race("docks".into())));
    // Another race selected: F5 still tests the one chosen, from every workspace.
    s.editor.as_mut().unwrap().app.state.as_mut().unwrap().race = Some(0);
    let mut seen = vec![];
    for ws in Workspace::ALL.into_iter().chain(Workspace::PAGES) {
        let _ = std::fs::remove_file(dir.join("args"));
        s.workspace(ws);
        frames(&mut s, SIZE, 1.0, 2);
        f5(&mut s);
        let args = finish(&mut s, &dir);
        assert!(args.contains("--map-race\ndocks\n") && !args.contains("casino"), "{ws:?}: {args}");
        seen.push(args.split("--map-result").next().unwrap().to_string());
    }
    assert!(seen.windows(2).all(|w| w[0] == w[1]), "the same race and run copy every time: {seen:?}");
    // The status bar names it, in every kind of workspace.
    for ws in [Workspace::Home, Workspace::Races, Workspace::Data] {
        s.workspace(ws);
        let (out, _) = frames(&mut s, SIZE, 1.0, 2);
        assert!(texts(&out).iter().any(|t| t == "F5: Test race 'Docks sprint'"), "{ws:?}: {:?}", texts(&out));
    }
    // Drive here chooses its spot instead; F5 from Home starts there.
    s.workspace(Workspace::World);
    frames(&mut s, SIZE, 1.0, 2);
    let _ = std::fs::remove_file(dir.join("args"));
    menu::post(&s.ctx, menu::Command::DriveHere);
    let args = finish(&mut s, &dir);
    assert!(args.contains("--map-at\n"), "{args}");
    let Some(Target::At(p, h)) = target_of(&s) else { panic!("the spot is the target: {:?}", target_of(&s)) };
    s.workspace(Workspace::Home);
    let _ = std::fs::remove_file(dir.join("args"));
    f5(&mut s);
    let args = finish(&mut s, &dir);
    assert!(args.contains(&format!("--map-at\n{},{},{},{}\n", p.x, p.y, p.z, h)), "{args}");
    assert!(!args.contains("--map-race"), "{args}");
    let (out, _) = frames(&mut s, SIZE, 1.0, 2);
    assert!(texts(&out).iter().any(|t| t.starts_with("F5: Drive here (")), "{:?}", texts(&out));
}

/// The target is kept with the mod (its view state, not the mod): a window opened later has it, and the status bar
/// names it from Home before the editor has opened the mod.
#[cfg(unix)]
#[test]
fn the_target_stays_with_the_mod_between_windows() {
    let sc = Scratch::new("sticky-kept");
    let dir = sc.path().to_path_buf();
    let mut s = studio(&sc);
    testplay::use_game(&s.ctx, stand_in(&dir));
    s.workspace(Workspace::Races);
    frames(&mut s, SIZE, 1.0, 2);
    frames(&mut s, SIZE, 1.0, 3);
    s.editor.as_mut().unwrap().app.state.as_mut().unwrap().race = Some(1);
    menu::post(&s.ctx, menu::Command::TestRace);
    finish(&mut s, &dir);
    {
        let st = s.editor.as_mut().unwrap().app.state.as_mut().unwrap();
        st.run_focus = ob_map::tools::map::link::Focus { car: Some("240SX".into()), clock: Some(600.0) };
        st.target_dirty = true;
    }
    frames(&mut s, SIZE, 1.0, 2);
    let kept = std::fs::read_to_string(sc.path().join("maps/harbour-edits/.editor/editor.toml")).unwrap();
    assert!(kept.contains("[test]") && kept.contains("race = \"docks\""), "{kept}");
    let in_mod = std::fs::read_to_string(sc.path().join("maps/harbour-edits/map.obmap")).unwrap();
    assert!(!in_mod.contains("[test]") && !in_mod.contains("240SX"), "never in the mod: {in_mod}");
    // A new window on the same mods folder: Home names the target before the editor opens the mod.
    let mut s2 = Studio::new(sc.path().join("maps"), Some("harbour-edits"));
    let (out, _) = frames(&mut s2, SIZE, 1.0, 2);
    assert!(texts(&out).iter().any(|t| t == "F5: Test race 'Docks sprint' · 240SX · clock 600"), "{:?}", texts(&out));
    // A new editor on it has the target and the car and clock.
    let mut a = App::new(sc.path().join("game"), sc.path().join("maps"), Box::new(|_, _| Ok(World::default())));
    a.open("harbour-edits", None).unwrap();
    let st = a.state.as_ref().unwrap();
    assert_eq!(st.test_target, Some(Target::Race("docks".into())));
    assert_eq!(st.run_focus.car.as_deref(), Some("240SX"));
    assert_eq!(st.run_focus.clock, Some(600.0));
}

// ---------------------------------------------------------------------------------------------------------------
// The Stack chip.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::{Mat3, Vec3};
use ob_studio::changes::From;

use super::changes::Mode;
use super::stack;
use ob_studio::history;
use ob_studio::history::History;
use ob_map::tools::map::format::{MapMod, PropEdit, PropRef};
use ob_map::tools::map::store;

fn prop(x: f32) -> PropRef {
    PropRef { region: "L4RA".into(), section: 1407, solid: "XO_DOME_ROOF".into(), at: Vec3::new(x, -297.1, 12.0), nth: 0 }
}

fn mv(x: f32, to: f32) -> PropEdit {
    PropEdit::Move { target: prop(x), position: Vec3::new(to, -297.1, 12.0), rotation: Mat3::IDENTITY }
}

fn put(maps: &Path, folder: &str, name: &str, props: Vec<PropEdit>) {
    let dir = maps.join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let edir = store::editor_dir(maps, folder);
    let m = MapMod { name: name.into(), props, ..Default::default() };
    let mut h = History::open(&dir, &edir, &[store::FILE], "test", Arc::new(history::disk::Real)).unwrap();
    h.commit("test", "Make the mod", BTreeMap::from([(store::FILE.to_string(), Some(m.write()))])).unwrap();
    h.save().unwrap();
}

/// Harbour edits moves two domes; Drift park moves one of them (two mods on it); with `third`, Night run moves it too.
fn packs(name: &str, third: bool) -> PathBuf {
    let d = ob_testkit::temp_dir(format!("ob-studio-stack-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    put(&d, "harbour-edits", "Harbour edits", vec![mv(-860.2, -842.4), mv(-805.1, -799.2)]);
    put(&d, "drift-park", "Drift park", vec![mv(-805.1, -801.0)]);
    let mut on = "harbour-edits\ndrift-park\n".to_string();
    if third {
        put(&d, "night-run", "Night run", vec![mv(-805.1, -795.0)]);
        on.push_str("night-run\n");
    }
    std::fs::write(d.join("enabled.txt"), on).unwrap();
    d
}

fn shared_key() -> String {
    ob_assets::mod_packs::placement_key(&prop(-805.1))
}

fn alone_key() -> String {
    ob_assets::mod_packs::placement_key(&prop(-860.2))
}

#[test]
fn the_chip_counts_the_mods_that_change_the_same_value() {
    for (third, want) in [(false, 2), (true, 3)] {
        let dir = packs(&format!("count-{third}"), third);
        for who in ["harbour-edits", "drift-park"] {
            let d = super::changes::load(&dir, who).unwrap();
            let k = shared_key();
            assert_eq!(d.index.count("placement", &k, "position"), Some(want), "{who}, third mod {third}");
            assert_eq!(d.index.count("placement", &alone_key(), "position"), None, "one mod alone has no chip");
            // Their moves each give a heading too (the same one as the original's here), so that is stacked as well.
            assert_eq!(d.index.count("placement", &k, "heading"), Some(want));
            assert_eq!(d.index.count("placement", &k, "solid"), None, "only the values they both give");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    // A mod that is off in the game still shows its stack: it sits on top, as turning it on puts it.
    let dir = packs("count-off", false);
    std::fs::write(dir.join("enabled.txt"), "drift-park\n").unwrap();
    let d = super::changes::load(&dir, "harbour-edits").unwrap();
    assert_eq!(d.index.count("placement", &shared_key(), "position"), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}

fn text_centre(out: &egui::FullOutput, word: &str) -> Option<egui::Pos2> {
    fn walk(s: &egui::Shape, word: &str, v: &mut Vec<egui::Pos2>) {
        match s {
            egui::Shape::Text(t) if t.galley.text() == word => v.push(t.pos + t.galley.size() / 2.0),
            egui::Shape::Vec(list) => list.iter().for_each(|s| walk(s, word, v)),
            _ => {}
        }
    }
    let mut v = vec![];
    for c in &out.shapes {
        walk(&c.shape, word, &mut v);
    }
    v.first().copied()
}

fn click(s: &mut Studio, at: egui::Pos2) -> egui::FullOutput {
    let ev = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    s.frame(raw_input(SIZE, 1.0, 0, vec![egui::Event::PointerMoved(at)]));
    s.frame(raw_input(SIZE, 1.0, 0, vec![ev(true)]));
    s.frame(raw_input(SIZE, 1.0, 0, vec![ev(false)]));
    s.frame(raw_input(SIZE, 1.0, 0, vec![]))
}

/// Where a click on the chip lands: Changes, in Clashes, the value's row focused, the rows of the clash shown.
fn shows_the_value_in_clashes(s: &mut Studio, n: usize) {
    assert_eq!(s.nav.workspace, Workspace::Changes);
    assert_eq!(s.changes.mode, Mode::Clashes);
    let (g, v) = s.changes.lines()[s.changes.focus];
    let rows = s.changes.rows();
    assert_eq!((rows[g].key.as_str(), rows[g].values[v].field.as_str()), (shared_key().as_str(), "position"));
    assert_eq!(s.changes.focused_stack().map(|f| f.3), Some(n));
    // Its rows: the original, yours, the other mods' and who wins.
    let c = s.changes.data().unwrap().clashes.iter().find(|c| c.key == shared_key() && c.field == "position").unwrap();
    assert_eq!(c.stack.iter().filter(|(p, v)| !p.is_empty() && v.is_some()).count(), n);
    assert!(matches!(c.winner, From::Other(_)));
}

#[test]
fn the_chip_is_on_the_changes_rows_and_opens_the_clash() {
    for (third, n) in [(false, 2), (true, 3)] {
        let dir = packs(&format!("changes-{third}"), third);
        let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
        s.workspace(Workspace::Changes);
        let (out, _) = frames(&mut s, SIZE, 1.0, 2);
        let chip = format!("{n} mods");
        // On the shared prop's two values (position, heading), not on the prop only Harbour edits moves.
        assert_eq!(texts(&out).iter().filter(|t| **t == chip).count(), 2, "{:?}", texts(&out));
        // A click on it.
        let at = text_centre(&out, &chip).expect("the chip is drawn");
        click(&mut s, at);
        shows_the_value_in_clashes(&mut s, n);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn keyboard_and_pad_open_the_stack_from_the_focus_menu() {
    use super::nav::{Level, Pad};
    use ob_look::legends::InputKind;
    let dir = packs("menu", false);
    let line = |s: &Studio, key: &str| {
        s.changes
            .lines()
            .iter()
            .position(|(g, v)| s.changes.rows()[*g].key == key && s.changes.rows()[*g].values[*v].field == "position")
            .unwrap()
    };
    for pad in [false, true] {
        let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
        s.workspace(Workspace::Changes);
        frames(&mut s, SIZE, 1.0, 2);
        // A row no other mod changes: no stack to show.
        s.changes.focus = line(&s, &alone_key());
        assert!(s.focused_stack().is_none());
        // The shared one: the menu (Shift+F10 / the pad's X) offers Show the stack.
        s.changes.focus = line(&s, &shared_key());
        assert_eq!(s.focused_stack().map(|k| (k.kind, k.field)), Some(("placement".to_string(), "position".to_string())));
        s.nav.level = Level::Row;
        if pad {
            s.pad(Pad::X, InputKind::Xbox);
        } else {
            s.frame(raw_input(SIZE, 1.0, 0, vec![egui::Event::Key {
                key: egui::Key::F10,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::SHIFT,
            }]));
        }
        assert_eq!(s.nav.level, Level::Menu);
        // (A menu's first frame only measures it.)
        let (out, _) = frames(&mut s, SIZE, 1.0, 2);
        let at = text_centre(&out, super::words::SHOW_THE_STACK).unwrap_or_else(|| panic!("the menu offers it: {:?}", texts(&out).iter().rev().take(14).collect::<Vec<_>>()));
        // Away from Clashes first, so the click is seen to bring it.
        s.changes.set_mode(Mode::ThisMod);
        click(&mut s, at);
        shows_the_value_in_clashes(&mut s, 2);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_chip_is_on_the_data_cells_and_the_properties_dock() {
    let dir = packs("data", false);
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    s.workspace(Workspace::Data);
    let (out, _) = frames(&mut s, SIZE, 1.0, 2);
    assert_eq!(texts(&out).iter().filter(|t| *t == "2 mods").count(), 2, "position and rotation: {:?}", texts(&out));
    let at = text_centre(&out, "2 mods").unwrap();
    click(&mut s, at);
    shows_the_value_in_clashes(&mut s, 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Properties dock's counts are made from the editor's own mod (its last step, saved or not) and the other
/// enabled mods, and published for the editor's parts.
#[test]
fn the_properties_dock_gets_the_stack_of_the_open_mod() {
    for (third, n) in [(false, 2), (true, 3)] {
        let dir = packs(&format!("dock-{third}"), third);
        let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
        let e = App::new_in(
            s.ctx.clone(),
            dir.join("game"),
            dir.clone(),
            Box::new(|_, _| Ok(World::default())),
        );
        s.attach_editor(e);
        s.workspace(Workspace::World);
        frames(&mut s, SIZE, 1.0, 3);
        assert!(s.editing());
        assert_eq!(s.stack.count("placement", &shared_key(), "position"), Some(n));
        assert_eq!(stack::published(&s.ctx).and_then(|i| i.count("placement", &shared_key(), "position")), Some(n));
        assert_eq!(s.stack.count("placement", &alone_key(), "position"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
