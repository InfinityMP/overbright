//! #94, an added car's own engine sound and 0–60 factors in the running game (docs/modding/add-on-cars.md): the car
//! drives with the engine, shift, turbo and skid records of the car its pack names, at every frame rate; without a
//! name it sounds as the car it is a copy of, and the original cars are what they were. Real assets, no GPU, no
//! sound device. `OB_ENGINE_WAVS=<folder>` also writes each run's sound as `<CAR>.wav` (48 kHz stereo).
use crate::state_hash::{PARTS, parts};
use crate::*;
use ob_asset_format::modpack;

/// The records the player's car sounds with: (engine entry loaded, shift record, turbo record, skid sound index), and the
/// speed it reached.
type Heard = (usize, usize, usize, usize, u32);

/// A drawn frame's state, so two recordings that differ say what differed: the game's parts (`state_hash::PARTS`), then
/// [`SOUND_PARTS`].
type State = [u64; PARTS.len() + SOUND_PARTS.len()];

/// The sound's own state in [`State`]: the engine rpm, the gear, the frame's CAR_Sputter parameters.
const SOUND_PARTS: [&str; 3] = ["rpm", "gear", "sputter"];

/// A drive's sound (48 kHz stereo) and its state after every drawn frame.
#[derive(Default)]
struct Recording {
    pcm: Vec<f32>,
    states: Vec<State>,
}

fn state(game: &Game) -> State {
    let mut out = [0; PARTS.len() + SOUND_PARTS.len()];
    out[..PARTS.len()].copy_from_slice(&parts(game));
    let input = game.car_sfx_input().unwrap();
    let sputter = format!("{:?}", game.audio.as_ref().unwrap().car_sfx.sputter_block);
    out[PARTS.len()..].copy_from_slice(&[
        u64::from(input.rpm.to_bits()),
        input.gear as u64,
        xxhash_rust::xxh3::xxh3_64(sputter.as_bytes()),
    ]);
    out
}

/// Where two recordings of the same drive first differ: the sample, its time, channel and amount, how many differ,
/// and the first frame whose state differed with the names of what did. `None`: the same, sample for sample.
fn difference(a: &Recording, b: &Recording) -> Option<String> {
    if a.pcm == b.pcm {
        return None;
    }
    if a.pcm.len() != b.pcm.len() {
        return Some(format!("{} samples against {}", a.pcm.len(), b.pcm.len()));
    }
    let unequal = || a.pcm.iter().zip(&b.pcm).enumerate().filter(|(_, (x, y))| x != y);
    let (k, (x, y)) = unequal().next()?;
    let largest = unequal().map(|(_, (x, y))| (x - y).abs()).fold(0.0, f32::max);
    let per_frame = a.pcm.len() / a.states.len().max(1);
    let state = match a.states.iter().zip(&b.states).position(|(x, y)| x != y) {
        Some(f) => {
            let names: Vec<&str> = PARTS
                .iter()
                .chain(&SOUND_PARTS)
                .zip(a.states[f].iter().zip(&b.states[f]))
                .filter(|(_, (x, y))| x != y)
                .map(|(n, _)| *n)
                .collect();
            format!("the state first differs after frame {f} in {}", names.join(", "))
        }
        None => "the recorded state is the same in every frame".into(),
    };
    Some(format!(
        "first at sample {} of the {} channel ({:.4} s, frame {}): {x} against {y} (by {}); {} of {} samples differ, by up to \
         {largest}; {state}",
        k / 2,
        if k % 2 == 0 { "left" } else { "right" },
        (k / 2) as f64 / 48000.0,
        k / per_frame.max(1),
        (x - y).abs(),
        unequal().count(),
        a.pcm.len(),
    ))
}

/// `car` in free roam for 1 s at idle and 3 s with the throttle held, drawn at `fps`: what it sounds with and the
/// sound itself.
fn drive(car: &str, fps: u32) -> (Heard, Recording) {
    let mut game = Game::new().unwrap();
    game.settings.game_music = 0.0;
    game.settings.menu_music = 0.0;
    game.settings.speech = 0.0;
    game.quick.car = Some(car.into());
    game.explore(None).unwrap();
    game.audio = Some(game.new_audio(Mixer::offline(48000)));
    assert_eq!(game.sim.drive.as_ref().unwrap().car.car_type.name, car);
    let mut rec = Recording::default();
    for k in 0..4 * fps {
        if k == fps {
            game.platform.keys.insert(KeyCode::ArrowUp);
        }
        game.step_for(1.0 / fps as f32).unwrap();
        game.audio.as_ref().unwrap().mixer.pump((48000 / fps) as usize, &mut rec.pcm);
        rec.states.push(state(&game));
    }
    let input = game.car_sfx_input().unwrap();
    let entry = game.audio.as_ref().unwrap().engine.as_ref().unwrap().0;
    let speed = game.sim.drive.as_ref().unwrap().state.speed();
    assert!(speed > 10.0, "{car} at {fps} fps drives: {speed} m/s");
    ((entry, input.shift_record, input.turbo_record, input.sound_index, speed.to_bits()), rec)
}

fn wav(path: &std::path::Path, pcm: &[f32]) {
    let mut b = Vec::with_capacity(44 + pcm.len() * 2);
    let n = (pcm.len() * 2) as u32;
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + n).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    for v in [16u32, 0x0002_0001, 48000, 48000 * 4, 0x0010_0004] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(b"data");
    b.extend_from_slice(&n.to_le_bytes());
    pcm.iter().for_each(|x| b.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
    std::fs::write(path, b).unwrap();
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_added_car_drives_with_its_own_engine_and_times() {
    crate::tests::testkit::game();
    // The mounted packs are process-wide: this test runs alone, then holds the packs' lock.
    let _packs = ob_game::test_isolation::exclusive_with_packs();
    let native: Vec<_> = ["PEUGOT", "RX7"].iter().map(|c| drive(c, 60)).collect();
    let mods = ob_assets::mod_packs::mods_dir();
    let dir = mods.join("obtest-engine");
    std::fs::create_dir_all(dir.join("cars")).unwrap();
    std::fs::write(
        dir.join("pack.toml"),
        "format = 2\nkind = \"mod\"\nid = \"obtest-engine\"\nname = \"Test cars\"\nversion = \"1.0.0\"\nauthors = [\"Test\"]\n\
         licence = \"CC0-1.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"cars\"]\n",
    )
    .unwrap();
    std::fs::write(
        dir.join(ob_assets::car::added::FILE),
        "[[added]]\nname = \"OBPLAIN\"\ncopy_of = \"PEUGOT\"\n\n[[added]]\nname = \"OBOWN\"\ncopy_of = \"PEUGOT\"\n\
         engine = \"RX7\"\nzero_60_factor = 0.5\nzero_100_factor = 0.6\n",
    )
    .unwrap();
    for car in ["OBPLAIN", "OBOWN"] {
        ob_assets::car::sample_unit::write(&dir.join("cars").join(car), car).unwrap();
    }
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            let _ = modpack::set_enabled(&ob_assets::mod_packs::mods_dir(), "obtest-engine", false);
            ob_assets::mod_packs::mount(&[]);
        }
    }
    let _off = Off;
    modpack::set_enabled(&mods, "obtest-engine", true).unwrap();
    ob_assets::mod_packs::mount(&[]);

    let out = std::env::var_os("OB_ENGINE_WAVS").map(std::path::PathBuf::from);
    let (heard, sounds): (Vec<Heard>, Vec<Recording>) = ["PEUGOT", "RX7", "OBPLAIN", "OBOWN"]
        .iter()
        .map(|car| {
            let (h, rec) = drive(car, 60);
            let pcm = &rec.pcm;
            let rms = (pcm.iter().map(|x| f64::from(x * x)).sum::<f64>() / pcm.len() as f64).sqrt();
            println!("{car}: {h:?} rms {rms:.4}");
            assert!(rms > 0.002, "{car} is heard");
            if let Some(d) = &out {
                wav(&d.join(format!("{car}.wav")), pcm);
            }
            (h, rec)
        })
        .unzip();
    let sound = |h: &Heard| (h.0, h.1, h.2, h.3);
    for (k, (h, rec)) in native.iter().enumerate() {
        assert_eq!(heard[k], *h, "the original cars with the pack on");
        assert_eq!(difference(&sounds[k], rec), None, "and their sound, sample for sample ({})", ["PEUGOT", "RX7"][k]);
    }
    assert_eq!(sound(&heard[2]), sound(&heard[0]), "no engine named: the 206's");
    assert_eq!(sound(&heard[3]), sound(&heard[1]), "the RX-7's engine, shifts, turbo and skids");
    assert_ne!(heard[0].0, heard[1].0);
    assert_eq!(difference(&sounds[2], &sounds[0]), None, "the plain copy sounds as the 206, sample for sample");
    assert!(sounds[3].pcm != sounds[0].pcm);
    for fps in [30, 120, 200] {
        assert_eq!(drive("OBOWN", fps).0, heard[3], "{fps} fps");
    }

    // The dyno's times: the car in a career slot, through the dyno's own handling.
    let run = |car: &str| {
        let mut game = Game::new().unwrap();
        let mut p = Profile::new("OWNENGINE");
        p.skip_intro(&game.game_data.career, &game.game_data.root, car, &mut game.rng);
        game.profile = Some(p);
        let mut h = game.dyno_handling().unwrap();
        ob_assets::handling::setup_performance(&mut h, RaceMode::FreeRoam);
        screens::DynoRun::of(&h)
    };
    let (base, plain, own) = (run("PEUGOT"), run("OBPLAIN"), run("OBOWN"));
    assert_eq!(plain, base, "no factors of its own: the 206's times");
    let at = ob_assets::car::added::registry().base_names().iter().position(|n| n == "PEUGOT").unwrap();
    let f = ob_assets::handling::launch_factors(at);
    for (o, b, k) in [(own.zero_60, base.zero_60, 0.5 / f[0]), (own.zero_100, base.zero_100, 0.6 / f[1])] {
        assert!((o as f32 - b as f32 * k).abs() <= 2.0, "{o} against {b} × {k}");
    }
    assert_eq!((own.top_speed, own.torque, own.power), (base.top_speed, base.torque, base.power));
}

/// The exhaust pop's message (the player sound context's +0xF0, CAR_Sputter's p8) is heard in the drive it was made in
/// and nowhere else: not in another game of the process, nor after the next world is built.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_pop_is_heard_in_its_own_drive_only() {
    crate::tests::testkit::game();
    let city = || {
        let mut game = Game::new().unwrap();
        game.quick.car = Some("PEUGOT".into());
        game.explore(None).unwrap();
        game.audio = Some(game.new_audio(Mixer::offline(48000)));
        game
    };
    // Standing in the city for ten ticks: whether p8 was ever set.
    let heard = |game: &mut Game| {
        let mut set = false;
        for _ in 0..10 {
            game.step_for(1.0 / 60.0).unwrap();
            set |= game.audio.as_ref().unwrap().car_sfx.sputter_block[8] == 1;
        }
        set
    };
    let (mut one, mut other) = (city(), city());
    assert!(!heard(&mut one) && !heard(&mut other), "no pop, nothing heard");
    one.audio.as_mut().unwrap().car_sfx.note_backfire();
    assert!(!heard(&mut other), "another game's pop");
    assert!(heard(&mut one), "its own pop");
    let mut next = city();
    next.audio.as_mut().unwrap().car_sfx.note_backfire();
    next.explore(None).unwrap();
    assert!(!heard(&mut next), "the pop of the drive before the world was built");
}

/// The report of two recordings that differ names the place, the channel, the amount and the state.
#[test]
fn a_difference_is_named() {
    let rec = || Recording { pcm: vec![0.0; 4 * 1600], states: vec![[0; PARTS.len() + SOUND_PARTS.len()]; 4] };
    let (a, mut b) = (rec(), rec());
    assert_eq!(difference(&a, &b), None);
    b.pcm[2 * 1600 + 7] = 0.25;
    b.states[1][PARTS.len() + 2] = 1;
    let d = difference(&a, &b).unwrap();
    assert!(d.starts_with("first at sample 1603 of the right channel (0.0334 s, frame 2): 0 against 0.25 (by 0.25); 1 of"), "{d}");
    assert!(d.ends_with("the state first differs after frame 1 in sputter"), "{d}");
}
