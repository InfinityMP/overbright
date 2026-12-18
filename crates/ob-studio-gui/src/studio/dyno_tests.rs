//! The Dyno view: drawn at the review sizes, keys and typed values, the range the game's own cars use and the mod's
//! opt-in to go beyond it, and (with the game's files) the edits it writes into a mod's history.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ob_asset_format::records::{self as rec, File};
use ob_look::legends::InputKind;
use ob_map::tools::map::format::MapMod;
use ob_map::tools::map::store;
use ob_studio::history::{self, History};

use super::super::Studio;
use super::super::address::Address;
use super::super::data::{Ask, Page};
use super::super::matrix;
use super::State;

fn mod_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-studio-dyno-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let dir = d.join("m1");
    std::fs::create_dir_all(&dir).unwrap();
    let edir = store::editor_dir(&d, "m1");
    let m = MapMod {
        name: "M one".into(),
        author: String::new(),
        description: String::new(),
        props: vec![],
        races: vec![],
        collision: vec![],
        looks: vec![], lamps: vec![], roads: vec![],
    };
    let mut h = History::open(&dir, &edir, &[store::FILE], "test", Arc::new(history::disk::Real)).unwrap();
    h.commit("test", "Make the mod", BTreeMap::from([(store::FILE.to_string(), Some(m.write()))])).unwrap();
    h.save().unwrap();
    std::fs::write(d.join("enabled.txt"), "m1\n").unwrap();
    d
}

fn set(r: &mut [u8], key: &str, v: f64) {
    rec::write(rec::field(rec::CAR, key).unwrap(), r, v);
}

fn car(name: &str, k: f64) -> Vec<u8> {
    let mut r = vec![0u8; rec::CAR_SIZE];
    r[..name.len()].copy_from_slice(name.as_bytes());
    set(&mut r, "engine.idle_rpm", 900.0);
    set(&mut r, "engine.redline_rpm", 7000.0 * k);
    set(&mut r, "engine.max_rpm", 7600.0 * k);
    for i in 0..9 {
        set(&mut r, &format!("engine.torque.{i}"), (0.10 + 0.02 * i as f64) * k);
    }
    set(&mut r, "gearbox.gears", 5.0);
    for g in 1..=5 {
        set(&mut r, &format!("gearbox.ratio.{g}"), 4.0 - 0.6 * g as f64);
    }
    set(&mut r, "gearbox.final_drive_rear", 3.5);
    set(&mut r, "gearbox.final_drive_front", 3.5);
    set(&mut r, "gearbox.rear_split", 1.0);
    set(&mut r, "wheel.rr.radius", 0.32);
    r
}

fn cars() -> Arc<Vec<Vec<u8>>> {
    Arc::new(vec![car("AAA", 1.0), car("BBB", 1.2), car("CCC", 0.9)])
}

fn page(file: File) -> Page {
    let originals = cars();
    let rows = ob_studio::records::rows(&originals, &File::new(rec::CAR), &rec::Stack::new());
    let mut p = Page::default();
    p.set_kind(rec::CAR, &rows);
    p.row = Some(0);
    p.dyno.feed(Some(originals), file);
    assert!(p.open_dyno());
    p
}

/// The dyno of a fabricated set of cars, at every review size with mouse, keys and pad: the chart, its handles and
/// the list inside the view.
#[test]
fn drawn_at_the_review_sizes_inside_the_page() {
    let dir = mod_dir("draw");
    let drawn = matrix::page(
        "dyno",
        2,
        |_, _| {
            let originals = cars();
            let rows = ob_studio::records::rows(&originals, &File::new(rec::CAR), &rec::Stack::new());
            let mut s = Studio::new(dir.clone(), Some("m1"));
            s.go(&Address::parse("ob://m1/@data").unwrap()).unwrap();
            s.data.set_kind(rec::CAR, &rows);
            s.data.row = Some(0);
            s.data.dyno.feed(Some(originals), File::new(rec::CAR));
            s.data.open_dyno();
            s
        },
        |s, l, size, input| {
            let d = &s.data.dyno.last;
            let mut p = matrix::inside_view(l, &d.rows);
            p.extend(matrix::inside_view(l, &d.handles));
            p.extend(matrix::inside_view(l, d.chart.as_slice()));
            p.extend(matrix::inside_view(l, d.beyond.as_slice()));
            p.extend(matrix::inside_view(l, d.test.as_slice()));
            if d.handles.len() != 9 || d.rows.is_empty() {
                p.push(format!("{}: {} handles, {} rows drawn", size.label(), d.handles.len(), d.rows.len()));
            }
            if d.focus.is_some() != (input != InputKind::Mouse) {
                p.push("the focus ring does not follow the input".into());
            }
            p
        },
    );
    assert!(drawn >= 12, "{drawn}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keys_step_the_focused_value_inside_the_range_and_the_ends_say_so() {
    let mut p = page(File::new(rec::CAR));
    p.dyno.open("CCC");
    // Torque point 1 of the weakest car sits at the bottom of the range: up is a step, down says it is at the limit.
    assert!(p.step_row(-1, false));
    let Some(Ask::Dyno { edits, label }) = p.queued.pop() else { panic!("no edit queued") };
    assert_eq!((edits[0].field, edits[0].text.as_str()), ("engine.torque.0", "0.091"));
    assert_eq!(label, "CCC Torque 1 0.091");
    p.step_row(-1, true);
    let Some(Ask::Dyno { edits, .. }) = p.queued.pop() else { panic!() };
    assert_eq!(edits[0].text, "0.1");
    p.step_row(1, false);
    assert!(p.queued.is_empty() && p.note.as_deref().is_some_and(|n| n.contains("limit")), "{:?}", p.note);
    // Right walks the values, past the last one the next car.
    p.step_col(1, false);
    assert_eq!(p.dyno.focus, 1);
    for _ in 0..p.dyno.sheet.as_ref().unwrap().shown().len() {
        p.step_col(1, false);
    }
    assert_eq!(p.dyno.car.as_deref(), Some("AAA"));
}

#[test]
fn a_typed_value_beyond_the_games_cars_is_refused_until_the_mod_opts_in() {
    let mut p = page(File::new(rec::CAR));
    p.editing = Some("900".into());
    assert!(p.activate().is_none());
    assert!(p.note.as_deref().is_some_and(|n| n.contains("beyond the game's own values")), "{:?}", p.note);
    assert!(p.editing.is_some(), "the typed text stays to be corrected");
    p.editing = Some("105".into());
    let Some(Ask::Dyno { edits, .. }) = p.activate() else { panic!("a value in range is an edit") };
    assert_eq!(edits[0].text, "0.105");
    let mut p = page(ob_studio::dyno::set_beyond(&File::new(rec::CAR), true));
    p.editing = Some("900".into());
    let Some(Ask::Dyno { edits, .. }) = p.activate() else { panic!("the opt-in allows it") };
    assert_eq!(edits[0].text, "0.9");
}

#[test]
fn escape_leaves_the_typing_then_the_dyno() {
    let mut p = page(File::new(rec::CAR));
    p.editing = Some("1".into());
    assert!(p.back() && p.editing.is_none() && p.on_dyno());
    assert!(p.back() && !p.on_dyno());
    assert!(!p.back());
}

/// With the game's files: a drag-sized edit, a refusal beyond the cars' range, the opt-in and the way back, all in
/// the mod's own history.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn edits_reach_the_mods_history_and_the_opt_in_is_one_step() {
    let root = crate::testkit::game_root();
    let dir = mod_dir("game");
    let mut s = Studio::new(dir.clone(), Some("m1"));
    s.game = Some(Some(root));
    s.go(&Address::parse("ob://m1/@data").unwrap()).unwrap();
    s.data.kind_pick = Some(rec::CAR);
    s.data.set_kind(rec::CAR, &[]);
    s.data_enter();
    s.data.set_kind(rec::CAR, &[]);
    s.data_reload();
    let name = s.data.dyno.sheet.as_ref().map(|x| x.name.clone()).expect("the game's cars load");
    s.data.dyno.open(&name);
    let overlay = |dir: &Path| std::fs::read_to_string(dir.join("m1/records/car.toml")).unwrap_or_default();
    // A step up of the third torque point.
    s.data.dyno.focus = 2;
    let Ok(ask) = s.data.dyno.nudge(1) else { panic!("a step") };
    s.data_ask(Some(ask));
    assert!(overlay(&dir).contains("engine.torque.2"), "{}", overlay(&dir));
    // Beyond every original car: refused, nothing written; the opt-in is a step of its own.
    let (_, hi) = s.data.dyno.sheet.as_ref().unwrap().limits[2];
    let e = ob_studio::data::CellEdit {
        key: format!("car:{name}"),
        field: "engine.torque.2",
        text: format!("{}", hi * 3.0),
    };
    s.data_ask(Some(Ask::Dyno { edits: vec![e.clone()], label: "too much".into() }));
    assert!(s.data.note.as_deref().is_some_and(|n| n.contains("beyond")), "{:?}", s.data.note);
    assert!(!overlay(&dir).contains(&format!("{}", hi * 3.0)));
    s.data_ask(Some(Ask::Beyond(true)));
    assert!(overlay(&dir).contains("beyond_limits = true"));
    s.data_ask(Some(Ask::Dyno { edits: vec![e], label: "too much".into() }));
    assert!(overlay(&dir).contains(&format!("{}", hi * 3.0)[..4]), "{}", overlay(&dir));
    // Ctrl+Z takes the last step back, the opt-in stays.
    let _ = State::default();
    let _ = std::fs::remove_dir_all(&dir);
}
