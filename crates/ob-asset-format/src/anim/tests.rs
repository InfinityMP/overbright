use super::banks::{ANIM_BANKS, ANIM_GLOBALB, ANIM_PARTS};
use super::keys::{self, Authored, Change};
use super::merge::Merged;
use super::scene::{self, SCENES};
use super::table::{self, SCENE_TABLE};
use super::*;
use crate::graduate::{Kind, MemItems};
use crate::roads_text::testkit;
use crate::{Rule, text};

/// Every file of a folder of the install, as (game path, bytes).
fn files(dir: &str) -> Vec<(String, Vec<u8>)> {
    let Some(root) = testkit::install() else { return Vec::new() };
    let mut v: Vec<_> = std::fs::read_dir(root.join(dir))
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| (format!("{dir}/{}", e.file_name().to_string_lossy()), std::fs::read(e.path()).unwrap()))
        .collect();
    v.sort();
    v
}

fn round(kind: &'static dyn Kind, unit: &str, files: &[(String, Vec<u8>)]) -> (MemItems, usize) {
    let f: Vec<(&str, Vec<u8>)> = files.iter().map(|(p, b)| (p.as_str(), b.clone())).collect();
    testkit::kind_round(kind, unit, &f)
}

fn count(i: &MemItems, end: &str) -> usize {
    i.0.keys().filter(|k| k.ends_with(end)).count()
}

/// The objects of the items under `prefix`, in order, as the game reads them.
fn open_objects(i: &MemItems, prefix: &str) -> Vec<Vec<u8>> {
    (0..).map_while(|n| i.0.get(&format!("{prefix}{n}.eagl")).cloned()).collect()
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_scene_round_trips_and_reads_the_same() {
    let all = files("NIS");
    let (banks, n) = round(&ANIM_BANKS, "scenes", &all);
    assert_eq!((n, count(&banks, ".eagl"), count(&banks, "/bundle.banks.toml")), (116 + 83, 199, 42));
    for (p, b) in all.iter().filter(|f| f.0.ends_with("_BundleB.bun")) {
        let want = Objects::of(b);
        let got = open_objects(&banks, &super::banks::prefix_of(p).unwrap());
        let originals = bundle::chunks(b, 0).filter(|c| c.id == BANK || c.id == SKELETON).map(|c| c.aligned(16).to_vec());
        assert_eq!(got, originals.collect::<Vec<_>>(), "{p}");
        assert!(want.skeletons().is_ok() && !want.channels(&|_| true).is_empty(), "{p}");
    }
    let (scenes, n) = round(&SCENES, "scenes", &all);
    assert_eq!((n, count(&scenes, "/scene.toml")), (42 + 410, 42));
    let tracks = all.iter().filter(|f| f.0.ends_with("_EvtTrk.txt")).count();
    assert_eq!(count(&scenes, "/events.toml"), tracks);
    assert!(tracks > 30, "{tracks} event tracks");
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_world_and_part_animation_round_trips() {
    let (mut banks, mut odd) = (0, 0);
    for f in files("TRACKS").into_iter().filter(|f| super::banks::prefix_of(&f.0).is_some()) {
        let unit = crate::import::unit_of(&f.0);
        let (i, n) = round(&ANIM_BANKS, &unit, &[f]);
        assert_eq!(n, count(&i, ".eagl"));
        banks += n;
        for (_, b) in i.0.iter().filter(|x| x.0.ends_with("banks.toml")) {
            odd += std::str::from_utf8(b).unwrap().matches("decodes = false").count();
        }
    }
    assert_eq!((banks, odd), (103, 22));
    let Some(root) = testkit::install() else { return };
    let (mut cars, mut banks) = (0, 0);
    for e in std::fs::read_dir(root.join("CARS")).unwrap().flatten().filter(|e| e.path().is_dir()) {
        let car = e.file_name().to_string_lossy().into_owned();
        let Some(f) = files(&format!("CARS/{car}")).into_iter().find(|f| f.0.to_uppercase().ends_with("/PARTS_ANIMATIONS.BIN"))
        else {
            continue;
        };
        let (i, n) = round(&ANIM_PARTS, &format!("cars-{car}"), std::slice::from_ref(&f));
        assert_eq!((n, count(&i, "pivots.toml")), (count(&i, ".eagl") + 1, 1), "{car}");
        (cars, banks) = (cars + 1, banks + n - 1);
        // The channels and the rest matrices as the game has them.
        let objects = open_objects(&i, &super::banks::prefix_of(&f.0).unwrap());
        let open: Vec<_> = objects.iter().flat_map(|b| zam::parse_bank(b).unwrap()).collect();
        assert_eq!(open, Objects::of(&f.1).part_channels().unwrap(), "{car}");
        let pivots = i.0.iter().find(|x| x.0.ends_with("pivots.toml")).unwrap().1;
        let doc = text::parse_toml(std::str::from_utf8(pivots).unwrap()).unwrap();
        let made = ob_formats::formats::part_anim_data::PartAnimations::from_parts(&car, open, super::banks::pivot_matrices(&doc).unwrap());
        let game = ob_formats::formats::part_anim_data::PartAnimations::parse(&f.1, &car).unwrap();
        let sorted = |a: &ob_formats::formats::part_anim_data::PartAnimations| {
            let mut v: Vec<_> = a.animations.iter().map(|(k, a)| format!("{k} {a:?}")).collect();
            v.sort();
            (v, format!("{:?}", a.pivots))
        };
        assert_eq!(sorted(&made.unwrap()), sorted(&game), "{car}");
    }
    assert_eq!((cars, banks), (29, 585));
    let global: Vec<_> = files("GLOBAL").into_iter().filter(|f| f.0.eq_ignore_ascii_case("GLOBAL/GLOBALB.BUN")).collect();
    let chunks = crate::region_items::chunks_of(&global[0].1, &[BANK, SKELETON]).len();
    // A plug-in: its host's decode asks it.
    let input = crate::graduate::UnitInput {
        unit: "global",
        form: crate::graduate::Form::Original,
        files: vec![crate::graduate::InputFile {
            path: &global[0].0,
            bytes: (&global[0].1).into(),
            original_size: global[0].1.len() as u64,
            sha256: [0; 32],
        }],
    };
    let d = crate::graduate::multi::compose(vec![&crate::cars::CARS, &ANIM_GLOBALB]).unwrap().decode(&input).unwrap();
    assert_eq!((chunks, d.items.iter().filter(|i| i.path.ends_with(".eagl")).count()), (2, 2));
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_scene_table_round_trips() {
    let f: Vec<_> = files("GLOBAL").into_iter().filter(|f| f.0.eq_ignore_ascii_case("GLOBAL/InGameCommon.bun")).collect();
    let (i, n) = round(&SCENE_TABLE, "global", &f);
    assert_eq!((n, i.0.len()), (1, 1));
    let t = String::from_utf8(i.0.values().next().unwrap().clone()).unwrap();
    assert!(t.contains("scene = \"scene:IntroNis08\"") && t.contains("scene = \"scene:ShopEnter1\""), "{t}");
    // A race start changed by its place; the rest stays.
    let mut m = Merged::new(&t, table::TABLE_LISTS).unwrap();
    let check = |d: &toml::Table| table::parse(d).map(drop);
    let add = |m: &mut Merged, body: &str| m.add(&format!("schema = \"ob.scene-table/1.0\"\n{body}"), &check);
    add(&mut m, "race_start = [{ index = 3, scene = \"scene:IntroNis12\", variant = 1 }]\n").unwrap();
    add(&mut m, "track_list = [[], [{ index = 0, endings = 2 }]]\n").unwrap();
    let (was, now) = (table::parse(&text::parse_toml(&t).unwrap()).unwrap(), table::parse(&m.result()).unwrap());
    let differ: Vec<usize> = (0..was.len()).filter(|&k| was[k] != now[k]).collect();
    assert!(!differ.is_empty() && differ.iter().all(|k| (0x40..0x45).contains(k) || (0x91C + 10..0x91C + 12).contains(k)), "{differ:x?}");
    assert_eq!(now[0x44], 1);
    let refused = add(&mut m, "race_start = [{ index = 900, variant = 1 }]\n").unwrap_err();
    assert_eq!(refused.rule, Rule::Mrg4);
    assert_eq!(add(&mut m, "ending = [{ op = \"add\", scene = \"scene:A\" }]\n").unwrap_err().rule, Rule::Mrg3);
    assert_eq!(table::parse(&m.result()).unwrap(), now, "a refused file changes nothing");
}

const EVENTS: &str = "// a comment\nEVENT: 0.0f  WORLD_MESSAGE DOOR_POSITION 0.0f 007\r\n  EVENT:\t21 CAR_AUDIO_PATTERN 1 3 1.5f // why\nOTHER: 3\n\n";

#[test]
fn events_keep_the_words_the_game_reads() {
    let round = |t: &str| {
        let f = vec![("NIS/Scene_Made_EvtTrk.txt".to_string(), t.as_bytes().to_vec())];
        let (i, _) = round(&SCENES, "scenes", &f);
        i.0.get("scenes/Made/events.toml").map(|b| String::from_utf8(b.clone()).unwrap())
    };
    let t = round(EVENTS).unwrap();
    let e = scene::parse_events(&text::parse_toml(&t).unwrap()).unwrap();
    let lines = "EVENT: 0.0 WORLD_MESSAGE DOOR_POSITION 0.0 7\nEVENT: 21 CAR_AUDIO_PATTERN 1 3 1.5\n";
    assert_eq!(scene::track_text(&e), lines);
    assert!(t.contains("args = [\"DOOR_POSITION\", 0.0, 7]"), "{t}");
    assert!(round("EVENT: 5\n").is_none(), "a line without a kind keeps the file whole");
    // Whole numbers keep their point, so they are never read as a car's number.
    let e = scene::parse_events(&text::parse_toml("schema = \"ob.scene-events/1.0\"\nevent = [{ frame = 1e3, kind = \"A\", args = [2.0, \"-x\", -3] }]\n").unwrap());
    assert_eq!(scene::track_text(&e.unwrap()), "EVENT: 1000.0 A 2.0 -x -3\n");
    for bad in ["args = [\"1.5f\"]", "args = [\"a b\"]", "args = [true]", "args = [inf]", "other = 1"] {
        let d = format!("schema = \"ob.scene-events/1.0\"\n[[event]]\nframe = 1\nkind = \"A\"\n{bad}\n");
        assert!(scene::parse_events(&text::parse_toml(&d).unwrap()).is_err(), "{bad}");
    }
}

#[test]
fn a_pack_changes_adds_and_removes_events_by_their_place() {
    let base = "schema = \"ob.scene-events/1.0\"\nevent = [{ frame = 1, kind = \"A\" }, { frame = 2, kind = \"B\" }, { frame = 3, kind = \"C\" }]\n";
    let check = |d: &toml::Table| scene::parse_events(d).map(drop);
    let mut m = Merged::new(base, scene::EVENT_LISTS).unwrap();
    let add = |m: &mut Merged, body: &str| m.add(&format!("schema = \"ob.scene-events/1.0\"\n{body}\n"), &check);
    add(&mut m, "event = [{ index = 0, disabled = true }, { op = \"add\", frame = 9, kind = \"D\" }]").unwrap();
    // The next pack still counts in the original's list.
    add(&mut m, "event = [{ index = 1, frame = 2.5 }]").unwrap();
    let lines = |m: &Merged| scene::track_text(&scene::parse_events(&m.result()).unwrap());
    assert_eq!(lines(&m), "EVENT: 2.5 B\nEVENT: 3 C\nEVENT: 9 D\n");
    assert!(add(&mut m, "event = [{ index = 3, frame = 4 }]").is_err(), "an added event is not the original's fourth");
    assert!(add(&mut m, "event = [{ frame = 4, kind = \"E\" }]").is_err());
    assert!(m.add("schema = \"ob.scene/1.0\"\nname = \"A\"\n", &check).is_err());
    assert_eq!(lines(&m), "EVENT: 2.5 B\nEVENT: 3 C\nEVENT: 9 D\n");
}

fn bank(channel: &str) -> String {
    format!("schema = \"ob.anim-banks/1.0\"\n[[object]]\nkind = \"bank\"\nencoding = \"keys\"\n[[object.channel]]\n{channel}\n")
}

#[test]
fn authored_channels_take_the_places_of_the_games() {
    let none = |_: &str| None;
    let rows = "slots = [20, 21, 22]\nframes = 4\nrows = [[0, 0, 0], [1.5, 2, 3]]";
    let (c, bad) = keys::parse_changes(&bank(&format!("name = \"P_t\"\nop = \"replace\"\n{rows}")), &none).unwrap();
    assert!(bad.is_empty(), "{bad:?}");
    let mut list: Vec<(String, Channel)> = ["P_q", "P_t", "O_t", "P_t"]
        .map(|n| (n.to_string(), Channel { kinds: vec![1], slots: vec![], frame_count: 0, frames: vec![] }))
        .into();
    assert!(keys::apply(&mut list, &c, &|_| false).is_empty());
    for i in [1, 3] {
        let ch = &list[i].1;
        assert_eq!((ch.slots.clone(), ch.frame_count, ch.frames.len()), (vec![20, 21, 22], 4, 4));
        assert_eq!((ch.frames[1].clone(), ch.frames[3].clone()), (vec![1.5, 2.0, 3.0], vec![1.5, 2.0, 3.0]), "the last key holds");
    }
    assert!(list[0].1.frames.is_empty() && list[2].1.frames.is_empty());
    // The same keys from a file of floats.
    let floats: Vec<u8> = [9.0f32, 0.0, 0.0, 0.0, 1.5, 2.0, 3.0].iter().flat_map(|f| f.to_le_bytes()).collect();
    let d = "values = { file = \"k.bin\", offset = 4, count = 6, layout = \"anim_f32\" }";
    let src = bank(&format!("name = \"P_t\"\nop = \"replace\"\nslots = [20, 21, 22]\nwidth = 3\nframes = 4\n{d}"));
    assert_eq!(keys::parse_changes(&src, &|f| (f == "k.bin").then(|| floats.clone())).unwrap().0, c);
    assert_eq!(keys::parse_changes(&src, &none).unwrap().1.len(), 1, "a missing file leaves the channel out");
    // Off, add, and what is refused.
    let (off, _) = keys::parse_changes(&bank("name = \"P_t\"\nop = \"merge\"\ndisabled = true"), &none).unwrap();
    assert!(keys::apply(&mut list, &off, &|_| false).is_empty());
    assert_eq!(list.iter().map(|x| &x.0[..]).collect::<Vec<_>>(), ["P_q", "O_t"]);
    assert_eq!(keys::apply(&mut list, &off, &|_| false)[0].rule, Rule::Mrg1);
    assert_eq!(keys::apply(&mut list, &off, &|n| n == "P_t")[0].rule, Rule::Ani8);
    let (new, _) = keys::parse_changes(&bank(&format!("name = \"O_t\"\nop = \"add\"\n{rows}")), &none).unwrap();
    assert_eq!(keys::apply(&mut list, &new, &|_| false)[0].rule, Rule::Mrg2);
    for (bad, rule) in [
        ("slots = [1, 2]\nrows = [[0, 0, 0]]", Rule::Ani3),
        ("slots = [1]\nrows = []", Rule::Ani3),
        ("slots = [1]\nrows = [[nan]]", Rule::Ani3),
        ("slots = [1]\nrows = [[0]]\nframes = 0", Rule::Conv6),
        ("slots = [1]\nrows = [[0]]\nvalues = {}", Rule::Ani3),
        ("rows = [[0]]", Rule::Conv5),
    ] {
        let (c, b) = keys::parse_changes(&bank(&format!("name = \"P_t\"\nop = \"replace\"\n{bad}")), &none).unwrap();
        assert!(c.is_empty() && b[0].rule == rule, "{bad}: {b:?}");
    }
    // The text a mod starts from reads back as the same keys.
    let k = Authored { slots: vec![16, 17], frames: 9, width: 2, values: vec![0.1, -0.0, 1e-9, 7.0] };
    let (c, _) = keys::parse_changes(&keys::write(&[("X_q".into(), k.clone())]), &none).unwrap();
    assert_eq!(c, [keys::ChannelChange { name: "X_q".into(), change: Change::Replace(k) }]);
}

/// A scene bundle with a made header and two characters.
fn made_scene() -> Vec<u8> {
    let mut h = Vec::new();
    let put = |o: &mut Vec<u8>, v: &[u32]| v.iter().for_each(|x| o.extend_from_slice(&x.to_le_bytes()));
    put(&mut h, &[ob_formats::formats::hash::bin_hash("Made")]);
    h.extend_from_slice(b"Made\0\0\0\0\0\0\0\0\0\0\0\0");
    put(&mut h, &[0, 3, 1, 0, 1, 140, 5, 6]);
    h.extend_from_slice(b"Hi\0\0");
    let mut kids = Vec::new();
    crate::region_items::put_chunk(0x37030, &h, &mut kids);
    for k in 0..2u32 {
        let mut r: Vec<u32> = (0..36).map(|i| 1000 * (k + 1) + i).collect();
        (4..20).for_each(|i| r[i] = (i as f32).to_bits());
        r[29] = 0.5f32.to_bits();
        r[30] = 0;
        let mut b = Vec::new();
        put(&mut b, &r);
        crate::region_items::put_aligned(0x37040, 8 + kids.len() as u64, &b, &mut kids);
    }
    let mut f = Vec::new();
    crate::region_items::put_chunk(0x8003_7020, &kids, &mut f);
    f
}

#[test]
fn a_scene_round_trips_and_a_pack_changes_one_character() {
    let f = made_scene();
    let (i, n) = round(&SCENES, "scenes", &[("NIS/Scene_Made_BundleB.bun".into(), f.clone())]);
    assert_eq!((n, i.0.len()), (3, 1));
    let t = String::from_utf8(i.0["scenes/Made/scene.toml"].clone()).unwrap();
    let check = |d: &toml::Table| scene::parse(d).map(drop);
    let mut m = Merged::new(&t, scene::SCENE_LISTS).unwrap();
    let src = "schema = \"ob.scene/1.0\"\nop = \"merge\"\nlength_frames = 200\ncharacter = [{ index = 1, translation = [1, 2, 3] }]\n";
    m.add(src, &check).unwrap();
    let s = scene::parse(&m.result()).unwrap();
    let (header, characters) = scene::original_scene(&f);
    let header = header.unwrap();
    assert_eq!((s.header().length, header.length, s.header().hash), (200, 140, header.hash));
    assert_eq!(s.characters()[0], characters[0]);
    let mut want = characters[1].clone();
    want.matrix[12..15].copy_from_slice(&[1.0, 2.0, 3.0]);
    assert_eq!(s.characters()[1], want);
    assert!(!m.disabled());
    m.add("schema = \"ob.scene/1.0\"\ndisabled = true\n", &check).unwrap();
    assert!(m.disabled());
    // A header whose name is not the file's keeps the scene whole.
    let (i, n) = round(&SCENES, "scenes", &[("NIS/Scene_Other_BundleB.bun".into(), f)]);
    assert_eq!((n, i.0.len()), (0, 0));
}
