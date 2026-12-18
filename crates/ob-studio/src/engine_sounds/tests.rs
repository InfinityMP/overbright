use super::*;

/// A GIN of `frames` samples whose blocks hold a square wave (history samples ±0x800, no nibbles).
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

#[test]
fn a_sweep_is_as_long_as_asked_at_the_recordings_rate_and_sounds() {
    let (rate, s) = sweep(&gin(22050), 1000.0, 7000.0, 2.0, true).unwrap();
    assert_eq!(rate, 22050);
    assert_eq!(s.len(), 44100);
    let (rms, peak, clipped) = analyse(&s, 4);
    assert_eq!(rms.len(), 4);
    assert!(peak > 0 && clipped == 0, "peak {peak}, clipped {clipped}");
    let w = wav(rate, &s);
    assert_eq!(&w[..4], b"RIFF");
    assert_eq!(w.len(), 44 + 2 * s.len());
    assert!(sweep(b"not a gin", 1000.0, 2000.0, 1.0, false).is_err());
}

#[test]
fn add_and_assign_write_the_formats_files() {
    let s = ob_testkit::Scratch::new("studio-engine-sounds");
    let m = s.path();
    let written = add(m, "MyCar_V8", &gin(640), es::Op::Add).unwrap();
    assert_eq!(written.len(), 2);
    let f = assign(m, "350Z", &[0, 1, 2, 3], Some("MyCar_V8"), None).unwrap();
    assert_eq!(f.cars.len(), 1);
    // A second car, then the first one's level 3 taken back to the game's choice.
    assign(m, "PEUGOT", &[2], Some("GIN_Mazda_RX7"), None).unwrap();
    let f = assign(m, "350z", &[3], None, None).unwrap();
    assert_eq!(f.cars[0].levels, [0, 1, 2]);
    // What the game mounts reads the same.
    let (loaded, refused) = es::load(&[("mine".into(), m.to_path_buf())]);
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(loaded.recording("MyCar_V8").unwrap().1.header.frames, 640);
    assert_eq!(loaded.assigned("350Z", 1).unwrap().1.accel, "MyCar_V8");
    assert!(loaded.assigned("350Z", 3).is_none());
    // The Browser's list: the mod's recording with the cars it is assigned to.
    let l = list(None, Some(m));
    let r = l.iter().find(|r| r.name == "MyCar_V8").unwrap();
    assert!(matches!(r.from, From::Mod(..)));
    assert_eq!(cars_words(&r.assigned), "350Z (level 0, 1, 2)");
    assert!(assign(m, "350Z", &[4], Some("X"), None).is_err());
}

/// The game's recordings with the cars that play them, and a sweep of each that sounds and does not clip.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_game_recording_lists_and_sweeps() {
    let root = crate::testkit::game_root();
    let l = list(Some(&root), None);
    assert!(l.len() >= 40, "{} recordings", l.len());
    let used: usize = l.iter().filter(|r| !r.used_by.is_empty()).count();
    assert!(used >= 20, "{used} recordings played by a car");
    let rx7 = l.iter().find(|r| r.name.eq_ignore_ascii_case("GIN_Mazda_RX7")).unwrap();
    assert!(rx7.used_by.iter().any(|(c, _)| c.eq_ignore_ascii_case("RX7")), "{:?}", rx7.used_by);
    for r in &l {
        let (rate, s) = sweep(&gin_bytes(r).unwrap(), r.header.min_rpm, r.header.max_rpm, 3.0, true).unwrap();
        assert_eq!(s.len(), (3.0 * rate as f32) as usize, "{}", r.name);
        let (rms, peak, _) = analyse(&s, 6);
        assert!(peak > 1000 && rms.iter().all(|&x| x > -60.0), "{}: peak {peak}, rms {rms:?}", r.name);
    }
}

/// A FLAC recording (`format = "flac"`, audio.md §3.3): the made-up 110 Hz test tone (0.5 s, 11,025 Hz, mono 16-bit;
/// crates/ob-audio/tests/fixtures) with tables in its TOML file is listed, decoded through the FLAC decoder and swept by
/// the granular player; one whose `frames` does not match its stream is refused (`AUD.3`).
#[test]
fn a_flac_recording_lists_decodes_and_sweeps() {
    let s = ob_testkit::Scratch::new("studio-engine-flac");
    let m = s.path();
    let dir = m.join(es::RECORDINGS_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    let tone = concat!(env!("CARGO_MANIFEST_DIR"), "/../ob-audio/tests/fixtures/engine-tone.flac");
    std::fs::copy(tone, dir.join("Tone_V1.flac")).unwrap();
    let header = es::GinHeader {
        min_rpm: 1000.0,
        max_rpm: 6000.0,
        rate_hz: 11025,
        frames: 5513,
        rpm_positions: vec![0, 2000, 4000, 5000],
        cycle_starts: (0..=50).map(|i| i * 100).collect(),
    };
    let rec = es::Recording {
        name: "Tone_V1".into(),
        op: es::Op::Add,
        format: es::Format::Flac,
        file: "Tone_V1.flac".into(),
        bytes: 0,
        header,
    };
    std::fs::write(dir.join("Tone_V1.toml"), es::render_recording(&rec)).unwrap();
    let l = list(None, Some(m));
    let r = named(&l, "Tone_V1").unwrap();
    let (rate, samples) = sweep_gin(gin_of(r).unwrap(), 1000.0, 6000.0, 1.0, true);
    assert_eq!((rate, samples.len()), (11025, 11025));
    let (rms, peak, clipped) = analyse(&samples, 4);
    assert!(peak > 1000 && clipped == 0 && rms.iter().all(|&x| x > -40.0), "{peak} {clipped} {rms:?}");
    let wrong = es::Recording { header: es::GinHeader { frames: 5600, ..rec.header.clone() }, ..rec };
    let e = ob_assets::engine_sounds::decode_flac(&wrong, &dir.join("Tone_V1.flac")).unwrap_err();
    assert!(e.contains("AUD.3"), "{e}");
}

#[test]
fn the_windows_helpers_agree_with_the_command_line() {
    assert_eq!(parse_levels("").unwrap(), [0, 1, 2, 3]);
    assert_eq!(parse_levels("2, 3").unwrap(), [2, 3]);
    assert!(parse_levels("4").is_err() && parse_levels("x").is_err());
    let s = ob_testkit::Scratch::new("studio-engine-add-file");
    let file = s.path().join("MyEngine.gin");
    std::fs::write(&file, gin(640)).unwrap();
    let line = check_file(&file, None).unwrap();
    assert!(line.starts_with("MyEngine: 1000–7000 rpm"), "{line}");
    assert!(check_file(&file, Some("bad name")).is_err());
    assert!(check_file(&s.path().join("none.gin"), None).is_err());
    let m = s.path().join("mod");
    let a = add_file(&m, &[], &file, None).unwrap();
    assert_eq!((a.name.as_str(), a.replaces, a.files.len()), ("MyEngine", false, 2));
    let r = add_file(&m, &[], &s.path().join("none.gin"), None).unwrap_err();
    assert!(!r.usage);
}

#[test]
fn a_failed_toml_takes_its_gin_back_and_an_existing_gin_is_never_overwritten() {
    let s = ob_testkit::Scratch::new("studio-engine-orphan");
    let m = s.path();
    let dir = m.join(es::RECORDINGS_DIR);
    std::fs::create_dir_all(dir.join("Fail.toml")).unwrap(); // a folder where the TOML goes: its write fails
    assert!(add(m, "Fail", &gin(640), es::Op::Add).is_err());
    assert!(!dir.join("Fail.gin").exists(), "no GIN is left without its TOML");
    // A GIN that is there (a file of the author's, with no TOML) is refused and kept.
    std::fs::write(dir.join("Mine.gin"), b"authors").unwrap();
    let e = add(m, "Mine", &gin(640), es::Op::Add).unwrap_err();
    assert!(e.contains("already"), "{e}");
    assert_eq!(std::fs::read(dir.join("Mine.gin")).unwrap(), b"authors");
    assert!(!dir.join("Mine.toml").exists());
}

/// With the game's files: the recordings a mod's added car plays are its engine car's (else the copied car's), and a
/// recording, the mod's own too, can be given to the added car by name.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_added_car_plays_its_engine_cars_recordings_and_takes_one_of_its_own() {
    let root = crate::testkit::game_root();
    let s = ob_testkit::Scratch::new("studio-engine-added");
    let m = s.path();
    std::fs::create_dir_all(m.join("cars")).unwrap();
    std::fs::write(
        m.join(crate::cars::FILE),
        "[[added]]\nname = \"OBPLAIN\"\ncopy_of = \"PEUGOT\"\n\n[[added]]\nname = \"OBOWN\"\ncopy_of = \"PEUGOT\"\nengine = \"RX7\"\n",
    )
    .unwrap();
    let l = list(Some(&root), Some(m));
    let plays = |car: &str| -> Vec<(String, u8)> {
        l.iter().flat_map(|r| r.used_by.iter().filter(|u| u.0 == car).map(|u| (r.name.clone(), u.1))).collect()
    };
    assert_eq!(plays("OBPLAIN"), plays("PEUGOT"));
    assert_eq!(plays("OBOWN"), plays("RX7"));
    assert!(!plays("RX7").is_empty() && plays("RX7") != plays("PEUGOT"));
    add(m, "MyCar_V8", &gin(640), es::Op::Add).unwrap();
    let l = list(Some(&root), Some(m));
    let a = assign_named(m, Some(&root), &l, "obown", "", Some("MyCar_V8"), None).unwrap();
    assert_eq!(a.car, "OBOWN");
    let (loaded, _) = es::load(&[("mine".into(), m.to_path_buf())]);
    assert_eq!(loaded.assigned("OBOWN", 2).unwrap().1.accel, "MyCar_V8");
    assert!(assign_named(m, Some(&root), &l, "NOPE", "", Some("MyCar_V8"), None).is_err());
}
