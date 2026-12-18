//! The texts and the animation data read the same from a mounted base set's open files as from the original files
//! (docs/modding/asset-format/text.md, animation.md): every language's strings, credits and save texts, a region's world
//! animations, a car's part animations, every in-engine scene with its event track, and the table of race scenes.
//! Graduates a base set of those files in a scratch folder.

mod common;

use ob_asset_format::graduate::{GradOptions, graduate};
use ob_asset_format::import::{Options, Outcome, import};
use ob_assets::mod_packs::anims::{SceneFiles, part_animations, scene_table};
use ob_assets::mod_packs::text_files;
use std::path::Path;

const KINDS: [&str; 8] =
    ["strings", "text-files", "world-anims", "anim-banks", "anim-parts", "anim-globalb", "scenes", "scene-table"];

fn names(root: &Path, dir: &str) -> Vec<String> {
    let rd = std::fs::read_dir(ob_core::game_fs::path(root, dir)).unwrap();
    let mut v: Vec<String> = rd.flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

/// What the game has of the files, as (what, text), through its own readers.
fn read_all(root: &Path, files: &[String]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for f in files {
        let name = f.rsplit('/').next().unwrap();
        if f.starts_with("LANGUAGES/") && !name.starts_with("agree") {
            let s = ob_assets::frontend::feng::strings::Strings::load(root, f).unwrap();
            let mut v: Vec<_> = s.map.into_iter().collect();
            v.sort();
            out.push((f.clone(), format!("{v:?}")));
        } else if f.starts_with("CREDITS/") {
            out.push((f.clone(), format!("{:?}", text_files::credits(root, f))));
        } else if f.starts_with("memcard/") {
            out.push((f.clone(), format!("{:?}", text_files::memcard(root, f))));
        } else if f.starts_with("SUBTITLES/") {
            out.push((f.clone(), format!("{:?}", ob_asset_format::text_files::cue_count(&ob_core::game_fs::path(root, f)))));
        } else if let Some(scene) = name.strip_prefix("Scene_").and_then(|n| n.strip_suffix("_BundleB.bun")) {
            let s = SceneFiles::open(root, scene).unwrap();
            let (channels, people) = (s.channels(&|_| true), s.characters());
            assert!(!channels.is_empty() && s.header().is_some(), "{scene}");
            let what = format!("{:?} {people:?} {channels:?} {:?}", s.header(), s.skeletons().unwrap());
            out.push((f.clone(), what));
            // The events through the readers of the game, whose input is the lines.
            let t = s.track();
            let events = format!(
                "{:?} {:?} {:?} {:?} {:?}",
                ob_sim::shop_scene::parse_door_events(&t),
                ob_sim::shop_scene::wheels::parse(&t),
                ob_sim::shop_scene::audio::parse(&t),
                ob_sim::shop_scene::effects::parse(&t),
                ob_sim::screen_flash::parse(&t)
            );
            out.push((format!("{f} events"), events));
        } else if let Some(car) = f.strip_prefix("CARS/").and_then(|n| n.split('/').next()) {
            let p = part_animations(root, car).unwrap();
            let mut v: Vec<_> = p.animations.iter().map(|(k, a)| format!("{k} {a:?}")).collect();
            v.sort();
            out.push((f.clone(), format!("{v:?} {:?}", p.pivots)));
        } else if f.starts_with("TRACKS/") {
            let path = ob_core::game_fs::path(root, f);
            let bytes = ob_core::game_fs::read(root, f).unwrap();
            let w = ob_asset_format::world_anims::world_animations(&path, &bytes);
            let mut v: Vec<_> = w.animations.iter().map(|(k, a)| format!("{k:08X} {a:?}")).collect();
            v.sort();
            assert!(!v.is_empty());
            out.push((f.clone(), format!("{v:?} {:?} {:?}", w.entities, w.instances)));
        }
    }
    out.push(("the scene table".into(), format!("{:?}", scene_table(root).unwrap())));
    let t = ob_sim::shop_scene::IntroTable::load(root).unwrap();
    out.push(("the race scenes".into(), format!("{t:?}")));
    out
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn texts_and_animations_read_the_same_from_the_base_set() {
    let root = common::game_root();
    let root = Path::new(&root);
    let s = ob_testkit::Scratch::new("open-text-anim-set");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    let mut files: Vec<String> = ["TRACKS/L4RA.BUN", "TRACKS/L4RB.BUN", "CARS/240SX/PARTS_ANIMATIONS.bin"].map(String::from).into();
    for dir in ["LANGUAGES", "CREDITS", "memcard", "SUBTITLES", "NIS"] {
        files.extend(names(root, dir).into_iter().filter(|n| n != "LanguageTextures.bin").map(|n| format!("{dir}/{n}")));
    }
    // The stream files come with their regions: kinds of the same units read the two together.
    let beside = [
        "TRACKS/STREAML4RA.BUN",
        "TRACKS/STREAML4RB.BUN",
        "GLOBAL/GLOBALB.BUN",
        "GLOBAL/GlobalB.lzc",
        "GLOBAL/InGameCommon.bun",
    ];
    for f in files.iter().map(String::as_str).chain(beside) {
        let to = game.join(f);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(ob_core::game_fs::path(root, f), &to).unwrap();
    }
    std::fs::write(game.join("SPEED2.EXE"), b"not really an executable").unwrap();
    let opts = Options { threads: 4, free_space: |_| Some(u64::MAX), ..Options::default() };
    let Outcome::Done { dir, .. } = import(&game, &base, &opts, &|_| {}).unwrap() else { panic!("import") };
    let go = GradOptions {
        only_kinds: KINDS.map(String::from).to_vec(),
        threads: 4,
        free_space: |_| Some(u64::MAX),
        ..GradOptions::default()
    };
    let rep = graduate(&dir, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "failed: {:?}", rep.failed);

    let original = read_all(root, &files);
    let layer = ob_asset_format::mount::BaseSet::open(&dir, None).unwrap();
    ob_core::game_fs::mount(root, std::sync::Arc::new(layer));
    let open = read_all(root, &files);
    // Every file has its open form mounted: nothing above fell back to the original's bytes.
    let mut closed = Vec::new();
    for f in &files {
        let p = ob_core::game_fs::path(root, f);
        let folders = ["text-files", ob_asset_format::anim::FOLDER, ob_asset_format::anim::SCENE_FOLDER, "strings"];
        if folders.iter().all(|d| ob_core::game_fs::items_of(&p, d).is_empty()) {
            closed.push(f.clone());
        }
    }
    ob_core::game_fs::unmount();
    assert_eq!(original.len(), open.len());
    for (a, b) in original.iter().zip(&open) {
        assert!(a == b, "{} differs", a.0);
    }
    eprintln!("{} results equal; without open items: {closed:?}", open.len());
    assert!(closed.is_empty(), "{closed:?}");
}
