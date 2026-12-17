use super::*;
use crate::roads_text::testkit;

fn entry(n: u8) -> Entry {
    Entry {
        mover: 0x13,
        blend: n & 1,
        spline: 1,
        u_0x03: 1,
        eye_space: 3,
        look_space: 1,
        avoid: [0, n],
        frozen_frame: 0,
        shake: 2,
        u_0x0a: 0,
        start: 0.25 * f32::from(n),
        tangent: [1.0, f32::NAN],
        eye: [[6.5, -4.0, -0.0], [5.0, -2.5, 1.2]],
        look: [[0.0, 0.0, 0.8], [0.0, 1.5, 0.8]],
        fov: [45.0, 38.5],
        params: [[0.0, 1.0], [2.0, 3.0], [4.0, 5.0], [6.0, 7.0]],
        tail: *b"%%dd\0\0\0\x80\0\0\x7f\x80\0\0\0\x32\0\0\0\0\0\0\0\0",
    }
}

fn group(key: u32) -> Group {
    Group {
        key,
        tracks: vec![
            Track {
                u_0x00: 0x12FC08,
                u_0x04: 0,
                u_0x08: 7,
                duration: 3.0,
                u_0x11: 0,
                name: "Track 0".into(),
                name_tail: vec![0, 0, 0, 0, 0, 0],
                entries: vec![entry(0), entry(1)],
            },
            Track {
                u_0x00: 0,
                u_0x04: 0,
                u_0x08: 0,
                duration: 0.0,
                u_0x11: 9,
                name: "T".into(),
                name_tail: b"stale\0\0\0\0\0\0\0".to_vec(),
                entries: vec![],
            },
        ],
    }
}

fn chunk_file(id: u32, body: &[u8]) -> Vec<u8> {
    [id.to_le_bytes().to_vec(), (body.len() as u32).to_le_bytes().to_vec(), body.to_vec()].concat()
}

#[test]
fn a_chunk_round_trips_through_its_text_and_the_engine_reads_both_alike() {
    for id in [ROUTE_CAMERAS, GENERIC_CAMERAS, TYPED_CAMERAS] {
        let groups = vec![group(0x0001_00D1), group(5)];
        let body = encode(&groups);
        assert_eq!(encode(&parse(id, &body).unwrap()), body);
        let text = cameras_text(id, &groups);
        let (id2, back) = parse_text(&text).unwrap();
        assert_eq!((id2, encode(&back)), (id, body.clone()));
        assert_eq!(groups_of_text(&text).unwrap().len(), 2);
        assert_eq!(format!("{:?}", groups_of_text(&text).unwrap()), format!("{:?}", engine(id, &body)));
    }
    // An empty chunk.
    let text = cameras_text(GENERIC_CAMERAS, &[]);
    assert_eq!(parse_text(&text).unwrap().1.len(), 0);
}

#[test]
fn damaged_chunks_are_not_claimed_and_damaged_text_is_refused() {
    let id = GENERIC_CAMERAS;
    let body = encode(&[group(1)]);
    let unit = "global";
    let file = "GLOBAL/InGameRace.bun";
    assert!(claim(unit, file, "0x8003B201", id, &body).is_some());
    assert!(claim(unit, "GLOBAL/Other.bun", "0x8003B201", id, &body).is_none());
    assert!(claim(unit, file, "0x80000001/0x8003B201", id, &body).is_none());
    assert!(claim(unit, file, "0x8003B201", id, &body[..body.len() - 1]).is_none());
    let mut b = body.clone();
    b[0] = 0x11; // a child that is not a group
    assert!(claim(unit, file, "0x8003B201", id, &b).is_none());
    let mut b = body.clone();
    b[8 + 8 + 0x12..8 + 8 + 0x20].fill(b'A'); // a name without its NUL
    assert!(claim(unit, file, "0x8003B201", id, &b).is_none());
    let good = cameras_text(id, &[group(1)]);
    let bad = |from: &str, to: &str| parse_text(&good.replacen(from, to, 1)).unwrap_err().rule;
    assert_eq!(bad("kind = \"generic\"", "kind = \"other\""), Rule::Conv6);
    assert_eq!(bad("mover = 19", "mover = 300"), Rule::Conv6);
    assert_eq!(bad("mover = 19", "movr = 19"), Rule::Conv5);
    assert_eq!(bad("mover = 19", "mover = 19\nbogus = 1"), Rule::Conv4);
    assert_eq!(bad("name = \"Track 0\"", "name = \"Track 0123456789\""), Rule::Conv6);
}

#[test]
fn the_kind_graduates_the_chunk_and_keeps_a_broken_one_whole() {
    let body = encode(&[group(1), group(2)]);
    let (items, decoded) =
        testkit::kind_round(&CAMERA_TRACKS, "global", &[("GLOBAL/InGameRace.bun", chunk_file(GENERIC_CAMERAS, &body))]);
    assert_eq!(decoded, 1);
    assert_eq!(items.0.keys().collect::<Vec<_>>(), ["global/anim/InGameRace.bun.cameras.toml"]);
    let (items, decoded) =
        testkit::kind_round(&CAMERA_TRACKS, "world-L4RA", &[("TRACKS/L4RA.BUN", chunk_file(ROUTE_CAMERAS, &body))]);
    assert_eq!(
        (decoded, items.0.keys().collect::<Vec<_>>()),
        (1, vec![&"world/L4RA/anim/L4RA.BUN.cameras.toml".to_string()])
    );
    let mut broken = body.clone();
    broken[0] = 1;
    let (items, decoded) = testkit::kind_round(
        &CAMERA_TRACKS,
        "global",
        &[("GLOBAL/InGameRace.bun", chunk_file(GENERIC_CAMERAS, &broken))],
    );
    assert_eq!((decoded, items.0.len()), (0, 0));
}

#[test]
fn the_reference_install_round_trips_every_camera_chunk() {
    let Some(root) = testkit::install() else { return };
    let mut files: Vec<(String, String)> = Vec::new();
    for f in ["L4RA", "L4RD", "L4RG"] {
        files.push((format!("TRACKS/{f}.BUN"), format!("world-{f}")));
    }
    for f in ["InGameRace", "InGameDrag", "InGameDrift", "InGameFreeRoam", "InGameCommon"] {
        files.push((format!("GLOBAL/{f}.bun"), "global".into()));
    }
    let (mut chunks, mut groups, mut tracks, mut entries) = (0, 0, 0, 0);
    for (rel, unit) in &files {
        let Ok(bytes) = std::fs::read(root.join(rel)) else { continue };
        let (items, decoded) = testkit::kind_round(&CAMERA_TRACKS, unit, &[(rel.as_str(), bytes.clone())]);
        assert_eq!(decoded, 1, "{rel}");
        assert_eq!(items.0.len(), 1, "{rel}");
        for (id, body) in top_level(&bytes) {
            if kind_of(id).is_some() {
                chunks += 1;
                let g = parse(id, body).unwrap();
                assert_eq!(encode(&g), body, "{rel}");
                groups += g.len();
                tracks += g.iter().map(|g| g.tracks.len()).sum::<usize>();
                entries += g.iter().flat_map(|g| &g.tracks).map(|t| t.entries.len()).sum::<usize>();
            }
        }
    }
    eprintln!("camera chunks {chunks} groups {groups} tracks {tracks} entries {entries}");
    assert_eq!(chunks, 8);
}

#[test]
fn the_documented_example_reads_and_writes_back_the_same_chunk() {
    let src = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/modding/asset-format/examples/animation/InGameFreeRoam.bun.cameras.toml"
    ))
    .unwrap();
    let (id, groups) = parse_text(&src).unwrap();
    assert_eq!(id, GENERIC_CAMERAS);
    let body = encode(&groups);
    assert_eq!(encode(&parse(id, &body).unwrap()), body);
    assert!(!groups_of_text(&src).unwrap().is_empty());
}
