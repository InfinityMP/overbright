//! A recorded run replayed from its inputs (docs/modding/asset-format/runs.md, "Replay"): the run file's inputs
//! channel (`I`, `ob.run/1.2`) holds, for each tick, the tick's length, the driving controls the tick handed the
//! car, the actions held and what the tick's presses did (shift, reset, camera), all as exact numbers. A replay
//! starts the same test run (the header's race or spot, car, clock and seed) and, tick for tick, puts those inputs
//! back in place of the keys, pads and wheel; the world does the rest. Nothing else of the run is read back.
//!
//! `--replay <run> --replay-fps <n> --stream <file>` replays it headless at `n` frames a second (its frames drawn
//! nowhere, but cut as a window of that rate cuts them) and writes the replay's own run file, which a cross-rate
//! check compares with the run's state hashes tick for tick (Studio's Replay check, `studio runs replay-check`).
//! `--replay <run> --take-over <tick>` starts the window's test run with the run's first `tick` ticks replayed
//! before the window opens; from there the player drives (Studio's Take over here). Without `--replay` there is no
//! feed and the game reads its devices as always.
use crate::*;

use ob_map::tools::map::sim::format::{ACT_CAMERA, ACT_RESET, ACT_SHIFT_DOWN, ACT_SHIFT_UP, Input, Line};

/// The problem mark key of a recorded test run (F6: no other key of a test run's; the Mark Spot Key offers
/// F9..F12): a `mark` event in the run file at the tick, where the car is.
pub(crate) const MARK_KEY: KeyCode = KeyCode::F6;

/// A run's inputs, by tick (the run's ticks count from 0, one after the other: `sim::complete`).
pub(crate) struct Feed {
    inputs: Vec<Input>,
    /// The first tick the player drives (the feed ends there): the take-over tick, or the run's length.
    until: u64,
    /// A headless replay: the recording ends with the run, with the run's own end word.
    pub(crate) end: Option<String>,
}

impl Feed {
    /// The inputs of the run `text`; refused (in words) when the run is not complete or carries no inputs, or the
    /// take-over tick is not one of its ticks.
    pub(crate) fn read(
        text: &str,
        take_over: Option<u64>,
    ) -> std::result::Result<(Feed, ob_map::tools::map::sim::format::Header), String> {
        let info = ob_map::tools::map::sim::complete::check_complete(text)
            .map_err(|r| format!("the run is not complete: {r}"))?;
        if !info.inputs {
            return Err(
                "the run carries no inputs (it was recorded without the inputs channel), so it cannot be replayed"
                    .into(),
            );
        }
        if info.first_tick != 0 {
            return Err(format!("the run starts at tick {}, not 0", info.first_tick));
        }
        let inputs: Vec<Input> = text
            .lines()
            .filter(|l| l.starts_with("I "))
            .filter_map(|l| match Line::parse(l) {
                Ok(Some(Line::Input(i))) => Some(i),
                _ => None,
            })
            .collect();
        let len = inputs.len() as u64;
        let until = match take_over {
            Some(t) if t > len => return Err(format!("tick {t} is past the run's end ({len} ticks)")),
            Some(t) => t,
            None => len,
        };
        Ok((Feed { inputs, until, end: None }, info.header))
    }

    /// The inputs of tick `tick`, while the feed drives.
    fn at(&self, tick: u64) -> Option<&Input> {
        (tick < self.until).then(|| self.inputs.get(tick as usize)).flatten()
    }
}

impl Game {
    /// The recorded inputs of the tick under way (the recording's tick count is the run's).
    fn fed(&self) -> Option<&Input> {
        let tick = self.recorder.as_ref()?.out.tick();
        self.feed.as_ref()?.at(tick)
    }

    /// The tick's length: the recorded one while a feed drives (the run's ticks as they were), else the tick
    /// clock's.
    pub(crate) fn feed_dt(&self, dt: f32) -> f32 {
        self.fed().map_or(dt, |i| i.dt)
    }

    /// The driving controls and the actions held of the tick, while a feed drives. Its presses (shift, reset,
    /// camera) are done here first, as the keys' would have been.
    pub(crate) fn feed_controls(&mut self) -> Option<(Controls, u64)> {
        let i = *self.fed()?;
        if i.acts != 0 {
            self.replay_acts(
                i.acts & ACT_CAMERA != 0,
                i.acts & ACT_RESET != 0,
                i.acts & ACT_SHIFT_UP != 0,
                i.acts & ACT_SHIFT_DOWN != 0,
            );
        }
        let c = Controls {
            throttle: i.throttle,
            brake: i.brake,
            handbrake: i.handbrake,
            steer: i.steer,
            nitrous: i.nitrous,
            wheel: i.wheel,
            ..Default::default()
        };
        Some((c, i.held))
    }

    /// The actions held for the tick's hydraulics: the recorded ones while a feed drives.
    pub(crate) fn feed_held(&self) -> Option<u64> {
        self.fed().map(|i| i.held)
    }

    /// The tick's driving controls and actions held as the run file's inputs channel notes them (read only).
    pub(crate) fn note_input(&mut self, c: &Controls, held: u64) {
        if let Some(r) = self.recorder.as_mut().filter(|r| r.out.channels.inputs) {
            let i = r.out.input.get_or_insert_with(Input::default);
            (i.throttle, i.brake, i.handbrake, i.steer, i.wheel, i.nitrous, i.held) =
                (c.throttle, c.brake, c.handbrake, c.steer, c.wheel, c.nitrous, held);
        }
    }

    /// A press the tick did (`ACT_*`), for the inputs channel.
    pub(crate) fn note_act(&mut self, act: u8) {
        if let Some(r) = self.recorder.as_mut().filter(|r| r.out.channels.inputs) {
            r.out.input.get_or_insert_with(Input::default).acts |= act;
        }
    }

    /// Is this a recorded test run with the inputs channel, out of the menus (where a problem mark can be dropped)?
    pub(crate) fn recording_inputs_in_test_run(&self) -> bool {
        crate::shell::cli::MAP_TEST.get().is_some()
            && !matches!(self.mode, Mode::Menu(_))
            && self.recorder.as_ref().is_some_and(|r| r.out.channels.inputs)
    }

    /// The problem mark key: a mark in the recording at this tick, shown on the HUD line for 3 s. False (the key
    /// does nothing here) outside a recorded test run or away from the road (a menu).
    pub(crate) fn drop_mark(&mut self) -> bool {
        if !self.recording_inputs_in_test_run() {
            return false;
        }
        let Some(r) = self.recorder.as_mut() else { return false };
        r.out.marks += 1;
        let n = r.out.marked_count();
        log::info!("problem mark {n} at tick {}", r.out.tick());
        self.hud_state.toast = Some((format!("PROBLEM MARKED ({n})"), self.now() + 3000.0));
        true
    }

    /// After a recorded tick: the feed ends at its last tick (the player takes over, or a headless replay ends).
    pub(crate) fn feed_after_tick(&mut self) {
        let (Some(f), Some(r)) = (self.feed.as_ref(), self.recorder.as_ref()) else { return };
        if r.out.tick() < f.until {
            return;
        }
        let f = self.feed.take().expect("a feed");
        match f.end {
            Some(why) => self.end_recording(&why),
            None => log::info!("replay: the player takes over at tick {}", f.until),
        }
    }

    /// Why the run at `path` is not re-simulated here, in words (None: it is, or the file does not read: the replay
    /// says that itself). The window's take-over shows such a run as a ghost instead.
    pub(crate) fn replay_refusal(&self, path: &std::path::Path) -> Option<String> {
        let text = std::fs::read_to_string(path).ok()?;
        let (_, header) = match Feed::read(&text, None) {
            Ok(r) => r,
            Err(e) => return Some(e),
        };
        let kb_steer = self.settings.enh.pad.kb_steer;
        if let Err(why) = ob_map::tools::map::sim::portable::check(&header, &crate::enh::sim_stream::portable_here(kb_steer)) {
            return Some(why.words());
        }
        self.garage_refusal(&header)
    }

    /// Why the garage car the run carries (`garage=`) cannot be started here: a car or a part this game does not
    /// have (a part of a pack or mod this PC lacks). None: no garage, or it starts.
    pub(crate) fn garage_refusal(&self, header: &ob_map::tools::map::sim::format::Header) -> Option<String> {
        if !header.car.is_empty() || header.garage.is_empty() {
            return None;
        }
        let g = ob_map::tools::map::sim::portable::Garage::decode(&header.garage).ok()?;
        if !self.game_data.car_types.iter().any(|c| c.name.eq_ignore_ascii_case(&g.car)) {
            return Some(format!("the run's car {} is not in this game (a car of a pack or mod this PC lacks), so it is not re-simulated; it plays as a ghost", g.car));
        }
        let missing: Vec<String> = g
            .parts
            .iter()
            .filter(|&&(slot, hash)| self.game_data.parts.find(&g.car, usize::from(slot), Some(hash), None).is_none())
            .map(|&(slot, hash)| format!("slot {slot:#x} part {hash:#010x}"))
            .collect();
        (!missing.is_empty()).then(|| {
            format!(
                "the run's {} is fitted with parts this game does not have ({}): a part of a pack or mod this PC lacks, so it is not re-simulated; it plays as a ghost",
                g.car,
                missing.join(", ")
            )
        })
    }

    /// `--replay <run>`: the feed of the run (`take_over`: the window's run; none: a headless replay), and the
    /// run's seed, which the run is started with.
    pub(crate) fn start_feed(
        &mut self,
        path: &std::path::Path,
        take_over: Option<u64>,
    ) -> Result<ob_map::tools::map::sim::format::Header> {
        let text = std::fs::read_to_string(path).with_context(|| format!("--replay {}", path.display()))?;
        let (mut feed, header) =
            Feed::read(&text, take_over).map_err(|e| anyhow::anyhow!("--replay {}: {e}", path.display()))?;
        if take_over.is_none() {
            let end = text.lines().rev().find_map(|l| l.strip_prefix("END ")).unwrap_or("quit");
            feed.end = Some(end.to_string());
        }
        log::info!(
            "replay: {} ticks of {}{}",
            feed.until,
            path.display(),
            take_over.map_or(String::new(), |t| format!(", the player from tick {t}"))
        );
        self.feed = Some(feed);
        Ok(header)
    }

    /// A run recorded with sound replays with sound's part of each tick (its draws on the game's random numbers),
    /// on a mixer with no device: nothing is heard.
    pub(crate) fn replay_sound(&mut self, header: &ob_map::tools::map::sim::format::Header) {
        if header.sound == Some(true) && self.audio.is_none() {
            self.audio = Some(self.new_audio(ob_audio::audio::mixer::Mixer::offline(48_000)));
        }
    }

    /// The window's take-over: the run's ticks before the take-over tick replayed now, before the window opens
    /// (as fast as they compute, with the run's sound on a mixer with no device), so the player starts at that
    /// tick's state; the window then opens its own sound.
    pub(crate) fn feed_prefix(&mut self, header: &ob_map::tools::map::sim::format::Header) -> Result<()> {
        let quiet = self.audio.is_none();
        self.replay_sound(header);
        while self.feed.is_some() && self.recorder.is_some() {
            self.advance_ns(TICK_NS)?;
        }
        if quiet {
            self.audio = None;
        }
        Ok(())
    }
}

/// One update of the original's 60 fps cadence, ns.
const TICK_NS: u64 = 1_000_000_000 / 60;

/// `--replay <run> --replay-fps <n> --stream <file>`: the run replayed headless at `n` frames a second into the
/// file (the run's channels; its end word when every tick was replayed). The test is started as the run was: its
/// seed, then the start-up's draws, then the test.
pub(crate) fn run(game: &mut Game, t: &crate::shell::cli::MapTest) -> Result<()> {
    let (Some(path), Some(fps), Some(out)) = (t.replay.as_ref(), t.replay_fps, t.stream_path()) else {
        anyhow::bail!("--replay-fps needs --replay <run> and --stream <file>");
    };
    let text = std::fs::read_to_string(path).with_context(|| format!("--replay {}", path.display()))?;
    let (_, header) = Feed::read(&text, None).map_err(|e| anyhow::anyhow!("--replay {}: {e}", path.display()))?;
    // A run re-simulates only where the simulation reads what it was recorded with (portable.rs).
    if let Err(why) = ob_map::tools::map::sim::portable::check(&header, &crate::enh::sim_stream::portable_here(game.settings.enh.pad.kb_steer)) {
        anyhow::bail!(
            "--replay {}: the run is not re-simulated: {} (show it as a ghost with --ghost {})",
            path.display(),
            why.words(),
            path.display()
        );
    }
    if let Some(why) = game.garage_refusal(&header) {
        anyhow::bail!("--replay {}: the run is not re-simulated: {why} (show it as a ghost with --ghost {})", path.display(), path.display());
    }
    if header.rules {
        game.session_rules = ob_world::SessionRules::VERIFIED;
    }
    // The replay's own file has every channel, so it is compared with the run tick for tick.
    let mut t = t.clone();
    // The run's own car (`car=`): the replay does not take another from the command line or the profile.
    if t.car.is_none() && !header.car.is_empty() {
        t.car = Some(header.car.clone());
    } else if t.car.is_none() && t.garage.is_none() && !header.garage.is_empty() {
        // No car named: the car it was raced with, not the local profile's.
        t.garage = ob_map::tools::map::sim::portable::Garage::decode(&header.garage).ok();
    }
    t.channels = crate::enh::sim_stream::Channels { drive: true, hash: true, inputs: true, ai: false };
    let t = &t;
    game.rng = ob_core::game_rng::GameRng::boot(header.seed);
    game.boot_draws();
    game.start_map_test(t)?;
    game.start_recording(t, std::path::Path::new(&out), header.seed)?;
    game.replay_sound(&header);
    game.start_feed(path, None)?;
    let frame_ns = (1e9 / f64::from(fps)).round() as u64;
    // A frame of the rate at a time, until the run's last tick was replayed (or the run ended by itself).
    let mut frames = 0u64;
    while game.recorder.is_some() {
        game.advance_ns(frame_ns)?;
        frames += 1;
        if frames > 50_000_000 {
            anyhow::bail!("replay: no end after {frames} frames");
        }
    }
    game.feed = None;
    log::info!("replay: {} at {fps} fps in {frames} frames", path.display());
    Ok(())
}
