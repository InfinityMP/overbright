use super::*;
use crate::graduate::{Decoded, InputFile, MemItems};
use crate::residual::Container;
use crate::residual::Fate;
use std::borrow::Cow;

mod testkit {
    ob_testkit::bind!();
}

fn chunk(id: u32, body: &[u8]) -> Vec<u8> {
    let mut v = id.to_le_bytes().to_vec();
    v.extend_from_slice(&(body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    v
}

fn record(name: &str, number: u32, offset: u32, size: u32) -> Vec<u8> {
    let mut r = vec![0u8; RECORD];
    r[..name.len()].copy_from_slice(name.as_bytes());
    r[8..12].copy_from_slice(&number.to_le_bytes());
    r[0x10..0x14].copy_from_slice(&u32::from(number != 0).to_le_bytes());
    r[0x14..0x18].copy_from_slice(&offset.to_le_bytes());
    r[0x18..0x1C].copy_from_slice(&size.to_le_bytes());
    r[0x20..0x24].copy_from_slice(&(10_000 + number).to_le_bytes());
    r[0x24..0x28].copy_from_slice(&(-200.5f32).to_bits().to_le_bytes());
    r[0x30..0x34].copy_from_slice(&(0x1234_0000 + number).to_le_bytes());
    r
}

fn info(name: &str, lod: u32, radius: f32) -> Vec<u8> {
    let mut r = vec![0u8; INFO];
    r[..name.len()].copy_from_slice(name.as_bytes());
    r[0x20..0x24].copy_from_slice(&lod.to_le_bytes());
    r[0x3C..0x40].copy_from_slice(&radius.to_bits().to_le_bytes());
    r
}

fn instance(info: u16, x: f32, flags: u16) -> Vec<u8> {
    let mut r = vec![0u8; INSTANCE];
    r[..4].copy_from_slice(&(x - 1.0).to_bits().to_le_bytes());
    r[0x18..0x1A].copy_from_slice(&info.to_le_bytes());
    r[0x1A..0x1C].copy_from_slice(&flags.to_le_bytes());
    r[0x20..0x24].copy_from_slice(&x.to_bits().to_le_bytes());
    for (k, v) in [8192i16, 0, 0, 0, 8192, 0, 0, 0, -8192].iter().enumerate() {
        r[0x2C + 2 * k..0x2E + 2 * k].copy_from_slice(&v.to_le_bytes());
    }
    r
}

/// A scenery chunk at file offset `at`, laid out as the original does: header, instances, infos, an unread chunk.
fn scenery_chunk(at: usize, number: u32, infos: &[Vec<u8>], inst: &[Vec<u8>]) -> Vec<u8> {
    let mut hdr = vec![0u8; HEADER_LEN];
    hdr[12..16].copy_from_slice(&number.to_le_bytes());
    let mut body = chunk(HEADER, &hdr);
    let n_at = at + 8 + body.len();
    let mut n = vec![0x11u8; fill_len(n_at as u64)];
    inst.iter().for_each(|r| n.extend_from_slice(r));
    body.extend(chunk(INSTANCES, &n));
    body.extend(chunk(INFOS, &infos.concat()));
    body.extend(chunk(0x34104, &[5; 12]));
    chunk(SCENERY, &body)
}

struct Synth {
    track: Vec<u8>,
    stream: Vec<u8>,
}

/// Two stream sections that hold scenery (101: one scenery section, 1427: two) and the unloaded `--` record.
fn synth() -> Synth {
    let mut stream = chunk(0x80134000, &[1; 40]);
    let mut ranges = Vec::new();
    let a = stream.len();
    stream.extend(scenery_chunk(stream.len(), 101, &[info("LAMP", 0xAABB, 2.5)], &[instance(0, 5.0, 0x60)]));
    stream.extend(chunk(0x80135000, &[9; 30]));
    ranges.push((a, stream.len() - a));
    let b = stream.len();
    stream.extend(scenery_chunk(
        stream.len(),
        1427,
        &[info("CONE", 0x1111, 0.75), info("BIN", 0x2222, 1.0)],
        &[instance(0, -1.5, 0x60), instance(0, -1.5, 0x60), instance(1, 9.0, 0x10)],
    ));
    stream.extend(chunk(0, &[0x11; 4]));
    stream.extend(scenery_chunk(stream.len(), 1407, &[info("CONE", 0x1111, 0.75)], &[]));
    ranges.push((b, stream.len() - b));
    let mut table = Vec::new();
    table.extend(record("--", 0, 0, 40));
    table.extend(record("A1", 101, ranges[0].0 as u32, ranges[0].1 as u32));
    table.extend(record("N27", 1427, ranges[1].0 as u32, ranges[1].1 as u32));
    let mut detail = 20u32.to_le_bytes().to_vec();
    detail.extend_from_slice(&[3, 1, 0, 0, 0x65, 0, 0x66, 0]);
    let mut track = chunk(TABLE, &table);
    track.extend(chunk(0x8003_4150, &chunk(DETAIL, &detail)));
    Synth { track, stream }
}

fn input<'a>(unit: &'a str, files: &'a [(&'a str, &'a [u8])]) -> UnitInput<'a> {
    UnitInput {
        unit,
        form: crate::graduate::Form::Original,
        files: files
            .iter()
            .map(|(p, b)| InputFile {
                path: p,
                bytes: Cow::Borrowed(b),
                original_size: b.len() as u64,
                sha256: [0; 32],
            })
            .collect(),
    }
}

/// The kind decodes through the unit's composite (a chunk kind has no `decode` of its own).
fn decode(input: &crate::graduate::UnitInput) -> Result<Decoded, String> {
    crate::graduate::multi::compose(vec![&WORLD]).unwrap().decode(input)
}

fn mem(d: &Decoded) -> MemItems {
    MemItems(d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect())
}

/// Decodes, rebuilds every decoded node from the items byte for byte, and checks Eq1; returns (decoded nodes, items).
fn check(unit: &str, files: &[(&str, &[u8])]) -> (usize, MemItems) {
    let inp = input(unit, files);
    let d = decode(&inp).unwrap();
    let items = mem(&d);
    let mut decoded = 0;
    for (df, (path, bytes)) in d.files.iter().zip(files) {
        assert_eq!(df.original, *path);
        for n in df.nodes.iter().filter(|n| n.fate == Fate::Decoded) {
            let mut out = Vec::new();
            WORLD.encode(unit, &items, path, n, &mut out).unwrap();
            assert_eq!(&out[..], &bytes[n.offset as usize..(n.offset + n.size) as usize], "{path} {}", n.path);
            decoded += 1;
        }
    }
    let a = WORLD.load_original(&inp).unwrap().hash();
    let b = WORLD.load_open(unit, &items).unwrap().hash();
    assert_eq!(a, b, "{unit}: Eq1");
    (decoded, items)
}

fn files(s: &Synth) -> [(&str, &[u8]); 2] {
    [("TRACKS/L4RX.BUN", &s.track), ("TRACKS/STREAML4RX.BUN", &s.stream)]
}

#[test]
fn a_synthetic_region_round_trips_and_gives_the_engines_model() {
    let s = synth();
    let (decoded, items) = check("world-L4RX", &files(&s));
    // The table, the detail limit, and three chunks of each of the three scenery sections (`--` holds none of them).
    assert_eq!(decoded, 2 + 9);
    let region = String::from_utf8(items.0["world/L4RX/region.toml"].clone()).unwrap();
    assert!(region.contains("detail_limit = 20") && region.contains("u_0x04 = \"hex:0301000065006600\""), "{region}");
    assert!(region.contains("u_0x24 = [-200.5, 0.0, 0.0]") && region.contains("u_0x30 = 0x12340000"), "{region}");
    let sec = String::from_utf8(items.0["world/L4RX/sections/1427.toml"].clone()).unwrap();
    assert!(
        sec.contains("[[scenery]]\nnumber = 1427") && sec.contains("count = 3, layout = \"scenery_instance\""),
        "{sec}"
    );
    // Scenery 1407 has no instances: a zero count, the fill kept in the chunk by the encoder.
    assert!(sec.contains("number = 1407\ninstances = { file = \"1427.bin\", offset = 192, count = 0"), "{sec}");
    assert_eq!(items.0["world/L4RX/sections/1427.bin"].len(), 192);
}

#[test]
fn placement_keys_are_the_original_indices_and_survive_a_repack() {
    let s = synth();
    let (_, items) = check("world-L4RX", &files(&s));
    let keys: Vec<String> = placements("L4RX", &items).unwrap().iter().map(|p| p.key.to_string()).collect();
    assert_eq!(
        keys,
        ["placement:L4RX/101/0", "placement:L4RX/1427/0", "placement:L4RX/1427/1", "placement:L4RX/1427/2"]
    );
    // Two exact duplicates keep two keys, in the file's order.
    let p = placements("L4RX", &items).unwrap();
    assert_eq!(p[1].position, p[2].position);
    assert_eq!(p[3].lod, [0x2222, 0, 0]);
    assert_eq!(p[1].key.short(), "1427/0");
    // A repack: every chunk rebuilt from the items, the result decoded again, gives the same items and keys.
    let d = decode(&input("world-L4RX", &files(&s))).unwrap();
    let mut stream = s.stream.clone();
    for n in d.files[1].nodes.iter().filter(|n| n.fate == Fate::Decoded) {
        let mut out = Vec::new();
        WORLD.encode("world-L4RX", &items, "", n, &mut out).unwrap();
        stream[n.offset as usize..(n.offset + n.size) as usize].copy_from_slice(&out);
    }
    assert_eq!(stream, s.stream);
    let again =
        decode(&input("world-L4RX", &[("TRACKS/L4RX.BUN", &s.track), ("TRACKS/STREAML4RX.BUN", &stream)])).unwrap();
    assert_eq!(mem(&again).0, items.0);
}

/// Items whose arrays are trusted (as a verified bundle's are): the digest in the text is not checked.
struct Trusted(MemItems);

impl ItemSet for Trusted {
    fn get(&self, path: &str) -> Option<Cow<'_, [u8]>> {
        self.0.get(path)
    }
    fn paths(&self) -> Vec<String> {
        self.0.paths()
    }
    fn verified(&self) -> bool {
        true
    }
}

#[test]
fn an_edit_of_one_placement_keeps_every_key() {
    let s = synth();
    let (_, mut items) = check("world-L4RX", &files(&s));
    let before = placements("L4RX", &items).unwrap();
    // Move placement 1427/1 by editing its 64 bytes in the array.
    items.0.get_mut("world/L4RX/sections/1427.bin").unwrap()[INSTANCE + 0x20..INSTANCE + 0x24]
        .copy_from_slice(&77.0f32.to_bits().to_le_bytes());
    // The digest in the text names the old bytes: refused, until the text is made again.
    let err = placements("L4RX", &items).unwrap_err();
    assert!(err.contains("digest"), "{err}");
    let f = read_section(&Trusted(MemItems(items.0.clone())), &section_item("L4RX", 1427), "L4RX").unwrap();
    let (toml, bin) = section_toml(1427, &f.scenery.iter().collect::<Vec<_>>(), "1427.bin", false);
    items.0.insert("world/L4RX/sections/1427.toml".into(), toml.into_bytes());
    items.0.insert("world/L4RX/sections/1427.bin".into(), bin);
    let after = placements("L4RX", &items).unwrap();
    assert_eq!(before.iter().map(|p| &p.key).collect::<Vec<_>>(), after.iter().map(|p| &p.key).collect::<Vec<_>>());
    assert_eq!(after[2].position[0], 77.0);
    assert_eq!(before[2].position[0], -1.5);
}

#[test]
fn the_inline_form_reads_to_the_same_bytes_as_the_external_form() {
    let s = synth();
    let (_, mut items) = check("world-L4RX", &files(&s));
    let f = read_section(&items, &section_item("L4RX", 1427), "L4RX").unwrap();
    let (toml, _) = section_toml(1427, &f.scenery.iter().collect::<Vec<_>>(), "1427.bin", true);
    assert!(toml.contains("[[scenery.placement]]") && !toml.contains("instances ="));
    items.0.insert(section_item("L4RX", 1427), toml.into_bytes());
    items.0.remove("world/L4RX/sections/1427.bin");
    assert_eq!(read_section(&items, &section_item("L4RX", 1427), "L4RX").unwrap(), f);
    // Both forms or neither is refused.
    let text = String::from_utf8(items.0[&section_item("L4RX", 1427)].clone()).unwrap();
    let both = text.replacen(
        "[[scenery.info]]",
        "instances = { file = \"x.bin\", offset = 0, count = 0, layout = \"scenery_instance\" }\n[[scenery.info]]",
        1,
    );
    items.0.insert(section_item("L4RX", 1427), both.into_bytes());
    assert!(read_section(&items, &section_item("L4RX", 1427), "L4RX").unwrap_err().contains("WLD.4"));
}

#[test]
fn a_chunk_the_writer_cannot_reproduce_stays_kept() {
    let s = synth();
    let mut stream = s.stream.clone();
    // Break the fill byte of scenery 101's instances: that scenery section stays kept, the others are claimed.
    let at = stream.windows(4).position(|w| w == INSTANCES.to_le_bytes()).unwrap();
    let fill = fill_len(at as u64);
    assert!(fill > 0);
    stream[at + 8] = 0x22;
    let f = [("TRACKS/L4RX.BUN", &s.track[..]), ("TRACKS/STREAML4RX.BUN", &stream[..])];
    let (decoded, items) = check("world-L4RX", &f);
    assert_eq!(decoded, 2 + 6);
    assert!(!items.0.contains_key("world/L4RX/sections/101.toml"));
    // A pad that is not zero, and a duplicated scenery number, do the same.
    let mut bad = s.stream.clone();
    let at = bad.windows(4).position(|w| w == INSTANCES.to_le_bytes()).unwrap();
    bad[at + 8 + fill + 0x3E] = 1;
    let f = [("TRACKS/L4RX.BUN", &s.track[..]), ("TRACKS/STREAML4RX.BUN", &bad[..])];
    assert_eq!(check("world-L4RX", &f).0, 2 + 6);
}

#[test]
fn the_files_of_a_unit_that_are_not_the_track_files_are_kept_whole() {
    let s = synth();
    let routes = [7u8; 100];
    let d =
        decode(&input("world-L4RX", &[("TRACKS/L4RX.BUN", &s.track), ("TRACKS/ROUTESL4RX/Paths4001.bin", &routes)]))
            .unwrap();
    assert_eq!(d.files[1].container, Container::Plain);
    assert_eq!(d.files[1].kept, routes);
    // Without the stream file the table still graduates, and the model of both sides is the table alone.
    assert!(d.items.iter().all(|i| i.path == "world/L4RX/region.toml"));
}

#[test]
fn the_rules_refuse_what_they_say() {
    let s = synth();
    let (_, items) = check("world-L4RX", &files(&s));
    let text = |p: &str| String::from_utf8(items.0[p].clone()).unwrap();
    let with = |p: &str, t: String| {
        let mut m = MemItems(items.0.clone());
        m.0.insert(p.to_string(), t.into_bytes());
        m
    };
    let (rp, sp) = ("world/L4RX/region.toml", "world/L4RX/sections/1427.toml");
    // WLD.1: the region is not the unit's; the file holds another stream section.
    let m = with(rp, text(rp).replace("region = \"L4RX\"", "region = \"L4RY\""));
    assert!(read_region("L4RX", &m).unwrap_err().contains("WLD.1"));
    let m = with(sp, text(sp).replacen("number = 1427", "number = 1428", 1));
    assert!(read_section(&m, sp, "L4RX").unwrap_err().contains("WLD.1"));
    // WLD.2: a number used twice.
    let m = with(rp, text(rp).replace("number = 1427", "number = 101"));
    assert!(read_region("L4RX", &m).unwrap_err().contains("WLD.2"));
    // WLD.3: a scenery number used twice in the region.
    let m = with(sp, text(sp).replace("number = 1407", "number = 101"));
    assert!(read_region("L4RX", &m).unwrap_err().contains("WLD.3"));
    // WLD.5: an instance naming an info that is not there (the inline form).
    let f = read_section(&items, sp, "L4RX").unwrap();
    let (t, _) = section_toml(1427, &f.scenery.iter().collect::<Vec<_>>(), "1427.bin", true);
    let m = with(sp, t.replacen("info = 1", "info = 9", 1));
    let e = read_section(&m, sp, "L4RX").unwrap_err();
    assert!(e.contains("WLD.5"), "{e}");
    // WLD.7: a position that is not finite.
    let m = with(sp, t.replacen("position = [9.0", "position = [\"bits:0x7FC00000\"", 1));
    assert!(read_section(&m, sp, "L4RX").is_err());
    // WLD.4: the wrong layout.
    let m = with(sp, text(sp).replacen("scenery_instance", "light", 1));
    assert!(read_section(&m, sp, "L4RX").unwrap_err().contains("WLD.4"));
    // The digest of an array that was edited.
    let mut m = MemItems(items.0.clone());
    m.0.get_mut("world/L4RX/sections/1427.bin").unwrap()[3] ^= 1;
    assert!(read_section(&m, sp, "L4RX").unwrap_err().contains("digest"));
    // A stream section file the table does not list.
    let mut m = MemItems(items.0.clone());
    m.0.insert("world/L4RX/sections/9999.toml".into(), b"x".to_vec());
    assert!(read_region("L4RX", &m).unwrap_err().contains("WLD.1"));
}

/// The schema check of docs/modding/asset-format (scripts/docs/asset_format_check.py) over the files a decode wrote.
fn validate_with_schemas(items: &MemItems) -> Option<Vec<String>> {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ob-world-schema-{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let out = dir.join("examples");
    std::fs::create_dir_all(&out).unwrap();
    let mut n = 0;
    for (p, b) in items.0.iter().filter(|(p, _)| p.ends_with(".toml")) {
        std::fs::write(out.join(format!("{n}-{}", p.rsplit('/').next().unwrap())), b).unwrap();
        n += 1;
    }
    let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/modding/asset-format");
    std::fs::create_dir_all(dir.join("schemas")).unwrap();
    for e in std::fs::read_dir(docs.join("schemas")).unwrap().flatten() {
        if e.path().is_file() {
            std::fs::copy(e.path(), dir.join("schemas").join(e.file_name())).unwrap();
        }
    }
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/docs/asset_format_check.py");
    let run = ["/usr/bin/python3", "python3"].iter().find_map(|py| {
        std::process::Command::new(py).arg(&script).arg(&dir).output().ok().filter(|o| o.status.code() != Some(3))
    });
    let text = run.map(|o| (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned()));
    let _ = std::fs::remove_dir_all(&dir);
    text.map(|(ok, t)| if ok { Vec::new() } else { t.lines().map(str::to_string).collect() })
}

#[test]
fn the_written_files_validate_against_the_schemas() {
    let s = synth();
    let (_, items) = check("world-L4RX", &files(&s));
    match validate_with_schemas(&items) {
        None => eprintln!("SKIP: no python3 with the jsonschema package"),
        Some(errors) => assert!(errors.iter().all(|l| !l.contains(": ") || l.starts_with("ASSET")), "{errors:#?}"),
    }
}

#[test]
fn the_kind_claims_world_units_only_and_is_registered() {
    assert!(WORLD.claims("world-L4RA") && !WORLD.claims("cars-PEUGOT") && !WORLD.claims("global"));
    assert!(crate::graduate::builtin().iter().any(|k| k.name() == "world"));
    assert!(WORLD.since_epoch() <= crate::import::EPOCH);
}

#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn all_eight_regions_round_trip_with_stable_placement_keys() {
    let root = testkit::game_root();
    let mut total = (0, 0);
    for region in ["L4RA", "L4RB", "L4RC", "L4RD", "L4RF", "L4RG", "L4RH", "L4RR"] {
        let read = |n: &str| std::fs::read(ob_core::game_fs::path(&root, &format!("TRACKS/{n}"))).unwrap();
        let (track, stream) = (read(&format!("{region}.BUN")), read(&format!("STREAM{region}.BUN")));
        let (tp, sp) = (format!("TRACKS/{region}.BUN"), format!("TRACKS/STREAM{region}.BUN"));
        let unit = format!("world-{region}");
        let (decoded, items) = check(&unit, &[(&tp, &track), (&sp, &stream)]);
        // Every scenery section the engine loads is decoded: three chunks each, plus the table and the detail limit.
        let table = engine_track::parse_streaming_sections(&track).unwrap();
        let loaded: usize = table
            .iter()
            .filter(|s| s.number != 0)
            .map(|s| {
                scenery_chunks(&stream)
                    .iter()
                    .filter(|(at, n)| *at >= s.file_offset as usize && at + n <= (s.file_offset + s.size) as usize)
                    .count()
            })
            .sum();
        assert_eq!(decoded, 2 + 3 * loaded, "{region}");
        // The keys are the original's (scenery number, index) in the engine's order.
        let want: Vec<(u32, u32)> = {
            let mut v = Vec::new();
            for s in table.iter().filter(|s| s.number != 0) {
                for c in eb::chunks(&stream, 0).filter(|c| c.id == SCENERY) {
                    if c.offset - 8 >= s.file_offset as usize
                        && c.offset + c.body.len() <= (s.file_offset + s.size) as usize
                    {
                        let sec = engine_scenery::parse_scenery_section(c).unwrap();
                        v.extend((0..sec.instances.len() as u32).map(|i| (sec.section_number, i)));
                    }
                }
            }
            v
        };
        let got: Vec<(u32, u32)> =
            placements(region, &items).unwrap().iter().map(|p| (p.key.scenery, p.key.index)).collect();
        assert_eq!(got, want, "{region}");
        total.0 += decoded;
        total.1 += got.len();
        // The section files and the table validate against the schemas.
        if let Some(errors) = validate_with_schemas(&items) {
            assert!(errors.is_empty(), "{region}: {:#?}", &errors[..errors.len().min(10)]);
        }
        eprintln!("{region}: {decoded} nodes, {} placements", got.len());
    }
    assert!(total.1 >= 122_000, "the reference install has 122,178 instances, found {}", total.1);
}

#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn a_real_region_graduates_verifies_mounts_and_repacks_with_the_same_keys() {
    use crate::graduate::{BundleItems, GradOptions, graduate};
    use crate::import::tests::{make_tree, opts};
    use crate::import::{Outcome, import, read_record};
    use crate::mount::BaseSet;
    use ob_core::game_fs::Layer;
    let root = testkit::game_root();
    let s = ob_testkit::Scratch::new("world-grad");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    let mut originals = Vec::new();
    for f in ["L4RH.BUN", "STREAML4RH.BUN"] {
        let bytes = std::fs::read(ob_core::game_fs::path(&root, &format!("TRACKS/{f}"))).unwrap();
        std::fs::create_dir_all(game.join("TRACKS")).unwrap();
        std::fs::write(game.join("TRACKS").join(f), &bytes).unwrap();
        originals.push((format!("TRACKS/{f}"), bytes));
    }
    let Outcome::Done { dir: set, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let go = GradOptions { kinds: vec![&WORLD], threads: 2, free_space: |_| Some(u64::MAX), ..GradOptions::default() };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert_eq!(rep.graduated, ["world-L4RH"], "failed: {:?}", rep.failed);
    let rec = read_record(&set).unwrap();
    assert_eq!(rec.units["world-L4RH"].kind.as_deref(), Some("world"));
    assert!(crate::import::verify_with(&set, 2, &[&WORLD], &|_| {}).unwrap().is_empty());
    let m = BaseSet::open_with(&set, None, &[&WORLD]).unwrap();
    for (p, bytes) in &originals {
        assert_eq!(&*m.get(p).unwrap(), &bytes[..], "{p}");
    }
    // The keys of the set's items, and of a second graduation made from the rebuilt bytes (a repack).
    let keys = |set: &std::path::Path| {
        let b = crate::graduate::open_unit(set, "world-L4RH").unwrap();
        placements("L4RH", &BundleItems(&b)).unwrap().into_iter().map(|p| p.key).collect::<Vec<_>>()
    };
    let first = keys(&set);
    assert_eq!(first.len(), 639);
    let game2 = s.path().join("game2");
    make_tree(&game2);
    std::fs::create_dir_all(game2.join("TRACKS")).unwrap();
    for (p, _) in &originals {
        std::fs::write(game2.join(p), &*m.get(p).unwrap()).unwrap();
    }
    let Outcome::Done { dir: set2, .. } = import(&game2, &s.path().join("base2"), &opts(vec![]), &|_| {}).unwrap()
    else {
        panic!()
    };
    graduate(&set2, &go, &|_| {}).unwrap();
    assert_eq!(keys(&set2), first);
    assert_eq!(read_record(&set2).unwrap().bundles["world-L4RH"], rec.bundles["world-L4RH"], "the same bundle");
}

/// Graduates the unit `world-<region>` of the files `originals` with the world and the collision kinds together
/// (their scopes are disjoint, so one bundle holds both kinds' items and one map per file), checks that both kinds'
/// items are there, that the verifier and the mounted set give every original file back byte for byte, and that
/// the unit is current afterwards. Returns the set's folder.
fn graduate_both(name: &str, region: &str, originals: &[(String, Vec<u8>)]) {
    use crate::graduate::{GradOptions, Step, graduate, open_unit, plan};
    use crate::import::tests::{make_tree, opts};
    use crate::import::{Outcome, import, read_record};
    use crate::mount::BaseSet;
    use ob_core::game_fs::Layer;
    let s = ob_testkit::Scratch::new(name);
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    for (p, bytes) in originals {
        std::fs::create_dir_all(game.join("TRACKS")).unwrap();
        std::fs::write(game.join(p), bytes).unwrap();
    }
    let Outcome::Done { dir: set, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let kinds: Vec<&'static dyn crate::graduate::Kind> = vec![&WORLD, &crate::collision::COLLISION];
    crate::graduate::multi::check_registry(&kinds).unwrap();
    let unit = format!("world-{region}");
    let go = GradOptions { kinds: kinds.clone(), threads: 2, free_space: |_| Some(u64::MAX), ..GradOptions::default() };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert_eq!(rep.graduated, [unit.as_str()], "failed: {:?}", rep.failed);
    let rec = read_record(&set).unwrap();
    assert_eq!(rec.units[&unit].recorded().iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["collision", "world"]);
    // Both kinds' items are in the one bundle, and the originals' two maps.
    let b = open_unit(&set, &unit).unwrap();
    assert!(b.get(&format!("world/{region}/region.toml")).is_some(), "the world kind's items");
    assert!(b.get(&format!("world/{region}/collision/shared.toml")).is_some(), "the collision kind's items");
    for (p, _) in originals {
        assert!(b.get(&crate::import::map_path(p)).is_some(), "{p}: one map");
    }
    drop(b);
    assert!(crate::import::verify_with(&set, 2, &kinds, &|_| {}).unwrap().is_empty(), "verify rebuilds every original");
    let m = BaseSet::open_with(&set, None, &kinds).unwrap();
    for (p, bytes) in originals {
        assert_eq!(&*m.get(p).unwrap(), &bytes[..], "{p}: the mounted set gives the original's bytes");
    }
    assert!(matches!(plan(&set, &kinds).unwrap().iter().find(|(u, _)| *u == unit).unwrap().1, Step::Current { .. }));
}

/// The world and the collision kinds graduate one region together (a synthetic region with scenery, packs, barrier
/// groups and prop volumes): the original's bytes come back exactly.
#[test]
fn the_world_and_collision_kinds_graduate_one_region_and_rebuild_the_original() {
    let s = synth();
    let (track_extra, stream_extra) = crate::collision::tests::synth_chunks(s.track.len());
    let track = [s.track.clone(), track_extra].concat();
    let stream = [s.stream.clone(), stream_extra].concat();
    graduate_both("world-col-synth", "L4RX", &[("TRACKS/L4RX.BUN".into(), track), ("TRACKS/STREAML4RX.BUN".into(), stream)]);
}

/// The same on a real region of the player's own install.
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn the_world_and_collision_kinds_graduate_a_real_region_and_rebuild_the_original() {
    let root = testkit::game_root();
    let originals: Vec<(String, Vec<u8>)> = ["L4RH.BUN", "STREAML4RH.BUN"]
        .iter()
        .map(|f| (format!("TRACKS/{f}"), std::fs::read(ob_core::game_fs::path(&root, &format!("TRACKS/{f}"))).unwrap()))
        .collect();
    graduate_both("world-col-real", "L4RH", &originals);
}

/// The fast reader of a section's text and the general TOML reader give the same section for the writer's own text
/// (every optional field, odd radii, a name the fast reader leaves to the general one).
#[test]
fn the_fast_section_reader_and_the_general_one_agree() {
    let mk = |name: &str, radius: f32, u2c: u32, u40: u32| Info { name: name.into(), lod: [1, 0xDEAD_BEEF, 0], u_0x2c: u2c, radius_m: radius, u_0x40: u40 };
    let infos = vec![
        mk("A", 0.1, 0, 0),
        mk("B_1", -0.0, 7, 9),
        mk("C", 1.0e-7, 0, 1),
        mk("D", 3.4e38, 2, 0),
        mk("E", 12345.678, 0, 0),
        mk("quote\"d", 5.0, 0, 0),
        mk("", 0.0, 0, 0),
    ];
    let mut inst = vec![0u8; INSTANCE * 2];
    for (k, r) in inst.chunks_exact_mut(INSTANCE).enumerate() {
        r[0x18] = k as u8;
        r[0x20..0x24].copy_from_slice(&(k as f32 * 3.5).to_bits().to_le_bytes());
    }
    let s1 = Scenery { number: 77, infos: infos.clone(), instances: inst.clone() };
    let s2 = Scenery { number: 78, infos: infos[..2].to_vec(), instances: inst[..INSTANCE].to_vec() };
    let (text, bin) = section_toml(5, &[&s1, &s2], "5.bin", false);
    let items = |t: &str| {
        MemItems(BTreeMap::from([
            ("world/TEST/sections/5.toml".to_string(), t.as_bytes().to_vec()),
            ("world/TEST/sections/5.bin".to_string(), bin.clone()),
        ]))
    };
    // The quote in a name is an escape: the fast reader gives that text up, the general one reads it.
    assert!(fast::section(&text).is_none());
    let plain = text.replace("quote\\\"d", "quoted");
    let fast_read = fast::section(&plain).expect("the fast reader takes the writer's text");
    assert_eq!((fast_read.number, fast_read.scenery.len()), (5, 2));
    let a = read_section(&items(&plain), "world/TEST/sections/5.toml", "TEST").unwrap();
    let b = read_section(&items(&format!("{plain}# a comment\n")), "world/TEST/sections/5.toml", "TEST").unwrap();
    assert_eq!(a, b);
    assert_eq!(a.scenery[0].infos[1].radius_m.to_bits(), (-0.0f32).to_bits());
    assert_eq!(a.scenery[0].infos[3].radius_m, 3.4e38);
    // The general reader on the escaped name.
    let c = read_section(&items(&text), "world/TEST/sections/5.toml", "TEST").unwrap();
    assert_eq!(c.scenery[0].infos[5].name, "quote\"d");
    // A key twice, a missing info field, a number with a leading zero: the fast reader gives up.
    for bad in [
        plain.replacen("radius_m = 5.0\n", "radius_m = 5.0\nradius_m = 5.0\n", 1),
        plain.replacen("number = 77", "number = 077", 1),
        plain.replacen("lod = [", "u = [", 1),
    ] {
        assert!(fast::section(&bad).is_none(), "{bad}");
    }
}
