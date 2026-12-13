use std::path::PathBuf;

use super::*;
use crate::import::importable;

/// A GIN of our own: a square wave (the same builder as the engine sound tests').
fn gin(frames: u32) -> Vec<u8> {
    let mut d = b"Gnsu20\0\0".to_vec();
    for v in [1000.0f32.to_bits(), 7000.0f32.to_bits(), 2, 3, frames, 22050] {
        d.extend_from_slice(&v.to_le_bytes());
    }
    for p in [0, frames / 2, frames - 1] {
        d.extend_from_slice(&p.to_le_bytes());
    }
    for c in [0, frames / 3, 2 * frames / 3, frames] {
        d.extend_from_slice(&c.to_le_bytes());
    }
    for k in 0..(frames as usize).div_ceil(32) {
        let hi = if k % 2 == 0 { 0x08u8 } else { 0xF8 };
        d.extend_from_slice(&[0, hi, 0, hi]);
        d.extend_from_slice(&[0; 15]);
    }
    d
}

fn base() -> Vec<String> {
    ["PEUGOT", "TAXI", "350Z"].iter().map(|s| s.to_string()).collect()
}

fn put(root: &Path, rel: &str, body: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
}

/// A pack of our own: PEUGOT plays `obtest_rotary` at every level; a car the game has not (`ADDON`) has a mapping too;
/// a bank, a shift pattern and a typo key ride along.
fn pack(root: &Path, with_gin: bool) {
    put(root, "scripts/CarSoundData/CarTypeMapping/PEUGOT.ini", b"[CarTypeMapping]\r\nCarDataMapping=50\r\n");
    put(root, "scripts/CarSoundData/CarTypeMapping/ADDON.ini", b"[CarTypeMapping]\r\nCarDataMapping=50\r\n");
    let levels: String =
        ["Stock", "Street", "Pro", "Extreme"].iter().map(|l| format!("[{l}]\r\nEngineData=50\r\n")).collect();
    put(root, "scripts/CarSoundData/CarDataMapping/50.ini", levels.as_bytes());
    put(
        root,
        "scripts/CarSoundData/EngineData/50.ini",
        b"[EngineData]\r\nGinsuAccel=obtest_rotary.gin\r\nUseDualGinsu= 0\r\nMaxRPM= 9000\r\nMaxRMP= 1\r\n",
    );
    put(root, "scripts/CarSoundData/ShiftPatterns/50.ini", b"[ShiftPattern]\r\nBankName=X.abk\r\n");
    put(root, "SOUND/ENGINE/OBTEST_BANK_EE.abk", b"bank");
    if with_gin {
        put(root, "SOUND/ENGINE/obtest_rotary.GIN", &gin(640));
    }
}

fn scratch(tag: &str, with_gin: bool) -> (ob_testkit::Scratch, PathBuf, PathBuf) {
    let s = ob_testkit::Scratch::new(tag);
    let m = s.path().join("mod");
    std::fs::create_dir_all(&m).unwrap();
    let root = s.path().join("pack");
    pack(&root, with_gin);
    (s, m, root)
}

fn texts(v: &[Verdict]) -> String {
    v.iter().map(|x| format!("{:?}: {}", x.level, x.text)).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_pack_becomes_recordings_and_assignments_and_says_what_it_left() {
    let (_s, m, root) = scratch("sound-ok", true);
    let i = Sound::with_base(base());
    // The folder, its scripts folder, the data folder and a file in it are all the pack.
    for p in [
        root.clone(),
        root.join("scripts"),
        root.join("scripts/CarSoundData"),
        root.join("scripts/CarSoundData/EngineData/50.ini"),
    ] {
        assert!(i.detect(&p), "{}", p.display());
    }
    assert!(!i.detect(&root.join("SOUND")));
    let v = i.verdicts(&root, &m);
    assert!(importable(&v), "{}", texts(&v));
    let t = texts(&v);
    assert!(t.contains("Takes 1 recordings and gives 1 car types"), "{t}");
    assert!(t.contains("the mapping of ADDON") && t.contains("no car of that name"), "{t}");
    assert!(t.contains("1 keys") && t.contains("maxrmp"), "{t}");
    assert!(t.contains("shift patterns (1 files)") && t.contains("sound banks (1 .abk files)"), "{t}");
    assert!(t.contains("banks, volumes, rpm ranges"), "{t}");
    assert!(!m.join("audio").exists(), "nothing is written before Import");
    let written = i.import(&root, &m).unwrap();
    let names: Vec<String> = written.iter().map(|p| p.display().to_string()).collect();
    assert_eq!(
        names,
        [
            "audio/engine/recordings/obtest_rotary.gin",
            "audio/engine/recordings/obtest_rotary.toml",
            "audio/engine/assign.toml"
        ]
    );
    let (loaded, refused) = es::load(&[("mine".into(), m.clone())]);
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(loaded.recording("obtest_rotary").unwrap().1.header.frames, 640);
    for l in 0..4 {
        assert_eq!(loaded.assigned("PEUGOT", l).unwrap().1.accel, "obtest_rotary");
    }
    assert!(loaded.assigned("TAXI", 0).is_none());
    // The pack is only read.
    assert_eq!(std::fs::read(root.join("SOUND/ENGINE/obtest_rotary.GIN")).unwrap(), gin(640));
    // The second time everything is the mod's already.
    let again = i.verdicts(&root, &m);
    assert!(texts(&again).contains("assigns a recording to them already"), "{}", texts(&again));
    assert!(!importable(&again), "{}", texts(&again));
    assert!(i.import(&root, &m).is_err());
}

#[test]
fn a_recording_the_pack_lacks_or_the_mod_has_differently_is_refused() {
    let (_s, m, root) = scratch("sound-missing", false);
    let i = Sound::with_base(base());
    let v = i.verdicts(&root, &m);
    assert!(!importable(&v), "{}", texts(&v));
    assert!(
        texts(&v).contains("recording obtest_rotary") && texts(&v).contains("not in the pack's SOUND/ENGINE"),
        "{}",
        texts(&v)
    );
    assert!(i.import(&root, &m).is_err());
    assert!(!m.join("audio").exists());
    // A recording of that name in the mod that is another file.
    let (_s2, m2, root2) = scratch("sound-differs", true);
    crate::engine_sounds::add(&m2, "obtest_rotary", &gin(320), es::Op::Add).unwrap();
    let v = i.verdicts(&root2, &m2);
    assert!(texts(&v).contains("the mod has a recording of this name already"), "{}", texts(&v));
    assert!(!importable(&v));
    assert_eq!(
        std::fs::read(m2.join("audio/engine/recordings/obtest_rotary.gin")).unwrap(),
        gin(320),
        "not written over"
    );
}

#[test]
fn a_recording_that_is_not_a_gin_is_refused_with_the_reason() {
    let (_s, m, root) = scratch("sound-bad-gin", true);
    put(&root, "SOUND/ENGINE/obtest_rotary.GIN", b"not a recording");
    let v = Sound::with_base(base()).verdicts(&root, &m);
    assert!(!importable(&v), "{}", texts(&v));
    assert!(texts(&v).contains("is not a recording the game reads"), "{}", texts(&v));
}

#[test]
fn a_folder_without_the_tuners_files_is_not_a_pack() {
    let s = ob_testkit::Scratch::new("sound-none");
    let m = s.path().join("mod");
    std::fs::create_dir_all(&m).unwrap();
    let i = Sound::with_base(base());
    assert!(!i.detect(s.path()));
    put(s.path(), "scripts/CarSoundData/EngineData/readme.txt", b"x");
    assert!(i.detect(s.path()));
    let v = i.verdicts(s.path(), &m);
    assert!(texts(&v).contains("holds no ini files"), "{}", texts(&v));
    assert!(!importable(&v));
}

#[test]
fn without_the_games_car_list_nothing_is_guessed() {
    let (_s, m, root) = scratch("sound-nogame", true);
    let i = Sound { base: None };
    if ob_assets::qol::setup::game_root().is_none() {
        let v = i.verdicts(&root, &m);
        assert!(texts(&v).contains("car list is not available") && !importable(&v), "{}", texts(&v));
    }
}
