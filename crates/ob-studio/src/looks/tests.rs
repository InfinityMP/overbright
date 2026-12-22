use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

use super::work::{Imported, PackWatch, Workbench, materialize};
use super::*;
use crate::history::{History, disk};

/// The game's textures for the tests: 4x2 RGBA of one colour each.
struct Fake(HashMap<TextureId, Original>);

impl Textures for Fake {
    fn original(&self, id: TextureId) -> Option<Original> {
        self.0.get(&id).cloned()
    }
}

const ROAD: TextureId = TextureId { domain: Domain::World, hash: 0x1A2B_3C4D };
const WALL: TextureId = TextureId { domain: Domain::World, hash: 0x0000_00FE };

fn fake() -> Fake {
    let tex = |name: &str, c: u8| Original {
        name: name.into(),
        width: 4,
        height: 2,
        rgba: [c, c, c, 255].repeat(8),
        used_by: Vec::new(),
    };
    Fake(HashMap::from([(ROAD, tex("ROAD_MAIN", 10)), (WALL, tex("wall odd name", 20))]))
}

fn png(c: u8) -> Vec<u8> {
    encode_png(4, 2, &[c, 0, 0, 255].repeat(8)).unwrap()
}

/// A mod folder with an empty map (`<tmp>/<tag>/docks`).
fn mod_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ob-looks-{tag}-{}", std::process::id())).join("docks");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(ob_map::tools::map::store::FILE), "").unwrap();
    dir
}

fn history(dir: &Path) -> History {
    History::open(dir, &dir.join(".editor"), crate::MOD_DOCS, "test", Arc::new(disk::Real)).unwrap()
}

fn first_pixel(path: &Path) -> u8 {
    decode_png(&std::fs::read(path).unwrap()).unwrap().2[0]
}

#[test]
fn ids_read_and_print() {
    assert_eq!(ROAD.to_string(), "world:0x1A2B3C4D");
    assert_eq!("world:0x1a2b3c4d".parse::<TextureId>(), Ok(ROAD));
    assert_eq!("car:FE".parse::<TextureId>(), Ok(TextureId::new(Domain::Car, 0xFE)));
    for bad in ["", "world", "ui:0x1", "world:", "world:0x123456789", "world:zz"] {
        assert!(bad.parse::<TextureId>().is_err(), "{bad}");
    }
    assert_eq!(ROAD.pack_file(), "world/1A2B3C4D.png");
}

#[test]
fn the_list_reads_back_and_merges_per_texture() {
    let e = |id: TextureId, image: &str| Entry {
        id,
        name: "n".into(),
        origin: Origin::Game,
        image: image.into(),
        width: 4,
        height: 2,
    };
    let base = Looks { entries: BTreeMap::from([(ROAD, e(ROAD, "aa"))]) };
    assert_eq!(Looks::parse(&base.write()), Ok(base.clone()));
    assert_eq!(Looks::parse(""), Ok(Looks::default()));
    assert!(Looks::parse("format = 99\n").is_err(), "a newer format is refused");
    // Two writers: one paints the road, the other adds the wall; both stay.
    let mut ours = base.clone();
    ours.entries.insert(ROAD, e(ROAD, "bb"));
    let mut theirs = base.clone();
    theirs.entries.insert(WALL, e(WALL, "cc"));
    let st = |l: &Looks| crate::history::doc::State::from([(FILE.to_string(), l.write())]);
    let (m, conflicts) =
        crate::history::doc::merge(&st(&base), &st(&ours), &st(&theirs), crate::history::doc::Prefer::Ours);
    assert!(conflicts.is_empty(), "{conflicts:?}");
    let m = Looks::parse(&m[FILE]).unwrap();
    assert_eq!((m.entries[&ROAD].image.as_str(), m.entries[&WALL].image.as_str()), ("bb", "cc"));
    // The same texture painted two ways: a conflict on that texture only.
    let mut theirs = base.clone();
    theirs.entries.insert(ROAD, e(ROAD, "dd"));
    let (_, conflicts) =
        crate::history::doc::merge(&st(&base), &st(&ours), &st(&theirs), crate::history::doc::Prefer::Ours);
    assert_eq!(conflicts, vec![format!("{FILE}#texture:{ROAD}")]);
}

#[test]
fn a_save_becomes_one_step_and_the_pack_follows() {
    let dir = mod_dir("save");
    let edir = dir.join(".editor");
    let mut h = history(&dir);
    let mut w = Workbench::open(&dir, &edir);
    let f = w.start(&Looks::default(), ROAD, &fake(), false).unwrap();
    assert_eq!((f.origin, f.file.as_str()), (Origin::Game, "work/looks/world/ROAD_MAIN.png"));
    let work = w.path(&f);
    assert_eq!(first_pixel(&work), 10, "the game's own pixels");
    assert!(w.poll().is_empty(), "writing the work file is not a save");
    // The paint program saves: taken in once it has settled (one look later).
    std::fs::write(&work, png(200)).unwrap();
    assert!(w.poll().is_empty(), "not settled yet");
    let saves = w.poll();
    assert_eq!(saves.len(), 1);
    let saved = saves[0].clone().unwrap();
    let seq = match w.import(&mut h, "paint", &saved).unwrap() {
        Imported::Step(s) => s,
        o => panic!("{o:?}"),
    };
    assert_eq!(h.steps().last().map(|s| (s.seq, s.label.as_str())), Some((seq, "Paint ROAD_MAIN")));
    let looks = Looks::parse(h.doc(FILE).unwrap()).unwrap();
    let e = &looks.entries[&ROAD];
    assert_eq!((e.origin, e.width, e.height, e.image.clone()), (Origin::Game, 4, 2, image_hash(&png(200))));
    let pack = dir.join(PACK_DIR).join(ROAD.pack_file());
    assert_eq!(first_pixel(&pack), 200, "the pack data the game reads");
    assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), looks.write(), "the list saved");
    assert!(w.poll().is_empty(), "taken in once");
    // The same image again: no step.
    assert_eq!(w.import(&mut h, "paint", &saved).unwrap(), Imported::Unchanged);
    // A second save, then undo: the pack goes back to the first save's image.
    std::fs::write(&work, png(100)).unwrap();
    let _ = w.poll();
    let saved = w.poll().pop().unwrap().unwrap();
    assert!(matches!(w.import(&mut h, "paint", &saved).unwrap(), Imported::Step(_)));
    assert_eq!(first_pixel(&pack), 100);
    h.undo("test").unwrap();
    materialize(&dir, &edir, &Looks::parse(h.doc(FILE).unwrap()).unwrap()).unwrap();
    assert_eq!(first_pixel(&pack), 200, "undo: the image the step before named");
    // Undo the first paint too: the texture leaves the pack (the original shows again).
    h.undo("test").unwrap();
    materialize(&dir, &edir, &Looks::parse(h.doc(FILE).unwrap_or_default()).unwrap()).unwrap();
    assert!(!pack.exists());
    // The work list holds across a restart; a work file that exists is never overwritten.
    let mut w = Workbench::open(&dir, &edir);
    assert_eq!(w.file(ROAD).map(|f| f.origin), Some(Origin::Game));
    w.start(&Looks::default(), ROAD, &fake(), false).unwrap();
    assert_eq!(first_pixel(&work), 100, "the modder's paint kept");
    assert!(w.start(&Looks::default(), ROAD, &fake(), true).is_err(), "blank over paint is refused");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn repaint_from_blank_is_marked_and_broken_saves_wait() {
    let dir = mod_dir("blank");
    let edir = dir.join(".editor");
    let mut h = history(&dir);
    let mut w = Workbench::open(&dir, &edir);
    let f = w.start(&Looks::default(), WALL, &fake(), true).unwrap();
    assert_eq!(f.origin, Origin::Blank);
    assert!(!f.origin.derived());
    assert_eq!(f.file, "work/looks/world/0x000000FE.png", "a name that is no file name: the hash");
    let work = w.path(&f);
    let (fw, fh, px) = decode_png(&std::fs::read(&work).unwrap()).unwrap();
    assert_eq!((fw, fh), (4, 2), "the texture's size");
    assert!(px.chunks(4).all(|p| p == work::BLANK), "an empty canvas");
    // Half a file (a program still writing): not taken in, the pack untouched.
    let full = png(50);
    std::fs::write(&work, &full[..full.len() / 2]).unwrap();
    let _ = w.poll();
    assert!(w.poll().iter().all(|r| r.is_err()));
    assert!(!dir.join(PACK_DIR).exists());
    std::fs::write(&work, &full).unwrap();
    let _ = w.poll();
    let saved = w.poll().pop().unwrap().unwrap();
    w.import(&mut h, "paint", &saved).unwrap();
    let looks = Looks::parse(h.doc(FILE).unwrap()).unwrap();
    assert_eq!(looks.entries[&WALL].origin, Origin::Blank, "the provenance stays with the texture");
    // No texture the game lacks.
    let none = TextureId::new(Domain::Car, 1);
    assert!(w.start(&looks, none, &fake(), false).is_err());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn materialize_removes_only_textures_the_list_lacks() {
    let dir = mod_dir("mat");
    let edir = dir.join(".editor");
    let world = dir.join(PACK_DIR).join("world");
    std::fs::create_dir_all(&world).unwrap();
    std::fs::write(world.join("DEADBEEF.png"), png(1)).unwrap();
    std::fs::write(world.join("readme.txt"), "mine").unwrap();
    assert_eq!(materialize(&dir, &edir, &Looks::default()), Ok(1));
    assert!(!world.join("DEADBEEF.png").exists());
    assert!(world.join("readme.txt").exists(), "not a texture file of the list's form");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// Every byte of a mod folder, by path.
fn tree(dir: &Path) -> BTreeMap<std::path::PathBuf, Vec<u8>> {
    fn walk(d: &Path, out: &mut BTreeMap<std::path::PathBuf, Vec<u8>>) {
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

/// A layout to outline: a dark frame and a dark cross on light grey, 16 x 16.
fn layout() -> Vec<u8> {
    let mut px = [200u8, 200, 200, 255].repeat(16 * 16);
    for y in 0..16 {
        for x in 0..16 {
            if x == 0 || y == 0 || x == 15 || y == 15 || x == 8 || y == 8 {
                px[(y * 16 + x) * 4..(y * 16 + x) * 4 + 3].copy_from_slice(&[20, 20, 20]);
            }
        }
    }
    px
}

#[test]
fn the_guide_outlines_the_layout_and_is_never_written() {
    let g = guide::outline(16, 16, &layout()).unwrap();
    assert_eq!(g.len(), 16 * 16 * 4);
    let alpha = |x: usize, y: usize| g[(y * 16 + x) * 4 + 3];
    assert!(alpha(8, 4) > 0 && alpha(4, 8) > 0, "the cross shows");
    assert_eq!(alpha(4, 4), 0, "the flat areas stay clear");
    assert!(g.chunks(4).all(|p| p[3] <= guide::MAX_ALPHA), "faint");
    assert_eq!(guide::outline(16, 16, &[0; 12]), None, "pixels that do not fill the size");
    assert!(guide::outline(4, 4, &[7u8; 64]).unwrap().chunks(4).all(|p| p[3] == 0), "a flat texture has no layout");

    // With the guide made from the original, the blank canvas, the work file, the store and the pack are the
    // same bytes as without it.
    let dir = mod_dir("guide");
    let edir = dir.join(".editor");
    let mut w = Workbench::open(&dir, &edir);
    let f = w.start(&Looks::default(), WALL, &fake(), true).unwrap();
    let before = tree(&dir);
    let orig = fake().original(WALL).unwrap();
    let _ = guide::outline(orig.width, orig.height, &orig.rgba).unwrap();
    assert_eq!(tree(&dir), before, "the guide writes nothing");
    assert!(w.poll().is_empty(), "and is no save");
    let (_, _, px) = decode_png(&std::fs::read(w.path(&f)).unwrap()).unwrap();
    assert!(px.chunks(4).all(|p| p == work::BLANK), "the canvas stays clean");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_half_written_file_is_never_taken_in_whatever_the_length() {
    // The save path is the hand-off: a file counts once it stopped changing over one look and reads as a whole
    // PNG, so no prefix of a write is ever imported as another image.
    let dir = mod_dir("prefix");
    let edir = dir.join(".editor");
    let mut w = Workbench::open(&dir, &edir);
    let f = w.start(&Looks::default(), WALL, &fake(), true).unwrap();
    let work = w.path(&f);
    let full = png(77);
    for n in 0..full.len() {
        std::fs::write(&work, &full[..n]).unwrap();
        let _ = w.poll();
        for r in w.poll() {
            match r {
                Err((id, _)) => assert_eq!(id, WALL),
                // Only a prefix that lacks nothing but the closing chunk reads, and then as the same pixels.
                Ok(s) => assert_eq!(decode_png(&s.png).unwrap(), decode_png(&full).unwrap(), "prefix {n}"),
            }
        }
    }
    std::fs::write(&work, &full).unwrap();
    let _ = w.poll();
    let saved = w.poll().pop().unwrap().unwrap();
    assert_eq!(saved.png, full, "the whole file is taken in, exactly once");
    assert!(w.poll().is_empty());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// A texture file another program writes (a paint program, a checkout) is one step each, named by its file;
/// undo takes it back and the pack data follows the list again.
#[test]
fn a_texture_file_written_outside_is_one_undoable_step() {
    let dir = mod_dir("outside");
    let edir = dir.join(".editor");
    let mut h = history(&dir);
    let mut w = Workbench::open(&dir, &edir);
    let f = w.start(&Looks::default(), ROAD, &fake(), false).unwrap();
    std::fs::write(w.path(&f), png(200)).unwrap();
    let _ = w.poll();
    let saved = w.poll().pop().unwrap().unwrap();
    w.import(&mut h, "paint", &saved).unwrap();
    let pack = dir.join(PACK_DIR).join(ROAD.pack_file());
    let mut watch = PackWatch::new(&dir);
    assert!(watch.take(&mut h, &dir, &edir).unwrap().is_empty(), "nothing changed");
    // Another paint program writes the pack file, and a new one appears; a broken one is left alone.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&pack, png(77)).unwrap();
    let new = dir.join(PACK_DIR).join(WALL.pack_file());
    std::fs::write(&new, png(33)).unwrap();
    std::fs::create_dir_all(dir.join(PACK_DIR).join("car")).unwrap();
    std::fs::write(dir.join(PACK_DIR).join("car/00000001.png"), b"not a png").unwrap();
    let made = watch.take(&mut h, &dir, &edir).unwrap();
    assert_eq!(made.len(), 2, "{made:?}");
    assert!(made.contains(&crate::history::outside_label("textures/world/1A2B3C4D.png")), "{made:?}");
    let looks = Looks::parse(h.doc(FILE).unwrap()).unwrap();
    assert_eq!(looks.entries[&ROAD].image, image_hash(&png(77)));
    assert_eq!(looks.entries[&WALL].origin, Origin::Game, "a texture first seen here counts as derived");
    assert!(!looks.entries.contains_key(&TextureId::new(Domain::Car, 1)));
    assert!(watch.take(&mut h, &dir, &edir).unwrap().is_empty(), "taken in once");
    // Undo the last step (the road): the pack data follows the list.
    assert_eq!(h.steps().last().unwrap().author, crate::history::OUTSIDE);
    h.undo("test").unwrap();
    materialize(&dir, &edir, &Looks::parse(h.doc(FILE).unwrap()).unwrap()).unwrap();
    assert_eq!(first_pixel(&pack), 200, "the image the step before named");
    assert!(new.exists());
    h.undo("test").unwrap();
    materialize(&dir, &edir, &Looks::parse(h.doc(FILE).unwrap()).unwrap()).unwrap();
    assert!(!new.exists(), "the new texture left the pack");
    // A removed file: its entry goes, as one step.
    let mut watch = PackWatch::new(&dir);
    std::fs::remove_file(&pack).unwrap();
    let made = watch.take(&mut h, &dir, &edir).unwrap();
    assert_eq!(made.len(), 1);
    assert!(!Looks::parse(h.doc(FILE).unwrap_or_default()).unwrap().entries.contains_key(&ROAD));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_save_with_the_same_size_and_file_time_as_the_one_before_is_still_taken_in() {
    let dir = mod_dir("same-stamp");
    let edir = dir.join(".editor");
    let mut w = Workbench::open(&dir, &edir);
    w.set_racy_window(std::time::Duration::from_secs(10 * 365 * 86_400));
    let f = w.start(&Looks::default(), ROAD, &fake(), false).unwrap();
    let work = w.path(&f);
    let before = std::fs::metadata(&work).unwrap().modified().unwrap();
    // A coarse file clock: the next save carries the very same size and time.
    std::fs::write(&work, png(77)).unwrap();
    std::fs::File::options().write(true).open(&work).unwrap().set_modified(before).unwrap();
    assert_eq!(std::fs::metadata(&work).unwrap().modified().unwrap(), before);
    assert_eq!(std::fs::metadata(&work).unwrap().len(), png(10).len() as u64);
    assert!(w.poll().is_empty(), "not settled yet");
    let saves = w.poll();
    assert_eq!(saves.len(), 1, "{saves:?}");
    assert_eq!(first_pixel(&work), 77);
    assert!(w.poll().is_empty(), "taken in once");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// A stand-in for the system's image program: it only records what it was asked to open.
#[derive(Default)]
struct Rec(std::sync::Mutex<Vec<std::path::PathBuf>>);

impl window::Opener for Rec {
    fn open(&self, path: &Path) -> Result<(), String> {
        self.0.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

struct NoProgram;

impl window::Opener for NoProgram {
    fn open(&self, _: &Path) -> Result<(), String> {
        Err("no program could be started".into())
    }
}

#[test]
fn open_in_paint_program_writes_the_work_file_hands_it_over_and_watches_each_save() {
    let dir = mod_dir("window");
    let mut b = window::Bench::new(&dir, &dir.join(".editor"));
    let rec = Rec::default();
    let o = b.open(&Looks::default(), ROAD, &fake(), false, &rec).unwrap();
    // The work file is the command line's: in the mod's work/looks, made from the game's pixels.
    assert_eq!(o.work_file, dir.join("work/looks/world/ROAD_MAIN.png"));
    assert_eq!(rec.0.lock().unwrap().as_slice(), [o.work_file.clone()], "the program is asked to open it, once");
    assert!(o.origin.derived());
    assert_eq!(first_pixel(&o.work_file), 10);
    // "Repaint from blank" over a work file that holds paint is refused, as on the command line.
    assert!(b.open(&Looks::default(), ROAD, &fake(), true, &rec).unwrap_err().contains("holds your paint"));
    assert_eq!(rec.0.lock().unwrap().len(), 1, "a refused open starts no program");
    // A save in the program: taken in once it settled, as one step, and the window can read it.
    std::fs::write(&o.work_file, png(77)).unwrap();
    let t0 = std::time::Instant::now();
    while b.state().takes == 0 && t0.elapsed() < std::time::Duration::from_secs(120) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let st = b.state();
    assert!(st.running && st.error.is_none(), "{st:?}");
    let last = st.last.expect("a take-in");
    assert_eq!(last.id, ROAD);
    assert!(last.words.starts_with("made step"), "{}", last.words);
    b.stop();
    assert!(!b.state().running);
    let looks = Looks::parse(&std::fs::read_to_string(dir.join(FILE)).unwrap()).unwrap();
    assert_eq!(looks.entries[&ROAD].origin, Origin::Game);
    assert_eq!(first_pixel(&dir.join("textures").join(ROAD.pack_file())), 77);
    // A broken save is said, not taken in.
    let mut b = window::Bench::new(&dir, &dir.join(".editor"));
    b.open(&looks, ROAD, &fake(), false, &rec).unwrap();
    std::fs::write(&o.work_file, b"not a picture").unwrap();
    let t0 = std::time::Instant::now();
    while b.state().error.is_none() && t0.elapsed() < std::time::Duration::from_secs(120) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let why = b.state().error.unwrap();
    assert!(why.starts_with(&format!("{}: ", o.name)) && !why.contains("0x"), "by its name: {why}");
    drop(b);
    // Nothing outside the mod's folder was written.
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_program_that_cannot_start_is_an_error_and_nothing_is_watched() {
    let dir = mod_dir("window-noprog");
    let mut b = window::Bench::new(&dir, &dir.join(".editor"));
    let e = b.open(&Looks::default(), ROAD, &fake(), false, &NoProgram).unwrap_err();
    assert!(e.contains("no program"), "{e}");
    assert!(!b.state().running);
    // The game has no such texture: said, no work file.
    let e = b.open(&Looks::default(), TextureId::new(Domain::World, 5), &fake(), false, &Rec::default()).unwrap_err();
    assert!(e.contains("no texture"), "{e}");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn blank_from_the_window_is_marked_blank() {
    let dir = mod_dir("window-blank");
    let mut b = window::Bench::new(&dir, &dir.join(".editor"));
    let o = b.open(&Looks::default(), WALL, &fake(), true, &Rec::default()).unwrap();
    assert_eq!(o.origin, Origin::Blank);
    assert!(!o.origin.derived());
    assert_eq!(first_pixel(&o.work_file), 255);
    drop(b);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// A game folder with two car texture files: one car's own and the shared one.
fn car_game(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("ob-looks-cars-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("CARS/TESTCAR")).unwrap();
    std::fs::write(
        root.join("CARS/TESTCAR/TEXTURES.BIN"),
        ob_asset_format::textures::test_pack(&[(0x00C0_FFEE, "TESTCAR_BODY", 8, 4, 77), (0x0000_0007, "TESTCAR_LIGHT", 4, 4, 5)]),
    )
    .unwrap();
    std::fs::write(root.join("CARS/TEXTURES.BIN"), ob_asset_format::textures::test_pack(&[(0x0000_0099, "SHARED_TIRE", 4, 4, 9)]))
        .unwrap();
    root
}

#[test]
fn car_textures_are_found_and_read_from_the_car_files() {
    let root = car_game("find");
    let cars = cars::CarTextures::new(&root);
    let names: Vec<String> = cars.list_blocking().iter().map(|t| t.name.clone()).collect();
    assert_eq!(names, ["SHARED_TIRE", "TESTCAR_BODY", "TESTCAR_LIGHT"], "by name, each hash once");
    let found = cars.find("body", 10).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].id().to_string(), found[0].width, found[0].height), ("car:0x00C0FFEE".into(), 8, 4));
    assert_eq!(cars.find("0xc0ffee", 10).unwrap().len(), 1, "by hash");
    assert_eq!(cars.find("light tire", 10).unwrap().len(), 0, "every word must match");
    let id = TextureId::new(Domain::Car, 0x00C0_FFEE);
    let o = cars.original(id).unwrap();
    assert_eq!((o.name.as_str(), o.width, o.height, o.rgba[0]), ("TESTCAR_BODY", 8, 4, 77));
    assert!(cars.original(TextureId::new(Domain::Car, 0x1234)).is_none());
    assert!(cars.original(TextureId::new(Domain::World, 0x00C0_FFEE)).is_none(), "a world id is not a car texture");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_car_texture_save_is_one_undoable_step_in_the_cars_pack_folder() {
    let root = car_game("paint");
    let cars = cars::CarTextures::new(&root);
    let dir = mod_dir("car");
    let edir = dir.join(".editor");
    let mut h = history(&dir);
    let mut w = Workbench::open(&dir, &edir);
    let id = TextureId::new(Domain::Car, 0x00C0_FFEE);
    let none = ob_assets::world::World::default();
    let game = cars::GameTextures { world: &none, cars: Some(&cars) };
    let f = w.start(&Looks::default(), id, &game, false).unwrap();
    assert_eq!((f.origin, f.file.as_str()), (Origin::Game, "work/looks/car/TESTCAR_BODY.png"));
    let work = w.path(&f);
    assert_eq!(first_pixel(&work), 77, "the car file's own pixels");
    let big = encode_png(8, 4, &[200, 0, 0, 255].repeat(32)).unwrap();
    std::fs::write(&work, &big).unwrap();
    let _ = w.poll();
    let saved = w.poll().pop().unwrap().unwrap();
    assert!(matches!(w.import(&mut h, "paint", &saved).unwrap(), Imported::Step(_)));
    assert_eq!(h.steps().last().map(|s| s.label.as_str()), Some("Paint TESTCAR_BODY"));
    let pack = dir.join(PACK_DIR).join("car/00C0FFEE.png");
    assert_eq!(first_pixel(&pack), 200, "the file the game's car loader reads");
    assert!(!dir.join(PACK_DIR).join("world").exists());
    h.undo("test").unwrap();
    materialize(&dir, &edir, &Looks::parse(h.doc(FILE).unwrap_or_default()).unwrap()).unwrap();
    assert!(!pack.exists(), "undo takes the car texture out again");
    // Without the game's files there is nothing to start from.
    let nogame = cars::GameTextures { world: &none, cars: None };
    assert!(Workbench::open(&dir, &edir).start(&Looks::default(), TextureId::new(Domain::Car, 0x99), &nogame, true).is_err());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    let _ = std::fs::remove_dir_all(&root);
}
