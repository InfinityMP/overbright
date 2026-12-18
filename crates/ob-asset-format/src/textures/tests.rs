use super::*;
use crate::graduate::{Form, InputFile, MemItems};
use crate::residual::Fate;
use std::borrow::Cow;

mod testkit {
    ob_testkit::bind!();
}

/// The kind decodes through the unit's composite (a chunk kind has no `decode` of its own).
fn decode(input: &UnitInput) -> Result<crate::graduate::Decoded, String> {
    let kind = kind_of(input.files[0].path);
    crate::graduate::multi::compose(vec![kind]).unwrap().decode(input)
}

/// The kind that takes a file: the plug-in for the packs inside GLOBALB.BUN, else `textures`.
fn kind_of(path: &str) -> &'static dyn Kind {
    if path.eq_ignore_ascii_case("GLOBAL/GLOBALB.BUN") { &TEXTURES_GLOBALB } else { &TEXTURES }
}

fn input<'a>(path: &'a str, bytes: &'a [u8]) -> UnitInput<'a> {
    UnitInput {
        unit: "test",
        form: Form::Original,
        files: vec![InputFile {
            path,
            bytes: Cow::Borrowed(bytes),
            original_size: bytes.len() as u64,
            sha256: [0; 32],
        }],
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Stats {
    packs: usize,
    bytes: usize,
    values: usize,
    kept: usize,
    textures: usize,
    /// Plain packs that are shadowed, not re-encoded.
    values_plain: usize,
}

/// Decodes `bytes` as a unit of one file, checks every node rebuilds (Eq2 where the proof is `bytes`) and Eq1
/// holds on the whole file.
fn check_file(path: &str, bytes: &[u8]) -> Stats {
    let inp = input(path, bytes);
    let d = decode(&inp).unwrap();
    let items = MemItems(d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect());
    let mut st = Stats::default();
    for n in &d.files[0].nodes {
        match n.fate {
            Fate::Decoded => {
                st.packs += 1;
                if n.proof != Some(Proof::Bytes) {
                    let pack = packs(bytes).into_iter().find(|c| c.offset as u64 == n.offset + 8).unwrap();
                    st.values_plain += usize::from(classify(pack).unwrap().plain);
                }
                if n.proof == Some(Proof::Bytes) {
                    st.bytes += 1;
                    let mut out = Vec::new();
                    TEXTURES.encode("test", &items, path, n, &mut out).unwrap();
                    assert!(
                        out == bytes[n.offset as usize..(n.offset + n.size) as usize],
                        "{path} node {}: not byte-exact",
                        n.path
                    );
                } else {
                    st.values += 1;
                }
            }
            Fate::Kept if n.path.contains("0xB3300000") => st.kept += 1,
            _ => {}
        }
    }
    st.textures = d.items.iter().filter(|i| !i.path.ends_with(".toml")).count();
    let a = kind_of(path).load_original(&inp).unwrap().hash();
    let b = kind_of(path).load_open("test", &items).unwrap().hash();
    assert_eq!(a, b, "{path}: Eq1");
    st
}

// ---- synthetic packs ----------------------------------------------------------------------------------------------

fn rec(hash: u32, name: &str, w: u16, h: u16) -> Rec {
    Rec {
        hash,
        name: name.into(),
        image: String::new(),
        width: w,
        height: h,
        compression: 0,
        alpha_usage: 1,
        blend: 2,
        rendering_order: 5,
        late_buckets: 0,
        scroll_kind: 1,
        step: 256,
        speed: [256, -3],
        fixed: [0, 0],
        u28: set::DEFAULT_U28,
        u2c: 0,
        u4f: 0,
        u50: 0,
        u57: 1,
        u62: 256,
        u64: 256,
        data_offset: None,
        palette_offset: None,
    }
}

fn pattern(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect()
}

fn images() -> Vec<Img> {
    let level = |f: PixelFormat, w, h, mips| image::chain_size(f, w, h, mips);
    vec![
        Img {
            format: PixelFormat::Dxt1,
            width: 8,
            height: 8,
            mips: 3,
            data: pattern(level(PixelFormat::Dxt1, 8, 8, 3), 1),
            palette: vec![],
        },
        Img { format: PixelFormat::Bgra8, width: 4, height: 2, mips: 1, data: pattern(32, 2), palette: vec![] },
        Img { format: PixelFormat::P8, width: 4, height: 4, mips: 1, data: pattern(16, 3), palette: pattern(1024, 4) },
        Img { format: PixelFormat::Dxt3, width: 4, height: 4, mips: 1, data: pattern(16, 5), palette: vec![] },
        Img {
            format: PixelFormat::P8,
            width: 8,
            height: 4,
            mips: 2,
            data: pattern(32 + 8, 6),
            palette: pattern(1024, 7),
        },
    ]
}

/// A file with a leading padding chunk, a plain pack and a trailing chunk.
fn synthetic_file() -> Vec<u8> {
    let imgs = images();
    let mut recs: Vec<Rec> = imgs
        .iter()
        .enumerate()
        .map(|(i, im)| rec(0x1000_0000 + i as u32 * 7, &format!("SYN_{i}"), im.width as u16, im.height as u16))
        .collect();
    recs[4].compression = 0x80;
    let set = Set {
        info: Some(set::Info { version: 5, name: "TRACK".into(), path: "Test\\Syn.tpk".into() }),
        textures: recs,
    };
    let texs: Vec<Tex> = set.textures.iter().zip(&imgs).map(|(rec, img)| Tex { rec, img }).collect();
    let mut f = vec![0u8; 0];
    f.extend_from_slice(&0u32.to_le_bytes());
    f.extend_from_slice(&24u32.to_le_bytes());
    f.extend_from_slice(&[0; 24]);
    let at = f.len();
    f.extend(set::encode_plain(&set, &texs, at).unwrap());
    f.extend_from_slice(&0x100u32.to_le_bytes());
    f.extend_from_slice(&3u32.to_le_bytes());
    f.extend_from_slice(&[1, 2, 3]);
    f
}

#[test]
fn a_synthetic_pack_round_trips_and_gives_the_engines_model() {
    let f = synthetic_file();
    let s = check_file("FRONTEND/SYN.BIN", &f);
    assert_eq!((s.packs, s.bytes, s.values, s.kept, s.textures), (1, 1, 0, 0, 5), "{s:?}");
}

#[test]
fn images_round_trip_in_their_files() {
    for img in images() {
        let bytes = image::write(&img).unwrap();
        let ext = image::extension(img.format, img.mips);
        assert_eq!(image::read(&format!("x.{ext}"), &bytes).unwrap(), img);
    }
}

#[test]
fn a_set_file_reads_back_what_it_wrote() {
    let mut r = rec(0x11223344, "A\"B\\C", 4, 4);
    r.image = "0/11223344.dds".into();
    r.data_offset = Some(0x2400);
    r.palette_offset = Some(0);
    r.compression = 0x81;
    let set =
        Set { info: Some(set::Info { version: 4, name: "VINYL".into(), path: "a\\b.tpk".into() }), textures: vec![r] };
    assert_eq!(Set::parse(&set.render()).unwrap(), set);
}

/// The line reader of set files gives what the general parser gives, and declines what it does not read the same.
#[test]
fn the_canonical_set_reader_agrees_with_the_general_parser() {
    let mut recs = Vec::new();
    for i in 0..40u32 {
        let mut r = rec(0x1000_0000 + i * 977, &format!("T_{i}"), 4 + i as u16, 8);
        r.image = format!("0/{:08X}.dds", r.hash);
        match i % 5 {
            0 => {}
            1 => r.compression = 0x81,
            2 => {
                r.data_offset = Some(0x2400 + i);
                r.palette_offset = Some(0);
            }
            3 => {
                r.scroll_kind = 3;
                r.speed = [-1024, 7];
                r.fixed = [0, -32768];
                r.step = -5;
            }
            _ => {
                r.u28 = 0;
                r.u57 = 0;
                r.u62 = -1;
                r.u64 = 32767;
            }
        }
        recs.push(r);
    }
    let set = Set { info: Some(set::Info { version: 4, name: "VINYL".into(), path: "a\\b.tpk".into() }), textures: recs.clone() };
    let text = set.render();
    // A path with a backslash is escaped: both parsers read it alike.
    assert_eq!(Set::parse_canonical(&text).as_ref(), Some(&set));
    assert_eq!(Set::parse_general(&text).unwrap(), set);
    let odd = text.replacen("a\\\\b.tpk", "a\\n.tpk", 1);
    assert!(Set::parse_canonical(&odd).is_none(), "an escape the writer does not make");
    let set = Set { info: Some(set::Info { version: 5, name: "CARTEXTURES".into(), path: "Global/Car.tpk".into() }), textures: recs };
    let text = set.render();
    assert_eq!(Set::parse_canonical(&text).as_ref(), Some(&set));
    assert_eq!(Set::parse_general(&text).unwrap(), set);
    let bare = Set { info: None, textures: set.textures.clone() };
    assert_eq!(Set::parse_canonical(&bare.render()), Some(bare.clone()));
    // What the general parser refuses or reads differently is left to it: a key twice, a leading zero, a name that is
    // too long, a hash twice, a value out of range, an unknown key, a texture without a name.
    let cut = |from: &str, to: &str| text.replacen(from, to, 1);
    let bad = [
        cut("width_px = 4\n", "width_px = 4\nwidth_px = 5\n"),
        cut("width_px = 4\n", "width_px = 04\n"),
        cut("name = \"T_1\"", "name = \"T_1_WITH_A_NAME_OF_MORE_THAN_23\""),
        cut("0x10000000", "0x10003D1"),
        cut("blend = 2", "blend = 256"),
        cut("blend = 2", "bland = 2"),
        cut("name = \"T_0\"\n", ""),
        cut("schema = \"ob.texture-set/1.0\"", "schema = \"ob.texture-set/9.9\""),
        text.replace("[[texture]]", "[[ texture ]]"),
    ];
    for t in &bad {
        assert!(Set::parse_canonical(t).is_none(), "declined: {}", &t[..t.len().min(120)]);
        if let Ok(g) = Set::parse_general(t) {
            assert_eq!(Set::parse(t).unwrap(), g);
        }
    }
}

// ---- damaged files ------------------------------------------------------------------------------------------------

/// Every kind of damage is survived: the decode never fails or panics, the pack is kept or shadowed, and the model
/// of the open files is the engine's for what it reads.
#[test]
fn a_damaged_pack_is_kept_never_guessed() {
    let good = synthetic_file();
    let mut cases: Vec<(String, Vec<u8>)> = Vec::new();
    for cut in [10usize, 40, 60, 100, 200, good.len() / 2, good.len() - 20, good.len() - 9] {
        cases.push((format!("cut at {cut}"), good[..cut].to_vec()));
    }
    for at in (32..good.len() - 11).step_by(37) {
        let mut b = good.clone();
        b[at] ^= 0x5A;
        cases.push((format!("flip at {at}"), b));
    }
    let mut shadowed = 0;
    for (what, bytes) in &cases {
        let s = check_file("FRONTEND/BAD.BIN", bytes);
        shadowed += s.values + s.kept;
        let _ = what;
    }
    assert!(shadowed > 0, "some of the damage must reach the encoder's check");
}

#[test]
fn a_damaged_pack_is_refused_not_decoded_as_textures() {
    let mut f = synthetic_file();
    // The texture table's size says more entries than the chunk holds.
    let at = f.windows(4).position(|w| w == 0x3331_0004u32.to_le_bytes()).unwrap();
    f[at + 4..at + 8].copy_from_slice(&0x7FFF_0000u32.to_le_bytes());
    let s = check_file("FRONTEND/BAD.BIN", &f);
    assert_eq!(s.textures, 0);
}

fn good_items() -> (MemItems, Vec<String>) {
    let f = synthetic_file();
    let d = decode(&input("FRONTEND/SYN.BIN", &f)).unwrap();
    let names: Vec<String> = d.items.iter().map(|i| i.path.clone()).collect();
    (MemItems(d.items.into_iter().map(|i| (i.path, i.bytes)).collect()), names)
}

fn refused(items: MemItems) -> String {
    match TEXTURES.load_open("frontend", &items) {
        Ok(_) => panic!("loaded"),
        Err(m) => m,
    }
}

#[test]
fn damaged_items_are_refused_with_their_rule() {
    let (good, names) = good_items();
    assert!(TEXTURES.load_open("frontend", &good).is_ok());
    let set = names.iter().find(|n| n.ends_with(".toml")).unwrap().clone();
    let dds = names.iter().find(|n| n.ends_with(".dds")).unwrap().clone();
    let png = names.iter().find(|n| n.ends_with(".png")).unwrap().clone();
    let with = |p: &str, f: &dyn Fn(&mut Vec<u8>)| {
        let mut m = good.0.clone();
        f(m.get_mut(p).unwrap());
        MemItems(m)
    };
    assert!(refused(with(&dds, &|b| b.truncate(b.len() - 1))).contains("TEX.11"));
    assert!(refused(with(&dds, &|b| b[0] = b'X')).contains("TEX.11"));
    assert!(refused(with(&png, &|b| b.truncate(30))).contains("TEX.11"));
    assert!(refused(with(&png, &|b| b[20] ^= 0xFF)).contains("TEX.11"));
    assert!(refused(with(&set, &|b| b.truncate(b.len() / 2))).contains("TEX."));
    assert!(refused(with(&set, &|b| *b = b.replace_hash())).contains("TEX.4"));
    let mut missing = good.0.clone();
    missing.remove(&dds);
    assert!(refused(MemItems(missing)).contains("TEX.5"));
    // A record whose size is not its image's.
    assert!(
        refused(with(&set, &|b| *b =
            String::from_utf8(b.clone()).unwrap().replacen("width_px = 8", "width_px = 16", 1).into_bytes()))
        .contains("TEX.7")
    );
}

trait ReplaceHash {
    fn replace_hash(&self) -> Vec<u8>;
}

impl ReplaceHash for Vec<u8> {
    fn replace_hash(&self) -> Vec<u8> {
        let t = String::from_utf8(self.clone()).unwrap();
        t.replace("0x10000007", "0x10000000").into_bytes()
    }
}

#[test]
fn an_encoder_input_that_does_not_match_is_refused() {
    let (good, names) = good_items();
    let f = synthetic_file();
    let d = decode(&input("FRONTEND/SYN.BIN", &f)).unwrap();
    let node = d.files[0].nodes.iter().find(|n| n.fate == Fate::Decoded).unwrap();
    let mut out = Vec::new();
    assert!(TEXTURES.encode("frontend", &good, "FRONTEND/SYN.BIN", node, &mut out).is_ok());
    let mut m = good.0.clone();
    let dds = names.iter().find(|n| n.ends_with(".dds")).unwrap();
    m.get_mut(dds).unwrap().truncate(100);
    out.clear();
    assert!(
        TEXTURES.encode("frontend", &MemItems(m), "FRONTEND/SYN.BIN", node, &mut out).unwrap_err().contains("TEX.11")
    );
}

// ---- graduation ---------------------------------------------------------------------------------------------------

#[test]
fn a_unit_of_texture_packs_graduates_and_gives_the_originals_bytes() {
    use crate::graduate::{GradOptions, graduate};
    use crate::import::tests::{make_tree, opts};
    use crate::import::{Outcome, import, read_record};
    use crate::mount::BaseSet;
    use ob_core::game_fs::Layer;
    let s = ob_testkit::Scratch::new("tex-grad");
    let game = s.path().join("game");
    make_tree(&game);
    let mut pack_file = synthetic_file();
    let damaged = {
        let mut b = synthetic_file();
        let n = b.len();
        b[n / 2] ^= 0xFF;
        b
    };
    std::fs::create_dir_all(game.join("FRONTEND/ENVMAPS")).unwrap();
    std::fs::write(game.join("FRONTEND/ENVMAPS/Syn.bin"), &pack_file).unwrap();
    std::fs::write(game.join("FRONTEND/ENVMAPS/Bad.bin"), &damaged).unwrap();
    pack_file.truncate(50);
    std::fs::write(game.join("FRONTEND/ENVMAPS/Cut.bin"), &pack_file).unwrap();
    let Outcome::Done { dir: set, .. } = import(&game, &s.path().join("base"), &opts(vec![]), &|_| {}).unwrap() else {
        panic!()
    };
    let go =
        GradOptions { kinds: vec![&TEXTURES], threads: 2, free_space: |_| Some(u64::MAX), ..GradOptions::default() };
    let rep = graduate(&set, &go, &|_| {}).unwrap();
    assert!(rep.failed.is_empty(), "{:?}", rep.failed);
    assert!(rep.graduated.contains(&"frontend".to_string()), "{:?}", rep.graduated);
    let rec = read_record(&set).unwrap();
    assert_eq!(rec.units["frontend"].kind.as_deref(), Some("textures"));
    assert!(crate::import::verify_with(&set, 2, &[&TEXTURES], &|_| {}).unwrap().is_empty());
    let m = BaseSet::open_with(&set, None, &[&TEXTURES]).unwrap();
    for f in ["FRONTEND/ENVMAPS/Syn.bin", "FRONTEND/ENVMAPS/Bad.bin", "FRONTEND/ENVMAPS/Cut.bin"] {
        assert_eq!(&*m.get(&f.to_ascii_uppercase()).unwrap(), &std::fs::read(game.join(f)).unwrap()[..], "{f}");
    }
    // The size comes from the record: the file is not rebuilt to be measured.
    let len = std::fs::metadata(game.join("FRONTEND/ENVMAPS/Syn.bin")).unwrap().len();
    assert_eq!(m.size("FRONTEND/ENVMAPS/SYN.BIN"), Some(len));
    // The game's loader: the items of a graduated file give the engine's textures, pixels in place.
    let open = |f: &str, keep: Option<&(dyn Fn(u32) -> bool + Sync)>| {
        let items = m.items_of(&f.to_ascii_uppercase(), "textures");
        (!items.is_empty()).then(|| open_items(&items, keep).unwrap().into_iter().flatten().collect::<Vec<_>>())
    };
    let original = packs_of(&synthetic_file());
    let got = open("FRONTEND/ENVMAPS/Syn.bin", None).expect("a graduated file has items");
    assert_eq!(got.len(), original.len());
    for (a, b) in got.iter().zip(&original) {
        assert_eq!((a.name.as_str(), a.hash, a.format, a.mip_count, a.palette.len()), (b.name.as_str(), b.hash, b.format, b.mip_count, b.palette.len()));
        assert_eq!((a.width, a.height, a.alpha_test, a.blend, a.rendering_order, a.late_buckets, a.scroll), (b.width, b.height, b.alpha_test, b.blend, b.rendering_order, b.late_buckets, b.scroll));
        assert_eq!(&a.data[..], &b.data[..], "{}: pixels", a.name);
        assert_eq!(a.palette, b.palette);
    }
    let want = original[2].hash;
    let one = open("FRONTEND/ENVMAPS/Syn.bin", Some(&|h| h == want)).unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].hash, want);
    // A file with a pack the engine's parser does not read as textures is kept whole: no items, the original is read.
    assert!(open("FRONTEND/ENVMAPS/Cut.bin", None).is_none());
    // A file replaced in the game folder after the import is read from there.
    let mut changed = m;
    let key = "FRONTEND/ENVMAPS/SYN.BIN".to_string();
    changed.mark_added_for_test(&key);
    assert!(changed.items_of(&key, "textures").is_empty());
}

/// The textures of every pack of `bytes` as the engine's parser reads them.
fn packs_of(bytes: &[u8]) -> Vec<Texture> {
    packs(bytes).into_iter().flat_map(|p| engine::parse_texture_pack(p).unwrap()).collect()
}

// ---- the install --------------------------------------------------------------------------------------------------

fn install_files() -> Vec<(String, std::path::PathBuf)> {
    let root = testkit::game_root();
    let mut files = Vec::new();
    fn walk(dir: &std::path::Path, base: &std::path::Path, out: &mut Vec<(String, std::path::PathBuf)>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, base, out);
            } else {
                out.push((p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/"), p));
            }
        }
    }
    walk(&root, &root, &mut files);
    files.sort();
    files
}

/// Every texture pack of the install: the whole-file JDLZ files unpacked, every plain pack re-encoded byte for byte,
/// the block-compressed ones shadowed, the version-4 vinyl packs kept; Eq1 on every file. `TEX_FILTER` narrows it (the whole run takes about two minutes).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_pack_of_the_install_round_trips() {
    let filter = std::env::var("TEX_FILTER").unwrap_or_default().to_ascii_uppercase();
    let mut total = Stats::default();
    let mut files = 0;
    for (rel, p) in install_files() {
        if !filter.is_empty() && !rel.to_ascii_uppercase().contains(&filter) {
            continue;
        }
        // The cars kind's compressed copy of GLOBALB.BUN, which the kinds do not take (its packs are the BUN's), and
        // FrontB.lzc, whose packs a kind of its own takes (`ui::tests`).
        if rel.eq_ignore_ascii_case("GLOBAL/GlobalB.lzc") || rel.eq_ignore_ascii_case("FRONTEND/FrontB.lzc") {
            continue;
        }
        let ext = rel.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "bin" | "bun" | "lzc") {
            continue;
        }
        let bytes = std::fs::read(&p).unwrap();
        let bytes = if is_wrapped(&bytes) {
            match ob_formats::formats::jdlz::decompress(&bytes) {
                Ok(b) => b,
                Err(_) => continue,
            }
        } else {
            bytes
        };
        if packs(&bytes).is_empty() {
            continue;
        }
        let s = check_file(&rel, &bytes);
        files += 1;
        total = Stats {
            packs: total.packs + s.packs,
            bytes: total.bytes + s.bytes,
            values: total.values + s.values,
            kept: total.kept + s.kept,
            textures: total.textures + s.textures,
            values_plain: total.values_plain + s.values_plain,
        };
    }
    eprintln!("{files} files with texture packs: {total:?}");
    if filter.is_empty() {
        assert!(files >= 250, "the reference install has 270 files with packs ({files})");
        assert!(total.bytes >= 800, "{total:?}");
        // The version-4 vinyl packs (five with both tables) are kept as they are.
        assert!(total.kept <= 6, "{total:?}");
        // The one plain pack that is shadowed is the empty version-4 pack of the SPINNER's vinyl file.
        assert_eq!(total.values_plain, 1, "{total:?}");
    }
}

#[test]
fn the_two_texture_kinds_are_composed_separately_though_both_are_zero_sized() {
    let a = crate::graduate::multi::compose(vec![&TEXTURES]).unwrap();
    let b = crate::graduate::multi::compose(vec![&TEXTURES_GLOBALB]).unwrap();
    assert_eq!((a.name(), b.name()), ("textures", "textures-globalb"));
}

#[test]
fn each_texture_kind_reads_only_its_own_items_of_a_shared_unit() {
    let f = synthetic_file();
    let plain = input("FRONTEND/SYN.BIN", &f);
    let inner = input("GLOBAL/GLOBALB.BUN", &f);
    let mut all = std::collections::BTreeMap::new();
    for i in [&plain, &inner] {
        for it in decode(i).unwrap().items {
            all.insert(it.path, it.bytes);
        }
    }
    assert!(all.keys().any(|p| p.starts_with("textures/frontend_syn/")) && all.keys().any(|p| is_globalb_item(p)));
    let items = MemItems(all);
    assert_eq!(TEXTURES.load_original(&plain).unwrap().hash(), TEXTURES.load_open("global", &items).unwrap().hash());
    assert_eq!(
        TEXTURES_GLOBALB.load_original(&inner).unwrap().hash(),
        TEXTURES_GLOBALB.load_open("global", &items).unwrap().hash()
    );
}
