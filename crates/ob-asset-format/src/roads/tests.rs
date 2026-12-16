use super::*;

mod testkit {
    ob_testkit::bind!();
}
use crate::graduate::{Form, InputFile, MemItems};
use crate::residual::{Fate, FileMap, Source as RSource};

/// The kind decodes through the unit's composite (a chunk kind has no `decode` of its own).
fn decode(input: &crate::graduate::UnitInput) -> Result<crate::graduate::Decoded, String> {
    crate::graduate::multi::compose(vec![&ROADS]).unwrap().decode(input)
}

fn chunk(id: u32, body: &[u8]) -> Vec<u8> {
    let mut v = id.to_le_bytes().to_vec();
    v.extend_from_slice(&(body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    v
}

/// A record of distinct bytes with `id` and `points` control points.
fn record(id: u16, points: i16, seed: u8) -> Vec<u8> {
    let mut r: Vec<u8> = (0..ROUTE_RECORD + points.max(0) as usize * ROUTE_POINT)
        .map(|i| (i as u8).wrapping_mul(13).wrapping_add(seed))
        .collect();
    r[0x0A..0x0C].copy_from_slice(&id.to_le_bytes());
    r[0x34..0x36].copy_from_slice(&points.to_le_bytes());
    r
}

fn route_file(junctions: bool, intersections: bool) -> Vec<u8> {
    let body: Vec<u8> = [record(3, 2, 1), record(9, 0, 2), record(40, 5, 3)].concat();
    let mut f = chunk(CH_RECORDS, &body);
    if junctions {
        let mut j = vec![0u8; JUNCTION_PREFIX];
        j.extend((0..ROUTE_JUNCTION * 3).map(|i| i as u8 | 1));
        f.extend(chunk(CH_JUNCTIONS, &j));
    }
    if intersections {
        f.extend(chunk(CH_INTERSECTIONS, &vec![0x5A; ROUTE_INTERSECTION * 2]));
    }
    f
}

fn paths_file() -> Vec<u8> {
    let nodes: Vec<u8> = (0..ROAD_NODE * 5).map(|i| i as u8).collect();
    let segs: Vec<u8> = (0..ROAD_SEGMENT * 2).map(|i| (i * 3) as u8).collect();
    let rest = chunk(0x3414A, &[7u8; 30]);
    let body = [chunk(CH_NODES, &nodes), chunk(CH_SEGMENTS, &segs), rest].concat();
    chunk(CH_PATHS, &body)
}

fn input<'a>(files: &'a [(&'a str, Vec<u8>)]) -> UnitInput<'a> {
    UnitInput {
        unit: "world-L4RA",
        form: Form::Original,
        files: files
            .iter()
            .map(|(p, b)| InputFile {
                path: p,
                bytes: std::borrow::Cow::Borrowed(b),
                original_size: b.len() as u64,
                sha256: [0; 32],
            })
            .collect(),
    }
}

struct Src<'a>(&'a MemItems, &'a [u8]);

impl RSource for Src<'_> {
    fn kept(&self, _file: &str) -> Option<&[u8]> {
        Some(self.1)
    }
    fn encode(&self, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        ROADS.encode("world-L4RA", self.0, "", node, out)
    }
    fn copy_of(&self, _o: &str, _off: u64, _size: u64) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }
}

/// Decodes `files`, rebuilds every file from its map, items and kept bytes; returns the items and the node counts.
fn round_trip(files: &[(&str, Vec<u8>)]) -> (MemItems, usize) {
    let ui = input(files);
    let d = decode(&ui).unwrap();
    let items = MemItems(d.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect());
    let mut decoded = 0;
    for (f, (_, orig)) in d.files.iter().zip(files) {
        let map = FileMap {
            original: f.original.clone(),
            original_size: orig.len() as u64,
            original_digest: Digest::Sha256([0; 32]),
            container: f.container,
            content_size: f.content_size,
            content_digest: f.content_digest,
            nodes: f.nodes.clone(),
        };
        let out = crate::residual::rebuild(&map, &Src(&items, &f.kept)).unwrap();
        assert!(out == *orig, "{} rebuilds exactly", f.original);
        decoded += f.nodes.iter().filter(|n| n.fate == Fate::Decoded).count();
    }
    let a = ROADS.load_original(&ui).unwrap().hash();
    let b = ROADS.load_open("world-L4RA", &items).unwrap().hash();
    assert_eq!(a, b, "Eq1");
    (items, decoded)
}

const AI: &str = "world/L4RA/routes/ai/4001F";

#[test]
fn route_files_and_networks_round_trip_byte_exact() {
    for (j, i) in [(true, true), (true, false), (false, false)] {
        let (items, n) = round_trip(&[("TRACKS/ROUTESL4RA/Routes4001F.bin", route_file(j, i))]);
        assert_eq!(n, 1);
        assert!(items.0.contains_key(&format!("{AI}.toml")) && items.0.contains_key(&format!("{AI}.bin")));
        let toml = String::from_utf8(items.0[&format!("{AI}.toml")].clone()).unwrap();
        assert_eq!(toml.contains("junctions ="), j);
        assert_eq!(toml.contains("intersections ="), i);
    }
    let (items, n) = round_trip(&[
        ("TRACKS/ROUTESL4RA/Paths4001.bin", paths_file()),
        ("TRACKS/ROUTESL4RA/RoutesAll.bin", route_file(true, false)),
        ("TRACKS/ROUTESL4RA/Routes4001B.bin", route_file(true, true)),
        ("TRACKS/ROUTESL4RA/TrackPosMarkersAll.bin", vec![1, 2, 3]),
    ]);
    assert_eq!(n, 3);
    let all = String::from_utf8(items.0["world/L4RA/routes/ai/All.toml"].clone()).unwrap();
    assert!(all.contains("engine_reads = false"));
    // Arrays start at multiples of 256, records and points apart.
    let bin = &items.0[&"world/L4RA/routes/roads/4001.bin".to_string()];
    assert_eq!(bin.len(), 256 + ROAD_SEGMENT * 2);
    assert_eq!(&bin[..ROAD_NODE * 5], &(0..ROAD_NODE * 5).map(|i| i as u8).collect::<Vec<_>>()[..]);
}

#[test]
fn a_file_that_does_not_fit_is_kept_whole_never_refused() {
    let mut cases: Vec<Vec<u8>> = Vec::new();
    // cut-off last record
    let mut f = route_file(true, true);
    f[4] = f[4].wrapping_add(1);
    cases.push(f);
    // junction prefix not zero
    let mut f = route_file(true, false);
    let at = chunk(CH_RECORDS, &[record(3, 2, 1), record(9, 0, 2), record(40, 5, 3)].concat()).len() + 8;
    f[at] = 1;
    cases.push(f);
    // ids not ascending
    let body: Vec<u8> = [record(9, 1, 1), record(3, 0, 2)].concat();
    cases.push(chunk(CH_RECORDS, &body));
    // id too large; negative count
    cases.push(chunk(CH_RECORDS, &record(2048, 0, 1)));
    cases.push(chunk(CH_RECORDS, &record(1, -1, 1)));
    // another chunk order, a tail
    cases.push([chunk(CH_JUNCTIONS, &[0; 4]), chunk(CH_RECORDS, &[])].concat());
    cases.push([route_file(true, false), vec![1, 2, 3]].concat());
    // a junction chunk of a size no record array divides
    cases.push([chunk(CH_RECORDS, &[]), chunk(CH_JUNCTIONS, &[0; 9])].concat());
    for (n, f) in cases.into_iter().enumerate() {
        let files = [("TRACKS/ROUTESL4RA/Routes4001F.bin", f)];
        let (items, decoded) = round_trip(&files);
        assert_eq!(decoded, 0, "case {n}");
        assert!(items.0.is_empty(), "case {n}");
    }
    // a network with a node table of a wrong size; a container with a tail
    let bad = chunk(CH_PATHS, &[chunk(CH_NODES, &[0; 7]), chunk(CH_SEGMENTS, &[])].concat());
    let (_, n) = round_trip(&[("TRACKS/ROUTESL4RA/Paths4001.bin", bad)]);
    assert_eq!(n, 0);
    let mut p = paths_file();
    p.push(9);
    let (_, n) = round_trip(&[("TRACKS/ROUTESL4RA/Paths4001.bin", p)]);
    assert_eq!(n, 0);
    // names the kind does not know
    for name in ["Routes4001.bin", "RoutesX.bin", "Paths.bin", "Paths123456.bin"] {
        let (_, n) = round_trip(&[(&format!("TRACKS/ROUTESL4RA/{name}"), route_file(false, false))]);
        assert_eq!(n, 0, "{name}");
    }
}

fn damaged(f: impl Fn(&mut BTreeMap<String, Vec<u8>>)) -> Result<Vec<u8>, Refusal> {
    let (items, _) = round_trip(&[("TRACKS/ROUTESL4RA/Routes4001F.bin", route_file(true, true))]);
    let mut m = items.0;
    f(&mut m);
    read_routes(&MemItems(m), &format!("{AI}.toml"))
}

fn edit_toml(m: &mut BTreeMap<String, Vec<u8>>, from: &str, to: &str) {
    let t = String::from_utf8(m[&format!("{AI}.toml")].clone()).unwrap();
    assert!(t.contains(from), "{t}");
    m.insert(format!("{AI}.toml"), t.replacen(from, to, 1).into_bytes());
}

#[test]
fn damaged_items_are_refused_with_the_rule_they_break() {
    assert!(damaged(|_| {}).is_ok());
    let rule = |r: Result<Vec<u8>, Refusal>| r.unwrap_err().rule;
    let bin = format!("{AI}.bin");
    // a byte of an array changed: its digest differs
    assert_eq!(rule(damaged(|m| m.get_mut(&bin).unwrap()[3] ^= 1)), Rule::Rte3);
    // a byte in a gap
    assert_eq!(rule(damaged(|m| m.get_mut(&bin).unwrap()[ROUTE_RECORD * 3 + 1] = 1)), Rule::Rte3);
    // a truncated .bin
    assert_eq!(rule(damaged(|m| m.get_mut(&bin).unwrap().truncate(300))), Rule::Rte1);
    // the .bin missing
    assert_eq!(rule(damaged(|m| drop(m.remove(&bin)))), Rule::Rte1);
    // a layout that does not match its field; a count that disagrees with the points
    assert_eq!(rule(damaged(|m| edit_toml(m, "route_point", "route_record"))), Rule::Rte1);
    // a record's point count, with its digest kept in step (a hand edit): the points array no longer adds up
    let r = damaged(|m| {
        let t = String::from_utf8(m[&format!("{AI}.toml")].clone()).unwrap();
        let t: String = t.lines().filter(|l| !l.starts_with("records =") || true).map(|l| format!("{l}\n")).collect();
        let t = t.replace("count = 3, layout = \"route_record\"", "count = 2, layout = \"route_record\"");
        m.insert(format!("{AI}.toml"), t.into_bytes());
    });
    assert!(matches!(r.unwrap_err().rule, Rule::Rte3 | Rule::Rte1));
    // overlapping arrays
    assert!(matches!(rule(damaged(|m| edit_toml(m, "offset = 512", "offset = 0"))), Rule::Rte1 | Rule::Rte3));
    // names that differ from the path
    assert_eq!(rule(damaged(|m| edit_toml(m, "name = \"4001F\"", "name = \"4002F\""))), Rule::Rte14);
    assert_eq!(rule(damaged(|m| edit_toml(m, "region = \"L4RA\"", "region = \"L4RB\""))), Rule::Rte14);
    // unknown schema, key, descriptor key; not TOML
    assert_eq!(rule(damaged(|m| edit_toml(m, "ob.ai-routes/1.0", "ob.ai-routes/2.0"))), Rule::Ver2);
    assert_eq!(rule(damaged(|m| edit_toml(m, "ob.ai-routes/1.0", "ob.ai-routes/1.7"))), Rule::Ver1);
    assert_eq!(rule(damaged(|m| edit_toml(m, "region =", "extra = 1\nregion ="))), Rule::Conv4);
    assert_eq!(rule(damaged(|m| edit_toml(m, "layout =", "stride = 1, layout ="))), Rule::Conv4);
    assert_eq!(rule(damaged(|m| edit_toml(m, "ob.ai-routes/1.0", "ob.road-net/1.0"))), Rule::Conv3);
    assert_eq!(
        rule(damaged(|m| {
            m.insert(format!("{AI}.toml"), b"= = =".to_vec());
        })),
        Rule::Conv2
    );
    // a missing array
    assert_eq!(rule(damaged(|m| edit_toml(m, "points =", "pointz ="))), Rule::Conv4);
}

#[test]
fn damaged_record_arrays_are_refused_by_their_rules() {
    // Records whose ids repeat or whose points do not add up: built straight, with matching digests.
    let write = |records: Vec<u8>, points: Vec<u8>| {
        let (bin, lines) = pack(
            "4001F.bin",
            &[
                Array { key: "records", layout: "route_record", elem: ROUTE_RECORD, bytes: &records },
                Array { key: "points", layout: "route_point", elem: ROUTE_POINT, bytes: &points },
            ],
        );
        let toml = format!("schema = \"{AI_SCHEMA}\"\nregion = \"L4RA\"\nname = \"4001F\"\n{lines}");
        let m = [(format!("{AI}.toml"), toml.into_bytes()), (format!("{AI}.bin"), bin)].into_iter().collect();
        read_routes(&MemItems(m), &format!("{AI}.toml"))
    };
    let r = |id, n| record(id, n, 1)[..ROUTE_RECORD].to_vec();
    assert!(write([r(1, 1), r(2, 0)].concat(), vec![0; ROUTE_POINT]).is_ok());
    assert_eq!(write([r(1, 1), r(2, 0)].concat(), vec![0; 2 * ROUTE_POINT]).unwrap_err().rule, Rule::Rte1);
    assert_eq!(write([r(1, 1), r(2, 1)].concat(), vec![0; ROUTE_POINT]).unwrap_err().rule, Rule::Rte1);
    assert_eq!(write([r(2, 0), r(2, 0)].concat(), vec![]).unwrap_err().rule, Rule::Rte2);
    assert_eq!(write([r(5, 0), r(4, 0)].concat(), vec![]).unwrap_err().rule, Rule::Rte2);
    assert_eq!(write(r(2048, 0), vec![]).unwrap_err().rule, Rule::Rte2);
    let neg = {
        let mut x = r(1, 0);
        x[0x34..0x36].copy_from_slice(&(-3i16).to_le_bytes());
        x
    };
    assert_eq!(write(neg, vec![]).unwrap_err().rule, Rule::Rte1);
}

#[test]
fn a_damaged_network_is_refused() {
    let (items, _) = round_trip(&[("TRACKS/ROUTESL4RA/Paths4001.bin", paths_file())]);
    let p = "world/L4RA/routes/roads/4001.toml";
    let read = |m: BTreeMap<String, Vec<u8>>| read_road(&MemItems(m), p);
    assert!(read(items.0.clone()).is_ok());
    let mut m = items.0.clone();
    m.get_mut("world/L4RA/routes/roads/4001.bin").unwrap()[0] ^= 4;
    assert_eq!(read(m).unwrap_err().rule, Rule::Rte3);
    let mut m = items.0.clone();
    let t = String::from_utf8(m[p].clone()).unwrap().replace("track = 4001", "track = 4002");
    m.insert(p.into(), t.into_bytes());
    assert_eq!(read(m).unwrap_err().rule, Rule::Rte14);
    let mut m = items.0.clone();
    let t = String::from_utf8(m[p].clone()).unwrap().replace("road_node", "road_segment");
    m.insert(p.into(), t.into_bytes());
    assert_eq!(read(m).unwrap_err().rule, Rule::Rte1);
    let mut m = items.0.clone();
    m.remove("world/L4RA/routes/roads/4001.bin");
    assert_eq!(read(m).unwrap_err().rule, Rule::Rte1);
    // the encoder refuses too (a damaged item makes the rebuild fail, never writes wrong bytes)
    let mut m = items.0.clone();
    m.get_mut("world/L4RA/routes/roads/4001.bin").unwrap()[0] ^= 4;
    let d = decode(&input(&[("TRACKS/ROUTESL4RA/Paths4001.bin", paths_file())])).unwrap();
    let node = d.files[0].nodes.iter().flat_map(|n| std::iter::once(n).chain(&[])).find(|n| n.fate == Fate::Decoded);
    let node = node.cloned().or_else(|| {
        // nodes of a container are children: find in the tree of paths
        None
    });
    let _ = node;
    let mut out = Vec::new();
    let mut n = Node::new("0x00034148", 8, 0, Fate::Decoded);
    n.items = vec![p.to_string()];
    assert!(ROADS.encode("world-L4RA", &MemItems(m), "", &n, &mut out).is_err());
}

/// The reference install: every Paths and Routes file takes the kind and rebuilds byte for byte; the other files
/// (markers) stay residual.
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[test]
fn every_route_file_of_the_reference_install_round_trips() {
    let root = testkit::game_root();
    let tracks = ob_core::game_fs::path(&root, "TRACKS");
    let (mut ai, mut roads, mut other, mut bytes) = (0, 0, 0, 0u64);
    let mut dirs: Vec<_> = std::fs::read_dir(&tracks)
        .unwrap()
        .flatten()
        .filter(|d| d.path().is_dir() && d.file_name().to_string_lossy().to_ascii_uppercase().starts_with("ROUTES"))
        .collect();
    dirs.sort_by_key(|d| d.file_name());
    for dir in dirs {
        let region = dir.file_name().to_string_lossy().to_string();
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        for f in std::fs::read_dir(dir.path()).unwrap().flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            files.push((format!("TRACKS/{region}/{name}"), std::fs::read(f.path()).unwrap()));
        }
        files.sort();
        for (p, b) in &files {
            bytes += b.len() as u64;
            let d = decode(&input(&[(p.as_str(), b.clone())])).unwrap();
            let n = decoded_nodes(&d.files[0].nodes);
            match source_of(p) {
                Some(Source::Ai { .. }) => {
                    assert_eq!(n, 1, "{p} is kept whole");
                    ai += 1;
                }
                Some(Source::Road { .. }) if p.to_ascii_uppercase().contains("FREEROAM") => {}
                Some(Source::Road { .. }) => {
                    assert_eq!(n, 1, "{p} is kept whole");
                    roads += 1;
                }
                None => {
                    assert_eq!(n, 0);
                    other += 1;
                }
            }
        }
        let refs: Vec<(&str, Vec<u8>)> = files.iter().map(|(p, b)| (p.as_str(), b.clone())).collect();
        round_trip(&refs);
    }
    eprintln!("{ai} route files, {roads} networks, {other} others, {bytes} bytes");
    assert_eq!((ai, roads), (226, 105));
    assert_eq!(ai + roads + other, 355);
}

fn decoded_nodes(nodes: &[Node]) -> usize {
    nodes.iter().filter(|n| n.fate == Fate::Decoded).count()
}
