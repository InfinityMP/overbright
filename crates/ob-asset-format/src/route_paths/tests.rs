use super::*;
use crate::graduate::MemItems;
use crate::residual::{Claim, Node};
use crate::roads_text::testkit;

fn trigger(kind: u32, n: usize) -> Vec<u8> {
    let t = Trigger {
        kind,
        position: [1.5, -2.25],
        direction: [0.0, 1.0],
        z_m: -0.0,
        u_0x18: 2,
        u_0x1c: 0,
        box_min: [f32::NAN, 1.0],
        box_max: [3.0, 4.0],
        tail: if kind == 16 {
            Tail::Traffic { rows: [0, 1, 2], caps_zone: 7 }
        } else {
            Tail::Named { name: crate::names::name_hash("EV_01"), gps: [-5, 6, 7] }
        },
        polygon: (0..n).map(|i| [i as f32, 0.5]).collect(),
    };
    encode_triggers(&[t])
}

fn barrier(groups: usize) -> Vec<u8> {
    encode_barriers(&[Barrier {
        ends: [[1.0, 2.0], [3.0, 4.0]],
        closed: 0,
        held: 0,
        u_0x13: 9,
        groups: (0..groups).map(|i| crate::names::name_hash(&format!("BARRIERS_{}", 4001 + i))).collect(),
    }])
}

fn text_round(p: &Paths) -> Paths {
    parse_paths(&paths_text("L4RA", p), "L4RA").unwrap()
}

#[test]
fn records_round_trip_through_their_text() {
    let mut body = trigger(3, 4);
    body.extend(trigger(16, 0));
    body.extend(trigger(19, 255));
    let p = Paths { triggers: Some(parse_triggers(&body).unwrap()), ..Paths::default() };
    assert_eq!(body_of(&text_round(&p), ID_TRIGGERS).unwrap(), body);
    let mut b = barrier(0);
    for g in 1..=4 {
        b.extend(barrier(g));
    }
    let p = Paths { barriers: Some(parse_barriers(&b).unwrap()), ..Paths::default() };
    assert_eq!(body_of(&text_round(&p), ID_BARRIERS).unwrap(), b);
    let list = vec![
        Checkpoints { track: 4001, loops: 1, u_0x04: 1, width_m: 50, u_0x06: 3, points: vec![[1.0, 2.0]; 33] },
        Checkpoints { track: 4002, loops: 0, u_0x04: 0, width_m: 0, u_0x06: 0, points: vec![] },
    ];
    let body = encode_checkpoints(&list);
    let p = Paths { checkpoints: Some(parse_checkpoints(&body).unwrap()), ..Paths::default() };
    assert_eq!(body_of(&text_round(&p), ID_CHECKPOINTS).unwrap(), body);
}

#[test]
fn names_are_written_as_names_and_unknown_hashes_as_hashes() {
    let mut b = barrier(2);
    b.extend(encode_barriers(&[Barrier {
        ends: [[0.0; 2]; 2],
        closed: 0,
        held: 1,
        u_0x13: 0,
        groups: vec![0x1234_5678],
    }]));
    let p = Paths { barriers: Some(parse_barriers(&b).unwrap()), ..Paths::default() };
    let t = paths_text("L4RA", &p);
    assert!(t.contains("\"BARRIERS_4001\"") && t.contains("\"0x12345678\""), "{t}");
}

fn refused(f: impl FnOnce() -> Result<(), Refusal>, rule: Rule) {
    assert_eq!(f().unwrap_err().rule, rule);
}

#[test]
fn damaged_chunks_are_refused() {
    let good = trigger(3, 2);
    // A size that does not fit the point count; a cut-off record; a kind above 20; kinds out of order.
    let mut b = good.clone();
    b[0x42] += 8;
    refused(|| parse_triggers(&b).map(drop), Rule::Rte4);
    refused(|| parse_triggers(&good[..good.len() - 3]).map(drop), Rule::Rte4);
    let mut b = good.clone();
    b[0] = 21;
    refused(|| parse_triggers(&b).map(drop), Rule::Rte4);
    let mut b = trigger(5, 0);
    b.extend(trigger(3, 0));
    refused(|| parse_triggers(&b).map(drop), Rule::Rte4);
    // Barriers: not whole records, more than 4 groups, a used byte in an unused slot.
    let g = barrier(2);
    refused(|| parse_barriers(&g[..g.len() - 1]).map(drop), Rule::Rte3);
    let mut b = g.clone();
    b[0x11] = 5;
    refused(|| parse_barriers(&b).map(drop), Rule::Rte6);
    let mut b = g.clone();
    b[0x14 + 8] = 1;
    refused(|| parse_barriers(&b).map(drop), Rule::Rte3);
    // Checkpoints: a size that is no multiple, a count of 34, a track twice.
    let c = encode_checkpoints(&[Checkpoints { track: 1, loops: 0, u_0x04: 0, width_m: 0, u_0x06: 0, points: vec![] }]);
    refused(|| parse_checkpoints(&c[..0x100]).map(drop), Rule::Rte6);
    let mut b = c.clone();
    b[2] = 34;
    refused(|| parse_checkpoints(&b).map(drop), Rule::Rte6);
    let b = [c.clone(), c].concat();
    refused(|| parse_checkpoints(&b).map(drop), Rule::Rte6);
}

#[test]
fn damaged_text_is_refused() {
    let p = Paths { triggers: Some(parse_triggers(&trigger(16, 0)).unwrap()), ..Paths::default() };
    let good = paths_text("L4RA", &p);
    let bad = |from: &str, to: &str| parse_paths(&good.replacen(from, to, 1), "L4RA").unwrap_err().rule;
    assert_eq!(bad("kind = 16", "kind = 21"), Rule::Conv6);
    assert_eq!(bad("kind = 16", "kind = 4"), Rule::Rte5);
    assert_eq!(bad("caps_zone = 7", "caps_zone = 7, name = \"X\""), Rule::Conv4);
    assert_eq!(bad("region = \"L4RA\"", "region = \"L4RB\""), Rule::Rte14);
    assert_eq!(bad("ob.route-paths/1.0", "ob.route-paths/2.0"), Rule::Ver2);
    assert_eq!(bad("ob.route-paths/1.0", "ob.nothing/1.0"), Rule::Conv3);
    assert_eq!(bad("position = ", "positon = "), Rule::Conv5);
    assert_eq!(bad("[[trigger]]", "[[trigger]\n"), Rule::Conv2);
    // Names and hashes.
    let q = Paths { barriers: Some(parse_barriers(&barrier(1)).unwrap()), ..Paths::default() };
    let good = paths_text("L4RA", &q);
    let bad = |to: &str| parse_paths(&good.replacen("\"BARRIERS_4001\"", to, 1), "L4RA").unwrap_err().rule;
    assert_eq!(bad("\"0xabcd\""), Rule::Rte7);
    assert_eq!(bad("\"has space \""), Rule::Rte7);
    assert_eq!(bad("\"A\", \"B\", \"C\", \"D\", \"E\""), Rule::Rte6);
    // Unsorted kinds in the text.
    let mut t = trigger(5, 0);
    t.extend(trigger(3, 0));
    let mut v = parse_triggers(&trigger(5, 0)).unwrap();
    v.extend(parse_triggers(&trigger(3, 0)).unwrap());
    let src = paths_text("L4RA", &Paths { triggers: Some(v), ..Paths::default() });
    assert_eq!(parse_paths(&src, "L4RA").unwrap_err().rule, Rule::Rte4);
    // Two lists of one track.
    let c = Checkpoints { track: 1, loops: 0, u_0x04: 0, width_m: 0, u_0x06: 0, points: vec![] };
    let src = paths_text("L4RA", &Paths { checkpoints: Some(vec![c.clone(), c]), ..Paths::default() });
    assert_eq!(parse_paths(&src, "L4RA").unwrap_err().rule, Rule::Rte6);
}

fn file(chunks: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let inner: Vec<u8> = chunks
        .iter()
        .flat_map(|(id, b)| [id.to_le_bytes().to_vec(), (b.len() as u32).to_le_bytes().to_vec(), b.clone()].concat())
        .collect();
    [0x8003_4147u32.to_le_bytes().to_vec(), (inner.len() as u32).to_le_bytes().to_vec(), inner].concat()
}

/// Scaffolds and rebuilds every file of a region by the plan; returns whether each rebuilt exactly.
fn rebuild_region(region: &str, files: &[(String, Vec<u8>)]) -> (Plan, Vec<(String, Vec<Node>)>) {
    let refs: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), &b[..])).collect();
    let plan = Plan::new(region, &refs);
    let items = MemItems(plan.items().into_iter().collect());
    let mut nodes = Vec::new();
    for (name, bytes) in files {
        let (n, back) = testkit::round_trip(
            name,
            bytes,
            &mut |c| match plan.claim(name, c.path, c.id, c.body) {
                Some(cl) => Claim::Decode { count: 1, items: vec![cl.item], proof: cl.proof, patches: vec![] },
                None => Claim::Default,
            },
            &|node, out| encode_chunk(&items, &node.items, region, testkit::chunk_id(&node.path), out),
        );
        assert!(back == *bytes, "{name} does not rebuild exactly");
        nodes.push((name.clone(), n));
    }
    (plan, nodes)
}

#[test]
fn a_region_of_equal_files_makes_one_paths_file_and_rebuilds() {
    let (t, b) = (trigger(3, 2), barrier(2));
    let ck = |extra: u8| {
        let mut c = encode_checkpoints(&[Checkpoints {
            track: 4001,
            loops: 1,
            u_0x04: 0,
            width_m: 30,
            u_0x06: 0,
            points: vec![[1.0, 2.0]; 3],
        }]);
        c[0x100] = extra; // the unread rest differs from file to file
        c
    };
    let files = vec![
        (
            "TRACKS/ROUTESL4RA/Paths4001.bin".to_string(),
            file(&[(0x3414C, ck(1)), (ID_TRIGGERS, t.clone()), (ID_BARRIERS, b.clone())]),
        ),
        (
            "TRACKS/ROUTESL4RA/Paths4002.bin".to_string(),
            file(&[(0x3414C, ck(2)), (ID_TRIGGERS, t.clone()), (ID_BARRIERS, b.clone())]),
        ),
        ("TRACKS/ROUTESL4RA/PathsFreeRoam.bin".to_string(), file(&[(ID_TRIGGERS, t), (ID_BARRIERS, b)])),
    ];
    let (plan, nodes) = rebuild_region("L4RA", &files);
    assert_eq!(plan.items().len(), 1);
    assert_eq!(plan.items()[0].0, "world/L4RA/routes/paths.toml");
    for (_, n) in &nodes {
        assert!(n.iter().all(|n| n.items.iter().all(|i| i == "world/L4RA/routes/paths.toml")));
    }
    // The checkpoint node of each track file keeps its own chunk as the shadow.
    let shadows = nodes[1].1.iter().filter(|n| n.proof == Some(Proof::Values)).count();
    assert_eq!(shadows, 1);
}

#[test]
fn a_file_whose_tables_differ_gets_its_own_item() {
    let b = barrier(1);
    let files = vec![
        (
            "TRACKS/ROUTESL4RA/Paths4001.bin".to_string(),
            file(&[(ID_TRIGGERS, trigger(3, 0)), (ID_BARRIERS, b.clone())]),
        ),
        ("TRACKS/ROUTESL4RA/Paths4002.bin".to_string(), file(&[(ID_TRIGGERS, trigger(4, 0)), (ID_BARRIERS, b)])),
    ];
    let (plan, nodes) = rebuild_region("L4RA", &files);
    let paths: Vec<String> = plan.items().into_iter().map(|i| i.0).collect();
    assert_eq!(paths, ["world/L4RA/routes/paths.toml", "world/L4RA/routes/roads/4002.paths.toml"]);
    assert!(nodes[1].1.iter().all(|n| n.items.iter().all(|i| i.ends_with("4002.paths.toml"))));
}

#[test]
fn a_damaged_chunk_is_kept_not_claimed() {
    let mut t = trigger(3, 1);
    t[0x42] = 1; // size no longer fits
    let files =
        vec![("TRACKS/ROUTESL4RA/Paths4001.bin".to_string(), file(&[(ID_TRIGGERS, t), (ID_BARRIERS, barrier(1))]))];
    let (plan, nodes) = rebuild_region("L4RA", &files);
    assert!(plan.items().iter().all(|i| String::from_utf8_lossy(&i.1).contains("[[barrier]]")));
    assert_eq!(nodes[0].1.iter().filter(|n| n.fate == crate::residual::Fate::Kept).count(), 1);
}

#[test]
fn the_reference_install_round_trips_in_every_region() {
    let Some(root) = testkit::install() else { return };
    let mut total = 0;
    for (region, dir) in testkit::regions(&root) {
        let mut files: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| {
                let n = e.unwrap().file_name().to_string_lossy().into_owned();
                n.starts_with("Paths")
                    .then(|| (format!("TRACKS/ROUTES{region}/{n}"), std::fs::read(dir.join(&n)).unwrap()))
            })
            .collect();
        files.sort();
        let (plan, nodes) = rebuild_region(&region, &files);
        // One shared file, no own files, every table claimed in every file.
        assert_eq!(plan.items().len(), 1, "{region}");
        for (name, n) in &nodes {
            let claimed = n.iter().filter(|n| n.fate == crate::residual::Fate::Decoded).count();
            let want = if name.ends_with("FreeRoam.bin") {
                2
            } else if region == "L4RH" || region == "L4RR" {
                2
            } else {
                3
            };
            assert_eq!(claimed, want, "{name}");
        }
        total += files.len();
    }
    assert_eq!(total, 113, "the reference install has 113 Paths files");
}

#[test]
fn the_kind_graduates_a_region_and_its_model_matches_the_original() {
    let (t, b) = (trigger(3, 2), barrier(2));
    let files = vec![
        ("TRACKS/ROUTESL4RA/Paths4001.bin", file(&[(ID_TRIGGERS, t.clone()), (ID_BARRIERS, b.clone())])),
        ("TRACKS/ROUTESL4RA/PathsFreeRoam.bin", file(&[(ID_TRIGGERS, t), (ID_BARRIERS, b)])),
    ];
    let (items, decoded) = testkit::kind_round(&ROUTE_PATHS, "world-L4RA", &files);
    assert_eq!(decoded, 4);
    assert_eq!(items.0.keys().collect::<Vec<_>>(), ["world/L4RA/routes/paths.toml"]);
}

#[test]
fn a_table_that_is_present_but_empty_still_passes_eq1() {
    // `PathsFreeRoam.bin` of L4RH holds triggers and an empty barriers chunk (the open file has no text for it).
    let files =
        vec![("TRACKS/ROUTESL4RH/PathsFreeRoam.bin", file(&[(ID_TRIGGERS, trigger(3, 2)), (ID_BARRIERS, vec![])]))];
    let (_, decoded) = testkit::kind_round(&ROUTE_PATHS, "world-L4RH", &files);
    assert_eq!(decoded, 2);
}
