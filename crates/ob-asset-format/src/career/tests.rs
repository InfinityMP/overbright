use super::*;
use crate::graduate::MemItems;

mod testkit {
    ob_testkit::bind!();
}

fn pool() -> Pool {
    Pool::from_strings(vec!["".into(), "S2_CIRCUIT_3".into(), "RACER_A".into(), "MOVIE.VP6".into()]).unwrap()
}

fn event_with(opponents: bool) -> Vec<u8> {
    let mut r: Vec<u8> = (0..0x88usize).map(|i| (i as u8).wrapping_mul(13) | 1).collect();
    r[0..2].copy_from_slice(&1u16.to_le_bytes());
    r[2..4].copy_from_slice(&22u16.to_le_bytes());
    r[4..6].copy_from_slice(&0u16.to_le_bytes());
    r[8..12].copy_from_slice(&bin_hash("S2_CIRCUIT_3").to_le_bytes());
    if opponents {
        r[0x35] = 0;
        r[0x7C] = 2;
        for k in 0..5 {
            r[0x40 + 12 * k..0x42 + 12 * k].copy_from_slice(&(if k % 2 == 0 { 14u16 } else { 0 }).to_le_bytes());
        }
    } else {
        r[0x35] = 1;
        r[0x7C] = 0;
    }
    r
}

#[test]
fn the_pool_round_trips_and_refuses_repeats() {
    let p = pool();
    assert_eq!(Pool::from_body(&p.body()).unwrap().strings, p.strings);
    assert!(Pool::from_strings(vec!["".into(), "A".into(), "A".into()]).is_none());
    assert!(Pool::from_strings(vec!["A".into()]).is_none());
    assert!(Pool::from_body(b"\0AB").is_none());
    let t = pool_text(&p.strings);
    assert_eq!(parse_pool(&t).unwrap().body(), p.body());
}

#[test]
fn every_layout_covers_every_byte_once() {
    for t in TABLES {
        for v in [View::Plain, View::Opponents, View::Goals] {
            let l = layout(t, v);
            let mut at = 0;
            for c in &l.cells {
                assert_eq!(c.off, at, "{t:?} {}", c.key);
                at += c.ty.len();
            }
            assert_eq!(at, t.size());
        }
    }
}

#[test]
fn records_of_distinct_bytes_round_trip_through_their_text() {
    let p = pool();
    let dict = dictionary(&p, &[]);
    let n = Names { pool: Some(&p), dict: &dict };
    for t in TABLES {
        if t.pooled() {
            continue;
        }
        for seed in 0..30u8 {
            let rec: Vec<u8> = (0..t.size()).map(|i| (i as u8).wrapping_mul(7).wrapping_add(seed) | 1).collect();
            let text = table_text(t, &rec, &n);
            let back = parse_table(t, &text, Some(&p)).unwrap();
            assert_eq!(back, rec, "{t:?}\n{text}");
        }
    }
    for opp in [false, true] {
        let rec = event_with(opp);
        let text = table_text(Table::Event, &rec, &n);
        assert_eq!(text.contains("area = \"opponents\""), opp, "{text}");
        assert_eq!(parse_table(Table::Event, &text, Some(&p)).unwrap(), rec, "{text}");
        // Through the TOML parser too (a hand-edited spelling).
        let loose = text.replace(" = ", "  =  ");
        assert_eq!(parse_table(Table::Event, &loose, Some(&p)).unwrap(), rec);
    }
}

#[test]
fn text_with_old_bytes_after_the_nul_keeps_them_and_hashes_are_derived() {
    let p = pool();
    let dict = dictionary(&p, &[]);
    let n = Names { pool: Some(&p), dict: &dict };
    let mut rec = vec![0u8; 0x44];
    rec[..5].copy_from_slice(b"BRAND");
    rec[7..10].copy_from_slice(b"old");
    rec[0x20..0x24].copy_from_slice(b"Show");
    rec[0x40..0x44].copy_from_slice(&bin_hash("BRAND").to_le_bytes());
    let t = table_text(Table::Brand, &rec, &n);
    assert!(t.contains("name_tail") && !t.contains("hash"), "{t}");
    assert_eq!(parse_table(Table::Brand, &t, None).unwrap(), rec);
    rec[0x40] ^= 1;
    let t = table_text(Table::Brand, &rec, &n);
    assert!(t.contains("hash = "), "{t}");
    assert_eq!(parse_table(Table::Brand, &t, None).unwrap(), rec);
}

#[test]
fn a_hand_edit_changes_that_field_only_and_mistakes_are_refused() {
    let p = pool();
    let dict = dictionary(&p, &[]);
    let n = Names { pool: Some(&p), dict: &dict };
    let rec = event_with(true);
    let text = table_text(Table::Event, &rec, &n);
    let i = text.find("purse = ").unwrap();
    let j = i + text[i..].find('\n').unwrap();
    let mut edited = text.clone();
    edited.replace_range(i..j, "purse = 777");
    let e = parse_table(Table::Event, &edited, Some(&p)).unwrap();
    assert_eq!(&e[..0x30], &rec[..0x30]);
    assert_eq!(&e[0x30..0x34], &777u32.to_le_bytes());
    assert_eq!(&e[0x34..], &rec[0x34..]);
    assert!(parse_table(Table::Event, &format!("{text}bogus = 1\n"), Some(&p)).is_err());
    assert!(parse_table(Table::Event, &text.replace("name = \"S2_CIRCUIT_3\"", "name = \"NOPE\""), Some(&p)).is_err());
    assert!(parse_table(Table::Event, &text, None).is_err());
}

#[test]
fn the_catalog_names_editable_cells_in_their_records() {
    for k in records::KINDS.iter().filter(|k| records::is_career(k)) {
        let c = records::catalog(k);
        assert!(!c.is_empty(), "{k}");
        let size = records::record_size(k);
        for f in c {
            assert!(f.offset + f.ty.size() <= size, "{k} {}", f.key);
        }
    }
    let f = records::field(records::EVENT, "purse").unwrap();
    let mut r = vec![0u8; records::EVENT_SIZE];
    records::write(f, &mut r, 1500.0);
    assert_eq!(records::read(f, &r), 1500.0);
    let f = records::field(records::STAGE, "outrun_bank").unwrap();
    let mut r = vec![0u8; records::STAGE_SIZE];
    records::write(f, &mut r, -100.0);
    assert_eq!(records::read(f, &r), -100.0);
}

#[test]
fn items_make_chunk_bodies_with_the_fill_for_tricks() {
    let p = pool();
    let rec = event_with(true);
    let plan = Plan { pool: Some(Pool::from_strings(p.strings.clone()).unwrap()), dict: dictionary(&p, &[]) };
    let mut m = std::collections::BTreeMap::new();
    m.insert(POOL_ITEM.to_string(), plan.text(POOL_ITEM, &p.body()));
    m.insert(Table::Event.item().to_string(), plan.text(Table::Event.item(), &rec));
    let trick = vec![5u8; 0x30];
    m.insert(Table::Trick.item().to_string(), plan.text(Table::Trick.item(), &trick));
    let items = MemItems(m);
    assert_eq!(payload(&items, Table::Event.item()).unwrap(), rec);
    let b = body(payload(&items, Table::Trick.item()).unwrap(), Table::Trick.item());
    assert_eq!((&b[..8], &b[8..]), (&[0x11u8; 8][..], &trick[..]));
}

fn jdlz_stub(unpacked: usize) -> Vec<u8> {
    let mut v = b"JDLZ\x02\x10\x00\x00".to_vec();
    v.extend_from_slice(&(unpacked as u32).to_le_bytes());
    v.extend_from_slice(&16u32.to_le_bytes());
    v
}

fn input<'a>(bun: &'a [u8], lzc: &'a [u8]) -> crate::graduate::UnitInput<'a> {
    let file = |path, bytes: &'a [u8]| crate::graduate::InputFile {
        path,
        bytes: std::borrow::Cow::Borrowed(bytes),
        original_size: bytes.len() as u64,
        sha256: [0; 32],
    };
    crate::graduate::UnitInput {
        unit: "global",
        form: crate::graduate::Form::Original,
        files: vec![file("GLOBAL/GLOBALB.BUN", bun), file("GLOBAL/GlobalB.lzc", lzc)],
    }
}

/// Decodes `bun` through the cars kind, checks every decoded chunk is rebuilt byte for byte from the items and that
/// the original's model equals the open files' (Eq1, Eq2). Returns the career items.
fn round_trip(bun: &[u8], lzc: &[u8]) -> std::collections::BTreeMap<String, Vec<u8>> {
    use crate::cars::{CARS, Cars};
    use crate::graduate::Kind;
    let _ = Cars;
    let ui = input(bun, lzc);
    let d = CARS.decode(&ui).unwrap();
    let items = MemItems(d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect());
    assert_eq!(CARS.load_original(&ui).unwrap().hash(), CARS.load_open("global", &items).unwrap().hash());
    for node in d.files[0].nodes.iter().filter(|n| n.fate == crate::residual::Fate::Decoded) {
        let mut out = Vec::new();
        CARS.encode("global", &items, "GLOBAL/GLOBALB.BUN", node, &mut out).unwrap();
        assert_eq!(&out[..], &bun[node.offset as usize..(node.offset + node.size) as usize], "{}", node.path);
    }
    items.0.into_iter().filter(|(p, _)| p.starts_with(DIR)).collect()
}

#[test]
fn the_cars_kind_takes_the_career_chunks_and_gives_them_back() {
    let p = pool();
    let chunk = |id: u32, body: &[u8]| {
        let mut v = id.to_le_bytes().to_vec();
        v.extend_from_slice(&(body.len() as u32).to_le_bytes());
        v.extend_from_slice(body);
        v
    };
    let mut ev = event_with(true);
    ev.extend(event_with(false));
    let mut tricks = vec![0x11u8; 8];
    tricks.extend((0..48u8).map(|i| i | 1));
    let container = |tail: &[u8]| {
        chunk(
            0x8003_4A10,
            &[chunk(0x34A1D, &p.body()), chunk(0x34A11, &ev), chunk(0x34A1E, &[3u8; 24]), tail.to_vec()].concat(),
        )
    };
    let mut f = container(&[]);
    f.extend(chunk(0x34A07, &tricks));
    f.extend(chunk(0x34201, &[7u8; 0x128]));
    f.extend(container(&chunk(0x34A1F, &[1u8; 12])));
    let lzc = jdlz_stub(f.len());
    let got = round_trip(&f, &lzc);
    let paths: Vec<&str> = got.keys().map(String::as_str).collect();
    assert_eq!(
        paths,
        [
            "global/career/cash-pickups.toml",
            "global/career/events.toml",
            "global/career/pool.toml",
            "global/career/tracks.toml",
            "global/career/tricks.toml"
        ]
    );
    // Without the game's own copy of the same size nothing is taken.
    assert!(round_trip_none(&f, &jdlz_stub(f.len() + 1)));
}

#[test]
fn the_loader_index_holds_the_career_tables_and_follows_the_pool() {
    use crate::cars::{CARS, LOAD_TAB};
    use crate::graduate::Kind;
    let p = pool();
    let chunk = |id: u32, body: &[u8]| {
        let mut v = id.to_le_bytes().to_vec();
        v.extend_from_slice(&(body.len() as u32).to_le_bytes());
        v.extend_from_slice(body);
        v
    };
    let mut ev = event_with(true);
    ev.extend(event_with(false));
    let f = chunk(0x8003_4A10, &[chunk(0x34A1D, &p.body()), chunk(0x34A11, &ev)].concat());
    let lzc = jdlz_stub(f.len());
    let d = CARS.decode(&input(&f, &lzc)).unwrap();
    let mut m: std::collections::BTreeMap<String, Vec<u8>> =
        d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect();
    assert!(m.contains_key(Table::Event.item()), "the events are taken");
    let hash = |m: &std::collections::BTreeMap<String, Vec<u8>>| {
        CARS.load_open("global", &MemItems(m.clone())).unwrap().hash()
    };
    let mut no_tab = m.clone();
    no_tab.remove(LOAD_TAB);
    let want = hash(&m);
    assert_eq!(want, hash(&no_tab), "the same model with and without the index");
    assert_ne!(m[LOAD_TAB], Vec::<u8>::new());
    // The pool's names move: the events' offsets change with them, though the events' text is the same.
    let pool_text = String::from_utf8(m[POOL_ITEM].clone()).unwrap();
    let swapped = pool_text.replace("RACER_A", "TMP").replace("MOVIE.VP6", "RACER_A").replace("TMP", "MOVIE.VP6");
    assert_ne!(pool_text, swapped);
    m.insert(POOL_ITEM.into(), swapped.into_bytes());
    no_tab.insert(POOL_ITEM.into(), m[POOL_ITEM].clone());
    assert_ne!(hash(&m), want, "the pool counts");
    assert_eq!(hash(&m), hash(&no_tab), "a changed pool: the index is not used for the tables that read it");
}

fn round_trip_none(bun: &[u8], lzc: &[u8]) -> bool {
    use crate::cars::{CARS, Cars};
    use crate::graduate::Kind;
    let _ = Cars;
    CARS.decode(&input(bun, lzc)).unwrap().items.iter().all(|i| !i.path.starts_with(DIR))
}

#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn the_players_career_tables_round_trip() {
    let root = testkit::game_root();
    let bun = std::fs::read(ob_core::game_fs::path(&root, "GLOBAL/GLOBALB.BUN")).unwrap();
    let lzc = std::fs::read(ob_core::game_fs::path(&root, "GLOBAL/GlobalB.lzc")).unwrap();
    assert_eq!(
        ob_formats::formats::jdlz::decompress(&lzc).unwrap(),
        bun,
        "the game's copy and GLOBALB.BUN say the same"
    );
    let got = round_trip(&bun, &lzc);
    assert_eq!(got.len(), 13, "{:?}", got.keys().collect::<Vec<_>>());
    let ev = String::from_utf8(got["global/career/events.toml"].clone()).unwrap();
    assert!(ev.contains("name = \"S2_CIRCUIT_3\""), "readable names");
    eprintln!("{}", got.iter().map(|(p, b)| format!("{p} {}", b.len())).collect::<Vec<_>>().join("\n"));
}

/// The experimental list names real editable fields (so a renamed field cannot leave a stale entry), gives a reason
/// for each, and leaves the traced ones unlabelled.
#[test]
fn experimental_values_are_editable_fields_with_a_reason() {
    for (kind, shape, why) in UNTRACED {
        assert!(!why.is_empty(), "{kind}.{shape}");
        let keys: Vec<String> = records::catalog(kind).iter().map(|f| f.key.clone()).collect();
        let hits = keys.iter().filter(|k| untraced(kind, k).is_some()).count();
        assert!(hits > 0, "{kind}.{shape} matches no editable field of {keys:?}");
    }
    assert!(untraced("event", "race.3.laps").is_some() && untraced("event", "race.0.laps").is_some());
    assert!(untraced("track", "drag_fill_m.1").is_some() && untraced("stage", "skill.0").is_some());
    for (kind, key) in [("event", "purse"), ("stage", "skill_wins"), ("sponsor", "bonus"), ("track", "start_gap_m.0"), ("trick", "points"), ("event", "laps")] {
        assert!(untraced(kind, key).is_none(), "{kind}.{key} is traced");
    }
    // A pattern only matches its own kind.
    assert!(untraced("track", "throttle").is_none() && untraced("stage", "traffic").is_none());
}
