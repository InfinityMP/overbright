use super::*;
use crate::graduate::MemItems;
use crate::roads_text::testkit;

fn face(group: u8, flags: u8) -> [u8; 32] {
    let mut f = [0u8; 32];
    f[0] = group;
    f[3] = flags;
    f[6] = 0xFF;
    f[7] = 0xFF;
    f
}

fn pack() -> Pack {
    let faces: Vec<u8> = [face(0, 0x10), face(1, 0x12), face(0, 0x11)].concat();
    // Cell 0 lists floor, wall; cell 1 lists the other floor.
    let refs: Vec<u8> =
        [(0u16, 3u16), (1, 1), (2, 15)].iter().flat_map(|(a, b)| [a.to_le_bytes(), b.to_le_bytes()].concat()).collect();
    let cells: Vec<u8> =
        [(0u16, 2u16), (2, 1)].iter().flat_map(|(a, b)| [a.to_le_bytes(), b.to_le_bytes()].concat()).collect();
    Pack {
        section: 1427,
        width: 2,
        height: 1,
        origin: [-288.0, f32::NAN],
        bounds_min: [-0.0, 1.5, -127.0],
        bounds_max: [1.0, 2.0, 3.0],
        faces,
        refs,
        cells,
    }
}

fn swap_refs(p: &mut Pack) {
    let r = p.refs.clone();
    p.refs[0..4].copy_from_slice(&r[4..8]);
    p.refs[4..8].copy_from_slice(&r[0..4]);
}

fn mem(items: Vec<Item>) -> MemItems {
    MemItems(items.into_iter().map(|i| (i.path, i.bytes)).collect())
}

fn vol(name: &str, off: bool) -> Volume {
    let mut other = DEFAULT_OTHER;
    if off {
        other[3] = 9;
    }
    let v = |x: f32| Vertex { position: [x, -0.0, f32::NAN], count: 2, first: 0, support: 1, other };
    Volume {
        name: name.into(),
        hash: crate::names::name_hash(name),
        words: [3, 3, 0x045093a8, 0, 1],
        vertex_count: 3,
        tail: [0; 28],
        vertices: vec![v(1.0), v(2.0), v(3.0)],
        links: vec![1, 2, 0, 2],
    }
}

fn groups() -> Vec<Group> {
    vec![
        Group { hash: 0, u_0x04: 99349, on: 1, name: "NONE".into() },
        Group { hash: 0x4EA23F71, u_0x04: 14, on: 1, name: "PLAYER_BARRIERS_4162".into() },
    ]
}

#[test]
fn a_pack_round_trips_through_its_items() {
    let p = pack();
    let body = p.encode();
    assert_eq!(Pack::parse(&body).unwrap().encode(), body);
    let items = pack_items("L4RA", &p);
    assert_eq!(items[0].path, "world/L4RA/collision/1427.toml");
    let m = mem(items);
    let back = read_pack(&m, "world/L4RA/collision/1427.toml", Some(2)).unwrap();
    assert_eq!(back.encode(), body);
}

#[test]
fn damaged_packs_are_refused_with_their_rule() {
    let body = pack().encode();
    let rule = |b: &[u8]| Pack::parse(b).unwrap_err().rule;
    assert_eq!(rule(&body[..body.len() - 4]), Rule::Col2);
    let mut b = body.clone();
    b[8 + 2] = 1; // the header's pad
    assert_eq!(rule(&b), Rule::Conv11);
    let check = |f: &dyn Fn(&mut Pack), groups| {
        let mut p = pack();
        f(&mut p);
        p.check(groups).unwrap_err().rule
    };
    assert_eq!(check(&|p| p.width = 3, Some(2)), Rule::Col2);
    assert_eq!(check(&|p| p.faces[6] = 0, Some(2)), Rule::Col5);
    assert_eq!(check(&|p| p.refs[0] = 9, Some(2)), Rule::Col3);
    assert_eq!(check(&|p| p.cells[2] = 9, Some(2)), Rule::Col3);
    assert_eq!(check(&|p| swap_refs(p), Some(2)), Rule::Col4);
    assert_eq!(check(&|_| {}, Some(1)), Rule::Col6);
    // The open files.
    let items = pack_items("L4RA", &pack());
    let with = |f: &dyn Fn(&mut BTreeMap<String, Vec<u8>>)| {
        let mut m = mem(items
            .iter()
            .map(|i| Item { path: i.path.clone(), bytes: i.bytes.clone(), stored: i.stored })
            .collect())
        .0;
        f(&mut m);
        read_pack(&MemItems(m), "world/L4RA/collision/1427.toml", Some(2)).unwrap_err().rule
    };
    let t = "world/L4RA/collision/1427.toml";
    assert_eq!(
        with(&|m| {
            let s = String::from_utf8(m[t].clone()).unwrap().replace("section = 1427", "section = 1428");
            m.insert(t.into(), s.into_bytes());
        }),
        Rule::Col1
    );
    assert_eq!(
        with(&|m| {
            let s = String::from_utf8(m[t].clone()).unwrap().replace("ob.collision/1.0", "ob.collision-delta/1.0");
            m.insert(t.into(), s.into_bytes());
        }),
        Rule::Conv3
    );
    assert_eq!(
        with(&|m| {
            m.get_mut("world/L4RA/collision/1427.bin").unwrap()[0] ^= 1;
        }),
        Rule::Rte3
    );
    assert_eq!(
        with(&|m| {
            m.remove("world/L4RA/collision/1427.bin");
        }),
        Rule::Rte1
    );
}

#[test]
fn groups_and_volumes_round_trip_at_any_offset() {
    let g = groups();
    assert_eq!(parse_groups(&encode_groups(&g)).unwrap(), g);
    let vs = vec![vol("CV_A", false), vol("CV_B", true)];
    for at in [0usize, 4, 8, 13, 248524] {
        let chunk = encode_volumes(&vs, at);
        assert_eq!(encode_volumes(&parse_volumes(&chunk[8..], at + 8).unwrap(), at), chunk, "{at}");
    }
    let s = Shared { groups: g, volumes: vs };
    let t = shared_text(&s);
    let back = parse_shared(&t).unwrap();
    assert_eq!(encode_groups(&back.groups), encode_groups(&s.groups));
    assert_eq!(encode_volumes(&back.volumes, 3), encode_volumes(&s.volumes, 3));
    assert!(t.contains("vertex_other"));
}

#[test]
fn damaged_shared_data_is_refused_with_its_rule() {
    let mut body = encode_groups(&groups());
    assert_eq!(parse_groups(&body[..40]).unwrap_err().rule, Rule::Col8);
    body[9 + 22] = b'x';
    assert_eq!(parse_groups(&body).unwrap_err().rule, Rule::Conv11);
    let dup = vec![groups()[0].clone(), groups()[0].clone()];
    assert_eq!(parse_groups(&encode_groups(&dup)).unwrap_err().rule, Rule::Col8);
    let many: Vec<Group> = (0..257).map(|i| Group { hash: i, u_0x04: 0, on: 1, name: format!("G{i}") }).collect();
    assert_eq!(parse_groups(&encode_groups(&many)).unwrap_err().rule, Rule::Col8);
    let chunk = encode_volumes(&[vol("CV_A", false)], 4);
    let mut b = chunk[8..].to_vec();
    b[8] = 0x77; // the filler
    assert_eq!(parse_volumes(&b, 12).unwrap_err().rule, Rule::Col9);
    assert_eq!(parse_volumes(&chunk[8..chunk.len() - 2], 12).unwrap_err().rule, Rule::Col9);
    let text = shared_text(&Shared { groups: vec![], volumes: vec![vol("CV_A", false)] });
    let bad = |from: &str, to: &str| parse_shared(&text.replacen(from, to, 1)).unwrap_err().rule;
    assert_eq!(bad("support = [1, 1, 1]", "support = [1, 1]"), Rule::Col9);
    assert_eq!(bad("links = [1, 2, 0, 2]", "links = [1, 2, 0, 7]"), Rule::Col9);
    assert_eq!(bad("first = [0, 0, 0]", "first = [0, 0, 9]"), Rule::Col9);
    assert_eq!(bad("count = [2, 2, 2]", "count = [2, 2, \"x\"]"), Rule::Conv6);
    assert_eq!(bad("hash = \"0x", "hash = \"0y"), Rule::Conv6);
    assert_eq!(bad("schema = \"ob.collision-shared/1.0\"", "schema = \"ob.collision-delta/1.0\""), Rule::Conv3);
    assert_eq!(bad("name = \"CV_A\"", "nam = \"CV_A\""), Rule::Conv5);
}

fn chunk(id: u32, body: &[u8]) -> Vec<u8> {
    [id.to_le_bytes().to_vec(), (body.len() as u32).to_le_bytes().to_vec(), body.to_vec()].concat()
}

/// The collision chunks of a synthetic region, to append to a track file that is `track_len` bytes long and to a
/// stream file: (the barrier groups and prop volumes for the track file, two packs for the stream file).
pub(crate) fn synth_chunks(track_len: usize) -> (Vec<u8>, Vec<u8>) {
    let first = chunk(GROUPS, &encode_groups(&groups()));
    let track = [first.clone(), encode_volumes(&[vol("CV_A", false)], track_len + first.len())].concat();
    let mut p2 = pack();
    p2.section = 1428;
    (track, [chunk(PACK, &pack().encode()), chunk(PACK, &p2.encode())].concat())
}

#[test]
fn the_kind_graduates_a_region_and_keeps_a_broken_pack_whole() {
    let first = chunk(GROUPS, &encode_groups(&groups()));
    let track = [first.clone(), encode_volumes(&[vol("CV_A", false)], first.len())].concat();
    let mut p2 = pack();
    p2.section = 1428;
    let stream = [chunk(PACK, &pack().encode()), chunk(PACK, &p2.encode())].concat();
    let (items, decoded) = testkit::kind_round(
        &COLLISION,
        "world-L4RA",
        &[("TRACKS/L4RA.BUN", track.clone()), ("TRACKS/STREAML4RA.BUN", stream.clone())],
    );
    assert_eq!(decoded, 4);
    assert_eq!(
        items.0.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "world/L4RA/collision/1427.bin",
            "world/L4RA/collision/1427.toml",
            "world/L4RA/collision/1428.bin",
            "world/L4RA/collision/1428.toml",
            "world/L4RA/collision/shared.toml"
        ]
    );
    // A pack with a floor after a wall, a repeated section and a broken constant stay whole.
    let mut bad = pack();
    swap_refs(&mut bad);
    let mut pad = pack().encode();
    pad[8 + 2] = 1;
    let stream =
        [chunk(PACK, &bad.encode()), chunk(PACK, &pack().encode()), chunk(PACK, &pack().encode()), chunk(PACK, &pad)]
            .concat();
    let (items, decoded) = testkit::kind_round(&COLLISION, "world-L4RA", &[("TRACKS/STREAML4RA.BUN", stream)]);
    assert_eq!((decoded, items.0.len()), (1, 2));
}

#[test]
fn the_reference_install_round_trips_in_every_region() {
    let Some(root) = testkit::install() else { return };
    let (mut packs, mut volumes, mut groups) = (0, 0, 0);
    for (region, _) in testkit::regions(&root) {
        let read = |n: &str| std::fs::read(root.join("TRACKS").join(n)).unwrap();
        let (track, stream) = (read(&format!("{region}.BUN")), read(&format!("STREAM{region}.BUN")));
        let all = bundle::chunks(&stream, 0).filter(|c| c.id == PACK).count();
        let (items, decoded) = testkit::kind_round(
            &COLLISION,
            &format!("world-{region}"),
            &[(&format!("TRACKS/{region}.BUN"), track), (&format!("TRACKS/STREAM{region}.BUN"), stream)],
        );
        let s = read_shared(&items, &region).unwrap().expect("shared file");
        assert_eq!(decoded, all + 2, "{region}: every pack, the groups and the volumes");
        packs += all;
        volumes += s.volumes.len();
        groups += s.groups.len();
    }
    assert_eq!((packs, groups, volumes), (599, 170, 646));
}

#[test]
fn the_loader_gives_packs_in_section_order_and_checks_them() {
    let mut a = pack();
    a.section = 1500;
    let b = pack();
    let both = |groups| {
        let items = mem(pack_items("L4RA", &a).into_iter().chain(pack_items("L4RA", &b)).collect());
        packs_in(&items, "L4RA", groups)
    };
    let got = both(Some(2)).unwrap();
    assert_eq!(got, [b.encode(), a.encode()], "ascending sections, the original's bodies");
    // The groups' number is checked as at import (COL.6): face 1 is in group 1.
    assert_eq!(both(Some(1)).unwrap_err().rule, Rule::Col6);
    // A pack file not named after a section.
    let mut items = mem(pack_items("L4RA", &b)).0;
    items.insert("world/L4RA/collision/x.toml".into(), vec![]);
    assert_eq!(packs_in(&MemItems(items), "L4RA", None).unwrap_err().rule, Rule::Col1);
}

#[test]
fn the_kind_leaves_a_pack_out_of_section_order_whole() {
    let mut p2 = pack();
    p2.section = 1428;
    let stream = [chunk(PACK, &p2.encode()), chunk(PACK, &pack().encode())].concat();
    let (items, decoded) = testkit::kind_round(&COLLISION, "world-L4RA", &[("TRACKS/STREAML4RA.BUN", stream)]);
    assert_eq!((decoded, items.0.len()), (1, 2), "1427 after 1428 stays in the residual");
}

#[test]
fn the_shared_file_gives_the_engines_chunk_bodies() {
    let s = Shared { groups: groups(), volumes: vec![vol("CV_A", false), vol("CV_B", true)] };
    let items = mem(vec![Item { path: shared_path("L4RA"), bytes: shared_text(&s).into_bytes(), stored: true }]);
    let back = read_shared(&items, "L4RA").unwrap().unwrap();
    assert_eq!(encode_groups(&back.groups), encode_groups(&s.groups));
    assert_eq!(encode_volumes(&back.volumes, 0)[8..], encode_volumes(&s.volumes, 0)[8..]);
}

#[test]
fn region_of_a_track_file_name() {
    use std::path::Path;
    assert_eq!(region_of_file(Path::new("/g/TRACKS/STREAML4RA.BUN"), true).as_deref(), Some("L4RA"));
    assert_eq!(region_of_file(Path::new("/g/tracks/streaml4rb.bun"), true).as_deref(), Some("L4RB"));
    assert_eq!(region_of_file(Path::new("/g/TRACKS/L4RA.BUN"), false).as_deref(), Some("L4RA"));
    assert_eq!(region_of_file(Path::new("/g/TRACKS/L4RA.BUN"), true), None);
    assert_eq!(region_of_file(Path::new("/g/TRACKS/L4RA.LZC"), false), None);
}
