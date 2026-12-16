use super::*;
use crate::graduate::{InputFile, MemItems};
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

/// A solid with `n` vertices of the 36-byte layout, built with the writer itself.
fn synthetic_solid(name: &str, n: usize, base: usize) -> Vec<u8> {
    let mut header = [0u32; doc::HEADER_WORDS];
    header[3] = 0x16;
    header[4] = 0x1234_0000 + n as u32;
    header[5] = 1;
    header[8..11].copy_from_slice(&[(-1.0f32).to_bits(); 3]);
    header[12..15].copy_from_slice(&[1.0f32.to_bits(); 3]);
    header[16] = 1.0f32.to_bits();
    header[21] = 1.0f32.to_bits();
    header[26] = 1.0f32.to_bits();
    header[31] = 1.0f32.to_bits();
    header[34] = 0xEE580;
    header[35] = 0xEE580;
    let mut words = [0u32; doc::MESH_HEADER_WORDS];
    words[2] = 0x10;
    words[3] = 0x80;
    words[9] = 1;
    let mut verts = Vec::new();
    for i in 0..n {
        for k in 0..9 {
            verts.extend_from_slice(&((i * 9 + k) as f32 * 0.25 - 0.0).to_le_bytes());
        }
    }
    let mut range = [0u8; doc::RANGE_LEN];
    range[0x0C..0x10].copy_from_slice(&3u32.to_le_bytes());
    range[0x20] = 0xFF;
    let indices: Vec<u8> = [0u16, 1, 2].iter().flat_map(|i| i.to_le_bytes()).collect();
    let s = doc::Solid {
        header,
        name: name.into(),
        name_truncated: false,
        textures: vec![0xAABB_CCDD],
        light_materials: None,
        markers: Some(vec![doc::Marker { hash: 7, kind: 1, u_0x08: 0, u_0x0c: 0, matrix: [0x3F80_0000; 16] }]),
        mesh: doc::Mesh {
            words,
            layout: doc::Layout::Lit36,
            vertices: Cow::Owned(verts),
            ranges: vec![range],
            indices: Cow::Owned(indices),
        },
        extras: vec![(0x0013_4017, Cow::Owned(vec![1, 2, 3])), (0x0013_4018, Cow::Owned(vec![9; 100]))],
    };
    let mut out = Vec::new();
    doc::encode_solid(&s, base, &mut out);
    out
}

/// A car-style file: padding chunk, list header chunk, 128-aligned solids.
fn synthetic_file() -> Vec<u8> {
    let mut list_body = chunk(0, &[]);
    list_body.extend(chunk(0x8013_4001, &[0; 16]));
    let mut f = Vec::new();
    let list_at = 0usize;
    f.extend(vec![0u8; 8]); // list header, patched below
    f.extend(&list_body);
    for (i, n) in [3usize, 5, 4].into_iter().enumerate() {
        let mut pad = Vec::new();
        doc::pad_chunk(f.len(), 128, &mut pad);
        f.extend(&pad);
        let at = f.len();
        f.extend(synthetic_solid(&format!("SOLID_{i}"), n, at));
    }
    let body_len = f.len() - 8 - list_at;
    f[0..4].copy_from_slice(&LIST.to_le_bytes());
    f[4..8].copy_from_slice(&(body_len as u32).to_le_bytes());
    f
}

fn input<'a>(path: &'a str, bytes: &'a [u8]) -> UnitInput<'a> {
    UnitInput {
        unit: "cars-TEST",
        form: crate::graduate::Form::Original,
        files: vec![InputFile {
            path,
            bytes: Cow::Borrowed(bytes),
            original_size: bytes.len() as u64,
            sha256: [0; 32],
        }],
    }
}

/// Decodes `bytes`, checks every decoded node rebuilds its bytes (Eq2) and Eq1 holds; returns (decoded nodes,
/// kept solid chunks).
fn check_file(path: &str, bytes: &[u8]) -> (usize, usize) {
    let inp = input(path, bytes);
    let d = MESHES.decode(&inp).unwrap();
    let items = MemItems(d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect());
    let (mut decoded, mut kept_solids) = (0, 0);
    for n in &d.files[0].nodes {
        if n.fate == Fate::Decoded {
            let mut out = Vec::new();
            MESHES.encode("cars-TEST", &items, path, n, &mut out).unwrap();
            assert_eq!(&out[..], &bytes[n.offset as usize..(n.offset + n.size) as usize], "{path} node {}", n.path);
            decoded += 1;
        } else if n.path.ends_with("0x80134010") || n.path.contains("0x80134010#") {
            kept_solids += 1;
        }
    }
    let a = MESHES.load_original(&inp).unwrap().hash();
    let b = MESHES.load_open("cars-TEST", &items).unwrap().hash();
    assert_eq!(a, b, "{path}: Eq1");
    (decoded, kept_solids)
}

#[test]
fn a_synthetic_car_file_round_trips_and_gives_the_engines_model() {
    let f = synthetic_file();
    let (decoded, kept) = check_file("CARS/TEST/GEOMETRY.BIN", &f);
    assert_eq!((decoded, kept), (1, 0), "three solids with the padding between them are one run");
}

#[test]
fn the_gltf_file_is_valid_json_with_the_profile_shape() {
    let f = synthetic_file();
    let d = MESHES.decode(&input("CARS/TEST/GEOMETRY.BIN", &f)).unwrap();
    let json = d.items.iter().find(|i| i.path == "meshes/GEOMETRY.BIN.0.gltf").unwrap();
    let v: serde_json::Value = serde_json::from_slice(&json.bytes).unwrap();
    assert_eq!(v["asset"]["version"], "2.0");
    assert_eq!(v["scenes"][0]["extensions"]["OB_solid_list"]["schema"], "ob.mesh/1.0");
    assert_eq!(v["nodes"][0]["name"], "OB_Z_UP");
    assert_eq!(v["nodes"][0]["children"].as_array().unwrap().len(), 3);
    assert_eq!(v["accessors"][0]["max"].as_array().unwrap().len(), 3);
    let bin = d.items.iter().find(|i| i.path.ends_with(".bin")).unwrap();
    assert_eq!(v["buffers"][0]["byteLength"].as_u64().unwrap() as usize, bin.bytes.len());
    assert!(bin.stored && json.stored);
}

#[test]
fn a_stale_or_missing_index_gives_the_same_model() {
    let f = synthetic_file();
    let inp = input("CARS/TEST/GEOMETRY.BIN", &f);
    let d = MESHES.decode(&inp).unwrap();
    let mut map: std::collections::BTreeMap<String, Vec<u8>> =
        d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect();
    let with = MESHES.load_open("u", &MemItems(map.clone())).unwrap().hash();
    // The index names the glTF file's digest: a changed file makes it stale, and the slow path answers.
    let g = map.get_mut("meshes/GEOMETRY.BIN.0.gltf").unwrap();
    g.extend_from_slice(b"\n");
    assert_eq!(MESHES.load_open("u", &MemItems(map.clone())).unwrap().hash(), with);
    map.remove("meshes/GEOMETRY.BIN.0.tab");
    assert_eq!(MESHES.load_open("u", &MemItems(map)).unwrap().hash(), with);
    assert_eq!(MESHES.load_original(&inp).unwrap().hash(), with);
}

#[test]
fn a_solid_the_writer_cannot_reproduce_is_kept_not_guessed() {
    let mut f = synthetic_file();
    // Break the middle solid's vertex fill byte: the writer would write 0x11.
    let at = f.windows(4).position(|w| w == 0x0013_4B01u32.to_le_bytes()).unwrap();
    let body = at + 8;
    let second = f[body..].windows(4).position(|w| w == 0x0013_4B01u32.to_le_bytes()).unwrap() + body;
    f[second + 8] = 0x22;
    let inp = input("CARS/TEST/GEOMETRY.BIN", &f);
    let d = MESHES.decode(&inp).unwrap();
    assert!(d.files[0].nodes.iter().any(|n| n.fate == Fate::Kept));
    let _ = d;
}

#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn every_solid_of_the_cars_round_trips() {
    let root = testkit::game_root();
    let mut total = (0, 0, 0);
    let cars = ob_core::game_fs::path(&root, "CARS");
    let mut files = Vec::new();
    for dir in ob_core::dir_order::read_dir(&cars).unwrap().flatten().filter(|d| d.path().is_dir()) {
        for f in ob_core::dir_order::read_dir(dir.path()).unwrap().flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if is_geometry(&name) {
                files.push((format!("CARS/{}/{name}", dir.file_name().to_string_lossy()), f.path()));
            }
        }
    }
    files.sort();
    for (rel, path) in &files {
        let bytes = std::fs::read(path).unwrap();
        let (d, k) = check_file(rel, &bytes);
        total = (total.0 + d, total.1 + k, total.2 + 1);
    }
    eprintln!("{} geometry files, {} runs, {} kept solids", total.2, total.0, total.1);
    assert!(total.2 >= 79, "the reference install has 80 geometry files");
    assert_eq!(total.1, 0, "no solid is kept");
}

#[test]
#[ignore = "timing"]
fn timing() {
    let root = testkit::game_root();
    let p = ob_core::game_fs::path(&root, "CARS/WHEELS/GEOMETRY_ENKEI.BIN");
    let bytes = std::fs::read(p).unwrap();
    let inp = input("CARS/WHEELS/GEOMETRY_ENKEI.BIN", &bytes);
    let d = MESHES.decode(&inp).unwrap();
    let items = MemItems(d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect());
    let min = |f: &dyn Fn()| {
        (0..40)
            .map(|_| {
                let t = std::time::Instant::now();
                f();
                t.elapsed()
            })
            .min()
            .unwrap()
    };
    eprintln!(
        "original {:?}",
        min(&|| {
            std::hint::black_box(MESHES.load_original(&inp).unwrap());
        })
    );
    eprintln!(
        "open     {:?}",
        min(&|| {
            std::hint::black_box(MESHES.load_open("u", &items).unwrap());
        })
    );
    let json = &d.items.iter().find(|i| i.path.ends_with(".gltf")).unwrap().bytes;
    let bin = &d.items.iter().find(|i| i.path.ends_with(".bin")).unwrap().bytes;
    eprintln!(
        "read_list {:?}",
        min(&|| {
            std::hint::black_box(gltf::read_list(json, bin).unwrap());
        })
    );
    let tab = &d.items.iter().find(|i| i.path.ends_with(".tab")).unwrap().bytes;
    eprintln!("tab {} bytes, used: {}", tab.len(), solids_by_tab(json, bin, tab, None, false).is_some());
    eprintln!(
        "by_tab    {:?}",
        min(&|| {
            std::hint::black_box(solids_by_tab(json, bin, tab, None, false).unwrap());
        })
    );
}

/// The game's reader of the open files: a fake install whose car holds the synthetic solids, graduated and mounted.
#[test]
fn a_mounted_graduated_car_gives_the_engines_solids_from_its_open_files() {
    use crate::graduate::{GradOptions, graduate};
    use crate::import::tests::{make_tree, opts};
    use crate::import::{Outcome, import};
    use crate::mount::BaseSet;
    let s = ob_testkit::Scratch::new("meshes-open-lists");
    let (game, base) = (s.path().join("game"), s.path().join("base"));
    make_tree(&game);
    let original = synthetic_file();
    let file = game.join("CARS/PEUGOT/GEOMETRY.BIN");
    std::fs::write(&file, &original).unwrap();
    let Outcome::Done { dir, .. } = import(&game, &base, &opts(vec![]), &|_| {}).unwrap() else { panic!() };
    let go = GradOptions { kinds: vec![&MESHES], threads: 2, free_space: |_| Some(u64::MAX), ..GradOptions::default() };
    assert_eq!(graduate(&dir, &go, &|_| {}).unwrap().graduated, ["cars-PEUGOT"]);
    let _turn = crate::mount::tests::MOUNTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let path = ob_core::game_fs::path(&game, "CARS/PEUGOT/GEOMETRY.BIN");

    // No layer: the game reads the original.
    assert!(open_lists(&path).is_none());

    let mut set = BaseSet::open_with(&dir, None, &[&MESHES]).unwrap();
    // A copy in the game folder that replaced the file after the import wins.
    let mut changed = BaseSet::open_with(&dir, None, &[&MESHES]).unwrap();
    std::fs::write(&file, b"replaced").unwrap();
    assert_eq!(changed.follow_folder(&game, None).changed, ["CARS/PEUGOT/GEOMETRY.BIN"]);
    std::fs::write(&file, &original).unwrap();
    assert!(set.follow_folder(&game, None).changed.is_empty());

    for (what, layer, open) in [("replaced", changed, false), ("as imported", set, true)] {
        ob_core::game_fs::mount(&game, std::sync::Arc::new(layer));
        let lists = open_lists(&path);
        assert_eq!(lists.is_some(), open, "{what}");
        if let Some(lists) = lists {
            let mut got = Vec::new();
            for l in &lists {
                got.extend(l.solids(None).unwrap());
            }
            let want: Vec<engine::Solid> = bundle::chunks(&original, 0)
                .filter(|c| c.id == LIST)
                .flat_map(|c| engine::parse_solid_list(c).unwrap())
                .collect();
            assert_eq!(got.len(), 3);
            let bytes = |v: &[engine::Solid]| {
                let v = v.to_vec();
                let mut w = Writer::default();
                v.put(&mut w);
                w.buf
            };
            assert_eq!(bytes(&got), bytes(&want), "the open files give the engine's solids");
            // The picked solids only, in order.
            let pick = want[1].hash;
            let some = lists[0].solids(Some(&|h| h == pick)).unwrap();
            assert_eq!(bytes(&some), bytes(&want[1..2]));
        }
        // Another car, and a file with no open items, read the original.
        assert!(open_lists(&ob_core::game_fs::path(&game, "CARS/PEUGOT/TEXTURES.BIN")).is_none());
        assert!(open_lists(&ob_core::game_fs::path(&game, "CARS/OTHER/GEOMETRY.BIN")).is_none());
        ob_core::game_fs::unmount();
    }
}

/// The loader index rebuilds the run's bytes (collision, part tables and markers are read from them) without
/// parsing the glTF file, and refuses a glTF file it was not made from.
#[test]
fn the_loader_index_rebuilds_the_runs_bytes() {
    let f = synthetic_file();
    let d = MESHES.decode(&input("CARS/TEST/GEOMETRY.BIN", &f)).unwrap();
    let get = |ext: &str| &d.items.iter().find(|i| i.path.ends_with(ext)).unwrap().bytes;
    let (json, bin, tab) = (get(".gltf"), get(".bin"), get(".tab"));
    let node = d.files[0].nodes.iter().find(|n| n.fate == Fate::Decoded).unwrap();
    let want = &f[node.offset as usize..(node.offset + node.size) as usize];
    for trusted in [false, true] {
        let mut out = Vec::new();
        assert!(encode_by_tab(json, bin, tab, node.offset as usize, trusted, &mut out).is_some());
        assert_eq!(out, want);
    }
    let mut out = Vec::new();
    assert!(encode_by_tab(b"{}", bin, tab, node.offset as usize, false, &mut out).is_none(), "another glTF file");
    assert!(encode_by_tab(json, bin, tab, node.offset as usize + 1, false, &mut out).is_none(), "another start");
    let picked = solids_by_tab(json, bin, tab, Some(&|h| h == doc_hash(&f, 1)), false).unwrap();
    assert_eq!(picked.len(), 1);
}

fn doc_hash(file: &[u8], n: usize) -> u32 {
    bundle::chunks(file, 0)
        .filter(|c| c.id == LIST)
        .flat_map(|c| engine::parse_solid_list(c).unwrap())
        .nth(n)
        .unwrap()
        .hash
}
