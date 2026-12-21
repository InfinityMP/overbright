//! The desktop map editor's simulation (docs/modding/map-editor.md, "Simulate"):
//! `--map-mod <folder> --map-race <id> --simulate` (or `--map-file <path>`
//! for the editor's run copy) races the custom race
//! with the AI driving every car, the player's slot included (the AI racer
//! controller that drives the player's car past the line, `Autopilot`,
//! here from the grid); `--map-at x,y,z,heading --simulate-world` runs
//! free roam from the spot with its traffic and street racers, the
//! player's car parked. No window and no audio device are opened. Each
//! tick's cars and the race's events go to `--stream <file>` (`-` or no
//! flag: standard output) in the editor's stream format
//! (`ob_map::tools::map::sim::format`). The run is deterministic for its seed
//! (`--sim-seed`, default 1). It ends at the race's results, after
//! `--sim-seconds` (default 900 for a race, 120 in free roam), or when
//! standard input reads `quit`. Nothing is saved.
use crate::*;
use ob_world::ai::autopilot::Autopilot;

use ob_map::tools::map::sim::format::{Header, SimMode, VERSION};
use ob_world::stream::{Channels, StreamIn, Streamer, WorldView};

/// One update of the original's 60 fps cadence, ns.
const TICK_NS: u64 = 1_000_000_000 / 60;

/// A run file being written by the window's test run.
pub(crate) struct Recorder {
    pub(crate) out: Streamer<Box<dyn std::io::Write>>,
    mode: SimMode,
}

/// What the run is asked for (`shell::cli::MapTest`'s simulate part).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SimRun {
    pub(crate) mode: SimMode,
    /// None or `-`: standard output.
    pub(crate) stream: Option<String>,
    pub(crate) seed: u64,
    pub(crate) seconds: Option<f32>,
}

/// `quit` on standard input (a thread reads it; nothing else is read).
fn quit_watch() -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let f = flag.clone();
    let _ = std::thread::Builder::new().name("sim stdin".into()).spawn(move || {
        let mut line = String::new();
        while std::io::stdin().read_line(&mut line).is_ok_and(|n| n > 0) {
            if line.trim() == "quit" {
                f.store(true, std::sync::atomic::Ordering::Relaxed);
                return;
            }
            line.clear();
        }
    });
    flag
}
/// The gameplay settings that are not native, as a run file's header words them (`settings=`; empty: all native):
/// the ones the simulation reads and a player can set (Traffic Density, Free Nitrous Purge, Outrun Road Gap).
pub(crate) fn gameplay_settings(kb_steer: u8) -> String {
    let mut v: Vec<&str> = Vec::new();
    match ob_settings::qol::traffic_density() {
        0 => {}
        1 => v.push("traffic-more"),
        _ => v.push("traffic-dense"),
    }
    if ob_settings::qol::free_purge() {
        v.push("free-purge");
    }
    if ob_settings::qol::outrun_road_gap() {
        v.push("outrun-gap");
    }
    // Keyboard Steering ramps the steer after the run's inputs were taken (`Game::kb_steer_controls`), so a run
    // driven with it steers differently without it (and the other way round).
    match kb_steer {
        0 => {}
        1 => v.push("kb-steer-1"),
        _ => v.push("kb-steer-2"),
    }
    v.join("+")
}

/// What this game has to compare with a run's header (`ob_map::tools::map::sim::portable::check`).
pub(crate) fn portable_here(kb_steer: u8) -> ob_map::tools::map::sim::portable::Here {
    ob_map::tools::map::sim::portable::Here { data: ob_assets::mod_packs::gameplay::data_hash(), settings: gameplay_settings(kb_steer) }
}

impl Game {
    /// What the stream reads of the game at the end of a tick (borrowed; nothing in it changes). With the hash
    /// channel on, the root hash over every part of the world as well ([`Game::root_hash`], in every build).
    pub(crate) fn stream_in(&self, channels: Channels) -> StreamIn<'_> {
        let drive = self.sim.drive.as_ref();
        let world = match &self.mode {
            Mode::Race(race) => WorldView::Race { race, drive },
            Mode::Explore => WorldView::Roam {
                drive,
                traffic: self.sim.traffic.as_ref(),
                street: self.sim.encounters.iter().flat_map(|e| e.cars.iter().map(|c| (&*c.car, &c.state))).collect(),
            },
            Mode::Menu(m) => WorldView::Menu {
                results: matches!(m, Menu::Results(..)),
                race: self.sim.paused_race.as_ref().or(self.sim.replay.as_ref()),
            },
        };
        let root = channels.hash.then(|| self.root_hash());
        StreamIn { world, sound: self.audio.is_some(), root }
    }

    /// What the state hash reads of the game (`ob_world::state_hash`): the same view a bare `ob_world::World` gives
    /// of the same state. The race is the one the world holds (running, paused, or over at its results); free
    /// roam's traffic and encounters count only when no race is held.
    pub(crate) fn state_view(&self) -> ob_world::state_hash::StateView<'_> {
        let race = match &self.mode {
            Mode::Race(race) => Some(race),
            Mode::Menu(_) => self.sim.paused_race.as_ref().or(self.sim.replay.as_ref()),
            Mode::Explore => None,
        };
        let roam = race.is_none();
        ob_world::state_hash::StateView {
            rng: self.rng.0,
            drive: self.sim.drive.as_ref(),
            race,
            scene_frame: self.sim.scene.as_ref().map(|s| s.frame),
            roam_traffic: if roam { self.sim.traffic.as_ref() } else { None },
            roam_encounters: if roam { self.sim.encounters.as_ref() } else { None },
        }
    }

    /// The root hash of the game's world now (`ob_world::state_hash::root_of`): the run file's `H` root column.
    pub(crate) fn root_hash(&self) -> u64 {
        ob_world::state_hash::root_of(&self.state_view())
    }

    /// The player's slot driven by the AI racer controller from the grid
    /// (once the race and its routes are there).
    fn sim_autopilot(&mut self) {
        if let (Mode::Race(r), Some(d)) = (&mut self.mode, self.sim.drive.as_ref())
            && r.autopilot.is_none()
            && let Some(routes) = r.racers.ai_routes.as_ref()
        {
            let drift = d.car.car_type.handling.race.drift();
            let mut a = Autopilot::new(d, routes, drift);
            a.racing = true;
            r.autopilot = Some(a);
        }
    }

    /// The run file's first line for the run `t` has just started.
    fn run_header(&self, t: &crate::shell::cli::MapTest, mode: SimMode, seed: u64, channels: Channels) -> Header {
        let mut header = Header {
            version: VERSION,
            schema: channels.schema().into(),
            mode,
            seed,
            hash_every: if channels.hash { 1 } else { 0 },
            math: ob_map::tools::map::sim::format::MATH,
            build: ob_map::tools::map::sim::portable::build().into(),
            data: ob_assets::mod_packs::gameplay::data_hash(),
            settings: gameplay_settings(self.settings.enh.pad.kb_steer),
            rules: self.session_rules.is_on(),
            inputs: channels.inputs,
            ..Default::default()
        };
        // What a replay starts the same run with (the inputs channel's; a file without it is as it was).
        if channels.inputs {
            header.car = t.car.clone().unwrap_or_default();
            // No car named: the car it is raced with (the profile's, or the first Quick Race car), so a replay on
            // another PC starts it (a recorded run has the profile let go: its tuning and hydraulics are the defaults).
            if t.car.is_none()
                && let Some(car) = &self.quick.car
            {
                let (parts, perf) = self.quick.parts.as_ref().map_or_else(Default::default, |(p, f)| {
                    (p.iter().map(|(&s, &h)| (s, h)).collect(), f.iter().copied().collect())
                });
                header.garage = ob_map::tools::map::sim::portable::Garage { car: car.clone(), parts, perf }.encode();
            }
            header.clock = t.clock;
            header.at = t.at;
        }
        if let Some(id) = &t.race
            && let Mode::Race(r) = &self.mode
        {
            header.race = id.clone();
            header.track = self.sim.map_race.as_ref().map_or(0, |m| m.track);
            header.laps = r.laps;
            header.checkpoints = r.route.checkpoints.len() as u32;
        }
        header
    }

    /// `--record <file>`: the window's test run writes its run file as it is driven, a frame per update
    /// (`record_tick`; the same file as a simulation's, the player's slot driven by its player).
    pub(crate) fn start_recording(&mut self, t: &crate::shell::cli::MapTest, path: &std::path::Path, seed: u64) -> Result<()> {
        self.start_recording_with(t, path, seed, None)
    }

    /// [`Self::start_recording`] for a verified time trial: `trial` is the route's track number and the `attempt=` word of its header
    /// (`trials::start`).
    pub(crate) fn start_recording_with(
        &mut self,
        t: &crate::shell::cli::MapTest,
        path: &std::path::Path,
        seed: u64,
        trial: Option<(u16, String)>,
    ) -> Result<()> {
        // A verified session's runs always carry their inputs.
        let channels = self.session_rules.channels(t.channels);
        let file = std::fs::File::create(path).with_context(|| format!("--record {}", path.display()))?;
        let mut s = Streamer::with_channels(Box::new(std::io::LineWriter::new(file)) as Box<dyn std::io::Write>, channels)
            .with_telemetry(t.telemetry)?;
        s.windowed = true;
        let mode = if t.race.is_some() { SimMode::Race } else { SimMode::World };
        let mut header = self.run_header(t, mode, seed, channels);
        if let Some((track, attempt)) = trial {
            header.track = track;
            header.attempt = attempt;
        }
        s.header(header)?;
        self.recorder = Some(Recorder { out: s, mode });
        Ok(())
    }

    /// `--telemetry <port>` without `--record`: the window's run sends its lines and writes no file (a recording
    /// that is open sends them itself). Also after a restart, which ended the recording.
    pub(crate) fn start_telemetry(&mut self, t: &crate::shell::cli::MapTest) -> Result<()> {
        if t.telemetry.is_none() || self.recorder.is_some() {
            return Ok(());
        }
        let channels = self.session_rules.channels(t.channels);
        let mut s = Streamer::with_channels(Box::new(std::io::sink()) as Box<dyn std::io::Write>, channels)
            .with_telemetry(t.telemetry)?;
        s.windowed = true;
        let mode = if t.race.is_some() { SimMode::Race } else { SimMode::World };
        self.recorder = Some(Recorder { out: s, mode });
        Ok(())
    }

    /// A recording that writes nothing (a take-over without `--record`): the replay's feed counts its ticks.
    pub(crate) fn start_quiet_recording(&mut self, t: &crate::shell::cli::MapTest) -> Result<()> {
        let c = Channels { inputs: true, ..t.channels };
        let mut s = Streamer::with_channels(Box::new(std::io::sink()) as Box<dyn std::io::Write>, c).with_telemetry(t.telemetry)?;
        s.windowed = true;
        let mode = if t.race.is_some() { SimMode::Race } else { SimMode::World };
        self.recorder = Some(Recorder { out: s, mode });
        Ok(())
    }

    /// After each update (`advance_tick`): the recording's frame. Reads the game, changes nothing in it; a
    /// recording that cannot be written stops with a log line, the run goes on.
    pub(crate) fn record_tick(&mut self, dt: f32) {
        let Some(mut rec) = self.recorder.take() else { return };
        let r = rec.out.step(&self.stream_in(rec.out.channels), rec.mode, dt);
        // What the tick noted and no frame took (a tick that wrote nothing) is not the next tick's.
        rec.out.input = None;
        rec.out.marks = 0;
        match r {
            Ok(None) => self.recorder = Some(rec),
            Ok(Some(why)) => {
                let _ = rec.out.end(why);
            }
            Err(e) => log::warn!("record: stopped: {e:#}"),
        }
    }

    /// Close the recording (the run was left, restarted or the window closed); nothing when none is open.
    pub(crate) fn end_recording(&mut self, why: &str) {
        if let Some(mut rec) = self.recorder.take() {
            let _ = rec.out.end(why);
        }
    }

    /// Run the simulation `t` asks for into `out`; `quit` stops it early.
    /// Returns why it ended.
    pub(crate) fn simulate<W: std::io::Write>(
        &mut self,
        t: &crate::shell::cli::MapTest,
        run: &SimRun,
        out: &mut Streamer<W>,
        quit: &dyn Fn() -> bool,
    ) -> Result<&'static str> {
        // The run's random numbers from its seed (0x57ECC0's boot seed),
        // and the start-up's draws after it, as a game start.
        self.rng = ob_core::game_rng::GameRng::boot(run.seed);
        self.boot_draws();
        self.start_map_test(t)?;
        out.header(self.run_header(t, run.mode, run.seed, out.channels))?;
        let limit = run.seconds.unwrap_or(if run.mode == SimMode::Race { 900.0 } else { 120.0 });
        anyhow::ensure!(self.sim.drive.is_some(), "the run has no car on the road");
        // The run is the world's alone (`ob_world::world_loop`): in a race the player's slot on the AI racer
        // controller; in free roam its traffic and street racers, with no career (the map test lets the save go).
        self.sim_autopilot();
        let input = self.world_loop_input();
        self.on_world(|game, world, clock| {
            let side = &mut crate::enh::side::GameSide { game, sound: false };
            ob_world::world_loop::run_beside(world, clock, &input, out, TICK_NS, limit, quit, side)
        })
    }
}

impl Game {
    /// A headless run `f` on the race or free roam the game has set up, handed over as an `ob_world::World` with the
    /// game's collision stamps, beside the game and its tick clock; the world's state is given back after (a race
    /// that is over as the results' race, as `finish_race` keeps it).
    pub(crate) fn on_world<R>(
        &mut self,
        f: impl FnOnce(&mut Game, &mut ob_world::World, &mut ob_core::frame_clock::TickClock) -> R,
    ) -> R {
        let mut clock = std::mem::take(&mut self.pacing.cadence);
        let mut world = self.run_world();
        let r = f(self, &mut world, &mut clock);
        self.pacing.cadence = clock;
        self.sim.collision_stamps = world.stamps;
        if self.give_world(world).is_some()
            && let Mode::Race(race) = std::mem::replace(&mut self.mode, Mode::Explore)
        {
            self.sim.replay = Some(race);
        }
        r
    }

    /// The race or free roam the game has set up, handed to an `ob_world::World` with the game's collision stamps
    /// (`Game::take_world`). [`Game::on_world`] gives it back after its run; the re-simulation (`enh::verify`) keeps
    /// it.
    pub(crate) fn run_world(&mut self) -> ob_world::World {
        let ticks = crate::sim::TickSettings::take(&self.settings.custom);
        self.pacing.tick_settings = ticks;
        let mut world = self.take_world(ticks);
        world.stamps = self.sim.collision_stamps;
        world
    }

    /// A world's input phase with no one at the controls, as the game's update would take it now.
    fn world_loop_input(&self) -> ob_world::world_loop::LoopInput {
        ob_world::world_loop::LoopInput {
            held: self.held_actions(),
            pad: self.platform.pads.analog().cloned(),
            wheel: self.platform.pads.wheel_drives().then_some(self.settings.players[0].wheel_range),
            kb_steer: self.settings.enh.pad.kb_steer_times(),
            hydraulics: self.hydraulics_level(),
        }
    }
}

/// `game … --simulate` / `--simulate-world`: the run, headless, its
/// stream on standard output or into the file.
pub(crate) fn run(game: &mut Game, t: &crate::shell::cli::MapTest, run: &SimRun) -> Result<()> {
    let quit = quit_watch();
    let sink: Box<dyn std::io::Write> = match run.stream.as_deref() {
        None | Some("-") => Box::new(std::io::LineWriter::new(std::io::stdout())),
        Some(path) => {
            Box::new(std::io::BufWriter::new(std::fs::File::create(path).with_context(|| format!("--stream {path}"))?))
        }
    };
    let mut s = Streamer::with_channels(sink, t.channels).with_telemetry(t.telemetry)?;
    // Studio's link (`--studio-link`): the run answers a probe and ends on a
    // stop command, besides `quit` on standard input.
    let link = std::cell::RefCell::new(t.link.clone().map(|d| crate::shell::studio_link::Link::new(d).with_cap(t.mem_cap)));
    let stop = || quit.load(std::sync::atomic::Ordering::Relaxed) || link.borrow_mut().as_mut().is_some_and(|l| l.poll_headless());
    let why = match game.simulate(t, run, &mut s, &stop) {
        Ok(why) => why.to_string(),
        Err(e) => format!("error {e:#}"),
    };
    log::info!("simulate: ended ({why}), {} lines", s.lines);
    s.end(&why)?;
    s.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_map::tools::map::sim::format::{CarKind, CarLook, CarSample, EventKind, Frame, LIGHT_HEAD, Line, SCHEMA, StateHash};
    use ob_map::tools::map::format::{CustomRace, MapMod, RaceKind};
    use ob_map::tools::map::store;

    /// A mod in this test's data folder with a short sprint over the first
    /// three checkpoints of a career sprint's track.
    fn sprint_mod(game: &Game, folder: &str) {
        sprint_mod_with(game, folder, Vec::new(), Vec::new());
    }

    /// [`sprint_mod`] with the scenery edits `props`.
    fn sprint_mod_with(
        game: &Game,
        folder: &str,
        props: Vec<ob_map::tools::map::format::PropEdit>,
        collision: Vec<ob_map::tools::map::format::CollisionEdit>,
    ) {
        let event = game
            .game_data
            .career
            .events
            .iter()
            .find(|e| e.kind == career::EventKind::Sprint && e.races.first().is_none_or(|r| r.1 & 1 == 0))
            .expect("a sprint")
            .clone();
        let number = event.races.first().map_or(event.track, |r| r.0);
        let track = game.game_data.career.tracks[&number].clone();
        let native = career::load_route(&game.game_data.root, &track, false).unwrap();
        let mut race = CustomRace::new("short", number, RaceKind::Sprint);
        race.checkpoints = native.checkpoints[..3].to_vec();
        let m = MapMod { name: "Sim".into(), races: vec![race], props, collision, ..Default::default() };
        let dir = store::maps_dir();
        store::save(&dir, folder, &m).unwrap();
        store::set_enabled(&dir, folder, true).unwrap();
        ob_assets::tools::map::reload_active();
    }

    /// The test mod "rec-run" written and enabled, and this thread's data hash pinned to that mod alone (as a real
    /// run of it with `--map-file` has). The in-process game tests share one maps folder and its enabled set, so
    /// without the pin a mod another test enables between two runs of one test changes the `data=` word of the
    /// second run's header (the run file then differs from the first for nothing the test is about).
    #[inline(never)]
    fn rec_run_mod() {
        sprint_mod_with(&Game::new().unwrap(), "rec-run", Vec::new(), Vec::new());
        ob_assets::mod_packs::gameplay::pin_for_tests(Some(own_data_hash("rec-run")));
    }

    fn simulate(seed: u64, seconds: f32) -> (String, &'static str) {
        simulate_with(seed, seconds, "sim-run", Vec::new(), Vec::new())
    }

    /// [`simulate`] of the sprint with the scenery edits `props`, in `folder`.
    fn simulate_with(
        seed: u64,
        seconds: f32,
        folder: &str,
        props: Vec<ob_map::tools::map::format::PropEdit>,
        collision: Vec<ob_map::tools::map::format::CollisionEdit>,
    ) -> (String, &'static str) {
        // The mod is written before the game that runs it starts (its
        // start preloads the region with the mods as they are then).
        sprint_mod_with(&Game::new().unwrap(), folder, props, collision);
        let mut game = Game::new().unwrap();
        game.profile = None;
        let t = crate::shell::cli::MapTest { folder: folder.into(), race: Some("short".into()), car: Some("240SX".into()), ..Default::default() };
        let run = SimRun { mode: SimMode::Race, stream: None, seed, seconds: Some(seconds) };
        let mut s = Streamer::new(Vec::new());
        let why = game.simulate(&t, &run, &mut s, &|| false).unwrap();
        s.end(why).unwrap();
        (String::from_utf8(s.out).unwrap(), why)
    }

    /// A free-roam simulation from `at` (heading in degrees) for `seconds`:
    /// the player's parked car's position each tick, or why it could not
    /// start.
    fn parked(at: Vec3, heading: f32, seconds: f32) -> std::result::Result<Vec<Vec3>, String> {
        let mut game = Game::new().unwrap();
        sprint_mod(&game, "sim-roam");
        game.profile = None;
        let t = crate::shell::cli::MapTest { folder: "sim-roam".into(), at: Some((at, heading)), ..Default::default() };
        let run = SimRun { mode: SimMode::World, stream: None, seed: 1, seconds: Some(seconds) };
        let mut s = Streamer::new(Vec::new());
        game.simulate(&t, &run, &mut s, &|| false).map_err(|e| format!("{e:#}"))?;
        let text = String::from_utf8(s.out).unwrap();
        Ok(text
            .lines()
            .filter_map(|l| Line::parse(l).unwrap())
            .filter_map(|l| {
                if let Line::Frame(f) = l { f.cars.iter().find(|c| c.id == 0).map(|c| c.position) } else { None }
            })
            .collect())
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_world_simulation_parks_the_car_on_the_ground_or_refuses_the_spot() {
        // Bayview just past a road's edge, where the region's collision has
        // no floor at any height: the parked car fell through the world
        // (z -189 after 30 s). Refused now.
        let off = parked(Vec3::new(-664.0, 769.0, 32.5), 200.0, 30.0).unwrap_err();
        assert!(off.contains("no ground"), "{off}");
        // 10 m south, on the road: parked, and it stays there.
        let at = Vec3::new(-664.0, 759.0, 32.5);
        let track = parked(at, 200.0, 10.0).unwrap();
        let last = *track.last().unwrap();
        let first = track[0];
        assert!(
            track.len() > 500 && (last.z - first.z).abs() < 1.0 && last.truncate().distance(at.truncate()) < 3.0,
            "{first} → {last}"
        );
    }

    /// The racers' cars (the player's slot and the opponents) each tick.
    fn racers(stream: &str) -> Vec<Vec<CarSample>> {
        stream
            .lines()
            .filter_map(|l| Line::parse(l).unwrap())
            .filter_map(|l| if let Line::Frame(f) = l { Some(f) } else { None })
            .filter(|f| f.time >= 0.0)
            .map(|f| f.cars.into_iter().filter(|c| matches!(c.kind, CarKind::Player | CarKind::Racer)).collect())
            .collect()
    }

    /// The editor's simulation with real cars: original street lights the
    /// mod moves into a row across the sprint's road stop every racer there
    /// (the AI drives them all), where the same race without the mod passes.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn moved_street_lights_stop_the_simulated_racers_where_they_now_stand() {
        let (plain, _) = simulate_with(3, 25.0, "sim-lights", Vec::new(), Vec::new());
        let ticks = racers(&plain);
        let player = |t: &Vec<CarSample>| t.iter().find(|c| c.id == 0).map(|c| c.position);
        let start = player(&ticks[0]).unwrap();
        let at = |d: f32| ticks.iter().filter_map(player).find(|p| p.truncate().distance(start.truncate()) > d);
        let (line, ahead) = (at(80.0).expect("the player's slot drives 80 m"), at(90.0).unwrap());
        let dir = (ahead - line).truncate().normalize().extend(0.0);
        let across = Vec3::new(-dir.y, dir.x, 0.0);
        let past = |ticks: &[Vec<CarSample>]| {
            ticks.iter().flatten().map(|c| (c.position - line).dot(dir)).fold(f32::MIN, f32::max)
        };
        assert!(past(&ticks) > 20.0, "the racers pass the spot without the mod");

        // Street lights with collision of their own, moved 1 m apart across the road.
        let world = ob_assets::world::World::load(&ob_core::game_root(), "L4RA").unwrap();
        let light = world.solid_named("XO_STREETLIGHTD_1A_00").unwrap();
        let props: Vec<ob_map::tools::map::format::PropEdit> = (0..world.placements.len())
            .filter(|&i| {
                let p = &world.placements[i];
                p.solid == light && !world.collision_of_placement(light, p.transform).is_empty()
            })
            .take(41)
            .enumerate()
            .map(|(k, i)| ob_map::tools::map::format::PropEdit::Move {
                target: world.placement_ref("L4RA", i).unwrap(),
                position: line + across * (k as f32 - 20.0) - Vec3::Z * 0.6,
                rotation: glam::Mat3::IDENTITY,
            })
            .collect();
        assert_eq!(props.len(), 41);
        let (walled, _) = simulate_with(3, 25.0, "sim-lights", props, Vec::new());
        let ticks = racers(&walled);
        assert!(ticks.len() > 600 && ticks[0].len() >= 2, "{} ticks", ticks.len());
        // A racer that stands stuck at the posts may be placed back on the
        // road ahead (a jump of metres in one tick); the lights stop the
        // cars, so only the samples before a car's first such placement
        // count.
        let mut placed = std::collections::HashSet::new();
        let mut last = std::collections::HashMap::new();
        let driven: Vec<Vec<CarSample>> = ticks
            .iter()
            .map(|tick| {
                tick.iter()
                    .filter(|c| {
                        if last.insert(c.id, c.position).is_some_and(|p: Vec3| p.distance(c.position) > 3.0) {
                            placed.insert(c.id);
                        }
                        !placed.contains(&c.id)
                    })
                    .cloned()
                    .collect()
            })
            .collect();
        let got = past(&driven);
        eprintln!(
            "furthest past the row: without the lights {:.1} m, with them {got:.2} m ({} cars placed ahead)",
            past(&racers(&plain)),
            placed.len()
        );
        assert!(got < 0.0, "a racer's centre passed the moved lights ({got} m)");
    }

    /// The editor's simulation with real cars: a wall the mod draws across
    /// the sprint's road (two points, 2 m high) stops every racer there
    /// (the AI drives them all); the same race without it passes.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_drawn_wall_stops_the_simulated_racers() {
        let (plain, _) = simulate_with(3, 25.0, "sim-wall", Vec::new(), Vec::new());
        let ticks = racers(&plain);
        let player = |t: &Vec<CarSample>| t.iter().find(|c| c.id == 0).map(|c| c.position);
        let start = player(&ticks[0]).unwrap();
        let at = |d: f32| ticks.iter().filter_map(player).find(|p| p.truncate().distance(start.truncate()) > d);
        let (line, ahead) = (at(80.0).expect("the player's slot drives 80 m"), at(90.0).unwrap());
        let dir = (ahead - line).truncate().normalize().extend(0.0);
        let across = Vec3::new(-dir.y, dir.x, 0.0);
        let past = |ticks: &[Vec<CarSample>]| {
            ticks.iter().flatten().map(|c| (c.position - line).dot(dir)).fold(f32::MIN, f32::max)
        };
        assert!(past(&ticks) > 20.0, "the racers pass the spot without the wall");
        let foot = line - Vec3::Z * 0.6;
        let wall = ob_map::tools::map::format::CollisionEdit::Wall {
            id: "wall-1".into(),
            region: "L4RA".into(),
            from: foot - across * 25.0,
            to: foot + across * 25.0,
            height: 2.0,
            surface: 16,
        };
        let (walled, _) = simulate_with(3, 25.0, "sim-wall", Vec::new(), vec![wall]);
        let ticks = racers(&walled);
        assert!(ticks.len() > 600 && ticks[0].len() >= 2, "{} ticks", ticks.len());
        let got = past(&ticks);
        eprintln!("furthest past the drawn wall: without it {:.1} m, with it {got:.2} m", past(&racers(&plain)));
        assert!(got < 0.0, "a racer's centre passed the drawn wall ({got} m)");
    }

    /// `simulate` with the channels `c` on.
    fn simulate_channels(seed: u64, seconds: f32, c: Channels) -> String {
        sprint_mod_with(&Game::new().unwrap(), "sim-run", Vec::new(), Vec::new());
        let mut game = Game::new().unwrap();
        game.profile = None;
        let t = crate::shell::cli::MapTest { folder: "sim-run".into(), race: Some("short".into()), car: Some("240SX".into()), channels: c, ..Default::default() };
        let run = SimRun { mode: SimMode::Race, stream: None, seed, seconds: Some(seconds) };
        let mut s = Streamer::with_channels(Vec::new(), c);
        let why = game.simulate(&t, &run, &mut s, &|| false).unwrap();
        s.end(why).unwrap();
        String::from_utf8(s.out).unwrap()
    }

    /// A car of an `F` line without its drive fields (the first 24 words: the pose, the wheels and the lights).
    fn without_drive(line: &str) -> String {
        match line.strip_prefix("F ") {
            None => line.to_string(),
            Some(f) => {
                let mut w = f.splitn(3, ' ');
                let (tick, time, cars) = (w.next().unwrap(), w.next().unwrap(), w.next().unwrap_or(""));
                let cars: Vec<String> =
                    cars.split('|').map(|c| c.split(' ').take(24).collect::<Vec<_>>().join(" ")).collect();
                format!("F {tick} {time} {}", cars.join("|"))
            }
        }
    }

    /// The drive channels and the hash of every tick are read from the game and change nothing in it: the same
    /// seed writes the same poses, events and hashes (at the ticks both write) with them on and off, and the file
    /// with them says what it is (runs.md 3.3).
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn the_channels_change_nothing_in_the_run() {
        let off = simulate_channels(7, 30.0, Channels::default());
        let on = simulate_channels(7, 30.0, Channels { drive: true, hash: true, inputs: false, ai: false });
        assert!(off.starts_with("OBSIM 1 schema=ob.run/1.0 ") && !off.lines().next().unwrap().contains("hash="), "{}", off.lines().next().unwrap());
        assert!(on.lines().next().unwrap().starts_with("OBSIM 1 schema=ob.run/1.5 ") && on.lines().next().unwrap().contains(" hash=1 math=1 build="));
        let sum = ob_asset_format::kinds::run::check_run(&on).unwrap();
        assert_eq!((sum.schema.as_str(), sum.ended), ("ob.run/1.5", true));
        // Every line but the header, the drive fields and the extra hashes is the same.
        let keep = |s: &str| -> Vec<String> {
            s.lines().skip(1).filter(|l| !l.starts_with("H ")).map(without_drive).collect()
        };
        assert!(keep(&off) == keep(&on), "poses, events and results are the same with the channels on");
        let hashes = |s: &str| -> Vec<(u64, String)> {
            s.lines().filter_map(|l| l.strip_prefix("H ")).map(|h| h.split_once(' ').map(|(t, x)| (t.parse().unwrap(), x.split(' ').next().unwrap().to_string())).unwrap()).collect()
        };
        let (h_off, h_on) = (hashes(&off), hashes(&on));
        assert!(h_on.len() > 1000 && h_off.len() < h_on.len() / 30, "{} / {} hashes", h_off.len(), h_on.len());
        for h in &h_off {
            assert!(h_on.contains(h), "the hash at tick {} is the same with the hash every tick", h.0);
        }
        // The player's slot, driven by the AI: its gear and pedals are in the file.
        let drive: Vec<CarSample> = on
            .lines()
            .filter_map(|l| Line::parse(l).unwrap())
            .filter_map(|l| if let Line::Frame(f) = l { f.cars.into_iter().find(|c| c.id == 0) } else { None })
            .collect();
        let d = |c: &CarSample| c.drive.expect("the player's slot has the drive channels");
        assert!(drive.iter().any(|c| d(c).gear >= 1 && d(c).throttle > 0.5), "it drove in gear with the throttle down");
        let bad = drive.iter().find(|c| !((0.0..=1.0).contains(&d(c).throttle) && (d(c).gear < 1 || d(c).rpm > 0.0)));
        assert!(bad.is_none(), "{:?}", bad.map(d));
        assert!(drive.iter().map(|c| d(c).gear).collect::<std::collections::BTreeSet<_>>().len() >= 2, "it shifted");
    }

    /// The AI channel is read from the game and changes nothing in it: the same seed writes the same poses, events
    /// and hashes with it on and off; the `A` records name the racers' actions, goals, target speeds and aims, the
    /// player's slot (the AI drives it in a simulation) included, and the file says `ob.run/1.3` (runs.md 3.3).
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn the_ai_channel_changes_nothing_in_the_run() {
        let base = Channels { drive: true, hash: true, inputs: false, ai: false };
        let off = simulate_channels(7, 30.0, base);
        let on = simulate_channels(7, 30.0, Channels { ai: true, ..base });
        assert!(on.lines().next().unwrap().starts_with("OBSIM 1 schema=ob.run/1.5 "), "{}", on.lines().next().unwrap());
        let sum = ob_asset_format::kinds::run::check_run(&on).unwrap();
        assert_eq!((sum.schema.as_str(), sum.ended), ("ob.run/1.5", true));
        let keep = |s: &str| -> Vec<String> { s.lines().skip(1).filter(|l| !l.starts_with("A ")).map(str::to_string).collect() };
        assert!(keep(&off) == keep(&on), "poses, events, hashes and results are the same with the AI channel on");
        let ai: Vec<ob_map::tools::map::sim::format::AiSample> = on
            .lines()
            .filter_map(|l| Line::parse(l).unwrap())
            .filter_map(|l| if let Line::Ai(a) = l { Some(a) } else { None })
            .collect();
        assert!(!ai.is_empty(), "the racers have records");
        let cars: std::collections::BTreeSet<u32> = ai.iter().map(|a| a.car).collect();
        assert!(cars.contains(&0) && cars.len() > 1, "the player's slot and the racers: {cars:?}");
        let known = ["just-drive", "pass", "block", "got-hit", "avoid", "recover", "pursuit", "drag-lane", "drag-wall", "drag-hit"];
        assert!(ai.iter().all(|a| known.contains(&a.action.as_str()) && matches!(a.goal.as_str(), "race" | "pursuit")), "words");
        assert!(ai.iter().any(|a| a.target_speed > 10.0 && a.aim.is_some()), "they aimed at a speed and a point");
        // A record when the action changes and every sixth tick: far fewer than a tick for each car.
        let ticks = on.lines().filter(|l| l.starts_with("F ")).count();
        assert!(ai.len() < ticks * cars.len() / 3, "{} records over {ticks} ticks", ai.len());
    }

    /// The window's recording (`--record`): a run of `seconds` at `fps` frames a second, with the recorder on
    /// (its file) or off; and the player's car at the end (position, velocity: exact bits).
    fn recorded(fps: f32, seconds: f32, record: bool) -> (String, [u32; 6]) {
        rec_run_mod();
        let mut game = Game::new().unwrap();
        game.profile = None;
        let c = Channels { drive: true, hash: true, inputs: false, ai: false };
        let t = crate::shell::cli::MapTest { folder: "rec-run".into(), race: Some("short".into()), car: Some("240SX".into()), channels: c, ..Default::default() };
        game.rng = ob_core::game_rng::GameRng::boot(5);
        game.boot_draws();
        game.start_map_test(&t).unwrap();
        let path = std::env::temp_dir().join(format!("ob-record-{}-{fps}-{record}.obrun", std::process::id()));
        if record {
            game.start_recording(&t, &path, 5).unwrap();
        }
        for _ in 0..(seconds * fps) as usize {
            game.advance(1.0 / fps).unwrap();
        }
        game.end_recording("quit");
        let st = &game.sim.drive.as_ref().expect("the player's car").state;
        let bits = [st.position.x, st.position.y, st.position.z, st.velocity.x, st.velocity.y, st.velocity.z].map(f32::to_bits);
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let _ = std::fs::remove_file(&path);
        (text, bits)
    }

    /// Drive to record: the window's run written as it is played is one file whatever the frame rate, is a valid
    /// run file with the channels, and recording leaves the simulation exactly as it is without it.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_recorded_window_run_is_the_same_at_any_frame_rate_and_leaves_the_run_alone() {
        let (base, base_bits) = recorded(60.0, 12.0, true);
        let sum = ob_asset_format::kinds::run::check_run(&base).unwrap();
        assert!(sum.records.iter().find(|r| r.0 == "F").unwrap().1 > 300, "{:?}", sum.records);
        assert_eq!(sum.ended, true);
        assert!(base.lines().next().unwrap().contains("schema=ob.run/1.5") && base.contains(" hash=1"));
        let (_, off_bits) = recorded(60.0, 12.0, false);
        assert_eq!(base_bits, off_bits, "the player's car is the same with the recording on and off");
        let frames = |t: &str| -> Vec<String> { t.lines().filter(|l| l.starts_with("F ") || l.starts_with("H ")).map(String::from).collect() };
        let a = frames(&base);
        for fps in [30.0, 120.0, 200.0] {
            let (text, _) = recorded(fps, 12.0, true);
            let b = frames(&text);
            let n = a.len().min(b.len());
            assert!(n > 300, "{fps} fps: {n} lines");
            assert!(a[..n] == b[..n], "{fps} fps: the same frames and hashes as at 60");
        }
    }

    /// The window's run of `seconds` at 60 fps, recorded (the drive channels and the hash of every tick) and/or
    /// sending its telemetry to a local port: the run file's text, the lines received, and the player's car at the
    /// end (exact bits).
    #[inline(never)]
    fn telemetered(seconds: f32, record: bool, send: bool) -> (String, Vec<String>, [u32; 6]) {
        rec_run_mod();
        let rx = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_nonblocking(true).unwrap();
        let mut game = Game::new().unwrap();
        game.profile = None;
        let c = Channels { drive: true, hash: true, inputs: false, ai: false };
        let telemetry = send.then(|| rx.local_addr().unwrap());
        let t = crate::shell::cli::MapTest { folder: "rec-run".into(), race: Some("short".into()), car: Some("240SX".into()), channels: c, telemetry, ..Default::default() };
        game.rng = ob_core::game_rng::GameRng::boot(5);
        game.boot_draws();
        game.start_map_test(&t).unwrap();
        let path = std::env::temp_dir().join(format!("ob-telemetry-{}-{record}-{send}.obrun", std::process::id()));
        if record {
            game.start_recording(&t, &path, 5).unwrap();
        } else {
            game.start_telemetry(&t).unwrap();
        }
        let mut got = Vec::new();
        let mut buf = [0u8; 2048];
        for _ in 0..(seconds * 60.0) as usize {
            game.advance(1.0 / 60.0).unwrap();
            while let Ok(n) = rx.recv(&mut buf) {
                got.push(String::from_utf8(buf[..n].to_vec()).unwrap());
            }
        }
        game.end_recording("quit");
        let st = &game.sim.drive.as_ref().expect("the player's car").state;
        let bits = [st.position.x, st.position.y, st.position.z, st.velocity.x, st.velocity.y, st.velocity.z].map(f32::to_bits);
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let _ = std::fs::remove_file(&path);
        (text, got, bits)
    }

    /// Live telemetry: every tick's line parses and has the run file's channels for that tick (position, speed,
    /// gear, rpm, the pedals, the state hash); the run is the same, bit for bit, with it on and off, and the file
    /// written with it is the file written without it; a telemetry-only run writes no file.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn telemetry_lines_match_the_run_file_tick_for_tick_and_change_nothing() {
        let (file, lines, on_bits) = telemetered(10.0, true, true);
        let (plain, none, off_bits) = telemetered(10.0, true, false);
        assert!(none.is_empty(), "no flag, nothing sent");
        assert_eq!(on_bits, off_bits, "the player's car is the same with telemetry on and off");
        assert_eq!(file, plain, "the run file is the same with telemetry on and off");
        let frames: Vec<CarSample> = Vec::new();
        let _ = frames;
        let mut run: std::collections::BTreeMap<u64, (f32, CarSample)> = Default::default();
        let mut hashes: std::collections::BTreeMap<u64, String> = Default::default();
        for l in file.lines().filter_map(|l| Line::parse(l).unwrap()) {
            match l {
                Line::Frame(f) => {
                    if let Some(c) = f.cars.iter().find(|c| c.id == 0) {
                        run.insert(f.tick, (f.time, *c));
                    }
                }
                Line::Hash { tick, hash, .. } => {
                    hashes.insert(tick, format!("{:016x}", hash.0));
                }
                _ => {}
            }
        }
        assert!(lines.len() > 300 && lines.len() == run.len(), "{} lines for {} ticks", lines.len(), run.len());
        for (k, l) in lines.iter().enumerate() {
            assert!(l.ends_with('\n'), "one line a datagram");
            let v: serde_json::Value = serde_json::from_str(l.trim_end()).unwrap();
            let tick = v["tick"].as_u64().unwrap();
            assert_eq!(tick, k as u64, "the lines come tick by tick");
            let (time, c) = &run[&tick];
            let d = c.drive.expect("the file has the drive channels");
            let num = |key: &str| v[key].as_f64().unwrap();
            let same = |got: f64, want: String| assert_eq!(format!("{got}").parse::<f64>().unwrap(), want.parse::<f64>().unwrap(), "{key_} at tick {tick}", key_ = want);
            same(num("time"), format!("{time:.3}"));
            same(num("x"), format!("{:.2}", c.position.x));
            same(num("y"), format!("{:.2}", c.position.y));
            same(num("z"), format!("{:.2}", c.position.z));
            same(num("speed"), format!("{:.2}", c.speed));
            assert_eq!(v["gear"].as_i64(), Some(i64::from(d.gear)), "gear at tick {tick}");
            same(num("rpm"), format!("{:.0}", d.rpm));
            same(num("throttle"), format!("{:.3}", d.throttle));
            same(num("brake"), format!("{:.3}", d.brake));
            same(num("handbrake"), format!("{:.3}", d.handbrake));
            same(num("steer"), format!("{:.3}", d.steer));
            assert_eq!(v["nitrous"].as_u64(), Some(u64::from(d.nitrous)), "nitrous at tick {tick}");
            assert_eq!(v["hash"].as_str(), hashes.get(&tick).map(String::as_str), "state hash at tick {tick}");
        }
        // Telemetry alone: the lines come and the run's car is the same; the file channels stay as asked.
        let (nofile, only, only_bits) = telemetered(10.0, false, true);
        assert!(nofile.is_empty() && only.len() == lines.len());
        assert_eq!(only_bits, off_bits, "telemetry without a recording changes nothing either");
        assert_eq!(only, lines, "the same lines with and without the file");
    }

    /// What failed the gate of 2026-12-21: the run file's `data=` word is the hash of the maps folder's enabled mods,
    /// which every in-process game test shares, so a mod another test enables between two runs of one test changed
    /// the second file ("the run file is the same with telemetry on and off"). Here that other test is played on
    /// purpose, between the two runs: the runs of the test mod are the same file all the same.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_mod_enabled_by_another_test_does_not_change_the_run_file() {
        std::thread::Builder::new().stack_size(64 << 20).spawn(a_mod_enabled_body).unwrap().join().unwrap();
    }

    fn a_mod_enabled_body() {
        let (first, _, _) = telemetered(1.0, true, false);
        sprint_mod_with(&Game::new().unwrap(), "hash-other", Vec::new(), Vec::new());
        let (second, _, _) = telemetered(1.0, true, false);
        let data = |t: &str| t.lines().next().unwrap().split(" data=").nth(1).unwrap().split(' ').next().unwrap().to_string();
        assert_eq!(data(&first), format!("{:016x}", own_data_hash("rec-run")), "the run file has the test mod's own data hash");
        assert_eq!(first, second, "the same run file with another mod enabled in between");
    }

    /// Telemetry on a file that does not ask for the drive channels still sends them, and leaves the file as it is
    /// without them.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn telemetry_reads_the_drive_channels_without_putting_them_in_the_file() {
        rec_run_mod();
        let rx = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_nonblocking(true).unwrap();
        let mut texts = Vec::new();
        for send in [None, Some(rx.local_addr().unwrap())] {
            let mut game = Game::new().unwrap();
            game.profile = None;
            let t = crate::shell::cli::MapTest { folder: "rec-run".into(), race: Some("short".into()), car: Some("240SX".into()), telemetry: send, ..Default::default() };
            game.rng = ob_core::game_rng::GameRng::boot(5);
            game.boot_draws();
            game.start_map_test(&t).unwrap();
            let path = std::env::temp_dir().join(format!("ob-telemetry-plain-{}-{}.obrun", std::process::id(), send.is_some()));
            game.start_recording(&t, &path, 5).unwrap();
            for _ in 0..300 {
                game.advance(1.0 / 60.0).unwrap();
            }
            game.end_recording("quit");
            texts.push(std::fs::read_to_string(&path).unwrap());
            let _ = std::fs::remove_file(&path);
        }
        assert_eq!(texts[0], texts[1], "the file does not change");
        assert!(texts[0].lines().next().unwrap().contains("schema=ob.run/1.0"), "and stays the plain file");
        let mut buf = [0u8; 2048];
        let n = rx.recv(&mut buf).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&buf[..n]).unwrap();
        assert!(v["gear"].is_i64() && v["rpm"].is_number(), "{v}");
    }

    /// The window run of `seconds` at `fps` frames a second with the hash of every tick written, with the ghost of
    /// `ghost` (a run file's text) or without: the written frames and hashes, the player's car at the end (exact
    /// bits), and, after each frame, where the ghost was: (its tick, its position, the race clock).
    fn raced(fps: f32, seconds: f32, ghost: Option<&str>) -> (Vec<String>, [u32; 6], Vec<(u64, Vec3, f32)>) {
        rec_run_mod();
        let mut game = Game::new().unwrap();
        game.profile = None;
        let c = Channels { drive: true, hash: true, inputs: false, ai: false };
        let t = crate::shell::cli::MapTest { folder: "rec-run".into(), race: Some("short".into()), car: Some("240SX".into()), channels: c, ..Default::default() };
        game.rng = ob_core::game_rng::GameRng::boot(5);
        game.boot_draws();
        game.start_map_test(&t).unwrap();
        let path = std::env::temp_dir().join(format!("ob-ghost-{}-{fps}-{}.obrun", std::process::id(), ghost.is_some()));
        game.start_recording(&t, &path, 5).unwrap();
        if let Some(text) = ghost {
            let track = game.sim.map_race.as_ref().map(|m| m.track);
            game.ghost = Some(crate::enh::ghost::GhostCar::from_text(&game.game_data.root, text, Some("short"), track).unwrap());
        }
        let mut seen = Vec::new();
        for _ in 0..(seconds * fps) as usize {
            game.advance(1.0 / fps).unwrap();
            if let (Some(g), Mode::Race(r)) = (game.ghost.as_ref(), &game.mode)
                && let (Some(tick), Some(p)) = (g.ghost.tick(), g.ghost.pose())
            {
                seen.push((tick, p.position, r.timing.clock));
            }
        }
        game.end_recording("quit");
        let st = &game.sim.drive.as_ref().expect("the player's car").state;
        let bits = [st.position.x, st.position.y, st.position.z, st.velocity.x, st.velocity.y, st.velocity.z].map(f32::to_bits);
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let _ = std::fs::remove_file(&path);
        let frames = text.lines().filter(|l| l.starts_with("F ") || l.starts_with("H ")).map(String::from).collect();
        (frames, bits, seen)
    }

    /// A recorded drive with the inputs channel: `seconds` at 60 fps, the player driving (the throttle on, the
    /// steering swinging, the camera changed now and then) and a problem mark dropped; its run file's text.
    fn driven_record(seconds: f32) -> String {
        driven_record_with(seconds, ob_world::SessionRules::OFF, true)
    }

    /// [`driven_record`] under `rules`, with a mixer open (`sound`: the window's sound, here with no device) or none
    /// (sound off, or no output device).
    fn driven_record_with(seconds: f32, rules: ob_world::SessionRules, sound: bool) -> String {
        driven_record_channels(seconds, rules, sound, Channels { drive: true, hash: true, inputs: true, ai: false })
    }

    /// [`driven_record_with`] asked for `c`'s channels.
    fn driven_record_channels(seconds: f32, rules: ob_world::SessionRules, sound: bool, c: Channels) -> String {
        driven_record_at(seconds, rules, sound, c, 60)
    }

    /// [`driven_record_channels`] with its frames drawn at `fps` (the controls follow the frame's time).
    fn driven_record_at(seconds: f32, rules: ob_world::SessionRules, sound: bool, c: Channels, fps: u32) -> String {
        let sound = if sound { Sound::Mixer(48_000) } else { Sound::Off };
        driven_record_sound(seconds, rules, sound, c, fps)
    }

    /// The sound a recording is made with ([`driven_record_sound`]). Every mixer here has no device: nothing is heard.
    #[derive(Clone, Copy, Debug)]
    enum Sound {
        /// None open (sound off, or no output device): a verified session's silent mixer stands in.
        Off,
        /// No mixer at all, not even the silent one (a machine that runs no sound part: a server's worker).
        NoMixer,
        /// A mixer at this rate (the device's: 48 or 44.1 kHz).
        Mixer(u32),
        /// A 48 kHz mixer whose EA Trax song (it starts with the race, about 10 s in) ends 13 s into the run (a
        /// stand-in for a device that reached the song's end on another tick): the music manager picks the next one.
        SongEndsEarly,
    }

    /// [`driven_record_at`] with `sound`.
    fn driven_record_sound(seconds: f32, rules: ob_world::SessionRules, sound: Sound, c: Channels, fps: u32) -> String {
        driven_record_in_sound("rec-run", seconds, rules, sound, c, fps)
    }

    /// [`driven_record_channels`] in the mod `folder`, with the data hash of that mod alone pinned (see
    /// [`replay_result_in`]).
    fn driven_record_in(folder: &str, seconds: f32, rules: ob_world::SessionRules, sound: bool, c: Channels) -> String {
        let sound = if sound { Sound::Mixer(48_000) } else { Sound::Off };
        driven_record_in_sound(folder, seconds, rules, sound, c, 60)
    }

    /// [`driven_record_sound`] in the mod `folder`.
    fn driven_record_in_sound(folder: &str, seconds: f32, rules: ob_world::SessionRules, sound: Sound, c: Channels, fps: u32) -> String {
        sprint_mod_with(&Game::new().unwrap(), folder, Vec::new(), Vec::new());
        ob_assets::mod_packs::gameplay::pin_for_tests(Some(own_data_hash(folder)));
        let mut game = Game::new().unwrap();
        game.profile = None;
        game.settings.enh.pad.kb_steer = KB_STEER.with(|k| k.get());
        game.profile = garage_profile(&mut game);
        game.session_rules = rules;
        let t = crate::shell::cli::MapTest {
            folder: folder.into(),
            race: Some("short".into()),
            car: if GARAGE.with(|g| g.borrow().is_some()) { None } else { Some("240SX".into()) },
            channels: c,
            ..Default::default()
        };
        game.rng = ob_core::game_rng::GameRng::boot(5);
        game.boot_draws();
        game.start_map_test(&t).unwrap();
        // One file per call: two tests record at once in the same process, and one's clean-up must not
        // remove the other's file.
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("ob-replay-rec-{}-{n}.obrun", std::process::id()));
        game.start_recording(&t, &path, 5).unwrap();
        // The window opens its sound after the recording starts: the tick's sounds draw on the game's random
        // numbers (a mixer with no device here, nothing heard).
        match sound {
            Sound::Mixer(rate) => game.audio = Some(game.new_audio(ob_audio::audio::mixer::Mixer::offline(rate))),
            Sound::SongEndsEarly => game.audio = Some(game.new_audio(ob_audio::audio::mixer::Mixer::offline(48_000))),
            Sound::Off | Sound::NoMixer => {}
        }
        if !matches!(sound, Sound::NoMixer) {
            game.ensure_session_audio();
        }
        let mut song_ended = false;
        for f in 0..(seconds * fps as f32) as usize {
            if matches!(sound, Sound::SongEndsEarly)
                && f == 13 * fps as usize
                && let Some(a) = game.audio.as_ref()
                && let Some(id) = a.streams.song_track()
            {
                a.mixer.stop_track(id);
                song_ended = true;
            }
            let s = f as f32 / fps as f32;
            game.dev.replay_controls = Some(Controls {
                throttle: if s > 4.0 { 0.9 + 0.1 * (s * 0.7).sin() } else { 0.0 },
                brake: if (s % 5.0) > 4.6 { 0.5 } else { 0.0 },
                steer: 0.6 * (s * 0.9).sin(),
                nitrous: (s % 7.0) > 6.0,
                ..Default::default()
            });
            if f % (4 * fps as usize) == 2 * fps as usize {
                let mut acts = [false; 18];
                acts[ob_menus::frontend::options::action::CAMERA] = true;
                game.dispatch(None, None, acts, &mut || {}).unwrap();
            }
            if f == 400 * fps as usize / 60 {
                game.recorder.as_mut().unwrap().out.marks += 1;
            }
            game.advance(1.0 / fps as f32).unwrap();
        }
        game.dev.replay_controls = None;
        game.end_recording("quit");
        assert!(song_ended || !matches!(sound, Sound::SongEndsEarly), "a song was playing 13 s in, to end");
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        text
    }

    /// `run` with the header's portable-run keys a release writes (`build=`, `inputs=1`; docs/modding/asset-format/
    /// runs.md, "Portable runs"): the recorder of this branch does not write them yet (#706 adds them).
    fn portable(run: &str) -> String {
        let (head, rest) = run.split_once('\n').unwrap();
        let mut head = head.to_string();
        if !head.contains(" build=") {
            head.push_str(&format!(" build={}", ob_verify::build()));
        }
        if !head.contains(" inputs=") {
            head.push_str(" inputs=1");
        }
        format!("{head}\n{rest}")
    }

    fn verify_run(run: &str) -> ob_verify::Report {
        // The verifier plays the run in the mod "rec-run" alone (as `--map-file` does): its gameplay data is that
        // mod's, pinned as the recorder's was (the in-process tests share one maps folder).
        ob_assets::mod_packs::gameplay::pin_for_tests(Some(own_data_hash("rec-run")));
        let mut src = crate::enh::verify::GameSource { folder: "rec-run".into() };
        let t = std::time::Instant::now();
        let r = ob_verify::verify(run.as_bytes(), &src.here(), &mut src, &ob_verify::Limits::default());
        eprintln!("verify: {} ({} ticks, {:.2} s) {:?} root {:?}", r.verdict.words(), r.ticks, t.elapsed().as_secs_f64(), r.outcome, r.root);
        r
    }

    /// The re-simulation library on a race the game recorded (docs/developing/verify.md): the run re-simulates on
    /// the world alone to the same file; one changed input is caught at its tick.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_recorded_race_re_simulates_on_the_world_alone() {
        use ob_verify::{Refusal, Verdict};
        let all = Channels { drive: true, hash: true, inputs: true, ai: false };
        let off = ob_world::SessionRules::OFF;
        let run = portable(&driven_record_at(20.0, off, false, all, 60));
        eprintln!("recorded: {}", run.lines().next().unwrap());
        let r = verify_run(&run);
        assert_eq!(r.verdict, Verdict::Identical, "{}", r.verdict.words());
        assert!(run.lines().any(|l| l.starts_with("E ") && l.contains(" start ")), "the run raced past the green light");
        // Driven at other display rates: each run re-simulates identically.
        for fps in [30, 144] {
            let r = verify_run(&portable(&driven_record_at(12.0, off, false, all, fps)));
            assert_eq!(r.verdict, Verdict::Identical, "{fps} fps: {}", r.verdict.words());
        }
        // One input changed after the green light: caught at its tick.
        let tick = run.lines().find(|l| l.starts_with("E ") && l.contains(" start ")).unwrap().split(' ').nth(1).unwrap().parse::<u64>().unwrap() + 120;
        let changed: String = run
            .lines()
            .map(|l| {
                if l.starts_with(&format!("I {tick} ")) {
                    let mut w: Vec<String> = l.split(' ').map(str::to_string).collect();
                    // Full brake instead.
                    w[4] = if w[4] == "1" { "0".into() } else { "1".into() };
                    w.join(" ")
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let r = verify_run(&changed);
        assert!(matches!(&r.verdict, Verdict::Differs { tick: t, .. } if *t == tick), "{}", r.verdict.words());
        // A forged race clock on a later frame: caught there.
        let forged_tick = tick + 200;
        let forged: String = run
            .lines()
            .map(|l| {
                if l.starts_with(&format!("F {forged_tick} ")) {
                    let mut w: Vec<String> = l.split(' ').map(str::to_string).collect();
                    let t: f32 = w[2].parse().unwrap();
                    w[2] = format!("{:.3}", t - 0.5);
                    w.join(" ")
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let r = verify_run(&forged);
        assert!(
            matches!(&r.verdict, Verdict::Differs { tick: t, what } if *t == forged_tick && what.contains("race clock")),
            "{}",
            r.verdict.words()
        );
        // A run recorded with sound re-simulates as any other (`runs_recorded_with_sound_re_simulate_on_the_world_alone`).
        let sound = portable(&driven_record_at(4.0, off, true, all, 60));
        let r = verify_run(&sound);
        assert_eq!(r.verdict, Verdict::Identical, "{}", r.verdict.words());
        // The recorder and the verifier word the same data alike: the run names the mod's gameplay data.
        assert!(run.lines().next().unwrap().contains(&format!(" data={:016x} ", own_data_hash("rec-run"))), "{}", run.lines().next().unwrap());
        // A run recorded without the gameplay mod the verifier has (the game's own data: no data=), or with another
        // one, is refused before a tick.
        let data_word = run.lines().next().unwrap().split(' ').find(|w| w.starts_with("data=")).unwrap().to_string();
        for (what, other) in [("own data", run.replacen(&format!(" {data_word}"), "", 1)), ("another mod", run.replacen(&data_word, "data=00000000000000ab", 1))] {
            let r = verify_run(&other);
            assert_eq!(r.verdict, Verdict::Refused(Refusal::Data), "{what}: {}", r.verdict.words());
            assert_eq!(r.ticks, 0, "{what}");
        }
        // A verifier with another gameplay mod in force refuses the run as well.
        ob_assets::mod_packs::gameplay::pin_for_tests(Some(own_data_hash("rec-run") ^ 1));
        let mut src = crate::enh::verify::GameSource { folder: "rec-run".into() };
        let here = src.here();
        let r = ob_verify::verify(run.as_bytes(), &here, &mut src, &ob_verify::Limits::default());
        assert_eq!(r.verdict, Verdict::Refused(Refusal::Data), "{}", r.verdict.words());
        // A run the source cannot start is refused in words.
        let roam = run.replacen(" mode=race", " mode=world", 1);
        let r = verify_run(&roam);
        assert!(matches!(&r.verdict, Verdict::Refused(Refusal::CannotHere(_))), "{}", r.verdict.words());
    }

    /// `run` without the H records' root column (the recording game's developer state hash, which the world alone
    /// does not hold and a verifier does not compare).
    fn body_without_root(run: &str) -> Vec<String> {
        run.lines().skip(1).map(|l| if l.starts_with("H ") { l.split(' ').take(3).collect::<Vec<_>>().join(" ") } else { l.to_string() }).collect()
    }

    /// Runs recorded with sound (docs/developing/verify.md "Runs with sound"): a race recorded with sound (a mixer with
    /// no device, the tick's sounds drawing on the shared generator) and without it has every car, event and result
    /// line the same, rules off and verified, at 30, 60, 120 and 200 fps; and the run with sound re-simulates
    /// `identical` on the world alone. With the rules off only the root column differs (the sound's draws move the
    /// shared generator).
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn runs_recorded_with_sound_re_simulate_on_the_world_alone() {
        use ob_verify::Verdict;
        let all = Channels { drive: true, hash: true, inputs: true, ai: false };
        for (name, rules) in [("off", ob_world::SessionRules::OFF), ("verified", ob_world::SessionRules::VERIFIED)] {
            for fps in [30u32, 60, 120, 200] {
                let quiet = driven_record_at(25.0, rules, false, all, fps);
                let loud = driven_record_at(25.0, rules, true, all, fps);
                assert!(loud.lines().next().unwrap().contains(" sound=1"), "{name} {fps}: the run says it had sound");
                assert!(loud.lines().any(|l| l.starts_with("E ") && l.contains(" start ")), "{name} {fps}: past the green");
                let (q, l) = (body_without_root(&quiet), body_without_root(&loud));
                let first = q.iter().zip(&l).position(|(a, b)| a != b);
                assert_eq!(first.map(|i| (&q[i], &l[i])), None, "{name} {fps} fps: the first line sound changed");
                assert_eq!(q.len(), l.len(), "{name} {fps} fps");
                if !rules.is_on() {
                    assert_ne!(root_hashes(&quiet), root_hashes(&loud), "{name} {fps} fps: offline, sound's draws move the root");
                }
                let r = verify_run(&portable(&loud));
                assert_eq!(r.verdict, Verdict::Identical, "{name} {fps} fps: {}", r.verdict.words());
            }
        }
    }

    /// The hash lines of a run file (tick and root hash).
    fn root_hashes(run: &str) -> Vec<&str> {
        run.lines().filter(|l| l.starts_with("H ")).collect()
    }

    /// A verified session's rule: a run with sound on, sound off and no device has the same hash every tick (the
    /// sound part's draws always happen, on a silent mixer where none is open); with the rules off the offline
    /// game is as it was (sound off draws less than sound on).
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_verified_run_has_the_same_hashes_with_sound_on_off_or_no_device() {
        let on = ob_world::SessionRules::VERIFIED;
        let with_sound = driven_record_with(8.0, on, true);
        let sound_off = driven_record_with(8.0, on, false);
        assert!(!root_hashes(&with_sound).is_empty(), "{}", with_sound.lines().take(3).collect::<Vec<_>>().join("\n"));
        assert_eq!(root_hashes(&with_sound), root_hashes(&sound_off));
        assert!(with_sound == sound_off, "the whole run file is the same");
        assert!(sound_off.lines().next().unwrap().contains(" sound=1 math=1 build="), "the run says it had sound");
        // Offline: no mixer, no draws. The verified run's sound draws on its own generator, so its shared generator
        // and its root are those of the offline run without sound; offline with sound draws on the shared one.
        let offline = driven_record_with(8.0, ob_world::SessionRules::OFF, false);
        assert!(!offline.lines().next().unwrap().contains("sound=1"));
        assert_eq!(root_hashes(&with_sound), root_hashes(&offline), "the verified run's root is the one without sound");
        let offline_sound = driven_record_with(8.0, ob_world::SessionRules::OFF, true);
        assert_ne!(root_hashes(&offline_sound), root_hashes(&offline), "offline sound on is as before: more draws");
        // Offline stays byte-identical to the unruled recording.
        assert_eq!(driven_record_with(8.0, ob_world::SessionRules::OFF, true), driven_record(8.0));
    }

    /// A verified session's sound generator (`Game::sound_rng`, docs/developing/verify.md "Runs with sound"): a
    /// verified run is the same file, root hash included, with sound on, sound off (no device: the silent mixer), no
    /// mixer at all, a 44.1 kHz mixer and a song that ends early (20 s runs), at 60 and 200 fps. With the rules off the same pairs
    /// still differ in the root, as natively the sound's draws are the shared generator's.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_verified_run_is_the_same_file_whatever_the_sound_does() {
        let all = Channels { drive: true, hash: true, inputs: true, ai: false };
        let body = |t: &str| -> Vec<String> { t.lines().skip(1).map(str::to_string).collect() };
        for fps in [60, 200] {
            let on = ob_world::SessionRules::VERIFIED;
            let base = driven_record_sound(20.0, on, Sound::Mixer(48_000), all, fps);
            assert!(base.lines().filter(|l| l.starts_with("H ") && l.split(' ').count() == 4).count() > 300, "the root column");
            for sound in [Sound::Off, Sound::Mixer(44_100), Sound::SongEndsEarly] {
                let other = driven_record_sound(20.0, on, sound, all, fps);
                let (a, b) = (body(&base), body(&other));
                let first = a.iter().zip(&b).position(|(x, y)| x != y);
                assert_eq!(first.map(|i| (&a[i], &b[i])), None, "{fps} fps, {sound:?}: the first line that differs");
                assert!(base == other, "{fps} fps, {sound:?}: the whole file, its header included");
            }
            // No mixer at all: the header says so (no sound part ran), every line after it is the same.
            let none = driven_record_sound(20.0, on, Sound::NoMixer, all, fps);
            assert!(!none.lines().next().unwrap().contains("sound=1"));
            assert!(body(&none) == body(&base), "{fps} fps: no mixer");
            // Rules off: the sound's draws are the shared generator's (native), so the root moves with them.
            let off = ob_world::SessionRules::OFF;
            let native = driven_record_sound(20.0, off, Sound::Mixer(48_000), all, fps);
            for sound in [Sound::Off, Sound::SongEndsEarly] {
                let other = driven_record_sound(20.0, off, sound, all, fps);
                assert_ne!(root_hashes(&native), root_hashes(&other), "{fps} fps, {sound:?}: offline the root differs");
            }
        }
    }

    /// A run recorded under the rules carries its inputs even when only the hash was asked for; offline it does not.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_verified_recording_always_carries_its_inputs() {
        let asked = Channels { drive: false, hash: true, inputs: false, ai: false };
        let verified = driven_record_channels(3.0, ob_world::SessionRules::VERIFIED, true, asked);
        assert!(ob_map::tools::map::sim::complete::check_complete(&verified).unwrap().inputs);
        let offline = driven_record_channels(3.0, ob_world::SessionRules::OFF, true, asked);
        assert!(!ob_map::tools::map::sim::complete::check_complete(&offline).unwrap().inputs);
    }

    /// `run`'s file replayed headless at `fps` (`--replay … --replay-fps`): the replay's run file.
    fn replayed(run: &str, fps: f32) -> String {
        replay_result(run, fps).unwrap()
    }

    /// [`replayed`], or why the game did not re-simulate the run.
    fn replay_result(run: &str, fps: f32) -> Result<String, String> {
        replay_result_in("rec-run", run, fps)
    }

    /// The hash of the gameplay data of the mod `folder` alone: what a real run of that mod (`--map-file`) has.
    fn own_data_hash(folder: &str) -> u64 {
        let m = store::read_file(&store::maps_dir().join(folder).join(store::FILE)).unwrap();
        ob_assets::mod_packs::gameplay::data_hash_of(&[(folder.to_string(), m)], &[])
    }

    /// [`replay_result`] of a run recorded in mod `folder`. One file pair per call: tests replay at the same rates
    /// in parallel.
    fn replay_result_in(folder: &str, run: &str, fps: f32) -> Result<String, String> {
        replay_result_at(folder, None, run, fps)
    }

    /// [`replay_result_in`] of the test race, or of the free-roam spot `at`.
    fn replay_result_at(folder: &str, at: Option<(Vec3, f32)>, run: &str, fps: f32) -> Result<String, String> {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir();
        let (src, out) = (dir.join(format!("ob-replay-src-{}-{n}.obrun", std::process::id())), dir.join(format!("ob-replay-out-{}-{n}.obrun", std::process::id())));
        std::fs::write(&src, run).unwrap();
        ob_assets::mod_packs::gameplay::pin_for_tests(Some(own_data_hash(folder)));
        let mut game = Game::new().unwrap();
        game.profile = None;
        game.settings.enh.pad.kb_steer = KB_STEER.with(|k| k.get());
        game.profile = garage_profile(&mut game);
        let t = crate::shell::cli::MapTest {
            folder: folder.into(),
            race: at.is_none().then(|| "short".into()),
            at,
            replay: Some(src.clone()),
            replay_fps: Some(fps),
            replay_stream: Some(out.display().to_string()),
            ..Default::default()
        };
        let r = crate::enh::replay::run(&mut game, &t).map_err(|e| format!("{e:#}"));
        let text = r.map(|()| std::fs::read_to_string(&out).unwrap());
        let _ = (std::fs::remove_file(&src), std::fs::remove_file(&out));
        text
    }

    /// The cross-rate replay check: a drive recorded with its inputs, replayed from them at 30, 60, 120 and 200
    /// frames a second, has every tick's state hash, frame and inputs of the recording; the inputs read back
    /// exactly; the problem mark is in the run; and the recording itself leaves the drive as it is without it.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_recorded_drive_replays_from_its_inputs_identically_at_any_rate() {
        let run = driven_record(14.0);
        let info = ob_map::tools::map::sim::complete::check_complete(&run).unwrap();
        assert!(info.inputs && info.hash_every_tick, "the inputs channel in every tick");
        assert!(run.lines().next().unwrap().contains("schema=ob.run/1.5") && run.lines().next().unwrap().contains(" sound=1 math=1 build="));
        ob_asset_format::kinds::run::check_run(&run).unwrap();
        assert_eq!(run.lines().filter(|l| l.contains(" mark 0 ")).count(), 1, "the problem mark");
        assert!(run.lines().any(|l| l.starts_with("I ") && l.ends_with(" 8")), "a camera press noted");
        let moved = run.lines().filter(|l| l.starts_with("F ")).last().unwrap().split(' ').nth(5).unwrap().parse::<f32>().unwrap();
        assert!(moved.abs() > 0.0, "the car drove");
        let keep = |t: &str| -> Vec<String> {
            t.lines().filter(|l| l.starts_with("F ") || l.starts_with("H ") || l.starts_with("I "))
                .map(str::to_string)
                .collect()
        };
        let a = keep(&run);
        assert!(a.len() > 1500, "{} lines", a.len());
        for fps in [30.0, 60.0, 120.0, 200.0] {
            let b = keep(&replayed(&run, fps));
            let first = a.iter().zip(&b).position(|(x, y)| x != y);
            assert_eq!(first.map(|k| (&a[k], &b[k])), None, "{fps} fps: the first line that differs");
            assert_eq!(a.len(), b.len(), "{fps} fps: every tick replayed");
        }
    }

    /// A run's frames, inputs, hashes (the root column with them), events and results: everything but its header.
    fn body(run: &str) -> Vec<String> {
        run.lines().filter(|l| !l.starts_with("OBSIM") && !l.contains(" mark 0 ")).map(str::to_string).collect()
    }

    /// Every line of `b` is `a`'s, or the first that is not.
    fn assert_same_run(a: &str, b: &str, what: &str) {
        let (a, b) = (body(a), body(b));
        let first = a.iter().zip(&b).position(|(x, y)| x != y);
        assert_eq!(first.map(|k| (&a[k], &b[k])), None, "{what}: the first line that differs");
        assert_eq!(a.len(), b.len(), "{what}: every tick replayed");
    }

    /// A race recorded with no sound replays on the world alone, every line the recording's, at every rate; and so
    /// does a verified session's (its own catch-up rules, the sound on its own generator).
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_drive_without_sound_and_a_verified_one_replay_line_for_line_at_any_rate() {
        for (what, rules, sound) in [
            ("no sound", ob_world::SessionRules::OFF, false),
            ("verified", ob_world::SessionRules::VERIFIED, true),
        ] {
            let run = driven_record_with(14.0, rules, sound);
            let header = |t: &str| t.lines().next().unwrap().to_string();
            for fps in [30.0, 60.0, 120.0, 200.0] {
                let again = replayed(&run, fps);
                assert_same_run(&run, &again, &format!("{what}, {fps} fps"));
                let word = |t: &str, k: &str| header(t).split(' ').find(|w| w.starts_with(k)).map(str::to_string);
                for k in ["seed=", "sound=", "rules=", "data=", "settings="] {
                    assert_eq!(word(&run, k), word(&again, k), "{what}: the header's {k}");
                }
            }
        }
    }

    /// A spot on Bayview's road.
    const ROAM_AT: (Vec3, f32) = (Vec3::new(-664.0, 759.0, 32.5), 200.0);

    /// A free-roam drive recorded as the window does, with its camera, shift and reset presses.
    fn roam_record(seconds: u32, sound: bool) -> String {
        sprint_mod(&Game::new().unwrap(), "rec-roam");
        ob_assets::mod_packs::gameplay::pin_for_tests(Some(own_data_hash("rec-roam")));
        let mut game = Game::new().unwrap();
        game.profile = None;
        let t = crate::shell::cli::MapTest {
            folder: "rec-roam".into(),
            at: Some(ROAM_AT),
            car: Some("240SX".into()),
            channels: Channels { drive: true, hash: true, inputs: true, ai: false },
            ..Default::default()
        };
        game.rng = ob_core::game_rng::GameRng::boot(9);
        game.boot_draws();
        game.start_map_test(&t).unwrap();
        let path = std::env::temp_dir().join(format!("ob-roam-rec-{}-{sound}.obrun", std::process::id()));
        game.start_recording(&t, &path, 9).unwrap();
        if sound {
            game.audio = Some(game.new_audio(ob_audio::audio::mixer::Mixer::offline(48_000)));
        }
        use ob_menus::frontend::options::action;
        for f in 0..seconds * 60 {
            let s = f as f32 / 60.0;
            // Slow enough at times for the reset's 60 mph gate.
            game.dev.replay_controls = Some(Controls {
                throttle: if s % 6.0 < 3.0 { 1.0 } else { 0.0 },
                brake: if s % 6.0 > 4.0 { 1.0 } else { 0.0 },
                steer: 0.5 * (s * 0.8).sin(),
                ..Default::default()
            });
            let row = match f {
                60 | 400 => Some(action::CAMERA),
                200 => Some(action::SHIFT_UP),
                260 => Some(action::SHIFT_DOWN),
                350 | 700 => Some(action::RESET),
                _ => None,
            };
            if let Some(row) = row {
                let mut acts = [false; 18];
                acts[row] = true;
                game.dispatch(None, None, acts, &mut || {}).unwrap();
            }
            game.advance(1.0 / 60.0).unwrap();
        }
        game.end_recording("quit");
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        text
    }

    /// Free roam recorded with its traffic, the camera, shift and reset presses replays on the world alone, with
    /// sound and without: every line the recording's at every rate.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_recorded_free_roam_drive_replays_line_for_line_at_any_rate() {
        use ob_map::tools::map::sim::format::{ACT_CAMERA, ACT_RESET, ACT_SHIFT_DOWN, ACT_SHIFT_UP};
        for sound in [false, true] {
            let run = roam_record(16, sound);
            let acts = run
                .lines()
                .filter_map(|l| Line::parse(l).unwrap())
                .fold(0, |a, l| if let Line::Input(i) = l { a | i.acts } else { a });
            assert_eq!(acts, ACT_CAMERA | ACT_RESET | ACT_SHIFT_DOWN | ACT_SHIFT_UP, "every press took effect");
            for fps in [30.0, 60.0, 120.0, 200.0] {
                let again = replay_result_at("rec-roam", Some(ROAM_AT), &run, fps).unwrap();
                assert_same_run(&run, &again, &format!("sound {sound}, {fps} fps"));
            }
        }
    }

    /// Free roam's reset keeps the system's maths on the world crate (`ResetRoads::angles`): on every reset zone and
    /// every road direction of the game's free roam the bits recorded runs were made with. The deterministic maths
    /// gives others there, so taking it would need a new version of the run files.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn free_roams_reset_directions_are_the_same_bits_as_before() {
        let game = Game::new().unwrap();
        let roads = crate::input::reset_roads(&game.game_data, 0);
        let f = &roads.routes.as_ref().expect("the free-roam roads").file;
        let mut dirs: Vec<Vec2> = roads.zones.iter().map(|z| z.direction).collect();
        for (r, rec) in f.records.iter().enumerate() {
            for cp in 0..rec.points.len() {
                dirs.extend([false, true].map(|back| f.direction(r, cp, back)));
            }
        }
        assert!(dirs.len() > 1000 && !roads.zones.is_empty());
        let (a, det) = (roads.angles, ob_world::explore::ResetAngles::default());
        let mut other = 0;
        for d in dirs {
            let h = d.y.atan2(d.x);
            assert_eq!((a.heading)(d).to_bits(), h.to_bits(), "{d}");
            let (u, v) = ((a.direction)(h), Vec2::new(h.cos(), h.sin()));
            assert_eq!([u.x.to_bits(), u.y.to_bits()], [v.x.to_bits(), v.y.to_bits()], "{h}");
            other += usize::from((det.heading)(d).to_bits() != h.to_bits());
        }
        assert!(other > 0, "the deterministic maths gives the same bits here: the reset can take it");
    }

    /// Portable runs, end to end with the real game (docs/modding/asset-format/runs.md, 3.9): a run records what the
    /// simulation read; with a texture pack changed it re-simulates to the same hashes; without its gameplay data
    /// (the mod's wall here) it is refused in words and stays a ghost; a run without inputs is ghost only.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_run_re_simulates_with_a_texture_pack_changed_and_is_refused_without_its_gameplay_mod() {
        use ob_map::tools::map::sim::portable;
        let hashes = |t: &str| -> Vec<String> { t.lines().filter(|l| l.starts_with("H ")).map(str::to_string).collect() };
        let run = driven_record_in("portable-run", 8.0, ob_world::SessionRules::OFF, true, Channels { drive: true, hash: true, inputs: true, ai: false });
        let Some(Line::Header(h)) = Line::parse(run.lines().next().unwrap()).unwrap() else { panic!("no header") };
        eprintln!("recorded: {}", run.lines().next().unwrap());
        assert!(h.inputs && h.build == portable::build() && h.data != 0 && h.settings.is_empty(), "{h:?}");
        assert_eq!(portable::label(&h), "Re-simulates on any PC (mods)");
        ob_asset_format::kinds::run::check_run(&run).unwrap();
        let first = hashes(&run);
        eprintln!("{} state hashes", first.len());
        assert!(first.len() > 50);
        // The same data: the same hashes.
        assert_eq!(hashes(&replay_result_in("portable-run", &run, 60.0).unwrap()), first, "the run re-simulates as recorded");
        // A texture pack of the mod (looks only) changes nothing: the same data hash, the same hashes.
        let tex = store::maps_dir().join("portable-run").join(store::TEXTURES).join("world");
        std::fs::create_dir_all(&tex).unwrap();
        std::fs::write(tex.join("stand_in.png"), b"not a picture: a looks-only file").unwrap();
        ob_assets::tools::map::reload_active();
        assert_eq!(own_data_hash("portable-run"), h.data, "a texture pack is not gameplay data");
        let with_pack = replay_result_in("portable-run", &run, 120.0).unwrap();
        assert_eq!(hashes(&with_pack), first, "with only a texture pack changed the run re-simulates identically");
        // The gameplay data changed (a wall in the mod): refused, in words, and the run still reads as a ghost.
        let wall = ob_map::tools::map::format::CollisionEdit::Wall {
            id: "wall-1".into(),
            region: "L4RA".into(),
            from: Vec3::new(0.0, 0.0, 0.0),
            to: Vec3::new(5.0, 0.0, 0.0),
            height: 2.0,
            surface: 16,
        };
        sprint_mod_with(&Game::new().unwrap(), "portable-run", Vec::new(), vec![wall]);
        ob_assets::mod_packs::gameplay::pin_for_tests(Some(own_data_hash("portable-run")));
        let refused = replay_result_in("portable-run", &run, 60.0).unwrap_err();
        eprintln!("refused: {refused}");
        assert!(refused.contains("not re-simulated") && refused.contains("gameplay data") && refused.contains("ghost"), "{refused}");
        let src = std::env::temp_dir().join(format!("ob-portable-ghost-{}.obrun", std::process::id()));
        std::fs::write(&src, &run).unwrap();
        let why = Game::new().unwrap().replay_refusal(&src).expect("the window's take-over shows it as a ghost instead");
        let _ = std::fs::remove_file(&src);
        eprintln!("take-over: {why}");
        assert!(why.contains("gameplay"), "{why}");
        assert!(ob_map::tools::map::sim::ghost::GhostRun::read(&run).is_ok(), "it plays as a ghost");
        // Back as it was, it re-simulates again.
        sprint_mod_with(&Game::new().unwrap(), "portable-run", Vec::new(), Vec::new());
        ob_assets::mod_packs::gameplay::pin_for_tests(Some(own_data_hash("portable-run")));
        assert_eq!(hashes(&replay_result_in("portable-run", &run, 60.0).unwrap()), first);
        // Another gameplay setting is refused too.
        let mut other = run.clone();
        other = other.replacen(" inputs=1", " settings=free-purge inputs=1", 1);
        let e = replay_result_in("portable-run", &other, 60.0).unwrap_err();
        eprintln!("refused: {e}");
        assert!(e.contains("gameplay settings") && e.contains("free-purge"), "{e}");
    }

    thread_local! {
        /// The garage the test's recording and replay games have: a profile with this car and these performance
        /// parts (none: the run names its car, 240SX).
        static GARAGE: std::cell::RefCell<Option<(&'static str, Vec<u8>)>> = const { std::cell::RefCell::new(None) };
    }

    fn hashes(run: &str) -> Vec<String> {
        run.lines().filter(|l| l.starts_with("H ")).map(str::to_string).collect()
    }

    fn garage_profile(game: &mut Game) -> Option<Profile> {
        let (car, perf) = GARAGE.with(|g| g.borrow().clone())?;
        let mut p = Profile::new("GARAGE_TEST");
        p.skip_intro(&game.game_data.career, &game.game_data.root, car, &mut game.rng);
        p.perf = perf.into_iter().collect();
        Some(p)
    }

    /// A run recorded with the player's garage car (no `car=`) carries that car: replayed on a PC with another garage
    /// it starts the recorded car, not the local profile's, and re-simulates identically; a part this game lacks
    /// refuses in words.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_run_of_the_garage_car_replays_the_recorded_car_in_another_garage() {
        use ob_map::tools::map::sim::portable::Garage;
        GARAGE.with(|g| *g.borrow_mut() = Some(("PEUGOT", vec![1, 2, 3])));
        let run = driven_record(4.0);
        let head = run.lines().next().unwrap();
        eprintln!("recorded: {head}");
        let Some(Line::Header(h)) = Line::parse(head).unwrap() else { panic!("no header") };
        assert!(h.car.is_empty() && h.garage.starts_with("1;PEUGOT;"), "{head}");
        assert!(ob_map::tools::map::sim::portable::label(&h).starts_with("Re-simulates on any PC"));
        ob_asset_format::kinds::run::check_run(&run).unwrap();
        let first = hashes(&replay_result(&run, 60.0).unwrap());
        // Another garage here: another car with other upgrades. The replay still starts the recorded one.
        GARAGE.with(|g| *g.borrow_mut() = Some(("240SX", vec![])));
        let again = hashes(&replay_result(&run, 60.0).unwrap());
        assert_eq!(first, again, "the replay took the run's car, not this garage's");
        GARAGE.with(|g| *g.borrow_mut() = None);
        assert_eq!(first, hashes(&replay_result(&run, 120.0).unwrap()));
        // A different recorded car is a different drive (the replay would differ if it took the profile's).
        GARAGE.with(|g| *g.borrow_mut() = Some(("240SX", vec![])));
        let other = driven_record(4.0);
        assert_ne!(hashes(&other), first);
        GARAGE.with(|g| *g.borrow_mut() = None);
        // A part this game lacks refuses in words.
        let g = Garage { car: "PEUGOT".into(), parts: vec![(9, 0xDEAD_BEEF)], perf: vec![] };
        let lacking = run.replacen(&h.garage, &g.encode(), 1);
        let e = replay_result(&lacking, 60.0).unwrap_err();
        eprintln!("refused: {e}");
        assert!(e.contains("parts this game does not have") && e.contains("ghost"), "{e}");
        let src = std::env::temp_dir().join(format!("ob-garage-parts-{}.obrun", std::process::id()));
        std::fs::write(&src, &lacking).unwrap();
        assert!(Game::new().unwrap().replay_refusal(&src).unwrap().contains("parts this game does not have"));
        let _ = std::fs::remove_file(&src);
    }

    thread_local! {
        /// The Keyboard Steering level the test's recording and replay games are set to (0: the native level).
        static KB_STEER: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    }

    /// Keyboard Steering shapes the steer after the run's inputs are taken, so a run driven with it must not claim to
    /// re-simulate where it is off (and the other way round): the header says which, and the replay refuses with that.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_run_driven_with_keyboard_steering_is_refused_where_it_is_off() {
        KB_STEER.with(|k| k.set(1));
        let run = driven_record(3.0);
        let head = run.lines().next().unwrap();
        eprintln!("recorded: {head}");
        assert!(head.contains(" settings=kb-steer-1 "), "{head}");
        // Off here: refused, in words.
        KB_STEER.with(|k| k.set(0));
        let e = replay_result(&run, 60.0).unwrap_err();
        eprintln!("refused: {e}");
        assert!(e.contains("gameplay settings") && e.contains("kb-steer-1") && e.contains("ghost"), "{e}");
        // On at the other level: refused too. On as recorded: it re-simulates.
        KB_STEER.with(|k| k.set(2));
        assert!(replay_result(&run, 60.0).unwrap_err().contains("kb-steer-1"));
        KB_STEER.with(|k| k.set(1));
        assert!(replay_result(&run, 60.0).is_ok());
        // A native run is refused where it is on.
        KB_STEER.with(|k| k.set(0));
        let native = driven_record(3.0);
        assert!(!native.lines().next().unwrap().contains("kb-steer"));
        KB_STEER.with(|k| k.set(1));
        assert!(replay_result(&native, 60.0).unwrap_err().contains("kb-steer-1"));
        KB_STEER.with(|k| k.set(0));
    }

    /// A run of the player's garage car (no `car=`: its parts and tuning are not in the file) is ghost only and says
    /// why, in the headless replay, the take-over and the run's label; a run with `car=` starts that car by itself.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_run_of_the_garage_car_is_ghost_only_and_one_with_a_car_replays_it() {
        let run = driven_record(3.0);
        let head = run.lines().next().unwrap();
        assert!(head.contains(" car=240SX "), "{head}");
        assert!(replay_result(&run, 60.0).is_ok(), "an explicit car re-simulates");
        let garage = run.replacen(" car=240SX", "", 1);
        let Some(Line::Header(h)) = Line::parse(garage.lines().next().unwrap()).unwrap() else { panic!("no header") };
        assert_eq!(ob_map::tools::map::sim::portable::label(&h), "Ghost only");
        let e = replay_result(&garage, 60.0).unwrap_err();
        eprintln!("refused: {e}");
        assert!(e.contains("your garage's car") && e.contains("parts and tuning are not in the run"), "{e}");
        let src = std::env::temp_dir().join(format!("ob-garage-{}.obrun", std::process::id()));
        std::fs::write(&src, &garage).unwrap();
        let why = Game::new().unwrap().replay_refusal(&src).expect("the take-over shows it as a ghost instead");
        let _ = std::fs::remove_file(&src);
        assert!(why.contains("your garage's car"), "{why}");
    }

    /// A run recorded without the inputs channel is ghost only: Studio says so, the game does not re-simulate it.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_run_without_inputs_is_ghost_only() {
        use ob_map::tools::map::sim::portable;
        let c = Channels { drive: true, hash: true, inputs: false, ai: false };
        let run = driven_record_channels(3.0, ob_world::SessionRules::OFF, true, c);
        let Some(Line::Header(h)) = Line::parse(run.lines().next().unwrap()).unwrap() else { panic!("no header") };
        eprintln!("recorded: {}", run.lines().next().unwrap());
        assert!(!h.inputs && !h.build.is_empty());
        assert_eq!(portable::label(&h), "Ghost only");
        let e = replay_result(&run, 60.0).unwrap_err();
        eprintln!("refused: {e}");
        assert!(e.contains("no inputs"), "{e}");
        assert!(ob_map::tools::map::sim::ghost::GhostRun::read(&run).is_ok(), "it plays as a ghost");
    }

    /// Take over here: the run replayed to a tick, then the player's own input; the ticks before are the run's.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn taking_over_starts_at_the_runs_state_of_that_tick() {
        let run = driven_record(14.0);
        let src = std::env::temp_dir().join(format!("ob-takeover-{}.obrun", std::process::id()));
        let rec = std::env::temp_dir().join(format!("ob-takeover-rec-{}.obrun", std::process::id()));
        std::fs::write(&src, &run).unwrap();
        let mut game = Game::new().unwrap();
        game.profile = None;
        let c = Channels { drive: true, hash: true, inputs: true, ai: false };
        let t = crate::shell::cli::MapTest { folder: "rec-run".into(), race: Some("short".into()), car: Some("240SX".into()), channels: c, ..Default::default() };
        let header = game.start_feed(&src, 500).unwrap();
        game.rng = ob_core::game_rng::GameRng::boot(header.seed);
        game.boot_draws();
        game.start_map_test(&t).unwrap();
        game.start_recording(&t, &rec, header.seed).unwrap();
        game.feed_prefix(&header).unwrap();
        assert!(game.feed.is_none(), "the player drives from tick 500");
        assert_eq!(game.recorder.as_ref().unwrap().out.tick(), 500);
        for _ in 0..60 {
            game.advance(1.0 / 60.0).unwrap();
        }
        game.end_recording("quit");
        let text = std::fs::read_to_string(&rec).unwrap();
        let _ = (std::fs::remove_file(&src), std::fs::remove_file(&rec));
        let hashes = |t: &str| -> Vec<String> { t.lines().filter(|l| l.starts_with("H ")).map(str::to_string).collect() };
        let (a, b) = (hashes(&run), hashes(&text));
        assert_eq!(a[..500], b[..500], "the ticks before the take-over are the run's");
        assert!(b.len() >= 540 && a.len() > 540, "the player drove on: {} of {}", b.len(), a.len());
        assert_ne!(a[540], b[540], "the player's own (empty) input from there, not the run's");
    }

    /// A ghost of a recorded run: at every frame of every rate it is at the recorded tick of the race clock and at
    /// the recorded place; and the race with it has every frame and every state hash of the race without it.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_ghost_follows_its_run_at_any_rate_and_leaves_the_race_alone() {
        let text = simulate_channels(7, 30.0, Channels { drive: true, hash: true, inputs: false, ai: false });
        let run = ob_map::tools::map::sim::ghost::GhostRun::read(&text).unwrap();
        let (plain, plain_bits, none) = raced(60.0, 14.0, None);
        assert!(none.is_empty(), "no ghost unless asked");
        for fps in [30.0, 60.0, 120.0, 200.0] {
            let (frames, bits, seen) = raced(fps, 14.0, Some(&text));
            assert!(seen.len() > 100 && seen.iter().any(|s| s.2 > 1.0), "{fps} fps: the ghost was shown on {} frames, into the race", seen.len());
            for (tick, at, clock) in &seen {
                let p = run.poses.iter().find(|p| p.tick == *tick).expect("a recorded tick");
                assert_eq!(*at, p.car.position, "{fps} fps: the ghost at tick {tick} is where the run was");
                // The clock moves once per scene frame (two ticks apart) before the green; in the race it moves each tick.
                let slack = if *clock < 0.0 { 2.5 / 60.0 } else { 1.0 / 120.0 };
                assert!((p.time - clock).abs() <= slack, "{fps} fps: tick {tick} ({}) is the race clock {clock}", p.time);
            }
            if fps == 60.0 {
                assert_eq!(bits, plain_bits, "the player's car is the same with the ghost");
                assert!(frames == plain, "every frame and hash of the race is the same with the ghost");
            } else {
                let n = frames.len().min(plain.len());
                assert!(n > 300 && frames[..n] == plain[..n], "{fps} fps: the race is the same with the ghost");
            }
        }
    }

    /// `--ghost` refuses a run that is not complete or not of this race, in words.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_ghost_is_refused_for_an_incomplete_or_foreign_run() {
        let text = simulate_channels(7, 5.0, Channels { drive: true, hash: true, inputs: false, ai: false });
        let root = ob_core::game_root();
        let cut: String = text.lines().filter(|l| !l.starts_with("END")).map(|l| format!("{l}\n")).collect();
        let e = crate::enh::ghost::GhostCar::from_text(&root, &cut, Some("short"), None).err().unwrap().to_string();
        assert!(e.contains("no end line"), "{e}");
        let e = crate::enh::ghost::GhostCar::from_text(&root, &text, Some("other"), None).err().unwrap().to_string();
        assert!(e.contains("race short") && e.contains("race other"), "{e}");
        assert!(crate::enh::ghost::GhostCar::from_text(&root, &text, Some("short"), None).is_ok());
    }

    /// [`simulate`] as it ran before the world loop: the whole game's update each frame (`advance_ns`), with the
    /// state hash every tick and the drive channels. The reference the world loop must write byte for byte.
    fn simulate_on_game(seed: u64, seconds: f32) -> (String, &'static str) {
        sprint_mod_with(&Game::new().unwrap(), "sim-run", Vec::new(), Vec::new());
        let mut game = Game::new().unwrap();
        game.profile = None;
        let t = crate::shell::cli::MapTest { folder: "sim-run".into(), race: Some("short".into()), car: Some("240SX".into()), ..Default::default() };
        let mut out = Streamer::with_channels(Vec::new(), Channels { hash: true, drive: true, ..Default::default() });
        game.rng = ob_core::game_rng::GameRng::boot(seed);
        game.boot_draws();
        game.start_map_test(&t).unwrap();
        out.header(game.run_header(&t, SimMode::Race, seed, out.channels)).unwrap();
        let mut world = 0.0f32;
        let why = loop {
            if world >= seconds {
                break "limit";
            }
            game.sim_autopilot();
            game.advance_ns(TICK_NS).unwrap();
            let dt = game.pacing.frame_world;
            world += dt.max(1.0 / 120.0);
            if let Some(why) = out.step(&game.stream_in(out.channels), SimMode::Race, dt).unwrap() {
                break why;
            }
        };
        out.end(why).unwrap();
        (String::from_utf8(out.out).unwrap(), why)
    }

    /// [`simulate`] through the world loop with the same channels as [`simulate_on_game`].
    fn simulate_on_world(seed: u64, seconds: f32) -> (String, &'static str) {
        sprint_mod_with(&Game::new().unwrap(), "sim-run", Vec::new(), Vec::new());
        let mut game = Game::new().unwrap();
        game.profile = None;
        let t = crate::shell::cli::MapTest { folder: "sim-run".into(), race: Some("short".into()), car: Some("240SX".into()), ..Default::default() };
        let run = SimRun { mode: SimMode::Race, stream: None, seed, seconds: Some(seconds) };
        let mut s = Streamer::with_channels(Vec::new(), Channels { hash: true, drive: true, ..Default::default() });
        let why = game.simulate(&t, &run, &mut s, &|| false).unwrap();
        s.end(why).unwrap();
        (String::from_utf8(s.out).unwrap(), why)
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_whole_simulated_race_on_the_world_loop_is_the_game_updates_run_byte_for_byte() {
        // The start scene, the countdown, the green light, the race, every racer's finish and the results: the run
        // file with a state hash every tick, as the game's whole update wrote it.
        let started = std::time::Instant::now();
        let (world, why) = simulate_on_world(3, 900.0);
        let on_world = started.elapsed();
        assert_eq!(why, "finish", "the race runs to its end on the world");
        assert!(world.lines().any(|l| l.starts_with("R ")), "the results are written");
        let started = std::time::Instant::now();
        let (game, game_why) = simulate_on_game(3, 900.0);
        eprintln!("world loop {on_world:?}, game update {:?}, {} lines", started.elapsed(), world.lines().count());
        assert_eq!(why, game_why);
        // The H record's root column (ob.run/1.5) is the one state hash (`ob_world::state_hash`): the world loop
        // computes it from its `World`, the game's update from the game, and every tick's agrees.
        assert!(game.lines().any(|l| l.starts_with("H ") && l.split(' ').count() == 4), "the game's run has its root column");
        assert!(world.lines().all(|l| !l.starts_with("H ") || l.split(' ').count() == 4), "and so has the world loop's");
        if world != game {
            let at = world.lines().zip(game.lines()).position(|(a, b)| a != b);
            panic!("the runs differ from line {at:?}: {:?} / {:?}", at.map(|i| world.lines().nth(i)), at.map(|i| game.lines().nth(i)));
        }
    }

    /// `--simulate-world` at a spot on Bayview's road for `seconds`, with the state hash every tick and the drive
    /// channels: through the game's whole update each frame (`on_game`, as it ran before the world loop) or as
    /// [`Game::simulate`] runs it now (the world loop).
    fn roam_run(seed: u64, seconds: f32, on_game: bool) -> (String, &'static str) {
        sprint_mod_with(&Game::new().unwrap(), "sim-roam-world", Vec::new(), Vec::new());
        let mut game = Game::new().unwrap();
        game.profile = None;
        let at = Vec3::new(-664.0, 759.0, 32.5);
        let t =
            crate::shell::cli::MapTest { folder: "sim-roam-world".into(), at: Some((at, 200.0)), ..Default::default() };
        let c = Channels { hash: true, drive: true, ..Default::default() };
        let mut out = Streamer::with_channels(Vec::new(), c);
        let why = if on_game {
            game.rng = ob_core::game_rng::GameRng::boot(seed);
            game.boot_draws();
            game.start_map_test(&t).unwrap();
            out.header(game.run_header(&t, SimMode::World, seed, c)).unwrap();
            let mut world = 0.0f32;
            loop {
                if world >= seconds {
                    break "limit";
                }
                game.advance_ns(TICK_NS).unwrap();
                let dt = game.pacing.frame_world;
                world += dt.max(1.0 / 120.0);
                if let Some(why) = out.step(&game.stream_in(c), SimMode::World, dt).unwrap() {
                    break why;
                }
            }
        } else {
            let run = SimRun { mode: SimMode::World, stream: None, seed, seconds: Some(seconds) };
            game.simulate(&t, &run, &mut out, &|| false).unwrap()
        };
        out.end(why).unwrap();
        (String::from_utf8(out.out).unwrap(), why)
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_simulated_free_roam_on_the_world_loop_is_the_game_updates_run_byte_for_byte() {
        // Free roam's traffic around the parked car: the run file with a state hash every tick, as the game's whole
        // update wrote it.
        let (world, why) = roam_run(5, 60.0, false);
        assert_eq!(why, "limit");
        let traffic: std::collections::HashSet<u32> = world
            .lines()
            .filter_map(|l| Line::parse(l).unwrap())
            .filter_map(|l| if let Line::Frame(f) = l { Some(f) } else { None })
            .flat_map(|f| f.cars.into_iter().filter(|c| c.kind == CarKind::Traffic).map(|c| c.id))
            .collect();
        assert!(traffic.len() > 3, "the traffic drives in the run: {} cars", traffic.len());
        let (game, game_why) = roam_run(5, 60.0, true);
        assert_eq!(why, game_why);
        // Both write the root hash (`ob_world::state_hash`: the world loop from its `World`, the game's update from
        // the game), and every tick's agrees, free roam's traffic and encounters included.
        assert!(world.lines().any(|l| l.starts_with("H ") && l.split(' ').count() == 4), "the world loop's root column");
        assert!(game.lines().any(|l| l.starts_with("H ") && l.split(' ').count() == 4), "the game's root column");
        assert!(world.lines().count() > 3000, "{} lines", world.lines().count());
        if world != game {
            let at = world.lines().zip(game.lines()).position(|(a, b)| a != b);
            panic!(
                "the runs differ from line {at:?}: {:?} / {:?}",
                at.map(|i| world.lines().nth(i)),
                at.map(|i| game.lines().nth(i))
            );
        }
    }

    /// Career-style free roam with its encounter racers for `seconds`, no career, the opt-in Outrun Variety as
    /// `variety` says, a parked racer due a new car: on the game's update each frame (`on_game`) or the world loop with
    /// the game beside it. The run and the racers' cars at its end.
    fn variety_run(seconds: f32, variety: bool, on_game: bool) -> (String, Vec<String>) {
        let mut game = Game::new().unwrap();
        // After the game is made: that puts the saved options in force.
        ob_settings::qol::set_outrun_variety(variety);
        let mut profile = Profile::new("VARIETY");
        profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
        game.profile = Some(profile);
        game.rng = ob_core::game_rng::GameRng::boot(11);
        game.boot_draws();
        game.explore(Some(ROAM_AT)).unwrap();
        game.profile = None;
        let e = game.sim.encounters.as_mut().expect("the encounter racers");
        e.ready();
        e.variety[1] = true;
        let mut out = Streamer::with_channels(Vec::new(), Channels { hash: true, drive: true, ..Default::default() });
        if on_game {
            let mut world = 0.0f32;
            while world < seconds {
                game.advance_ns(TICK_NS).unwrap();
                let dt = game.pacing.frame_world;
                world += dt.max(1.0 / 120.0);
                assert_eq!(out.step(&game.stream_in(out.channels), SimMode::World, dt).unwrap(), None);
            }
        } else {
            let input = game.world_loop_input();
            let end = game.on_world(|game, world, clock| {
                let side = &mut crate::enh::side::GameSide { game, sound: false };
                ob_world::world_loop::run_beside(world, clock, &input, &mut out, TICK_NS, seconds, &|| false, side)
            });
            assert_eq!(end.unwrap(), "limit");
        }
        out.end("limit").unwrap();
        let cars = game.sim.encounters.as_ref().unwrap().cars.iter().map(|c| c.car.car_type.name.clone()).collect();
        (String::from_utf8(out.out).unwrap(), cars)
    }

    /// The headless free roam runs Outrun Variety's loads beside the world (`enh::side`): the racer's new car comes on
    /// the tick it comes on under the game's whole update, and every tick's state is the same.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn outrun_variety_on_the_world_loop_is_the_game_updates_run() {
        // It sets the Outrun Variety global (docs/developing/test-determinism.md).
        crate::tests::test_isolation::exclusive();
        // The new car is taken a fixed number of ticks after it was asked for, not when its thread is done.
        ob_assets::surface_maps::set_blocking(true);
        let (_, native) = variety_run(4.0, false, false);
        let (world, cars) = variety_run(4.0, true, false);
        let (game, game_cars) = variety_run(4.0, true, true);
        ob_settings::qol::set_outrun_variety(false);
        ob_assets::surface_maps::set_blocking(false);
        assert_ne!(cars[1], native[1], "the parked racer has another car");
        assert_eq!(cars, game_cars);
        assert_same_run(&game, &world, "Outrun Variety");
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_simulated_race_streams_every_car_and_repeats_for_its_seed() {
        let (a, why) = simulate(7, 40.0);
        let lines: Vec<Line> = a.lines().filter_map(|l| Line::parse(l).unwrap()).collect();
        let Some(Line::Header(h)) = lines.first() else { panic!("the header first: {}", &a[..200.min(a.len())]) };
        assert_eq!((h.race.as_str(), h.checkpoints, h.seed), ("short", 3, 7));
        assert!(matches!(lines.last(), Some(Line::End(_))));
        let frames: Vec<&Frame> =
            lines.iter().filter_map(|l| if let Line::Frame(f) = l { Some(f) } else { None }).collect();
        assert!(frames.len() > 600, "{} frames", frames.len());
        let last = frames.last().unwrap();
        assert!(last.cars.iter().any(|c| c.kind == CarKind::Player));
        assert!(last.cars.iter().filter(|c| c.kind == CarKind::Racer).count() >= 1);
        // The AI drove the player's slot off the grid.
        let first = frames.iter().find(|f| f.time >= 0.0).unwrap().cars.iter().find(|c| c.id == 0).unwrap().position;
        let now = last.cars.iter().find(|c| c.id == 0).unwrap().position;
        assert!(first.distance(now) > 100.0, "the player's slot moved {} m", first.distance(now));
        assert!(lines.iter().any(|l| matches!(l, Line::Event(e) if e.kind == EventKind::Start)));
        assert!(
            lines.iter().any(|l| matches!(l, Line::Event(e) if e.kind == EventKind::Checkpoint)),
            "a checkpoint passed ({why})"
        );
        // Every car's look before its first tick, with its model and its
        // wheels each tick.
        let looks: Vec<&CarLook> =
            lines.iter().filter_map(|l| if let Line::Look(k) = l { Some(k) } else { None }).collect();
        for c in &last.cars {
            let k = looks.iter().rev().find(|k| k.id == c.id).expect("a look for every car");
            assert!(!k.model.is_empty());
            assert!(c.wheels.is_some_and(|w| w.lights & LIGHT_HEAD != 0), "car {} has its wheels and lights", c.id);
        }
        let player = looks.iter().find(|k| k.id == 0).unwrap();
        assert!(!player.parts.is_empty(), "the player's car's parts: {player:?}");
        // The asset format's run file, with its state hashes.
        let sum = ob_asset_format::kinds::run::check_run(&a).unwrap();
        assert_eq!((sum.schema.as_str(), sum.ended), (SCHEMA, true));
        let hashes: Vec<u64> =
            lines.iter().filter_map(|l| if let Line::Hash { tick, .. } = l { Some(*tick) } else { None }).collect();
        assert!(hashes.len() as u64 >= frames.len() as u64 / StateHash::EVERY, "{} hashes", hashes.len());
        assert_eq!(hashes.last(), Some(&last.tick), "the hash after the last tick");
        // The same seed: the same stream, byte for byte.
        let (b, _) = simulate(7, 40.0);
        assert!(a == b, "the stream repeats for its seed");
        // OB_SIM_DUMP=<file>: the whole race streamed there (a sample for
        // the editor's `--sim`).
        if let Some(path) = std::env::var_os("OB_SIM_DUMP") {
            let (full, why) = simulate(7, 900.0);
            std::fs::write(&path, &full).unwrap();
            let mod_file = store::maps_dir().join("sim-run").join(store::FILE);
            std::fs::copy(mod_file, std::path::Path::new(&path).with_extension("obmap")).unwrap();
            assert_eq!(why, "finish", "the race runs to its end");
        }
    }
}
