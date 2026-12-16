//! The Runs workspace on recorded runs: the list, opening a run into the editor's own playback, comparing two,
//! the telemetry against the run file, rename and delete, the keys, and the layout at the review sizes.

use glam::Vec2;
use ob_look::legends::InputKind;

use super::Studio;
use super::layout;
use super::matrix;
use super::shot::{frames, raw_input};
use super::workspace::Workspace;
use crate::editor::app::App;
use ob_studio::runs::record::Recording;
use ob_studio::runs::fixtures::lines;
use crate::editor::sim::graphs;
use ob_studio::runs::{library, telemetry};
use crate::testkit::Scratch;
use ob_map::tools::map::format::{CustomRace, RaceKind};
use ob_assets::world::World;

/// A mod "harbour-edits" with the race "r" along the x axis (the recorded runs' race), kept runs `seed1` (a prop
/// crash, as `lines(1, true, false)`) and `seed2` (a crash at the start), and Studio on it with the editor.
fn studio(sc: &Scratch) -> Studio {
    let maps = sc.path().join("maps");
    std::fs::create_dir_all(&maps).unwrap();
    {
        let mut a = App::new(sc.path().join("game"), maps.clone(), Box::new(|_, _| Ok(World::default())));
        a.new_mod("harbour-edits", "Harbour edits", "L4RA").unwrap();
        let st = a.state.as_mut().unwrap();
        let mut r = CustomRace::new("r", 1, RaceKind::Sprint);
        r.checkpoints = vec![Vec2::new(-100.0, 0.0), Vec2::new(1300.0, 0.0)];
        st.session.map.races.push(r);
        crate::editor::commit(st, "New race");
        assert!(a.close_requested());
    }
    let dir = library::dir(&maps, "harbour-edits");
    for (name, seed, start_crash) in [("seed1", 1, false), ("seed2", 2, true)] {
        let text: String = lines(seed, true, start_crash).iter().map(|l| l.write() + "\n").collect();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(library::path(&dir, name), text).unwrap();
    }
    let mut s = Studio::new(maps, Some("harbour-edits"));
    let e = App::new_in(
        s.ctx.clone(),
        sc.path().join("game"),
        sc.path().join("maps"),
        Box::new(|_, _| Ok(World::default())),
    );
    s.attach_editor(e);
    s
}

fn dir(s: &Studio) -> std::path::PathBuf {
    library::dir(&s.maps, "harbour-edits")
}

fn sim(s: &Studio) -> crate::editor::sim::panel::Shared {
    s.editor.as_ref().unwrap().app.panels.sim.clone()
}

fn ctrl(k: egui::Key) -> egui::Event {
    egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }
}

const SIZE: (u32, u32) = (1280, 800);

/// Open the Runs workspace and let the mod open in the editor.
fn enter(s: &mut Studio) {
    s.frame(raw_input(SIZE, 1.0, 0, vec![ctrl(egui::Key::Num5)]));
    assert_eq!(s.nav.workspace, Workspace::Runs);
    frames(s, SIZE, 1.0, 3);
}

#[test]
fn the_list_opens_a_run_into_the_editors_playback_and_compares_two() {
    let sc = Scratch::new("runs-open");
    let mut s = studio(&sc);
    enter(&mut s);
    assert_eq!(s.address().to_string(), "ob://harbour-edits/@runs");
    assert!(s.editing());
    let names: Vec<_> = s.runs.entries().iter().map(|e| e.name.clone()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.contains(&"seed1".to_string()) && names.contains(&"seed2".to_string()));
    // The tab of the graphs is the one shown, first among the editor's.
    assert_eq!(s.editor_tab(), Some("telemetry"));
    assert_eq!(s.editor_tabs()[0].0, "telemetry");

    let d = dir(&s);
    let (sm, ctx) = (sim(&s), s.ctx.clone());
    s.runs.open(&d, &sm, &ctx, "seed1");
    frames(&mut s, SIZE, 1.0, 3);
    {
        let b = sm.borrow();
        assert_eq!(b.shown, "seed1");
        assert!(!b.rec.frames.is_empty() && b.rec.end.as_deref() == Some("limit"));
        assert_eq!(b.rec.header.as_ref().unwrap().seed, 1);
        assert!(b.ghost.is_none());
    }
    assert_eq!(s.crumbs().last().map(String::as_str), Some("seed1"));

    // Compare: the other run is drawn as ghosts on the same clock, and the runs part where seed 2 crashed.
    s.runs.compare(&d, &sm, "seed2");
    frames(&mut s, SIZE, 1.0, 2);
    let mut b = sm.borrow_mut();
    assert_eq!(b.ghost_name, "seed2");
    let rec = b.rec.clone();
    b.play.seek_frame(&rec, 10.0);
    let ghosts = b.ghost_cars();
    assert_eq!(ghosts.len(), 3, "every racer of run B");
    let at = rec.cars_at(10.0);
    let g = ghosts.iter().find(|c| c.id == 2).unwrap();
    assert_eq!(g.position, at.iter().find(|c| c.id == 2).unwrap().position, "the runs drove the same until 1.5 s");
    drop(b);
    // Stop comparing.
    s.runs.compare(&d, &sm, "seed2");
    assert!(sm.borrow().ghost.is_none());
}

/// The graphs show what the run file says, car by car.
#[test]
fn telemetry_values_match_the_run_file() {
    let sc = Scratch::new("runs-telemetry");
    let mut s = studio(&sc);
    enter(&mut s);
    let d = dir(&s);
    let (sm, ctx) = (sim(&s), s.ctx.clone());
    s.runs.open(&d, &sm, &ctx, "seed1");
    frames(&mut s, SIZE, 1.0, 3);
    let file = Recording::read(&std::fs::read_to_string(library::path(&d, "seed1")).unwrap());
    let b = sm.borrow();
    let state = s.editor.as_ref().unwrap().app.state.as_ref().unwrap();
    let line = graphs::line_of(state, &b).expect("the run's race is in the mod");
    for id in [0u32, 1, 2] {
        let t = telemetry::of(&b.rec, id, Some(&line));
        let want = telemetry::of(&file, id, Some(&line));
        assert_eq!(t, want, "car {id}: the same as read from the file");
        let lat = t.lateral.as_ref().unwrap();
        for f in &file.frames {
            let c = f.cars.iter().find(|c| c.id == id).unwrap();
            assert_eq!(telemetry::value_at(&t.speed, f.time), Some(c.speed));
            assert!((telemetry::value_at(lat, f.time).unwrap() - c.position.y).abs() < 1e-3, "car {id} at {}", f.time);
        }
    }
    // The player's slot went 40 m off the line between 30 s and 34 s.
    let t = telemetry::of(&b.rec, 0, Some(&line));
    assert!((telemetry::value_at(t.lateral.as_ref().unwrap(), 32.0).unwrap() - 40.0).abs() < 1e-3);
    assert_eq!(graphs::car(&b), Some(0), "the first racer, until one is chosen");
}

#[test]
fn rename_and_delete_keep_the_list_and_the_view_honest() {
    let sc = Scratch::new("runs-files");
    let mut s = studio(&sc);
    enter(&mut s);
    let d = dir(&s);
    let (sm, ctx) = (sim(&s), s.ctx.clone());
    s.runs.open(&d, &sm, &ctx, "seed1");
    frames(&mut s, SIZE, 1.0, 3);
    s.runs.compare(&d, &sm, "seed2");
    s.runs.rename(&d, &sm, "seed1", "baseline");
    s.runs.rename(&d, &sm, "seed2", "baseline");
    assert!(s.runs.note.as_deref().unwrap().contains("already"), "{:?}", s.runs.note);
    frames(&mut s, SIZE, 1.0, 2);
    let names: Vec<_> = s.runs.entries().iter().map(|e| e.name.clone()).collect();
    assert!(names.contains(&"baseline".to_string()) && !names.contains(&"seed1".to_string()), "{names:?}");
    assert_eq!(sm.borrow().shown, "baseline", "the run shown keeps showing under its new name");
    s.runs.delete(&d, &sm, "seed2");
    assert!(sm.borrow().ghost.is_none(), "a deleted run is not compared any more");
    s.runs.delete(&d, &sm, "baseline");
    frames(&mut s, SIZE, 1.0, 2);
    assert!(s.runs.entries().is_empty());
    assert!(sm.borrow().rec.frames.is_empty() && sm.borrow().shown.is_empty());
    assert_eq!(library::list(&d).len(), 0);
}

/// The keyboard alone: Tab into the list, Enter opens the run, C compares another with it, F2 renames,
/// Delete and Enter delete.
#[test]
fn the_keyboard_opens_compares_renames_and_deletes() {
    let sc = Scratch::new("runs-keys");
    let mut s = studio(&sc);
    enter(&mut s);
    let sm = sim(&s);
    let key = |k: egui::Key| egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let step = |s: &mut Studio, ev: Vec<egui::Event>| {
        s.frame(raw_input(SIZE, 1.0, 0, ev));
        frames(s, SIZE, 1.0, 2);
    };
    // The first row takes the focus (as Tab from the view's controls would).
    s.ctx.memory_mut(|m| m.request_focus(egui::Id::new(("runs.row", s.runs.entries()[0].name.clone()))));
    step(&mut s, vec![]);
    let first = s.runs.entries()[0].name.clone();
    step(&mut s, vec![key(egui::Key::Enter)]);
    assert_eq!(sm.borrow().shown, first, "Enter opens the row");
    // Down to the other row, C compares it.
    step(&mut s, vec![key(egui::Key::ArrowDown)]);
    let second = s.runs.entries()[1].name.clone();
    step(&mut s, vec![key(egui::Key::C)]);
    assert_eq!(sm.borrow().ghost_name, second);
    // F2 renames it, Enter takes the name.
    step(&mut s, vec![key(egui::Key::F2)]);
    assert!(s.runs.rename.is_some());
    s.runs.rename.as_mut().unwrap().1 = "other".into();
    step(&mut s, vec![key(egui::Key::Enter)]);
    assert!(library::path(&dir(&s), "other").is_file(), "{:?}", s.runs.note);
    // Delete asks, Esc keeps, Delete and Enter delete.
    s.ctx.memory_mut(|m| m.request_focus(egui::Id::new(("runs.row", "other"))));
    step(&mut s, vec![]);
    step(&mut s, vec![key(egui::Key::Delete)]);
    assert_eq!(s.runs.confirm.as_deref(), Some("other"));
    step(&mut s, vec![key(egui::Key::Escape)]);
    assert!(library::path(&dir(&s), "other").is_file() && s.runs.confirm.is_none());
    step(&mut s, vec![key(egui::Key::Delete)]);
    step(&mut s, vec![key(egui::Key::Enter)]);
    assert!(!library::path(&dir(&s), "other").exists(), "{:?}", s.runs.note);
}

/// Race against it: a run with its looks is asked for (its file and its race); one without them is refused in
/// words and the game is not asked; a run of a race the mod has not is asked for all the same (the test panel
/// says it).
#[test]
fn race_against_a_run_asks_for_a_complete_one_only() {
    use crate::editor::testplay::{GhostAsk, take_ghost};
    let sc = Scratch::new("runs-ghost");
    let mut s = studio(&sc);
    enter(&mut s);
    let (d, ctx) = (dir(&s), s.ctx.clone());
    // Not checked yet: no ghost is offered.
    s.runs.race(&d, &ctx, "seed1");
    assert_eq!(s.runs.note.as_deref(), Some(super::words::RACE_NEEDS_THE_CHECK));
    assert_eq!(take_ghost(&ctx), None, "the game is not asked");
    passed(&mut s, "seed1");
    s.runs.race(&d, &ctx, "seed1");
    let note = s.runs.note.clone().unwrap_or_default();
    assert!(note.starts_with("Cannot race against seed1") && note.contains("has no look"), "{note}");
    assert_eq!(take_ghost(&ctx), None, "the game is not asked");
    use ob_map::tools::map::sim::format::{CarInfo, CarKind, CarLook, CarSample, Frame, Header, Line};
    let car = |x: f32| CarSample {
        id: 0,
        kind: CarKind::Player,
        position: glam::Vec3::new(x, 0.0, 0.0),
        rotation: glam::Quat::IDENTITY,
        speed: 10.0,
        lap: 0,
        checkpoint: 0,
        place: 1,
        wheels: None,
        drive: None,
    };
    let mut lines = vec![
        Line::Header(Header { version: 1, race: "r".into(), ..Default::default() }),
        Line::Car(CarInfo { id: 0, kind: CarKind::Player, name: "Me".into() }),
        Line::Look(CarLook { id: 0, model: "RX8".into(), camber_bits: 0, parts: Vec::new() }),
    ];
    lines.extend((0..5u64).map(|t| Line::Frame(Frame { tick: t, time: t as f32 / 60.0, cars: vec![car(t as f32)] })));
    lines.push(Line::End("quit".into()));
    let whole: String = lines.iter().map(|l| l.write() + "\n").collect();
    std::fs::write(library::path(&d, "whole"), whole).unwrap();
    passed(&mut s, "whole");
    s.runs.race(&d, &ctx, "whole");
    assert_eq!(s.runs.note, None, "{:?}", s.runs.note);
    assert_eq!(take_ghost(&ctx), Some(GhostAsk { path: library::path(&d, "whole"), race: Some("r".into()) }));
}

/// Run `name` passes the replay check (its notes say so for the file as it is), and the list has read it.
fn passed(s: &mut Studio, name: &str) {
    use ob_studio::runs::replay::{Notes, Verdict};
    let d = dir(s);
    let bytes = std::fs::metadata(library::path(&d, name)).unwrap().len();
    let mut n = Notes::read(&d, name);
    n.check = Some((Verdict::Passes { ticks: 9 }, bytes));
    n.write(&d, name).unwrap();
    s.runs.changed();
    frames(s, SIZE, 1.0, 2);
}

/// Run `name` with a problem mark of the player's at 10 s (tick 660).
fn with_mark(s: &Studio, name: &str) {
    use ob_map::tools::map::sim::format::{Event, EventKind, Line};
    let d = dir(s);
    let mut l = lines(1, true, false);
    let end = l.len() - 4;
    l.insert(end, Line::Event(Event { tick: 660, time: 10.0, kind: EventKind::Mark, car: 0, checkpoint: 2, value: 0.0 }));
    std::fs::write(library::path(&d, name), l.iter().map(|x| x.write() + "\n").collect::<String>()).unwrap();
}

/// Replay check (R) asks the test panel for the run's check; Take over here (T) asks the game for the shown run at the
/// timeline's tick, and refuses a run not shown or without inputs; a check's verdict shows on the row; Race against it
/// waits for a passing check.
#[test]
fn replay_check_and_take_over_ask_for_the_run() {
    use crate::editor::testplay::{CheckAsk, take_check, take_take_over};
    let sc = Scratch::new("runs-replay");
    let mut s = studio(&sc);
    enter(&mut s);
    let (d, ctx, sm) = (dir(&s), s.ctx.clone(), sim(&s));
    // The ask is read here before a frame: the test panel would take it (and start the game) in the next one.
    s.runs.replay_check(&d, &ctx, "seed1");
    assert_eq!(take_check(&ctx), Some(CheckAsk { dir: d.clone(), name: "seed1".into() }));
    s.runs.take_over(&d, &sm, &ctx, "seed1");
    assert_eq!(s.runs.note.as_deref(), Some(super::words::TAKE_OVER_OPEN_FIRST), "not shown: refused");
    s.runs.open(&d, &sm, &ctx, "seed1");
    frames(&mut s, SIZE, 1.0, 3);
    s.runs.take_over(&d, &sm, &ctx, "seed1");
    assert!(s.runs.note.as_deref().unwrap_or_default().starts_with(super::words::REPLAY_CANNOT), "{:?}", s.runs.note);
    assert_eq!(take_take_over(&ctx), None);
    // A verdict on the row, in the window's words.
    use ob_studio::runs::replay::{Notes, Verdict};
    let bytes = std::fs::metadata(library::path(&d, "seed2")).unwrap().len();
    Notes { check: Some((Verdict::Differs { fps: 120, tick: 532, time: Some(8.9) }, bytes)), ..Default::default() }.write(&d, "seed2").unwrap();
    s.runs.changed();
    frames(&mut s, SIZE, 1.0, 2);
    assert_eq!(super::runs::verdict_words(s.runs.verdict("seed2").unwrap()), "Replay check: differs at 120 fps from tick 532 (8.9 s)");
    assert!(s.runs.verdict("seed1").is_none());
    // The take-over ask of a run with inputs: the timeline's tick.
    let rec_text: String = {
        let base: String = lines(1, true, false).iter().map(|x| x.write() + "\n").collect();
        let mut out = String::new();
        for l in base.lines() {
            if let Some(rest) = l.strip_prefix("F ") {
                let tick = rest.split(' ').next().unwrap();
                out.push_str(&format!("I {tick} 0.016666668 0 0 0 0 - 0 0 0\n"));
            }
            out.push_str(l);
            out.push('\n');
        }
        out
    };
    // The fixture's ticks are 15 apart: not a complete run, so it is refused with the reason.
    std::fs::write(library::path(&d, "inputs"), &rec_text).unwrap();
    s.runs.changed();
    s.runs.open(&d, &sm, &ctx, "inputs");
    frames(&mut s, SIZE, 1.0, 3);
    s.runs.take_over(&d, &sm, &ctx, "inputs");
    assert!(s.runs.note.as_deref().unwrap_or_default().contains("not complete"), "{:?}", s.runs.note);
}

/// A run's problem marks under its row: "is here" with the spot, and the "should be here" note typed and kept beside
/// the run, renamed with it.
#[test]
fn a_problem_marks_note_is_typed_and_kept() {
    let sc = Scratch::new("runs-marks");
    let mut s = studio(&sc);
    with_mark(&s, "seed1");
    enter(&mut s);
    let d = dir(&s);
    s.runs.cursor = Some("seed1".into());
    frames(&mut s, SIZE, 1.0, 2);
    s.runs.typing = Some(("seed1".into(), 660, "the barrier should end here".into()));
    frames(&mut s, SIZE, 1.0, 1);
    let ev = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
    s.frame(raw_input(SIZE, 1.0, 0, vec![ev]));
    frames(&mut s, SIZE, 1.0, 1);
    let n = ob_studio::runs::replay::Notes::read(&d, "seed1");
    assert_eq!(n.marks.get(&660).map(String::as_str), Some("the barrier should end here"));
    assert!(s.runs.typing.is_none());
    let sm = sim(&s);
    s.runs.rename(&d, &sm, "seed1", "marked");
    assert!(ob_studio::runs::replay::notes_path(&d, "marked").is_file(), "the notes go with the run");
    let rec = Recording::read(&std::fs::read_to_string(library::path(&d, "marked")).unwrap());
    assert_eq!(rec.marks().len(), 1);
    assert!(rec.marks()[0].at.is_some(), "is here: the car's spot at the mark");
}

/// The pad: LT / RT to the list, the D-pad over the runs, A opens, X's menu compares.
#[test]
fn the_pad_moves_over_the_list_and_opens() {
    use super::nav::{Area, Pad};
    let sc = Scratch::new("runs-pad");
    let mut s = studio(&sc);
    s.nav.input = InputKind::Xbox;
    enter(&mut s);
    s.nav.area = Area::Left;
    let sm = sim(&s);
    let go = |s: &mut Studio, b: Pad| {
        s.pad(b, InputKind::Xbox);
        frames(s, SIZE, 1.0, 2);
    };
    go(&mut s, Pad::Down);
    let first = s.runs.entries()[0].name.clone();
    assert_eq!(s.runs.cursor.as_deref(), Some(first.as_str()));
    go(&mut s, Pad::Down);
    let second = s.runs.entries()[1].name.clone();
    assert_eq!(s.runs.cursor.as_deref(), Some(second.as_str()));
    go(&mut s, Pad::A);
    assert_eq!(sm.borrow().shown, second);
    go(&mut s, Pad::Up);
    s.runs.key = Some(egui::Key::C);
    frames(&mut s, SIZE, 1.0, 2);
    assert_eq!(sm.borrow().ghost_name, first, "the menu's Compare takes the row the cursor is on");
}

/// The compared run plays on the same race clock at any display rate.
#[test]
fn the_ghost_is_where_the_clock_says_at_any_display_rate() {
    let sc = Scratch::new("runs-rates");
    let mut s = studio(&sc);
    enter(&mut s);
    let d = dir(&s);
    let (sm, ctx) = (sim(&s), s.ctx.clone());
    s.runs.open(&d, &sm, &ctx, "seed1");
    frames(&mut s, SIZE, 1.0, 3);
    s.runs.compare(&d, &sm, "seed2");
    let mut seen = Vec::new();
    for fps in [30u32, 60, 120, 200] {
        let mut b = sm.borrow_mut();
        let rec = b.rec.clone();
        b.play.seek(&rec, 0.0);
        b.play.speed = 2;
        if !b.play.playing {
            b.play.toggle(&rec);
        }
        for _ in 0..fps * 10 {
            b.play.tick(&rec, 1.0 / fps as f32);
        }
        seen.push((b.play.time, b.ghost_cars().iter().map(|c| (c.id, c.position)).collect::<Vec<_>>()));
    }
    for w in seen.windows(2) {
        assert!((w[0].0 - w[1].0).abs() < 1e-4, "{} vs {}", w[0].0, w[1].0);
        for (a, b) in w[0].1.iter().zip(&w[1].1) {
            assert!(a.1.distance(b.1) < 0.05, "ghost {} at {} vs {}", a.0, a.1, b.1);
        }
    }
}

/// With a run open and another compared, at the review sizes: nothing clipped or overlapped, the graphs and the
/// list inside their panels.
#[test]
fn it_draws_at_the_review_sizes() {
    let scratches = std::cell::RefCell::new(vec![]);
    let drawn = matrix::page(
        "runs",
        3,
        |size, input| {
            let sc = Scratch::new(&format!("runs-draw-{}-{input:?}", size.label()));
            let mut s = studio(&sc);
            s.nav.workspace = Workspace::Runs;
            let (px, scale) = ((size.w, size.h), matrix::scale_of(size));
            s.nav.input = input;
            frames(&mut s, px, scale, 3);
            with_mark(&s, "seed1");
            let d = dir(&s);
            let (sm, ctx) = (sim(&s), s.ctx.clone());
            {
                use ob_studio::runs::replay::{Notes, Verdict};
                let bytes = std::fs::metadata(library::path(&d, "seed1")).unwrap().len();
                let mut n = Notes { check: Some((Verdict::Passes { ticks: 241 }, bytes)), ..Default::default() };
                n.marks.insert(660, "the barrier should end here".into());
                n.write(&d, "seed1").unwrap();
            }
            s.runs.cursor = Some("seed1".into());
            s.runs.open(&d, &sm, &ctx, "seed1");
            frames(&mut s, px, scale, 3);
            s.runs.compare(&d, &sm, "seed2");
            {
                let mut b = sm.borrow_mut();
                let rec = b.rec.clone();
                b.play.seek_frame(&rec, 31.0);
            }
            scratches.borrow_mut().push(sc);
            s
        },
        |s, l, _, _| {
            let mut p = vec![];
            if s.runs.rows.is_empty() {
                p.push("the list did not draw".into());
            }
            if let Some(left) = l.left {
                // The rows the list shows whole: one the list's scroll cuts at the panel's foot (under the cursor
                // row's buttons, verdict and marks) is scrolled to, not clipped.
                let rows: Vec<(&str, _)> =
                    s.runs.rows.iter().filter(|r| r.max.y <= left.max.y).map(|r| ("row", matrix::rect(*r))).collect();
                if rows.is_empty() {
                    p.push("no run row shows whole".into());
                }
                p.extend(ob_testkit::matrix::clipped(matrix::rect(left), &rows));
            }
            if let Some(bottom) = l.bottom.filter(|_| matches!(l.bottom_dock, layout::Dock::Open(_))) {
                let g = graphs::drawn(&s.ctx);
                if g.is_empty() {
                    p.push("the graphs did not draw".into());
                }
                let items: Vec<(&str, _)> = g.iter().map(|r| ("graph", matrix::rect(*r))).collect();
                p.extend(ob_testkit::matrix::clipped(matrix::rect(bottom), &items));
            }
            p
        },
    );
    assert!(drawn >= 12, "{drawn}");
}

/// A run recorded with the drive channels shows them as graphs beside speed and the racing line, inside the dock,
/// and the same run's tick-hash compare names the tick the runs parted at.
#[test]
fn a_recorded_drive_shows_gear_and_inputs_and_compares_by_tick() {
    use ob_studio::runs::fixtures::driven;
    for (w, h, sys) in [(960, 600, 1.0), (1920, 1080, 1.0)] {
        let sc = Scratch::new(&format!("runs-drive-{w}x{h}"));
        let mut s = studio(&sc);
        let d = dir(&s);
        for (name, seed, at) in [("drive1", 1, 70), ("drive2", 2, 70)] {
            let text: String = driven(seed, at).iter().map(|l| l.write() + "\n").collect();
            std::fs::write(library::path(&d, name), text).unwrap();
        }
        s.runs.changed();
        s.nav.workspace = Workspace::Runs;
        let scale = sys * layout::ui_scale((w as f32 / sys) as u32, (h as f32 / sys) as u32);
        frames(&mut s, (w, h), scale, 3);
        let (sm, ctx) = (sim(&s), s.ctx.clone());
        s.runs.open(&d, &sm, &ctx, "drive1");
        s.runs.compare(&d, &sm, "drive2");
        let (_, l) = frames(&mut s, (w, h), scale, 3);
        assert!(l.problems().is_empty(), "{w}x{h}: {:?}", l.problems());
        {
            let b = sm.borrow();
            let t = telemetry::of(&b.rec, 0, None);
            assert_eq!(graphs::Channel::of(&t).len(), 6, "speed, line, gear, throttle, brake, steering");
            let p = telemetry::parting(&b.rec, b.ghost.as_ref().unwrap(), 0);
            assert_eq!(p.hash_tick, Some(70), "the tick itself");
        }
        if let Some(bottom) = l.bottom.filter(|_| matches!(l.bottom_dock, layout::Dock::Open(_))) {
            let g = graphs::drawn(&s.ctx);
            assert_eq!(g.len(), 6, "{w}x{h}: every channel drew");
            for r in g {
                assert!(r.min.x >= bottom.min.x - 1.0 && r.max.x <= bottom.max.x + 1.0, "{w}x{h}: {r:?} outside {bottom:?}");
            }
        }
    }
}

/// A run recorded with the AI channel shows the racer's action and goal as tracks under the graphs and the target
/// speed over the speed driven, marks the changes in the view's overlay, and a run without the channel says so.
#[test]
fn an_ai_run_shows_tracks_and_marks_and_a_run_without_the_channel_says_so() {
    use ob_studio::runs::fixtures::ai_lines;
    for (w, h, sys) in [(960, 600, 1.0), (1920, 1080, 1.0)] {
        let sc = Scratch::new(&format!("runs-ai-{w}x{h}"));
        let mut s = studio(&sc);
        let d = dir(&s);
        let text: String = ai_lines(1).iter().map(|l| l.write() + "\n").collect();
        std::fs::write(library::path(&d, "ai1"), text).unwrap();
        s.runs.changed();
        s.nav.workspace = Workspace::Runs;
        let scale = sys * layout::ui_scale((w as f32 / sys) as u32, (h as f32 / sys) as u32);
        frames(&mut s, (w, h), scale, 3);
        let (sm, ctx) = (sim(&s), s.ctx.clone());
        s.runs.open(&d, &sm, &ctx, "ai1");
        {
            let mut b = sm.borrow_mut();
            b.tele_car = Some(1);
            let rec = b.rec.clone();
            b.play.seek_frame(&rec, 6.0);
        }
        let (_, l) = frames(&mut s, (w, h), scale, 4);
        assert!(l.problems().is_empty(), "{w}x{h}: {:?}", l.problems());
        let b = sm.borrow();
        let t = b.ai_tracks(1).expect("racer 1 has AI tracks");
        let words: Vec<&str> = t.actions.iter().map(|a| a.word.as_str()).collect();
        assert_eq!(words, ["just-drive", "pass", "block"]);
        assert_eq!(t.action_at(6.0).map(|a| a.word.as_str()), Some("pass"), "the time shown");
        assert!(b.ai_tracks(0).is_none(), "the AI does not drive the car 0 in this run");
        assert!(b.ai_marks, "the marks are on by default");
        // The graphs and the strips are drawn inside the dock.
        if let Some(bottom) = l.bottom.filter(|_| matches!(l.bottom_dock, layout::Dock::Open(_))) {
            let g = graphs::drawn(&s.ctx);
            assert!(!g.is_empty(), "{w}x{h}: the graphs drew");
            for r in g {
                assert!(r.max.y <= bottom.max.y + 1.0, "{w}x{h}: {r:?} outside {bottom:?}");
            }
        }
        drop(b);
        // A run without the channel: no tracks, and the tab says so instead of showing empty strips.
        s.runs.open(&d, &sm, &ctx, "seed1");
        let (_, l) = frames(&mut s, (w, h), scale, 3);
        assert!(l.problems().is_empty(), "{w}x{h}: {:?}", l.problems());
        assert!(sm.borrow().rec.ai.is_empty() && sm.borrow().ai_tracks(1).is_none());
    }
}

/// The Performance tab reads the trace beside the run: frame times and worst frames against the numbers of the file,
/// no trace says so, and Export for profiler writes the whole trace; a run renamed takes its trace with it.
#[test]
fn the_performance_tab_shows_the_trace_beside_the_run_and_exports_it() {
    use ob_studio::runs::perf;
    for (w, h, sys) in [(960, 600, 1.0), (1920, 1080, 1.0)] {
        let sc = Scratch::new(&format!("runs-perf-{w}x{h}"));
        let mut s = studio(&sc);
        let d = dir(&s);
        std::fs::write(library::trace_path(&d, "seed1"), perf::sample(300, 16.0, 150)).unwrap();
        s.runs.changed();
        s.nav.workspace = Workspace::Runs;
        let scale = sys * layout::ui_scale((w as f32 / sys) as u32, (h as f32 / sys) as u32);
        frames(&mut s, (w, h), scale, 3);
        let (sm, ctx) = (sim(&s), s.ctx.clone());
        s.runs.open(&d, &sm, &ctx, "seed1");
        s.editor_pick_tab("performance");
        let (_, l) = frames(&mut s, (w, h), scale, 4);
        assert!(l.problems().is_empty(), "{w}x{h}: {:?}", l.problems());
        assert_eq!(s.editor_tab(), Some("performance"));
        // Another run has no trace: the tab says so (and draws without a problem).
        s.runs.open(&d, &sm, &ctx, "seed2");
        let (_, l) = frames(&mut s, (w, h), scale, 3);
        assert!(l.problems().is_empty(), "{w}x{h}: {:?}", l.problems());
        // The numbers are the file's.
        let t = perf::read(&std::fs::read_to_string(library::trace_path(&d, "seed1")).unwrap()).unwrap();
        let st = t.stats();
        assert_eq!(st.frames, 300);
        assert!((st.worst_ms - 96.0).abs() < 1e-6 && (st.median_ms - 16.0).abs() < 1e-6);
        assert_eq!(t.worst(8)[0].index, 150);
        let said = crate::editor::sim::perf::export_trace(&d, "seed1");
        assert!(said.contains("seed1-profile.json written") && said.contains("Perfetto"), "{said}");
        let whole = std::fs::read_to_string(d.join("seed1-profile.json")).unwrap();
        assert!(whole.trim_start().starts_with('[') && whole.trim_end().ends_with(']'), "a complete array");
        assert_eq!(perf::read(&whole).unwrap().frames().len(), 300);
        assert!(crate::editor::sim::perf::export_trace(&d, "seed2").starts_with("Not exported"));
    }
}

/// A race from a run's line: Make a race asks for it (a run that is not complete is refused with its reasons), the
/// editor makes the race in one undo step, opens it in Races, and Undo takes it back.
#[test]
fn make_a_race_from_a_run_is_one_undo_step_and_refuses_an_incomplete_run() {
    use crate::editor::run_race::{RaceAsk, take};
    use ob_studio::runs::fixtures;
    let sc = Scratch::new("runs-make-race");
    let mut s = studio(&sc);
    enter(&mut s);
    let (d, ctx) = (dir(&s), s.ctx.clone());
    // The fixtures' recordings have no look: not complete, refused with the reasons, nothing asked.
    s.runs.make_race(&d, &ctx, "seed1");
    let note = s.runs.note.clone().unwrap_or_default();
    assert!(note.starts_with("Cannot make a race from seed1"), "{note}");
    assert_eq!(take(&ctx), None);
    let whole: String = fixtures::line(700.0, 1).iter().map(|l| l.write() + "\n").collect();
    std::fs::write(library::path(&d, "whole"), whole).unwrap();
    s.runs.make_race(&d, &ctx, "whole");
    assert_eq!(s.runs.note, None, "{:?}", s.runs.note);
    let ask = take(&ctx).expect("the editor is asked");
    assert_eq!(ask, RaceAsk { path: library::path(&d, "whole"), name: "whole".into() });
    let st = s.editor.as_mut().unwrap().app.state.as_mut().unwrap();
    let before = st.session.map.races.len();
    crate::editor::run_race::make(st, &ask);
    assert_eq!(st.session.map.races.len(), before + 1, "{}", st.status);
    let made = st.session.map.races.last().unwrap();
    assert_eq!((made.id.as_str(), made.track), ("from-whole", 1));
    let xs: Vec<f32> = made.checkpoints.iter().map(|c| c.x).collect();
    assert_eq!(xs, vec![0.0, 200.0, 400.0, 600.0, 700.0], "no road in this test: every 200 m, and the end");
    assert_eq!(st.race, Some(before), "it is open in Races");
    assert!(st.status.starts_with("Made race From whole from whole: 5 checkpoints"), "{}", st.status);
    // One step: a single undo takes the whole race back.
    assert!(crate::editor::undo::undo(st), "one step");
    assert_eq!(st.session.map.races.len(), before);
}

/// The runs of [`ob_studio::runs::fixtures::sprint`] kept as `name`, each line changed by `edit` (the hash a root
/// over the world that follows the records).
fn keep_sprint(s: &Studio, name: &str, edit: impl Fn(&mut ob_studio::runs::format::Line)) {
    use ob_studio::runs::format::Line;
    let text: String = ob_studio::runs::fixtures::sprint(20.0, 0.0, 6)
        .into_iter()
        .map(|mut l| {
            if let Line::Hash { tick, root, .. } = &mut l {
                *root = Some(*tick * 7);
            }
            edit(&mut l);
            l.write() + "\n"
        })
        .collect();
    std::fs::write(library::path(&dir(s), name), text).unwrap();
}

fn plant_throttle(l: &mut ob_studio::runs::format::Line) {
    use ob_studio::runs::format::Line;
    if let Line::Input(i) = l
        && i.tick == 100
    {
        i.throttle = 0.5;
    }
}

/// The Difference tab: two runs that differ in one planted input name its tick, part and field; two that match say
/// so.
#[test]
fn the_difference_tab_names_the_tick_the_part_and_the_field_and_equal_runs_say_so() {
    use crate::editor::sim::difference;
    let sc = Scratch::new("runs-difference");
    let mut s = studio(&sc);
    keep_sprint(&s, "plant-a", |_| {});
    keep_sprint(&s, "plant-b", plant_throttle);
    keep_sprint(&s, "plant-c", |_| {});
    s.runs.changed();
    enter(&mut s);
    assert!(s.editor_tabs().iter().any(|t| t.0 == "difference"), "{:?}", s.editor_tabs());
    let (d, sm, ctx) = (dir(&s), sim(&s), s.ctx.clone());
    s.runs.open(&d, &sm, &ctx, "plant-a");
    frames(&mut s, SIZE, 1.0, 3);
    s.editor_pick_tab("difference");
    frames(&mut s, SIZE, 1.0, 3);
    assert!(difference::drawn(&s.ctx).headline.is_empty(), "no second run yet: nothing to report");
    s.runs.compare(&d, &sm, "plant-b");
    frames(&mut s, SIZE, 1.0, 3);
    let shown = difference::drawn(&s.ctx);
    assert!(shown.headline.contains("part ways at tick 100"), "{}", shown.headline);
    assert_eq!(shown.rows, ["Your input | throttle | 1 | 0.5"]);
    s.runs.compare(&d, &sm, "plant-b");
    s.runs.compare(&d, &sm, "plant-c");
    frames(&mut s, SIZE, 1.0, 3);
    let shown = difference::drawn(&s.ctx);
    assert!(shown.headline.contains("are the same"), "{}", shown.headline);
    assert!(shown.rows.is_empty());
}

/// The Difference tab at the review sizes: the headline and the table inside the dock, whatever the window.
#[test]
fn the_difference_tab_draws_at_the_review_sizes() {
    use crate::editor::sim::difference;
    let scratches = std::cell::RefCell::new(vec![]);
    let drawn = matrix::page(
        "runs-difference",
        3,
        |size, input| {
            let sc = Scratch::new(&format!("runs-diff-{}-{input:?}", size.label()));
            let mut s = studio(&sc);
            keep_sprint(&s, "plant-a", |_| {});
            keep_sprint(&s, "plant-b", |l| {
                use ob_studio::runs::format::Line;
                plant_throttle(l);
                if let Line::Frame(f) = l
                    && f.tick >= 100
                {
                    f.cars[0].position.y = 1.5;
                    f.cars[0].speed = 18.0;
                }
            });
            s.runs.changed();
            s.nav.workspace = Workspace::Runs;
            let (px, scale) = ((size.w, size.h), matrix::scale_of(size));
            s.nav.input = input;
            frames(&mut s, px, scale, 3);
            let (d, sm, ctx) = (dir(&s), sim(&s), s.ctx.clone());
            s.runs.open(&d, &sm, &ctx, "plant-a");
            frames(&mut s, px, scale, 3);
            s.runs.compare(&d, &sm, "plant-b");
            s.editor_pick_tab("difference");
            scratches.borrow_mut().push(sc);
            s
        },
        |s, l, _, _| {
            let mut p = vec![];
            if let Some(bottom) = l.bottom.filter(|_| matches!(l.bottom_dock, layout::Dock::Open(_))) {
                let shown = difference::drawn(&s.ctx);
                if shown.headline.is_empty() {
                    p.push("the report did not draw".into());
                }
                for r in &shown.rects {
                    if r.min.x < bottom.min.x - 1.0 || r.max.x > bottom.max.x + 1.0 {
                        p.push(format!("{r:?} sticks out of the dock {bottom:?}"));
                    }
                }
                if let Some(head) = shown.rects.first() {
                    p.extend(ob_testkit::matrix::clipped(matrix::rect(bottom), &[("headline", matrix::rect(*head))]));
                }
            }
            p
        },
    );
    assert!(drawn >= 12, "{drawn}");
}
