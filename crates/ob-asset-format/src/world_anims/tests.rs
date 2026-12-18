use super::*;
use crate::roads_text::testkit;

fn anims() -> Anims {
    let m: [f32; 16] = std::array::from_fn(|i| if i % 5 == 0 { 1.0 } else { -0.0 });
    let e = |hash, parent| EntityRec {
        hash,
        parent,
        solid: 0x2222_2222,
        tree: 0xB8A1_8038,
        animation: 9,
        u_0x28: hash % 2 * 7,
        rest: m,
    };
    let i = |id, range_flag| InstanceRec {
        id,
        tree: 0xB8A1_8038,
        u_0x08: id * 206,
        flags: 0x2028,
        speed: 0.15,
        delay: [0.5, 1.5],
        range: [2, 30],
        keys: [0x4444_4444, 0],
        range_flag,
        window: [0, 0, 0x1D, 0x14],
        hold: 1,
        transform: m,
        bbox_min: [-1.0, -2.0, -3.0],
        bbox_max: [1.0, 2.0, 3.0],
    };
    Anims { entities: vec![e(1, 0), e(2, 1)], instances: vec![i(0, 0), i(7, 3)] }
}

fn file(a: &Anims) -> Vec<u8> {
    let src = to_text(a);
    let mut f = Vec::new();
    for (id, k) in [(INSTANCE, 0), (ENTITY, 0), (ENTITY, 1), (INSTANCE, 1)] {
        let at = f.len() as u64;
        encode(&src, id, k, at, &mut f).unwrap();
    }
    f
}

#[test]
fn the_kind_graduates_a_track_file_and_keeps_an_odd_one_whole() {
    let a = anims();
    assert_eq!(parse_text(&to_text(&a)).unwrap(), a);
    assert_eq!(a.engine_instances().iter().map(|i| i.flags).collect::<Vec<_>>(), [0x2028, 0x2068]);
    let f = file(&a);
    let round = |f: Vec<u8>| testkit::kind_round(&WORLD_ANIMS, "world-L4RA", &[("TRACKS/L4RA.BUN", f)]);
    let (items, decoded) = round(f.clone());
    assert_eq!((decoded, items.0.keys().map(String::as_str).collect::<Vec<_>>()), (4, vec!["world/L4RA/anims.toml"]));
    // A byte without a field (the last chunk's last padding word): every record is kept.
    let mut odd = f.clone();
    *odd.last_mut().unwrap() = 1;
    let (items, decoded) = round(odd);
    assert_eq!((decoded, items.0.len()), (0, 0));
    // Only entities: the empty list is written and read.
    let only = Anims { instances: vec![], ..a };
    assert_eq!(parse_text(&to_text(&only)).unwrap(), only);
}

#[test]
fn damaged_text_is_refused() {
    let good = to_text(&anims());
    let bad = |from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        parse_text(&good.replacen(from, to, 1)).unwrap_err().rule
    };
    assert!(parse_text(&good.replacen("world-anims/1.0", "world-anims/2.0", 1)).is_err());
    assert_eq!(bad("hold = 1", "hold = 65536"), Rule::Conv6);
    assert_eq!(bad("hold = 1\n", ""), Rule::Conv5);
    assert_eq!(bad("hold = 1", "hold = 1\nbogus = 1"), Rule::Conv4);
    assert_eq!(bad("keys = [\"0x44444444\", ", "keys = ["), Rule::Conv6);
    assert_eq!(bad("window = [0, 0, ", "window = [0, "), Rule::Conv6);
    assert_eq!(bad("\"0xB8A18038\"", "\"0xB8A1803\""), Rule::Rte7);
    assert_eq!(bad("[[entity]]", "[[entty]]"), Rule::Conv4);
    assert_eq!(parse_text("schema = \"ob.world-anims/1.0\"\nentity = []\n").unwrap_err().rule, Rule::Conv5);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_reference_install_round_trips_every_chunk() {
    let Some(root) = testkit::install() else { return };
    let (mut entities, mut instances, mut files) = (0, 0, 0);
    for r in ["L4RA", "L4RB", "L4RC", "L4RD", "L4RF", "L4RG", "L4RH", "L4RR"] {
        let track = format!("TRACKS/{r}.BUN");
        let bytes = std::fs::read(root.join(&track)).unwrap();
        let want = ri::chunks_of(&bytes, &[ENTITY, INSTANCE]).len();
        let (items, decoded) = testkit::kind_round(&WORLD_ANIMS, &format!("world-{r}"), &[(&track, bytes)]);
        assert_eq!((decoded, items.0.len()), (want, usize::from(want > 0)), "{r}");
        for b in items.0.values() {
            let a = parse_text(std::str::from_utf8(b).unwrap()).unwrap();
            let ordered = |i: &InstanceRec| (0..3).all(|k| i.bbox_min[k] <= i.bbox_max[k]);
            assert!(a.instances.iter().all(ordered), "{r}: an instance's box");
            (entities, instances, files) = (entities + a.entities.len(), instances + a.instances.len(), files + 1);
        }
    }
    eprintln!("files {files}: entities {entities} instances {instances}");
    assert_eq!((files, entities, instances), (4, 159, 100));
}
