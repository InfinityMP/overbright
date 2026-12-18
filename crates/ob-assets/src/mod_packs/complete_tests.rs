//! A mod folder with one file in every place the game or Studio reads a pack's files from: its export carries each
//! file, and an installed pack unpacks each, so the installed pack reads what the folder did.

use glam::{Mat3, Vec3};
use ob_asset_format::bundle::{self, Bundle};
use ob_asset_format::engine_sounds as es;
use ob_map::tools::map::format::{MapMod, PropEdit, PropRef};
use ob_map::tools::map::share;

use super::*;

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-modpacks-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put(dir: &Path, rel: &str, bytes: &[u8]) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

/// A font chunk body that reads: name, texture name, `FNTF` header and one glyph.
fn font(name: &str) -> Vec<u8> {
    let mut b = vec![0u8; 0x200 + 0x50 + 16 + 8];
    b[..name.len()].copy_from_slice(name.as_bytes());
    b[0x100..0x100 + name.len()].copy_from_slice(name.as_bytes());
    let h = 0x200;
    b[h..h + 4].copy_from_slice(b"FNTF");
    b[h + 0x0A..h + 0x0C].copy_from_slice(&1u16.to_le_bytes());
    b[h + 0x14..h + 0x18].copy_from_slice(&0x50u32.to_le_bytes());
    b[h + 0x18..h + 0x1C].copy_from_slice(&0x60u32.to_le_bytes());
    b[h + 0x24..h + 0x28].copy_from_slice(&20i32.to_le_bytes());
    b[h + 0x40..h + 0x44].copy_from_slice(&(1.0f32 / 256.0).to_le_bytes());
    b[h + 0x44..h + 0x48].copy_from_slice(&(1.0f32 / 256.0).to_le_bytes());
    let g = h + 0x50;
    b[g..g + 2].copy_from_slice(&65u16.to_le_bytes());
    b[g + 2] = 8;
    b[g + 3] = 12;
    b[g + 14..g + 16].copy_from_slice(&5i16.to_le_bytes());
    b
}

fn gin(frames: u32) -> Vec<u8> {
    let mut d = b"Gnsu20\0\0".to_vec();
    for v in [1000.0f32.to_bits(), 7000.0f32.to_bits(), 2, 3, frames, 22050] {
        d.extend_from_slice(&v.to_le_bytes());
    }
    for p in [0, frames / 2, frames - 1] {
        d.extend_from_slice(&p.to_le_bytes());
    }
    for c in [0, frames / 3, 2 * frames / 3, frames] {
        d.extend_from_slice(&c.to_le_bytes());
    }
    d.resize(d.len() + (frames as usize).div_ceil(32) * 19, 0);
    d
}

/// Every mod folder path the game or Studio reads, as the mod folder holds it: (path in the folder, path in the pack).
/// The two differ only where the pack keeps a map mod's data as kind files (`textures/<world|car>/<HASH>.png`).
fn fixture(dir: &Path) -> Vec<(String, String)> {
    let mut paths: Vec<(String, String)> = Vec::new();
    let mut add = |dir: &Path, rel: &str, pack: &str, bytes: &[u8]| {
        put(dir, rel, bytes);
        paths.push((rel.to_string(), pack.to_string()));
    };
    // textures/<world|car>/ (the texture stack's mod layer)
    add(dir, "textures/world/12345678.png", "world/_any/textures/images/0x12345678.png", b"world png");
    add(dir, "textures/car/0000ABCD.png", "cars/_any/textures/images/0x0000ABCD.png", b"car png");
    // cars/: added cars with their unit, add-on parts
    add(dir, "cars/added.toml", "cars/added.toml", b"[[added]]\nname = \"OBCAR\"\ncopy_of = \"PEUGOT\"\n");
    add(dir, "cars/OBCAR/GEOMETRY.BIN", "cars/OBCAR/GEOMETRY.BIN", b"geometry");
    let parts = "[[part]]\ncar = \"PEUGOT\"\nslot = 9\nname = \"OB HOOD\"\ncopy_of = \"0x1A2B3C4D\"\nlevel = 1\n";
    add(dir, "cars/parts.toml", "cars/parts.toml", parts.as_bytes());
    // records/ and tables/: the values the game applies
    let overlay = "schema = \"ob.record-overlay/1.0\"\nkind = \"event\"\n\n[[set]]\nrecord = \"S2_CIRCUIT_3\"\nfield = \"purse\"\nvalue = 450\nguard = 300\n";
    add(dir, "records/event.toml", "records/event.toml", overlay.as_bytes());
    let table = format!("schema = \"{}\"\ntable = \"ai_lock\"\n[[set]]\nat = [0]\nvalue = 1.0\n", ob_asset_format::engine_tables::SCHEMA);
    add(dir, "tables/ai_lock.toml", "tables/ai_lock.toml", table.as_bytes());
    // audio/: engine recordings and their assignment
    let g = gin(640);
    let r = es::recording_from_gin("OBTEST_V8", es::Op::Add, "OBTEST_V8.gin", &g).unwrap();
    add(dir, "audio/engine/recordings/OBTEST_V8.gin", "audio/engine/recordings/OBTEST_V8.gin", &g);
    add(dir, "audio/engine/recordings/OBTEST_V8.toml", "audio/engine/recordings/OBTEST_V8.toml", es::render_recording(&r).as_bytes());
    let a = es::AssignmentFile {
        cars: vec![es::Assignment { car: "350Z".into(), levels: vec![0], accel: "OBTEST_V8".into(), decel: None }],
    };
    add(dir, es::ASSIGNMENT_FILE, es::ASSIGNMENT_FILE, es::render_assignment(&a).as_bytes());
    // text/<language>/: strings, the language's name, its fonts
    let strings = format!("schema = \"{}\"\n\n[[string]]\nlabel = \"A\"\ntext = \"Haube\"\n", ob_asset_format::strings::SCHEMA);
    add(dir, "text/german/strings.toml", "text/german/strings.toml", strings.as_bytes());
    add(dir, "text/german/language.toml", "text/german/language.toml", ob_asset_format::strings::render_language("Deutsch").as_bytes());
    add(dir, "text/german/fonts/DEUFONT.bin", "text/german/fonts/DEUFONT.bin", &font("DEUFONT"));
    // frontend/ and global/: UI art, the shared fonts, the HUD layout
    add(dir, "frontend/textures/images/HUD_X.png", "frontend/textures/images/HUD_X.png", b"ui png");
    add(dir, "global/textures/images/ui/0x0000ABCD.png", "global/textures/images/ui/0x0000ABCD.png", b"hud png");
    add(dir, "global/textures/images/world/00000ABC.png", "global/textures/images/world/00000ABC.png", b"converted png");
    add(dir, "frontend/ui/fonts/TESTFONT.bin", "frontend/ui/fonts/TESTFONT.bin", &font("TESTFONT"));
    add(dir, "frontend/ui/fonts/OPENFONT.toml", "frontend/ui/fonts/OPENFONT.toml", b"schema = \"ob.font/1.0\"\nname = \"OPENFONT\"\n");
    let package = b"schema = \"ob.fe-package/1.1\"\nname = \"UI_Main.fng\"\n[[object]]\nid = 1\ndisabled = true\n";
    add(dir, "frontend/ui/packages/UI_Main.toml", "frontend/ui/packages/UI_Main.toml", package);
    let hud = crate::hud_layout::HudLayout::default().write();
    add(dir, crate::hud_layout::FILE, crate::hud_layout::FILE, hud.as_bytes());
    // Animation: channels of the world, a car and a scene, the scene's own files, the table of race scenes
    let bank = "schema = \"ob.anim-banks/1.0\"\n[[object]]\nkind = \"bank\"\nencoding = \"keys\"\n";
    for d in ["world/L4RA/anim", "cars/PEUGOT/anim", "scenes/ShopEnter1/anim"] {
        add(dir, &format!("{d}/mine.banks.toml"), &format!("{d}/mine.banks.toml"), bank.as_bytes());
        add(dir, &format!("{d}/mine.keys.bin"), &format!("{d}/mine.keys.bin"), &[0; 8]);
    }
    for (f, t) in [
        ("cars/PEUGOT/anim/mine.pivots.toml", "ob.part-pivots/1.0"),
        ("scenes/ShopEnter1/scene.toml", "ob.scene/1.0"),
        ("scenes/ShopEnter1/events.toml", "ob.scene-events/1.0"),
        ("global/anim/mine.scene-table.toml", "ob.scene-table/1.0"),
    ] {
        add(dir, f, f, format!("schema = \"{t}\"\n").as_bytes());
    }
    // text/<language>/: the credits and the save texts
    let credits = "schema = \"ob.credits/1.0\"\nlines = [\"ME\"]\n";
    add(dir, "text/english/credits/UK_ENGLISH.toml", "text/english/credits/UK_ENGLISH.toml", credits.as_bytes());
    let memcard = "schema = \"ob.memcard-text/1.0\"\nlocale = \"ENGLISH\"\n[[text]]\ntext = \"Yes\"\n";
    add(dir, "text/english/memcard.toml", "text/english/memcard.toml", memcard.as_bytes());
    // builds/: car builds
    let build = "format = \"overbright-car-build\"\nversion = 1\nname = \"Mine\"\ncar = \"OBCAR\"\npack = \"other-pack\"\n\n[parts]\n";
    add(dir, "builds/mine.toml", "builds/mine.toml", build.as_bytes());
    paths
}

/// What a mod folder holds that no game or pack reader looks at (history and tool state); every other file of the
/// folder must be in [`fixture`].
fn not_read(rel: &str) -> bool {
    rel == store::FILE || rel == share::LOOKS || rel == "models.toml" || rel == "credits.toml" || rel.starts_with("work/")
}

#[test]
fn an_export_carries_every_file_the_game_reads_and_an_install_unpacks_it() {
    let _serial = test_lock();
    let home = scratch("complete-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("complete-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let maps = scratch("complete-maps");
    let target = PropRef { region: "L4RA".into(), section: 1407, solid: "XO_CONE_01".into(), at: Vec3::new(10.0, 20.0, 3.0), nth: 0 };
    let map = MapMod {
        name: "Complete".into(),
        props: vec![PropEdit::Move { target, position: Vec3::new(1.0, 0.0, 0.0), rotation: Mat3::IDENTITY }],
        ..Default::default()
    };
    store::save(&maps, "complete", &map).unwrap();
    let dir = maps.join("complete");
    let paths = fixture(&dir);

    // The fixture covers every file the share list finds, bar the ones nothing reads.
    for f in share::files(&dir).unwrap() {
        assert!(paths.iter().any(|p| p.0 == f.path) || not_read(&f.path), "{} is in no read path of the table", f.path);
    }

    let out = scratch("complete-out");
    let o = ExportOpts { version: semver::Version::new(1, 0, 0), licence: None, derived_ok: true, build: "test".into() };
    let e = export_map_mod(&maps, "complete", &out, None, &o).unwrap();
    let b = Bundle::open(&e.to, bundle::Kind::PackFile).unwrap();
    b.verify().unwrap();
    for (rel, pack) in &paths {
        let entry = b.get(pack).unwrap_or_else(|| panic!("the export dropped {rel} (as {pack})"));
        assert_eq!(&*b.read(entry).unwrap(), std::fs::read(dir.join(rel)).unwrap(), "{pack} is the folder's file");
    }
    assert!(b.get("world/L4RA/placements.toml").is_some(), "the map data travels as kind files");
    let manifest = String::from_utf8(b.read(b.get("pack.toml").unwrap()).unwrap().into_owned()).unwrap();
    for c in ["world", "textures", "ui", "audio", "cars", "career", "text", "tables"] {
        assert!(manifest.contains(&format!("\"{c}\"")), "contents name {c}: {manifest}");
    }

    // Install, switch on, mount: every file is in the folder the game reads from.
    assert_eq!(modpack::import(&mods_dir(), &e.to, &engine()).unwrap(), "complete");
    modpack::set_enabled(&mods_dir(), "complete", true).unwrap();
    assert_eq!(mount(&[]).mods.len(), 1);
    let root = root_of("complete").unwrap();
    for (rel, pack) in &paths {
        assert_eq!(std::fs::read(root.join(pack)).unwrap(), std::fs::read(dir.join(rel)).unwrap(), "{pack} is unpacked");
    }
    assert!(crate::engine_sounds::recording("OBTEST_V8").is_some(), "the unpacked engine recording is in use");

    // A file the pack holds that no reader looks at is not unpacked, and the writer refuses one.
    assert!(!is_unpacked("notes/readme.txt") && !is_unpacked("pack.toml"));
    modpack::set_enabled(&mods_dir(), "complete", false).unwrap();
    let _ = std::fs::remove_file(mods_dir().join(modpack::ORDER_FILE));
    mount(&[]);
    for d in [home, cache, maps, out] {
        let _ = std::fs::remove_dir_all(d);
    }
}
