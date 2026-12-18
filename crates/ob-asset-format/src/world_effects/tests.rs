use super::*;
use crate::layer_ops::{entries, used};
use crate::roads_text::testkit;

fn source(full: f32) -> SourceRec {
    SourceRec {
        kind: HORIZON_TYPE,
        colour: [200.0, 100.0, 50.0],
        position: [1.0, -0.0, 3.0],
        full,
        u_0x30: 0.4,
        start: 100.0,
        u_0x44: [0.0, f32::from_bits(0x7FC0_1234), 0.0, 0.0],
        u_0x58: [0.0; 3],
    }
}

fn effect(name: &str) -> EffectRec {
    EffectRec {
        name: name.into(),
        texture: Word::named("SMOKE_A".into()),
        group: Word::named("XES_SMOKE".into()),
        bytes: [1, 2, 2, 15, 1, 0, 1, 2, 3, 0],
        pairs: [[0.0, 0.0], [0.0, 0.0], [20.0, 2.0], [1.5, 0.25], [3.0, 0.0]],
        spin_range: 360.0,
        cone: 12.5,
        inherit: [0.5, 0.0],
        marker_group: 4,
        offset: [0.0, 0.0, 1.0],
        extent: [1.0, 1.0, 0.0],
        range: 80.0,
        gravity: -0.5,
        drag: 0.1,
        max_pixels: 0.0,
        key_times: [0.0, 1.0, 2.0, 3.0],
        key_colours: std::array::from_fn(|i| i as f32),
        key_sizes: [1.0, 2.0, 3.0, 4.0],
        key_spins: [0.0; 4],
        colour: std::array::from_fn(|i| i as f32 * 0.5),
        size: [0.25; 16],
    }
}

fn emitter(name: &str, x: f32) -> EmitterRec {
    let mut transform = Mat4::IDENTITY.to_cols_array();
    transform[12] = x;
    EmitterRec {
        name: name.into(),
        description: bin_hash("XES_A"),
        state: 1,
        u_0x28: 0x0012_0000,
        switch: bin_hash("FREE_ROAM"),
        transform,
    }
}

fn packs() -> Vec<PackRec> {
    vec![
        PackRec { section: 101, emitters: vec![emitter("A_01", 1.0), emitter("A_02", 2.0)] },
        PackRec { section: 102, emitters: vec![] },
        PackRec { section: 203, emitters: vec![EmitterRec { switch: 0, state: 0, ..emitter("B_01", 3.0) }] },
    ]
}

fn files() -> (Vec<u8>, Vec<u8>) {
    let (mut track, mut stream) = (Vec::new(), Vec::new());
    ri::put_chunk(0x0003_4107, &[1, 2, 3, 4], &mut track);
    let at = track.len() as u64;
    encode_horizon(&horizon_text(&[source(600.0), source(700.0)]), HORIZON_SOURCES, 0, at, &mut track).unwrap();
    let at = track.len() as u64;
    encode_effects(&effects_text(&[effect("XES_A"), effect("XES_B")]), DESCRIPTION_CHUNK, 0, at, &mut track).unwrap();
    for k in 0..packs().len() {
        let at = stream.len() as u64;
        encode_emitters(&emitters_text(&packs()), PLACED_EMITTERS, k, at, &mut stream).unwrap();
    }
    (track, stream)
}

#[test]
fn the_kind_graduates_a_regions_files_and_keeps_odd_ones_whole() {
    assert_eq!(parse_emitters_text(&emitters_text(&packs())).unwrap(), packs());
    assert_eq!(parse_effects_text(&effects_text(&[effect("XES_A")])).unwrap(), [effect("XES_A")]);
    let (track, stream) = files();
    let round = |track: &[u8], stream: &[u8]| {
        let files = [("TRACKS/L4RA.BUN", track.to_vec()), ("TRACKS/STREAML4RA.BUN", stream.to_vec())];
        let (items, decoded) = testkit::kind_round(&WORLD_EFFECTS, "world-L4RA", &files);
        (items.0.into_keys().collect::<Vec<_>>(), decoded)
    };
    let all = ["effects", "emitters", "horizon"].map(|n| format!("world/L4RA/{n}.toml"));
    assert_eq!(round(&track, &stream), (all.to_vec(), 5));
    // A byte behind an emitter's name: no field holds it, so every pack stays in the original's bytes.
    let mut odd = stream.clone();
    *odd.last_mut().unwrap() = 1;
    assert_eq!(round(&track, &odd), (vec![all[0].clone(), all[2].clone()], 2));
    // A second horizon chunk: the engine would read both, the file holds one.
    let mut two = track.clone();
    let at = two.len() as u64;
    encode_horizon(&horizon_text(&[]), HORIZON_SOURCES, 0, at, &mut two).unwrap();
    assert_eq!(round(&two, &stream), (vec![all[0].clone(), all[1].clone()], 4));
    // What the game reads of the files is what it makes of the text.
    assert_eq!(original::parse_sources(&track), sources(&[source(600.0), source(700.0)]));
    let placed: Vec<Placed> = packs().iter().flat_map(PackRec::engine).collect();
    assert_eq!(file_emitters(&stream), placed);
    let read = format!("{:?}", file_descriptions(&track));
    assert_eq!(read, format!("{:?}", engine_effects(&[effect("XES_A"), effect("XES_B")])));
}

#[test]
fn damaged_text_is_refused() {
    let emitters = emitters_text(&packs());
    let bad = |good: &str, parse: &dyn Fn(&str) -> Option<Refusal>, from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        assert!(parse(good).is_none());
        parse(&good.replacen(from, to, 1)).unwrap().rule
    };
    let e = |from: &str, to: &str| bad(&emitters, &|s| parse_emitters_text(s).err(), from, to);
    assert_eq!(e("index = 1", "index = 2"), Rule::Conv6);
    assert_eq!(e("name = \"A_01\"", "name = \"A 01\""), Rule::Conv6);
    assert_eq!(e("name = \"A_01\"\n", ""), Rule::Conv5);
    assert_eq!(e("u_0x28", "u_0x29"), Rule::Conv4);
    assert_eq!(e("transform = [1.0, ", "transform = ["), Rule::Conv6);
    let effects = effects_text(&[effect("XES_A")]);
    let f = |from: &str, to: &str| bad(&effects, &|s| parse_effects_text(s).err(), from, to);
    assert_eq!(f("fps = 15", "fps = 256"), Rule::Conv6);
    assert_eq!(f("gravity = -0.5\n", ""), Rule::Conv5);
    assert_eq!(f("colour = [[0.0, 0.5, 1.0, 1.5], ", "colour = ["), Rule::Conv6);
    let horizon = horizon_text(&[source(600.0)]);
    let h = |from: &str, to: &str| bad(&horizon, &|s| parse_horizon_text(s).err(), from, to);
    assert_eq!(h("full_m = 600.0\n", ""), Rule::Conv5);
    assert_eq!(h("horizon/1.0", "fog/1.0"), parse_horizon_text("schema = \"ob.fog/1.0\"\n").unwrap_err().rule);
    assert_eq!(parse_horizon_text("schema = \"ob.horizon/1.0\"\n").unwrap_err().rule, Rule::Conv5);
}

fn rules(v: &[Refusal]) -> Vec<(Rule, &str)> {
    v.iter().map(|r| (r.rule, r.field.as_deref().unwrap_or_default())).collect()
}

#[test]
fn a_pack_changes_single_sources_and_emitters() {
    let mut fog = entries(&sources(&[source(600.0), source(700.0)]));
    let before = used(&fog);
    let src = "schema = \"ob.horizon/1.0\"\n[[source]]\nindex = 1\ncolour = [0.0, 0.0, 255.0]\n";
    assert!(merge::horizon(src, &mut fog).unwrap().is_empty());
    let now = used(&fog);
    assert_eq!((now[0], now[1]), (before[0], HorizonSource { colour: [0.0, 0.0, 255.0], ..before[1] }));
    // Hidden by one pack, shown and moved by the next: the places do not shift.
    let src = "schema = \"ob.horizon/1.0\"\n[[source]]\nindex = 0\ndisabled = true\n[[source]]\nop = \"add\"\n\
        colour = [1.0, 2.0, 3.0]\nposition = [0.0, 0.0, 0.0]\nstart_m = 1.0\nfull_m = 2.0\n[[source]]\nindex = 7\n\
        [[source]]\nindex = 1\nfull_m = nan\n[[source]]\nindex = 1\ntype = 5\n";
    let out = merge::horizon(src, &mut fog).unwrap();
    assert_eq!(rules(&out), [(Rule::Mrg1, "source[2]"), (Rule::Wld7, "source[3].full_m"), (Rule::Mrg3, "source[4].type")]);
    assert_eq!(used(&fog).len(), 2);
    let src = "schema = \"ob.horizon/1.0\"\n[[source]]\nindex = 0\ndisabled = false\nstart_m = 50.0\n";
    assert!(merge::horizon(src, &mut fog).unwrap().is_empty());
    assert_eq!((used(&fog).len(), used(&fog)[0].start), (3, 50.0));

    let placed: Vec<Placed> = packs().iter().flat_map(PackRec::engine).collect();
    let mut all = entries(&placed);
    let src = "schema = \"ob.emitters/1.0\"\n[[pack]]\nsection = 101\n[[pack.emitter]]\nindex = 1\nname = \"A_02\"\n\
        position = [7.0, 8.0, 9.0]\n[[pack.emitter]]\nindex = 0\nname = \"OTHER\"\n[[pack.emitter]]\nop = \"add\"\n\
        effect = \"XES_B\"\nposition = [1.0, 1.0, 1.0]\n[[pack.emitter]]\nop = \"add\"\nposition = [1.0, 1.0, 1.0]\n\
        [[pack]]\nsection = 203\nemitter = [{ index = 0, disabled = true }]\n[[pack]]\nemitter = []\n";
    let out = merge::emitters(src, &mut all).unwrap();
    let want = [(Rule::Wld11, "pack[0].emitter[1].name"), (Rule::Conv5, "pack[0].emitter[3].effect"), (Rule::Conv5, "pack[2].section")];
    assert_eq!(rules(&out), want);
    let now = used(&all);
    assert_eq!((now.len(), &now[0]), (3, &placed[0]));
    assert_eq!(now[1].transform.w_axis.to_array(), [7.0, 8.0, 9.0, 1.0]);
    assert_eq!((now[1].description, now[1].switch), (placed[1].description, placed[1].switch));
    assert_eq!((now[2].description, now[2].state, now[2].switch, now[2].section), (bin_hash("XES_B"), 1, 0, 101));
    // A file of another kind is not used at all.
    assert!(merge::emitters("schema = \"ob.horizon/1.0\"\npack = []\n", &mut all).is_err());
}

#[test]
fn a_pack_changes_an_effect_and_the_printed_files_say_what_is_there() {
    let below = engine_effects(&[effect("XES_A"), effect("XES_B")]);
    let mut all = below.clone();
    let src = "schema = \"ob.effects/1.0\"\n[[effect]]\nname = \"XES_B\"\nrate = [90.0, 0.0]\ntexture = \"SPARK\"\n\
        [[effect]]\nname = \"XES_A\"\ndisabled = true\n[[effect]]\nname = \"NONE\"\nfps = 1\n\
        [[effect]]\nop = \"replace\"\nname = \"XES_A\"\nfps = 1\n";
    let out = merge::effects(src, &mut all).unwrap();
    assert_eq!(out.iter().map(|r| r.rule).collect::<Vec<_>>(), [Rule::Mrg3, Rule::Mrg1, Rule::Conv5]);
    let want = Description { rate: [90.0, 0.0], texture: bin_hash("SPARK"), ..below[1].clone() };
    assert_eq!(format!("{all:?}"), format!("{:?}", [below[0].clone(), want]));

    let mut same = below.clone();
    assert!(merge::effects(&merge::effects_file(&below), &mut same).unwrap().is_empty());
    assert_eq!(format!("{same:?}"), format!("{below:?}"));
    let placed: Vec<Placed> = packs().iter().flat_map(PackRec::engine).collect();
    let mut same = entries(&placed);
    assert!(merge::emitters(&merge::emitters_file(&placed), &mut same).unwrap().is_empty());
    assert_eq!(used(&same), placed);
    let fog = sources(&[source(600.0), source(700.0)]);
    let mut same = entries(&fog);
    assert!(merge::horizon(&merge::horizon_file(&fog), &mut same).unwrap().is_empty());
    assert_eq!(used(&same), fog);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_reference_install_round_trips_every_region() {
    let Some(root) = testkit::install() else { return };
    let mut sum = [0; 4];
    for r in ["L4RA", "L4RB", "L4RC", "L4RD", "L4RF", "L4RG", "L4RH", "L4RR"] {
        let (track, stream) = (format!("TRACKS/{r}.BUN"), format!("TRACKS/STREAM{r}.BUN"));
        let read = |p: &str| std::fs::read(root.join(p)).unwrap();
        let (t, s) = (read(&track), read(&stream));
        let packs = ri::chunks_of(&s, &[PLACED_EMITTERS]).len();
        let (items, decoded) = testkit::kind_round(&WORLD_EFFECTS, &format!("world-{r}"), &[(&track, t), (&stream, s)]);
        assert_eq!((decoded, items.0.len()), (2 + packs, 2 + usize::from(packs > 0)), "{r}");
        let text = |f: &str| items.0.get(&format!("world/{r}/{f}")).map(|b| std::str::from_utf8(b).unwrap());
        sum[0] += parse_horizon_text(text("horizon.toml").unwrap()).unwrap().len();
        sum[1] += parse_effects_text(text("effects.toml").unwrap()).unwrap().len();
        let packs = text("emitters.toml").map(|s| parse_emitters_text(s).unwrap()).unwrap_or_default();
        sum[2] += packs.len();
        sum[3] += packs.iter().map(|p| p.emitters.len()).sum::<usize>();
    }
    assert_eq!(sum, [16, 62, 36, 148]);
}
