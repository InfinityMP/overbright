use super::*;
use crate::roads_text::testkit;

fn kind(name: &str, n: u32) -> KindRec {
    KindRec {
        name: name.into(),
        mass: 0.004,
        inertia: std::array::from_fn(|i| if i % 5 == 0 { 1.0 + i as f32 } else { -0.0 }),
        yaw_factor: 1.0,
        key: bin_hash(name),
        u_0x84: n,
        effects: n * 3,
        u_0x8c: n,
        linked: [0; 4],
        centre_of_mass: [0.0, -0.25, 0.5],
        u_0xc0: 0x3DCC_CCCD * n,
        break_impulse: 0.2,
        restitution: 0.1,
        u_0xd4: 0x001E_F6F8,
        material: bin_hash("TRAFFIC_CONE"),
        friction: 0.2,
        u_0xf0: [n as u8; 16],
    }
}

fn track() -> TrackRec {
    let mut b = kind("XO_BulletSS_A", 1);
    b.linked = [bin_hash("ZCS_PylonA"), 0, 0x1234_5678, 0];
    b.key = 7;
    b.yaw_factor = 0.5;
    b.material = 0x0BAD_F00D;
    let link = |scenery, kind| LinkRec { scenery, index: 3, instance_flags: 0x2410, kind };
    let group = |name: &str, members: Vec<u16>, tail: Vec<u8>| GroupRec {
        name: name.into(),
        hash: bin_hash(name),
        on: 0,
        members,
        tail,
    };
    TrackRec {
        kinds: vec![kind("ZCS_PylonA", 0), b],
        links: vec![link(1407, 1), link(-2, 10)],
        groups: vec![
            group("SMOKEABLE", vec![0], vec![0x43, 0x68]),
            group("BARRIERS_4001", vec![1, 0], vec![]),
            GroupRec { hash: 5, on: 1, ..group("FREE_ROAM", vec![1], vec![0, 0]) },
        ],
    }
}

fn packs() -> Vec<PackRec> {
    let prop = |link| PropRec {
        kind: bin_hash("ZCS_PylonA"),
        link,
        solid: 0x574A_ACBA,
        bbox_min: [-1.5, 2.0, 0.1],
        bbox_max: [1.5, 3.0, 0.9],
        transform: std::array::from_fn(|i| i as f32 * 0.1),
    };
    vec![
        PackRec { section: 121, first_bit: 10, props: vec![prop(0), prop(1)] },
        PackRec { section: 122, first_bit: 12, props: vec![] },
        PackRec { section: 130, first_bit: 12, props: vec![prop(1)] },
    ]
}

/// A track file whose prop kinds start at `lead` bytes past a 16-byte boundary (0 or 8).
fn track_file(t: &TrackRec, lead: usize) -> Vec<u8> {
    let src = track_text(t);
    let mut f = Vec::new();
    ri::put_chunk(0, &vec![0; lead], &mut f);
    for id in [SCENERY_LINKS, SCENERY_GROUPS, OBJECT_INFOS] {
        let at = f.len() as u64;
        encode_track(&src, id, 0, at, &mut f).unwrap();
    }
    f
}

fn stream_file() -> Vec<u8> {
    let src = props_text(&packs());
    let mut f = Vec::new();
    for k in 0..3 {
        ri::put_chunk(0, &vec![0; 8 * k], &mut f);
        let at = f.len() as u64;
        encode_props(&src, OBJECT_INSTANCES, k, at, &mut f).unwrap();
    }
    f
}

#[test]
fn the_texts_read_back_and_name_what_they_can() {
    let t = track();
    let src = track_text(&t);
    assert_eq!(parse_track_text(&src).unwrap(), t);
    assert!(src.contains("material = \"TRAFFIC_CONE\""), "{src}");
    assert!(src.contains("linked = [\"ZCS_PylonA\", \"0x00000000\", \"0x12345678\", \"0x00000000\"]"), "{src}");
    assert!(src.contains("u_tail = \"hex:4368\""), "{src}");
    let empty = track_text(&TrackRec::default());
    assert_eq!(parse_track_text(&empty).unwrap(), TrackRec::default());
    assert_eq!(parse_props_text(&props_text(&packs())).unwrap(), packs());
    // A prop may name its kind.
    let named = props_text(&packs()).replace(&hex32(bin_hash("ZCS_PylonA")), "\"ZCS_PylonA\"");
    assert_eq!(parse_props_text(&named).unwrap(), packs());
}

#[test]
fn the_kind_graduates_both_files_and_keeps_an_odd_one_whole() {
    for lead in [0, 8] {
        let f = track_file(&track(), lead);
        let (items, decoded) = testkit::kind_round(&SMACKABLES, "world-L4RA", &[("TRACKS/L4RA.BUN", f)]);
        assert_eq!(
            (decoded, items.0.keys().map(String::as_str).collect::<Vec<_>>()),
            (3, vec!["world/L4RA/smackables.toml"])
        );
    }
    let (items, decoded) = testkit::kind_round(&SMACKABLES, "world-L4RA", &[("TRACKS/STREAML4RA.BUN", stream_file())]);
    assert_eq!((decoded, items.0.keys().map(String::as_str).collect::<Vec<_>>()), (3, vec!["world/L4RA/props.toml"]));
    // A byte without a field in any chunk of the part: no item, every chunk is kept.
    let at_end = |f: &mut Vec<u8>, back: usize| {
        let n = f.len() - back;
        f[n] = 1;
    };
    let mut odd = track_file(&track(), 0);
    at_end(&mut odd, 0x18); // the last kind's padding at +0xE8
    let mut odd_stream = stream_file();
    at_end(&mut odd_stream, PROP - 0xC); // the last prop's padding at +0xC
    for (p, f) in [("TRACKS/L4RA.BUN", odd), ("TRACKS/STREAML4RA.BUN", odd_stream)] {
        let (items, decoded) = testkit::kind_round(&SMACKABLES, "world-L4RA", &[(p, f)]);
        assert_eq!((decoded, items.0.len()), (0, 0), "{p}");
    }
    // A missing chunk of the three: kept whole as well.
    let mut two = Vec::new();
    encode_track(&track_text(&track()), SCENERY_LINKS, 0, 0, &mut two).unwrap();
    let (items, _) = testkit::kind_round(&SMACKABLES, "world-L4RA", &[("TRACKS/L4RA.BUN", two)]);
    assert!(items.0.is_empty());
}

#[test]
fn damaged_text_is_refused() {
    let good = track_text(&track());
    let bad = |from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        parse_track_text(&good.replacen(from, to, 1)).unwrap_err().rule
    };
    assert_eq!(bad("ob.smackables/1.0", "ob.smackables/2.0"), bad("ob.smackables/1.0", "ob.smackables/3.0"));
    assert_eq!(bad("kind = 10", "kind = 256"), Rule::Conv6);
    assert_eq!(bad("index = 3, ", ""), Rule::Conv5);
    assert_eq!(bad("link = [", "lnk = ["), Rule::Conv5);
    assert_eq!(bad("mass_tonne = ", "mass = "), Rule::Conv5);
    assert_eq!(bad("friction = ", "bogus = 1\nfriction = "), Rule::Conv4);
    assert_eq!(bad("name = \"ZCS_PylonA\"", "name = \"ZCS_PylonA_is_far_too_long\""), Rule::Conv6);
    assert_eq!(bad("hex:4368", "hex:43"), Rule::Conv6);
    assert_eq!(bad("members = [1, 0]", "members = [1, 70000]"), Rule::Conv6);
    assert_eq!(bad(", \"0x00000000\"]", "]"), Rule::Conv6);
    let good = props_text(&packs());
    let bad = |from: &str, to: &str| parse_props_text(&good.replacen(from, to, 1)).unwrap_err().rule;
    assert_eq!(bad("link = 0", "link = 65536"), Rule::Conv6);
    assert_eq!(bad("link = 0\n", ""), Rule::Conv5);
    assert_eq!(bad("link = 0", "link = 0\nbogus = 1"), Rule::Conv4);
    assert_eq!(bad("section = 121\n", ""), Rule::Conv5);
    assert!(encode_props(&good, OBJECT_INSTANCES, 3, 0, &mut Vec::new()).is_err());
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_reference_install_round_trips_every_chunk() {
    use ob_formats::formats::{bundle::chunks, bundle::id::SCENERY_SECTION, scenery::parse_scenery_section};
    let Some(root) = testkit::install() else { return };
    let (mut kinds, mut links, mut groups, mut pack_n, mut props, mut files) = (0, 0, 0, 0, 0, 0);
    for r in ["L4RA", "L4RB", "L4RC", "L4RD", "L4RF", "L4RG", "L4RH", "L4RR"] {
        let unit = format!("world-{r}");
        let (track, stream) = (format!("TRACKS/{r}.BUN"), format!("TRACKS/STREAM{r}.BUN"));
        let (track_b, stream_b) =
            (std::fs::read(root.join(&track)).unwrap(), std::fs::read(root.join(&stream)).unwrap());
        let want = ri::chunks_of(&stream_b, &[OBJECT_INSTANCES]).len();
        let (items, decoded) =
            testkit::kind_round(&SMACKABLES, &unit, &[(&track, track_b), (&stream, stream_b.clone())]);
        assert_eq!((decoded, items.0.len()), (3 + want, 1 + usize::from(want > 0)), "{r}");
        files += items.0.len();
        let text = |f: &str| items.0.get(&format!("world/{r}/{f}")).map(|b| std::str::from_utf8(b).unwrap());
        let t = parse_track_text(text("smackables.toml").unwrap()).unwrap();
        (kinds, links, groups) = (kinds + t.kinds.len(), links + t.links.len(), groups + t.groups.len());
        let Some(p) = text("props.toml") else { continue };
        let p = parse_props_text(p).unwrap();
        pack_n += p.len();
        // A prop's `solid` is the first model of the scenery info its link's instance uses.
        let mut scenery = HashMap::new();
        for c in chunks(&stream_b, 0).filter(|c| c.id == SCENERY_SECTION) {
            let s = parse_scenery_section(c).unwrap();
            scenery.entry(s.section_number as i32).or_insert(s);
        }
        for x in p.iter().flat_map(|p| &p.props) {
            let l = &t.links[usize::from(x.link)];
            let s = &scenery[&i32::from(l.scenery)];
            let info = &s.infos[s.instances[l.index as usize].info as usize];
            assert_eq!(info.lod_solids[0], x.solid, "{r} link {}", x.link);
            assert!(t.kinds.iter().any(|k| k.key == x.kind), "{r}: the kind of a prop is in the region's file");
            props += 1;
        }
    }
    eprintln!("files {files}: kinds {kinds} links {links} groups {groups}; packs {pack_n} props {props}");
    assert_eq!((kinds, links, groups, pack_n, props), (566, 21342, 181, 231, 1535));
}

/// The chunks of one file are rebuilt from one reading of its text: the text is parsed once, not once per chunk.
#[test]
fn a_text_is_read_once_for_all_its_chunks() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static READS: AtomicUsize = AtomicUsize::new(0);
    static LAST: Last<usize> = Last::new();
    fn parse(s: &str) -> Result<usize, Refusal> {
        READS.fetch_add(1, Ordering::Relaxed);
        s.parse().map_err(|_| Refusal::new(Rule::Conv6, "a number"))
    }
    for _ in 0..5 {
        assert_eq!((*LAST.read("12", parse).unwrap(), *LAST.read("7", parse).unwrap()), (12, 7));
    }
    assert_eq!(READS.load(Ordering::Relaxed), 2);
    // A refused text is not held; an edited one is read anew.
    assert!(LAST.read("x", parse).is_err() && LAST.read("x", parse).is_err());
    assert_eq!(*LAST.read("13", parse).unwrap(), 13);
}
