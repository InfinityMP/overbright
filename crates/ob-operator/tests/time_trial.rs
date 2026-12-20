//! The operator's copy, checked and loaded with no window, graphics or audio, and the time trials re-simulated from it.
//! The checks of a missing or different folder need no game files; the rest needs `NFSU2_ROOT` (the player's or the
//! operator's own copy) and is ignored without it. No game file is in the repository or copied by these tests.
use ob_core::frame_clock::TickClock;
use ob_map::tools::map::sim::format::{ACT_SHIFT_UP, Header, Input, Line, MATH, SCHEMA_ROOT, SimMode, VERSION};
use ob_operator::{CopyError, OWN_DATA, OperatorCopy, OperatorData, OperatorSource, trial_id};
use ob_sim::drive::Controls;
use ob_verify::{Here, Limits, Refusal, Verdict, build, verify};
use ob_world::setup::{Trial, time_trial};
use ob_world::stream::{Channels, Streamer};
use ob_world::world_loop::{Presses, RecordedTick};
use std::path::{Path, PathBuf};

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ob-operator-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn root() -> PathBuf {
    ob_core::game_root()
}

#[test]
fn no_folder_a_file_and_an_empty_folder_are_said_in_plain_words() {
    assert!(CopyError::NotSet.to_string().contains("--game-dir"));
    let dir = scratch("plain");
    let file = dir.join("not-a-folder");
    std::fs::write(&file, b"x").unwrap();
    let e = OperatorCopy::open(&file).unwrap_err();
    assert!(matches!(e, CopyError::NotAFolder(_)), "{e}");
    assert!(e.to_string().contains("is not a folder"), "{e}");
    let e = OperatorCopy::open(&dir).unwrap_err();
    let CopyError::Missing { files, .. } = &e else { panic!("{e}") };
    assert!(files.iter().any(|f| f == "GLOBAL/GlobalB.lzc"), "{files:?}");
    assert!(!files.iter().any(|f| f == "SPEED2.EXE"), "the executable is not needed");
    assert!(e.to_string().contains("missing game files"), "{e}");
}

#[test]
fn files_that_are_not_the_known_edition_are_a_different_copy() {
    let dir = scratch("different");
    for f in ob_core::fingerprint::FILES {
        if f == ob_core::fingerprint::EXE || ob_core::fingerprint::OPTIONAL.contains(&f) {
            continue;
        }
        let p = dir.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"not the game").unwrap();
    }
    let e = OperatorCopy::open(&dir).unwrap_err();
    let CopyError::Different { files, .. } = &e else { panic!("{e}") };
    assert!(files.iter().any(|f| f == "GLOBAL/GlobalB.lzc"), "{files:?}");
    assert!(e.to_string().contains("not the edition"), "{e}");
}

#[test]
fn trial_ids_name_the_games_own_tracks_only() {
    use ob_operator::parse_trial_id;
    assert_eq!(parse_trial_id(&trial_id(4705, false)), Some((4705, false)));
    assert_eq!(parse_trial_id(&trial_id(4014, true)), Some((4014, true)));
    for bad in ["", "tt-", "tt-4705", "tt-4705-x", "tt-04705-f", "tt--1-f", "tt-70000-f", "short", "tt-4705-f-extra"] {
        assert_eq!(parse_trial_id(bad), None, "{bad}");
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the operator's own copy of the game)")]
fn a_real_copy_opens_and_its_tracks_are_read() {
    let data = OperatorData::load(OperatorCopy::open(&root()).unwrap()).unwrap();
    assert_eq!(data.copy().data_hash(), OWN_DATA);
    assert!(data.copy().edition().contains("version 1.2"), "{}", data.copy().edition());
    let tracks: Vec<_> = data.tracks().collect();
    assert!(tracks.len() > 20, "{} tracks", tracks.len());
    let t = tracks.iter().find(|t| t.number == 4705).expect("track 4705");
    assert!(t.length_m > 500, "{t:?}");
    assert!(data.car_names().any(|n| n == "240SX"));
}

/// The scripted controls of tick `t`: full throttle with a steering sweep, a gear up and a brake.
fn script(t: u64) -> (Controls, u8) {
    let acts = if t == 200 { ACT_SHIFT_UP } else { 0 };
    let controls = match t {
        0..=299 => Controls { throttle: 1.0, ..Default::default() },
        300..=449 => Controls { throttle: 0.8, steer: 0.3 * ((t as f32) * 0.07).sin(), ..Default::default() },
        450..=519 => Controls { brake: 1.0, ..Default::default() },
        _ => Controls { throttle: 0.6, steer: -0.2, ..Default::default() },
    };
    (controls, acts)
}

/// A time trial of `track` on a copy, driven `ticks` ticks at a display rate of `fps`, as the game writes a run: every
/// channel on, this build's portable keys.
fn record(data: &OperatorData, track: u16, backward: bool, car: &str, ticks: u64, fps: u32) -> String {
    let seed = 0x5EED_0001;
    let header = Header {
        version: VERSION,
        schema: SCHEMA_ROOT.into(),
        mode: SimMode::Race,
        seed,
        race: trial_id(track, backward),
        track,
        laps: 2,
        hash_every: 1,
        car: car.into(),
        math: MATH,
        ..Default::default()
    };
    let run_text = format!("{} build={} inputs=1\n", Line::Header(header.clone()).write(), build());
    let trial = Trial { track: data.track(track).unwrap(), backward, laps: 2, car, clock: None, seed };
    let mut w = time_trial(&data.trial_data(), &trial).expect("the trial's world");
    let mut text = run_text;
    let mut out = Streamer::with_channels(Vec::new(), Channels { drive: true, hash: true, inputs: true, ai: false });
    out.windowed = true;
    let mut clock = TickClock::default();
    let mut n = 0u64;
    'frames: loop {
        let units = clock.units_of_secs(1.0 / fps as f32);
        let mut frame = clock.begin(units);
        while let Some(dt) = clock.tick(&mut frame, w.tick_rate()) {
            let (controls, acts) = script(n);
            let t = RecordedTick { dt, controls, held: 0, presses: Presses::of_acts(acts) };
            w.replay_tick(&t, None, 0);
            out.input = Some(Input {
                tick: n,
                dt,
                throttle: controls.throttle,
                brake: controls.brake,
                handbrake: controls.handbrake,
                steer: controls.steer,
                wheel: None,
                nitrous: controls.nitrous,
                held: 0,
                acts,
            });
            assert_eq!(out.step(&w.stream_in(), SimMode::Race, dt).unwrap(), None);
            n += 1;
            if n == ticks {
                break 'frames;
            }
        }
    }
    out.end("quit").unwrap();
    text.push_str(&String::from_utf8(out.out).unwrap());
    text
}

fn here() -> Here {
    Here::this_build(OWN_DATA, "")
}

fn load() -> OperatorData {
    OperatorData::load(OperatorCopy::open(&root()).unwrap()).unwrap()
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the operator's own copy of the game)")]
fn a_time_trial_recorded_here_verifies_identical_at_any_display_rate() {
    let data = load();
    let a = record(&data, 4705, false, "240SX", 900, 60);
    let report = verify(a.as_bytes(), &here(), &mut OperatorSource { data: &data }, &Limits::default());
    assert_eq!(report.verdict, Verdict::Identical, "{}", report.verdict.words());
    assert_eq!(report.ticks, 900);
    for fps in [30, 120, 200] {
        let b = record(&data, 4705, false, "240SX", 900, fps);
        assert_eq!(a.lines().skip(1).collect::<Vec<_>>(), b.lines().skip(1).collect::<Vec<_>>(), "the same file at {fps} fps");
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the operator's own copy of the game)")]
fn a_changed_input_or_other_data_or_another_track_is_caught() {
    let data = load();
    let a = record(&data, 4705, false, "240SX", 600, 60);
    let mut src = OperatorSource { data: &data };
    // One input changed: the first differing tick is named.
    let mut done = false;
    let changed: String = a
        .lines()
        .map(|l| {
            if !done && l.starts_with("I 300 ") {
                done = true;
                // I <tick> <dt> <throttle> ...: the throttle of tick 300 (0.8) cut to nothing.
                let mut w: Vec<&str> = l.split(' ').collect();
                w[3] = "0";
                w.join(" ")
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert!(done, "the run has tick 300's input");
    let r = verify(changed.as_bytes(), &here(), &mut src, &Limits::default());
    let Verdict::Differs { tick, .. } = r.verdict else { panic!("{}", r.verdict.words()) };
    assert!((300..400).contains(&tick), "named at tick {tick}");
    // Gameplay data other than this server's own: refused in words, before anything is re-simulated.
    let r = verify(a.as_bytes(), &Here::this_build(0xABCD, ""), &mut src, &Limits::default());
    assert_eq!(r.verdict, Verdict::Refused(Refusal::Data));
    // A track this copy has no trial on, and a race that is not a trial: the source says why.
    let other = a.replace(&trial_id(4705, false), &trial_id(9, false)).replace("track=4705", "track=9");
    let r = verify(other.as_bytes(), &here(), &mut src, &Limits::default());
    assert!(matches!(r.verdict, Verdict::Refused(Refusal::CannotHere(_)) | Verdict::Refused(Refusal::NotARun(_))), "{}", r.verdict.words());
}

/// The server's car table (#760) from a real copy: every car a player can own is in it, no traffic car is, and each
/// top speed lies between a slow stock car's and the acceleration curve's ceiling (92 steps of 3 mph, 123 m/s). With
/// `--nocapture` it prints the table (the evidence for the believable speeds in docs/developing/ob-server.md).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the operator's own copy of the game)")]
fn the_car_table_has_every_ownable_car_and_believable_speeds() {
    let data = OperatorData::load(OperatorCopy::open(&root()).unwrap()).unwrap();
    let names: Vec<&str> = data.car_names().collect();
    let tops = data.car_top_speeds();
    for (car, top) in &tops {
        println!("{:>3} {:<14} {:6.1} m/s {:6.1} km/h", car, names[usize::from(*car)], top, top * 3.6);
    }
    assert!(tops.len() >= 25, "{} cars", tops.len());
    let named = |n: &str| tops.iter().find(|(c, _)| names[usize::from(*c)] == n).map(|(_, t)| *t);
    assert!(named("240SX").is_some() && named("GTO").is_some());
    assert_eq!(named("TAXI"), None, "a traffic car is no player's");
    for (car, top) in &tops {
        assert!((40.0..=124.0).contains(top), "car {car} ({}): {top} m/s", names[usize::from(*car)]);
    }
}
