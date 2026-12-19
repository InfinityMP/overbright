use super::*;
use crate::import::tests::{TREE, fake_edition, make_tree, opts};
use crate::import::{Outcome, import};
use ob_core::game_fs::Layer as _;
use ob_testkit::Scratch;

/// A fake install imported into a scratch base folder: (scratch, game folder, base folder, set folder).
fn imported(name: &str) -> (Scratch, PathBuf, PathBuf, PathBuf) {
    let s = Scratch::new(name);
    let game = s.path().join("game");
    let base = s.path().join("app/base");
    make_tree(&game);
    let out = import(&game, &base, &opts(vec![fake_edition(&game)]), &|_| {}).unwrap();
    let Outcome::Done { dir, .. } = out else { panic!("{out:?}") };
    (s, game, base, dir)
}

/// The layer is one per process: tests that mount it take turns.
pub(crate) static MOUNTED: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A game file's bytes, read while no other test of this file has its set mounted.
fn original(root: &Path, p: &str) -> Vec<u8> {
    let _turn = MOUNTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    std::fs::read(ob_core::game_fs::path(root, p)).unwrap()
}

fn content(p: &str) -> bool {
    let top = p.split('/').next().unwrap().to_ascii_uppercase();
    crate::import::CONTENT_FOLDERS.iter().any(|c| c.eq_ignore_ascii_case(&top))
}

#[test]
fn a_mounted_set_gives_the_folders_bytes() {
    let (s, _game, _base, dir) = imported("mount-same");
    let stamps = s.path().join("cache");
    let set = BaseSet::open(&dir, Some(&stamps)).unwrap();
    assert!(set.hashed > 0, "the first mount verifies every bundle");
    let mut n = 0;
    for (p, b) in TREE.iter().filter(|(p, _)| content(p)) {
        let got = set.get(&p.to_ascii_uppercase()).unwrap_or_else(|| panic!("{p} not in the set"));
        assert_eq!(&got[..], *b, "{p}");
        n += 1;
    }
    assert_eq!(set.len(), n, "only content files");
    assert!(set.get("SPEED2.EXE").is_none() && set.get("SCRIPTS/MOD.ASI").is_none());
    // The second mount trusts the stamps.
    assert_eq!(BaseSet::open(&dir, Some(&stamps)).unwrap().hashed, 0);
}

#[test]
fn reads_go_through_the_mounted_layer() {
    let (_s, game, _base, dir) = imported("mount-read");
    let set = BaseSet::open(&dir, None).unwrap();
    // The folder's copy changed after the import: the layer's bytes are the imported ones.
    std::fs::write(game.join("TRACKS/L4RA.BUN"), b"changed after the import").unwrap();
    let _turn = MOUNTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    ob_core::game_fs::mount(&game, std::sync::Arc::new(set));
    let via_rel = ob_core::game_fs::read(&game, "tracks\\l4ra.bun").unwrap();
    let via_path = ob_core::game_fs::read_file(&ob_core::game_fs::path(&game, "TRACKS/L4RA.BUN")).unwrap();
    let via_map = ob_core::cache::SourceBytes::open(&game.join("TRACKS/L4RA.BUN")).unwrap().to_vec();
    let not_content = ob_core::game_fs::read(&game, "SPEED2.EXE").unwrap();
    // The asset cache's key of that file: the imported bytes' size and SHA-256, whatever the folder holds now.
    let id = ob_core::game_fs::identity(&game.join("TRACKS/L4RA.BUN")).unwrap();
    let want = <sha2::Sha256 as sha2::Digest>::digest(b"track bundle");
    assert_eq!(id.0, 12);
    assert_eq!(id.1[0].to_le_bytes(), want[..8]);
    assert_eq!(id.1[1].to_le_bytes(), want[8..16]);
    assert!(ob_core::game_fs::identity(&game.join("SPEED2.EXE")).is_none());
    let (layer, bytes, _) = ob_core::game_fs::counts();
    ob_core::game_fs::unmount();
    assert_eq!(via_rel, b"track bundle");
    assert_eq!(via_path, b"track bundle");
    assert_eq!(via_map, b"track bundle");
    assert_eq!(not_content, b"not really an executable", "files the set lacks come from the folder");
    assert!(layer >= 3 && bytes >= 36);
    // Unmounted: the folder again.
    assert_eq!(ob_core::game_fs::read(&game, "TRACKS/L4RA.BUN").unwrap(), b"changed after the import");
    // The changed file is named (the mount's warning), found in any case.
    assert_eq!(BaseSet::open(&dir, None).unwrap().changed_in(&game), ["TRACKS/L4RA.BUN"]);
}

#[test]
fn a_damaged_or_incomplete_set_is_refused() {
    let (s, _game, _base, dir) = imported("mount-bad");
    let stamps = s.path().join("cache");
    BaseSet::open(&dir, Some(&stamps)).unwrap();
    // A byte changed in place (same size, new time): the stamp no longer matches, the digest is checked.
    let b = dir.join("bundles/world-L4RA.obz");
    let mut bytes = std::fs::read(&b).unwrap();
    let at = bytes.len() / 2;
    bytes[at] ^= 0xff;
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&b, &bytes).unwrap();
    let e = BaseSet::open(&dir, Some(&stamps)).err().unwrap();
    assert_eq!(e.rule, Rule::Lay3, "{e:?}");
    bytes[at] ^= 0xff;
    std::fs::write(&b, &bytes).unwrap();
    BaseSet::open(&dir, None).unwrap();
    // A missing bundle.
    std::fs::rename(&b, dir.join("world-L4RA.obz.away")).unwrap();
    assert_eq!(BaseSet::open(&dir, None).err().unwrap().rule, Rule::Lay3);
    std::fs::rename(dir.join("world-L4RA.obz.away"), &b).unwrap();
    // A set made by a newer importer.
    let rec = dir.join("import.toml");
    let text = std::fs::read_to_string(&rec).unwrap();
    std::fs::write(&rec, text.replace(&format!("epoch = {}", crate::import::EPOCH), "epoch = 999")).unwrap();
    assert_eq!(BaseSet::open(&dir, None).err().unwrap().rule, Rule::Ver4);
    std::fs::write(&rec, text.replace("read_back = \"pass\"", "read_back = \"fail\"")).unwrap();
    assert_eq!(BaseSet::open(&dir, None).err().unwrap().rule, Rule::Lay3);
    std::fs::remove_file(&rec).unwrap();
    assert!(BaseSet::open(&dir, None).is_err());
}

#[test]
fn damage_the_stamps_would_trust_is_hashed_after_forget_verified() {
    use std::io::{Seek, SeekFrom, Write};
    let (s, _game, _base, dir) = imported("mount-forget");
    let stamps = s.path().join("cache");
    BaseSet::open(&dir, Some(&stamps)).unwrap();
    // One byte flipped in place, size, time and inode kept: the stamp matches, the damage is not seen.
    let b = dir.join("bundles/world-L4RA.obz");
    let mtime = std::fs::metadata(&b).unwrap().modified().unwrap();
    let at = std::fs::metadata(&b).unwrap().len() / 2;
    let old = std::fs::read(&b).unwrap()[at as usize];
    let mut f = std::fs::OpenOptions::new().write(true).open(&b).unwrap();
    f.seek(SeekFrom::Start(at)).unwrap();
    f.write_all(&[old ^ 0xff]).unwrap();
    f.set_modified(mtime).unwrap();
    drop(f);
    assert_eq!(BaseSet::open(&dir, Some(&stamps)).unwrap().hashed, 0, "the stamps are trusted");
    // A full check found it (import::verify): the stamps forgotten, the next mount hashes and refuses.
    assert_eq!(crate::import::verify(&dir, 1, &|_| {}).unwrap().len(), 1);
    forget_verified(&stamps, &crate::import::read_record(&dir).unwrap().id);
    assert_eq!(BaseSet::open(&dir, Some(&stamps)).err().unwrap().rule, Rule::Lay3);
}

#[test]
fn the_flag_names_a_folder_an_id_or_the_active_set() {
    let (_s, _game, base, dir) = imported("mount-resolve");
    let id = dir.file_name().unwrap().to_str().unwrap().to_string();
    assert_eq!(resolve(dir.to_str().unwrap(), &base).unwrap(), dir);
    assert_eq!(resolve(&id, &base).unwrap(), dir);
    assert_eq!(resolve("active", &base).unwrap(), dir);
    std::fs::remove_file(base.join("active.txt")).unwrap();
    assert_eq!(resolve("active", &base).unwrap(), dir, "the only set");
    assert_eq!(resolve("nfsu2-other", &base).err().unwrap().rule, Rule::Lay5);
    assert_eq!(resolve("../x", &base).err().unwrap().rule, Rule::Lay5);
}

/// The reference install's import mounts and gives the folder's bytes for every content file (reads only
/// NFSU2_ROOT; writes to a scratch folder).
#[test]
#[ignore = "needs the game files (NFSU2_ROOT) and ~2 GB of scratch space"]
fn reference_install_mounts() {
    let Some(root) = std::env::var_os("NFSU2_ROOT") else { return };
    let root = PathBuf::from(root);
    let s = Scratch::new("mount-real");
    let out = import(&root, &s.path().join("base"), &crate::import::Options::default(), &|_| {}).unwrap();
    let Outcome::Done { dir, .. } = out else { panic!() };
    let t = std::time::Instant::now();
    let set = BaseSet::open(&dir, Some(&s.path().join("cache"))).unwrap();
    eprintln!("first mount: {:.2} s, {} files", t.elapsed().as_secs_f64(), set.len());
    let t = std::time::Instant::now();
    BaseSet::open(&dir, Some(&s.path().join("cache"))).unwrap();
    eprintln!("stamped mount: {:.3} s", t.elapsed().as_secs_f64());
    let rec = crate::import::read_record(&dir).unwrap();
    for f in &rec.scan.files {
        let want = std::fs::read(root.join(&f.path)).unwrap();
        assert!(set.get(&f.path.to_ascii_uppercase()).is_some_and(|b| b[..] == want[..]), "{}", f.path);
    }
}

#[test]
fn a_name_the_install_lacks_is_absent_without_asking_the_folder() {
    let (_s, game, _base, dir) = imported("mount-absent");
    let set = BaseSet::open(&dir, None).unwrap();
    // Content folders were scanned whole: a name in them the set lacks was not in the install.
    assert!(set.absent("NIS/SCENE_ENDINGNIS04_EVTTRK.TXT"));
    assert!(!set.absent("TRACKS/L4RA.BUN"), "held");
    assert!(!set.absent("TRACKS"), "a folder, not a file");
    assert!(!set.absent("SPEED2.EXE") && !set.absent("SCRIPTS/MOD.ASI"), "outside the content folders: the folder's");
    // Placed in the folder after the import: still absent (the set is what the game reads).
    std::fs::write(game.join("NIS/Scene_EndingNis04_EvtTrk.txt"), b"added later").unwrap();
    let _turn = MOUNTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    ob_core::game_fs::mount(&game, std::sync::Arc::new(set));
    let before = ob_core::game_fs::counts().2;
    let rel = ob_core::game_fs::read(&game, "NIS/Scene_EndingNis04_EvtTrk.txt");
    let path = ob_core::game_fs::read_file(&game.join("NIS/Scene_EndingNis04_EvtTrk.txt"));
    let map = ob_core::cache::SourceBytes::open(&game.join("NIS/Scene_EndingNis04_EvtTrk.txt")).map(|b| b.to_vec());
    let after = ob_core::game_fs::counts().2;
    let absent = ob_core::game_fs::absent_count();
    ob_core::game_fs::unmount();
    for r in [rel, path, map] {
        assert_eq!(r.unwrap_err().kind(), std::io::ErrorKind::NotFound);
    }
    assert_eq!(after, before, "no read fell through to the folder");
    assert!(absent >= 3);
}

/// A sound pack installed into the game folder after the import (an engine bank of the same size, a bank of another
/// size, a new GIN): with the folder followed, the game reads the pack's files, as the original does; the files
/// the pack did not touch still come from the set.
#[test]
fn a_mod_installed_after_the_import_is_read_from_the_folder() {
    let (s, game, _base, dir) = imported("mount-follow");
    let stamps = s.path().join("cache");
    // The first mount with the folder followed records the stamps (nothing changed yet).
    let mut set = BaseSet::open(&dir, Some(&stamps)).unwrap();
    assert_eq!(set.follow_folder(&game, Some(&stamps)), FolderChanges::default());
    // The pack: the same size with other bytes, another size, a new file in a folder the set holds.
    std::fs::write(game.join("SOUND/ENGINE/CAR_00_ENG_MB_EE.abk"), b"ENGINE").unwrap();
    let t = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options().write(true).open(game.join("SOUND/ENGINE/CAR_00_ENG_MB_EE.abk")).unwrap().set_modified(t).unwrap();
    std::fs::write(game.join("SOUND/MIXMAPS/MAPOUTPUT.mxb"), b"a bigger mix map").unwrap();
    std::fs::write(game.join("SOUND/ENGINE/GIN_New.gin"), b"new gin").unwrap();
    let mut set = BaseSet::open(&dir, Some(&stamps)).unwrap();
    let found = set.follow_folder(&game, Some(&stamps));
    assert_eq!(found.changed, ["SOUND/ENGINE/CAR_00_ENG_MB_EE.ABK", "SOUND/MIXMAPS/MAPOUTPUT.MXB"]);
    assert_eq!(found.added, ["SOUND/ENGINE/GIN_NEW.GIN"]);
    let _turn = MOUNTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    ob_core::game_fs::mount(&game, std::sync::Arc::new(set));
    let engine = ob_core::game_fs::read(&game, "SOUND/ENGINE/CAR_00_ENG_MB_EE.abk");
    let mix = ob_core::game_fs::read(&game, "SOUND/MIXMAPS/MAPOUTPUT.mxb");
    let gin = ob_core::game_fs::read(&game, "SOUND/ENGINE/GIN_New.gin");
    let listed = ob_core::game_fs::find_in(&game, "SOUND/ENGINE", "gin_new.gin");
    let untouched = ob_core::game_fs::read(&game, "TRACKS/L4RA.BUN");
    let id = ob_core::game_fs::identity(&game.join("SOUND/ENGINE/CAR_00_ENG_MB_EE.abk"));
    ob_core::game_fs::unmount();
    assert_eq!(engine.unwrap(), b"ENGINE");
    assert_eq!(mix.unwrap(), b"a bigger mix map");
    assert_eq!(gin.unwrap(), b"new gin");
    assert!(listed.is_some(), "the new file is in the folder's listing");
    assert_eq!(untouched.unwrap(), b"track bundle");
    assert!(id.is_none(), "a changed file's cache key is the folder's, not the set's digest");
    // Put back as it was (same bytes, new time): the set's copy again, after one hash.
    std::fs::write(game.join("SOUND/ENGINE/CAR_00_ENG_MB_EE.abk"), b"engine").unwrap();
    let mut set = BaseSet::open(&dir, Some(&stamps)).unwrap();
    assert_eq!(set.follow_folder(&game, Some(&stamps)).changed, ["SOUND/MIXMAPS/MAPOUTPUT.MXB"]);
}

/// The route files of one region of the reference install (`NFSU2_ROOT`), graduated here into a scratch set with the
/// world, roads, route-paths and track-markers kinds: each one the set holds as open items is read back from it as the
/// original's bytes, the open read is the cheaper of the two rebuilds, and the bundle parts a read-ahead is given are
/// the stored ones.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn graduated_route_files_open_to_the_originals_bytes() {
    use crate::graduate::{GradOptions, graduate};
    let Some(root) = std::env::var_os("NFSU2_ROOT").map(PathBuf::from) else { return };
    // The region the free-roam files below belong to: its bundles and its route folder, imported and graduated.
    let s = Scratch::new("mount-routes-real");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    let mut wanted = vec!["TRACKS/L4RA.BUN".to_string(), "TRACKS/STREAML4RA.BUN".to_string()];
    for e in std::fs::read_dir(root.join("TRACKS/ROUTESL4RA")).unwrap() {
        wanted.push(format!("TRACKS/ROUTESL4RA/{}", e.unwrap().file_name().to_string_lossy()));
    }
    for p in &wanted {
        let to = game.join(p);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, original(&root, p)).unwrap();
    }
    let Outcome::Done { dir: set, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let go = GradOptions {
        only_kinds: ["world", "roads", "route-paths", "track-markers"].map(String::from).to_vec(),
        only_units: vec!["world-L4RA".to_string()],
        threads: 2,
        free_space: |_| Some(u64::MAX),
        ..GradOptions::default()
    };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);
    let rec = crate::import::read_record(&set).unwrap();
    let keys: Vec<(String, String)> = rec
        .scan
        .files
        .iter()
        .map(|f| (f.path.clone(), f.path.replace('\\', "/").to_ascii_uppercase()))
        .filter(|(_, k)| is_route_key(k))
        .collect();
    assert!(keys.len() > 150 && keys.len() == wanted.len() - 2, "{} route files in the record", keys.len());
    // Two mounts of the same set: the open read on one, the original's rebuild on the other.
    let (open, whole) = (BaseSet::open(&set, None).unwrap(), BaseSet::open(&set, None).unwrap());
    let (mut t_open, mut t_whole) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
    let (mut items, mut kept) = (0, 0);
    for (path, key) in &keys {
        let want = original(&root, path);
        let t = std::time::Instant::now();
        let got = open.open_route(key);
        t_open += t.elapsed();
        let t = std::time::Instant::now();
        let all = whole.get(key).unwrap_or_else(|| panic!("{key} is not in the set"));
        t_whole += t.elapsed();
        assert_eq!(&all[..], &want[..], "{key}: the whole rebuild");
        match got {
            Some(g) => {
                assert_eq!(&g[..], &want[..], "{key}: the open read");
                assert!(open.open_route_parts(key).is_some(), "{key}: parts");
                items += 1;
            }
            None => kept += 1,
        }
    }
    eprintln!(
        "{items} route files from items, {kept} not graduated; open reads {:.1} ms, whole rebuilds {:.1} ms",
        t_open.as_secs_f64() * 1e3,
        t_whole.as_secs_f64() * 1e3
    );
    assert!(items > 0, "the set holds route files as items");
    // The files a free-roam load reads, one by one on fresh mounts (the order of the two rebuilds swapped).
    for name in ["RoutesFreeRoam", "PathsFreeRoam", "TrackPosMarkersFreeRoam", "Routes4001F", "Paths4001"] {
        let key = format!("TRACKS/ROUTESL4RA/{}.BIN", name.to_ascii_uppercase());
        let (a, b) = (BaseSet::open(&set, None).unwrap(), BaseSet::open(&set, None).unwrap());
        let t = std::time::Instant::now();
        let whole = b.get(&key).unwrap().len();
        let t_whole = t.elapsed();
        let t = std::time::Instant::now();
        let open = a.open_route(&key).unwrap().len();
        let t_open = t.elapsed();
        let t = std::time::Instant::now();
        let _ = std::fs::read(root.join(&key.replace("TRACKS/ROUTESL4RA/", "TRACKS/ROUTESL4RA/")).with_file_name(format!("{name}.bin")));
        eprintln!("{name}: {open} bytes ({whole}); open {:.2} ms, whole {:.2} ms, folder read {:.2} ms", t_open.as_secs_f64() * 1e3, t_whole.as_secs_f64() * 1e3, t.elapsed().as_secs_f64() * 1e3);
    }
}

#[test]
fn only_route_files_are_read_from_open_items() {
    for yes in [
        "TRACKS/ROUTESL4RA/ROUTESFREEROAM.BIN",
        "TRACKS/ROUTESL4RB/ROUTES4201F.BIN",
        "TRACKS/ROUTESL4RA/PATHS4001.BIN",
        "TRACKS/ROUTESL4RA/PATHSFREEROAM.BIN",
        "TRACKS/ROUTESL4RA/TRACKPOSMARKERSALL.BIN",
    ] {
        assert!(is_route_key(yes), "{yes}");
    }
    for no in [
        "TRACKS/L4RA.BUN",
        "TRACKS/ROUTESL4RA",
        "TRACKS/ROUTESL4RA/NOTES.TXT",
        "TRACKS/ROUTES/PATHS4001.BIN",
        "TRACKS/ROUTESL4RA/SUB/PATHS4001.BIN",
        "GLOBAL/ROUTESL4RA/PATHS4001.BIN",
        "TRACKS/ROUTESL4RA/OTHER.BIN",
    ] {
        assert!(!is_route_key(no), "{no}");
    }
    // A set with nothing graduated (the fake install) holds no open items for any file.
    let (_s, _game, _base, dir) = imported("mount-routes-none");
    let set = BaseSet::open(&dir, None).unwrap();
    for (p, _) in TREE {
        let key = p.to_ascii_uppercase();
        assert!(set.open_route(&key).is_none() && !set.opens_route(&key) && set.open_route_parts(&key).is_none(), "{p}");
    }
}

/// Each reader asks for its items by folder: two kinds under one name would hide one kind's items from its reader.
#[test]
fn every_served_folder_has_one_kind_of_items() {
    let mut f = vec![
        "textures",
        crate::ui::FOLDER,
        crate::anim::FOLDER,
        crate::cameras::FOLDER,
        crate::anim::SCENE_FOLDER,
        crate::string_tables::FOLDER,
        crate::text_files::FOLDER,
    ];
    f.extend(CHUNK_ITEMS.iter().map(|c| c.folder));
    let all = f.len();
    f.sort_unstable();
    f.dedup();
    assert_eq!(f.len(), all, "{f:?}");
}

#[test]
fn collision_items_count_only_when_the_kind_took_every_chunk() {
    use crate::residual::{FileMap, Fate, Node};
    let map = |nodes: Vec<Node>| FileMap {
        original: "TRACKS/STREAML4RA.BUN".into(),
        original_size: 0,
        original_digest: crate::digest::Digest::Sha256([0; 32]),
        container: crate::residual::Container::Chunks,
        content_size: 0,
        content_digest: crate::digest::Digest::Xxh3_128([0; 16]),
        nodes,
    };
    let pack = crate::collision::PACK;
    let decoded = |p: &str| Node::new(p, 0, 8, Fate::Decoded);
    let ids = [pack];
    assert!(only_decoded(&map(vec![decoded("0x80034130"), decoded("0x80034130#1"), Node::new("0x00034110", 0, 8, Fate::Kept)]), &ids));
    // A pack kept whole, or as a container with its children kept.
    assert!(!only_decoded(&map(vec![decoded("0x80034130"), Node::new("0x80034130#1", 0, 8, Fate::Kept)]), &ids));
    assert!(!only_decoded(&map(vec![Node::new("0x80034130", 0, 8, Fate::Container), Node::new("0x80034130/0x00034131", 0, 8, Fate::Kept)]), &ids));
    // The same ids in another file's map are not this file's.
    assert!(only_decoded(&map(vec![Node::new("0x80034130", 0, 8, Fate::Kept)]), &[crate::collision::GROUPS]));
}

/// The collision items of one region of the reference install (`NFSU2_ROOT`), graduated here into a scratch set with
/// the collision kind: the region's packs, barrier groups and prop volumes come back from the mounted set as the
/// original's chunks.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn graduated_collision_items_are_the_originals_chunks() {
    use crate::graduate::{GradOptions, graduate};
    use ob_formats::formats::{bundle, collision as oc};
    let Some(root) = std::env::var_os("NFSU2_ROOT").map(PathBuf::from) else { return };
    let s = Scratch::new("mount-collision-real");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    for p in ["TRACKS/L4RA.BUN", "TRACKS/STREAML4RA.BUN"] {
        let to = game.join(p);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, original(&root, p)).unwrap();
    }
    let Outcome::Done { dir: set, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let go = GradOptions {
        only_kinds: vec!["collision".to_string()],
        only_units: vec!["world-L4RA".to_string()],
        threads: 2,
        free_space: |_| Some(u64::MAX),
        ..GradOptions::default()
    };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);
    let _held = MOUNTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    ob_core::game_fs::mount(&root, std::sync::Arc::new(BaseSet::open(&set, None).unwrap()));
    let (mut packs, mut regions) = (0, 0);
    for region in ["L4RA"] {
        let stream = std::fs::read(root.join(format!("TRACKS/STREAM{region}.BUN"))).unwrap();
        let track = std::fs::read(root.join(format!("TRACKS/{region}.BUN"))).unwrap();
        let want: Vec<&[u8]> = bundle::chunks(&stream, 0).filter(|c| c.id == oc::COLLISION_PACK).map(|c| c.body).collect();
        let got = crate::collision::open_packs(&ob_core::game_fs::path(&root, &format!("TRACKS/STREAM{region}.BUN")));
        let Some(got) = got else { continue };
        let got = got.unwrap_or_else(|e| panic!("{region}: {e}"));
        assert_eq!(got.len(), want.len(), "{region}: every pack");
        assert!(got.iter().zip(&want).all(|(g, w)| &g[..] == *w), "{region}: the packs' bodies and their order");
        packs += got.len();
        regions += 1;
        let shared = crate::collision::open_shared(&ob_core::game_fs::path(&root, &format!("TRACKS/{region}.BUN")))
            .expect("the shared file of a graduated region")
            .unwrap();
        let groups = bundle::chunks(&track, 0).find(|c| c.id == oc::BARRIER_GROUPS).map(|c| c.body);
        assert_eq!(shared.groups.as_deref(), groups, "{region}: the barrier groups");
        let mut vols = Vec::new();
        bundle::walk(bundle::chunks(&track, 0), &mut |c| {
            if c.id == oc::COLLISION_VOLUMES {
                vols.extend(oc::parse_collision_volumes(c));
            }
        });
        let open = shared
            .volumes
            .as_deref()
            .map(|b| oc::parse_collision_volumes(bundle::Chunk { id: oc::COLLISION_VOLUMES, body: b, offset: 8 }))
            .unwrap_or_default();
        assert_eq!(format!("{open:?}"), format!("{vols:?}"), "{region}: the prop volumes the game's parser gives");
    }
    ob_core::game_fs::unmount();
    eprintln!("{packs} packs of {regions} regions read back from items");
    assert!(regions > 0, "the set holds collision items");
}

#[test]
fn scenery_items_count_only_when_the_kind_took_every_scenery_chunk() {
    use crate::residual::{Container, Fate, FileMap, Node};
    let map = |nodes: Vec<Node>| FileMap {
        original: "TRACKS/STREAML4RA.BUN".into(),
        original_size: 0,
        original_digest: crate::digest::Digest::Sha256([0; 32]),
        container: Container::Chunks,
        content_size: 0,
        content_digest: crate::digest::Digest::Xxh3_128([0; 16]),
        nodes,
    };
    let section = |at: &str, children: Fate| {
        vec![
            Node::new(at, 0, 8, Fate::Container),
            Node::new(format!("{at}/0x00034101"), 0, 8, Fate::Decoded),
            Node::new(format!("{at}/0x00034103"), 0, 8, Fate::Decoded),
            Node::new(format!("{at}/0x00034102"), 0, 8, children),
            Node::new(format!("{at}/0x00034104"), 0, 8, Fate::Kept),
        ]
    };
    let mut ok = section("0x80034100", Fate::Decoded);
    ok.extend(section("0x80034100#1", Fate::Decoded));
    ok.push(Node::new("0x80134000", 0, 8, Fate::Kept));
    assert!(world_open::scenery_whole(&map(ok.clone())));
    // A chunk of one section kept, a section kept whole, none at all.
    let mut bad = ok.clone();
    bad.extend(section("0x80034100#2", Fate::Kept));
    assert!(!world_open::scenery_whole(&map(bad)));
    let mut bad = ok;
    bad.push(Node::new("0x80034100#2", 0, 8, Fate::Kept));
    assert!(!world_open::scenery_whole(&map(bad)));
    assert!(!world_open::scenery_whole(&map(vec![Node::new("0x80134000", 0, 8, Fate::Kept)])));
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn graduated_camera_tracks_are_read_from_items_and_equal_the_originals() {
    use crate::graduate::{GradOptions, graduate};
    use ob_formats::formats::camera_data::{GENERIC_CAMERAS, ROUTE_CAMERAS, TYPED_CAMERAS};
    use ob_formats::formats::{bundle, camera_tracks::parse_camera_tracks};
    let Some(root) = std::env::var_os("NFSU2_ROOT").map(PathBuf::from) else { return };
    let s = Scratch::new("mount-cameras-real");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    let files = [
        ("TRACKS/L4RA.BUN", ROUTE_CAMERAS),
        ("GLOBAL/InGameCommon.bun", TYPED_CAMERAS),
        ("GLOBAL/InGameFreeRoam.bun", GENERIC_CAMERAS),
    ];
    for (p, _) in files {
        let to = game.join(p);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, original(&root, p)).unwrap();
    }
    let Outcome::Done { dir: set, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let go = GradOptions {
        only_kinds: vec!["camera-tracks".to_string()],
        only_units: vec!["world-L4RA".to_string(), "global".to_string()],
        threads: 2,
        free_space: |_| Some(u64::MAX),
        ..GradOptions::default()
    };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);
    let _held = MOUNTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    ob_core::game_fs::mount(&root, std::sync::Arc::new(BaseSet::open(&set, None).unwrap()));
    for (p, id) in files {
        let data = std::fs::read(root.join(p)).unwrap();
        let want: Vec<_> = bundle::chunks(&data, 0)
            .filter(|c| c.id == id)
            .flat_map(|c| parse_camera_tracks(c).unwrap())
            .collect();
        assert!(!want.is_empty(), "{p}");
        let open = crate::cameras::open_groups(&ob_core::game_fs::path(&root, p), id)
            .unwrap_or_else(|| panic!("{p}: the set holds no camera item"));
        assert_eq!(format!("{open:?}"), format!("{want:?}"), "{p}: the open read");
        let any = crate::cameras::groups(&root, p, id);
        assert_eq!(format!("{any:?}"), format!("{want:?}"), "{p}: the game's read");
        // A copy that replaced the file in the game folder wins: no item then.
        assert!(crate::cameras::open_groups(&ob_core::game_fs::path(&root, "GLOBAL/InGameRace.bun"), id).is_none());
    }
    ob_core::game_fs::unmount();
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn graduated_lighting_is_read_from_items_and_equals_the_originals() {
    use crate::graduate::{GradOptions, graduate};
    use ob_formats::formats::bundle;
    use ob_formats::formats::light_data::{FLARE_PACK, LIGHT_PACK};
    let Some(root) = std::env::var_os("NFSU2_ROOT").map(PathBuf::from) else { return };
    let s = Scratch::new("mount-lighting-real");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    let (track, stream) = ("TRACKS/L4RC.BUN", "TRACKS/STREAML4RC.BUN");
    for p in [track, stream] {
        let to = game.join(p);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, original(&root, p)).unwrap();
    }
    let Outcome::Done { dir: set, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let go = GradOptions {
        only_kinds: vec!["world-lighting".to_string()],
        only_units: vec!["world-L4RC".to_string()],
        threads: 2,
        free_space: |_| Some(u64::MAX),
        ..GradOptions::default()
    };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);
    let _held = MOUNTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    ob_core::game_fs::mount(&root, std::sync::Arc::new(BaseSet::open(&set, None).unwrap()));
    let (track_path, stream_path) = (ob_core::game_fs::path(&root, track), ob_core::game_fs::path(&root, stream));
    // The fog: the open maps equal the original's.
    let data = std::fs::read(root.join(track)).unwrap();
    let want = ob_formats::formats::parameter_map::parse_parameter_maps(&data).unwrap();
    let got = crate::lighting::parameter_maps(&track_path, &data).unwrap();
    assert!(!ob_core::game_fs::items_of(&track_path, crate::lighting::FOLDER).is_empty(), "the set holds the fog item");
    assert_eq!(want.len(), got.len());
    for (k, w) in &want {
        assert_eq!(format!("{w:?}"), format!("{:?}", got[k]), "map {k:08x}");
    }
    // The packs.
    let stream_bytes = std::fs::read(root.join(stream)).unwrap();
    assert_eq!(ob_core::game_fs::items_of(&stream_path, crate::lighting::FOLDER).len(), 2);
    let open = crate::lighting::OpenPacks::of(&stream_path, &stream_bytes);
    let (mut lights, mut flares) = (0, 0);
    for c in bundle::chunks(&stream_bytes, 0) {
        if c.id == LIGHT_PACK {
            let (a, b) = (open.light(c), ob_formats::formats::light_data::LightPack::parse(c));
            assert_eq!(format!("{a:?}"), format!("{b:?}"));
            lights += a.lights.len();
        } else if c.id == FLARE_PACK {
            let (a, b) = (open.flare(c), ob_formats::formats::light_data::FlarePack::parse(c));
            assert_eq!(format!("{a:?}"), format!("{b:?}"));
            flares += a.map_or(0, |p| p.flares.len());
        }
    }
    assert!(lights > 0 && flares > 0);
    // A file the game folder replaced is read from the folder: no item.
    assert!(ob_core::game_fs::items_of(&ob_core::game_fs::path(&root, "TRACKS/L4RA.BUN"), crate::lighting::FOLDER).is_empty());
    ob_core::game_fs::unmount();
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn graduated_props_and_world_animations_are_read_from_items_and_equal_the_originals() {
    use crate::graduate::{GradOptions, graduate};
    use crate::{smackables, world_anims};
    use ob_formats::formats::{bundle, smackable_data::OBJECT_INSTANCES};
    let Some(root) = std::env::var_os("NFSU2_ROOT").map(PathBuf::from) else { return };
    let s = Scratch::new("mount-smackables-real");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    let (track, stream) = ("TRACKS/L4RB.BUN", "TRACKS/STREAML4RB.BUN");
    for p in [track, stream] {
        let to = game.join(p);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, std::fs::read(root.join(p)).unwrap()).unwrap();
    }
    let Outcome::Done { dir: set, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let go = GradOptions {
        only_kinds: vec!["smackables".to_string(), "world-anims".to_string()],
        only_units: vec!["world-L4RB".to_string()],
        threads: 2,
        free_space: |_| Some(u64::MAX),
        ..GradOptions::default()
    };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);
    let (track_path, stream_path) = (root.join(track), root.join(stream));
    let (track_b, stream_b) = (std::fs::read(&track_path).unwrap(), std::fs::read(&stream_path).unwrap());
    // Everything the game reads of the two kinds, as text.
    let read = || {
        let open = smackables::OpenProps::of(&stream_path, &stream_b);
        let props: Vec<_> = bundle::chunks(&stream_b, 0).filter(|c| c.id == OBJECT_INSTANCES).map(|c| open.instances(c)).collect();
        let anims = world_anims::world_animations(&track_path, &track_b);
        assert_eq!((props.iter().map(Vec::len).sum::<usize>(), anims.instances.len(), anims.entities.len()), (63, 7, 35));
        assert!(!anims.animations.is_empty());
        let text = format!("{:?}\n{props:?}", smackables::track_props(&track_path, &track_b));
        (text, format!("{:?}\n{:?}", anims.entities, anims.instances))
    };
    let items = |p: &Path, folder: &str| ob_core::game_fs::items_of(p, folder).len();
    let _held = MOUNTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(items(&track_path, smackables::FOLDER), 0, "nothing is mounted: the original's bytes are read");
    let original = read();
    ob_core::game_fs::mount(&root, std::sync::Arc::new(BaseSet::open(&set, None).unwrap()));
    assert_eq!((items(&track_path, smackables::FOLDER), items(&stream_path, smackables::FOLDER)), (1, 1));
    assert_eq!((items(&track_path, world_anims::FOLDER), items(&stream_path, world_anims::FOLDER)), (1, 0));
    let open = read();
    ob_core::game_fs::unmount();
    assert!(original == open, "the items read as the original's chunks");
}

/// The menu files of the game, from a mounted set's open items and from the originals: the same packages, fonts and
/// textures file by file, with no original menu file read; a file replaced in the game folder is read from there.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn graduated_menus_are_read_from_items_and_equal_the_originals() {
    use crate::graduate::{GradOptions, graduate};
    use crate::ui;
    let Some(root) = std::env::var_os("NFSU2_ROOT").map(PathBuf::from) else { return };
    let s = Scratch::new("mount-ui-real");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    std::fs::remove_dir_all(game.join("Frontend")).unwrap();
    // GlobalB.lzc and GLOBALB.BUN are not among them: their chunks come with the cars kind (`ui::tests` has both).
    let files: Vec<String> = [
        "FRONTEND/FrontB.lzc",
        "GLOBAL/GLOBALA.BUN",
        "GLOBAL/InGameCommon.lzc",
        "GLOBAL/InGameRace.bun",
        "GLOBAL/InGameFreeRoam.bun",
        "GLOBAL/InGameDrag.bun",
        "GLOBAL/InGameDrift.bun",
        "GLOBAL/InGamePerformanceTuning.bun",
        "GLOBAL/HUD_CustomTextures_ALL.bin",
        "LANGUAGES/LanguageTextures.bin",
        "LANGUAGES/English.bin",
    ]
    .map(String::from)
    .to_vec();
    for p in files.iter().map(String::as_str).chain(["GLOBAL/InGameCommon.bun"]) {
        let to = game.join(p);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, original(&root, p)).unwrap();
    }
    let Outcome::Done { dir: set, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let go = GradOptions {
        only_kinds: ["ui", "textures", "textures-frontb"].map(String::from).to_vec(),
        only_units: ["frontend", "global", "text-english"].map(String::from).to_vec(),
        threads: 4,
        free_space: |_| Some(u64::MAX),
        ..GradOptions::default()
    };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);
    let read = || ui::load_files(&root, &files);
    let front = ob_core::game_fs::path(&root, "FRONTEND/FrontB.lzc");
    let splash = |h: u32| h == ob_formats::formats::hash::bin_hash("LS_SPLASH");
    let all = |what| ui::texts(&root, &files, what, None).unwrap();
    let _held = MOUNTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let original = read();
    let (texts, fonts) = (all(ui::What::Packages), all(ui::What::Fonts));
    let picture = ui::textures_where(&front, &splash).unwrap();
    assert_eq!(picture.len(), 1);
    let layer = std::sync::Arc::new(BaseSet::open(&set, None).unwrap());
    ob_core::game_fs::mount(&root, layer);
    for f in &files {
        let p = ob_core::game_fs::path(&root, f);
        assert!(!ob_core::game_fs::items_of(&p, ui::FOLDER).is_empty(), "{f} has no open items");
    }
    let open = read();
    let mut taken = std::collections::HashSet::new();
    let mut bytes = 0;
    for ((f, o), n) in files.iter().zip(&original).zip(&open) {
        let (o, n) = (o.as_ref().unwrap(), n.as_ref().unwrap());
        // A package an earlier file gave is not read again from the items.
        let first: Vec<_> = o.packages.iter().filter(|p| taken.insert(p.name.clone())).collect();
        assert!(first == n.packages.iter().collect::<Vec<_>>(), "{f}: packages");
        assert!(o.fonts == n.fonts, "{f}: fonts");
        assert_eq!(o.textures.iter().map(Vec::len).collect::<Vec<_>>(), n.textures.iter().map(Vec::len).collect::<Vec<_>>(), "{f}");
        for (a, b) in o.textures.iter().flatten().zip(n.textures.iter().flatten()) {
            let rest = |t: &ob_formats::formats::texture::Texture| {
                format!("{:?}", ob_formats::formats::texture::Texture { data: Vec::new().into(), ..t.clone() })
            };
            assert_eq!(rest(a), rest(b), "{f} {}", a.name);
            assert!(a.data[..] == b.data[..], "{f} {}", a.name);
            bytes += a.data.len();
        }
    }
    assert!(bytes > 4 << 20);
    assert_eq!(all(ui::What::Packages), texts);
    assert_eq!(all(ui::What::Fonts), fonts);
    let again = ui::textures_where(&front, &splash).unwrap();
    assert!(again.len() == 1 && again[0].data[..] == picture[0].data[..]);
    ob_core::game_fs::unmount();
    // Replaced in the game folder after the import: that file alone is read as it is.
    let mut changed = BaseSet::open(&set, None).unwrap();
    changed.mark_added_for_test("GLOBAL/INGAMERACE.BUN");
    ob_core::game_fs::mount(&root, std::sync::Arc::new(changed));
    assert!(ob_core::game_fs::items_of(&root.join("GLOBAL/InGameRace.bun"), ui::FOLDER).is_empty());
    assert!(!ob_core::game_fs::items_of(&root.join("GLOBAL/InGameDrag.bun"), ui::FOLDER).is_empty());
    ob_core::game_fs::unmount();
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn graduated_visibility_and_effects_are_read_from_items_and_equal_the_originals_in_every_region() {
    use crate::graduate::{GradOptions, graduate};
    use crate::{visibility, world_effects};
    use ob_formats::formats::bundle;
    let Some(root) = std::env::var_os("NFSU2_ROOT").map(PathBuf::from) else { return };
    let s = Scratch::new("mount-world-rest-real");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    let regions = ["L4RA", "L4RB", "L4RC", "L4RD", "L4RF", "L4RG", "L4RH", "L4RR"];
    let files = |r: &str| [format!("TRACKS/{r}.BUN"), format!("TRACKS/STREAM{r}.BUN")];
    for p in regions.iter().flat_map(|r| files(r)) {
        let to = game.join(&p);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(root.join(&p), &to).or_else(|_| std::fs::copy(root.join(&p), &to).map(|_| ())).unwrap();
    }
    let Outcome::Done { dir: set, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let go = GradOptions {
        only_kinds: vec!["world-visibility".to_string(), "world-effects".to_string()],
        only_units: regions.iter().map(|r| format!("world-{r}")).collect(),
        threads: 2,
        free_space: |_| Some(u64::MAX),
        ..GradOptions::default()
    };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);
    // Everything the game reads of the two kinds in region `r`, as text.
    let read = |r: &str| {
        let [track, stream] = files(r).map(|p| root.join(p));
        let (t, s) = (std::fs::read(&track).unwrap(), std::fs::read(&stream).unwrap());
        let open = world_effects::OpenEmitters::of(&stream, &s);
        let placed: Vec<_> = bundle::chunks(&s, 0).filter(|c| world_effects::is_emitter_pack(c.id)).map(|c| open.placed(c)).collect();
        let v = visibility::track_visibility(&track, &t).unwrap();
        assert!(!v.lists.is_empty() && v.detail_limit > 0);
        format!("{v:?}\n{:?}\n{:?}\n{placed:?}", world_effects::horizon_sources(&track, &t), world_effects::descriptions(&track, &t))
    };
    let items = |r: &str, folder: &str| files(r).map(|p| ob_core::game_fs::items_of(&root.join(p), folder).len());
    let _held = MOUNTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let original: Vec<String> = regions.iter().map(|r| read(r)).collect();
    ob_core::game_fs::mount(&root, std::sync::Arc::new(BaseSet::open(&set, None).unwrap()));
    for (r, original) in regions.iter().zip(original) {
        let emitters = usize::from(matches!(*r, "L4RA" | "L4RD"));
        assert_eq!((items(r, visibility::FOLDER), items(r, world_effects::FOLDER)), ([1, 0], [2, emitters]), "{r}");
        assert!(original == read(r), "{r}: the items read as the original's chunks");
    }
    ob_core::game_fs::unmount();
}

/// Every file of `dir` below `root` (recursive), as `/`-separated paths relative to `root`.
fn files_below(root: &Path, dir: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.join(dir)];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(r) = p.strip_prefix(root) {
                out.push(r.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn graduated_audio_and_movies_are_read_from_items_and_equal_the_originals() {
    use crate::graduate::{GradOptions, graduate};
    use std::io::{Read, Seek, SeekFrom};
    let Some(root) = std::env::var_os("NFSU2_ROOT").map(PathBuf::from) else { return };
    // A scratch folder the run owns; with OB_AUDIO_OUT set, the base set is made there (and kept) instead.
    let s = Scratch::new("mount-audio-real");
    let out = std::env::var_os("OB_AUDIO_OUT").map(PathBuf::from).unwrap_or_else(|| s.path().to_path_buf());
    let (game, base) = (out.join("game"), out.join("base"));
    make_tree(&game);
    let mut paths: Vec<String> = ["SOUND", "SDATA", "MOVIES"].iter().flat_map(|d| files_below(&root, d)).collect();
    paths.push("GLOBAL/GLOBALB.BUN".to_string());
    assert!(paths.len() > 40, "{} files", paths.len());
    for p in &paths {
        let to = game.join(p);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(root.join(p), &to).or_else(|_| std::fs::copy(root.join(p), &to).map(|_| ())).unwrap();
    }
    let Outcome::Done { dir: set, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let go = GradOptions {
        only_kinds: ["audio", "audio-streams", "movies", "movie-table"].map(String::from).to_vec(),
        threads: 2,
        free_space: |_| Some(u64::MAX),
        ..GradOptions::default()
    };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);
    let _held = MOUNTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    ob_core::game_fs::mount(&root, std::sync::Arc::new(BaseSet::open(&set, None).unwrap()));
    let (mut open_files, mut compared) = (0usize, 0u64);
    for p in &paths {
        if p == "SDATA/sdat.viv" {
            // The archive is read in pieces, in place: compare in blocks against the file itself.
            let mut a = ob_core::game_fs::open_reader(&root.join(p)).unwrap();
            let mut b = std::fs::File::open(root.join(p)).unwrap();
            assert!(matches!(a, ob_core::game_fs::FileReader::Pieces(_)), "sdat.viv is read in pieces");
            let len = b.seek(SeekFrom::End(0)).unwrap();
            assert_eq!(a.seek(SeekFrom::End(0)).unwrap(), len);
            let (mut x, mut y) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
            // Block by block from a start that is not aligned to any entry, then a seek back across the middle.
            for start in [0u64, 7, len / 2 + 3] {
                a.seek(SeekFrom::Start(start)).unwrap();
                b.seek(SeekFrom::Start(start)).unwrap();
                loop {
                    let n = b.read(&mut y).unwrap();
                    if n == 0 {
                        break;
                    }
                    a.read_exact(&mut x[..n]).unwrap();
                    assert!(x[..n] == y[..n], "sdat.viv differs in the block ending at {}", b.stream_position().unwrap());
                    compared += n as u64;
                    if start != 0 && compared > len * 2 {
                        break;
                    }
                }
            }
            open_files += 1;
            continue;
        }
        let want = std::fs::read(root.join(p)).unwrap();
        let got = ob_core::game_fs::read_file(&root.join(p)).unwrap();
        assert!(got == want, "{p}: {} bytes where the original has {}", got.len(), want.len());
        compared += want.len() as u64;
        open_files += 1;
    }
    assert_eq!(open_files, paths.len());
    assert!(compared > 100 << 20, "{compared} bytes compared");
    ob_core::game_fs::unmount();
}

/// A car's mesh items are made on the first lookup of its unit, not by the mount, and are the same items.
#[test]
fn mesh_items_are_made_per_unit_on_first_use() {
    use crate::graduate::{GradOptions, graduate};
    let Some(root) = std::env::var_os("NFSU2_ROOT").map(PathBuf::from) else { return };
    let s = Scratch::new("mount-mesh-lazy");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    let key = "CARS/240SX/GEOMETRY.BIN";
    let to = game.join(key);
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::write(to, original(&root, key)).unwrap();
    let Outcome::Done { dir: set, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let go = GradOptions {
        only_kinds: vec!["meshes".to_string()],
        only_units: vec!["cars-240SX".to_string()],
        threads: 2,
        free_space: |_| Some(u64::MAX),
        ..GradOptions::default()
    };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);
    let set = BaseSet::open(&set, None).unwrap();
    // A mounted read is the original's bytes, made into one mapping.
    assert_eq!(&set.get(key).expect("the file is in the set")[..], &original(&root, key)[..]);
    assert_eq!(set.mesh_units.len(), 1, "one unit holds mesh items");
    assert!(set.mesh_units.iter().all(|u| u.cell.get().is_none()), "the mount made no mesh items");
    let items = set.items_of(key, "meshes");
    assert!(!items.is_empty(), "the car's meshes are items");
    assert!(set.mesh_units[0].cell.get().is_some(), "the lookup made them");
    let again = set.items_of(key, "MESHES");
    assert_eq!(items.len(), again.len());
    for ((a, m), (b, n)) in items.iter().zip(&again) {
        assert_eq!(a, b);
        assert_eq!(&m[..], &n[..]);
        assert!(set.has_item(&format!("cars/240SX/meshes/GEOMETRY.BIN.{a}")), "has_item {a}");
    }
    eprintln!("{} mesh items of the 240SX, e.g. {}", items.len(), items[0].0);
    assert!(set.has_mesh_items(key));
    assert!(!set.has_mesh_items("CARS/350Z/GEOMETRY.BIN"));
}
