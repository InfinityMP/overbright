use super::*;
use crate::graduate::MemItems;
use crate::residual::Claim;
use crate::roads_text::testkit;

fn rec(name: &str, track: u16, slot: u32) -> Marker {
    Marker {
        name: crate::names::name_hash(name),
        track,
        slot,
        position: [-1190.25, f32::NAN, -0.0],
        heading_bam16: 16384,
        u_0x22: 13105,
        u_0x28: *b"14_\0\0\0\0\0",
    }
}

fn chunk_file(body: &[u8]) -> Vec<u8> {
    [ID.to_le_bytes().to_vec(), (body.len() as u32).to_le_bytes().to_vec(), body.to_vec()].concat()
}

#[test]
fn markers_round_trip_through_their_text() {
    let list = vec![rec("ForwardStartingPosition", 4001, 3), rec("ForwardFinishLine", 4001, 0)];
    let body = encode(&list);
    assert_eq!(encode(&parse(&body).unwrap()), body);
    let text = markers_text("L4RA", "All", &parse(&body).unwrap());
    assert!(text.contains("\"ForwardStartingPosition\""));
    assert_eq!(encode(&parse_text(&text, "L4RA", "All").unwrap()), body);
    // An empty file (FreeRoam of most regions).
    let empty = encode(&[]);
    let text = markers_text("L4RB", "FreeRoam", &parse(&empty).unwrap());
    assert_eq!(encode(&parse_text(&text, "L4RB", "FreeRoam").unwrap()), empty);
}

#[test]
fn damaged_markers_are_refused_or_kept() {
    let body = encode(&[rec("ForwardStartLine", 4001, 0)]);
    let rule = |b: &[u8]| parse(b).unwrap_err().rule;
    assert_eq!(rule(&body[..body.len() - 1]), Rule::Rte3);
    assert_eq!(rule(&[0x11; 4]), Rule::Rte3);
    for (at, v) in [(0usize, 0x10u8), (8, 0x12), (8 + 4, 0), (8 + 0x1C, 1), (8 + 0x26, 1)] {
        let mut b = body.clone();
        b[at] = if at == 0 { v } else { b[at].wrapping_add(1) | (v & 0) };
        // Fill byte 0 and the four constants.
        assert_eq!(rule(&b), Rule::Rte3, "{at}");
    }
    // The claim leaves a damaged file alone.
    let mut b = body.clone();
    b[8 + 4] = 12;
    assert!(claim("TRACKS/ROUTESL4RA/TrackPosMarkersAll.bin", "0x00034146", ID, &b).is_none());
    assert!(claim("TRACKS/ROUTESL4RA/TrackPosMarkersAll.bin", "0x00034146", ID, &body).is_some());
    assert!(claim("TRACKS/ROUTESL4RA/TrackPosMarkersOther.bin", "0x00034146", ID, &body).is_none());
    // Damaged text.
    let good = markers_text("L4RA", "All", &parse(&body).unwrap());
    let bad = |from: &str, to: &str| parse_text(&good.replacen(from, to, 1), "L4RA", "All").unwrap_err().rule;
    assert_eq!(bad("name = \"All\"", "name = \"FreeRoam\""), Rule::Rte14);
    assert_eq!(bad("track = 4001", "track = 70000"), Rule::Conv6);
    assert_eq!(bad("track = 4001", "trak = 4001"), Rule::Conv5);
    assert_eq!(bad("track = 4001", "track = 4001\nbogus = 1"), Rule::Conv4);
    assert_eq!(bad("u_0x28 = \"hex:", "u_0x28 = \"hex:00"), Rule::Conv6);
    assert_eq!(bad("\"ForwardStartLine\"", "\"0xzz\""), Rule::Rte7);
}

#[test]
fn the_reference_install_round_trips_in_every_region() {
    let Some(root) = testkit::install() else { return };
    let (mut files, mut records) = (0, 0);
    for (region, dir) in testkit::regions(&root) {
        for name in ["All", "FreeRoam"] {
            let orig = format!("TRACKS/ROUTES{region}/TrackPosMarkers{name}.bin");
            let bytes = std::fs::read(dir.join(format!("TrackPosMarkers{name}.bin"))).unwrap();
            let cell = std::cell::RefCell::new(std::collections::BTreeMap::new());
            let (nodes, back) = testkit::round_trip(
                &orig,
                &bytes,
                &mut |c| match claim(&orig, c.path, c.id, c.body) {
                    Some((p, b)) => {
                        cell.borrow_mut().insert(p.clone(), b);
                        Claim::Decode {
                            count: 1,
                            items: vec![p],
                            proof: crate::residual::Proof::Bytes,
                            patches: vec![],
                        }
                    }
                    None => Claim::Default,
                },
                &|n, out| encode_chunk(&MemItems(cell.borrow().clone()), &n.items, out),
            );
            assert!(back == bytes, "{orig}");
            assert_eq!(nodes.len(), 1);
            records += parse(&bytes[8..]).unwrap().len();
            files += 1;
        }
    }
    assert_eq!((files, records), (16, 2114));
}

#[test]
fn the_kind_graduates_a_markers_file_and_keeps_a_broken_one_whole() {
    let body = encode(&[rec("ForwardStartingPosition", 4001, 3), rec("ForwardFinishLine", 4001, 0)]);
    let (items, decoded) = testkit::kind_round(
        &TRACK_MARKERS,
        "world-L4RA",
        &[("TRACKS/ROUTESL4RA/TrackPosMarkersAll.bin", chunk_file(&body))],
    );
    assert_eq!(decoded, 1);
    assert_eq!(items.0.keys().collect::<Vec<_>>(), ["world/L4RA/routes/markers/All.toml"]);
    let mut broken = body.clone();
    broken[8] = 0x77;
    let (items, decoded) = testkit::kind_round(
        &TRACK_MARKERS,
        "world-L4RA",
        &[("TRACKS/ROUTESL4RA/TrackPosMarkersAll.bin", chunk_file(&broken))],
    );
    assert_eq!((decoded, items.0.len()), (0, 0));
}
