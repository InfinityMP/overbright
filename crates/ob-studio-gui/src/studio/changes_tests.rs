//! The Changes page on a mods folder with layered mods: its rows read through the history and the enabled mods,
//! Reset and undo as steps, drawn at the review sizes, walked through by keyboard and by pad.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::{Mat3, Vec3};
use ob_look::legends::InputKind;
use ob_studio::changes::From;

use super::super::Studio;
use super::super::address::Address;
use super::super::matrix;
use super::super::nav::{Area, Level, Pad};
use super::super::shot::{frames, raw_input};
use super::super::workspace::Workspace;
use super::{Mode, load};
use ob_studio::history;
use ob_studio::history::History;
use ob_map::tools::map::format::{CustomRace, MapMod, PropEdit, PropRef, RaceKind};
use ob_map::tools::map::store;

fn target(x: f32) -> PropRef {
    PropRef {
        region: "L4RA".into(),
        section: 1407,
        solid: "XO_DOME_ROOF".into(),
        at: Vec3::new(x, -297.1, 12.0),
        nth: 0,
    }
}

fn mv(x: f32, to: f32) -> PropEdit {
    PropEdit::Move { target: target(x), position: Vec3::new(to, -297.1, 12.0), rotation: Mat3::IDENTITY }
}

/// Write a mod through its history (one step), as Studio would.
fn put(maps: &Path, folder: &str, m: &MapMod) {
    let dir = maps.join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let edir = store::editor_dir(maps, folder);
    let mut h = History::open(&dir, &edir, &[store::FILE], "test", Arc::new(history::disk::Real)).unwrap();
    h.commit("test", "Make the mod", BTreeMap::from([(store::FILE.to_string(), Some(m.write()))])).unwrap();
    h.save().unwrap();
}

/// Harbour edits (moves two props, hides one, adds a race) below Drift park (moves one of the same props).
fn maps(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-studio-changes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let mut race = CustomRace::new("casino-sprint", 1, RaceKind::Sprint);
    race.name = "Casino sprint".into();
    let harbour = MapMod {
        name: "Harbour edits".into(),
        author: String::new(),
        description: String::new(),
        props: vec![mv(-860.2, -842.4), mv(-805.1, -799.2), PropEdit::Delete { target: target(-700.0) }],
        races: vec![race],
        collision: vec![],
        looks: vec![], lamps: vec![], roads: vec![],
    };
    let drift = MapMod {
        name: "Drift park".into(),
        author: String::new(),
        description: String::new(),
        props: vec![mv(-805.1, -801.0)],
        races: vec![],
        collision: vec![],
        looks: vec![], lamps: vec![], roads: vec![],
    };
    put(&d, "harbour-edits", &harbour);
    put(&d, "drift-park", &drift);
    std::fs::write(d.join("enabled.txt"), "harbour-edits\ndrift-park\n").unwrap();
    d
}

#[test]
fn rows_come_from_the_history_and_the_enabled_mods() {
    let dir = maps("data");
    let d = load(&dir, "harbour-edits").unwrap();
    assert!(d.in_game);
    assert_eq!(d.stack.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(), ["Harbour edits", "Drift park"]);
    assert_eq!(d.rows.len(), 4, "two moves, a hidden prop, a race");
    let pos = |i: usize| d.rows[i].values.iter().find(|v| v.field == "position").unwrap().clone();
    assert_eq!(pos(0).from, From::Yours);
    assert_eq!(pos(1).from, From::Other("drift-park".into()));
    assert!(pos(1).loses());
    assert!(!d.clashes.is_empty());
    assert_eq!(d.steps.len(), 1);
    // Off in the game: the mod sits on top, as turning it on puts it; nothing of it loses.
    std::fs::write(dir.join("enabled.txt"), "drift-park\n").unwrap();
    let off = load(&dir, "harbour-edits").unwrap();
    assert!(!off.in_game);
    assert!(off.rows.iter().all(|r| !r.loses()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reset_and_undo_are_steps_of_the_mods_history() {
    let dir = maps("reset");
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    s.go(&Address::parse("ob://harbour-edits/@changes").unwrap()).unwrap();
    assert_eq!(s.nav.workspace, Workspace::Changes);
    let p = &mut s.changes;
    // The first row: the dome's position, yours. Reset it.
    assert_eq!(p.rows()[0].values[0].field, "position");
    p.focus = 0;
    p.reset();
    assert!(p.note.as_deref().unwrap().starts_with("Reset Position of XO_DOME_ROOF"), "{:?}", p.note);
    let d = p.data().unwrap();
    assert_eq!(d.steps.len(), 2);
    let v = d.rows[0].values.iter().find(|v| v.field == "position").unwrap();
    assert_eq!(v.from, From::Original, "back at its original place");
    let text = std::fs::read_to_string(dir.join("harbour-edits").join(store::FILE)).unwrap();
    assert!(text.contains("position = -860.2"), "saved to the file:\n{text}");
    // A history step's view lists what it changed.
    p.set_mode(Mode::Step(2));
    assert_eq!(p.rows().len(), 1);
    // Ctrl+Z takes it back.
    s.frame(raw_input((1280, 800), 1.0, 0, vec![key(egui::Key::Z, true, false)]));
    let v = s.changes.data().unwrap().rows[0].values.iter().find(|v| v.field == "position").unwrap().clone();
    assert_eq!(v.from, From::Yours);
    // Several picked rows are one step: the hidden prop and the race.
    let p = &mut s.changes;
    p.set_mode(Mode::ThisMod);
    let lines = p.lines();
    let rows = p.rows();
    let pick: Vec<usize> = (0..lines.len())
        .filter(|i| {
            let (g, v) = lines[*i];
            rows[g].values[v].field == "disabled" || (rows[g].kind == "race" && rows[g].values[v].field == "race")
        })
        .collect();
    assert_eq!(pick.len(), 2);
    p.picked = pick.into_iter().collect();
    p.reset();
    let d = p.data().unwrap();
    assert!(d.rows.iter().all(|r| r.kind != "race"));
    assert!(d.rows.iter().all(|r| r.values.iter().all(|v| v.field != "disabled" || v.yours.is_none())));
    assert_eq!(d.steps.last().unwrap().label, "Reset 2 values");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_object_returns_to_the_original_in_one_step_and_only_edited_filters() {
    use ob_studio::changes::Show;
    let dir = maps("object");
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    s.go(&Address::parse("ob://harbour-edits/@changes").unwrap()).unwrap();
    let p = &mut s.changes;
    // Only edited keeps what differs from the original.
    p.show = Show::Edited;
    assert!(!p.rows().is_empty() && p.rows().iter().all(|r| r.edited()));
    p.show = Show::Mine;
    let before = p.data().unwrap().rows.len();
    // The first object (the dome: position and heading are both its edit) goes back whole, as one step.
    let (key, steps) = (p.rows()[0].key.clone(), p.data().unwrap().steps.len());
    p.reset_object(0, None);
    assert!(p.note.as_deref().unwrap().starts_with("Returned XO_DOME_ROOF to the original"), "{:?}", p.note);
    let d = p.data().unwrap();
    assert_eq!(d.rows.len(), before - 1);
    assert!(d.rows.iter().all(|r| r.key != key), "the edit is gone, not only its position");
    assert_eq!(d.steps.len(), steps + 1, "one step in the history");
    // What it touches: its region and section, and that it affects play.
    let place = d.rows.iter().find(|r| r.kind == "placement").unwrap().clone();
    let line = s.changes.touches(&place).line();
    assert!(line.contains("region L4RA") && line.contains("section 1407") && line.ends_with("affects play"), "{line}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn addresses_name_the_pages_modes() {
    let dir = maps("addr");
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    for a in [
        "ob://harbour-edits/@changes",
        "ob://harbour-edits/@changes?step=1",
        "ob://harbour-edits/@changes?mode=clashes",
    ] {
        s.go(&Address::parse(a).unwrap()).unwrap();
        assert_eq!(s.address().to_string(), a);
    }
    assert_eq!(s.changes.mode, Mode::Clashes);
    assert_eq!(s.crumbs(), ["Harbour edits", "Changes", "Clashes"]);
    assert!(s.go(&Address::parse("ob://harbour-edits/@changes?step=x").unwrap()).is_err());
    // Show in World: the item's address leads to World.
    s.changes.set_mode(Mode::ThisMod);
    let a = s.changes.focused_address().unwrap();
    assert!(a.starts_with("ob://harbour-edits/placement/L4RA/1407/XO_DOME_ROOF/"), "{a}");
    s.go(&Address::parse(&a).unwrap()).unwrap();
    assert_eq!(s.nav.workspace, Workspace::World);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn drawn_at_the_review_sizes_inside_the_page() {
    let dir = maps("draw");
    let drawn = matrix::page(
        "changes",
        2,
        |_, _| {
            let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
            s.go(&Address::parse("ob://harbour-edits/@changes").unwrap()).unwrap();
            s
        },
        |s, l, size, input| {
            let last = &s.changes.last;
            let mut p = matrix::inside_view(l, &last.rows);
            if last.rows.len() < 8 {
                p.push(format!("{} rows drawn", last.rows.len()));
            }
            // The Inspector beside the list on wide windows; a strip below.
            if last.inspector.is_some() != (l.view.width() >= 1000.0) {
                p.push(format!("the Inspector {:?} in a view {:.0} wide", last.inspector, l.view.width()));
            }
            if last.focus.is_some() != (input != InputKind::Mouse) {
                p.push(format!("{}: the focus ring does not follow the keys", size.label()));
            }
            p
        },
    );
    assert!(drawn >= 12, "{drawn}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn key(k: egui::Key, ctrl: bool, shift: bool) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers { ctrl, command: ctrl, shift, ..Default::default() },
    }
}

#[test]
fn keyboard_walks_the_rows_and_picks_several() {
    let dir = maps("keys");
    let size = (1280, 800);
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    s.go(&Address::view("harbour-edits", "@world")).unwrap();
    frames(&mut s, size, 1.0, 1);
    // Ctrl+D opens Changes; the rail still shows World.
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::D, true, false)]));
    assert_eq!(s.nav.workspace, Workspace::Changes);
    assert_eq!(s.nav.workspace.on_rail(), Workspace::World);
    assert_eq!(s.nav.area, Area::View);
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::ArrowDown, false, false)]));
    assert_eq!(s.changes.focus, 1);
    assert_eq!(s.nav.level, Level::Row);
    // Shift+↓ picks the rows passed over.
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::ArrowDown, false, true)]));
    assert_eq!(s.changes.picked.iter().copied().collect::<Vec<_>>(), [1, 2]);
    // Enter takes the focused one back out.
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::Enter, false, false)]));
    assert_eq!(s.changes.picked.iter().copied().collect::<Vec<_>>(), [1]);
    // ↑ stops at the first row.
    for i in 0..5 {
        s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::ArrowUp, false, false)]));
    }
    assert_eq!(s.changes.focus, 0);
    // The focused row's ring is drawn.
    let (_, _) = frames(&mut s, size, 1.0, 1);
    assert!(s.changes.last.focus.is_some());
    // Shift+F10: the menu, with Reset to original; Esc out of it, then out of the row, then back to World.
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::F10, false, true)]));
    assert_eq!(s.nav.level, Level::Menu);
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::Escape, false, false)]));
    assert_eq!(s.nav.level, Level::Row);
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::Escape, false, false)]));
    assert_eq!(s.nav.workspace, Workspace::Changes);
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::Escape, false, false)]));
    assert_eq!(s.nav.workspace, Workspace::World, "the back crumb: the place before");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pad_walks_the_rows_and_picks_with_a() {
    let dir = maps("pad");
    let size = (1024, 768);
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    s.go(&Address::view("harbour-edits", "@world")).unwrap();
    s.go(&Address::parse("ob://harbour-edits/@changes").unwrap()).unwrap();
    frames(&mut s, size, 1.0, 1);
    s.pad(Pad::Down, InputKind::Xbox);
    s.pad(Pad::Down, InputKind::Xbox);
    assert_eq!(s.changes.focus, 2);
    s.pad(Pad::A, InputKind::Xbox);
    s.pad(Pad::Up, InputKind::Xbox);
    s.pad(Pad::A, InputKind::Xbox);
    assert_eq!(s.changes.picked.iter().copied().collect::<Vec<_>>(), [1, 2]);
    assert_eq!(s.nav.input, InputKind::Xbox);
    let (_, l) = frames(&mut s, size, 1.0, 1);
    assert!(l.legend.is_some(), "the pad brings the legend row");
    assert!(s.changes.last.focus.is_some());
    // B: out of the row, then the back crumb.
    s.pad(Pad::B, InputKind::Xbox);
    assert_eq!(s.nav.workspace, Workspace::Changes);
    s.pad(Pad::B, InputKind::Xbox);
    assert_eq!(s.nav.workspace, Workspace::World);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The mod's write lock belongs to the editor this window hosts: Home and Changes do not call that "another
/// program", Reset and undo go through the editor's session (a second writer would be refused), and once the
/// editor lets the mod go no note is left that would claim it later (a note a killed writer left is ignored).
#[test]
fn the_editor_of_this_window_is_not_another_program() {
    use ob_studio::session::MapSession;
    use ob_assets::world::World;
    let dir = maps("own-lock");
    let folder = "harbour-edits";
    let (mdir, edir) = (dir.join(folder), store::editor_dir(&dir, folder));
    let open = || {
        let h = History::open(&mdir, &edir, &[store::FILE], history::STUDIO, Arc::new(history::disk::Real)).unwrap();
        assert!(h.writable());
        let m = MapMod::parse(h.doc(store::FILE).unwrap()).unwrap();
        let mut session = MapSession::new("L4RA", folder, m, World::default());
        session.keep_in(h);
        session
    };
    let mut session = open();
    assert_eq!(super::super::home::summary(&dir, folder).unwrap().read_only_by, None, "held by this window");
    let mut s = Studio::new(dir.clone(), Some(folder));
    s.go(&Address::parse("ob://harbour-edits/@changes").unwrap()).unwrap();
    let p = &mut s.changes;
    p.focus = 0;
    p.reset_with(Some(&mut session));
    assert!(p.note.as_deref().unwrap().starts_with("Reset Position of XO_DOME_ROOF"), "{:?}", p.note);
    assert_eq!(session.undo_label(), Some(p.note.as_deref().unwrap().split(" · ").next().unwrap()));
    p.undo_with(false, Some(&mut session));
    assert!(p.note.as_deref().unwrap().starts_with("Undone: Reset Position"), "{:?}", p.note);
    // The editor closes the mod: nothing claims it afterwards.
    drop(session);
    assert!(!edir.join(history::lock::OWNER).exists(), "a clean close removes the lock holder's note");
    assert_eq!(super::super::home::summary(&dir, folder).unwrap().read_only_by, None);
    // A note left by a killed Studio.
    std::fs::write(edir.join(history::lock::OWNER), "program = \"Overbright Studio\"\npid = 999999\nsince = 1\n")
        .unwrap();
    assert_eq!(super::super::home::summary(&dir, folder).unwrap().read_only_by, None, "a dead writer's note");
    let p = &mut s.changes;
    p.load(folder);
    p.focus = 0;
    p.reset();
    assert!(p.note.as_deref().unwrap().starts_with("Reset Position"), "{:?}", p.note);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Looks rows ------------------------------------------------------------------------------------------------

const DOME_TEX: &str = "world:0x0000D0E0";
const SIGN_TEX: &str = "world:0x00005160";

/// A painted texture: its image kept in the mod's image store; the list's entry.
fn painted(maps: &Path, folder: &str, hash: u32, name: &str, rgb: [u8; 3]) -> ob_studio::looks::Entry {
    use ob_studio::looks::{Domain, Entry, Origin, TextureId, encode_png, image_hash, work::store_path};
    let px: Vec<u8> = (0..16 * 16).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect();
    let png = encode_png(16, 16, &px).unwrap();
    let image = image_hash(&png);
    let p = store_path(&store::editor_dir(maps, folder), &image);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, png).unwrap();
    let id = TextureId::new(Domain::World, hash);
    Entry { id, name: name.into(), origin: Origin::Game, image, width: 16, height: 16 }
}

/// Paint `entries` as one step of the mod's history and write its pack data, as `looks import` does.
fn paint(maps: &Path, folder: &str, entries: Vec<ob_studio::looks::Entry>) {
    let mut l = ob_studio::looks::Looks::default();
    for e in entries {
        l.entries.insert(e.id, e);
    }
    let (dir, edir) = (maps.join(folder), store::editor_dir(maps, folder));
    let mut h = History::open(&dir, &edir, ob_studio::MOD_DOCS, "test", Arc::new(history::disk::Real)).unwrap();
    h.commit("test", "Paint", BTreeMap::from([(ob_studio::looks::FILE.to_string(), Some(l.write()))])).unwrap();
    h.save().unwrap();
    ob_studio::looks::work::materialize(&dir, &edir, &l).unwrap();
}

/// The layered mods, with Looks: Harbour edits paints the dome roof and a sign; Drift park, above it in the
/// game, paints the same sign.
fn maps_with_looks(name: &str) -> PathBuf {
    let d = maps(name);
    let dome = painted(&d, "harbour-edits", 0xD0E0, "XO_DOME_ROOF_TEX", [200, 40, 40]);
    let sign = painted(&d, "harbour-edits", 0x5160, "SIGN_CASINO", [40, 200, 40]);
    paint(&d, "harbour-edits", vec![dome, sign]);
    let theirs = painted(&d, "drift-park", 0x5160, "SIGN_CASINO", [40, 40, 200]);
    paint(&d, "drift-park", vec![theirs]);
    d
}

#[test]
fn looks_rows_sit_beside_props_and_races_with_the_overlapping_mod() {
    let dir = maps_with_looks("looks-data");
    let d = load(&dir, "harbour-edits").unwrap();
    // Two moves, a hidden prop, a race, two textures.
    assert_eq!(d.rows.len(), 6, "{:?}", d.rows.iter().map(|r| &r.key).collect::<Vec<_>>());
    let row = |k: &str| d.rows.iter().find(|r| r.key == k).unwrap();
    let dome = row(DOME_TEX);
    assert_eq!(dome.kind, "texture");
    assert_eq!(dome.values.len(), 1);
    let v = &dome.values[0];
    assert_eq!((v.field.as_str(), &v.from), ("image", &From::Yours));
    assert_eq!(v.original.as_ref().and_then(|o| o.as_str()), Some("game"));
    // The sign: Drift park's paint is drawn, yours loses; the clash names both.
    let sign = &row(SIGN_TEX).values[0];
    assert_eq!(sign.from, From::Other("drift-park".into()));
    assert!(sign.loses());
    assert_ne!(sign.game, sign.yours);
    assert!(d.clashes.iter().any(|c| c.key == SIGN_TEX && c.stack.len() == 3));
    // The prop clash is still there; so is the moved prop's original.
    assert!(d.clashes.iter().any(|c| c.kind == "placement"));
    let (title, sub) = super::item_words(&d, dome);
    assert_eq!(title, "XO_DOME_ROOF_TEX");
    assert_eq!(sub, "Texture · world · painted · 16×16");
    assert!(super::item_words(&d, row(SIGN_TEX)).1.ends_with("loses"));
    // Every image the rows name is in the image stores, for the thumbnails.
    for r in d.rows.iter().filter(|r| r.kind == "texture") {
        for v in &r.values {
            for h in [&v.yours, &v.game].into_iter().flatten().filter_map(|x| x.as_str()) {
                assert!(d.images.get(h).is_some_and(|p| p.is_file()), "{h}");
            }
        }
    }
    // The paint step lists the textures it changed.
    let step = d.steps.last().unwrap();
    assert_eq!(step.label, "Paint");
    assert!(step.rows.iter().all(|r| r.kind == "texture") && step.rows.len() == 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_texture_reset_is_one_step_and_one_undo() {
    let dir = maps_with_looks("looks-reset");
    let pack = dir.join("harbour-edits").join(store::TEXTURES).join("world/0000D0E0.png");
    assert!(pack.is_file());
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    // The texture's address opens Changes on its row.
    s.go(&Address::parse(&format!("ob://harbour-edits/texture/{DOME_TEX}")).unwrap()).unwrap();
    assert_eq!(s.nav.workspace, Workspace::Changes);
    let p = &mut s.changes;
    let (g, _) = p.lines()[p.focus];
    assert_eq!(p.rows()[g].key, DOME_TEX);
    // Its jump-to: the step that painted it.
    assert_eq!(p.focused_address().unwrap(), "ob://harbour-edits/@changes?step=2");
    let steps = p.data().unwrap().steps.len();
    p.reset();
    assert_eq!(p.note.as_deref(), Some("Reset Image of XO_DOME_ROOF_TEX · Ctrl+Z takes it back"));
    let d = p.data().unwrap();
    assert_eq!(d.steps.len(), steps + 1, "one step");
    assert!(d.rows.iter().all(|r| r.key != DOME_TEX), "the game's texture again");
    assert!(!pack.exists(), "the pack data follows the list");
    let looks = std::fs::read_to_string(dir.join("harbour-edits").join(ob_studio::looks::FILE)).unwrap();
    assert!(!looks.contains("0x0000D0E0") && looks.contains("0x00005160"), "{looks}");
    // One Ctrl+Z brings it back, pack file too.
    s.frame(raw_input((1280, 800), 1.0, 0, vec![key(egui::Key::Z, true, false)]));
    let d = s.changes.data().unwrap();
    assert_eq!(d.steps.len(), steps);
    assert!(d.rows.iter().any(|r| r.key == DOME_TEX));
    assert!(pack.is_file());
    // A prop and a texture picked together: one step, one undo.
    let p = &mut s.changes;
    let (rows, lines) = (p.rows(), p.lines());
    let pick: BTreeSet<usize> = (0..lines.len())
        .filter(|i| {
            let (g, v) = lines[*i];
            rows[g].key == DOME_TEX || (rows[g].kind == "placement" && rows[g].values[v].field == "disabled")
        })
        .collect();
    assert_eq!(pick.len(), 2);
    p.picked = pick;
    p.reset();
    let d = p.data().unwrap();
    assert_eq!(d.steps.last().unwrap().label, "Reset 2 values");
    assert_eq!(d.steps.len(), steps + 1);
    assert!(!pack.exists());
    assert!(
        d.rows.iter().all(|r| r.key != DOME_TEX && r.values.iter().all(|v| v.field != "disabled" || v.yours.is_none()))
    );
    s.changes.undo(false);
    let d = s.changes.data().unwrap();
    assert_eq!(d.steps.len(), steps);
    assert!(d.rows.iter().any(|r| r.key == DOME_TEX) && pack.is_file());
    assert!(d.rows.iter().any(|r| r.values.iter().any(|v| v.field == "disabled" && v.yours.is_some())));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn looks_rows_fit_at_the_review_sizes() {
    let dir = maps_with_looks("looks-draw");
    let drawn = matrix::page(
        "looks rows",
        2,
        |_, _| {
            let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
            s.go(&Address::parse(&format!("ob://harbour-edits/texture/{SIGN_TEX}")).unwrap()).unwrap();
            s
        },
        |s, l, size, input| {
            let last = &s.changes.last;
            let rows: Vec<egui::Rect> = last.rows.iter().chain(&last.focus).copied().collect();
            let mut p = matrix::inside_view(l, &rows);
            if last.rows.len() < if size.h < 700 { 7 } else { 8 } {
                p.push(format!("{} rows drawn", last.rows.len()));
            }
            if input != InputKind::Mouse && last.focus.is_none() {
                p.push("the focused texture row is not in view".into());
            }
            if s.changes.thumbs_loaded() < 2 {
                p.push(format!("{}: the painted images' thumbnails", size.label()));
            }
            p
        },
    );
    assert!(drawn >= 12, "{drawn}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Walking the rows loads nothing new: no thumbnail or texture upload per press (the page's data is read once).
#[test]
fn many_presses_on_changes_load_nothing_new() {
    let dir = maps_with_looks("looks-keys");
    let size = (1280, 800);
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    s.go(&Address::parse("ob://harbour-edits/@changes").unwrap()).unwrap();
    frames(&mut s, size, 1.0, 2);
    let press = |s: &mut Studio, n: usize| {
        for i in 0..n {
            let k = if (i / 9) % 2 == 0 { egui::Key::ArrowDown } else { egui::Key::ArrowUp };
            s.frame(raw_input(size, 1.0, 0, vec![key(k, false, i % 7 == 0)]));
            s.frame(raw_input(size, 1.0, 1, vec![]));
        }
    };
    press(&mut s, 100);
    let uploads = s.textures.0.set.len();
    let thumbs = s.changes.thumbs_loaded();
    press(&mut s, 600);
    assert_eq!(s.textures.0.set.len(), uploads, "no texture upload per press");
    assert_eq!(s.changes.thumbs_loaded(), thumbs);
    assert!(s.changes.picked.len() <= s.changes.lines().len());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every text a frame drew.
fn drawn_texts(out: &egui::FullOutput) -> Vec<String> {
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

#[test]
fn the_focus_menu_shows_each_row_where_it_has_a_place() {
    let dir = maps("menu-show");
    let size = (1280, 800);
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    s.go(&Address::view("harbour-edits", "@world")).unwrap();
    s.go(&Address::parse("ob://harbour-edits/@changes").unwrap()).unwrap();
    frames(&mut s, size, 1.0, 1);
    let n = s.changes.lines().len();
    let mut race_line = None;
    for i in 0..n {
        s.changes.focus = i;
        let (g, _) = s.changes.lines()[i];
        let kind = s.changes.rows()[g].kind.to_string();
        let (word, at) = s.changes.focused_jump().expect("props and races have a place");
        if kind == ob_studio::changes::map::RACE {
            assert_eq!(word, "Show in Races");
            race_line = Some(i);
        } else {
            assert_eq!(word, "Show in World", "{kind}");
        }
        assert!(at.starts_with("ob://harbour-edits/"), "{at}");
    }
    // The menu on the race's row offers Races, never World.
    s.changes.focus = race_line.expect("the mod adds a race");
    s.nav.level = Level::Row;
    s.frame(raw_input(size, 1.0, 0, vec![key(egui::Key::F10, false, true)]));
    assert_eq!(s.nav.level, Level::Menu);
    let (out, _) = frames(&mut s, size, 1.0, 1);
    let t = drawn_texts(&out);
    // The menu's items: Reset to original, Take theirs and Keep yours (off here: nothing beats the race), then
    // the row's Show, then Copy address.
    let r = t.iter().rposition(|x| x == "Reset to original").expect("the menu is drawn");
    assert_eq!(t[r + 1], "Take theirs", "{t:?}");
    assert_eq!(t[r + 2], "Keep yours", "{t:?}");
    assert_eq!(t[r + 3], "Show in Races", "{t:?}");
    assert_eq!(t[r + 4], "Show the stack", "{t:?}");
    assert_eq!(t[r + 5], "Copy address", "{t:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every file under `dir`, by path, with its bytes.
fn bytes_of(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(d: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.insert(p.clone(), std::fs::read(&p).unwrap_or_default());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, &mut out);
    out
}

/// The guide of a texture painted from blank is drawn at every review size, for every input, and the mod's files
/// (the texture, the store, the list) are the same bytes with it on.
#[test]
fn the_blank_guide_is_drawn_and_never_saved() {
    use ob_studio::looks::{Domain, Origin, Original, TextureId, Textures};
    struct Game;
    impl Textures for Game {
        fn original(&self, _: TextureId) -> Option<Original> {
            let mut rgba = [200u8, 200, 200, 255].repeat(32 * 32);
            for i in 0..32 {
                rgba[(i * 32 + 16) * 4..(i * 32 + 16) * 4 + 3].copy_from_slice(&[20, 20, 20]);
            }
            Some(Original { name: "SIGN_CASINO".into(), width: 32, height: 32, rgba, used_by: Vec::new() })
        }
    }
    let dir = maps("looks-guide");
    let mut e = painted(&dir, "harbour-edits", 0x5160, "SIGN_CASINO", [255, 255, 255]);
    e.origin = Origin::Blank;
    assert_eq!(e.id, TextureId::new(Domain::World, 0x5160));
    paint(&dir, "harbour-edits", vec![e]);
    let before = bytes_of(&dir);
    for (size, scale) in [((960, 600), 1.0), ((1920, 1080), 1.0)] {
        for input in [InputKind::Mouse, InputKind::Keyboard, InputKind::Xbox] {
            let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
            s.go(&Address::parse(&format!("ob://harbour-edits/texture/{SIGN_TEX}")).unwrap()).unwrap();
            s.nav.input = input;
            frames(&mut s, size, scale, 1);
            s.changes.feed_originals(&egui::Context::default(), &Game);
            assert_eq!(s.changes.guides_loaded(), 1, "{size:?} {input:?}: the guide is made from the original");
            let (_, l) = frames(&mut s, size, scale, 2);
            assert!(l.problems().is_empty(), "{size:?}@{scale} {input:?}: {:?}", l.problems());
        }
    }
    assert_eq!(bytes_of(&dir), before, "the guide is never saved: every file of the mod keeps its bytes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Three packs move the same prop: harbour (yours, first), drift, night (last, wins).
fn three(name: &str) -> PathBuf {
    let d = maps(name);
    let night = MapMod {
        name: "Night run".into(),
        author: String::new(),
        description: String::new(),
        props: vec![mv(-805.1, -795.0)],
        races: vec![],
        collision: vec![],
        looks: vec![], lamps: vec![], roads: vec![],
    };
    put(&d, "night-run", &night);
    std::fs::write(d.join("enabled.txt"), "harbour-edits\ndrift-park\nnight-run\n").unwrap();
    d
}

#[test]
fn three_packs_on_one_record_give_the_rows_and_the_winner() {
    let dir = three("three");
    let d = load(&dir, "harbour-edits").unwrap();
    let r = d.rows.iter().find(|r| r.values.iter().any(|v| v.loses())).unwrap();
    let v = r.values.iter().find(|v| v.field == "position").unwrap();
    assert_eq!(v.from, From::Other("night-run".into()), "the last in the load order wins");
    assert!(v.yours.is_some() && v.original.is_some());
    let c = d.clashes.iter().find(|c| c.field == "position" && c.key == r.key).unwrap();
    let packs: Vec<&str> = c.stack.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(packs, ["", "harbour-edits", "drift-park", "night-run"], "original, then every pack in order");
    assert_eq!(c.winner, From::Other("night-run".into()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn take_theirs_and_keep_yours_are_byte_exact_undo_steps() {
    let dir = three("take");
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    s.go(&Address::parse("ob://harbour-edits/@changes").unwrap()).unwrap();
    let file = dir.join("harbour-edits").join(store::FILE);
    let order = dir.join("enabled.txt");
    let (map0, order0) = (std::fs::read(&file).unwrap(), std::fs::read(&order).unwrap());
    let p = &mut s.changes;
    let find = |p: &super::Page| {
        let rows = p.rows();
        let g = rows.iter().position(|r| r.values.iter().any(|v| v.loses())).unwrap();
        let v = rows[g].values.iter().position(|v| v.loses()).unwrap();
        (g, v)
    };
    let (g, v) = find(p);
    let rows = p.rows();
    let acts = p.actions(&rows[g], &rows[g].values[v]);
    assert!(acts.contains(&super::Action::TakeTheirs) && acts.contains(&super::Action::KeepYours));
    // Take theirs: the edit is out of the mod, one step; undo gives the file back byte for byte.
    p.take_theirs(g, v, None);
    assert!(p.note.as_deref().unwrap().starts_with("Took "), "{:?}", p.note);
    assert_ne!(std::fs::read(&file).unwrap(), map0);
    assert_eq!(p.data().unwrap().steps.len(), 2);
    assert_eq!(std::fs::read(&order).unwrap(), order0, "the load order is not touched");
    p.undo(false);
    assert_eq!(std::fs::read(&file).unwrap(), map0);
    p.undo(true);
    assert_ne!(std::fs::read(&file).unwrap(), map0);
    p.undo(false);
    assert_eq!(std::fs::read(&file).unwrap(), map0);
    // Keep yours: the mod goes above the winner; undo restores enabled.txt byte for byte.
    let (g, v) = find(p);
    p.keep_yours(g, v);
    assert_eq!(store::enabled(&dir), ["drift-park", "night-run", "harbour-edits"]);
    assert_eq!(std::fs::read(&file).unwrap(), map0, "the mod's own file is not touched");
    let d = p.data().unwrap();
    assert!(d.rows.iter().all(|r| !r.loses()), "yours wins now");
    p.undo(false);
    assert_eq!(std::fs::read(&order).unwrap(), order0);
    assert!(p.data().unwrap().rows.iter().any(|r| r.loses()));
    p.undo(true);
    assert_eq!(store::enabled(&dir), ["drift-park", "night-run", "harbour-edits"]);
    // Only a losing value offers them; nothing was written by looking.
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_car_edit_is_one_history_step_that_undo_takes_back() {
    let dir = maps("car-edit");
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    s.go(&Address::parse("ob://harbour-edits/@changes").unwrap()).unwrap();
    let p = &mut s.changes;
    let record = |mass: f64| {
        use ob_asset_format::records as rec;
        let mut r = vec![0u8; rec::CAR_SIZE];
        r[..5].copy_from_slice(b"ALPHA");
        rec::write(rec::field(rec::CAR, "mass").unwrap(), &mut r, mass);
        r
    };
    let originals = vec![record(1.25)];
    let file = dir.join("harbour-edits").join(ob_studio::records::file_of(ob_studio::records::CAR));
    let edit = |text: &str| ob_studio::data::CellEdit { key: "car:ALPHA".into(), field: "mass", text: text.into() };
    let label = p.edit_records(None, "harbour-edits", ob_studio::records::CAR, &originals, &[edit("1.4")], "ALPHA mass 1.4").unwrap();
    assert_eq!(label, "ALPHA mass 1.4");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("value = 1.4") && text.contains("guard = 1.25"), "{text}");
    // A value the record's layout refuses leaves the file as it was.
    let bad = ob_studio::data::CellEdit { key: "car:ALPHA".into(), field: "brake.balance", text: "1.5".into() };
    assert!(p.edit_records(None, "harbour-edits", ob_studio::records::CAR, &originals, &[bad], "x").unwrap_err().contains("outside"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    p.load("harbour-edits");
    p.undo(false);
    assert!(std::fs::read_to_string(&file).unwrap_or_default().is_empty(), "undo takes the overlay back");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_races_ai_line_is_a_row_of_the_changes_page_and_only_a_race_with_one_has_it() {
    let d = maps("ai-line");
    let mut race = CustomRace::new("lined", 1, RaceKind::Sprint);
    race.ai_line = vec![glam::Vec2::new(0.0, 0.0), glam::Vec2::new(40.0, 5.5), glam::Vec2::new(90.0, 6.0)];
    let m = MapMod { name: "Lined".into(), races: vec![race], ..Default::default() };
    put(&d, "lined", &m);
    std::fs::write(d.join("enabled.txt"), "harbour-edits\nlined\n").unwrap();
    let data = load(&d, "lined").unwrap();
    let row = data.rows.iter().find(|r| r.kind == ob_studio::changes::map::RACE && r.key.ends_with("lined")).expect("the race row");
    let v = row.values.iter().find(|v| v.field == "ai_line").expect("an AI line value");
    assert_eq!(super::value_text("ai_line", v.yours.as_ref().unwrap()), "3 points");
    assert_eq!(super::field_name("ai_line"), "AI line");
    let other = load(&d, "harbour-edits").unwrap();
    let plain = other.rows.iter().find(|r| r.kind == ob_studio::changes::map::RACE).unwrap();
    assert!(plain.values.iter().all(|v| v.field != "ai_line"), "a race without a line shows no such row");
    let _ = std::fs::remove_dir_all(&d);
}

/// #183: a moved place and an edited district are rows with their original; another mod that gives the outline another number
/// of corners wins it whole; a reset gives the outline back as one step that undo takes back; Show leads to the row
/// in Data.
#[test]
fn places_and_districts_are_rows_that_reset_and_lose_like_any_other() {
    use ob_asset_format::records::{DISTRICT, File, PLACE};
    let dir = maps("world");
    let put_file = |folder: &str, f: &File| {
        let edir = store::editor_dir(&dir, folder);
        let path = dir.join(folder);
        let mut h = History::open(&path, &edir, &ob_studio::mod_docs(&path), "test", Arc::new(history::disk::Real)).unwrap();
        let docs = BTreeMap::from([(ob_studio::records::file_of(&f.kind).to_string(), Some(ob_studio::records::write(f)))]);
        h.transact("test", "Edit the world", None, &docs, None).unwrap();
        h.save().unwrap();
    };
    let file = |kind: &str, sets: &[(&str, &str, f64, f64)]| {
        let mut f = File::new(kind);
        for (r, k, v, g) in sets {
            f.set(r, k, *v, Some(*g)).unwrap();
        }
        f
    };
    put_file("harbour-edits", &file(PLACE, &[("CRIB_1", "x", 12.0, 4.0)]));
    let mine = file(DISTRICT, &[("AIRPORT", "name", 5.0, 11.0), ("AIRPORT", "p.0.x", 8.0, 2.0), ("AIRPORT", "p.3.y", 9.0, 3.0)]);
    put_file("harbour-edits", &mine);
    let d = load(&dir, "harbour-edits").unwrap();
    let row = |d: &super::Data, key: &str| d.rows.iter().find(|r| r.key == key).cloned().unwrap_or_else(|| panic!("{key}"));
    let place = row(&d, "place:CRIB_1");
    assert_eq!((place.values[0].yours.clone(), place.values[0].original.clone()), (Some(12.0.into()), Some(4.0.into())));
    let airport = row(&d, "district:AIRPORT");
    let fields: Vec<&str> = airport.values.iter().map(|v| v.field.as_str()).collect();
    assert_eq!(fields, ["name", "outline"]);
    assert!(airport.values.iter().all(|v| v.from == From::Yours));
    assert_eq!(super::item_words(&d, &airport), ("AIRPORT".into(), "District".into()));
    assert!(d.steps.last().unwrap().items.contains(&(DISTRICT.to_string(), "district:AIRPORT".to_string())));
    // The other mod reshapes it: it wins the outline, the name stays yours.
    put_file("drift-park", &file(DISTRICT, &[("AIRPORT", "points", 5.0, 6.0)]));
    let d = load(&dir, "harbour-edits").unwrap();
    let airport = row(&d, "district:AIRPORT");
    assert_eq!(airport.values[0].from, From::Yours);
    assert_eq!(airport.values[1].from, From::Other("drift-park".into()));
    assert!(d.clashes.iter().any(|c| c.key == "district:AIRPORT" && c.field == "outline"));
    // Reset of the outline: one step, the name stays; undo brings it back.
    let path = dir.join("harbour-edits").join(ob_studio::districts::FILE);
    let before = std::fs::read(&path).unwrap();
    super::reset(&dir, "harbour-edits", &[(DISTRICT.into(), "district:AIRPORT".into(), "outline".into())], "Reset").unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("HOTELS") && !text.contains("p.0.x"), "{text}");
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    s.go(&Address::parse("ob://harbour-edits/@changes").unwrap()).unwrap();
    s.changes.undo(false);
    assert_eq!(std::fs::read(&path).unwrap(), before, "undo is byte-exact");
    // Show: the Data page's World tab.
    let to = super::jump(&d, &airport, None).unwrap();
    s.go(&Address::parse(&to).unwrap()).unwrap();
    assert_eq!((s.nav.workspace, s.data.kind), (Workspace::Data, DISTRICT));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A road's field names end before the source mark of their row.
#[test]
fn the_names_of_a_roads_fields_fit_their_column() {
    let dir = maps("road-names");
    let mut s = Studio::new(dir.clone(), Some("harbour-edits"));
    frames(&mut s, (960, 600), 1.0, 1);
    let room = super::SOURCE_X - super::NAME_X;
    for field in ["lanes_forward", "lanes_backward", "speed", "racers", "joins", "start", "end", "points", "widths", "point_120", "width_120", "split_120"] {
        let name = super::field_name(field);
        let font = crate::editor::theme::font("body", 15.0);
        let wide = s.ctx.fonts_mut(|f| f.layout_no_wrap(name.clone(), font, egui::Color32::WHITE).size().x);
        assert!(wide > 20.0 && wide <= room, "{name:?} is {wide:.0} wide, its column {room:.0}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
