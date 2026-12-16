use super::*;
use crate::cars::CARS;
use crate::graduate::{GradOptions, graduate};
use crate::import::tests::{make_tree, opts};
use crate::import::{Outcome, import, verify_with};
use crate::mount::BaseSet;
use crate::textures::{TEXTURES, TEXTURES_GLOBALB};
use crate::world::WORLD;
use ob_core::game_fs::Layer;

mod testkit {
    ob_testkit::bind!();
}

/// Copies the named game files, graduates them with every kind that shares them, and checks the set verifies
/// (Eq1 and Eq2) and that each file comes back byte for byte. Returns the list items per unit.
fn graduate_real(files: &[&str], units: &[&str]) -> Vec<String> {
    let root = testkit::game_root();
    let s = ob_testkit::Scratch::new("mesh-lists-real");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    // The fake install's placeholder track files are not real regions.
    for f in ["TRACKS/L4RA.BUN", "TRACKS/STREAML4RA.BUN"] {
        std::fs::remove_file(game.join(f)).unwrap();
    }
    let mut originals = Vec::new();
    for f in files {
        let bytes = std::fs::read(ob_core::game_fs::path(&root, f)).unwrap();
        let to = game.join(f);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(&to, &bytes).unwrap();
        originals.push((f.to_string(), bytes));
    }
    let Outcome::Done { dir, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let kinds: Vec<&'static dyn Kind> =
        vec![&MESH_LISTS, &MESH_LISTS_GLOBALB, &WORLD, &CARS, &TEXTURES, &TEXTURES_GLOBALB];
    let go = GradOptions { kinds: kinds.clone(), threads: 2, free_space: |_| Some(u64::MAX), ..GradOptions::default() };
    let rep = graduate(&dir, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);
    for u in units {
        assert!(rep.graduated.iter().any(|g| g == u), "{u} not graduated: {:?}", rep.graduated);
    }
    assert!(verify_with(&dir, 2, &kinds, &|_| {}).unwrap().is_empty());
    let m = BaseSet::open_with(&dir, None, &kinds).unwrap();
    for (p, bytes) in &originals {
        assert_eq!(&*m.get(&p.to_ascii_uppercase()).unwrap(), &bytes[..], "{p} rebuilds");
    }
    let mut names = Vec::new();
    for u in units {
        let b = crate::graduate::open_unit(&dir, u).unwrap();
        names.extend(
            b.entries().iter().map(|e| e.path.clone()).filter(|p| p.starts_with("meshes/") && p.ends_with(".gltf")),
        );
    }
    names
}

#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn the_platform_lists_graduate_and_rebuild() {
    let names = graduate_real(&["FRONTEND/PLATFORMS/Showroom.BIN", "FRONTEND/PLATFORMS/CarLot01.BIN"], &["frontend"]);
    eprintln!("{names:?}");
    assert!(!names.is_empty());
}

#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn the_scene_lists_graduate_and_rebuild() {
    let names = graduate_real(&["NIS/Scene_EndingNis04_BundleB.bun", "NIS/Scene_IntroNis20_BundleB.bun"], &["scenes"]);
    eprintln!("{names:?}");
    assert!(!names.is_empty());
}

#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn the_global_lists_graduate_and_rebuild() {
    let names = graduate_real(&["GLOBAL/GLOBALB.BUN", "GLOBAL/GlobalB.lzc", "GLOBAL/InGameCommon.bun"], &["global"]);
    eprintln!("{names:?}");
    assert!(names.iter().any(|n| n.contains("InGameCommon")));
}

#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn a_region_stream_lists_graduate_and_rebuild() {
    let names = graduate_real(&["TRACKS/L4RH.BUN", "TRACKS/STREAML4RH.BUN"], &["world-L4RH"]);
    eprintln!("{} lists", names.len());
    assert!(!names.is_empty());
}

/// Every list of the stream files sits at the top level of its file and is taken whole.
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn every_stream_list_is_top_level_and_taken_whole() {
    let root = testkit::game_root();
    let mut files = Vec::new();
    for e in ob_core::dir_order::read_dir(ob_core::game_fs::path(&root, "TRACKS")).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.to_ascii_uppercase().starts_with("STREAM") && n.to_ascii_uppercase().ends_with(".BUN") {
            files.push(e.path());
        }
    }
    files.sort();
    assert!(files.len() >= 8);
    let (mut lists, mut whole, mut solids, mut r_with) = (0, 0, 0, 0);
    for f in &files {
        let bytes = std::fs::read(f).unwrap();
        let top = chunk_iter(&bytes, 0).filter(|c| c.id == LIST).count();
        let mut deep = 0;
        walk(chunk_iter(&bytes, 0), &mut |c| deep += (c.id == LIST) as usize);
        assert_eq!(top, deep, "{}: every list is at the top level", f.display());
        let mut n = 0;
        let found: Vec<(usize, u64, Vec<u8>)> = chunk_iter(&bytes, 0)
            .filter(|c| c.id == LIST)
            .map(|c| {
                n += 1;
                (n - 1, c.offset as u64 - 8, c.body.to_vec())
            })
            .collect();
        use rayon::prelude::*;
        let r: Vec<(bool, usize)> = found
            .par_iter()
            .map(|(k, off, body)| {
                let ok = full_run("TRACKS/S.BUN", *k, *off, body).is_some();
                (ok, solid_count(body))
            })
            .collect();
        lists += r.len();
        whole += r.iter().filter(|x| x.0).count();
        solids += r.iter().map(|x| x.1).sum::<usize>();
        r_with += r.iter().filter(|x| x.1 > 0).count();
        eprintln!("{}: {} lists, {} whole", f.display(), r.len(), r.iter().filter(|x| x.0).count());
    }
    eprintln!("{lists} lists, {whole} taken whole, {solids} solids");
    assert!(lists >= 2_000, "the reference install has about 2,700");
    let with = r_with;
    eprintln!("{with} lists hold solids");
    assert_eq!(whole, with, "every list with solids is taken (an empty list has no items)");
}
