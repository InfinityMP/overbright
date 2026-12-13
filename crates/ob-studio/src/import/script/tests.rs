use std::path::PathBuf;

use ob_asset_format::records as rec;

use super::*;
use crate::import::importable;

/// Car type records of our own: a name, a mass and an idle rpm.
fn records() -> Vec<Vec<u8>> {
    ["PEUGOT", "TAXI"]
        .iter()
        .map(|n| {
            let mut r = vec![0u8; rec::CAR_SIZE];
            r[..n.len()].copy_from_slice(n.as_bytes());
            rec::write(rec::field(rec::CAR, "mass").unwrap(), &mut r, 1.2);
            rec::write(rec::field(rec::CAR, "engine.idle_rpm").unwrap(), &mut r, 800.0);
            r
        })
        .collect()
}

fn scratch(tag: &str, script: &str) -> (ob_testkit::Scratch, PathBuf, PathBuf) {
    let s = ob_testkit::Scratch::new(tag);
    let m = s.path().join("mod");
    std::fs::create_dir_all(&m).unwrap();
    let f = s.path().join("mine.end");
    std::fs::write(&f, script).unwrap();
    (s, m, f)
}

fn texts(v: &[Verdict]) -> String {
    v.iter().map(|x| format!("{:?}: {}", x.level, x.text)).collect::<Vec<_>>().join("\n")
}

const SCRIPT: &str = "[VERSN2]\n// my pack\nversion 2.11 binarius\n\
update_collection GLOBAL\\GLOBALB.LZC CarTypeInfos PEUGOT Engine ENGINE IdleRPM 900\n\
increase_collection GLOBAL\\GLOBALB.BUN CarTypeInfos TAXI Body BODY Mass 0.25\n\
update_collection GLOBAL\\GLOBALB.BUN CarTypeInfos PEUGOT IsSUV True\n\
update_collection GLOBAL\\GLOBALB.BUN CarTypeInfos PEUGOT Cost 17500\n\
update_collection GLOBAL\\GLOBALB.BUN CarTypeInfos NOCAR Cost 1\n\
add_collection GLOBAL\\GLOBALB.LZC CarTypeInfos MYCAR\n\
update_string LANGUAGES\\English_Global.bin STRBlocks Global CAR_NAME_MYCAR Text \"My Car\"\n\
checkbox \"Make it fast?\"\nenabled\nupdate_collection GLOBAL\\GLOBALB.BUN CarTypeInfos TAXI Engine ENGINE MaxRPM 9000\ndisabled\nend\n\
bogus_command 1 2\n";

#[test]
fn a_script_becomes_overlay_entries_and_says_what_it_refused() {
    let (_s, m, f) = scratch("script-ok", SCRIPT);
    let i = Script::with_originals(records());
    assert!(i.detect(&f));
    let v = i.verdicts(&f, &m);
    assert!(importable(&v), "{}", texts(&v));
    let t = texts(&v);
    assert!(t.contains("Takes 3 value changes of 2 cars"), "{t}");
    for why in [
        "not matched to a field",
        "has no car",
        "adds, removes",
        "game's text",
        "asks a question",
        "not a command of the Endscript",
    ] {
        assert!(t.contains(why), "{why}: {t}");
    }
    assert!(!m.join("records").exists(), "nothing is written before Import");
    let written = i.import(&f, &m).unwrap();
    assert_eq!(written, [PathBuf::from("records/car.toml")]);
    let file = records::read(records::CAR, &std::fs::read_to_string(m.join("records/car.toml")).unwrap()).unwrap();
    assert_eq!(file.get("PEUGOT", "engine.idle_rpm").unwrap().value, 900.0);
    assert_eq!(file.get("PEUGOT", "engine.idle_rpm").unwrap().guard, Some(800.0));
    assert_eq!(file.get("TAXI", "mass").unwrap().value, f64::from(1.45f32));
    assert_eq!(file.get("PEUGOT", "suv").unwrap().value, 1.0);
    assert_eq!(file.entries.len(), 3, "the value inside the choice and the unmatched ones are not in it");
}

#[test]
fn values_the_mod_has_are_kept_and_a_second_run_changes_nothing() {
    let (_s, m, f) = scratch("script-twice", SCRIPT);
    let i = Script::with_originals(records());
    std::fs::create_dir_all(m.join("records")).unwrap();
    std::fs::write(
        m.join("records/car.toml"),
        "schema = \"ob.record-overlay/1.0\"\nkind = \"car\"\n[[set]]\nrecord = \"PEUGOT\"\nfield = \"engine.idle_rpm\"\nvalue = 700.0\nguard = 800.0\n",
    )
    .unwrap();
    let v = i.verdicts(&f, &m);
    assert!(texts(&v).contains("sets this value already"), "{}", texts(&v));
    i.import(&f, &m).unwrap();
    let file = records::read(records::CAR, &std::fs::read_to_string(m.join("records/car.toml")).unwrap()).unwrap();
    assert_eq!(file.get("PEUGOT", "engine.idle_rpm").unwrap().value, 700.0, "the mod's own value stays");
    assert_eq!(file.entries.len(), 3);
    // The same script again: every value is the mod's already.
    assert!(!importable(&i.verdicts(&f, &m)), "{}", texts(&i.verdicts(&f, &m)));
}

#[test]
fn bad_scripts_get_an_error_and_write_nothing() {
    let i = Script::with_originals(records());
    for (body, why) in [
        ("update_collection GLOBAL\\GLOBALB.BUN CarTypeInfos TAXI Cost 1\n", "[VERSN2]"),
        ("[VERSN3]\ntitle\n", "description page"),
        ("[VERSN2]\nadd_string a b c d e f\n", "no value of a car type"),
        ("[VERSN2]\nupdate_collection GLOBAL\\GLOBALB.BUN CarTypeInfos TAXI Body BODY Mass abc\n", "not a number"),
    ] {
        let (_s, m, f) = scratch("script-bad", body);
        let v = i.verdicts(&f, &m);
        assert!(!importable(&v), "{}", texts(&v));
        assert!(texts(&v).contains(why), "{why}: {}", texts(&v));
        assert!(i.import(&f, &m).is_err());
        assert!(!m.join("records").exists());
    }
}

#[test]
fn words_follow_the_documented_quoting() {
    assert_eq!(words(r#"a "b c" "d \"e\"" "f\\""#), ["a", "b c", "d \"e\"", "f\\"]);
    assert_eq!(words("  x   \"\" "), ["x", ""]);
}

#[test]
fn increase_and_decrease_chain_on_the_value_before() {
    let s = "[VERSN2]\nincrease_collection GLOBAL\\GLOBALB.BUN CarTypeInfos TAXI Body BODY Mass 1\n\
decrease_collection GLOBAL\\GLOBALB.BUN CarTypeInfos TAXI Body BODY Mass 0.5\n";
    let (_s, m, f) = scratch("script-chain", s);
    let i = Script::with_originals(records());
    i.import(&f, &m).unwrap();
    let file = records::read(records::CAR, &std::fs::read_to_string(m.join("records/car.toml")).unwrap()).unwrap();
    assert_eq!(file.get("TAXI", "mass").unwrap().value, 1.7f32 as f64);
}

#[test]
fn the_field_names_are_the_ones_checked() {
    assert_eq!(field_of("Engine", "ENGINE", "IdleRPM").as_deref(), Some("engine.idle_rpm"));
    assert_eq!(field_of("Engine", "ENGINE", "TurboTorqueCurve9").as_deref(), Some("engine.curve_334.8"));
    assert_eq!(field_of("Tire", "TIRE_REAR", "MaxLoad").as_deref(), Some("tyre.rear.load_scale"));
    assert_eq!(field_of("", "", "MaxInstances5").as_deref(), Some("traffic.cap.4"));
    assert_eq!(field_of("", "", "Cost"), None);
    assert_eq!(field_of("Engine", "ENGINE", "TorqueCurve10"), None);
    // Every name resolves to a field of the catalog.
    for k in ["com.x", "suv", "skin.composited", "size.height", "inertia.yaw", "tyre.front.sliding"] {
        assert!(rec::field(rec::CAR, k).is_some(), "{k}");
    }
}
