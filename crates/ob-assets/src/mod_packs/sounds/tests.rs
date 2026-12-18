use super::*;
use crate::media::audio::tests::wav;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-sounds-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

#[test]
fn banks_and_files_are_named_as_documented() {
    assert_eq!(bank_key("SOUND/IG_GLOBAL/FX_Rain_MB.abk").as_deref(), Some("IG_GLOBAL/FX_Rain_MB"));
    assert_eq!(bank_key("sound\\fe\\FE_MB.ABK").as_deref(), Some("fe/FE_MB"));
    assert_eq!(bank_key("SOUND/x.bin"), None);
    assert_eq!(bank_key("GLOBAL/GLOBALB.BUN"), None);
    assert_eq!(slot_of("7.ogg"), Some(7));
    assert_eq!(slot_of("07.FLAC"), Some(7));
    assert_eq!((slot_of("7.txt"), slot_of("x.wav"), slot_of(".wav"), slot_of("7")), (None, None, None, None));
    assert_eq!(line_of("0x4024_1.flac"), Some((0x4024, 1)));
    assert_eq!(line_of("16420_3.opus"), Some((16420, 3)));
    assert_eq!((line_of("4_x.wav"), line_of("4.wav"), line_of("_1.wav")), (None, None, None));
    // The name a target gets and reads back as.
    let t = Target::Line("nisaudio".into(), 0x4024, 2);
    let f = t.file("ogg");
    assert_eq!(f, "audio/speech/nisaudio/0x4024_2.ogg");
    assert_eq!(line_of(f.rsplit('/').next().unwrap()), Some((0x4024, 2)));
}

#[test]
fn a_pack_folder_lists_its_sounds_and_the_stronger_pack_wins_per_sound() {
    let d = dir("list");
    let (weak, strong) = (d.join("weak"), d.join("strong"));
    let w = wav(8000, 1, 0.1, 0.3);
    put(&weak, "audio/sounds/IG_GLOBAL/FX_Rain_MB/2.wav", &w);
    put(&weak, "audio/sounds/IG_GLOBAL/FX_Rain_MB/3.wav", &w);
    put(&strong, "Audio/Sounds/ig_global/fx_rain_mb/2.OGG", b"x");
    put(&strong, "Audio/Speech/nisaudio/0x10_0.wav", &w);
    put(&strong, "Audio/Sounds/ig_global/fx_rain_mb/notes.txt", b"not a sound");
    let all = list_dir(&strong, "strong");
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(all[0].target, Target::Bank("ig_global/fx_rain_mb".into(), 2));
    assert_eq!(all[1].target, Target::Line("nisaudio".into(), 0x10, 0));
    let roots = vec![("weak".to_string(), weak), ("strong".to_string(), strong)];
    let f = bank_files(&roots, "IG_GLOBAL/FX_Rain_MB");
    assert_eq!(f.keys().copied().collect::<Vec<_>>(), [2, 3]);
    assert_eq!(f[&2].0, "strong");
    assert_eq!(f[&3].0, "weak");
    assert!(bank_files(&roots, "IG_GLOBAL/Other").is_empty());
    assert!(bank_files(&[], "IG_GLOBAL/FX_Rain_MB").is_empty());
    assert_eq!(speech_files(&roots, "NISAUDIO").keys().copied().collect::<Vec<_>>(), [(0x10, 0)]);
    assert!(speech_files(&roots, "UG2_Speech").is_empty());
}

#[test]
fn a_sound_loads_once_and_a_bad_one_says_why() {
    let d = dir("load");
    put(&d, "a.wav", &wav(22050, 2, 0.1, 0.5));
    let a = load(&d.join("a.wav")).unwrap();
    let b = load(&d.join("a.wav")).unwrap();
    assert!(Arc::ptr_eq(&a, &b), "the cache gives the same decode");
    assert_eq!((a.rate, a.channels), (22050, 2));
    let m = a.mono_16bit_scale();
    assert_eq!(m.len(), 2205);
    assert!(m.iter().any(|v| v.abs() > 10000.0));
    put(&d, "bad.wav", b"RIFF....WAVEjunk");
    assert!(load(&d.join("bad.wav")).is_err());
    assert!(load(&d.join("missing.wav")).unwrap_err().contains("cannot be read"));
    // A changed file is read again.
    put(&d, "a.wav", &wav(8000, 1, 0.2, 0.5));
    let c = load(&d.join("a.wav")).unwrap();
    assert_eq!((c.rate, c.channels), (8000, 1));
}
