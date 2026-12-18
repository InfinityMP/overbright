//! Starting a verified time trial in the window (#734): the race a server's trial asks for, set up so the world the game
//! records is the one the server re-simulates (`ob_world::setup::time_trial`, docs/developing/trials.md): the track's
//! route in one direction, the stock car, no opponents, no traffic and no start scene, on the generator the run's seed
//! gives, under a verified session's rules. The set-up goes through the game's own race load (`drive_to_grid`, the
//! world build's draws, the render infos), in the order `time_trial` makes the same draws, so the game's recording and
//! the server's re-simulation are the same file (`trial_parity` in `tests`).
use crate::flow::race_setup::mix_kind;
use crate::*;
use ob_net_proto::verified::{TrialInfo, attempt_word};
use ob_sim::rng_sites;

/// One attempt at a trial: what the server gave (the token binds the run to the trial and the key) and what the game
/// chose (the car, the seed).
#[derive(Clone, Debug)]
pub(crate) struct Attempt {
    pub(crate) trial: TrialInfo,
    pub(crate) token: [u8; 32],
    /// The car, one of the trial's class.
    pub(crate) car: String,
    /// The run's seed: the generator's state at the process start (the header's `seed=`).
    pub(crate) seed: u64,
}

impl Attempt {
    /// The header's `attempt=` value: the attempt's token in hex (the `build=`, `rules=1` and `inputs=1` words the
    /// server's checks and the verifier read come with every verified recording's header).
    pub(crate) fn header_attempt(&self) -> String {
        let word = attempt_word(&self.token);
        word.split_once('=').map_or(word.clone(), |(_, v)| v.to_string())
    }
}

impl Game {
    /// Why this game cannot record `trial` as the server asks, in plain words (None: it can). The re-simulation
    /// applies the game's own steering and the trial's settings, so options that change what the controls do refuse.
    pub(crate) fn trial_refusal(&self, trial: &TrialInfo) -> Option<String> {
        if !trial.settings.is_empty() {
            return Some("this trial asks for gameplay settings this game cannot set".into());
        }
        if self.settings.enh.pad.kb_steer_times().is_some() {
            return Some("Keyboard Steering is on: time trials use the game's own steering, so turn it off in the Controls options first".into());
        }
        if self.hydraulics_level() != 0 {
            return Some("the hydraulics option is on: turn it off to drive a time trial".into());
        }
        self.game_data
            .career
            .tracks
            .get(&trial.track)
            .is_none_or(|t| trial.backward && !t.reversible)
            .then(|| "this game has no such route".into())
    }

    /// Sets up `a`'s race on its grid (the loading screen as any race's), under a verified session's rules. The career
    /// save is let go for the load and handed back after, so nothing of it reaches the trial.
    pub(crate) fn start_trial(&mut self, a: &Attempt) -> Result<()> {
        if let Some(why) = self.trial_refusal(&a.trial) {
            anyhow::bail!(why);
        }
        self.drop_snapshot();
        self.session_rules = ob_world::SessionRules::VERIFIED;
        self.session_verdict = ob_world::Verdict::default();
        self.ensure_session_audio();
        self.endings_ahead_start();
        self.race_flow.next_round = None;
        self.race_flow.map_start = false;
        self.race_flow.event = None;
        self.sim.map_race = None;
        self.ghost_restart();
        // The run's own generator: the seed and the start-up's draws, as the verifier makes them.
        self.rng = ob_core::game_rng::GameRng::boot(a.seed);
        self.boot_draws();
        self.quick.parts = None;
        self.quick.car = Some(a.car.clone());
        self.test_clock = a.trial.clock.map(|s| s as f32);
        let profile = self.profile.take();
        let r = self.start_trial_loaded(a);
        self.profile = profile;
        if r.is_err() {
            self.session_rules = ob_world::SessionRules::OFF;
        }
        r
    }

    fn start_trial_loaded(&mut self, a: &Attempt) -> Result<()> {
        let track = self.game_data.career.tracks.get(&a.trial.track).context("the trial's track")?.clone();
        let mode = RaceMode::FreeRoam;
        self.sim.race_globals.quick_race(ob_world::setup::DIFFICULTY as u8, false);
        self.car_difficulty();
        let (route, at, _) = self.drive_to_grid(&track, u8::from(a.trial.backward), mode, 0, false)?;
        let laps = if route.loops { a.trial.laps.max(1) } else { 1 };
        // The trial's player options: the game's native defaults, whatever the player's own are.
        if let Some(d) = self.sim.drive.as_mut() {
            d.state.stability_off = true;
            d.state.manual = false;
            d.state.gear_request = None;
            d.car.car_type.handling.shift_window_scale =
                ob_assets::handling::drag_shift_scale(false, false, ob_world::setup::DIFFICULTY);
            d.car.car_type.handling.difficulty = ob_world::setup::DIFFICULTY;
        }
        let class = self.sim.drive.as_ref().map_or(3, |d| d.car.car_type.handling.performance_class);
        self.sim.roam_style = None;
        self.sim.roam_camera = None;
        self.sim.zone = (None, None, 0);
        let mut race =
            ob_world::setup::new_race(route, laps, mode, true, &self.game_data.tricks, class, true, at.truncate());
        race.reversed = a.trial.backward;
        race.start_gap = track.start_gap[usize::from(a.trial.backward)];
        race.start_kind = track.start_kind;
        // The world build's draws, then the player car's render info (`Game::start_round`'s order, no rivals).
        let early = self.audio_load_early(mix_kind(mode), true);
        race.racers.cars.rng = self.world_build();
        self.audio_load_late(early, true);
        self.race_world_cars(&mut race);
        ob_world::setup::finish_order(&mut race);
        race.scene_start = false;
        self.sim.scene = None;
        self.race_flow.restart = None;
        self.race_flow.last_race = None;
        self.mode = Mode::Race(race);
        self.hud_state.hud = Hud::default();
        self.sim.replay = None;
        let _ = rng_sites::render_info;
        Ok(())
    }

    /// The run file of `a`'s attempt starts to be written at `path` (inputs, the poses and the state hash of every
    /// tick, the portable-run words and the attempt's token in the header).
    pub(crate) fn start_trial_recording(&mut self, a: &Attempt, path: &std::path::Path) -> Result<()> {
        let channels = ob_world::stream::Channels { drive: true, hash: true, inputs: true, ai: false };
        let t = crate::shell::cli::MapTest {
            race: Some(a.trial.route.clone()),
            car: Some(a.car.clone()),
            clock: a.trial.clock.map(|s| s as f32),
            channels,
            ..Default::default()
        };
        self.start_recording_with(&t, path, a.seed, Some((a.trial.track, a.header_attempt())))
    }
}
