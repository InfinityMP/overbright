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
pub const TICK_NS: u64 = 1_000_000_000 / 60;

/// A run file being written by the window's test run.
pub struct Recorder {
    pub out: Streamer<Box<dyn std::io::Write>>,
    mode: SimMode,
}

/// What the run is asked for (`shell::cli::MapTest`'s simulate part).
#[derive(Clone, Debug, PartialEq)]
pub struct SimRun {
    pub mode: SimMode,
    /// None or `-`: standard output.
    pub stream: Option<String>,
    pub seed: u64,
    pub seconds: Option<f32>,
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
    pub fn stream_in(&self, channels: Channels) -> StreamIn<'_> {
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
    pub fn state_view(&self) -> ob_world::state_hash::StateView<'_> {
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
    pub fn root_hash(&self) -> u64 {
        ob_world::state_hash::root_of(&self.state_view())
    }

    /// The player's slot driven by the AI racer controller from the grid
    /// (once the race and its routes are there).
    pub fn sim_autopilot(&mut self) {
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
    pub fn run_header(&self, t: &crate::shell::cli::MapTest, mode: SimMode, seed: u64, channels: Channels) -> Header {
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
    pub fn start_recording(&mut self, t: &crate::shell::cli::MapTest, path: &std::path::Path, seed: u64) -> Result<()> {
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
    pub fn start_telemetry(&mut self, t: &crate::shell::cli::MapTest) -> Result<()> {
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
    pub fn end_recording(&mut self, why: &str) {
        if let Some(mut rec) = self.recorder.take() {
            let _ = rec.out.end(why);
        }
    }

    /// Run the simulation `t` asks for into `out`; `quit` stops it early.
    /// Returns why it ended.
    pub fn simulate<W: std::io::Write>(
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
    pub fn on_world<R>(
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
    pub fn world_loop_input(&self) -> ob_world::world_loop::LoopInput {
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
