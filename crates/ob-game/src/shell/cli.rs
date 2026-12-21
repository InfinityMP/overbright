//! The command line's dispatch: the headless modes or the window.
use crate::*;
use super::command::Command;

pub(crate) fn run(command: &Command, args: &[String]) -> Result<()> {
    // A window's start side by side (`shell::start_ahead`): its devices
    // made on threads from the moment the options are in force, its event
    // loop on this thread while the game's data loads.
    // A map editor's simulation (`--simulate`) is headless: no window, no
    // devices, no audio.
    let simulate = MAP_TEST.get().and_then(|t| t.simulate.clone().map(|r| (t.clone(), r)));
    // A headless replay (`--replay … --replay-fps`) likewise.
    let replay = MAP_TEST.get().filter(|t| t.replay_fps.is_some()).cloned();
    let window = matches!(command, Command::Window { .. }) && simulate.is_none() && replay.is_none();
    let (mut game, ahead, event_loop) = Game::new_beside(
        || window.then(super::start_ahead::StartAhead::start).flatten(),
        || {
            (window && !debug_env().headless_only).then(|| {
                let _t = ob_core::prof::span("start: event loop");
                EventLoop::new()
            })
        },
    )?;
    game.platform.ahead = ahead;
    game.loads.waits.start_part("data loaded");
    // `--prepare`: the caches a first drive needs, made ahead (no window).
    if *command == Command::Prepare {
        return super::prepare::run(&mut game);
    }
    // The harness's commands (`dev_hooks::run_command`: the scripted modes'
    // settings, then the self-tests, flows, playthrough, photo check, bench
    // or shot).
    #[cfg(feature = "dev-harness")]
    if let Some(r) = dev_hooks::run_command(&mut game, command) {
        return r;
    }
    if let Some((t, run)) = &simulate {
        return crate::enh::sim_stream::run(&mut game, t, run);
    }
    if let Some(t) = &replay {
        return crate::enh::replay::run(&mut game, t);
    }
    // 0x57ECC0: the random numbers seeded from the clock at boot, so each
    // run draws its own rivals, names and grid (headless runs keep the
    // static seed).
    let boot_seed =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64 >> 8);
    game.rng = ob_core::game_rng::GameRng::boot(boot_seed);
    // The start-up's draws come after the seed (0x57ED5C before 0x57ED7C):
    // made again on the clock's state.
    game.boot_draws();
    // `--editor`: the modding tools can be opened (docs/modding/texture-editor.md).
    if args.iter().any(|a| a == "--editor") {
        ob_menus::tools::texed::enable();
        log::info!("modding tools on: F7 opens the texture editor");
    }
    // A test run of the desktop map editor: straight onto the race's grid
    // (or the spot in free roam) with only its mod, no boot screens.
    let test = MAP_TEST.get().cloned();

    // The map editor's and Studio's test game, and scripted windowed runs
    // (`NFSU2_KEEP_RUNNING`), run in a window nobody focuses: In the
    // background is Keep running for them.
    if test.is_some() || std::env::var_os("NFSU2_KEEP_RUNNING").is_some() {
        ob_settings::extras::force_keep_running(true);
        log::info!("in the background: keep running (test or scripted run)");
    }
    if let Some(t) = &test {
        // Take over here (`--replay … --take-over`): the run's seed in place of the clock's, so the replayed
        // ticks are the run's.
        let mut take_over = match (&t.replay, t.take_over) {
            (Some(path), Some(tick)) => Some((path.clone(), tick)),
            _ => None,
        };
        // A run that does not re-simulate here (another build, other gameplay data or settings, no inputs) is
        // shown as a ghost instead, and says why (docs/modding/asset-format/runs.md, "Portable runs").
        let mut ghost_instead = None;
        if let Some((path, _)) = &take_over
            && let Some(why) = game.replay_refusal(path)
        {
            eprintln!("game: --replay {}: {why}", path.display());
            log::warn!("replay refused: {why}");
            ghost_instead = Some(path.clone());
            take_over = None;
        }
        let mut boot_seed = boot_seed;
        let mut run_header = None;
        if let Some((path, tick)) = &take_over {
            let h = game.start_feed(path, *tick)?;
            boot_seed = h.seed;
            run_header = Some(h);
            game.rng = ob_core::game_rng::GameRng::boot(boot_seed);
            game.boot_draws();
        }
        // A run's own car (`car=`) is the take-over's car, not the profile's.
        let mut own = t.clone();
        if let Some(h) = run_header.as_ref().filter(|h| own.car.is_none() && !h.car.is_empty()) {
            own.car = Some(h.car.clone());
        }
        if let Some(h) = run_header.as_ref().filter(|h| own.car.is_none() && own.garage.is_none() && !h.garage.is_empty()) {
            own.garage = ob_map::tools::map::sim::portable::Garage::decode(&h.garage).ok();
        }
        let t = &own;
        game.start_map_test(t)?;
        if let Some(path) = &t.record {
            game.start_recording(t, path, boot_seed)?;
        }
        if take_over.is_some() {
            // The feed counts the run's ticks on a recording: one that writes nothing when none was asked for.
            if game.recorder.is_none() {
                game.start_quiet_recording(t)?;
            }
            game.feed_prefix(run_header.as_ref().expect("the run's header"))?;
        }
        game.start_telemetry(t)?;
        if let Some(path) = t.ghost.as_ref().or(ghost_instead.as_ref()) {
            game.start_ghost(t, path)?;
        }
        if ghost_instead.is_some() {
            game.hud_state.toast = Some(("RUN NOT RE-SIMULATED - SHOWN AS A GHOST".into(), game.now() + 6000.0));
        }
    } else if matches!(command, Command::Window { .. }) && ob_assets::qol::setup::is_test_set(&game.game_data.root) {
        // A generated test set has no menus (docs/developing/checks.md, "The test city"): straight onto its grid.
        game.start_test_set()?;
    } else if !matches!(command, Command::Window { no_boot: true }) {
        // The boot screens first (0x4D9580), unless asked to skip them.
        let _t = ob_core::prof::span("start: boot screen");
        game.mode = game.boot_screen(BootStep::Blank);
    }
    // Online play, only when the launcher (or the environment) asked for it.
    game.online_net_start();
    game.trials_start();
    game.infinity_start();
    // The window reads the real controllers too (hot-plug through gilrs).
    let t = ob_core::prof::span("start: controllers");
    game.platform.pads = ob_pad::pad::host::Host::new(true);
    drop(t);
    game.apply_pad_maps();
    // Development guard: with NFSU2_HEADLESS_ONLY set (the developers' and the
    // check scripts' runs), never open a window or the audio device, so a
    // mistyped or missing mode can't play on the desktop.
    if debug_env().headless_only {
        anyhow::bail!("NFSU2_HEADLESS_ONLY is set: not opening a window (args {args:?})");
    }
    // The game files' SHA-256 fingerprint on a background thread
    // (logged, a warning for an unknown or modified edition; kept for
    // crash reports and the Mark Spot report).
    ob_core::fingerprint::start(game.game_data.root.clone(), ob_assets::game_assets::log_report);
    // The game start's PC_Loading (0x57FF20 → 0x57FF95), under the
    // 200 ms rule ([`BootLoading`]).
    game.loads.boot_loading = Some(BootLoading::new(now_ms(game.pacing.started)));
    let event_loop = match event_loop {
        Some(made) => made?,
        None => EventLoop::new()?,
    };
    event_loop.set_control_flow(ControlFlow::Poll);
    // 1 ms timer resolution while the game runs (Windows; the
    // frame limiter's sleeps), released when the loop ends.
    let _timer = ob_core::platform::timer::TimerResolution::one_ms();
    match &test {
        Some(t) => run_test_loop(event_loop, &mut game, t)?,
        None => event_loop.run_app(&mut game)?,
    }
    game.exit();
    Ok(())
}

/// A test run the desktop map editor starts (docs/modding/map-editor.md, "Test
/// race"): `--map-mod <folder>` or `--map-file <path>` with `--map-race
/// <id>` or `--map-at x,y,z,heading`, and `--map-result <file>`. All opt-in: without them the
/// start is the game's own. Such a run applies only that mod (never
/// `enabled.txt`), skips the boot screens and menus, lets go of the loaded
/// career save (nothing is saved), and ends when the race ends or on Esc.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapTest {
    /// The mod's folder under `<data>/maps` (with `--map-file`: the name
    /// the run knows the file's mod by, `store::folder_of_file`).
    pub folder: String,
    /// `--map-file`: the mod is read from this file instead of the folder
    /// (the editor's run copy of unsaved changes).
    pub file: Option<std::path::PathBuf>,
    /// The custom race to race, straight onto its grid.
    pub race: Option<String>,
    /// Free roam from this spot (world x, y, z; heading in degrees around
    /// +z from +x, the map mod format's convention).
    pub at: Option<(Vec3, f32)>,
    /// Where the run's result line is written.
    pub result: Option<std::path::PathBuf>,
    /// `--simulate` (with `--map-race`) or `--simulate-world` (with
    /// `--map-at`): the run headless, streamed (`enh::sim_stream`).
    pub simulate: Option<crate::enh::sim_stream::SimRun>,
    /// `--looks-live <folder>`: Studio Looks' live textures, the mod's
    /// `<folder>/world` and `<folder>/car`, before every other pack and
    /// watched whatever Reload Packs When Changed says
    /// (docs/modding/studio-looks.md). A test run's only.
    pub looks: Option<std::path::PathBuf>,
    /// `--studio-link <folder>`: Studio's link to this window run
    /// (`tools::map::link`): it takes commands (apply the mod again, start
    /// over) between frames and says it is alive. A window test run's only.
    pub link: Option<std::path::PathBuf>,
    /// `--map-car <name>`: the car of the run (else the save's or the first
    /// Quick Race car).
    pub car: Option<String>,
    /// The player's car as the run being replayed raced it (its header's `garage=`): started in place of the profile's.
    pub garage: Option<ob_map::tools::map::sim::portable::Garage>,
    /// `--map-clock <seconds>`: the world clock the run starts at (sets the
    /// time of day and the weather as the game's cycle has them then).
    pub clock: Option<f32>,
    /// `--map-mem-cap <MiB>`: the run stops itself (and says so over the link) when its resident memory passes this
    /// (Linux; elsewhere not measured). Studio starts its runs with one.
    pub mem_cap: Option<u64>,
    /// `--record <file>`: the window run writes its run file there as it is driven (`enh::sim_stream`).
    pub record: Option<std::path::PathBuf>,
    /// `--ghost <file>`: a recorded run shown as a see-through car in the window run (`enh::ghost`); off unless asked.
    pub ghost: Option<std::path::PathBuf>,
    /// `--run-channels drive,hash`: the run file's opt-in channels (a simulation's or a recording's).
    pub channels: ob_world::stream::Channels,
    /// `--telemetry <port>`: each tick's channels as a JSON line over UDP to this machine's port (a local address
    /// only; off unless asked, and the run is the same with it on).
    pub telemetry: Option<std::net::SocketAddr>,
    /// `--replay <file>`: a recorded run's inputs drive the player's car (`enh::replay`); off unless asked.
    pub replay: Option<std::path::PathBuf>,
    /// `--replay-fps <n>`: the replay headless at `n` frames a second, its run file written to `--stream <file>`.
    pub replay_fps: Option<f32>,
    /// `--take-over <tick>`: the window's run from that tick of the replayed run, the player driving from there.
    pub take_over: Option<u64>,
    /// The headless replay's run file (`--stream`).
    pub replay_stream: Option<String>,
}

impl MapTest {
    /// The headless replay's run file.
    pub fn stream_path(&self) -> Option<String> {
        self.replay_stream.clone()
    }
}

/// The test-run flags; each takes one value.
pub(crate) const MAP_FLAGS: [&str; 20] = [
    "--replay",
    "--replay-fps",
    "--take-over",
    "--telemetry",
    "--record",
    "--ghost",
    "--run-channels",
    "--map-mod",
    "--map-file",
    "--map-race",
    "--map-at",
    "--map-result",
    "--stream",
    "--sim-seed",
    "--sim-seconds",
    "--looks-live",
    "--studio-link",
    "--map-car",
    "--map-clock",
    "--map-mem-cap",
];

/// `--language <name>`: the text language for this run (the file
/// `LANGUAGES/<name>.bin`; `qol::setup::choose_language`).
pub(crate) const LANGUAGE_FLAG: &str = "--language";

/// The language `--language` names, if given: a usage error for a missing
/// or malformed name or a flag given twice.
pub fn language_arg(args: &[String]) -> std::result::Result<Option<String>, String> {
    let mut found = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == LANGUAGE_FLAG {
            let v = args.get(i + 1).ok_or_else(|| format!("{LANGUAGE_FLAG} needs a language name"))?;
            if !ob_settings::qol::language::valid_language_name(v) {
                return Err(format!("{LANGUAGE_FLAG}: `{v}` is not a language name (letters and digits, like German)"));
            }
            if found.replace(v.clone()).is_some() {
                return Err(format!("{LANGUAGE_FLAG} given twice"));
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    Ok(found)
}

/// The language this run was asked for (`startup` sets it from
/// `--language`).
pub(crate) static LANGUAGE_ARG: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The simulation's switches (no value).
pub(crate) const SIM_SWITCHES: [&str; 2] = ["--simulate", "--simulate-world"];

/// The test run this process was started for (`startup` sets it).
pub(crate) static MAP_TEST: std::sync::OnceLock<MapTest> = std::sync::OnceLock::new();

impl MapTest {
    /// The test run the command line asks for: None without any of the
    /// flags; a usage error for a flag without its value, a malformed
    /// spot, a folder or race id the map format would refuse, or a
    /// combination that names no run.
    pub fn parse(args: &[String]) -> std::result::Result<Option<MapTest>, String> {
        let mut t = MapTest::default();
        let (mut folder, mut file, mut seen) = (None, None::<std::path::PathBuf>, false);
        let (mut mode, mut stream, mut seed, mut seconds) = (None, None, None, None);
        let mut channels = None;
        let mut i = 0;
        while i < args.len() {
            let flag = args[i].as_str();
            if SIM_SWITCHES.contains(&flag) {
                seen = true;
                let m = if flag == "--simulate" {
                    ob_map::tools::map::sim::format::SimMode::Race
                } else {
                    ob_map::tools::map::sim::format::SimMode::World
                };
                if mode.replace(m).is_some() {
                    return Err("--simulate / --simulate-world given twice".into());
                }
                i += 1;
            } else if MAP_FLAGS.contains(&flag) {
                seen = true;
                let v = args.get(i + 1).ok_or_else(|| format!("{flag} needs a value"))?.clone();
                let twice = |set: bool| if set { Err(format!("{flag} given twice")) } else { Ok(()) };
                match flag {
                    "--map-mod" => {
                        twice(folder.is_some())?;
                        if !ob_map::tools::map::format::valid_id(&v) {
                            return Err(format!("--map-mod: `{v}` is not a map mod folder name (a-z, 0-9, - and _)"));
                        }
                        folder = Some(v);
                    }
                    "--map-file" => {
                        twice(file.is_some())?;
                        if v.is_empty() {
                            return Err("--map-file needs a path".into());
                        }
                        file = Some(v.into());
                    }
                    "--map-race" => {
                        twice(t.race.is_some())?;
                        if !ob_map::tools::map::format::valid_id(&v) {
                            return Err(format!("--map-race: `{v}` is not a race id"));
                        }
                        t.race = Some(v);
                    }
                    "--map-at" => {
                        twice(t.at.is_some())?;
                        t.at = Some(parse_spot(&v).ok_or_else(|| format!("--map-at: `{v}` is not x,y,z,heading"))?);
                    }
                    "--stream" => {
                        twice(stream.is_some())?;
                        stream = Some(v);
                    }
                    "--sim-seed" => {
                        twice(seed.is_some())?;
                        seed = Some(v.parse::<u64>().map_err(|_| format!("--sim-seed: `{v}` is not a number"))?);
                    }
                    "--looks-live" => {
                        twice(t.looks.is_some())?;
                        if v.is_empty() {
                            return Err("--looks-live needs a folder".into());
                        }
                        t.looks = Some(v.into());
                    }
                    "--studio-link" => {
                        twice(t.link.is_some())?;
                        if v.is_empty() {
                            return Err("--studio-link needs a folder".into());
                        }
                        t.link = Some(v.into());
                    }
                    "--map-car" => {
                        twice(t.car.is_some())?;
                        if !ob_map::tools::map::link::valid_car(&v) {
                            return Err(format!("--map-car: `{v}` is not a car name"));
                        }
                        t.car = Some(v);
                    }
                    "--map-clock" => {
                        twice(t.clock.is_some())?;
                        let n = v.parse::<f32>().ok().filter(|n| ob_map::tools::map::link::Focus { car: None, clock: Some(*n) }.valid());
                        t.clock = Some(n.ok_or_else(|| format!("--map-clock: `{v}` is not 1..{} seconds", ob_map::tools::map::link::MAX_CLOCK))?);
                    }
                    "--map-mem-cap" => {
                        twice(t.mem_cap.is_some())?;
                        let n = v.parse::<u64>().ok().filter(|n| (256..=1_048_576).contains(n));
                        t.mem_cap = Some(n.ok_or_else(|| format!("--map-mem-cap: `{v}` is not 256..1048576 MiB"))?);
                    }
                    "--record" => {
                        twice(t.record.is_some())?;
                        if v.is_empty() {
                            return Err("--record needs a file".into());
                        }
                        t.record = Some(v.into());
                    }
                    "--telemetry" => {
                        twice(t.telemetry.is_some())?;
                        t.telemetry = Some(ob_map::tools::map::sim::live::parse_target(&v)?);
                    }
                    "--ghost" => {
                        twice(t.ghost.is_some())?;
                        if v.is_empty() {
                            return Err("--ghost needs a run file".into());
                        }
                        t.ghost = Some(v.into());
                    }
                    "--replay" => {
                        twice(t.replay.is_some())?;
                        if v.is_empty() {
                            return Err("--replay needs a run file".into());
                        }
                        t.replay = Some(v.into());
                    }
                    "--replay-fps" => {
                        twice(t.replay_fps.is_some())?;
                        let n = v.parse::<f32>().ok().filter(|n| (1.0..=1000.0).contains(n));
                        t.replay_fps = Some(n.ok_or_else(|| format!("--replay-fps: `{v}` is not 1..1000 frames a second"))?);
                    }
                    "--take-over" => {
                        twice(t.take_over.is_some())?;
                        t.take_over = Some(v.parse::<u64>().map_err(|_| format!("--take-over: `{v}` is not a tick"))?);
                    }
                    "--run-channels" => {
                        twice(channels.is_some())?;
                        channels = Some(ob_world::stream::Channels::parse(&v)?);
                    }
                    "--sim-seconds" => {
                        twice(seconds.is_some())?;
                        let n = v.parse::<f32>().ok().filter(|n| n.is_finite() && *n > 0.0 && *n <= 86_400.0);
                        seconds = Some(n.ok_or_else(|| format!("--sim-seconds: `{v}` is not 0..86400 seconds"))?);
                    }
                    _ => {
                        twice(t.result.is_some())?;
                        t.result = Some(v.into());
                    }
                }
                i += 2;
            } else {
                i += 1;
            }
        }
        if !seen {
            return Ok(None);
        }
        match (folder, file) {
            (Some(_), Some(_)) => return Err("--map-mod and --map-file cannot be used together".into()),
            (Some(f), None) => t.folder = f,
            (None, Some(p)) => {
                t.folder = ob_map::tools::map::store::folder_of_file(&p);
                t.file = Some(p);
            }
            (None, None) => {
                return Err(
                    "--map-race, --map-at, --map-result, --ghost, --simulate, --looks-live and --studio-link need --map-mod <folder> or \
                     --map-file <path>"
                        .into(),
                );
            }
        }
        match (&t.race, &t.at) {
            (None, None) => {
                return Err("--map-mod / --map-file need --map-race <id> or --map-at x,y,z,heading".into());
            }
            (Some(_), Some(_)) => return Err("--map-race and --map-at cannot be used together".into()),
            _ => {}
        }
        use ob_map::tools::map::sim::format::SimMode;
        if channels.is_some() && mode.is_none() && t.record.is_none() {
            return Err("--run-channels needs --simulate, --simulate-world or --record".into());
        }
        if t.record.is_some() && mode.is_some() {
            return Err("--record is for the window's run; a simulation writes its file with --stream".into());
        }
        if t.ghost.is_some() && mode.is_some() {
            return Err("--ghost is for the window's run; a simulation has no ghost".into());
        }
        t.channels = channels.unwrap_or_default();
        // A replay: headless at a rate (its file to --stream), or the window's run taken over at a tick.
        match (&t.replay, t.replay_fps, t.take_over) {
            (None, None, None) => {}
            (None, ..) => return Err("--replay-fps and --take-over need --replay <run>".into()),
            (Some(_), None, None) => return Err("--replay needs --replay-fps <n> (headless) or --take-over <tick>".into()),
            (Some(_), Some(_), Some(_)) => return Err("--replay-fps and --take-over cannot be used together".into()),
            _ if mode.is_some() => return Err("--replay is a run of its own; it cannot be simulated".into()),
            (Some(_), Some(_), None) => {
                if t.record.is_some() || t.ghost.is_some() {
                    return Err("a headless replay writes its run to --stream; --record and --ghost are the window's".into());
                }
                t.replay_stream = Some(stream.ok_or("--replay-fps needs --stream <file>")?);
                if seed.is_some() || seconds.is_some() {
                    return Err("a replay takes its seed and length from the run".into());
                }
                return Ok(Some(t));
            }
            (Some(_), None, Some(_)) => {}
        }
        match mode {
            None if stream.is_some() || seed.is_some() || seconds.is_some() => {
                Err("--stream, --sim-seed and --sim-seconds need --simulate or --simulate-world".into())
            }
            None => Ok(Some(t)),
            Some(SimMode::Race) if t.race.is_none() => Err("--simulate needs --map-race <id>".into()),
            Some(SimMode::World) if t.at.is_none() => Err("--simulate-world needs --map-at x,y,z,heading".into()),
            Some(mode) => {
                t.simulate = Some(crate::enh::sim_stream::SimRun { mode, stream, seed: seed.unwrap_or(1), seconds });
                Ok(Some(t))
            }
        }
    }

    /// The command line without the test-run flags and their values (the
    /// unknown-flag check sees the rest; a spot's value may start with `-`).
    pub fn strip(args: &[String]) -> Vec<String> {
        let mut out = Vec::with_capacity(args.len());
        let mut i = 0;
        while i < args.len() {
            if MAP_FLAGS.contains(&args[i].as_str()) || args[i] == LANGUAGE_FLAG {
                i += 2;
            } else if SIM_SWITCHES.contains(&args[i].as_str()) {
                i += 1;
            } else {
                out.push(args[i].clone());
                i += 1;
            }
        }
        out
    }
}

/// `x,y,z,heading`, all finite and within the map format's range.
fn parse_spot(s: &str) -> Option<(Vec3, f32)> {
    let v: Vec<f32> = s.split(',').map(|p| p.trim().parse::<f32>().ok()).collect::<Option<_>>()?;
    let ok = |x: f32| x.is_finite() && x.abs() <= ob_map::tools::map::format::MAX_COORD;
    match v[..] {
        [x, y, z, h] if ok(x) && ok(y) && ok(z) && h.is_finite() => Some((Vec3::new(x, y, z), h)),
        _ => None,
    }
}

/// What the test run's window shows, as the end watch reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TestView {
    /// Racing (the start scene and countdown included), with the laps.
    Racing { laps: u32 },
    /// The race's results: the player's place among `of`, and time.
    Results { place: usize, of: usize, time: f32 },
    /// The pause menu (Esc), in a race or in free roam.
    Paused,
    /// Free roam.
    Driving,
    /// Anything else (a menu the run has no use for).
    Other,
}

/// How long the results stay up before the run ends by itself.
pub const RESULTS_HOLD: f32 = 8.0;

/// The test run's end: when to stop and what the result line says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EndWatch {
    pub(crate) race: bool,
    pub(crate) laps: u32,
    pub(crate) raced: bool,
    /// The results: (place, of, time) and the clock they opened at.
    pub(crate) results: Option<((usize, usize, f32), f32)>,
    /// The line written (once).
    pub(crate) line: Option<String>,
}

impl EndWatch {
    pub fn new(t: &MapTest) -> EndWatch {
        EndWatch { race: t.race.is_some(), ..Default::default() }
    }

    /// One look at the window at `clock` seconds; true: end the run.
    pub fn observe(&mut self, view: TestView, clock: f32) -> bool {
        match view {
            TestView::Racing { laps } => {
                (self.raced, self.laps) = (true, laps);
                false
            }
            TestView::Results { place, of, time } => {
                let opened = *self.results.get_or_insert(((place, of, time), clock));
                clock - opened.1 >= RESULTS_HOLD
            }
            TestView::Paused => true,
            TestView::Driving => false,
            // The results left (Enter) or a menu after them: done.
            TestView::Other => self.results.is_some() || (self.race && self.raced),
        }
    }

    /// The result line: `finished=yes place=1 of=4 time=83.412 laps=2`,
    /// `finished=no laps=2` for a race left early, `drove=yes` after a
    /// free-roam run.
    pub fn result_line(&self) -> String {
        match (self.race, self.results) {
            (false, _) => "drove=yes".into(),
            (true, Some(((place, of, time), _))) => {
                format!("finished=yes place={place} of={of} time={time:.3} laps={}", self.laps)
            }
            (true, None) => format!("finished=no laps={}", self.laps),
        }
    }

    /// Write the result line once (through a temporary file, so the
    /// editor never reads half a line).
    pub fn write(&mut self, path: Option<&std::path::Path>) {
        if self.line.is_some() {
            return;
        }
        let line = self.result_line();
        log::info!("map test: {line}");
        if let Some(p) = path {
            let tmp = p.with_extension("tmp");
            let r = std::fs::write(&tmp, format!("{line}\n")).and_then(|()| std::fs::rename(&tmp, p));
            if let Err(e) = r {
                log::warn!("map test: result not written to {}: {e}", p.display());
            }
        }
        self.line = Some(line);
    }
}

impl Game {
    /// The test run's view of the game now.
    pub fn test_view(&self) -> TestView {
        match &self.mode {
            Mode::Race(r) => TestView::Racing { laps: r.laps },
            Mode::Explore => TestView::Driving,
            Mode::Menu(Menu::Results(r, _)) => {
                let p = r.player.unwrap_or(0);
                TestView::Results { place: p + 1, of: r.rows.len(), time: r.rows.get(p).map_or(0.0, |row| row.2) }
            }
            Mode::Menu(Menu::Icons(_, MenuKind::RacePause | MenuKind::ExplorePause)) => TestView::Paused,
            Mode::Menu(_) => TestView::Other,
        }
    }
}

/// The window's handler for a test run: the game's own, and after each
/// turn of the loop a look whether the run is over.
struct TestLoop<'a> {
    game: &'a mut Game,
    watch: EndWatch,
    test: MapTest,
    /// Studio's link (`--studio-link`; none otherwise).
    link: Option<super::studio_link::Link>,
    result: Option<std::path::PathBuf>,
    clock: std::time::Instant,
}

impl ApplicationHandler for TestLoop<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.game.resumed(event_loop);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.game.window_event(event_loop, id, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.watch.observe(self.game.test_view(), self.clock.elapsed().as_secs_f32()) {
            self.watch.write(self.result.as_deref());
            event_loop.exit();
            return;
        }
        // Between two frames, never inside a tick: what Studio sent.
        if let Some(l) = self.link.as_mut()
            && l.poll(self.game, &mut self.test, &mut self.watch)
        {
            // Studio asked the run to end.
            self.watch.write(self.result.as_deref());
            event_loop.exit();
            return;
        }
        self.game.about_to_wait(event_loop);
    }
}

/// Run the event loop for a test run; the result line written at its end
/// (also when the window was closed).
fn run_test_loop(event_loop: EventLoop<()>, game: &mut Game, t: &MapTest) -> Result<()> {
    let link = t.link.clone().map(|d| super::studio_link::Link::new(d).with_cap(t.mem_cap));
    let mut h = TestLoop { game, watch: EndWatch::new(t), test: t.clone(), link, result: t.result.clone(), clock: std::time::Instant::now() };
    let r = event_loop.run_app(&mut h);
    h.game.end_recording("quit");
    h.watch.write(t.result.as_deref());
    Ok(r?)
}
