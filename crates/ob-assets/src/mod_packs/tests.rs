//! Mod packs in the game: export, import, mounting in the player's order, clashes, refusal for another base, and the
//! native default (nothing switched on: nothing mounted).

use glam::{Mat3, Vec3};
use ob_asset_format::modpack::{self, BaseId};

use super::*;
use super::content::read_race;
use crate::tools::map::{PropLook, TextureSwap};
use ob_map::tools::map::format::{MapMod, PropEdit, PropRef};

/// The mounted base, the mounted packs and the cache folder are process-wide: the tests that set them take turns.
fn serial() -> TestLock {
    test_lock()
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-modpacks-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn target() -> PropRef {
    PropRef { region: "L4RA".into(), section: 1407, solid: "XO_CONE_01".into(), at: Vec3::new(10.0, 20.0, 3.0), nth: 0 }
}

fn mov(name: &str, x: f32) -> MapMod {
    MapMod {
        name: name.into(),
        props: vec![PropEdit::Move { target: target(), position: Vec3::new(x, 0.0, 0.0), rotation: Mat3::IDENTITY }],
        ..Default::default()
    }
}

fn opts() -> ExportOpts<'static> {
    ExportOpts { version: semver::Version::new(1, 0, 0), licence: None, derived_ok: false, build: "test".into() }
}

fn make(maps: &Path, folder: &str, m: &MapMod, texture: bool) {
    store::save(maps, folder, m).unwrap();
    if texture {
        let t = maps.join(folder).join("textures/world");
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("12345678.png"), b"png").unwrap();
    }
}

#[test]
fn a_map_mod_becomes_a_pack_the_game_mounts() {
    let _serial = serial();
    let home = scratch("home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let maps = scratch("maps");
    make(&maps, "docks", &mov("Docks", 1.0), true);
    make(&maps, "cones", &mov("Cones", 2.0), false);
    let out = scratch("out");
    let base = BaseId { id: "nfsu2-pc12-eu".into(), identity: "sha256:aa".into() };
    // A texture with no texture list entry may start from the original's pixels: the author must say yes.
    assert!(export_map_mod(&maps, "docks", &out, Some(&base), &opts()).unwrap_err().contains("original game"));
    let yes = || ExportOpts { derived_ok: true, ..opts() };
    let e = export_map_mod(&maps, "docks", &out, Some(&base), &yes()).unwrap();
    assert_eq!(e.to, out.join("docks-1.0.0.obpk"));
    assert_eq!(
        std::fs::read(&e.to).unwrap(),
        std::fs::read(export_map_mod(&maps, "docks", &out, Some(&base), &yes()).unwrap().to).unwrap(),
        "the same export is the same bytes"
    );
    export_map_mod(&maps, "cones", &out, None, &opts()).unwrap();

    // Native default: no order.txt, nothing mounted, and no folder made.
    assert!(mount(&[]).mods.is_empty());
    assert!(!mods_dir().exists());

    // Import: new packs are off.
    assert_eq!(modpack::import(&mods_dir(), &out.join("docks-1.0.0.obpk"), &engine()).unwrap(), "docks");
    assert_eq!(modpack::import(&mods_dir(), &out.join("cones-1.0.0.obpk"), &engine()).unwrap(), "cones");
    assert!(mount(&[]).mods.is_empty(), "imported, not switched on");

    // The docks pack was made for a base set that is not in use here: refused with its words.
    modpack::set_enabled(&mods_dir(), "docks", true).unwrap();
    modpack::set_enabled(&mods_dir(), "cones", true).unwrap();
    let names = |m: Mounted| m.mods.into_iter().map(|x| x.0).collect::<Vec<_>>();
    assert_eq!(names(mount(&[])), ["cones"]);
    let plan = modpack::plan(&mods_dir(), None, &engine());
    assert!(plan.refused[0].1.contains("nfsu2-pc12-eu"), "{:?}", plan.refused);
    set_base(Some(base.clone()));
    // docks is first in order.txt = strongest: it comes last in the weakest-first list.
    assert_eq!(names(mount(&[])), ["cones", "docks"]);
    let dirs = texture_dirs(false);
    assert_eq!(dirs.len(), 1, "{dirs:?}");
    assert!(dirs[0].join("0x12345678.png").is_file(), "its textures come along, as image-only entries");
    assert!(texture_dirs(true).is_empty());
    assert!(root_of("docks").unwrap().join("world/_any/textures/images/0x12345678.png").is_file());
    // Both moved the same prop: the stronger one (docks) wins, and the clash says so.
    let all = mount(&[]).mods;
    let c = clashes(&all);
    assert!(
        c.iter().any(|c| c.weaker == "cones" && c.stronger == "docks" && c.field.as_deref() == Some("position")),
        "{c:?}"
    );
    // A plain map mod with the same name keeps its folder.
    assert_eq!(names(mount(&["docks".to_string()])), ["cones"]);
    modpack::move_pack(&mods_dir(), "cones", -1).unwrap();
    assert_eq!(names(mount(&[])), ["docks", "cones"]);
    modpack::set_enabled(&mods_dir(), "docks", false).unwrap();
    modpack::set_enabled(&mods_dir(), "cones", false).unwrap();
    assert!(mount(&[]).mods.is_empty(), "all off: native again");
    set_base(None);
    for d in [home, cache, maps, out] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn derived_textures_need_a_yes_and_keep_the_pack_local() {
    let _serial = serial();
    let _c = ob_core::cache::override_dir(scratch("derived_-cache"));
    let maps = scratch("derived");
    make(&maps, "m", &mov("M", 1.0), false);
    let out = scratch("derived-out");
    let e = export_map_mod(&maps, "m", &out, None, &ExportOpts { licence: Some("CC-BY-4.0"), ..opts() }).unwrap();
    let b = ob_asset_format::bundle::Bundle::open(&e.to, ob_asset_format::bundle::Kind::PackFile).unwrap();
    b.verify().unwrap();
    let first = b.entries().iter().min_by_key(|e| e.data_offset).unwrap();
    assert_eq!(first.path, "pack.toml", "the manifest comes first");
    let text = String::from_utf8(b.read(b.get("pack.toml").unwrap()).unwrap().into_owned()).unwrap();
    assert!(text.contains("share = \"public\"") && text.contains("licence = \"CC-BY-4.0\""), "{text}");
    assert!(export_map_mod(&maps, "Bad Name", &out, None, &opts()).is_err());
    let _ = std::fs::remove_dir_all(maps);
    let _ = std::fs::remove_dir_all(out);
}

#[test]
fn look_inside_reads_a_pack_and_its_clashes_without_switching_anything_on() {
    let _serial = serial();
    let home = scratch("in-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("in-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    let maps = scratch("in-maps");
    make(&maps, "docks", &mov("Docks", 1.0), true);
    make(&maps, "cones", &mov("Cones", 2.0), false);
    let out = scratch("in-out");
    for f in ["docks", "cones"] {
        export_map_mod(&maps, f, &out, None, &ExportOpts { derived_ok: true, ..opts() }).unwrap();
        modpack::import(&mods_dir(), &out.join(format!("{f}-1.0.0.obpk")), &engine()).unwrap();
    }
    assert!(inside("nope", None).is_none());
    let alone = inside("docks", None).unwrap();
    assert_eq!((alone.moved, alone.deleted, alone.added, alone.races, alone.textures), (1, 0, 0, 0, 1));
    assert_eq!(alone.regions, ["L4RA"]);
    assert_eq!(alone.made_for, "any copy of the game");
    assert!(alone.clashes.is_empty() && alone.refused.is_none());
    assert!(alone.lines().iter().any(|l| l == "Changes 1 moved prop, 1 texture"), "{:?}", alone.lines());
    // A pack written now carries per-item fingerprints, all matching.
    let fp = alone.items.as_ref().expect("a new pack has fingerprints");
    assert!(fp.is_clean() && fp.listed > 0, "{fp:?}");
    assert!(alone.lines().iter().any(|l| l.starts_with("Fingerprints: all ")), "{:?}", alone.lines());
    // cones is on; docks (off) is looked at: it would overrule cones on the one value both move.
    modpack::set_enabled(&mods_dir(), "cones", true).unwrap();
    let order = std::fs::read(mods_dir().join(modpack::ORDER_FILE)).unwrap();
    let i = inside("docks", None).unwrap();
    assert_eq!(i.clashes.len(), 1);
    assert_eq!(i.clashes[0].0, "cones");
    assert!(i.lines().iter().any(|l| l.starts_with("Overrule") && l.contains("cones")), "{:?}", i.lines());
    assert_eq!(std::fs::read(mods_dir().join(modpack::ORDER_FILE)).unwrap(), order, "order.txt is not touched");
    assert!(!modpack::rows(&mods_dir(), None, &engine()).iter().any(|r| r.id == "docks" && r.on));
    for d in [home, cache, maps, out] {
        let _ = std::fs::remove_dir_all(d);
    }
}

fn full_mod() -> MapMod {
    use ob_map::tools::map::format::{CollisionEdit, CustomRace, RaceKind, Spot};
    let rot = Mat3::from_cols(Vec3::new(0.0, 1.0, 0.0), Vec3::new(-1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0));
    let mut race = CustomRace::new("sprint", 4001, RaceKind::Sprint);
    race.name = "Docks sprint".into();
    race.checkpoints = vec![glam::Vec2::new(-1203.5, 455.25), glam::Vec2::new(-980.0, 610.75)];
    race.grid = vec![Spot { position: Vec3::new(-1214.0, 447.5, 13.5), heading: 33.5 }];
    race.start = Some(Spot { position: Vec3::new(-1210.0, 450.0, 13.5), heading: 33.5 });
    race.finish = Some(Spot { position: Vec3::new(-700.0, 641.0, 12.0), heading: 2.0 });
    let mut other = target();
    other.nth = 1;
    other.at = Vec3::new(0.1, 20.3, 3.0);
    MapMod {
        name: "Full".into(),
        author: "Me".into(),
        description: "All kinds".into(),
        props: vec![
            PropEdit::Move { target: target(), position: Vec3::new(1.1, 2.2, 3.3), rotation: rot },
            PropEdit::Delete { target: other },
            PropEdit::Add { section: None,
                id: "a1".into(),
                region: "L4RA".into(),
                solid: "XO_CONE_01".into(),
                position: Vec3::new(5.0, 6.0, 7.0),
                rotation: Mat3::IDENTITY,
            },
        ],
        races: vec![race],
        collision: vec![CollisionEdit::Remove {
            region: "L4RA".into(),
            corners: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
        }],
        looks: vec![
            PropLook {
                region: "L4RA".into(),
                key: ob_map::tools::map::ops::PropKey::Original(target()),
                swaps: vec![TextureSwap { from: "CONE_01".into(), to: "CONE_02".into() }],
                tint: Some([1.0, 0.5, 0.25]),
            },
            PropLook {
                region: "L4RA".into(),
                key: ob_map::tools::map::ops::PropKey::Added("a1".into()),
                swaps: Vec::new(),
                tint: Some([0.5, 0.5, 2.0]),
            },
        ],
        lamps: vec![ob_map::tools::map::format::PlacedLamp::new("lamp-1", "L4RA", Vec3::new(5.0, 6.0, 7.0))],
        roads: road_edits(),
    }
}

fn road_edits() -> Vec<ob_map::tools::map::roads::RoadChange> {
    use ob_formats::formats::route_edit::{Lanes, RoadEdit, RoadKey, RoadPoint};
    let point = |x: f32| RoadPoint { position: [x, 2.25, 3.5], width: [7.0, 6.5] };
    [
        RoadEdit::Road { id: "by-pass".into(), points: vec![point(0.1), point(40.0)], lanes: Lanes::two_way(), start: Some(RoadKey::Original(469)), end: None },
        RoadEdit::Point { road: 469, point: 3, at: [10.125, -4.5], position: Some([11.0, -4.5, 2.0]), width: None, remove: false },
        RoadEdit::Remove { road: RoadKey::Original(12), at: [1.0, 2.0] },
    ]
    .into_iter()
    .map(|edit| ob_map::tools::map::roads::RoadChange { region: "L4RA".into(), edit })
    .collect()
}

fn unpack(file: &Path, into: &Path) {
    use ob_asset_format::bundle::{self, Bundle};
    let b = Bundle::open(file, bundle::Kind::PackFile).unwrap();
    for e in b.entries() {
        let out = into.join(&e.path);
        std::fs::create_dir_all(out.parent().unwrap()).unwrap();
        std::fs::write(out, &*b.read(e).unwrap()).unwrap();
    }
}

#[test]
fn a_pack_holds_each_kind_as_its_own_file_and_reads_back_whole() {
    let _serial = serial();
    let _c = ob_core::cache::override_dir(scratch("a_pack_h-cache"));
    let maps = scratch("kinds");
    let m = full_mod();
    make(&maps, "full", &m, true);
    let out = scratch("kinds-out");
    let e = export_map_mod(&maps, "full", &out, None, &ExportOpts { derived_ok: true, ..opts() }).unwrap();
    let root = scratch("kinds-root");
    unpack(&e.to, &root);
    for f in [
        "world/L4RA/placements.toml",
        "races/sprint.toml",
        "world/_any/textures/images/0x12345678.png",
        "pack.toml",
        "provenance.toml",
        "map.obmap",
        "world/L4RA/routes/edits.toml",
    ] {
        assert!(root.join(f).is_file(), "{f}");
    }
    assert!(!root.join("textures").exists() && !root.join("looks.toml").exists());
    let pl = std::fs::read_to_string(root.join("world/L4RA/placements.toml")).unwrap();
    assert!(pl.starts_with("schema = \"ob.placements/1.0\""), "{pl}");
    let race = std::fs::read_to_string(root.join("races/sprint.toml")).unwrap();
    assert!(race.contains("schema = \"ob.race/1.0\"") && race.contains("mode = \"sprint\""), "{race}");
    // The collision edits have no kind file yet: the map file holds them and nothing else.
    let only = store::read_file(&root.join("map.obmap")).unwrap();
    assert!(only.props.is_empty() && only.races.is_empty() && only.collision.len() == 1);
    assert_eq!(only.looks, m.looks, "the looks ride in the map file beside the collision, nothing else does");
    let back = content::read(&root).unwrap().unwrap();
    assert_eq!(back.props, m.props, "placements read back bit for bit");
    assert_eq!(back.races, m.races);
    assert_eq!(back.collision, m.collision);
    assert_eq!(back.looks, m.looks, "texture swaps and tints read back bit for bit");
    // Placed lamps were left out of packs: they ride in the map file too.
    assert_eq!(back.lamps, m.lamps);
    assert_eq!(back.roads, m.roads, "road edits read back bit for bit");
    let roads = std::fs::read_to_string(root.join("world/L4RA/routes/edits.toml")).unwrap();
    assert!(roads.starts_with("schema = \"ob.route-edits/1.0\""), "{roads}");
    assert!(content::read_roads(&roads.replace("edits/1.0", "edits/1.1"), "L4RA").unwrap_err().contains("newer Overbright"));
    assert!(content::read_roads(&roads.replace("edits/1.0", "edits/2.0"), "L4RA").is_err());
    let i = std::fs::read_to_string(root.join("pack.toml")).unwrap();
    assert!(i.contains("\"routes\"") && i.contains("affects_play = true"), "{i}");
    // Without collision edits, looks and lamps there is no map file at all.
    let mut plain = full_mod();
    plain.collision.clear();
    plain.looks.clear();
    plain.lamps.clear();
    make(&maps, "plain", &plain, false);
    let e = export_map_mod(&maps, "plain", &out, None, &opts()).unwrap();
    let r2 = scratch("kinds-root2");
    unpack(&e.to, &r2);
    assert!(!r2.join("map.obmap").exists());
    assert_eq!(content::read(&r2).unwrap().unwrap().props, plain.props);
    for d in [maps, out, root, r2] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn a_pack_carries_added_cars_and_record_overlays() {
    let _serial = serial();
    let _c = ob_core::cache::override_dir(scratch("cars_rec-cache"));
    let maps = scratch("cars_rec");
    make(&maps, "garage", &MapMod { name: "Garage".into(), ..Default::default() }, false);
    let dir = maps.join("garage");
    std::fs::create_dir_all(dir.join("cars/OBCAR/sub")).unwrap();
    std::fs::create_dir_all(dir.join("records")).unwrap();
    std::fs::write(dir.join("cars/added.toml"), "[[added]]\nname = \"OBCAR\"\ncopy_of = \"PEUGOT\"\n").unwrap();
    std::fs::write(dir.join("cars/OBCAR/GEOMETRY.BIN"), b"geometry").unwrap();
    std::fs::write(dir.join("cars/OBCAR/TEXTURES.BIN"), b"").unwrap();
    std::fs::write(dir.join("cars/OBCAR/sub/NOT_A_UNIT_FILE.BIN"), b"x").unwrap();
    std::fs::write(dir.join("cars/OTHER.BIN"), b"not declared").unwrap();
    let overlay = "schema = \"ob.record-overlay/1.0\"\nkind = \"event\"\n\n[[set]]\nrecord = \"S2_CIRCUIT_3\"\nfield = \"purse\"\nvalue = 450\nguard = 300\n";
    std::fs::write(dir.join("records/event.toml"), overlay).unwrap();
    // A file that does not read is left out; a file for a kind the game does not know is never looked at.
    std::fs::write(dir.join("records/car.toml"), "not a record file").unwrap();
    std::fs::write(dir.join("records/other.toml"), overlay).unwrap();
    // A build of the mod's own added car travels with it.
    std::fs::create_dir_all(dir.join("builds")).unwrap();
    std::fs::write(
        dir.join("builds/street.toml"),
        "format = \"overbright-car-build\"\nversion = 1\nname = \"Street\"\ncar = \"OBCAR\"\npack = \"this mod\"\n\n[parts]\n",
    )
    .unwrap();
    let out = scratch("cars_rec-out");
    let e = export_map_mod(&maps, "garage", &out, None, &opts()).unwrap();
    let root = scratch("cars_rec-root");
    unpack(&e.to, &root);
    for f in ["cars/added.toml", "cars/OBCAR/GEOMETRY.BIN", "cars/OBCAR/TEXTURES.BIN", "records/event.toml"] {
        assert!(root.join(f).is_file(), "{f}");
    }
    assert_eq!(std::fs::read_to_string(root.join("records/event.toml")).unwrap(), overlay);
    let p = ob_asset_format::bundle::Bundle::open(&e.to, ob_asset_format::bundle::Kind::PackFile).unwrap();
    let build = String::from_utf8(p.read(p.get("builds/street.toml").unwrap()).unwrap().into_owned()).unwrap();
    assert!(build.contains("pack = \"garage\""), "{build}");
    for f in ["cars/OBCAR/sub", "cars/OTHER.BIN", "records/car.toml", "records/other.toml"] {
        assert!(!root.join(f).exists(), "{f}");
    }
    let manifest = std::fs::read_to_string(root.join("pack.toml")).unwrap();
    assert!(manifest.contains("\"cars\"") && manifest.contains("\"career\"") && manifest.contains("affects_play = true"), "{manifest}");
    assert_eq!(manifest.matches("\"cars\"").count(), 1, "cars named once: {manifest}");
    // A mod with neither holds neither.
    make(&maps, "plain", &MapMod { name: "Plain".into(), ..Default::default() }, false);
    let e = export_map_mod(&maps, "plain", &out, None, &opts()).unwrap();
    let r2 = scratch("cars_rec-root2");
    unpack(&e.to, &r2);
    assert!(!r2.join("cars").exists() && !r2.join("records").exists());
    for d in [maps, out, root, r2] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// A GIN of `frames` samples (2 rpm steps, 3 cycles, blocks of zeros): enough for an engine recording that reads.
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

/// An installed pack file unpacks every content file its export wrote (map data, engine sounds, added cars, record
/// overlays), so the game reads all of them: the engine sounds are in use after the mount. An unpacked folder of an
/// older layout (one that left the engine sounds out) is not taken for this layout's: the pack is unpacked again.
#[test]
fn an_installed_pack_file_unpacks_everything_its_export_wrote() {
    use ob_asset_format::bundle::{self, Bundle};
    use ob_asset_format::engine_sounds as es;
    let _serial = serial();
    let home = scratch("whole-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("whole-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let maps = scratch("whole-maps");
    make(&maps, "sounds", &mov("Sounds", 1.0), false);
    let dir = maps.join("sounds");
    let rec = dir.join(es::RECORDINGS_DIR);
    std::fs::create_dir_all(&rec).unwrap();
    let g = gin(640);
    let r = es::recording_from_gin("OBTEST_V8", es::Op::Add, "OBTEST_V8.gin", &g).unwrap();
    std::fs::write(rec.join("OBTEST_V8.gin"), &g).unwrap();
    std::fs::write(rec.join("OBTEST_V8.toml"), es::render_recording(&r)).unwrap();
    let a = es::AssignmentFile {
        cars: vec![es::Assignment { car: "350Z".into(), levels: vec![0], accel: "OBTEST_V8".into(), decel: None }],
    };
    std::fs::write(dir.join(es::ASSIGNMENT_FILE), es::render_assignment(&a)).unwrap();
    std::fs::create_dir_all(dir.join("cars/OBCAR")).unwrap();
    std::fs::create_dir_all(dir.join("records")).unwrap();
    std::fs::write(dir.join("cars/added.toml"), "[[added]]\nname = \"OBCAR\"\ncopy_of = \"PEUGOT\"\n").unwrap();
    std::fs::write(dir.join("cars/OBCAR/GEOMETRY.BIN"), b"geometry").unwrap();
    let overlay = "schema = \"ob.record-overlay/1.0\"\nkind = \"event\"\n\n[[set]]\nrecord = \"S2_CIRCUIT_3\"\nfield = \"purse\"\nvalue = 450\nguard = 300\n";
    std::fs::write(dir.join("records/event.toml"), overlay).unwrap();
    let out = scratch("whole-out");
    let e = export_map_mod(&maps, "sounds", &out, None, &opts()).unwrap();

    // Every content file the export wrote is one the install unpacks (the metadata files are not content).
    let b = Bundle::open(&e.to, bundle::Kind::PackFile).unwrap();
    let meta = ["pack.toml", ob_map::tools::map::share::PROVENANCE, modpack::ITEMS_FILE];
    let content: Vec<String> = b.entries().iter().map(|e| e.path.clone()).filter(|p| !meta.contains(&p.as_str())).collect();
    for f in [es::ASSIGNMENT_FILE, "audio/engine/recordings/OBTEST_V8.gin", "audio/engine/recordings/OBTEST_V8.toml", "cars/added.toml", "records/event.toml"] {
        assert!(content.iter().any(|c| c == f), "the export wrote {f}: {content:?}");
    }
    assert!(content.iter().all(|c| is_unpacked(c)), "{content:?}");
    // A writer that puts in a file the game would not read is refused.
    let bad = pack_export::Build {
        id: "stray",
        name: "Stray",
        authors: "",
        description: "",
        origin: "own-work",
        share: "local-only",
        contents: vec![],
        affects_play: false,
        files: vec![("notes/readme.txt".into(), b"x".to_vec())],
        provenance: String::new(),
    };
    assert!(pack_export::write_pack(bad, &out, None, &opts()).unwrap_err().contains("notes/readme.txt"));

    // An unpacked folder of the layout before (named without a layout version, its engine sounds left out) is there.
    let key = b.digest().to_string().replace(':', "-");
    let old = cache.join("mod-packs").join(format!("sounds-{}", &key[..key.len().min(24)]));
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join(".complete"), b"").unwrap();

    assert_eq!(modpack::import(&mods_dir(), &e.to, &engine()).unwrap(), "sounds");
    modpack::set_enabled(&mods_dir(), "sounds", true).unwrap();
    assert_eq!(mount(&[]).mods.len(), 1);
    let root = root_of("sounds").unwrap();
    assert_ne!(root, old, "a folder of another layout is not used");
    assert!(root.file_name().unwrap().to_string_lossy().ends_with(&format!("-v{UNPACK_LAYOUT}")), "{}", root.display());
    for c in &content {
        assert!(root.join(c).is_file(), "{c} is unpacked");
    }
    assert!(crate::engine_sounds::recording("OBTEST_V8").is_some(), "the pack's engine recording is in use");
    assert_eq!(crate::engine_sounds::assigned("350Z", 0).map(|a| a.0).as_deref(), Some("OBTEST_V8.gin"));
    modpack::set_enabled(&mods_dir(), "sounds", false).unwrap();
    let _ = std::fs::remove_file(mods_dir().join(modpack::ORDER_FILE));
    mount(&[]);
    assert!(!crate::engine_sounds::active());
    for d in [home, cache, maps, out] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// A pack whose manifest does not carry the "affects play" flag is still tagged by what it holds: an added car, a
/// record overlay, an engine table or add-on parts make the save sidecar name it and Look inside call it "Affects
/// play"; a pack with none of them (and no map data) stays looks-only.
#[test]
fn a_pack_without_the_flag_is_tagged_by_what_it_holds() {
    let _serial = serial();
    let home = scratch("tag-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("tag-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let overlay = "schema = \"ob.record-overlay/1.0\"\nkind = \"event\"\n\n[[set]]\nrecord = \"S2_CIRCUIT_3\"\nfield = \"purse\"\nvalue = 450\nguard = 300\n";
    let table = format!("schema = \"{}\"\ntable = \"ai_lock\"\n[[set]]\nat = [0]\nvalue = 1.0\n", ob_asset_format::engine_tables::SCHEMA);
    let packs: [(&str, Option<(&str, String)>, bool); 5] = [
        ("tag-cars", Some((crate::car::added::FILE, "[[added]]\nname = \"OBCAR\"\ncopy_of = \"PEUGOT\"\n".to_string())), true),
        ("tag-records", Some(("records/event.toml", overlay.to_string())), true),
        ("tag-tables", Some(("tables/ai_lock.toml", table)), true),
        ("tag-parts", Some((crate::car::addon_parts::FILE, String::new())), true),
        ("tag-plain", None, false),
    ];
    for (id, file, _) in &packs {
        let dir = mods_dir().join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("pack.toml"),
            format!(
                "format = 2\nkind = \"mod\"\nid = \"{id}\"\nname = \"Tag\"\nversion = \"1.0.0\"\nauthors = [\"Test\"]\n\
                 licence = \"CC0-1.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"cars\"]\n"
            ),
        )
        .unwrap();
        if let Some((rel, body)) = file {
            std::fs::create_dir_all(dir.join(rel).parent().unwrap()).unwrap();
            std::fs::write(dir.join(rel), body).unwrap();
        }
        modpack::set_enabled(&mods_dir(), id, true).unwrap();
    }
    let plan = modpack::plan(&mods_dir(), None, &engine());
    let (_, out, _) = load_in(&mods_dir(), None, &[], None);
    for (id, _, tagged) in &packs {
        let p = plan.layers.iter().find(|p| p.id == *id).unwrap_or_else(|| panic!("{id} is planned: {:?}", plan.refused));
        assert_eq!(p.manifest.affects_play, None, "{id}: no flag in the manifest");
        let sidecar = out.packs.iter().find(|p| p.id == *id).unwrap();
        assert_eq!(sidecar.affects_play, *tagged, "{id}: the save sidecar's tag");
        assert_eq!(pack_affects_play(p), *tagged, "{id}: the launcher's tag");
        let shown = inside(id, None).unwrap().lines();
        let want = if *tagged { "Affects play" } else { "Looks only" };
        assert!(shown.iter().any(|l| l.starts_with(want)), "{id}: {shown:?}");
    }
    let _ = std::fs::remove_file(mods_dir().join(modpack::ORDER_FILE));
    for d in [home, cache] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// An added car's unit folder is found in any case, as mounting finds it: a mod whose `cars/obcar/` holds the unit
/// of the declared `OBCAR` exports its files (under the declared name).
#[test]
fn an_added_car_unit_folder_in_another_case_is_exported() {
    let _serial = serial();
    let _c = ob_core::cache::override_dir(scratch("unit-case-cache"));
    let maps = scratch("unit-case");
    make(&maps, "garage", &MapMod { name: "Garage".into(), ..Default::default() }, false);
    let dir = maps.join("garage");
    std::fs::create_dir_all(dir.join("cars/obcar")).unwrap();
    std::fs::write(dir.join("cars/added.toml"), "[[added]]\nname = \"OBCAR\"\ncopy_of = \"PEUGOT\"\n").unwrap();
    std::fs::write(dir.join("cars/obcar/GEOMETRY.BIN"), b"geometry").unwrap();
    let out = scratch("unit-case-out");
    let e = export_map_mod(&maps, "garage", &out, None, &opts()).unwrap();
    let root = scratch("unit-case-root");
    unpack(&e.to, &root);
    assert_eq!(std::fs::read(root.join("cars/OBCAR/GEOMETRY.BIN")).unwrap(), b"geometry");
    for d in [maps, out, root] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// The add-on parts and the strings a mod holds travel in its pack file, and an install unpacks them; a file that
/// does not read stays behind.
#[test]
fn a_pack_carries_add_on_parts_and_strings() {
    let _serial = serial();
    let _c = ob_core::cache::override_dir(scratch("parts_text-cache"));
    let maps = scratch("parts_text");
    make(&maps, "hoods", &MapMod { name: "Hoods".into(), ..Default::default() }, false);
    let dir = maps.join("hoods");
    std::fs::create_dir_all(dir.join("cars")).unwrap();
    let parts = "[[part]]\ncar = \"PEUGOT\"\nslot = 9\nname = \"OB HOOD\"\ncopy_of = \"0x1A2B3C4D\"\nlevel = 1\n";
    std::fs::write(dir.join("cars/parts.toml"), parts).unwrap();
    let strings = ob_asset_format::strings::SCHEMA;
    std::fs::create_dir_all(dir.join("text/german")).unwrap();
    std::fs::create_dir_all(dir.join("text/klingon")).unwrap();
    std::fs::create_dir_all(dir.join("text/Bad_Key")).unwrap();
    let table = format!("schema = \"{strings}\"\n\n[[string]]\nlabel = \"A\"\ntext = \"Haube\"\n");
    std::fs::write(dir.join("text/german/strings.toml"), &table).unwrap();
    std::fs::write(dir.join("text/klingon/strings.toml"), "not a strings file").unwrap();
    std::fs::write(dir.join("text/klingon/language.toml"), ob_asset_format::strings::render_language("Klingon")).unwrap();
    std::fs::write(dir.join("text/Bad_Key/strings.toml"), &table).unwrap();
    let out = scratch("parts_text-out");
    let e = export_map_mod(&maps, "hoods", &out, None, &opts()).unwrap();
    let root = scratch("parts_text-root");
    unpack(&e.to, &root);
    assert_eq!(std::fs::read_to_string(root.join("cars/parts.toml")).unwrap(), parts);
    assert_eq!(std::fs::read_to_string(root.join("text/german/strings.toml")).unwrap(), table);
    assert!(root.join("text/klingon/language.toml").is_file());
    for f in ["text/klingon/strings.toml", "text/Bad_Key", "text/bad_key"] {
        assert!(!root.join(f).exists(), "{f}");
    }
    let manifest = std::fs::read_to_string(root.join("pack.toml")).unwrap();
    assert!(manifest.contains("\"cars\"") && manifest.contains("\"text\"") && manifest.contains("affects_play = true"), "{manifest}");
    // A parts file that does not read, or declares nothing, is not carried.
    std::fs::write(dir.join("cars/parts.toml"), "[[part]\nnot toml").unwrap();
    let e = export_map_mod(&maps, "hoods", &out, None, &opts()).unwrap();
    let r2 = scratch("parts_text-root2");
    unpack(&e.to, &r2);
    assert!(!r2.join("cars/parts.toml").exists());
    for d in [maps, out, root, r2] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn an_older_pack_with_a_map_file_still_mounts_and_an_index_key_is_refused() {
    let _serial = serial();
    let home = scratch("old-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("old-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let old = mods_dir().join("old");
    store::save(&mods_dir(), "old", &mov("Old", 4.0)).unwrap();
    std::fs::create_dir_all(old.join("textures/world")).unwrap();
    std::fs::write(old.join("textures/world/00000ABC.png"), b"png").unwrap();
    std::fs::write(
        old.join("pack.toml"),
        "format = 2\nkind = \"mod\"\nid = \"old\"\nname = \"Old\"\nversion = \"1.0.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"world\"]\naffects_play = true\n",
    )
    .unwrap();
    modpack::set_enabled(&mods_dir(), "old", true).unwrap();
    let names = |m: Mounted| m.mods.into_iter().map(|x| x.0).collect::<Vec<_>>();
    assert_eq!(names(mount(&[])), ["old"], "the map file form reads as before");
    assert_eq!(texture_dirs(false), [old.join("textures/world")]);
    // A placement named by its index in the base set needs the base's placement table: refused, with the reason.
    std::fs::create_dir_all(old.join("world/L4RA")).unwrap();
    std::fs::write(
        old.join("world/L4RA/placements.toml"),
        "schema = \"ob.placements/1.0\"\n[[placement]]\nkey = \"1407/0\"\nposition = [1.0, 2.0, 3.0]\n",
    )
    .unwrap();
    assert!(names(mount(&[])).is_empty(), "the pack is not used");
    let err = content::read(&old).unwrap_err();
    assert!(err.contains("1407/0") && err.contains("index"), "{err}");
    modpack::set_enabled(&mods_dir(), "old", false).unwrap();
    for d in [home, cache] {
        let _ = std::fs::remove_dir_all(d);
    }
}

fn png(dir: &Path, rel: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, rel.as_bytes()).unwrap();
}

#[test]
fn a_legacy_map_mod_folder_and_zip_convert_with_provenance() {
    let _serial = serial();
    let _c = ob_core::cache::override_dir(scratch("a_legacy-cache"));
    let maps = scratch("conv-maps");
    // A folder name that is not an id, as the old editor allowed.
    let src = scratch("conv-src");
    let dir = src.join("Docks Old");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("map.obmap"), mov("Docks", 1.0).write()).unwrap();
    std::fs::write(dir.join("notes.txt"), "mine").unwrap();
    let out = scratch("conv-out");
    let c = convert_legacy(&dir, &out, None, None, &opts()).unwrap();
    assert_eq!((c.kind, c.exported.id.as_str()), ("map mod", "docks-old"));
    assert_eq!(c.skipped, ["notes.txt"], "what the pack has no place for is named, not dropped silently");
    let root = scratch("conv-root");
    unpack(&c.exported.to, &root);
    let prov = std::fs::read_to_string(root.join("provenance.toml")).unwrap();
    assert!(prov.contains("converted = true") && prov.contains("converted_from = \"map mod Docks Old\""), "{prov}");
    assert_eq!(content::read(&root).unwrap().unwrap().props, mov("Docks", 1.0).props);
    // The same mod as the editor's .zip.
    store::save(&maps, "docks", &mov("Docks", 1.0)).unwrap();
    let zip = src.join("docks.zip");
    ob_map::tools::map::share::export(&maps, "docks", &zip, true, "test").unwrap();
    let z = convert_legacy(&zip, &out, Some("from-zip"), None, &opts()).unwrap();
    assert_eq!(z.exported.id, "from-zip");
    assert!(z.exported.to.is_file());
    // A bad id given: refused.
    assert!(convert_legacy(&dir, &out, Some("Bad Id"), None, &opts()).unwrap_err().contains("not a pack id"));
    // A folder that is neither refuses.
    let empty = src.join("nothing");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(convert_legacy(&empty, &out, None, None, &opts()).unwrap_err().contains("neither a map mod"));
    for d in [maps, src, out, root] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn a_legacy_texture_pack_converts_to_overrides_the_game_reads() {
    let _serial = serial();
    let home = scratch("tex-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("tex-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let src = scratch("tex-src");
    let dir = src.join("Pretty Roads");
    std::fs::write(
        {
            std::fs::create_dir_all(&dir).unwrap();
            dir.join("pack.toml")
        },
        "format = 1\nname = \"Pretty roads\"\nauthor = \"Me\"\ncompress = \"none\"\n",
    )
    .unwrap();
    png(&dir, "world/12345678.png");
    png(&dir, "world/sub/ROAD_MAIN.png");
    png(&dir, "car/0xABC.png");
    png(&dir, "any/12345678.png");
    png(&dir, "any/0000DEAD.png");
    std::fs::write(dir.join("world/readme.txt"), "x").unwrap();
    let out = scratch("tex-out");
    let c = convert_legacy(&dir, &out, Some("pretty-roads"), None, &opts()).unwrap();
    assert_eq!(c.kind, "texture pack");
    assert_eq!(c.skipped.len(), 1, "{:?}", c.skipped);
    assert!(c.skipped[0].contains("readme.txt"));
    let root = scratch("tex-root");
    unpack(&c.exported.to, &root);
    let ov = std::fs::read_to_string(root.join("global/textures/overrides.toml")).unwrap();
    assert!(ov.contains("name = \"ROAD_MAIN\"") && ov.contains("hash = \"0x00000ABC\"") && ov.contains("compress = \"none\""), "{ov}");
    // `any/12345678` has a world/ image of its own, so only cars take the any/ one.
    assert!(ov.contains("image = \"images/any/12345678.png\"\ndraw = [\"car\"]"), "{ov}");
    let pk = std::fs::read_to_string(root.join("pack.toml")).unwrap();
    assert!(pk.contains("origin = \"from-game-files\"") && pk.contains("share = \"local-only\""), "{pk}");
    // Mounted, the game reads the folders: its own domain first, then any/.
    assert_eq!(modpack::import(&mods_dir(), &c.exported.to, &engine()).unwrap(), "pretty-roads");
    modpack::set_enabled(&mods_dir(), "pretty-roads", true).unwrap();
    assert!(mount(&[]).mods.is_empty(), "no map data in it");
    let w = texture_dirs(false);
    let names: Vec<_> = w.iter().map(|d| d.strip_prefix(root_of("pretty-roads").unwrap()).unwrap().to_path_buf()).collect();
    assert_eq!(names, [PathBuf::from("global/textures/images/world"), PathBuf::from("global/textures/images/any")]);
    assert_eq!(texture_dirs(true).len(), 2);
    modpack::set_enabled(&mods_dir(), "pretty-roads", false).unwrap();
    // Two images for one texture in one folder: refused.
    png(&dir, "world/0x12345678.png");
    assert!(convert_legacy(&dir, &out, Some("pretty-roads"), None, &opts()).unwrap_err().contains("same texture"));
    for d in [home, cache, src, out, root] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn look_inside_shows_converted_provenance_and_an_old_map_obmap_pack() {
    let _serial = serial();
    let home = scratch("inc-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("inc-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    let src = scratch("inc-src");
    let dir = src.join("Docks Old");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("map.obmap"), mov("Docks", 1.0).write()).unwrap();
    let out = scratch("inc-out");
    let c = convert_legacy(&dir, &out, None, None, &opts()).unwrap();
    modpack::import(&mods_dir(), &c.exported.to, &engine()).unwrap();
    let i = inside("docks-old", None).unwrap();
    assert_eq!((i.moved, i.regions.as_slice()), (1, ["L4RA".to_string()].as_slice()));
    assert_eq!(i.converted_from.as_deref(), Some("map mod Docks Old"));
    assert!(i.lines().iter().any(|l| l == "Provenance: converted from map mod Docks Old"), "{:?}", i.lines());
    // A pack folder in the old form: only map.obmap and textures/world.
    let old = mods_dir().join("old");
    store::save(&mods_dir(), "old", &mov("Old", 4.0)).unwrap();
    std::fs::create_dir_all(old.join("textures/world")).unwrap();
    std::fs::write(old.join("textures/world/00000ABC.png"), b"png").unwrap();
    std::fs::write(
        old.join("pack.toml"),
        "format = 2\nkind = \"mod\"\nid = \"old\"\nname = \"Old\"\nversion = \"1.0.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"world\"]\naffects_play = true\n",
    )
    .unwrap();
    let o = inside("old", None).unwrap();
    assert_eq!((o.moved, o.textures, o.converted_from.clone()), (1, 1, None));
    assert!(!o.lines().iter().any(|l| l.starts_with("Provenance")));
    for d in [home, cache, src, out] {
        let _ = std::fs::remove_dir_all(d);
    }
}

fn layer_ids(car: bool) -> Vec<(String, LayerKind)> {
    // The kinds read their lists at most every half second.
    std::thread::sleep(std::time::Duration::from_millis(550));
    texture_layers(car).into_iter().map(|l| (l.id, l.kind)).collect()
}

/// Every mod kind that has textures mounts through the one stack, strongest first as the game always read them:
/// the packs, the plain map mods, the texture packages; with none in use the stack is empty (the native path).
#[test]
fn every_mod_kind_mounts_through_the_one_stack() {
    let _serial = serial();
    let home = scratch("stack-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("stack-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    assert!(layer_ids(false).is_empty() && layer_ids(true).is_empty(), "no mod: native");
    assert!(mount_all(&store::maps_dir()).is_empty());
    assert!(!mods_dir().exists(), "nothing is written for a player with no mods");

    // A plain map mod with world textures, switched on in maps/enabled.txt.
    let maps = store::maps_dir();
    make(&maps, "docks", &mov("Docks", 1.0), true);
    store::set_enabled(&maps, "docks", true).unwrap();
    crate::tools::map::reload_active();
    assert_eq!(layer_ids(false), [("docks".to_string(), LayerKind::MapMod)]);
    assert!(layer_ids(true).is_empty(), "no car textures");

    // An imported texture package the launcher keeps.
    let pkg = crate::texture_mods::packages_dir().join("roads");
    png(&pkg, "world/00000ABC.png");
    png(&pkg, "car/00000ABC.png");
    crate::texture_mods::save(&[crate::texture_mods::Entry { id: "roads".into(), on: true }]).unwrap();

    // A mod pack in mods/, switched on: above both.
    let out = scratch("stack-out");
    let tmpmaps = scratch("stack-maps2");
    make(&tmpmaps, "cones", &mov("Cones", 2.0), true);
    export_map_mod(&tmpmaps, "cones", &out, None, &ExportOpts { derived_ok: true, ..opts() }).unwrap();
    modpack::import(&mods_dir(), &out.join("cones-1.0.0.obpk"), &engine()).unwrap();
    modpack::set_enabled(&mods_dir(), "cones", true).unwrap();
    crate::tools::map::reload_active();
    assert_eq!(
        layer_ids(false),
        [
            ("cones".to_string(), LayerKind::Pack),
            ("docks".to_string(), LayerKind::MapMod),
            ("roads".to_string(), LayerKind::TexMod)
        ]
    );
    assert_eq!(layer_ids(true), [("roads".to_string(), LayerKind::TexMod)]);
    // The loader's folders are the same list.
    assert_eq!(texture_stack_dirs(false), texture_layers(false).into_iter().map(|l| l.dir).collect::<Vec<_>>());
    // One load path: the map data of the plain mod and of the pack come out of the same call, weakest first.
    let ids: Vec<String> = mount_all(&maps).into_iter().map(|m| m.0).collect();
    assert_eq!(ids, ["docks", "cones"]);

    // Everything off: native again.
    modpack::set_enabled(&mods_dir(), "cones", false).unwrap();
    store::set_enabled(&maps, "docks", false).unwrap();
    crate::texture_mods::save(&[]).unwrap();
    crate::tools::map::reload_active();
    assert!(layer_ids(false).is_empty());
    set_base(None);
    for d in [home, cache, out, tmpmaps] {
        let _ = std::fs::remove_dir_all(d);
    }
}

const CREDITS: &str = "[[credit]]\nname = \"Brick wall\"\nby = \"Someone\"\nlicence = \"CC-BY-4.0\"\nsource = \"https://example.org/b\"\n\n[[credit]]\nname = \"No author\"\n";

#[test]
fn credits_are_read_and_written_again_and_unfit_entries_are_left_out() {
    let c = credits::parse(CREDITS);
    assert_eq!(c.len(), 1, "an entry with no author is left out");
    assert_eq!(c[0].line(), "Brick wall by Someone, CC-BY-4.0, https://example.org/b");
    assert_eq!(credits::parse(&format!("format = 1\n{}", credits::toml(&c))), c, "written and read again");
    assert!(credits::parse("not toml [").is_empty());
}

/// Credits kept in the mod folder go into the pack's provenance on export and on conversion, a converted texture pack
/// credits its own author, and Look inside and the edit report show them.
#[test]
fn credits_are_kept_on_export_and_convert_and_shown() {
    let _serial = serial();
    let home = scratch("cr-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("cr-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let maps = scratch("cr-maps");
    let mut m = mov("Docks", 1.0);
    m.author = "Me".into();
    make(&maps, "docks", &m, true);
    std::fs::write(maps.join("docks").join("credits.toml"), CREDITS).unwrap();
    let out = scratch("cr-out");
    let e = export_map_mod(&maps, "docks", &out, None, &ExportOpts { derived_ok: true, ..opts() }).unwrap();
    let prov = |p: &Path| {
        let b = ob_asset_format::bundle::Bundle::open(p, ob_asset_format::bundle::Kind::PackFile).unwrap();
        String::from_utf8(b.read(b.get("provenance.toml").unwrap()).unwrap().into_owned()).unwrap()
    };
    assert_eq!(credits::parse(&prov(&e.to)).len(), 1, "{}", prov(&e.to));
    // Convert the same folder: the credits file is carried, not listed as left out.
    let conv = scratch("cr-conv");
    let c = convert_legacy(&maps.join("docks"), &conv, Some("docks-old"), None, &ExportOpts { derived_ok: true, ..opts() }).unwrap();
    assert!(c.skipped.is_empty(), "{:?}", c.skipped);
    assert_eq!(credits::parse(&prov(&c.exported.to)), credits::parse(CREDITS));
    // A texture pack of someone else's credits its author by itself.
    let tp = scratch("cr-tp");
    let dir = tp.join("Pretty Roads");
    png(&dir, "world/00000ABC.png");
    std::fs::write(
        dir.join(crate::obpack::manifest::FILE),
        "format = 1\nname = \"Pretty Roads\"\nauthor = \"Roady\"\nlicence = \"CC0-1.0\"\n",
    )
    .unwrap();
    let t = convert_legacy(&dir, &conv, None, None, &opts()).unwrap();
    let got = credits::parse(&prov(&t.exported.to));
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].by.as_str(), got[0].licence.as_deref()), ("Roady", Some("CC0-1.0")));

    // Look inside and the report show them; the report reads a pack file that is not installed.
    modpack::import(&mods_dir(), &e.to, &engine()).unwrap();
    let i = inside("docks", None).unwrap();
    assert!(i.lines().iter().any(|l| l == "Credit: Brick wall by Someone, CC-BY-4.0, https://example.org/b"), "{:?}", i.lines());
    let text = report_of_id("docks", None).unwrap();
    assert!(text.starts_with("Edit report: Docks (docks 1.0.0)"), "{text}");
    for want in [
        "Version 1.0.0 by Me",
        "Compared with the game",
        "Changes 1 moved prop, 1 texture",
        "Moves XO_CONE_01 in L4RA by 22.1 m",
        "world:0x12345678",
        "Credits",
        "Brick wall by Someone, CC-BY-4.0",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
    assert!(report_of_id("nope", None).is_none());
    // Not installed: read from the file itself, with no clashes and no order.
    let other = scratch("cr-other");
    let f = other.join("docks-old-1.0.0.obpk");
    std::fs::copy(&c.exported.to, &f).unwrap();
    let t2 = report_of_path(&f, None).unwrap();
    assert!(t2.contains("Edit report: Docks (docks-old 1.0.0)") && t2.contains("Provenance: converted from"), "{t2}");
    assert!(report_of_path(&other, None).is_err() && report_of_path(&other.join("nope.obpk"), None).is_err());
    // Read only: nothing is switched on.
    assert!(!mods_dir().join(modpack::ORDER_FILE).exists());
    for d in [home, cache, maps, out, conv, tp, other] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn a_save_sidecar_records_the_packs_and_a_pack_that_is_off_later_is_reported() {
    use super::sidecar::{self, Notice};
    let _serial = serial();
    let home = scratch("sc-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("sc-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    let maps = scratch("sc-maps");
    make(&maps, "docks", &mov("Docks", 1.0), false);
    // A looks-only pack: a texture and no map data.
    make(&maps, "paint", &MapMod { name: "Paint".into(), ..Default::default() }, true);
    let out = scratch("sc-out");
    for f in ["docks", "paint"] {
        export_map_mod(&maps, f, &out, None, &ExportOpts { derived_ok: true, ..opts() }).unwrap();
        modpack::import(&mods_dir(), &out.join(format!("{f}-1.0.0.obpk")), &engine()).unwrap();
    }
    // Tags: placements affect play, a texture alone does not.
    assert!(inside("docks", None).unwrap().lines().iter().any(|l| l.starts_with("Affects play")));
    assert!(inside("paint", None).unwrap().lines().iter().any(|l| l.starts_with("Looks only")));

    // Nothing on: a save makes no sidecar and no folder (native default).
    assert!(mount(&[]).packs.is_empty());
    sidecar::record_with_in(&sidecar::root(), "ANN", &[], "", false).unwrap();
    assert!(!sidecar::root().exists());

    modpack::set_enabled(&mods_dir(), "docks", true).unwrap();
    modpack::set_enabled(&mods_dir(), "paint", true).unwrap();
    let m = mount(&[]);
    let mut on: Vec<_> = m.packs.iter().map(|p| (p.id.clone(), p.affects_play)).collect();
    on.sort();
    assert_eq!(on, [("docks".to_string(), true), ("paint".to_string(), false)]);
    sidecar::record_with_in(&sidecar::root(), "ANN", &[], "", false).unwrap();
    let file = sidecar::root().join("ann.toml");
    assert!(file.is_file(), "the sidecar is its own file beside the profiles' folder");
    assert!(!sidecar::root().starts_with(home.join(ob_core::platform::dirs::PROFILES_FOLDER)), "never inside the profiles' folder");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("id = \"docks\"") && text.contains("affects_play = true"), "{text}");
    assert_eq!(sidecar::parse(&text), active(), "reads back as written");
    // Same packs on: nothing to report.
    assert!(sidecar::check("ANN").is_empty());

    // The looks-only pack off: not reported. The affects-play pack off: reported, nothing deleted.
    modpack::set_enabled(&mods_dir(), "paint", false).unwrap();
    mount(&[]);
    assert!(sidecar::check("ANN").is_empty());
    modpack::set_enabled(&mods_dir(), "docks", false).unwrap();
    mount(&[]);
    let n = sidecar::check("ANN");
    assert_eq!(n, [Notice::Missing { id: "docks".into(), version: "1.0.0".into() }]);
    assert!(n[0].line().contains("docks") && n[0].line().contains("nothing was changed"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text, "loading deletes nothing");
    // Another profile has no sidecar: no notice.
    assert!(sidecar::check("BOB").is_empty());
    // A save made now, with no pack on, removes the record.
    sidecar::record_with_in(&sidecar::root(), "ANN", &[], "", false).unwrap();
    assert!(!file.exists());

    for d in [home, cache, maps, out] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn the_sidecar_compares_versions_and_digests() {
    use super::sidecar::{Notice, Pack, compare, parse, to_text};
    let p = |id: &str, v: &str, ap: bool, d: Option<&str>| Pack { id: id.into(), version: v.into(), affects_play: ap, digest: d.map(Into::into) };
    let saved = vec![p("a", "1.0.0", true, Some("sha256:1")), p("b", "1.0.0", false, None), p("we\"ird", "2.0.0", true, None)];
    assert_eq!(parse(&to_text(&saved)), saved);
    assert!(parse("this is not toml [[[").is_empty());
    let now = vec![p("a", "1.1.0", true, Some("sha256:2")), p("we\"ird", "2.0.0", true, None)];
    assert_eq!(compare(&saved, &now), [Notice::Changed { id: "a".into(), was: "1.0.0".into(), now: "1.1.0".into() }]);
    // Same version, other bytes in the pack file.
    let now = vec![p("a", "1.0.0", true, Some("sha256:2")), p("we\"ird", "2.0.0", true, None)];
    assert_eq!(compare(&saved, &now).len(), 1);
    assert!(compare(&saved, &saved).is_empty());
}

/// One sidecar holds both kinds a profile keeps of pack content, an added car's slot and an added part, and each
/// reads back as written; a file with only one kind (or only packs) still reads, and with nothing to keep no file
/// is written.
#[test]
fn a_sidecar_with_an_added_car_and_an_added_part_reads_back() {
    use super::sidecar::{self, Car, Pack};
    use crate::car::addon_parts::{Entry, entries_text, parse_entries};
    let root = scratch("sc-both");
    let pack = Pack { id: "cars".into(), version: "1.0.0".into(), affects_play: true, digest: None };
    let car = Car {
        slot: 1,
        name: "OBTEST".into(),
        native: "PEUGOT".into(),
        check: 0x0123_4567_89AB_CDEF,
        installed: vec![(3, 7)],
        owned: vec![(3, 7), (7, 1)],
        perf: vec![1],
        spent: 500,
        levels: Some([0.25f32.to_bits(); 10]),
        tuning: vec![vec![50; 4]],
        ..Car::default()
    };
    let part = Entry {
        at: "career:1".into(),
        car: "OBTEST".into(),
        installed: [(0x1D, 0xC0FF_EE01)].into_iter().collect(),
        owned: [(0x1D, 0xC0FF_EE01), (0x1D, 0xC0FF_EE02)].into_iter().collect(),
    };
    let mycar = Entry { at: "mycar:0000002a".into(), car: "PEUGOT".into(), installed: [(4, 9)].into_iter().collect(), ..Entry::default() };
    let extra = entries_text(&[part.clone(), mycar.clone()]);

    sidecar::write_with_in(&root, "ANN", &[pack.clone()], &[car.clone()], &extra, false).unwrap();
    let text = sidecar::read_text_in(&root, "ANN").expect("a sidecar");
    assert_eq!(sidecar::parse(&text), [pack.clone()], "{text}");
    assert_eq!(sidecar::parse_cars(&text), [car.clone()], "{text}");
    assert_eq!(parse_entries(&text), [part.clone(), mycar.clone()], "{text}");

    // No pack on, but an added car's slot and add-on parts kept: still a file, both kinds in it.
    sidecar::write_with_in(&root, "BOB", &[], &[car.clone()], &extra, false).unwrap();
    let text = sidecar::read_text_in(&root, "BOB").expect("a sidecar");
    assert!(sidecar::parse(&text).is_empty());
    assert_eq!((sidecar::parse_cars(&text), parse_entries(&text)), (vec![car.clone()], vec![part.clone(), mycar]));

    // Files with one kind only (as written before both were kept in one file) still read.
    let cars_only = sidecar::to_text_with(&[pack.clone()], &[car.clone()]);
    assert_eq!((sidecar::parse_cars(&cars_only), parse_entries(&cars_only)), (vec![car], vec![]));
    let parts_only = sidecar::to_text(&[pack.clone()]) + &entries_text(&[part.clone()]);
    assert_eq!((sidecar::parse_cars(&parts_only), parse_entries(&parts_only)), (vec![], vec![part]));
    assert_eq!(sidecar::parse(&parts_only), [pack]);

    // Nothing to keep: no file, and a file left from before is removed.
    sidecar::write_with_in(&root, "ANN", &[], &[], "", false).unwrap();
    assert!(sidecar::read_text_in(&root, "ANN").is_none());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_mount_with_no_order_file_leaves_no_pack_in_force() {
    let _serial = serial();
    let home = scratch("gone-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("gone-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    let maps = scratch("gone-maps");
    make(&maps, "docks", &mov("Docks", 1.0), false);
    let out = scratch("gone-out");
    export_map_mod(&maps, "docks", &out, None, &ExportOpts { derived_ok: true, ..opts() }).unwrap();
    modpack::import(&mods_dir(), &out.join("docks-1.0.0.obpk"), &engine()).unwrap();
    modpack::set_enabled(&mods_dir(), "docks", true).unwrap();
    assert_eq!(mount(&[]).packs.len(), 1);
    assert_eq!((active().len(), roots().len()), (1, 1));
    // The order file goes (by hand): the next mount reports exactly the packs in force, none.
    std::fs::remove_file(mods_dir().join(modpack::ORDER_FILE)).unwrap();
    assert!(mount(&[]).packs.is_empty());
    assert!(active().is_empty(), "the save sidecar and the load check see no pack");
    assert!(roots().is_empty(), "no pack folder is read any more");
    for d in [home, cache, maps, out] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// A pack that adds a car unit (`cars/OBTEST/`, the placeholder test car in the original's encoding): switched on, the
/// game's car load reads its files under `CARS/OBTEST/` through the game files, with the same parsers as an original
/// car's; switched off, nothing of it is read. A unit named like an original car is refused.
#[test]
fn an_added_car_unit_is_read_by_the_car_load() {
    let _serial = serial();
    let home = scratch("addcar-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("addcar-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let game = ob_core::game_root();
    let dir = mods_dir().join("obtest-car");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("pack.toml"),
        "format = 2\nkind = \"mod\"\nid = \"obtest-car\"\nname = \"Test car\"\nversion = \"1.0.0\"\nauthors = [\"Test\"]\n\
         licence = \"CC0-1.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"cars\"]\n",
    )
    .unwrap();
    crate::car::sample_unit::write(&dir.join("cars/OBTEST"), "OBTEST").unwrap();
    // A unit under an original car's name, and the pack's other car content: never units.
    crate::car::sample_unit::write(&dir.join("cars/PEUGOT"), "PEUGOT").unwrap();
    std::fs::create_dir_all(dir.join("cars/_any/textures/images")).unwrap();
    let rel = |n: &str| format!("CARS/{n}/GEOMETRY.BIN");

    // Off: nothing mounted, nothing answered.
    assert!(mount(&[]).mods.is_empty());
    assert!(ob_core::game_fs::added_names().is_empty());
    assert!(ob_core::game_fs::read(&game, &rel("OBTEST")).is_err());

    modpack::set_enabled(&mods_dir(), "obtest-car", true).unwrap();
    mount(&[]);
    let have_game = ob_core::game_fs::is_file(&game, "GLOBAL/GLOBALB.BUN");
    if have_game {
        // With the game's data PEUGOT is an original car type: refused, and the original's file is read.
        assert_eq!(ob_core::game_fs::added_names(), ["OBTEST"]);
        assert_ne!(ob_core::game_fs::read(&game, &rel("PEUGOT")).unwrap(), crate::car::sample_unit::geometry("PEUGOT"));
    } else {
        assert!(ob_core::game_fs::added_names().contains(&"OBTEST".to_string()));
    }
    assert_eq!(ob_core::game_fs::read(&game, &rel("OBTEST")).unwrap(), crate::car::sample_unit::geometry("OBTEST"));
    // The car load's own reader: the solids and the texture pack, parsed as an original unit's are.
    let unit = crate::car::UnitFiles::load(&game, "OBTEST").unwrap();
    let names: Vec<&str> = unit.solids.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, crate::car::sample_unit::solid_names("OBTEST"));
    let body = &unit.solids[0];
    assert_eq!((body.vertices.len(), body.normals.len(), body.indices.len()), (24, 24, 36));
    assert_eq!(body.textures, [ob_formats::formats::hash::bin_hash("OBTEST_SKIN1")]);
    assert_eq!((body.bbox_min, body.bbox_max), ([-2.1, -0.9, 0.0], [2.1, 0.9, 1.3]));
    let skin = &unit.textures[&ob_formats::formats::hash::bin_hash("OBTEST_SKIN1")];
    assert_eq!((skin.name.as_str(), skin.width, skin.height), ("OBTEST_SKIN1", 8, 8));
    // A second load is the asset cache's, keyed by the pack file's bytes: the same result.
    let again = crate::car::UnitFiles::load(&game, "OBTEST").unwrap();
    assert_eq!(again.solids.len(), 2);
    // Collision: no `_CV` volume, the default hull (as the original gives such a car).
    let (hull, _) = crate::car::collision_hull(&unit.geometry, "OBTEST");
    assert_eq!(hull.len(), 8);

    // Off again: taken down.
    modpack::set_enabled(&mods_dir(), "obtest-car", false).unwrap();
    mount(&[]);
    assert!(ob_core::game_fs::added_names().is_empty());
    assert!(ob_core::game_fs::read(&game, &rel("OBTEST")).is_err());
    std::fs::remove_file(mods_dir().join(modpack::ORDER_FILE)).unwrap();
    mount(&[]);
    for d in [home, cache] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// A pack carries its add-on vinyls: `vinyls/vinyls.toml` and the pictures of each declared vinyl (and nothing the
/// file does not declare), marked as affecting play; a file that does not read is not carried.
#[test]
fn a_pack_carries_add_on_vinyls_and_their_pictures() {
    let _serial = serial();
    let _c = ob_core::cache::override_dir(scratch("vinyls_text-cache"));
    let maps = scratch("vinyls_text");
    make(&maps, "stripes", &MapMod { name: "Stripes".into(), ..Default::default() }, false);
    let dir = maps.join("stripes");
    let toml = "[[vinyl]]\nid = \"stripe\"\ngroup = \"Stripes\"\nremap = true\n";
    std::fs::create_dir_all(dir.join("vinyls/images/STRIPE")).unwrap();
    std::fs::create_dir_all(dir.join("vinyls/images/OTHER")).unwrap();
    std::fs::write(dir.join("vinyls/vinyls.toml"), toml).unwrap();
    for f in ["STRIPE/PEUGOT.png", "STRIPE/PEUGOT.mask.png", "OTHER/PEUGOT.png"] {
        image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255])).save(dir.join("vinyls/images").join(f)).unwrap();
    }
    let out = scratch("vinyls_text-out");
    let e = export_map_mod(&maps, "stripes", &out, None, &opts()).unwrap();
    let root = scratch("vinyls_text-root");
    unpack(&e.to, &root);
    assert_eq!(std::fs::read_to_string(root.join("vinyls/vinyls.toml")).unwrap(), toml);
    assert!(root.join("vinyls/images/STRIPE/PEUGOT.png").is_file() && root.join("vinyls/images/STRIPE/PEUGOT.mask.png").is_file());
    assert!(!root.join("vinyls/images/OTHER").exists(), "a picture of an undeclared vinyl is not carried");
    let manifest = std::fs::read_to_string(root.join("pack.toml")).unwrap();
    assert!(manifest.contains("\"cars\"") && manifest.contains("affects_play = true"), "{manifest}");
    // The unpacked folder reads as the mod does.
    let v = crate::car::addon_vinyls::read_declarations(toml, "x", &root).unwrap();
    assert_eq!(v[0].art_cars(), ["PEUGOT"]);
    std::fs::write(dir.join("vinyls/vinyls.toml"), "[[vinyl]\nnot toml").unwrap();
    let e = export_map_mod(&maps, "stripes", &out, None, &opts()).unwrap();
    let r2 = scratch("vinyls_text-root2");
    unpack(&e.to, &r2);
    assert!(!r2.join("vinyls").exists());
    for d in [maps, out, root, r2] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// The example mod (`examples/mod-pack/garage-example`): exported as a pack, switched on, its car unit is the one the
/// test car's generator writes and reads through the car load, and its record overlays read.
#[test]
fn the_example_pack_exports_mounts_and_reads() {
    let _serial = serial();
    let home = scratch("example-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("example-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let game = ob_core::game_root();
    let maps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/mod-pack");
    let out = scratch("example-out");
    let e = export_map_mod(&maps, "garage-example", &out, None, &ExportOpts { licence: Some("CC0-1.0"), ..opts() }).unwrap();
    assert_eq!(modpack::import(&mods_dir(), &e.to, &engine()).unwrap(), "garage-example");
    modpack::set_enabled(&mods_dir(), "garage-example", true).unwrap();
    mount(&[]);
    assert_eq!(ob_core::game_fs::added_names(), ["OBGARAGE"]);
    let rel = |f: &str| format!("CARS/OBGARAGE/{f}");
    assert_eq!(ob_core::game_fs::read(&game, &rel("GEOMETRY.BIN")).unwrap(), crate::car::sample_unit::geometry("OBGARAGE"));
    let unit = crate::car::UnitFiles::load(&game, "OBGARAGE").unwrap();
    let names: Vec<&str> = unit.solids.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, crate::car::sample_unit::solid_names("OBGARAGE"));
    // Its vinyl is declared and listed for the added car, the one it has a picture for.
    let declared = crate::car::addon_parts::declared();
    assert_eq!(declared.vinyls.len(), 1);
    assert_eq!(declared.vinyls[0].art_cars(), ["OBGARAGE"]);
    assert!(crate::car::addon_vinyls::images(&declared.vinyls[0], "OBGARAGE").is_some());
    // The overlays read for the kinds they name and no other.
    let roots = overlay_roots();
    assert!(roots.iter().any(|r| r.0 == "garage-example"));
    for kind in ["car", "event"] {
        let (stack, refused) = ob_asset_format::records::Stack::load(kind, &roots);
        assert!(refused.is_empty(), "{kind}: {refused:?}");
        assert_eq!(stack.packs(), ["garage-example"], "{kind}");
    }
    modpack::set_enabled(&mods_dir(), "garage-example", false).unwrap();
    mount(&[]);
    assert!(ob_core::game_fs::added_names().is_empty());
    std::fs::remove_file(mods_dir().join(modpack::ORDER_FILE)).unwrap();
    mount(&[]);
    for d in [home, cache, out] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// A pack folder `id` in the mods folder that adds the test car unit `unit` (when given) and declares `added`.
fn car_pack(id: &str, unit: Option<&str>, added: &str) -> PathBuf {
    let dir = mods_dir().join(id);
    std::fs::create_dir_all(dir.join("cars")).unwrap();
    std::fs::write(
        dir.join("pack.toml"),
        format!(
            "format = 2\nkind = \"mod\"\nid = \"{id}\"\nname = \"Test car\"\nversion = \"1.0.0\"\nauthors = [\"Test\"]\n\
             licence = \"CC0-1.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"cars\"]\n"
        ),
    )
    .unwrap();
    if let Some(u) = unit {
        crate::car::sample_unit::write(&dir.join("cars").join(u), u).unwrap();
    }
    std::fs::write(dir.join(crate::car::added::FILE), added).unwrap();
    dir
}

#[test]
fn a_pack_file_carries_the_mods_car_builds() {
    let _serial = serial();
    let _c = ob_core::cache::override_dir(scratch("builds-cache"));
    let maps = scratch("builds");
    make(&maps, "garage", &mov("Garage", 1.0), false);
    let b = maps.join("garage").join("builds");
    std::fs::create_dir_all(&b).unwrap();
    let build = |name: &str, pack: &str| {
        format!(
            "format = \"overbright-car-build\"\nversion = 1\nname = \"{name}\"\ncar = \"OBTEST\"\npack = \"{pack}\"\n\n[parts]\n"
        )
    };
    std::fs::write(b.join("mine.toml"), build("Mine", "this mod")).unwrap();
    std::fs::write(b.join("other.toml"), build("Other", "some-pack")).unwrap();
    std::fs::write(b.join("junk.toml"), "format = \"something-else\"\n").unwrap();
    std::fs::write(b.join("broken.toml"), "= not toml").unwrap();
    let out = scratch("builds-out");
    let e = export_map_mod(&maps, "garage", &out, None, &opts()).unwrap();
    let p = ob_asset_format::bundle::Bundle::open(&e.to, ob_asset_format::bundle::Kind::PackFile).unwrap();
    p.verify().unwrap();
    let read = |path: &str| String::from_utf8(p.read(p.get(path).unwrap()).unwrap().into_owned()).unwrap();
    let paths: Vec<&str> = p.entries().iter().map(|e| e.path.as_str()).filter(|x| x.starts_with("builds/")).collect();
    assert_eq!(paths, ["builds/mine.toml", "builds/other.toml"], "only the builds that read");
    assert!(read("builds/mine.toml").contains("pack = \"garage\""), "the mod itself is the pack, by its id");
    assert!(read("builds/other.toml").contains("pack = \"some-pack\""));
    assert!(read("pack.toml").contains("\"cars\""), "the contents name the cars family");
    // No builds folder: nothing of it in the pack.
    make(&maps, "plain", &mov("Plain", 1.0), false);
    let e = export_map_mod(&maps, "plain", &out, None, &opts()).unwrap();
    let p = ob_asset_format::bundle::Bundle::open(&e.to, ob_asset_format::bundle::Kind::PackFile).unwrap();
    assert!(!p.entries().iter().any(|e| e.path.starts_with("builds/")));
    let _ = std::fs::remove_dir_all(maps);
    let _ = std::fs::remove_dir_all(out);
}

/// A pack folder `id` in the mods folder that declares add-on parts (`cars/parts.toml`).
fn parts_pack(id: &str, parts: &str) -> PathBuf {
    let dir = mods_dir().join(id);
    std::fs::create_dir_all(dir.join("cars")).unwrap();
    std::fs::write(
        dir.join("pack.toml"),
        format!(
            "format = 2\nkind = \"mod\"\nid = \"{id}\"\nname = \"Test parts\"\nversion = \"1.0.0\"\nauthors = [\"Test\"]\n\
             licence = \"CC0-1.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"cars\"]\n"
        ),
    )
    .unwrap();
    std::fs::write(dir.join(crate::car::addon_parts::FILE), parts).unwrap();
    dir
}

/// One pack with an added car and an add-on part for an original car (the example pack's shape): the part sits last
/// in that car's walk of its slot, as it does from a pack with parts alone.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_added_part_sits_last_beside_an_added_car() {
    use crate::car::{addon_parts, added};
    use ob_formats::formats::part_data::PartDb;
    let _serial = serial();
    let home = scratch("carparts-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("carparts-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let game = ob_core::game_root();
    let globalb = crate::car::shared_file(&ob_core::game_fs::path(&game, "GLOBAL/GLOBALB.BUN")).unwrap();
    let base_db = PartDb::load(&globalb).unwrap();
    let stock = base_db.stock("PEUGOT", 9).expect("the 206's stock hood").hash;
    let dir = car_pack("obcarparts", Some("OBCP"), "[[added]]\nname = \"OBCP\"\ncopy_of = \"PEUGOT\"\n");
    std::fs::write(
        dir.join(addon_parts::FILE),
        format!("[[part]]\ncar = \"PEUGOT\"\nslot = 9\nname = \"OB HOOD\"\ncopy_of = \"0x{stock:08X}\"\nlevel = 1\n"),
    )
    .unwrap();
    modpack::set_enabled(&mods_dir(), "obcarparts", true).unwrap();
    mount(&[]);
    assert!(added::is_added("OBCP"));
    let hood = addon_parts::part_hash("obcarparts", "OB HOOD");
    let db = added::part_db(&globalb).unwrap();
    let walk: Vec<u32> = db.slot_parts("PEUGOT", 9).iter().map(|p| p.hash).collect();
    let was: Vec<u32> = base_db.slot_parts("PEUGOT", 9).iter().map(|p| p.hash).collect();
    assert_eq!(walk, [was, vec![hood]].concat(), "the 206's hoods, the added one last");
    // Its attributes are its source's (the shops' name string among them), so the browser names it by its own name:
    // an add-on part is told apart by its group; no part of the game's, nor the added car's, is.
    let p = db.find("PEUGOT", 9, Some(hood), None).unwrap();
    assert!(db.in_added_walk(p));
    assert_eq!(db.string(p.name as u32).as_deref(), Some("OB HOOD"));
    assert!(db.parts.iter().filter(|q| q.hash != hood).all(|q| !db.in_added_walk(q)));
    assert!(base_db.parts.iter().all(|q| !base_db.in_added_walk(q)));
    modpack::set_enabled(&mods_dir(), "obcarparts", false).unwrap();
    mount(&[]);
    std::fs::remove_file(mods_dir().join(modpack::ORDER_FILE)).ok();
    for d in [dir, home, cache] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// Add-on parts over the game's data: a part for one car and one for every car, from a pack. Every original car's walk
/// of every slot is the original's with the added parts after it (so no owned-part bit of a native save moves); the
/// added part is listed, found by its hash, named and drawn with its source's solids; switched off, nothing is left.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn added_parts_sit_last_in_every_walk() {
    use crate::car::{addon_parts, added, parse_car_types};
    use ob_formats::formats::part_data::{PartDb, SLOT_TYPES};
    let _serial = serial();
    let home = scratch("parts-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("parts-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let game = ob_core::game_root();
    let globalb = crate::car::shared_file(&ob_core::game_fs::path(&game, "GLOBAL/GLOBALB.BUN")).unwrap();
    let base_db = PartDb::load(&globalb).unwrap();
    let types = parse_car_types(&globalb).unwrap();
    let src = *base_db.slot_parts("PEUGOT", 9).iter().find(|p| p.level >= 1).expect("PEUGOT has an upgraded spoiler");
    let src_solids = base_db.solids(&src, "PEUGOT");
    assert!(!src_solids.is_empty());
    parts_pack(
        "obparts",
        &format!(
            "[[part]]\ncar = \"PEUGOT\"\nslot = 9\nname = \"OB TEST SPOILER\"\ncopy_of = \"0x{:08X}\"\n\n\
             [[part]]\ncar = \"*\"\nslot = 9\nname = \"OB LIP\"\ncopy_of = \"0x{:08X}\"\nlevel = 2\n",
            src.hash, src.hash
        ),
    );
    mount(&[]);
    assert!(addon_parts::declared().parts.is_empty(), "off: nothing declared");
    assert_eq!(added::part_db(&globalb).unwrap().groups.len(), base_db.groups.len());
    modpack::set_enabled(&mods_dir(), "obparts", true).unwrap();
    mount(&[]);
    assert!(crate::mod_packs::active().iter().any(|p| p.id == "obparts" && p.affects_play), "a pack with parts affects play");
    let db = added::part_db(&globalb).unwrap();
    assert_eq!(db.groups.len(), base_db.groups.len() + 2, "one group per pack and car, after the last");
    assert_eq!(db.parts.len(), base_db.parts.len() + 2);
    let (mine, all) = (addon_parts::part_hash("obparts", "OB TEST SPOILER"), addon_parts::part_hash("obparts", "OB LIP"));
    assert!(addon_parts::is_added(mine) && addon_parts::is_added(all) && !addon_parts::is_added(src.hash));
    let hashes = |db: &PartDb, car: &str, slot: usize| db.slot_parts(car, slot).iter().map(|p| p.hash).collect::<Vec<_>>();
    for t in &types {
        for slot in 0..SLOT_TYPES.len() {
            let was = hashes(&base_db, &t.name, slot);
            let now = hashes(&db, &t.name, slot);
            let extra: Vec<u32> = match (t.name.as_str(), slot) {
                ("PEUGOT", 9) => vec![mine, all],
                (_, 9) => vec![all],
                _ => vec![],
            };
            assert_eq!(now, [was, extra].concat(), "{} slot {slot}: the original's parts first, the added last", t.name);
        }
    }
    let p = db.find("PEUGOT", 9, Some(mine), None).expect("found by its hash");
    assert_eq!((p.level, db.string(p.name as u32).as_deref()), (src.level, Some("OB TEST SPOILER")));
    assert_eq!(db.solids(p, "PEUGOT"), src_solids, "it draws its source's solids");
    assert_eq!(db.find("FOCUS", 9, Some(all), None).map(|p| p.level), Some(2), "the level it was given");
    assert!(db.find("FOCUS", 9, Some(mine), None).is_none(), "not for another car");
    assert_eq!(db.stock("PEUGOT", 9).map(|p| p.hash), base_db.stock("PEUGOT", 9).map(|p| p.hash));
    // Off: nothing is left.
    modpack::set_enabled(&mods_dir(), "obparts", false).unwrap();
    mount(&[]);
    assert!(addon_parts::declared().parts.is_empty());
    assert!(!addon_parts::is_added(mine));
    assert_eq!(added::part_db(&globalb).unwrap().parts.len(), base_db.parts.len());
    std::fs::remove_file(mods_dir().join(modpack::ORDER_FILE)).ok();
    mount(&[]);
    for d in [home, cache] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// The registry over the game's data, through two packs: each declares OBTEST (a copy of PEUGOT in one, FOCUS in the
/// other) and brings its unit. The stronger pack's car is kept with type slot 47, the other is in the clash list. The
/// added car loads through the game's own car load with PEUGOT's values and its own copied parts; the 46 base types,
/// every base car's part walks and the presets the game has stay as they were. Switched off, nothing is left.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn added_cars_go_through_the_one_registry() {
    use crate::car::{NATIVE_CAR_TYPES, added, parse_car_types, parse_presets};
    use ob_formats::formats::part_data::{PartDb, SLOT_TYPES};
    let _serial = serial();
    let home = scratch("registry-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("registry-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let game = ob_core::game_root();
    let globalb = crate::car::shared_file(&ob_core::game_fs::path(&game, "GLOBAL/GLOBALB.BUN")).unwrap();
    let base_types = parse_car_types(&globalb).unwrap();
    let base_presets = parse_presets(&globalb);
    let base_db = PartDb::load(&globalb).unwrap();
    assert_eq!(base_types.len(), NATIVE_CAR_TYPES);
    let preset_src = base_presets[0].name.clone();

    car_pack(
        "obtest-a",
        Some("OBTEST"),
        &format!("[[added]]\nname = \"OBTEST\"\ncopy_of = \"PEUGOT\"\n\n[[added.preset]]\nname = \"OBTEST_STREET\"\ncopy_of = \"{preset_src}\"\n"),
    );
    car_pack("obtest-b", Some("OBTEST"), "[[added]]\nname = \"OBTEST\"\ncopy_of = \"FOCUS\"\n");
    // Off: the registry is empty and reads nothing.
    mount(&[]);
    assert!(added::registry().is_empty());
    assert!(added::added_car_types().is_empty());
    assert!(crate::car::parse_car_type_tuned(&globalb, "OBTEST", &[], &|_| false, None).is_err());

    modpack::set_enabled(&mods_dir(), "obtest-a", true).unwrap();
    modpack::set_enabled(&mods_dir(), "obtest-b", true).unwrap();
    mount(&[]);
    let reg = added::registry();
    assert_eq!(reg.added().len(), 1);
    let a = &reg.added()[0];
    assert_eq!((a.name.as_str(), a.slot), ("OBTEST", 47));
    assert_eq!(reg.clashes().len(), 1, "two packs add OBTEST");
    let clash = &reg.clashes()[0];
    assert_eq!(clash.name, "OBTEST");
    assert_eq!(clash.kept, a.source);
    assert_eq!(clash.left_out.len(), 1);
    assert_ne!(clash.left_out[0], clash.kept);
    let (kept_copy, other_copy) = if a.copy_of == "PEUGOT" { ("PEUGOT", "FOCUS") } else { ("FOCUS", "PEUGOT") };
    assert_eq!(a.copy_of, kept_copy);
    assert_ne!(kept_copy, other_copy);

    // The base lists are the original's; the added car is a list of its own.
    assert_eq!(parse_car_types(&globalb).unwrap().len(), NATIVE_CAR_TYPES);
    let types = added::added_car_types();
    assert_eq!(types.len(), 1);
    assert_eq!((types[0].name.as_str(), types[0].handling.type_index), ("OBTEST", 47));
    assert_eq!(added::table_index(47), base_types.iter().position(|t| t.name == kept_copy).unwrap());
    assert_eq!(added::table_index(3), 3);
    let src = base_types.iter().find(|t| t.name == kept_copy).unwrap();
    assert_eq!(types[0].stock_car, src.stock_car);
    assert_eq!(format!("{:?}", types[0].wheels), format!("{:?}", src.wheels), "the copy's values");

    // Parts: every base car's walk of every slot is the same part list; the added car walks its source's parts.
    let db = added::part_db(&globalb).unwrap();
    assert_eq!(db.groups.len(), base_db.groups.len() + 1);
    let hashes = |db: &PartDb, car: &str, slot: usize| db.slot_parts(car, slot).iter().map(|p| p.hash).collect::<Vec<_>>();
    for t in &base_types {
        for slot in 0..SLOT_TYPES.len() {
            assert_eq!(hashes(&db, &t.name, slot), hashes(&base_db, &t.name, slot), "{} slot {slot}", t.name);
        }
    }
    for slot in 0..SLOT_TYPES.len() {
        assert_eq!(hashes(&db, "OBTEST", slot), hashes(&base_db, kept_copy, slot), "OBTEST slot {slot}");
    }

    // Presets: the base ones in their places, the added car's after them (only when its pack is the kept one).
    let presets = parse_presets(&globalb);
    for (x, y) in presets.iter().zip(&base_presets) {
        assert_eq!((&x.name, &x.car), (&y.name, &y.car));
    }
    if kept_copy == "PEUGOT" {
        assert_eq!(presets.len(), base_presets.len() + 1);
        assert_eq!((presets.last().unwrap().name.as_str(), presets.last().unwrap().car.as_str()), ("OBTEST_STREET", "OBTEST"));
    }

    // The game's car load: the record, the unit's files and the copied stock parts (the unit's OBTEST_KIT00_BODY_A
    // and OBTEST_BASE_A, drawn through the copied stock body and base parts).
    let car = crate::car::Car::load(&game, "OBTEST").unwrap();
    assert_eq!(car.car_type.handling.type_index, 47);
    assert!(car.parts.len() >= 2, "the stock body and base parts draw the unit's solids: {}", car.parts.len());

    // Off: nothing is left.
    modpack::set_enabled(&mods_dir(), "obtest-a", false).unwrap();
    modpack::set_enabled(&mods_dir(), "obtest-b", false).unwrap();
    mount(&[]);
    assert!(added::registry().is_empty());
    assert!(added::part_db(&globalb).unwrap().groups.len() == base_db.groups.len());
    assert_eq!(parse_presets(&globalb).len(), base_presets.len());
    std::fs::remove_file(mods_dir().join(modpack::ORDER_FILE)).unwrap();
    mount(&[]);
    for d in [home, cache] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// An added car's own engine sound and 0–60 factors, with the game's files: a car that names them has them, one that
/// does not has its base car's, and every original car's stay what they are with the pack on and off.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_added_car_has_its_own_engine_and_factors() {
    use crate::car::{NATIVE_CAR_TYPES, added, parse_car_types};
    use crate::handling::{launch_factors, launch_times};
    let _serial = serial();
    let home = scratch("tables-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("tables-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    mount(&[]);
    let globalb = crate::car::shared_file(&ob_core::game_fs::path(&ob_core::game_root(), "GLOBAL/GLOBALB.BUN")).unwrap();
    let base = parse_car_types(&globalb).unwrap();
    let all = || -> Vec<_> {
        (0..NATIVE_CAR_TYPES)
            .map(|i| (added::sound_index_of(i), launch_factors(i), launch_times(&base[i].handling, i)))
            .collect()
    };
    let native = all();
    car_pack(
        "obtest-own",
        Some("OBOWN"),
        "[[added]]\nname = \"OBPLAIN\"\ncopy_of = \"PEUGOT\"\n\n[[added]]\nname = \"OBOWN\"\ncopy_of = \"PEUGOT\"\n\
         engine = \"rx7\"\nzero_60_factor = 0.5\n",
    );
    modpack::set_enabled(&mods_dir(), "obtest-own", true).unwrap();
    mount(&[]);
    let index = |n: &str| base.iter().position(|t| t.name == n).unwrap();
    let (peugot, rx7) = (index("PEUGOT"), index("RX7"));
    let slot = |n: &str| added::registry().get(n).unwrap().slot;
    let (plain, own) = (slot("OBPLAIN"), slot("OBOWN"));
    assert_eq!(all(), native, "the original cars' with the pack on");
    assert_eq!((added::sound_index_of(plain), launch_factors(plain)), (peugot, launch_factors(peugot)));
    assert_eq!((added::sound_index_of(own), added::table_index(own)), (rx7, peugot));
    assert_eq!(launch_factors(own), [0.5, launch_factors(peugot)[1]]);
    // The car as the game's lists and the dyno have it: its type index leads to its own figures.
    let h = &added::added_car_types().into_iter().find(|t| t.name == "OBOWN").unwrap().handling;
    let (its, bases) = (launch_times(h, h.type_index), launch_times(&base[peugot].handling, peugot));
    assert!((its.zero_60 / bases.zero_60 - 0.5 / launch_factors(peugot)[0]).abs() < 1e-5, "{its:?} {bases:?}");
    assert_eq!((its.zero_100, its.quarter), (bases.zero_100, bases.quarter));
    modpack::set_enabled(&mods_dir(), "obtest-own", false).unwrap();
    mount(&[]);
    assert_eq!(all(), native, "the original cars' with the pack off");
    std::fs::remove_file(mods_dir().join(modpack::ORDER_FILE)).ok();
    mount(&[]);
    for d in [home, cache] {
        let _ = std::fs::remove_dir_all(d);
    }
}

fn line_race() -> MapMod {
    use ob_map::tools::map::format::{CustomRace, RaceKind};
    let mut m = full_mod();
    let mut r = CustomRace::new("lined", 4001, RaceKind::Circuit);
    r.checkpoints = vec![glam::Vec2::new(0.0, 0.0), glam::Vec2::new(50.0, 0.25)];
    r.ai_line = vec![glam::Vec2::new(1.5, 2.0), glam::Vec2::new(-30.25, 4.125), glam::Vec2::new(10.0, 90.5)];
    m.races.push(r);
    m
}

#[test]
fn an_ai_line_goes_through_a_pack_and_back_and_a_race_without_one_is_written_as_before() {
    let _serial = serial();
    let home = scratch("ai-home");
    ob_core::platform::dirs::set_thread_data_home(home.clone());
    let cache = scratch("ai-cache");
    let _c = ob_core::cache::override_dir(cache.clone());
    set_base(None);
    let maps = scratch("ai-maps");
    let m = line_race();
    make(&maps, "lined", &m, false);
    let out = scratch("ai-out");
    let o = ExportOpts { derived_ok: true, ..opts() };
    export_map_mod(&maps, "lined", &out, None, &o).unwrap();
    modpack::import(&mods_dir(), &out.join("lined-1.0.0.obpk"), &engine()).unwrap();
    modpack::set_enabled(&mods_dir(), "lined", true).unwrap();
    let back = mount(&[]).mods.into_iter().find(|x| x.0 == "lined").unwrap().1;
    let root = root_of("lined").unwrap();
    // The race with a line is an ob.race/1.1 file with its `ai_line`; the race without one is the 1.0 file as always.
    let with = std::fs::read_to_string(root.join("races/lined.toml")).unwrap();
    assert!(with.starts_with("schema = \"ob.race/1.1\"\n") && with.contains("ai_line = [[1.5, 2.0], [-30.25, 4.125], [10.0, 90.5]]\n"), "{with}");
    let without = std::fs::read_to_string(root.join("races/sprint.toml")).unwrap();
    assert!(without.starts_with("schema = \"ob.race/1.0\"\n") && !without.contains("ai_line"), "{without}");
    // The pack read back is the same race, line included; the others are unchanged.
    for r in &m.races {
        let b = back.races.iter().find(|b| b.id == r.id).unwrap();
        assert_eq!(b.ai_line, r.ai_line, "{}", r.id);
        assert_eq!(b.checkpoints, r.checkpoints);
    }
    // The Changes page's layer carries the line, and only for the race that has one.
    let (_, _, races) = layers(&back, "lined");
    let has = |id: &str| races.entries.iter().find(|e| e.key.ends_with(id)).unwrap().fields.contains_key("ai_line");
    assert!(has(":lined") && !has(":sprint"));
    // The race files are read by the format's own reader too: a 1.0 file with a line, or a 1.2 file, is refused.
    assert!(read_race(&with.replace("ob.race/1.1", "ob.race/1.0"), "lined").unwrap_err().contains("ai_line"));
    assert!(read_race(&with.replace("ob.race/1.1", "ob.race/1.2"), "lined").unwrap_err().contains("newer Overbright"));
    assert!(read_race(&with.replace("[10.0, 90.5]", "[10.0]"), "lined").is_err());
    // The same export twice is the same bytes.
    let a = std::fs::read(out.join("lined-1.0.0.obpk")).unwrap();
    export_map_mod(&maps, "lined", &out, None, &o).unwrap();
    assert_eq!(a, std::fs::read(out.join("lined-1.0.0.obpk")).unwrap());
    for d in [home, cache, maps, out] {
        let _ = std::fs::remove_dir_all(d);
    }
}
