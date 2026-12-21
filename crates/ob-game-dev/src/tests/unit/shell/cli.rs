//! `shell::cli`'s unit tests (were `crates/ob-game/src/shell/cli.rs`'s `mod map_test_tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn telemetry_takes_a_local_port_only_and_is_off_unless_asked() {
    let base = ["--map-mod", "m", "--map-race", "r"];
    let with = |extra: &[&str]| MapTest::parse(&args(&[&base[..], extra].concat()));
    assert_eq!(with(&[]).unwrap().unwrap().telemetry, None);
    assert_eq!(with(&["--telemetry", "9000"]).unwrap().unwrap().telemetry, Some("127.0.0.1:9000".parse().unwrap()));
    assert_eq!(with(&["--telemetry", "[::1]:9"]).unwrap().unwrap().telemetry, Some("[::1]:9".parse().unwrap()));
    assert!(with(&["--simulate", "--telemetry", "localhost:9"]).is_ok());
    for bad in ["192.168.0.2:9000", "0.0.0.0:9", "example.org:9", "0", "70000", "abc"] {
        assert!(with(&["--telemetry", bad]).is_err(), "{bad}");
    }
    assert!(with(&["--telemetry"]).is_err() && with(&["--telemetry", "9", "--telemetry", "10"]).is_err());
    assert_eq!(MapTest::strip(&args(&["--telemetry", "9", "--no-boot"])), args(&["--no-boot"]));
}

#[test]
fn a_replay_is_headless_at_a_rate_or_the_window_taken_over_at_a_tick() {
    let base = ["--map-mod", "m", "--map-race", "r", "--replay", "/d/run.obrun"];
    let with = |extra: &[&str]| MapTest::parse(&args(&[&base[..], extra].concat()));
    let t = with(&["--replay-fps", "120", "--stream", "/w/o.obrun"]).unwrap().unwrap();
    assert_eq!((t.replay_fps, t.stream_path().as_deref(), t.take_over), (Some(120.0), Some("/w/o.obrun"), None));
    let t = with(&["--take-over", "300", "--record", "/d/new.obrun"]).unwrap().unwrap();
    assert_eq!((t.take_over, t.replay_fps), (Some(300), None));
    for bad in [
        &[][..],
        &["--replay-fps", "120"],
        &["--replay-fps", "0", "--stream", "o"],
        &["--replay-fps", "60", "--take-over", "3", "--stream", "o"],
        &["--take-over", "x"],
        &["--replay-fps", "60", "--stream", "o", "--sim-seed", "3"],
        &["--replay-fps", "60", "--stream", "o", "--record", "r"],
        &["--simulate", "--take-over", "3"],
    ] {
        assert!(with(bad).is_err(), "{bad:?}");
    }
    assert!(MapTest::parse(&args(&["--map-mod", "m", "--map-race", "r", "--take-over", "3"])).is_err(), "no run");
    let t = MapTest::parse(&args(&[
        "--map-mod",
        "m",
        "--map-race",
        "r",
        "--record",
        "a",
        "--run-channels",
        "drive,hash,inputs",
    ]))
    .unwrap()
    .unwrap();
    assert!(t.channels.inputs);
    assert_eq!(MapTest::strip(&args(&["--replay", "a", "--take-over", "3", "--no-boot"])), args(&["--no-boot"]));
}

#[test]
fn a_window_run_is_recorded_with_record_and_the_channels_are_opt_in() {
    use ob_world::stream::Channels;
    let t = MapTest::parse(&args(&["--map-mod", "m", "--map-race", "r", "--record", "/d/run.obrun"])).unwrap().unwrap();
    assert_eq!((t.record.as_deref(), t.channels), (Some(std::path::Path::new("/d/run.obrun")), Channels::default()));
    let t = MapTest::parse(&args(&[
        "--map-mod",
        "m",
        "--map-at",
        "1,2,3,4",
        "--record",
        "r.obrun",
        "--run-channels",
        "drive,hash",
    ]))
    .unwrap()
    .unwrap();
    assert_eq!(t.channels, Channels { drive: true, hash: true, inputs: false, ai: false });
    let t = MapTest::parse(&args(&["--map-mod", "m", "--map-race", "r", "--simulate", "--run-channels", "hash"]))
        .unwrap()
        .unwrap();
    assert_eq!(t.channels, Channels { drive: false, hash: true, inputs: false, ai: false });
    assert_eq!(
        MapTest::parse(&args(&["--map-mod", "m", "--map-race", "r"])).unwrap().unwrap().record,
        None,
        "no flag, no file"
    );
    for bad in [
        &["--map-mod", "m", "--map-race", "r", "--run-channels", "drive"][..],
        &["--map-mod", "m", "--map-race", "r", "--record", "a", "--run-channels", "speed"],
        &["--map-mod", "m", "--map-race", "r", "--record", "a", "--record", "b"],
        &["--map-mod", "m", "--map-race", "r", "--simulate", "--record", "a"],
        &["--map-mod", "m", "--map-race", "r", "--record"],
    ] {
        assert!(MapTest::parse(&args(bad)).is_err(), "{bad:?}");
    }
    assert_eq!(MapTest::strip(&args(&["--record", "f", "--run-channels", "drive", "--no-boot"])), args(&["--no-boot"]));
}

#[test]
fn the_memory_cap_flag_takes_mebibytes() {
    let t =
        MapTest::parse(&args(&["--map-mod", "m", "--map-at", "1,2,3,4", "--map-mem-cap", "8192"])).unwrap().unwrap();
    assert_eq!(t.mem_cap, Some(8192));
    assert_eq!(
        MapTest::parse(&args(&["--map-mod", "m", "--map-at", "1,2,3,4"])).unwrap().unwrap().mem_cap,
        None,
        "opt-in"
    );
    for bad in ["0", "255", "x", "2000000"] {
        assert!(
            MapTest::parse(&args(&["--map-mod", "m", "--map-at", "1,2,3,4", "--map-mem-cap", bad])).is_err(),
            "{bad}"
        );
    }
    assert_eq!(MapTest::strip(&args(&["--map-mem-cap", "8192", "--no-boot"])), args(&["--no-boot"]));
}

#[test]
fn the_language_flag_takes_one_name() {
    assert_eq!(language_arg(&args(&["--no-boot"])), Ok(None));
    assert_eq!(language_arg(&args(&["--language", "German", "--no-boot"])), Ok(Some("German".into())));
    assert!(language_arg(&args(&["--language"])).is_err(), "no name");
    assert!(language_arg(&args(&["--language", "../x"])).is_err(), "not a name that can sit in a path");
    assert!(language_arg(&args(&["--language", "A", "--language", "B"])).is_err(), "twice");
    assert_eq!(MapTest::strip(&args(&["--language", "German", "--no-boot"])), args(&["--no-boot"]));
}

#[test]
fn the_test_run_flags_parse_and_refuse() {
    assert_eq!(MapTest::parse(&args(&["--no-boot"])), Ok(None), "no flags: the game's own start");
    let t = MapTest::parse(&args(&["--map-mod", "my-map", "--map-race", "dock_sprint", "--map-result", "r.txt"]))
        .unwrap()
        .unwrap();
    assert_eq!((t.folder.as_str(), t.race.as_deref(), t.at), ("my-map", Some("dock_sprint"), None));
    assert_eq!(t.result.as_deref(), Some(std::path::Path::new("r.txt")));
    let t = MapTest::parse(&args(&["--map-at", "-120.5,33,4.25,-90", "--map-mod", "m"])).unwrap().unwrap();
    assert_eq!(t.at, Some((Vec3::new(-120.5, 33.0, 4.25), -90.0)));
    for bad in [
        &["--map-mod"][..],
        &["--map-mod", "m"],
        &["--map-race", "r"],
        &["--map-mod", "M Y", "--map-race", "r"],
        &["--map-mod", "m", "--map-race", "r", "--map-at", "1,2,3,4"],
        &["--map-mod", "m", "--map-at", "1,2,3"],
        &["--map-mod", "m", "--map-at", "1,2,nan,4"],
        &["--map-mod", "m", "--map-at", "1e9,2,3,4"],
        &["--map-mod", "m", "--map-mod", "n", "--map-race", "r"],
    ] {
        assert!(MapTest::parse(&args(bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn the_studio_link_is_for_a_window_test_run() {
    let t = MapTest::parse(&args(&[
        "--map-file",
        "/d/m/.editor/run/map.obmap",
        "--map-race",
        "r",
        "--studio-link",
        "/d/m/.editor/link",
    ]))
    .unwrap()
    .unwrap();
    assert_eq!(t.link.as_deref(), Some(std::path::Path::new("/d/m/.editor/link")));
    assert_eq!(
        MapTest::parse(&args(&["--map-mod", "m", "--map-race", "r"])).unwrap().unwrap().link,
        None,
        "no flag, no link"
    );
    assert_eq!(MapTest::strip(&args(&["--studio-link", "/x", "--no-boot"])), args(&["--no-boot"]));
    for bad in [
        &["--map-mod", "m", "--map-race", "r", "--studio-link"][..],
        &["--map-mod", "m", "--map-race", "r", "--studio-link", ""],
        &["--map-mod", "m", "--map-race", "r", "--studio-link", "a", "--studio-link", "b"],
        &["--studio-link", "a"],
    ] {
        assert!(MapTest::parse(&args(bad)).is_err(), "{bad:?}");
    }
    // A headless simulation takes the link too (probe, stop).
    let t = MapTest::parse(&args(&["--map-mod", "m", "--map-race", "r", "--simulate", "--studio-link", "a"]))
        .unwrap()
        .unwrap();
    assert!(t.simulate.is_some() && t.link.is_some());
}

#[test]
fn the_focus_flags_name_a_car_and_a_clock() {
    let t = MapTest::parse(&args(&["--map-mod", "m", "--map-race", "r", "--map-car", "240SX", "--map-clock", "600"]))
        .unwrap()
        .unwrap();
    assert_eq!((t.car.as_deref(), t.clock), (Some("240SX"), Some(600.0)));
    let t = MapTest::parse(&args(&["--map-mod", "m", "--map-race", "r"])).unwrap().unwrap();
    assert_eq!((t.car, t.clock), (None, None), "without them the run is as it was");
    assert_eq!(MapTest::strip(&args(&["--map-car", "350Z", "--map-clock", "9", "--no-boot"])), args(&["--no-boot"]));
    for bad in [
        &["--map-car", "../x"][..],
        &["--map-car", "A", "--map-car", "B"],
        &["--map-clock", "0"],
        &["--map-clock", "nan"],
        &["--map-clock", "99999"],
        &["--map-clock"],
    ] {
        let mut a = vec!["--map-mod", "m", "--map-race", "r"];
        a.extend(bad);
        assert!(MapTest::parse(&args(&a)).is_err(), "{bad:?}");
    }
}

#[test]
fn a_map_file_stands_in_for_the_folder() {
    let run = "/d/maps/my-map/.editor/run/map.obmap";
    let t =
        MapTest::parse(&args(&["--map-file", run, "--map-race", "dock", "--map-result", "r.txt"])).unwrap().unwrap();
    assert_eq!((t.folder.as_str(), t.race.as_deref()), ("my-map", Some("dock")), "the run copy plays as its mod");
    assert_eq!(t.file.as_deref(), Some(std::path::Path::new(run)));
    let t = MapTest::parse(&args(&["--map-file", "/x/yard/map.obmap", "--map-at", "1,2,3,4", "--simulate-world"]))
        .unwrap()
        .unwrap();
    assert_eq!(
        (t.folder.as_str(), t.simulate.map(|s| s.mode)),
        ("yard", Some(ob_map::tools::map::sim::format::SimMode::World))
    );
    assert_eq!(MapTest::parse(&args(&["--map-mod", "m", "--map-race", "r"])).unwrap().unwrap().file, None);
    for bad in [
        &["--map-file"][..],
        &["--map-file", ""],
        &["--map-file", "a/map.obmap"],
        &["--map-file", "a/map.obmap", "--map-mod", "m", "--map-race", "r"],
        &["--map-file", "a/map.obmap", "--map-file", "b/map.obmap", "--map-race", "r"],
    ] {
        assert!(MapTest::parse(&args(bad)).is_err(), "{bad:?}");
    }
    // Studio Looks' live textures: a test run's only.
    let t = MapTest::parse(&args(&["--map-mod", "m", "--map-race", "r", "--looks-live", "/d/m/textures"]))
        .unwrap()
        .unwrap();
    assert_eq!(t.looks.as_deref(), Some(std::path::Path::new("/d/m/textures")));
    for bad in [
        &["--looks-live", "/d/m/textures"][..],
        &["--map-mod", "m", "--map-race", "r", "--looks-live", ""],
        &["--map-mod", "m", "--map-race", "r", "--looks-live", "a", "--looks-live", "b"],
    ] {
        assert!(MapTest::parse(&args(bad)).is_err(), "{bad:?}");
    }
    let a = args(&["--map-file", "-odd/map.obmap", "--map-race", "r", "--no-boot"]);
    assert_eq!(MapTest::strip(&a), args(&["--no-boot"]), "a path may start with -");
}

#[test]
fn the_simulation_flags_parse_and_refuse() {
    use ob_map::tools::map::sim::format::SimMode;
    let t =
        MapTest::parse(&args(&["--map-mod", "m", "--map-race", "r", "--simulate", "--stream", "-", "--sim-seed", "9"]))
            .unwrap()
            .unwrap();
    let run = t.simulate.unwrap();
    assert_eq!((run.mode, run.stream.as_deref(), run.seed, run.seconds), (SimMode::Race, Some("-"), 9, None));
    let t =
        MapTest::parse(&args(&["--simulate-world", "--map-mod", "m", "--map-at", "1,2,3,4", "--sim-seconds", "30"]))
            .unwrap()
            .unwrap();
    let run = t.simulate.unwrap();
    assert_eq!((run.mode, run.stream, run.seed, run.seconds), (SimMode::World, None, 1, Some(30.0)));
    assert_eq!(MapTest::parse(&args(&["--map-mod", "m", "--map-race", "r"])).unwrap().unwrap().simulate, None);
    for bad in [
        &["--simulate", "--map-mod", "m", "--map-at", "1,2,3,4"][..],
        &["--simulate-world", "--map-mod", "m", "--map-race", "r"],
        &["--simulate", "--simulate-world", "--map-mod", "m", "--map-race", "r"],
        &["--map-mod", "m", "--map-race", "r", "--stream", "x"],
        &["--simulate", "--map-mod", "m", "--map-race", "r", "--sim-seed", "-1"],
        &["--simulate", "--map-mod", "m", "--map-race", "r", "--sim-seconds", "0"],
        &["--simulate"],
    ] {
        assert!(MapTest::parse(&args(bad)).is_err(), "{bad:?}");
    }
    let a = args(&["--simulate", "--map-mod", "m", "--map-race", "r", "--stream", "-", "--sim-seed", "3"]);
    assert!(MapTest::strip(&a).is_empty());
}

#[test]
fn the_test_run_flags_are_known_to_every_build() {
    let a = args(&["--map-mod", "m", "--map-at", "-1,-2,-3,-4", "--map-result", "-r", "--no-boot"]);
    assert_eq!(MapTest::strip(&a), args(&["--no-boot"]));
    assert_eq!(ob_game::shell::command::Command::parse(&a), ob_game::shell::command::Command::Window { no_boot: true });
}

#[test]
fn a_test_race_ends_after_its_results_or_on_esc() {
    let race = MapTest { folder: "m".into(), race: Some("r".into()), ..Default::default() };
    let mut w = EndWatch::new(&race);
    assert!(!w.observe(TestView::Other, 0.0), "the start before the race");
    assert!(!w.observe(TestView::Racing { laps: 2 }, 1.0));
    let res = TestView::Results { place: 2, of: 4, time: 83.4125 };
    assert!(!w.observe(res, 90.0));
    assert!(!w.observe(res, 90.0 + RESULTS_HOLD - 0.1));
    assert!(w.observe(res, 90.0 + RESULTS_HOLD), "the results held, then the end");
    assert_eq!(w.result_line(), "finished=yes place=2 of=4 time=83.412 laps=2");
    // Enter on the results ends at once.
    let mut w = EndWatch::new(&race);
    w.observe(TestView::Racing { laps: 1 }, 0.0);
    w.observe(res, 5.0);
    assert!(w.observe(TestView::Other, 6.0));
    // Esc in the race: not finished.
    let mut w = EndWatch::new(&race);
    w.observe(TestView::Racing { laps: 3 }, 0.0);
    assert!(w.observe(TestView::Paused, 2.0));
    assert_eq!(w.result_line(), "finished=no laps=3");
    // Free roam ends on Esc only.
    let roam = MapTest { folder: "m".into(), at: Some((Vec3::ZERO, 0.0)), ..Default::default() };
    let mut w = EndWatch::new(&roam);
    assert!(!w.observe(TestView::Driving, 100.0));
    assert!(w.observe(TestView::Paused, 101.0));
    assert_eq!(w.result_line(), "drove=yes");
}

#[test]
fn the_result_line_is_written_once_whole() {
    let dir = std::env::temp_dir().join(format!("ob-map-result-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("result.txt");
    let mut w = EndWatch::new(&MapTest { race: Some("r".into()), ..Default::default() });
    w.observe(TestView::Racing { laps: 1 }, 0.0);
    w.write(Some(&path));
    w.observe(TestView::Results { place: 1, of: 1, time: 1.0 }, 1.0);
    w.write(Some(&path));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "finished=no laps=1\n");
    assert!(!dir.join("result.tmp").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
