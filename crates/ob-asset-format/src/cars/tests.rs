use super::*;
use crate::graduate::{GradOptions, MemItems, UnitInput, graduate};
use crate::import::tests::{make_tree, opts};
use crate::import::{Outcome, import, read_record};
use crate::mount::BaseSet;
use ob_core::game_fs::Layer;
use ob_testkit::Scratch;

fn chunk(id: u32, body: &[u8]) -> Vec<u8> {
    let mut v = id.to_le_bytes().to_vec();
    v.extend_from_slice(&(body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    v
}

/// A record whose every byte differs (a counter pattern), with a NaN, a -0.0 and a subnormal in float places.
fn pattern(size: usize, seed: u8) -> Vec<u8> {
    let mut r: Vec<u8> = (0..size).map(|i| (i as u8).wrapping_mul(7).wrapping_add(seed) | 1).collect();
    if size < 0x240 {
        r[0x10..0x14].copy_from_slice(&f32::NAN.to_le_bytes());
        r[0x18..0x1C].copy_from_slice(&(-0.0f32).to_le_bytes());
        return r;
    }
    r[0x220..0x224].copy_from_slice(&f32::NAN.to_le_bytes());
    r[0x228..0x22C].copy_from_slice(&(-0.0f32).to_le_bytes());
    r[0x22C..0x230].copy_from_slice(&1e-40f32.to_le_bytes());
    r
}

fn car(name: &str, seed: u8) -> Vec<u8> {
    let mut r = pattern(records::CAR_SIZE, seed);
    r[..0x100].fill(0);
    r[..name.len()].copy_from_slice(name.as_bytes());
    r
}

fn globalb() -> Vec<u8> {
    let mut cars = vec![0x11u8; CAR_FILL];
    for (n, s) in [("PEUGOT", 1u8), ("FOCUS", 2), ("A3", 3)] {
        cars.extend(car(n, s));
    }
    let presets: Vec<u8> = (0..4u8).flat_map(|i| pattern(records::PRESET_SIZE, 10 + i)).collect();
    let pk: Vec<u8> = (0..3u8).flat_map(|i| pattern(records::PART_SIZE, 40 + i)).collect();
    let mut f = chunk(0x34600, &cars);
    f.extend(chunk(0, &[0xAB; 24]));
    f.extend(chunk(0x34601, b"colour names"));
    f.extend(chunk(0x34607, &[5u8; 40]));
    f.extend(chunk(0x30220, &presets));
    f.extend(chunk(0x8003_4602, &[chunk(0x34603, b"hdr"), chunk(0x34604, &[9u8; 28]), chunk(0x34609, b"x")].concat()));
    let career = |extra: &[u8]| chunk(0x8003_4A10, &[chunk(0x34A15, &pk), chunk(0x34A1C, extra)].concat());
    f.extend(career(b"costs"));
    f.extend(career(b"costs"));
    f.extend(chunk(0x8003_4A30, &[chunk(0x34A31, b"one"), chunk(0x34A31, b"one"), chunk(0x34A32, b"b")].concat()));
    f.extend_from_slice(&[1, 2, 3]);
    f
}

fn items_of(bytes: &[u8]) -> (Decoded, Vec<crate::graduate::InputFile<'_>>) {
    let input = vec![crate::graduate::InputFile {
        path: "GLOBAL/GLOBALB.BUN",
        bytes: std::borrow::Cow::Borrowed(bytes),
        original_size: bytes.len() as u64,
        sha256: [0; 32],
    }];
    let ui = UnitInput { unit: "global", form: crate::graduate::Form::Original, files: input };
    (CARS.decode(&ui).unwrap(), ui.files)
}

#[test]
fn the_layouts_cover_every_byte_once_and_carry_every_overlay_key() {
    for (rec, kind) in [(Rec::Car, records::CAR), (Rec::Preset, records::PRESET), (Rec::Package, records::PART)] {
        let l = layout(rec);
        // The preset's part slots are one list, `slots`.
        let missing: Vec<String> = l.missing(kind).into_iter().filter(|k| !k.starts_with("slot.")).collect();
        assert!(missing.is_empty(), "{kind}: {missing:?}");
        let mut at = 0;
        for c in &l.cells {
            assert_eq!(c.off, at, "{kind} {}", c.key);
            at += c.ty.len();
        }
        assert_eq!(at, l.size);
    }
}

#[test]
fn a_record_of_distinct_bytes_round_trips_through_its_text() {
    for (rec, schema, size) in [(Rec::Car, "c", records::CAR_SIZE), (Rec::Preset, "p", records::PRESET_SIZE)] {
        for seed in 0..40u8 {
            let r = pattern(size, seed.wrapping_mul(5));
            let l = layout(rec);
            let mut text = String::new();
            write_cells(l, &r, &mut text);
            let kvs = sections(&text, "none").unwrap().0;
            assert_eq!(record_of(l, &kvs, schema).unwrap(), r, "{text}");
            // Through the TOML parser as well (a hand-edited file).
            let doc = format!("{}\n", text.replace(" = ", "  =  "));
            let kvs = sections(&doc, "none").unwrap().0;
            assert_eq!(record_of(l, &kvs, schema).unwrap(), r);
        }
    }
    // Text that is not clean keeps its bytes.
    let mut r = car("X", 1);
    r[5] = b'y';
    let mut t = String::new();
    write_cells(layout(Rec::Car), &r, &mut t);
    assert!(t.contains("raw_name"), "{t}");
    assert_eq!(parse_car(&t).unwrap(), r);
    assert!(parse_car("nonsense = 1").is_err());
    assert!(parse_car("mass = 1.0\nmass = 2.0").is_err());
}

#[test]
fn a_hand_edited_value_changes_that_field_only() {
    let r = car("PEUGOT", 3);
    let mut t = car_text(&r);
    t.push_str("tyre.front.grip = 2.5\n");
    t = t.replace("tyre.front.grip = ", "tyre.front.grip_old = ");
    assert!(parse_car(&t).is_err(), "unknown field");
    let mut t = car_text(&r);
    let i = t.find("tyre.front.grip = ").unwrap();
    let j = i + t[i..].find('\n').unwrap();
    t.replace_range(i..j, "tyre.front.grip = 2.5");
    let e = parse_car(&t).unwrap();
    let at = records::field(records::CAR, "tyre.front.grip").unwrap().offset;
    assert_eq!(&e[at..at + 4], &2.5f32.to_le_bytes());
    let mut want = r.clone();
    want[at..at + 4].copy_from_slice(&2.5f32.to_le_bytes());
    assert_eq!(e, want);
}

#[test]
fn the_kind_decodes_encodes_and_loads_the_same_model() {
    let bytes = globalb();
    let (d, files) = items_of(&bytes);
    let paths: Vec<&str> = d.items.iter().map(|i| i.path.as_str()).collect();
    for p in [
        INDEX,
        "global/cars/types/PEUGOT.toml",
        "global/cars/types/A3.toml",
        PRESETS,
        "global/cars/performance.toml",
        "global/parts/costs.bin",
        "global/parts/slot-groups.bin",
        "global/parts/pool-34603.bin",
        "global/cars/ai-presets/000.bin",
        "global/cars/ai-presets/001.bin",
        "global/cars/ai-bounds.bin",
    ] {
        assert!(paths.contains(&p), "{p} in {paths:?}");
    }
    assert!(!paths.contains(&"global/cars/performance-2.toml"), "the identical second copy shares the item");
    assert!(!paths.iter().any(|p| p.contains("costs-2")));
    let items = MemItems(d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect());
    let ui = UnitInput { unit: "global", form: crate::graduate::Form::Original, files };
    let a = CARS.load_original(&ui).unwrap().hash();
    let b = CARS.load_open(&ui.unit, &items).unwrap().hash();
    assert_eq!(a, b);
    // Each node's encoder gives its chunk back.
    let f = &d.files[0];
    let mut n = 0;
    for node in f.nodes.iter().filter(|n| n.fate == Fate::Decoded) {
        let mut out = Vec::new();
        CARS.encode("global", &items, GLOBALB, node, &mut out).unwrap();
        assert_eq!(&out[..], &bytes[node.offset as usize..(node.offset + node.size) as usize], "{}", node.path);
        n += 1;
    }
    assert_eq!(n, 13, "nodes: {:?}", f.nodes.iter().map(|n| &n.path).collect::<Vec<_>>());
    // A changed item changes the model and the rebuilt bytes.
    let mut m = items.0.clone();
    let t = String::from_utf8(m["global/cars/types/FOCUS.toml"].clone()).unwrap();
    let i = t.find("tyre.front.grip = ").unwrap();
    let j = i + t[i..].find('\n').unwrap();
    let mut t2 = t.clone();
    t2.replace_range(i..j, "tyre.front.grip = 2.5");
    m.insert("global/cars/types/FOCUS.toml".into(), t2.into_bytes());
    let items2 = MemItems(m);
    assert_ne!(CARS.load_open("global", &items2).unwrap().hash(), a);
    // An index and types that name other cars are refused.
    let mut m = items.0.clone();
    m.remove("global/cars/types/A3.toml");
    assert!(CARS.load_open("global", &MemItems(m)).is_err());
}

#[test]
fn the_loader_index_gives_the_model_of_the_texts_and_never_a_stale_payload() {
    let bytes = globalb();
    let (d, files) = items_of(&bytes);
    let ui = UnitInput { unit: "global", form: crate::graduate::Form::Original, files };
    let want = CARS.load_original(&ui).unwrap().hash();
    let items = MemItems(d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect());
    let tab = read_tab(&items.0[LOAD_TAB]).expect("the decoder writes a readable index");
    let texts: Vec<&String> = items.0.keys().filter(|p| is_text_item(p)).collect();
    assert_eq!(tab.len(), texts.len(), "one entry per text item");
    for p in &texts {
        assert_eq!(tab[p.as_str()].1, &payload_of(&items, p).unwrap()[..], "{p}: the index holds the parsed payload");
    }
    let hash = |m: &BTreeMap<String, Vec<u8>>| CARS.load_open("global", &MemItems(m.clone())).unwrap().hash();
    assert_eq!(hash(&items.0), want, "with the index");
    // Without the index, with a damaged one, or one whose payloads lie: the texts decide.
    let mut m = items.0.clone();
    m.remove(LOAD_TAB);
    assert_eq!(hash(&m), want, "without the index");
    let mut m = items.0.clone();
    m.get_mut(LOAD_TAB).unwrap().truncate(20);
    assert_eq!(hash(&m), want, "a damaged index");
    let mut m = items.0.clone();
    let mut tampered = items.0[LOAD_TAB].clone();
    *tampered.last_mut().unwrap() ^= 0xFF;
    m.insert(LOAD_TAB.into(), tampered);
    assert_ne!(hash(&m), want, "the index is trusted while its digests match (derived data, like the meshes' index)");
    // The encoder reads the same payloads with and without the index.
    let mut no_tab = items.0.clone();
    no_tab.remove(LOAD_TAB);
    let no_tab = MemItems(no_tab);
    for node in d.files[0].nodes.iter().filter(|n| n.fate == Fate::Decoded) {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        CARS.encode("global", &items, GLOBALB, node, &mut a).unwrap();
        CARS.encode("global", &no_tab, GLOBALB, node, &mut b).unwrap();
        assert_eq!(a, b, "{}", node.path);
        assert_eq!(&a[..], &bytes[node.offset as usize..(node.offset + node.size) as usize], "{}", node.path);
    }
    // An edited text is read from the text, with the index in place.
    for p in ["global/cars/types/FOCUS.toml", PRESETS, INDEX] {
        let mut m = items.0.clone();
        let mut t = String::from_utf8(m[p].clone()).unwrap();
        t.push_str("\n# edited\n");
        m.insert(p.into(), t.into_bytes());
        assert_eq!(hash(&m), want, "{p}: a comment changes no value");
    }
    let mut m = items.0.clone();
    let t = String::from_utf8(m["global/cars/types/FOCUS.toml"].clone()).unwrap();
    let i = t.find("tyre.front.grip = ").unwrap();
    let j = i + t[i..].find('\n').unwrap();
    let mut t2 = t.clone();
    t2.replace_range(i..j, "tyre.front.grip = 2.5");
    m.insert("global/cars/types/FOCUS.toml".into(), t2.into_bytes());
    let mut no_tab = m.clone();
    no_tab.remove(LOAD_TAB);
    assert_ne!(hash(&m), want);
    assert_eq!(hash(&m), hash(&no_tab), "an edited value: the same model as without the index");
    // A type file moved to another name is read from its text (and refused: its name field differs).
    let mut m = items.0.clone();
    let t = m.remove("global/cars/types/FOCUS.toml").unwrap();
    m.insert("global/cars/types/FOCUX.toml".into(), t);
    assert!(CARS.load_open("global", &MemItems(m)).is_err());
}

#[test]
fn career_files_load_beside_the_loader_index_and_are_not_in_it() {
    let bytes = globalb();
    let (d, _files) = items_of(&bytes);
    let mut m: BTreeMap<String, Vec<u8>> = d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect();
    let pool = crate::career::POOL_ITEM;
    m.insert(pool.into(), b"schema = \"ob.career/1.0\"\nstrings = [\n  \"\",\n  \"ONE\",\n  \"TWO\",\n]\n".to_vec());
    let items = MemItems(m);
    let tab = read_tab(&items.0[LOAD_TAB]).expect("a readable index");
    assert!(tab.get(pool).is_none(), "the index holds the car items only");
    let model = CARS.load_open("global", &items).unwrap();
    let mut without = items.0.clone();
    without.remove(LOAD_TAB);
    let want = CARS.load_open("global", &MemItems(without)).unwrap();
    assert_eq!(model.hash(), want.hash(), "the career file is read from its text, with or without the index");
    let mut other = items.0.clone();
    other.insert(pool.into(), b"schema = \"ob.career/1.0\"\nstrings = [\n  \"\",\n  \"ONE\",\n]\n".to_vec());
    assert_ne!(CARS.load_open("global", &MemItems(other)).unwrap().hash(), model.hash(), "the career text counts");
}

#[test]
fn a_file_the_kind_does_not_understand_stays_whole() {
    let junk = chunk(0x34600, &[0u8; 30]);
    let (d, _) = items_of(&junk);
    assert!(d.items.is_empty());
    assert_eq!(d.files[0].nodes[0].fate, Fate::Kept);
}

fn fixture(name: &str) -> (Scratch, std::path::PathBuf, std::path::PathBuf) {
    let s = Scratch::new(name);
    let game = s.path().join("game");
    let base = s.path().join("base");
    make_tree(&game);
    std::fs::write(game.join("GLOBAL/GLOBALB.BUN"), globalb()).unwrap();
    let Outcome::Done { dir, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    (s, game, dir)
}

#[test]
fn the_global_unit_graduates_verifies_and_is_served_as_the_originals() {
    let (_s, game, set) = fixture("cars-grad");
    let go = GradOptions { kinds: vec![&CARS], threads: 2, free_space: |_| Some(u64::MAX), ..GradOptions::default() };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert_eq!(rep.graduated, ["global"], "{:?}", rep.failed);
    let rec = read_record(&set).unwrap();
    assert!(rec.units["global"].decoded && rec.units["global"].kind.as_deref() == Some("cars"));
    assert!(crate::import::verify_with(&set, 2, &[&CARS], &|_| {}).unwrap().is_empty());
    let m = BaseSet::open_with(&set, None, &[&CARS]).unwrap();
    for f in ["GLOBAL/GLOBALB.BUN", "GLOBAL/GlobalB.lzc"] {
        let got = m.get(&f.to_ascii_uppercase()).unwrap_or_else(|| panic!("{f} not served"));
        assert_eq!(&*got, &std::fs::read(game.join(f)).unwrap()[..], "{f}");
    }
    // Another unit is untouched.
    assert!(rec.units.iter().filter(|(n, _)| *n != "global").all(|(_, u)| !u.decoded));
}

#[test]
fn the_writers_text_takes_the_fast_path() {
    for seed in [1u8, 9, 77] {
        let r = car("PEUGOT", seed);
        let t = car_text(&r);
        assert_eq!(fast_records(layout(Rec::Car), &t, "none", CAR_SCHEMA, true).map(|v| v.concat()), Some(r));
        let body: Vec<u8> = (0..3u8).flat_map(|i| pattern(records::PRESET_SIZE, seed + i)).collect();
        let t = multi_text(PRESETS_SCHEMA, "preset", Rec::Preset, &body);
        assert_eq!(
            fast_records(layout(Rec::Preset), &t, "preset", PRESETS_SCHEMA, false).map(|v| v.concat()),
            Some(body)
        );
    }
}

#[test]
fn the_fast_decimal_reading_equals_the_standard_one() {
    let mut x = 0x2545F491u64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for _ in 0..200_000 {
        let r = next();
        let digits = 1 + (r % 15) as usize;
        let frac = ((r >> 8) % 8) as usize;
        let mut s: String = (0..digits).map(|k| char::from(b'0' + ((next() >> k) % 10) as u8)).collect();
        if frac > 0 && frac < digits {
            s.insert(digits - frac, '.');
        }
        if r & 1 << 20 != 0 {
            s.insert(0, '-');
        }
        let want = s.parse::<f64>().unwrap() as f32;
        assert_eq!(fast_f32(s.as_bytes()).map(f32::to_bits), Some(want.to_bits()), "{s}");
    }
    assert_eq!(fast_f32(b"-0.0").map(f32::to_bits), Some((-0.0f32).to_bits()));
    assert_eq!(fast_f32(b"1e5"), None);
    assert_eq!(fast_int(b"-2147483648"), Some(-2147483648));
}

#[test]
#[ignore]
fn micro_parse() {
    let texts: Vec<String> = (0..46u8).map(|i| car_text(&car("PEUGOT", i))).collect();
    let lines: usize = texts.iter().map(|t| t.lines().count()).sum();
    let t = std::time::Instant::now();
    for _ in 0..200 {
        for x in &texts {
            std::hint::black_box(parse_car(x).unwrap());
        }
    }
    eprintln!("per pass {:?} lines {lines}", t.elapsed() / 200);
}

#[test]
#[ignore]
fn micro_real() {
    let Some(root) = std::env::var_os("NFSU2_ROOT") else { return };
    let g = std::fs::read(std::path::Path::new(&root).join("GLOBAL/GLOBALB.BUN")).unwrap();
    let mut reg = Reg::default();
    let mut m = BTreeMap::new();
    walk(&g, 0, g.len(), "", &mut |p, id, c, b| {
        if let Some(cl) = reg.classify(p, id, c, b) {
            m.extend(cl.entries);
        }
    });
    let texts: Vec<(String, String)> = m
        .iter()
        .filter(|(p, _)| p.ends_with(".toml"))
        .map(|(p, b)| (p.clone(), String::from_utf8(item_bytes(p, b)).unwrap()))
        .collect();
    for (p, t) in &texts {
        eprintln!("{p} {} bytes {} lines", t.len(), t.lines().count());
    }
    let items = MemItems(texts.iter().map(|(p, t)| (p.clone(), t.clone().into_bytes())).collect());
    let t = std::time::Instant::now();
    for _ in 0..100 {
        for (p, _) in texts.iter().filter(|(p, _)| p.as_str() != INDEX) {
            std::hint::black_box(payload_of(&items, p).unwrap());
        }
    }
    eprintln!("per pass {:?}", t.elapsed() / 100);
}
