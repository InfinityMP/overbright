//! The Data page on a mods folder: its table from the Changes rows, sort and search, a cell edit as one undo step
//! of the mod's history, the jump to the Changes entry, by keyboard and by pad, drawn at the review sizes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::{Mat3, Vec2, Vec3};
use ob_look::legends::InputKind;

use super::super::Studio;
use super::super::address::Address;
use super::super::matrix;
use super::super::nav::{Area, Pad};
use super::super::shot::{frames, raw_input};
use super::super::workspace::Workspace;
use super::super::words;
use ob_studio::history;
use ob_studio::history::History;
use ob_map::tools::map::format::{CustomRace, MapMod, PropEdit, PropRef, RaceKind};
use ob_map::tools::map::store;

fn put(maps: &Path, folder: &str, m: &MapMod) {
    let dir = maps.join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let edir = store::editor_dir(maps, folder);
    let mut h = History::open(&dir, &edir, &[store::FILE], "test", Arc::new(history::disk::Real)).unwrap();
    h.commit("test", "Make the mod", BTreeMap::from([(store::FILE.to_string(), Some(m.write()))])).unwrap();
    h.save().unwrap();
}

fn maps(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-studio-data-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let race = |id: &str, name: &str, track: u16, kind: RaceKind, laps: u32| {
        let mut r = CustomRace::new(id, track, kind);
        r.name = name.into();
        r.laps = laps;
        r.checkpoints = vec![Vec2::ZERO; 4];
        r
    };
    let m = MapMod {
        name: "Harbour edits".into(),
        author: String::new(),
        description: String::new(),
        props: vec![PropEdit::Move {
            target: PropRef {
                region: "L4RA".into(),
                section: 1407,
                solid: "XO_DOME_ROOF".into(),
                at: Vec3::new(-860.2, -297.1, 12.0),
                nth: 0,
            },
            position: Vec3::new(-842.4, -297.1, 12.0),
            rotation: Mat3::IDENTITY,
        }],
        races: vec![
            race("b", "Bravo", 4002, RaceKind::Circuit, 3),
            race("a", "alpha", 4001, RaceKind::Sprint, 1),
            race("c", "Charlie", 4010, RaceKind::Drift, 1),
        ],
        collision: vec![],
        looks: vec![], lamps: vec![], roads: vec![],
    };
    put(&d, "harbour-edits", &m);
    std::fs::write(d.join("enabled.txt"), "harbour-edits\n").unwrap();
    d
}

fn key(k: egui::Key, ctrl: bool) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers { ctrl, command: ctrl, ..Default::default() },
    }
}

fn open(dir: &Path, size: (u32, u32)) -> Studio {
    let mut s = Studio::new(dir.to_path_buf(), Some("harbour-edits"));
    s.go(&Address::view("harbour-edits", "@world")).unwrap();
    frames(&mut s, size, 1.0, 1);
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::G, true)]));
    assert_eq!(s.nav.workspace, Workspace::Data);
    // Data has no rail entry of its own: opened over World, it does not light World.
    assert_eq!(s.nav.workspace.on_rail(), Workspace::World);
    assert_eq!(s.nav.workspace.rail_lit(), None);
    frames(&mut s, size, 1.0, 1);
    s
}

fn press(s: &mut Studio, size: (u32, u32), k: egui::Key) {
    s.frame(raw_input(size, 1.0, 0, vec![key(k, false)]));
}

fn names(s: &Studio) -> Vec<String> {
    let g = s.data.grid.as_ref().unwrap();
    (0..g.counts().1).map(|i| g.cell(i, 0).unwrap().text).collect()
}

fn laps_in_file(dir: &Path, id: &str) -> u32 {
    let text = std::fs::read_to_string(dir.join("harbour-edits").join(store::FILE)).unwrap();
    MapMod::parse(&text).unwrap().races.iter().find(|r| r.id == id).unwrap().laps
}

#[test]
fn sort_search_and_a_cell_edit_by_keyboard() {
    let dir = maps("keys");
    let size = (1280, 800);
    let mut s = open(&dir, size);
    // Props first; Tab-less: pick the Races tab as a click would.
    s.data.kind_pick = None;
    let rows = s.changes.data().unwrap().rows.clone();
    s.data.set_kind("race", &rows);
    assert_eq!(s.data.grid.as_ref().unwrap().counts(), (3, 3));
    // ↑ to the header, Enter sorts the Name column; Enter again turns it round.
    press(&mut s, size, egui::Key::ArrowUp);
    assert_eq!(s.data.row, None);
    press(&mut s, size, egui::Key::Enter);
    assert_eq!(names(&s), ["alpha", "Bravo", "Charlie"]);
    press(&mut s, size, egui::Key::Enter);
    assert_eq!(names(&s), ["Charlie", "Bravo", "alpha"]);
    s.data.grid.as_mut().unwrap().set_search("circuit");
    assert_eq!(names(&s), ["Bravo"]);
    s.data.grid.as_mut().unwrap().set_search("");
    // Down onto Charlie (sorted down), across to Laps, Enter edits, Enter keeps: one step in the file.
    press(&mut s, size, egui::Key::ArrowDown);
    press(&mut s, size, egui::Key::ArrowDown);
    assert_eq!(s.data.row, Some(1));
    for _ in 0..3 {
        press(&mut s, size, egui::Key::ArrowRight);
    }
    assert_eq!(s.data.col, 3);
    press(&mut s, size, egui::Key::Enter);
    assert_eq!(s.data.editing.as_deref(), Some("3"));
    s.data.editing = Some("4".into());
    press(&mut s, size, egui::Key::Enter);
    assert!(s.data.editing.is_none());
    assert_eq!(laps_in_file(&dir, "b"), 4, "{:?}", s.data.note);
    assert!(s.data.note.as_deref().unwrap().starts_with("Laps 4"));
    let (_, l) = frames(&mut s, size, 1.0, 1);
    assert!(l.problems().is_empty());
    // The cell reads 4 and says it is yours.
    let c = s.data.grid.as_ref().unwrap().cell(1, 3).unwrap();
    assert_eq!((c.text.as_str(), c.yours), ("4", true));
    // Ctrl+Z takes it back through the history.
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::Z, true)]));
    assert_eq!(laps_in_file(&dir, "b"), 3);
    assert_eq!(s.data.grid.as_ref().unwrap().cell(1, 3).unwrap().text, "3");
    // Esc leaves an edit without writing.
    press(&mut s, size, egui::Key::Enter);
    s.data.editing = Some("9".into());
    press(&mut s, size, egui::Key::Escape);
    assert!(s.data.editing.is_none());
    assert_eq!(laps_in_file(&dir, "b"), 3);
    // A refused value changes nothing and says why.
    press(&mut s, size, egui::Key::Enter);
    s.data.editing = Some("99".into());
    press(&mut s, size, egui::Key::Enter);
    assert!(s.data.note.as_deref().unwrap().starts_with("Not changed"), "{:?}", s.data.note);
    assert_eq!(laps_in_file(&dir, "b"), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_read_only_column_and_props_without_the_editor_say_so() {
    let dir = maps("ro");
    let size = (1280, 800);
    let mut s = open(&dir, size);
    // Props: Object cannot be changed here.
    assert_eq!(s.data.grid.as_ref().unwrap().kind, "placement");
    press(&mut s, size, egui::Key::Enter);
    assert!(s.data.editing.is_none());
    assert!(s.data.note.as_deref().unwrap().contains("cannot be changed here yet"));
    // Position needs World's loaded city when World has no session: the note says so, the file is as it was.
    press(&mut s, size, egui::Key::ArrowRight);
    press(&mut s, size, egui::Key::Enter);
    s.data.editing = Some("1, 2, 3".into());
    press(&mut s, size, egui::Key::Enter);
    assert!(s.data.note.as_deref().unwrap().contains("open World"), "{:?}", s.data.note);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_row_leads_to_its_changes_entry() {
    let dir = maps("jump");
    let size = (1280, 800);
    let mut s = open(&dir, size);
    let rows = s.changes.data().unwrap().rows.clone();
    s.data.set_kind("race", &rows);
    s.data.row = Some(0);
    let key = s.data.grid.as_ref().unwrap().key(0).unwrap().to_string();
    let ask = s.data.focused_changes().unwrap();
    assert!(matches!(ask, super::Ask::Changes { .. }));
    s.data_show_changes("race", &key);
    assert_eq!(s.nav.workspace, Workspace::Changes);
    let p = &s.changes;
    let (g, _) = p.lines()[p.focus];
    assert_eq!(p.rows()[g].key, key);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pad_walks_and_edits_a_switch() {
    let dir = maps("pad");
    let size = (1024, 768);
    let mut s = open(&dir, size);
    let rows = s.changes.data().unwrap().rows.clone();
    s.data.set_kind("race", &rows);
    s.data.grid.as_mut().unwrap().sort_by(0);
    s.pad(Pad::Down, InputKind::Xbox);
    assert_eq!(s.data.row, Some(1));
    for _ in 0..4 {
        s.pad(Pad::Right, InputKind::Xbox);
    }
    assert_eq!(s.data.col, 4);
    s.pad(Pad::A, InputKind::Xbox); // Backward flips at once
    let text = std::fs::read_to_string(dir.join("harbour-edits").join(store::FILE)).unwrap();
    let m = MapMod::parse(&text).unwrap();
    assert!(m.races.iter().find(|r| r.id == "b").unwrap().backward, "{:?}", s.data.note);
    let (_, l) = frames(&mut s, size, 1.0, 1);
    assert!(l.legend.is_some() && s.data.last.focus.is_some());
    assert_eq!(s.nav.area, Area::View);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn drawn_at_the_review_sizes_inside_the_page() {
    let dir = maps("draw");
    for kind in ["placement", "race"] {
        let drawn = matrix::page(
            &format!("data {kind}"),
            2,
            |_, _| {
                let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
                s.go(&Address::parse("ob://harbour-edits/@data").unwrap()).unwrap();
                let rows = s.changes.data().unwrap().rows.clone();
                s.data.set_kind(kind, &rows);
                // Several cells selected, so the highlight and the focus are in the review too.
                let last = s.data.grid.as_ref().map_or(0, |g| g.counts().1).saturating_sub(1);
                s.data.row = Some(last.min(1));
                s.data.anchor = Some((0, 0));
                s
            },
            |s, l, size, input| {
                let last = &s.data.last;
                let mut p = matrix::inside_view(l, &last.rows);
                if last.rows.is_empty() || last.header.is_none() {
                    p.push(format!("{}: no rows or header drawn", size.label()));
                }
                if last.focus.is_some() != (input != InputKind::Mouse) {
                    p.push("the focus ring does not follow the input".into());
                }
                p
            },
        );
        assert!(drawn >= 12, "{drawn}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The game's own records (Cars, Parts, Preset cars), drawn at the review sizes from records made in the test: the
/// tabs fit beside the title and the wide tables scroll inside the page.
#[test]
fn the_record_kinds_draw_at_the_review_sizes() {
    use ob_asset_format::records as rec;
    let dir = maps("draw-records");
    let records = |kind: &str| -> Vec<Vec<u8>> {
        (0..3)
            .map(|i| {
                let mut r = vec![0u8; rec::record_size(kind)];
                let name = format!("REC{i}");
                match kind {
                    rec::PART => r[0] = i as u8,
                    // Where a built record keeps its name.
                    rec::PLACE => r[0x20..0x20 + name.len()].copy_from_slice(name.as_bytes()),
                    rec::DISTRICT => {
                        let n = ob_asset_format::districts::NAME_AT;
                        r[n..n + name.len()].copy_from_slice(name.as_bytes())
                    }
                    rec::PRESET => r[0x28..0x28 + name.len()].copy_from_slice(name.as_bytes()),
                    _ => r[..name.len()].copy_from_slice(name.as_bytes()),
                }
                r
            })
            .collect()
    };
    for kind in ob_studio::records::KINDS {
        let originals = records(kind);
        let rows = ob_studio::records::rows(&originals, &rec::File::new(kind), &rec::Stack::new());
        assert_eq!(rows.len(), 3, "{kind}");
        let drawn = matrix::page(
            &format!("data {kind}"),
            2,
            |_, _| {
                let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
                s.go(&Address::parse("ob://harbour-edits/@data").unwrap()).unwrap();
                s.data.set_kind(kind, &rows);
                s.data.row = Some(1);
                s
            },
            |s, l, size, input| {
                let last = &s.data.last;
                let mut p = matrix::inside_view(l, &last.rows);
                if last.rows.is_empty() || last.header.is_none() {
                    p.push(format!("{}: no rows or header drawn", size.label()));
                }
                if last.focus.is_some() != (input != InputKind::Mouse) {
                    p.push("the focus ring does not follow the input".into());
                }
                p
            },
        );
        assert!(drawn >= 12, "{kind}: {drawn}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn races_open(name: &str) -> (PathBuf, Studio) {
    let dir = maps(name);
    let mut s = open(&dir, (1280, 800));
    let rows = s.changes.data().unwrap().rows.clone();
    s.data.set_kind("race", &rows);
    s.data.grid.as_mut().unwrap().sort_by(0); // alpha, Bravo, Charlie
    (dir, s)
}

fn shift(k: egui::Key) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers { shift: true, ..Default::default() },
    }
}

fn backward_in_file(dir: &Path) -> Vec<(String, bool)> {
    let text = std::fs::read_to_string(dir.join("harbour-edits").join(store::FILE)).unwrap();
    MapMod::parse(&text).unwrap().races.iter().map(|r| (r.id.clone(), r.backward)).collect()
}

#[test]
fn shift_arrows_select_and_one_value_fills_the_selection_as_one_step() {
    let (dir, mut s) = races_open("fill");
    let size = (1280, 800);
    s.data.row = Some(1);
    s.data.col = 4;
    s.frame(raw_input(size, 1.0, 0, vec![shift(egui::Key::ArrowDown)]));
    assert_eq!(s.data.span().map(|x| x.cells()), Some(2));
    press(&mut s, size, egui::Key::Enter);
    assert_eq!(s.data.editing.as_deref(), Some("no"));
    s.data.editing = Some("yes".into());
    press(&mut s, size, egui::Key::Enter);
    let now = backward_in_file(&dir);
    assert!(now.iter().filter(|(id, _)| id != "a").all(|(_, b)| *b), "{now:?} {:?}", s.data.note);
    assert!(s.data.note.as_deref().unwrap().starts_with("Fill 2 cells"), "{:?}", s.data.note);
    // One Ctrl+Z takes both back.
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::Z, true)]));
    assert!(backward_in_file(&dir).iter().all(|(_, b)| !*b));
    // Esc ends the selection first.
    press(&mut s, size, egui::Key::Escape);
    assert!(!s.data.multi());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_paste_goes_in_as_one_step_and_a_bad_cell_refuses_it_all() {
    let (dir, mut s) = races_open("paste");
    let size = (1280, 800);
    let before = backward_in_file(&dir);
    s.data.row = Some(0);
    s.data.col = 0;
    s.frame(raw_input(size, 1.0, 0, vec![egui::Event::Paste("One\tcircuit\nTwo\tdrift".into())]));
    assert!(s.data.note.as_deref().unwrap().starts_with("Paste 4 cells"), "{:?}", s.data.note);
    let text = std::fs::read_to_string(dir.join("harbour-edits").join(store::FILE)).unwrap();
    assert!(text.contains("name = One") && text.contains("name = Two"));
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::Z, true)]));
    assert_eq!(names(&s), ["alpha", "Bravo", "Charlie"]);
    // Laps 99 in the second row: nothing is written, the note names the cell.
    let file = std::fs::read(dir.join("harbour-edits").join(store::FILE)).unwrap();
    s.frame(raw_input(size, 1.0, 0, vec![egui::Event::Paste("X\tcircuit\t4002\t99".into())]));
    let note = s.data.note.clone().unwrap();
    assert!(note.starts_with("Not pasted") && note.contains("Laps") && note.contains("range"), "{note}");
    assert_eq!(std::fs::read(dir.join("harbour-edits").join(store::FILE)).unwrap(), file);
    assert_eq!(backward_in_file(&dir), before);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_table_goes_out_as_csv_and_comes_back_by_the_same_checks() {
    let (dir, mut s) = races_open("csv");
    let size = (1280, 800);
    let file = dir.join("harbour-edits").join(".editor").join("reference").join("race.csv");
    // Importing before exporting says what to do.
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::I, true)]));
    assert_eq!(s.data.note.as_deref(), Some(words::NO_TABLE_FILE_YET));
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::E, true)]));
    let csv = std::fs::read_to_string(&file).unwrap();
    assert_eq!(csv, s.data.grid.as_ref().unwrap().csv());
    let mod_file = std::fs::read(dir.join("harbour-edits").join(store::FILE)).unwrap();
    // Nothing changed in it: nothing is made, the mod's file is byte-identical.
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::I, true)]));
    assert_eq!(s.data.note.as_deref(), Some(words::NOTHING_TO_CHANGE));
    assert_eq!(std::fs::read(dir.join("harbour-edits").join(store::FILE)).unwrap(), mod_file);
    // A bad cell refuses the file.
    std::fs::write(&file, csv.replace(",3,no,", ",99,no,")).unwrap();
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::I, true)]));
    assert!(s.data.note.as_deref().unwrap().starts_with("Not imported"), "{:?}", s.data.note);
    assert_eq!(std::fs::read(dir.join("harbour-edits").join(store::FILE)).unwrap(), mod_file);
    // An edited one is one step.
    std::fs::write(&file, csv.replace(",3,no,", ",4,no,")).unwrap();
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::I, true)]));
    assert_eq!(laps_in_file(&dir, "b"), 4, "{:?}", s.data.note);
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::Z, true)]));
    assert_eq!(laps_in_file(&dir, "b"), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pad_extends_a_selection_and_fills_it() {
    let (dir, mut s) = races_open("padfill");
    let size = (1024, 768);
    s.data.row = Some(1);
    s.data.col = 4;
    s.pad(Pad::View, InputKind::Xbox);
    s.pad(Pad::Down, InputKind::Xbox);
    assert!(s.data.multi());
    s.pad(Pad::A, InputKind::Xbox);
    assert!(s.data.editing.is_some());
    s.data.editing = Some("yes".into());
    s.pad(Pad::A, InputKind::Xbox);
    assert!(backward_in_file(&dir).iter().filter(|(id, _)| id != "a").all(|(_, b)| *b));
    s.pad(Pad::B, InputKind::Xbox);
    assert!(!s.data.multi() && !s.data.extend);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fifty_thousand_rows_draw_only_the_visible_ones() {
    let (dir, mut s) = races_open("big");
    let size = (1280, 800);
    let rows: Vec<ob_studio::changes::Row> = (0..50_000)
        .map(|i| ob_studio::changes::Row {
            kind: "race",
            key: format!("big:r{i}"),
            added: true,
            values: vec![ob_studio::changes::Value {
                field: "laps".into(),
                from: ob_studio::changes::From::Yours,
                game: Some(toml::Value::Integer(1 + i % 20)),
                yours: Some(toml::Value::Integer(1 + i % 20)),
                original: None,
            }],
        })
        .collect();
    s.data.grid = ob_studio::data::Grid::from_rows("race", &rows);
    s.data.row = Some(0);
    let t = std::time::Instant::now();
    frames(&mut s, size, 1.0, 3);
    assert!(s.data.last.rows.len() <= s.data.shown + 2, "{} rows drawn", s.data.last.rows.len());
    // Down to the far end: still only the visible rows, and the focus is on screen.
    s.data.row = Some(49_999);
    frames(&mut s, size, 1.0, 3);
    assert!(s.data.last.rows.len() <= s.data.shown + 2);
    assert!(s.data.last.focus.is_some());
    s.data.select_all();
    assert_eq!(s.data.span().map(|x| x.cells()), Some(50_000 * 6));
    frames(&mut s, size, 1.0, 2);
    assert!(s.data.last.rows.len() <= s.data.shown + 2);
    assert!(t.elapsed().as_secs() < 30, "{:?}", t.elapsed());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn data_opens_on_the_first_tab_with_values() {
    let dir = maps("first-tab");
    let size = (1280, 800);
    // A mod with props and races opens on Props, as before.
    let s = open(&dir, size);
    assert_eq!(s.data.kind, "placement");
    // A mod with races alone opens on Races, not on an empty Props tab.
    let text = std::fs::read_to_string(dir.join("harbour-edits").join(store::FILE)).unwrap();
    let mut m = MapMod::parse(&text).unwrap();
    m.props.clear();
    put(&dir, "harbour-edits", &m);
    let s = open(&dir, size);
    assert_eq!(s.data.kind, "race");
    assert_eq!(s.data.grid.as_ref().unwrap().counts(), (3, 3));
}

fn originals() -> Vec<ob_studio::strings::Original> {
    use ob_formats::formats::hash::bin_hash;
    let o = |l: &str, t: &str| ob_studio::strings::Original { hash: bin_hash(l), label: Some(l.into()), text: t.into() };
    vec![
        o("IND_ALPHA", "Press START"),
        o("IND_BRAVO", "A much longer text that a dialog shows, with a second sentence that runs on and on across the whole width of the table so the cell has to clip it"),
        o("IND_CHARLIE", "Back"),
    ]
}

/// A Studio on the mod with the game's strings given (no game folder is read).
fn strings_open(name: &str, size: (u32, u32)) -> (PathBuf, Studio) {
    let dir = maps(name);
    let mut s = open(&dir, size);
    let root = PathBuf::from("no-such-game-folder");
    s.game = Some(Some(root.clone()));
    s.text_originals = Some((root, "English".into(), Arc::new(originals())));
    let rows = s.changes.data().unwrap().rows.clone();
    s.data.kind = ob_studio::strings::KIND;
    s.data.load(&rows);
    s.data_reload();
    s.data.row = Some(0);
    (dir, s)
}

fn strings_file(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("harbour-edits/text/english/strings.toml")).unwrap_or_default()
}

#[test]
fn a_string_is_edited_as_one_undo_step_and_the_tables_come_back() {
    let size = (1280, 800);
    let (dir, mut s) = strings_open("strings", size);
    let g = s.data.grid.as_ref().unwrap();
    assert_eq!(g.counts(), (3, 3));
    assert_eq!(g.cell(0, 0).unwrap().text, "IND_ALPHA");
    // Down to the Text column, Enter edits, Enter keeps: one step in the mod's file.
    press(&mut s, size, egui::Key::ArrowRight);
    assert_eq!(s.data.col, 1);
    press(&mut s, size, egui::Key::Enter);
    assert_eq!(s.data.editing.as_deref(), Some("Press START"), "row {:?} note {:?}", s.data.row, s.data.note);
    s.data.editing = Some("Drücke START".into());
    press(&mut s, size, egui::Key::Enter);
    assert!(strings_file(&dir).contains("text = \"Drücke START\""), "{:?}", s.data.note);
    let c = s.data.grid.as_ref().unwrap().cell(0, 1).unwrap();
    assert_eq!((c.text.as_str(), c.yours, c.original.as_deref()), ("Drücke START", true, Some("Press START")));
    let (_, l) = frames(&mut s, size, 1.0, 1);
    assert!(l.problems().is_empty());
    // The label cannot be changed here.
    press(&mut s, size, egui::Key::ArrowLeft);
    press(&mut s, size, egui::Key::Enter);
    assert!(s.data.editing.is_none());
    // A text with a NUL is refused and says why.
    s.data_edit("strings", "strings:IND_BRAVO", "text", "a\0b");
    assert!(s.data.note.as_deref().unwrap().starts_with("Not changed"), "{:?}", s.data.note);
    // Ctrl+Z takes the edit back through the history.
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::Z, true)]));
    assert!(!strings_file(&dir).contains("Drücke"), "{}", strings_file(&dir));
    assert_eq!(s.data.grid.as_ref().unwrap().cell(0, 1).unwrap().text, "Press START");
    // Several strings as one step, then both translators' tables.
    let edits: Vec<_> = [("strings:IND_ALPHA", "Eins"), ("strings:IND_CHARLIE", "Zurück")]
        .iter()
        .map(|(k, t)| ob_studio::data::CellEdit { key: k.to_string(), field: "text", text: t.to_string() })
        .collect();
    s.data_ask(Some(super::Ask::Cells { kind: "strings", edits, label: "Fill 2 cells".into(), refused: "Not changed".into() }));
    assert!(strings_file(&dir).contains("Zurück"));
    s.data_ask(Some(super::Ask::Export));
    let reference = ob_studio::browser::gltf::reference_dir(&dir.join("harbour-edits"));
    let csv = std::fs::read_to_string(reference.join("strings-english.csv")).unwrap();
    let po = std::fs::read_to_string(reference.join("strings-english.po")).unwrap();
    assert!(csv.contains("IND_CHARLIE") && csv.contains("Zurück") && po.contains("msgstr \"Zurück\""), "{csv}");
    // Translate in the PO table and bring it back: one more step.
    std::fs::write(reference.join("strings-english.po"), po.replace("msgstr \"Zurück\"", "msgstr \"Zurück!\"")).unwrap();
    s.data_ask(Some(super::Ask::Import));
    assert!(strings_file(&dir).contains("Zurück!"), "{:?}", s.data.note);
    assert!(s.data.note.as_deref().unwrap().contains("Import"), "{:?}", s.data.note);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Strings tab, drawn at the review sizes from strings made in the test: the tab fits beside the others and the
/// long text clips inside the page.
#[test]
fn the_strings_kind_draws_at_the_review_sizes() {
    let dir = maps("draw-strings");
    let mut mine = ob_asset_format::strings::Table::default();
    mine.set(ob_formats::formats::hash::bin_hash("IND_ALPHA"), Some("IND_ALPHA"), "Drücke START");
    let rows = ob_studio::strings::rows(&originals(), &mine, &[]);
    let drawn = matrix::page(
        "data strings",
        2,
        |_, _| {
            let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
            s.go(&Address::parse("ob://harbour-edits/@data").unwrap()).unwrap();
            s.data.set_kind(ob_studio::strings::KIND, &rows);
            s.data.row = Some(1);
            s
        },
        |s, l, size, input| {
            let last = &s.data.last;
            let mut p = matrix::inside_view(l, &last.rows);
            if last.rows.is_empty() || last.header.is_none() {
                p.push(format!("{}: no rows or header drawn", size.label()));
            }
            if last.focus.is_some() != (input != InputKind::Mouse) {
                p.push("the focus ring does not follow the input".into());
            }
            p
        },
    );
    assert!(drawn >= 12, "{drawn}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn chord(s: &mut Studio, size: (u32, u32), k: egui::Key) {
    let m = egui::Modifiers { ctrl: true, command: true, shift: true, ..Default::default() };
    s.frame(raw_input(
        size,
        1.0,
        0,
        vec![egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m }],
    ));
}

fn type_in(s: &mut Studio, size: (u32, u32), text: &str) {
    s.frame(raw_input(size, 1.0, 0, vec![egui::Event::Text(text.into())]));
}

fn undo(s: &mut Studio, size: (u32, u32)) {
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::Z, true)]));
}

fn language_file(dir: &Path, key: &str) -> String {
    std::fs::read_to_string(dir.join(format!("harbour-edits/text/{key}/language.toml"))).unwrap_or_default()
}

/// Add language by keyboard: Ctrl+Shift+L, the name typed, Enter; one history step with the manifest the command line
/// writes, Ctrl+Z takes it back; a bad name and a language the mod has are refused with the reason.
#[test]
fn a_language_is_added_by_keyboard_as_one_undo_step() {
    use super::super::strings_form::Part;
    let size = (1280, 800);
    let (dir, mut s) = strings_open("add-language", size);
    let before = History::open_read(
        &dir.join("harbour-edits"),
        &store::editor_dir(&dir, "harbour-edits"),
        &ob_studio::mod_docs(&dir.join("harbour-edits")),
        Arc::new(history::disk::Real),
    )
    .unwrap()
    .seq();
    chord(&mut s, size, egui::Key::L);
    assert_eq!(s.strings_form.as_ref().map(|d| d.part()), Some(Part::Name), "{:?}", s.data.note);
    frames(&mut s, size, 1.0, 2);
    // A name that is none: refused, the dialog stays and says why.
    type_in(&mut s, size, "9 lives");
    press(&mut s, size, egui::Key::Enter);
    let d = s.strings_form.as_ref().expect("refused: the dialog stays");
    assert!(d.tried && d.check().unwrap_err().contains("letters, digits"), "{:?}", d.check());
    s.strings_form.as_mut().unwrap().name = "Klingon".into();
    press(&mut s, size, egui::Key::Enter);
    assert!(s.strings_form.is_none(), "{:?}", s.strings_form.as_ref().map(|d| d.failed.clone()));
    // The manifest the command line writes, and the step is named for it.
    let want = ob_asset_format::strings::render_language("Klingon");
    assert_eq!(language_file(&dir, "klingon"), want);
    assert!(s.data.note.as_deref().unwrap().starts_with("Add language Klingon"), "{:?}", s.data.note);
    // Again: the mod has it.
    chord(&mut s, size, egui::Key::L);
    s.strings_form.as_mut().unwrap().name = "klingon".into();
    assert!(s.strings_form.as_ref().unwrap().check().unwrap_err().contains("exists already"));
    press(&mut s, size, egui::Key::Escape);
    assert!(s.strings_form.is_none());
    // Ctrl+Z takes the language back.
    undo(&mut s, size);
    assert_eq!(language_file(&dir, "klingon"), "", "{:?}", s.verdict);
    let _ = before;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Add string by keyboard: the label and the text in the language, Enter; one step, Ctrl+Z takes it back; a name that
/// is no label is refused. Two languages are one step too.
#[test]
fn a_string_is_added_by_keyboard_as_one_undo_step() {
    let size = (1280, 800);
    let (dir, mut s) = strings_open("add-string", size);
    chord(&mut s, size, egui::Key::N);
    assert!(s.strings_form.is_some(), "{:?}", s.data.note);
    frames(&mut s, size, 1.0, 2);
    s.strings_form.as_mut().unwrap().name = "not a label".into();
    s.strings_form.as_mut().unwrap().texts[0] = "Hello".into();
    press(&mut s, size, egui::Key::Enter);
    assert!(s.strings_form.as_ref().unwrap().tried);
    assert!(s.strings_form.as_ref().unwrap().check().unwrap_err().contains("Not a label"));
    s.strings_form.as_mut().unwrap().name = "MY_NEW_LABEL".into();
    s.strings_form.as_mut().unwrap().texts[0] = String::new();
    // No text yet.
    assert!(s.strings_form.as_ref().unwrap().check().unwrap_err().contains("at least one language"));
    s.strings_form.as_mut().unwrap().texts[0] = "Hello there".into();
    press(&mut s, size, egui::Key::Enter);
    assert!(s.strings_form.is_none(), "{:?}", s.strings_form.as_ref().map(|d| d.failed.clone()));
    let file = strings_file(&dir);
    assert!(file.contains("MY_NEW_LABEL") && file.contains("Hello there"), "{file}");
    let grid = s.data.grid.as_ref().unwrap();
    assert_eq!(grid.counts().1, 4, "the new string is a row");
    undo(&mut s, size);
    assert!(!strings_file(&dir).contains("MY_NEW_LABEL"), "{}", strings_file(&dir));
    // Several languages as one step (the history's step, not the window's: the game's strings are given).
    let originals = originals();
    let sets: Vec<_> = ["English", "French"]
        .iter()
        .map(|l| {
            let e = ob_studio::data::CellEdit {
                key: "strings:ANOTHER_LABEL".into(),
                field: "text",
                text: format!("Text {l}"),
            };
            (l.to_string(), originals.clone(), vec![e])
        })
        .collect();
    let session = None;
    s.changes.edit_strings_in(session, "harbour-edits", &sets, "Add string ANOTHER_LABEL").unwrap();
    assert!(strings_file(&dir).contains("Text English"));
    assert!(
        std::fs::read_to_string(dir.join("harbour-edits/text/french/strings.toml")).unwrap().contains("Text French")
    );
    undo(&mut s, size);
    assert!(!strings_file(&dir).contains("Text English"));
    assert!(
        !std::fs::read_to_string(dir.join("harbour-edits/text/french/strings.toml"))
            .unwrap_or_default()
            .contains("Text French")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The pad: X's menu offers both (here asked as the menu does), D-pad and A and B walk the dialog, ◀ ▶ pick the
/// language; the page's buttons ask the same.
#[test]
fn the_pad_adds_a_language_and_a_string() {
    use super::super::strings_form::{Mode, Part};
    let size = (1280, 800);
    let (dir, mut s) = strings_open("add-pad", size);
    s.strings_form_open(Mode::Language);
    s.strings_form.as_mut().unwrap().name = "Elvish".into();
    s.pad(Pad::A, InputKind::Xbox);
    assert!(s.strings_form.is_none());
    assert!(language_file(&dir, "elvish").contains("Elvish"));
    // The page's Add string button asks as the key does; Down, Down: the text; ◀ ▶ on the language.
    s.data_ask(Some(super::Ask::AddString));
    let d = s.strings_form.as_mut().unwrap();
    d.name = "PAD_LABEL".into();
    s.pad(Pad::Down, InputKind::Xbox);
    assert_eq!(s.strings_form.as_ref().unwrap().part(), Part::Language);
    let n = s.strings_form.as_ref().unwrap().languages.len();
    let first = s.strings_form.as_ref().unwrap().lang;
    s.pad(Pad::Right, InputKind::Xbox);
    assert_eq!(s.strings_form.as_ref().unwrap().lang, (first + 1) % n);
    s.pad(Pad::Left, InputKind::Xbox);
    assert_eq!(s.strings_form.as_ref().unwrap().lang, first);
    s.strings_form.as_mut().unwrap().texts[first] = "Pad text".into();
    s.pad(Pad::B, InputKind::Xbox);
    assert!(s.strings_form.is_none());
    assert!(!strings_file(&dir).contains("PAD_LABEL"));
    // A on Add writes it.
    s.strings_form_open(Mode::String);
    s.strings_form.as_mut().unwrap().name = "PAD_LABEL".into();
    s.strings_form.as_mut().unwrap().texts[first] = "Pad text".into();
    for _ in 0..3 {
        s.pad(Pad::Down, InputKind::Xbox);
    }
    assert_eq!(s.strings_form.as_ref().unwrap().part(), Part::Add);
    s.pad(Pad::A, InputKind::Xbox);
    assert!(s.strings_form.is_none());
    assert!(strings_file(&dir).contains("Pad text"), "{:?}", s.data.note);
    // Off the Strings tab the keys say so and open nothing.
    s.data.kind = ob_studio::data::KINDS[0];
    s.strings_form_open(Mode::String);
    assert!(s.strings_form.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Both dialogs and the Strings tab with its four buttons at the review sizes, for the mouse, keys and pad: every
/// part inside the window.
#[test]
fn the_strings_dialogs_draw_at_the_review_sizes() {
    // The thirteen languages of a full game and one a pack adds.
    const LANGUAGES: [&str; 14] = [
        "Chinese", "Danish", "Dutch", "English", "French", "German", "Italian", "Japanese", "Korean", "Klingon",
        "Spanish", "Swedish", "Thailand", "Portuguese",
    ];
    use super::super::strings_form::Mode;
    let dir = maps("draw-strings-form");
    for mode in [Mode::Language, Mode::String] {
        let name = if mode == Mode::Language { "strings add language" } else { "strings add string" };
        let drawn = matrix::page(
            name,
            2,
            |_, _| {
                let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
                s.go(&Address::parse("ob://harbour-edits/@data").unwrap()).unwrap();
                let root = PathBuf::from("no-such-game-folder");
                s.game = Some(Some(root.clone()));
                s.text_originals = Some((root, "English".into(), Arc::new(originals())));
                let rows = ob_studio::strings::rows(&originals(), &Default::default(), &[]);
                s.data.set_kind(ob_studio::strings::KIND, &rows);
                s.strings_form_open(mode);
                let d = s.strings_form.as_mut().unwrap();
                d.name = "A_rather_long_label_to_see_it_fit_in_the_box".into();
                if mode == Mode::String {
                    d.languages = LANGUAGES.map(String::from).to_vec();
                    d.texts = vec!["A text".into(); LANGUAGES.len()];
                }
                s
            },
            |s, l, size, _| {
                let mut p = vec![];
                // Every language has a chip in the card: its name is drawn, and ← → reach it.
                if mode == Mode::String {
                    let (out, _) = frames(s, (size.w, size.h), matrix::scale_of(size), 1);
                    let mut text = vec![];
                    fn walk(sh: &egui::Shape, v: &mut Vec<String>) {
                        match sh {
                            egui::Shape::Text(t) => v.push(t.galley.text().to_string()),
                            egui::Shape::Vec(l) => l.iter().for_each(|x| walk(x, v)),
                            _ => {}
                        }
                    }
                    out.shapes.iter().for_each(|c| walk(&c.shape, &mut text));
                    for n in LANGUAGES {
                        if !text.iter().any(|t| t == n) {
                            p.push(format!("{}: the language {n} has no chip", size.label()));
                        }
                    }
                }
                if s.strings_form.is_none() {
                    p.push(format!("{}: the dialog is gone", size.label()));
                }
                let h = if mode == Mode::String { 398.0 + 34.0 } else { 258.0 };
                if l.size.y < h {
                    p.push(format!("{}: the card does not fit", size.label()));
                }
                p
            },
        );
        assert!(drawn >= 12, "{drawn}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// ← → on the language row reach every language, wrapping round.
#[test]
fn the_language_row_reaches_every_language() {
    use super::super::strings_form::Dialog;
    let all: Vec<String> = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "Klingon"].map(String::from).to_vec();
    let mut d = Dialog::string(all.clone(), "A");
    d.step(1);
    let mut seen = vec![d.lang];
    for _ in 1..all.len() {
        assert!(d.pick(1));
        seen.push(d.lang);
    }
    assert_eq!(seen, (0..all.len()).collect::<Vec<_>>());
    assert!(d.pick(1));
    assert_eq!(d.lang, 0, "wraps round");
}

/// The text shapes of a frame, each as (text, the part of it that shows after the clip).
fn shown_texts(out: &egui::FullOutput) -> Vec<(String, egui::Rect, f32)> {
    fn walk(shape: &egui::epaint::Shape, clip: egui::Rect, into: &mut Vec<(String, egui::Rect, f32)>) {
        match shape {
            egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, into)),
            egui::epaint::Shape::Text(t) => {
                let whole = t.galley.rect.translate(t.pos.to_vec2());
                into.push((t.galley.text().to_string(), whole.intersect(clip), whole.width()));
            }
            _ => {}
        }
    }
    let mut into = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, c.clip_rect, &mut into);
    }
    into
}

/// What the window draws, not what the model holds: with the game's own records (the loader the window uses) every
/// Data tab shows its column labels and its cells as text a person can read, at the smallest and the largest size.
/// (The Cars table has dozens of columns; a width of nothing per column once drew it blank.)
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_data_tab_draws_readable_labels_and_cells_with_the_games_records() {
    let root = crate::testkit::game_root();
    let dir = maps("readable");
    let mut problems = Vec::new();
    for kind in ob_studio::data::all_kinds() {
        for size in [(960u32, 600u32), (1920, 1080)] {
            let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
            s.game = Some(Some(root.clone()));
            s.go(&Address::parse("ob://harbour-edits/@data").unwrap()).unwrap();
            s.data.set_kind(kind, &[]);
            s.data_reload();
            let mut out = None;
            for i in 0..3 {
                out = Some(s.frame(raw_input(size, 1.0, i, vec![])));
            }
            let texts = shown_texts(&out.unwrap());
            let Some(grid) = s.data.grid.as_ref() else {
                problems.push(format!("{kind} {size:?}: no table"));
                continue;
            };
            let records = ob_studio::records::kind(kind).is_some();
            let rows = grid.counts().1;
            let first_key = grid.key(0).unwrap_or_default().to_string();
            if records && rows == 0 {
                problems.push(format!("{kind} {size:?}: no rows from the game's records"));
            }
            let labels: Vec<String> = grid.columns.iter().map(|c| c.label.to_string()).collect();
            let head = s.data.last.header.unwrap_or(egui::Rect::NOTHING);
            // The header: the first labels are there and show most of their letters.
            let seen = |t: &str, area: egui::Rect| {
                texts.iter().any(|(x, r, whole)| {
                    x.trim_end_matches(['▲', '▼', ' ']) == t && area.intersects(*r) && r.width() >= 0.6 * whole && r.width() >= 24.0
                })
            };
            for l in labels.iter().take(2) {
                if !seen(l, head) {
                    problems.push(format!("{kind} {size:?}: header `{l}` is not readable in {head:?}"));
                }
            }
            if let Some(first) = s.data.last.rows.first() {
                let readable = texts
                    .iter()
                    .filter(|(x, r, whole)| !x.is_empty() && x != "-" && first.intersects(*r) && r.width() >= 0.6 * whole && r.width() >= 8.0)
                    .count();
                if readable == 0 {
                    problems.push(format!("{kind} {size:?}: the first row shows no cell text"));
                }
            } else if rows > 0 {
                problems.push(format!("{kind} {size:?}: {rows} rows but none drawn"));
            }
            // The record's name is pinned beside every row (the row header), and no cell shows float noise.
            if records {
                for row in 0..s.data.last.rows.len().min(3) {
                    let key = grid.key(row).unwrap_or_default();
                    let name = key.split_once(':').map_or(key, |(_, n)| n);
                    let line = s.data.last.rows[row];
                    if !name.is_empty() && !texts.iter().any(|(x, r, _)| x == name && line.intersects(*r) && r.left() < line.left() + 150.0) {
                        problems.push(format!("{kind} {size:?}: row {row} does not show its name `{name}`"));
                    }
                }
                let noisy = texts.iter().filter(|(x, r, _)| {
                    x.parse::<f32>().is_ok() && x.contains('.') && x.chars().filter(char::is_ascii_digit).collect::<String>().trim_start_matches('0').len() > 6 && s.data.last.rows.iter().any(|l| l.intersects(*r))
                });
                if let Some((x, _, _)) = noisy.into_iter().next() {
                    problems.push(format!("{kind} {size:?}: a cell shows float noise `{x}`"));
                }
            }
            // The last column is reachable: focusing it scrolls the table sideways to it.
            if let Some(last) = labels.last().filter(|_| labels.len() > 6) {
                s.data.col = labels.len() - 1;
                let mut out = None;
                for i in 3..6 {
                    out = Some(s.frame(raw_input(size, 1.0, i, vec![])));
                }
                let texts = shown_texts(&out.unwrap());
                let head = s.data.last.header.unwrap_or(egui::Rect::NOTHING);
                if !texts.iter().any(|(x, r, whole)| x == last && head.intersects(*r) && r.width() >= 24.0_f32.min(*whole)) {
                    problems.push(format!("{kind} {size:?}: the last column `{last}` does not scroll into view"));
                }
                if records {
                    let name = first_key.split_once(':').map_or(first_key.as_str(), |(_, n)| n);
                    let line = s.data.last.rows.first().copied().unwrap_or(egui::Rect::NOTHING);
                    if !name.is_empty() && !texts.iter().any(|(x, r, _)| x == name && line.intersects(*r)) {
                        problems.push(format!("{kind} {size:?}: the name `{name}` does not stay while scrolled sideways"));
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The career values whose reaction to an unusual value was not traced: their column headers carry the save
/// editor's word under the label, the table says what it means, and a column that is traced carries neither; drawn
/// at every review size inside the header and the page.
#[test]
fn experimental_career_columns_are_labelled_and_the_traced_ones_are_not() {
    use ob_asset_format::records as rec;
    let dir = maps("experimental-columns");
    let originals = |kind: &str| -> Vec<Vec<u8>> {
        (0..3)
            .map(|i| {
                let mut r = vec![0u8; rec::record_size(kind)];
                if kind == rec::EVENT {
                    r.extend_from_slice(format!("EV{i}").as_bytes());
                } else if kind == rec::SPONSOR {
                    r.extend_from_slice(format!("SP{i}").as_bytes());
                }
                r
            })
            .collect()
    };
    for (kind, labelled) in [(rec::EVENT, true), (rec::SPONSOR, false)] {
        let rows = ob_studio::records::rows(&originals(kind), &rec::File::new(kind), &rec::Stack::new());
        assert!(!rows.is_empty(), "{kind}");
        let experimental: Vec<&str> = ob_studio::data::columns(kind).iter().filter(|c| c.experimental).map(|c| c.label).collect();
        assert_eq!(!experimental.is_empty(), labelled, "{kind}: {experimental:?}");
        let drawn = matrix::page(
            &format!("data experimental {kind}"),
            3,
            |_, _| {
                let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
                s.go(&Address::parse("ob://harbour-edits/@data").unwrap()).unwrap();
                s.data.set_kind(kind, &rows);
                s.data.row = Some(1);
                s
            },
            |s, l, size, _| {
                let mut bad = vec![];
                let (out, _) = frames(s, (size.w, size.h), matrix::scale_of(size), 1);
                let texts = shown_texts(&out);
                let head = s.data.last.header.unwrap_or(egui::Rect::NOTHING);
                let tags = texts.iter().filter(|(x, r, _)| x == "Experimental" && head.contains_rect(r.shrink(0.5))).count();
                if labelled && tags == 0 {
                    bad.push(format!("{kind}: no column header carries Experimental in {head:?}"));
                }
                if !labelled && texts.iter().any(|(x, _, _)| x.contains("Experimental")) {
                    bad.push(format!("{kind}: a traced table says Experimental"));
                }
                let note = texts.iter().any(|(x, r, whole)| x.starts_with("Experimental: ") && x.contains("not traced") && r.width() >= 0.5 * whole);
                if labelled && !note && l.view.width() > 600.0 {
                    bad.push(format!("{kind}: the note under the title is not drawn"));
                }
                if labelled {
                    // The header grew by one line; the rows still start under it and inside the page.
                    bad.extend(matrix::inside_view(l, &s.data.last.rows));
                }
                bad
            },
        );
        assert!(drawn >= 12, "{kind}: {drawn}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn dbl(s: &mut Studio, size: (u32, u32), at: egui::Pos2) {
    let ev = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    s.frame(raw_input(size, 1.0, 0, vec![egui::Event::PointerMoved(at)]));
    for _ in 0..2 {
        s.frame(raw_input(size, 1.0, 0, vec![ev(true)]));
        s.frame(raw_input(size, 1.0, 0, vec![ev(false)]));
    }
}

/// A double click opens a cell as Enter does; a refused value stays in it, in the error colour; a click elsewhere
/// keeps what was typed.
#[test]
fn a_double_click_edits_and_typed_text_is_never_lost() {
    let size = (1600, 900);
    let (dir, mut s) = races_open("dbl");
    let g = s.data.grid.as_ref().unwrap();
    let laps = g.columns.iter().position(|c| c.field == "laps").unwrap();
    // The circuit (a sprint has one lap, whatever is typed).
    let key = "b".to_string();
    let row = (0..g.counts().1).find(|&i| g.cell(i, 0).unwrap().text == "Bravo").unwrap();
    let before = laps_in_file(&dir, &key);
    s.data.row = Some(row);
    s.data.col = laps;
    frames(&mut s, size, 1.0, 1);
    let at = s.data.last.focus.expect("the cell is drawn").center();
    let other = at + egui::vec2(0.0, 28.0);
    dbl(&mut s, size, at);
    assert_eq!(s.data.editing.as_deref(), Some(before.to_string().as_str()), "the double click opened it");
    // A word is no number: refused, the text still in the open cell.
    s.data.editing = Some("many".into());
    press(&mut s, size, egui::Key::Enter);
    assert_eq!(s.data.editing.as_deref(), Some("many"));
    assert!(s.data.refused(), "{:?}", s.data.note);
    assert_eq!(laps_in_file(&dir, &key), before);
    // A good value, then a click on another row: kept.
    s.data.editing = Some("7".into());
    dbl(&mut s, size, other);
    assert_eq!(laps_in_file(&dir, &key), 7);
    let _ = std::fs::remove_dir_all(&dir);
}
