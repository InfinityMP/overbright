//! The solid lists that are not car files read the same from a mounted base set's glTF files as from the original
//! files (docs/modding/asset-format/meshes.md §8): the world's stream sections, a garage platform, the scenes'
//! characters and `InGameCommon.bun`'s GPS aid. Graduates a small base set from the installed game (one region, one
//! platform, one scene, the global files) in a scratch folder; ignored unless `NFSU2_ROOT` is set.

mod common;

use ob_asset_format::graduate::{GradOptions, graduate};
use ob_asset_format::import::{Options, Outcome, import};
use ob_assets::world::World;
use std::path::Path;

const FILES: [&str; 8] = [
    "LANGUAGES/English.bin",
    "TRACKS/L4RH.BUN",
    "TRACKS/STREAML4RH.BUN",
    "FRONTEND/PLATFORMS/Showroom.BIN",
    "NIS/Scene_EndingNis04_BundleB.bun",
    "GLOBAL/GLOBALB.BUN",
    "GLOBAL/GlobalB.lzc",
    "GLOBAL/InGameCommon.bun",
];

fn world_sig(w: &World) -> String {
    format!("{:?} {:?} {} {:?}", w.solids, w.placements, w.missing_solids, w.gps_aid)
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_lists_read_the_same_from_the_base_set() {
    let root = common::game_root();
    let s = ob_testkit::Scratch::new("open-lists-set");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    for f in FILES {
        let to = game.join(f);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(ob_core::game_fs::path(&root, f), &to).unwrap();
    }
    std::fs::write(game.join("SPEED2.EXE"), b"not really an executable").unwrap();
    let opts = Options { threads: 2, free_space: |_| Some(u64::MAX), ..Options::default() };
    let Outcome::Done { dir, .. } = import(&game, &base, &opts, &|_| {}).unwrap() else { panic!("import") };
    let go = GradOptions { threads: 2, free_space: |_| Some(u64::MAX), ..GradOptions::default() };
    let rep = graduate(&dir, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);

    // The original files.
    let root = Path::new(&root);
    let world = world_sig(&World::parse(root, "L4RH").unwrap());
    let platform = ob_sim::garage::Platform::load(root, "Showroom").unwrap();
    let platform = format!("{:?}", platform.world.solids);
    let scene_path = "NIS/Scene_EndingNis04_BundleB.bun";
    let bytes = std::fs::read(ob_core::game_fs::path(root, scene_path)).unwrap();
    let scene = format!("{:?}", ob_assets::character::SceneCharacters::parse(&bytes).unwrap().models);

    // The same through the base set.
    let layer = ob_asset_format::mount::BaseSet::open(&dir, None).unwrap();
    ob_core::game_fs::mount(root, std::sync::Arc::new(layer));
    let stream = ob_core::game_fs::path(root, "TRACKS/STREAML4RH.BUN");
    let lists = ob_asset_format::meshes::open_numbered(&stream).expect("the set holds the stream's lists");
    assert_eq!(lists.len(), 8);
    assert!(
        ob_core::game_fs::sparse(&stream, &[0x8013_4010]).is_some(),
        "the stream file can be read without the solid runs"
    );
    assert_eq!(world_sig(&World::parse(root, "L4RH").unwrap()), world, "the world");
    let again = ob_sim::garage::Platform::load(root, "Showroom").unwrap();
    assert_eq!(format!("{:?}", again.world.solids), platform, "the platform");
    let at = ob_core::game_fs::path(root, scene_path);
    assert!(ob_asset_format::meshes::open_numbered(&at).is_some(), "the set holds the scene's lists");
    let set = ob_assets::character::SceneCharacters::parse_at(Some(&at), &bytes).unwrap();
    assert_eq!(format!("{:?}", set.models), scene, "the scene's characters");
    assert!(!set.models.is_empty());
    ob_core::game_fs::unmount();
}
