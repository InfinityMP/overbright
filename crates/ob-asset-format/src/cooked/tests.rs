use super::*;
use std::collections::BTreeMap;

crate::cooked_type! {
    pub struct Sizes { pub names: Vec<String>, pub total: u64 }
}

crate::cooked_type! {
    pub struct Sizes2 { pub names: Vec<String>, pub total: u64, pub extra: u32 }
}

/// Layers bottom first; each holds files. A merged file's bytes are the top-most layer's.
struct Layers(Vec<(String, BTreeMap<String, Vec<u8>>)>);

impl Layers {
    fn new(v: &[(&str, &[(&str, &str)])]) -> Layers {
        Layers(
            v.iter()
                .map(|(p, fs)| {
                    (p.to_string(), fs.iter().map(|(n, c)| (n.to_string(), c.as_bytes().to_vec())).collect())
                })
                .collect(),
        )
    }
}

impl LayerView for Layers {
    fn stack(&self) -> Vec<String> {
        self.0.iter().map(|l| l.0.clone()).collect()
    }
    fn lookup(&self, path: &str) -> Option<Vec<(String, Digest)>> {
        let v: Vec<_> =
            self.0.iter().filter_map(|(p, fs)| fs.get(path).map(|b| (p.clone(), Alg::Xxh3_128.of(b)))).collect();
        (!v.is_empty()).then_some(v)
    }
    fn read(&self, path: &str) -> Option<Cow<'_, [u8]>> {
        self.0.iter().rev().find_map(|(_, fs)| fs.get(path)).map(|b| Cow::Borrowed(&b[..]))
    }
    fn list(&self, dir: &str) -> Vec<(String, Digest)> {
        let pre = format!("{dir}/");
        self.0
            .iter()
            .filter_map(|(p, fs)| {
                let n: Vec<&str> = fs.keys().filter(|k| k.starts_with(&pre)).map(String::as_str).collect();
                (!n.is_empty()).then(|| (p.clone(), Alg::Xxh3_128.of(n.join("\n").as_bytes())))
            })
            .collect()
    }
}

struct SizeCook(u32);

impl Cook for SizeCook {
    type Model = Sizes;
    const KIND: &'static str = "test";
    const COOKER: u32 = 1;
    fn cook(&self, _unit: &str, rec: &Recorder) -> Result<Sizes, String> {
        let mut names = Vec::new();
        let mut total = 0;
        for n in ["a.txt", "b.txt", "missing.txt"] {
            if let Some(b) = rec.read(n) {
                names.push(n.to_string());
                total += b.len() as u64;
            }
        }
        Ok(Sizes { names, total: total + u64::from(self.0) })
    }
}

struct Size2Cook;

impl Cook for Size2Cook {
    type Model = Sizes2;
    const KIND: &'static str = "test";
    const COOKER: u32 = 1;
    fn cook(&self, _: &str, _: &Recorder) -> Result<Sizes2, String> {
        Ok(Sizes2 { names: vec![], total: 0, extra: 0 })
    }
}

fn header() -> Header {
    Header {
        kind: "model/test/u".into(),
        target: "desktop".into(),
        build: 0,
        layout: 7,
        cooker: 1,
        stack: vec!["base".into()],
        lookups: vec![Lookup {
            path: "a.txt".into(),
            found: true,
            contrib: vec![Contrib { pack: "base".into(), digest: "xxh3-128:00".into() }],
        }],
        listings: vec![],
        bundles: vec![ExtBundle { sort: 0, pack: "base".into(), name: "x.obz".into(), size: 5, digest: "d".into() }],
        layouts: vec![LayoutText { section: "model".into(), text: "T{}".into() }],
        sections: vec![],
    }
}

#[test]
fn a_cooked_file_round_trips_byte_for_byte() {
    let big: Vec<u8> = (0..(HASH_CHUNK + 1000)).map(|i| (i * 7) as u8).collect();
    let bytes = encode(header(), &[("model", b"abc"), ("big", &big), ("empty", b"")]);
    let f = CookedFile::parse(&bytes).unwrap();
    f.verify().unwrap();
    assert_eq!(f.section("model"), Some(&b"abc"[..]));
    assert_eq!(f.section("big").unwrap(), &big[..]);
    assert_eq!(f.header.sections[1].hashes.len(), 2);
    for e in &f.header.sections {
        assert_eq!(e.offset as usize % SECTION_ALIGN, 0);
    }
    assert_eq!(f.reencode(), bytes, "encode(parse(b)) must equal b");
    // The encoding does not depend on anything but its input.
    assert_eq!(encode(header(), &[("model", b"abc"), ("big", &big), ("empty", b"")]), bytes);
}

#[test]
fn damage_and_other_formats_are_misses() {
    let bytes = encode(header(), &[("model", b"abcdef")]);
    let at = CookedFile::parse(&bytes).unwrap().header.sections[0].offset as usize;
    let mut bad = bytes.clone();
    bad[at] ^= 1;
    let f = CookedFile::parse(&bad).unwrap();
    assert!(matches!(f.verify(), Err(Miss::Corrupt(_))));
    let mut bad = bytes.clone();
    bad[FRAME_LEN + 3] ^= 1;
    assert!(matches!(CookedFile::parse(&bad), Err(Miss::Corrupt(_))));
    let mut v2 = bytes.clone();
    v2[8] = 2;
    assert!(matches!(CookedFile::parse(&v2), Err(Miss::NotCooked(_))));
    assert!(matches!(CookedFile::parse(&bytes[..20]), Err(Miss::NotCooked(_))));
    assert!(matches!(CookedFile::parse(&bytes[..FRAME_LEN + 4]), Err(Miss::Corrupt(_))));
    assert!(CookedFile::parse(b"not a cooked file at all, not even close").is_err());
}

#[test]
fn an_external_reference_names_a_range_of_a_source() {
    let r = ExtRef { bundle: 1, offset: 4, len: 3 };
    assert_eq!(ExtRef::from_bytes(&r.to_bytes()), Some(r));
    let (a, b) = (&b"0123456789"[..], &b"abcdefghij"[..]);
    assert_eq!(r.resolve(&[a, b]), Some(&b"efg"[..]));
    assert_eq!(ExtRef { bundle: 2, ..r }.resolve(&[a, b]), None);
    assert_eq!(ExtRef { offset: 9, ..r }.resolve(&[a, b]), None);
    let mut bad = r.to_bytes();
    bad[5] = 1;
    assert_eq!(ExtRef::from_bytes(&bad), None);
}

#[test]
fn the_layout_description_comes_from_the_declaration() {
    assert_eq!(Sizes::DESC, "Sizes{names:Vec<String>,total:u64,}");
    assert_ne!(layout_hash(&[("model", Sizes::DESC)]), layout_hash(&[("model", Sizes2::DESC)]));
    let mut w = Writer::default();
    Sizes { names: vec!["x".into()], total: 9 }.put(&mut w);
    let mut r = Reader::new(&w.buf);
    assert_eq!(Sizes::get(&mut r).unwrap(), Sizes { names: vec!["x".into()], total: 9 });
}

fn store(name: &str) -> (ob_testkit::Scratch, CookedStore) {
    let s = ob_testkit::Scratch::new(name);
    let st = CookedStore::new(s.path().join("cooked"));
    (s, st)
}

#[test]
fn a_hit_equals_a_fresh_cook_and_a_changed_input_is_a_miss() {
    let (_s, st) = store("cook-hit");
    let v = Layers::new(&[("base", &[("a.txt", "aaa"), ("b.txt", "bb"), ("z/1", "x")])]);
    let (m1, o1) = st.get(&SizeCook(0), "u", Target::Desktop, &v).unwrap();
    assert_eq!(o1, Outcome::Cooked { why: None });
    let (m2, o2) = st.get(&SizeCook(0), "u", Target::Desktop, &v).unwrap();
    assert_eq!(o2, Outcome::Hit);
    assert_eq!(m1, m2);
    let fresh = SizeCook(0).cook("u", &Recorder::new(&v)).unwrap();
    assert_eq!(m2, fresh);
    // The file the cook read changed.
    let v2 = Layers::new(&[("base", &[("a.txt", "aaaa"), ("b.txt", "bb")])]);
    let (m3, o3) = st.get(&SizeCook(0), "u", Target::Desktop, &v2).unwrap();
    assert_eq!(o3, Outcome::Cooked { why: Some("a.txt changed".into()) });
    assert_eq!(m3.total, 6);
    // Another target, another cooker's answer for the same file name: separate entries.
    assert_eq!(st.get(&SizeCook(0), "u", Target::Web, &v2).unwrap().1, Outcome::Cooked { why: None });
    // A type that changed layout makes the old entry a miss, with no version to bump.
    let e = st.lookup(&Size2Cook, "u", Target::Desktop, &v2, true);
    assert_eq!(e.unwrap_err(), Miss::Other("another layout"));
}

#[test]
fn unrelated_layers_and_their_order_do_not_matter_related_ones_do() {
    let (_s, st) = store("cook-trace");
    let base = Layers::new(&[("base", &[("a.txt", "aaa"), ("b.txt", "bb")])]);
    st.get(&SizeCook(0), "u", Target::Desktop, &base).unwrap();
    let hit = |v: &Layers| st.lookup(&SizeCook(0), "u", Target::Desktop, v, true).is_ok();
    // A mod that adds an unrelated file, below or above, and one that is reordered around it.
    assert!(hit(&Layers::new(&[("base", &[("a.txt", "aaa"), ("b.txt", "bb")]), ("mod", &[("other.txt", "x")])])));
    assert!(hit(&Layers::new(&[("mod", &[("other.txt", "x")]), ("base", &[("a.txt", "aaa"), ("b.txt", "bb")])])));
    assert!(hit(&Layers::new(&[
        ("m1", &[("q", "1")]),
        ("base", &[("a.txt", "aaa"), ("b.txt", "bb")]),
        ("m2", &[("r", "2")])
    ])));
    // A mod that touches a file the cook read, or adds one it looked for and did not find.
    assert!(!hit(&Layers::new(&[("base", &[("a.txt", "aaa"), ("b.txt", "bb")]), ("mod", &[("a.txt", "new")])])));
    assert!(!hit(&Layers::new(&[("base", &[("a.txt", "aaa"), ("b.txt", "bb")]), ("mod", &[("missing.txt", "now")])])));
    // Whatever the layers, a hit equals a fresh cook.
    for v in [
        Layers::new(&[("x", &[("a.txt", "aaa"), ("b.txt", "bb")]), ("y", &[("c", "c")])]),
        Layers::new(&[("y", &[("c", "c")]), ("x", &[("a.txt", "aaa"), ("b.txt", "bb")])]),
    ] {
        let (m, _) = st.get(&SizeCook(0), "u", Target::Desktop, &v).unwrap();
        assert_eq!(m, SizeCook(0).cook("u", &Recorder::new(&v)).unwrap());
    }
}

#[test]
fn a_damaged_entry_is_cooked_again() {
    let (_s, st) = store("cook-damage");
    let v = Layers::new(&[("base", &[("a.txt", "aaa"), ("b.txt", "bb")])]);
    st.get(&SizeCook(0), "u", Target::Desktop, &v).unwrap();
    let p = st.path("test", "u", Target::Desktop);
    let mut b = std::fs::read(&p).unwrap();
    let last = b.len() - 1;
    b[last] ^= 0xFF;
    std::fs::write(&p, &b).unwrap();
    assert!(matches!(st.lookup(&SizeCook(0), "u", Target::Desktop, &v, true), Err(Miss::Corrupt(_))));
    st.cook(&SizeCook(0), "u", Target::Desktop, &v).unwrap();
    assert!(st.lookup(&SizeCook(0), "u", Target::Desktop, &v, true).is_ok());
}

#[test]
fn the_cooker_version_and_the_unit_are_part_of_the_key() {
    struct V2;
    impl Cook for V2 {
        type Model = Sizes;
        const KIND: &'static str = "test";
        const COOKER: u32 = 2;
        fn cook(&self, u: &str, r: &Recorder) -> Result<Sizes, String> {
            SizeCook(0).cook(u, r)
        }
    }
    let (_s, st) = store("cook-version");
    let v = Layers::new(&[("base", &[("a.txt", "aaa")])]);
    st.get(&SizeCook(0), "u", Target::Desktop, &v).unwrap();
    assert_eq!(st.lookup(&V2, "u", Target::Desktop, &v, false).unwrap_err(), Miss::Other("another cooker version"));
    assert!(matches!(st.lookup(&SizeCook(0), "other", Target::Desktop, &v, false), Err(Miss::NotCooked(_))));
}
