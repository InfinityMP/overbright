use super::*;
use crate::roads_text::testkit;

fn light(n: u8) -> LightRec {
    LightRec {
        u_0x00: bin_hash("EL_Lamp"),
        kind: 2,
        sub: 2,
        u_0x06: 2,
        on: 1,
        u_0x08: 0,
        colour: [255, 200, n],
        u_0x0f: 255,
        position: [1.5, -2.0, f32::from(n)],
        outer: 12.0,
        direction: [0.0, 0.0, -1.0],
        intensity: 1.0,
        inner: 3.0,
        cone: 0.0,
        u_0x38: DEFAULT_U_0X38,
        u_0x3c: 7,
        name: "EL_Lamp".into(),
        u_0x5c: 0,
    }
}

fn pack(section: u32) -> PackRec {
    PackRec {
        section,
        u_tree_0x06: 3,
        u_tree_0x0a: 2,
        nodes: vec![
            NodeRec { centre: [0.0; 3], u_0x0c: 5, half: [10.0; 3], children: true, indices: vec![1] },
            NodeRec { centre: [1.0; 3], u_0x0c: 0, half: [5.0; 3], children: false, indices: vec![0, 1] },
        ],
        lights: vec![light(1), light(2)],
    }
}

fn flare_pack(section: u32) -> FlarePackRec {
    FlarePackRec {
        section,
        box_min: [-1.0; 3],
        box_max: [1.0; 3],
        flares: vec![
            FlareRec { name: 0x1234_5678, position: [1.0, 2.0, 3.0], ground: f32::from_bits(DEFAULT_GROUND), direction: [0.0, 0.0, 1.0], kind: 4, flags: 2, u_0x2e: 0x0104 },
            FlareRec { name: 5, position: [0.0; 3], ground: 3.5, direction: [1.0, 0.0, 0.0], kind: 0, flags: 0, u_0x2e: 0 },
        ],
    }
}

fn fog(tree_bytes: bool) -> Vec<FogMap> {
    vec![
        FogMap {
            name: 0x3B05_5833,
            min: [-1.0, -2.0],
            max: [3.0, 4.0],
            types: vec![1, 0],
            rows: vec![vec![0xFFFF_FFFD, 1.5f32.to_bits()], vec![8, f32::NAN.to_bits()]],
            tree: Some(vec![[1, 2, 3, 4], [0, 1, 0, 0]]),
            tree_bytes,
        },
        FogMap { name: 9, min: [0.0; 2], max: [1.0; 2], types: vec![0], rows: vec![vec![1.0f32.to_bits()]], tree: None, tree_bytes: false },
    ]
}

#[test]
fn fog_round_trips_through_text_and_chunks() {
    for tb in [false, true] {
        let maps = fog(tb);
        let body = encode_fog(&maps);
        assert_eq!(parse_fog(&body).unwrap(), maps);
        let src = fog_text(&maps);
        assert_eq!(parse_fog_text(&src).unwrap(), maps);
        assert_eq!(encode_fog(&parse_fog_text(&src).unwrap()), body);
        let e = engine_maps(&maps);
        assert_eq!(e[&9].sample(Vec2::ZERO), &[1.0]);
    }
}

#[test]
fn lights_round_trip_at_any_alignment() {
    for at in [0u64, 8, 24, 40] {
        let p = pack(121);
        let mut o = Vec::new();
        encode_pack(&p, at, &mut o);
        assert_eq!(parse_pack(at, &o[8..]).unwrap(), p);
        // The engine's parser reads the chunk the same as the text's pack.
        let eng = LightPack::parse(Chunk { id: LIGHT_PACK, body: &o[8..], offset: at as usize + 8 });
        assert_eq!(format!("{eng:?}"), format!("{:?}", engine_pack(&p)));
        let src = lights_text(&[p.clone()]);
        assert_eq!(parse_lights_text(&src).unwrap(), vec![p]);
    }
    let mut o = Vec::new();
    encode_pack(&pack(1), 0, &mut o);
    // The fill must be the original's.
    let mut bad = o[8..].to_vec();
    bad[8 + 32 + 8] = 0;
    assert!(parse_pack(0, &bad).is_none());
}

#[test]
fn flares_round_trip_at_any_alignment() {
    for at in [0u64, 8, 32] {
        let p = flare_pack(9);
        let mut o = Vec::new();
        encode_flare_pack(&p, at, &mut o);
        assert_eq!(parse_flare_pack(at, &o[8..]).unwrap(), p);
        let eng = FlarePack::parse(Chunk { id: FLARE_PACK, body: &o[8..], offset: at as usize + 8 }).unwrap();
        assert_eq!(format!("{eng:?}"), format!("{:?}", engine_flare_pack(&p)));
        let src = flares_text(&[p.clone()]);
        assert_eq!(parse_flares_text(&src).unwrap(), vec![p]);
    }
}

#[test]
fn damaged_text_is_refused() {
    let good = lights_text(&[pack(1)]);
    let bad = |from: &str, to: &str| parse_lights_text(&good.replacen(from, to, 1)).unwrap_err().rule;
    assert_eq!(bad("kind = 2", "kind = 300"), Rule::Conv6);
    assert_eq!(bad("kind = 2", "knd = 2"), Rule::Conv5);
    assert_eq!(bad("kind = 2", "kind = 2\nbogus = 1"), Rule::Conv4);
    assert_eq!(bad("children = [1]", "children = [1]\nlights = []"), Rule::Conv6);
    let f = fog_text(&fog(false));
    assert!(parse_fog_text(&f.replacen("types = [1, 0]", "types = [1]", 1)).is_err());
    assert!(parse_fog_text(&f.replacen("schema = \"ob.fog/1.0\"", "schema = \"ob.fog/2.0\"", 1)).is_err());
}

#[test]
fn the_kind_graduates_a_stream_file_and_keeps_an_odd_one_whole() {
    let mut stream = Vec::new();
    for s in [1, 2, 3] {
        // Packs one after the other; the second starts misaligned by the first's size.
        let at = stream.len() as u64;
        encode_pack(&pack(s), at, &mut stream);
        let at = stream.len() as u64;
        encode_flare_pack(&flare_pack(s), at, &mut stream);
    }
    let (items, decoded) = testkit::kind_round(&LIGHTING, "world-L4RA", &[("TRACKS/STREAML4RA.BUN", stream.clone())]);
    assert_eq!(decoded, 6, "every pack is decoded, the repeats of an id too");
    assert_eq!(items.0.keys().collect::<Vec<_>>(), ["world/L4RA/flares.toml", "world/L4RA/lights.toml"]);
    // One damaged light pack: no light item at all, the flares still go.
    let mut broken = stream.clone();
    broken[8 + 8 + 4] = 9; // header word that must be zero
    let (items, decoded) = testkit::kind_round(&LIGHTING, "world-L4RA", &[("TRACKS/STREAML4RA.BUN", broken)]);
    assert_eq!(items.0.keys().collect::<Vec<_>>(), ["world/L4RA/flares.toml"]);
    assert_eq!(decoded, 3);
    // The track file's fog.
    let mut track = Vec::new();
    chunk_bytes(PARAMETER_MAPS, &encode_fog(&fog(true)), &mut track);
    let (items, decoded) = testkit::kind_round(&LIGHTING, "world-L4RA", &[("TRACKS/L4RA.BUN", track)]);
    assert_eq!((decoded, items.0.keys().collect::<Vec<_>>()), (1, vec![&"world/L4RA/fog.toml".to_string()]));
}

#[test]
fn the_reference_install_round_trips_every_chunk() {
    let Some(root) = testkit::install() else { return };
    let (mut maps, mut packs, mut lights, mut flare_packs, mut flares) = (0, 0, 0, 0, 0);
    for r in ["L4RA", "L4RB", "L4RC", "L4RD", "L4RF", "L4RG", "L4RH", "L4RR"] {
        let unit = format!("world-{r}");
        let track = std::fs::read(root.join(format!("TRACKS/{r}.BUN"))).unwrap();
        let (items, decoded) = testkit::kind_round(&LIGHTING, &unit, &[(&format!("TRACKS/{r}.BUN"), track.clone())]);
        assert_eq!((decoded, items.0.len()), (1, 1), "{r} fog");
        maps += parse_fog(containers(&track, PARAMETER_MAPS)[0].1).unwrap().len();
        let stream = std::fs::read(root.join(format!("TRACKS/STREAM{r}.BUN"))).unwrap();
        let (items, decoded) = testkit::kind_round(&LIGHTING, &unit, &[(&format!("TRACKS/STREAM{r}.BUN"), stream.clone())]);
        let packs_n = containers(&stream, LIGHT_PACK).len() + containers(&stream, FLARE_PACK).len();
        assert_eq!(decoded, packs_n, "{r}: every pack is decoded");
        let want = if containers(&stream, FLARE_PACK).is_empty() { 1 } else { 2 };
        assert_eq!(items.0.len(), want, "{r} stream");
        for (a, b) in containers(&stream, LIGHT_PACK) {
            let p = parse_pack(a, b).unwrap();
            packs += 1;
            lights += p.lights.len();
        }
        for (a, b) in containers(&stream, FLARE_PACK) {
            flare_packs += 1;
            flares += parse_flare_pack(a, b).unwrap().flares.len();
        }
    }
    eprintln!("maps {maps} light packs {packs} lights {lights} flare packs {flare_packs} flares {flares}");
}
