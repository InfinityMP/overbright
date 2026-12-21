//! The developer harness's hooks in the game's own paths (the
//! `dev-harness` feature). Without the feature each hook is a stub here that
//! returns what the harness's code does when no harness run set its state and
//! no check variable is set, so the shipped game runs the same and has no
//! harness code. With the feature each hook calls through [`DevHooks`], a table
//! of function pointers the `game` program fills at its start
//! ([`install`], from `ob_game_dev::dev::hooks::table`, the harness's crate over
//! this one); an empty table (a program that installed none) answers as the
//! stubs do. The harness's unit tests fill it at their start.
#[cfg(not(feature = "dev-harness"))]
pub(crate) use stubs::*;
#[cfg(feature = "dev-harness")]
pub(crate) use table::*;
#[cfg(feature = "dev-harness")]
pub use table::{DevHooks, install};

/// The world clock `--shot explore_rain` sets (as NFSU2_RAIN_CLOCK=162,
/// the bench's rain scene), as f32 bits; 0 = none. Only a shot sets it (the
/// harness, `ob-game-dev`; here so the unit tests' isolation puts it back).
#[cfg(feature = "dev-harness")]
pub static SHOT_RAIN_CLOCK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The game's own command line (`unknown_flag`'s message).
pub(crate) const USAGE: &str = "usage: game [--no-boot] [--editor] [--language <name>] | (--map-mod <folder> | --map-file <path>) (--map-race <id> | --map-at x,y,z,heading) [--map-result <file>] [--looks-live <folder>] [--studio-link <folder>] [--map-car <name>] [--map-clock <seconds>] [--map-mem-cap <MiB>] [--simulate | --simulate-world] [--stream <file>|-] [--sim-seed N] [--sim-seconds S] | --check-game [game folder] | --set-root <game folder> | --verify-cache [track ...] | --prepare | --crash-test | --support-file [folder] | --version | --help";

#[cfg_attr(feature = "dev-harness", allow(dead_code))]
mod stubs {
    use crate::{Controls, Game};
    use glam::Vec2;

    /// No harness run: an icon menu's accept waits for FORWARD's end.
    pub(crate) fn instant_forward() -> bool {
        false
    }

    /// No shot set a rain clock.
    pub(crate) fn rain_clock_override() -> Option<f32> {
        None
    }

    /// No NFSU2_RNG_PIN.
    pub(crate) fn rng_pin(_game: &mut Game, _at: &str) {}

    /// No NFSU2_STATE_HASH sink.
    pub(crate) fn record_state(_game: &Game, _dt: f32) {}

    /// No tick-cadence check (dev-harness and test builds only).
    pub(crate) fn check_tick_dt(_game: &Game, _dt: f32) {}

    /// No NFSU2_PREVIEW_LOG / NFSU2_DEV_SHOP.
    pub(crate) fn teleport(_game: &mut Game) {}

    /// No shared-traffic trace (`--flow server-world` with OB_SW_TRAFFIC): the cars a game sends.
    pub(crate) fn traffic_out(_batches: &[(f64, Vec<ob_world::traffic::shared::SharedCarState>)]) {}

    /// No shared-traffic trace: the cars a game receives.
    pub(crate) fn traffic_in(_batches: &[(f64, Vec<ob_net_proto::SharedCar>)]) {}

    /// No intro replay holds the controls.
    pub(crate) fn replay_controls(_game: &Game) -> Option<Controls> {
        None
    }

    /// No parity flow placed the player.
    pub(crate) fn parity_grid(_game: &Game) -> Option<Vec2> {
        None
    }

    /// No NFSU2_SHOT_SIZE.
    pub(crate) fn headless_size() -> Option<(u32, u32)> {
        None
    }

    /// No audio capture runs.
    pub(crate) fn audio_capture_frame(_game: &mut Game, _dt: f32) {}

    /// No audio capture renders the tick's frames.
    pub(crate) fn audio_tick_end(_game: &mut Game) {}

    /// No NFSU2_FRAME_TRACE (tick-snapshot measuring aid).
    pub(crate) fn frame_trace(_game: &Game, _poses: &crate::render::snapshot::FramePoses) {}

    /// The game's own flags: --no-boot, --editor, --check-game, --set-root,
    /// --verify-cache, --crash-test; any other flag is unknown (`--language`
    /// and its value are taken out first, `cli::MapTest::strip`).
    pub(crate) fn unknown_flag(args: &[String]) -> Option<&str> {
        const KNOWN: [&str; 7] =
            ["--no-boot", "--editor", "--check-game", "--set-root", "--verify-cache", "--crash-test", "--prepare"];
        args.iter().map(String::as_str).find(|a| a.starts_with('-') && !KNOWN.contains(a))
    }
}

#[cfg(feature = "dev-harness")]
mod table {
    use super::stubs;
    use crate::shell::command::Command;
    use crate::{Controls, Game};
    use glam::Vec2;

    /// The harness's hooks (`ob_game_dev::dev::hooks::table`), one field per hook
    /// below; each does what its stub's doc names when the harness is there.
    pub struct DevHooks {
        pub instant_forward: fn() -> bool,
        pub rain_clock_override: fn() -> Option<f32>,
        pub rng_pin: fn(&mut Game, &str),
        pub record_state: fn(&Game, f32),
        pub check_tick_dt: fn(&Game, f32),
        pub teleport: fn(&mut Game),
        pub traffic_out: fn(&[(f64, Vec<ob_world::traffic::shared::SharedCarState>)]),
        pub traffic_in: fn(&[(f64, Vec<ob_net_proto::SharedCar>)]),
        pub replay_controls: fn(&Game) -> Option<Controls>,
        pub parity_grid: fn(&Game) -> Option<Vec2>,
        pub headless_size: fn() -> Option<(u32, u32)>,
        pub audio_capture_frame: fn(&mut Game, f32),
        pub audio_tick_end: fn(&mut Game),
        pub frame_trace: fn(&Game, &crate::render::snapshot::FramePoses),
        pub unknown_flag: for<'a> fn(&'a [String]) -> Option<&'a str>,
        pub print_shot_list: fn(),
        pub playthrough_all: fn(Option<&str>) -> anyhow::Result<()>,
        pub run_command: fn(&mut Game, &Command) -> Option<anyhow::Result<()>>,
    }

    static HOOKS: std::sync::OnceLock<DevHooks> = std::sync::OnceLock::new();

    /// The program's start: the harness's hooks (once; a second call is
    /// ignored).
    pub fn install(hooks: DevHooks) {
        let _ = HOOKS.set(hooks);
    }

    /// The installed table (the `game` program's; the harness's unit tests,
    /// `ob-game-dev`, install it at their start; this crate's own have none).
    #[inline]
    fn hooks() -> Option<&'static DevHooks> {
        HOOKS.get()
    }

    pub(crate) fn instant_forward() -> bool {
        hooks().map_or_else(stubs::instant_forward, |h| (h.instant_forward)())
    }

    pub(crate) fn rain_clock_override() -> Option<f32> {
        hooks().map_or_else(stubs::rain_clock_override, |h| (h.rain_clock_override)())
    }

    pub(crate) fn rng_pin(game: &mut Game, at: &str) {
        if let Some(h) = hooks() {
            (h.rng_pin)(game, at);
        }
    }

    pub(crate) fn record_state(game: &Game, dt: f32) {
        if let Some(h) = hooks() {
            (h.record_state)(game, dt);
        }
    }

    pub(crate) fn check_tick_dt(game: &Game, dt: f32) {
        if let Some(h) = hooks() {
            (h.check_tick_dt)(game, dt);
        }
    }

    pub(crate) fn teleport(game: &mut Game) {
        if let Some(h) = hooks() {
            (h.teleport)(game);
        }
    }

    pub(crate) fn traffic_out(batches: &[(f64, Vec<ob_world::traffic::shared::SharedCarState>)]) {
        if let Some(h) = hooks() {
            (h.traffic_out)(batches);
        }
    }

    pub(crate) fn traffic_in(batches: &[(f64, Vec<ob_net_proto::SharedCar>)]) {
        if let Some(h) = hooks() {
            (h.traffic_in)(batches);
        }
    }

    pub(crate) fn replay_controls(game: &Game) -> Option<Controls> {
        // This crate's own unit tests have no table: the harness's hook reads the same field.
        #[cfg(test)]
        if hooks().is_none() {
            return game.dev.replay_controls;
        }
        hooks().and_then(|h| (h.replay_controls)(game))
    }

    pub(crate) fn parity_grid(game: &Game) -> Option<Vec2> {
        hooks().and_then(|h| (h.parity_grid)(game))
    }

    pub(crate) fn headless_size() -> Option<(u32, u32)> {
        hooks().and_then(|h| (h.headless_size)())
    }

    pub(crate) fn audio_capture_frame(game: &mut Game, dt: f32) {
        if let Some(h) = hooks() {
            (h.audio_capture_frame)(game, dt);
        }
    }

    pub(crate) fn audio_tick_end(game: &mut Game) {
        if let Some(h) = hooks() {
            (h.audio_tick_end)(game);
        }
    }

    pub(crate) fn frame_trace(game: &Game, poses: &crate::render::snapshot::FramePoses) {
        if let Some(h) = hooks() {
            (h.frame_trace)(game, poses);
        }
    }

    pub(crate) fn unknown_flag(args: &[String]) -> Option<&str> {
        match hooks() {
            Some(h) => (h.unknown_flag)(args),
            None => stubs::unknown_flag(args),
        }
    }

    /// `--shot-list`'s table (nothing without the harness's table).
    pub(crate) fn print_shot_list() {
        if let Some(h) = hooks() {
            (h.print_shot_list)();
        }
    }

    /// `--playthrough-all [seeds]`: several seeded playthroughs, each a child process.
    pub(crate) fn playthrough_all(seeds: Option<&str>) -> anyhow::Result<()> {
        hooks().map_or_else(|| Err(anyhow::anyhow!("--playthrough-all: no developer harness")), |h| (h.playthrough_all)(seeds))
    }

    /// A harness command's run once the game is made (`shell::cli::run`): the
    /// scripted modes' settings, then the self-tests, flows, playthrough, photo
    /// check, bench or shot; `None` for any other command (and with an empty table).
    pub(crate) fn run_command(game: &mut Game, command: &Command) -> Option<anyhow::Result<()>> {
        hooks().and_then(|h| (h.run_command)(game, command))
    }
}

/// The developer harness's and the tests' own state (were `Game`
/// fields; empty without `dev-harness` and outside tests).
#[derive(Default)]
pub struct DevState {
    /// Check aid (not native, the parity flow only): the original's player
    /// place at the green; the player takes the grid slot nearest it
    /// instead of its own draw, so it settles there as the original's did
    /// (before: moved 7 m after settling on another slot, the held car kept
    /// that slot's roll, rear loads 2.382 / 2.400 against the original's
    /// symmetric 2.391).
    #[cfg(feature = "dev-harness")]
    pub parity_grid_at: Option<glam::Vec2>,
    /// G35 (was the static REPLAY_CONTROLS): the pedals and steering of
    /// the frame being replayed from a log of the original (INTRO_FRAMES
    /// lines with the analog values), instead of the keyboard's: the Wine
    /// setup's idle pedals read 1/255.
    #[cfg(feature = "dev-harness")]
    pub replay_controls: Option<crate::Controls>,
    /// The FE sound ids played (tests).
    #[cfg(any(test, feature = "test-hooks"))]
    pub fe_played: Vec<u8>,
    /// `fe_played`'s length at each tick's sounds (`audio_frame`; tests:
    /// a sound played after it goes out with the next tick's).
    #[cfg(any(test, feature = "test-hooks"))]
    pub fe_heard: Vec<usize>,
}

/// Whether this process is the game's unit tests: this crate's own test
/// build, or a test binary over it that said so at its start
/// (`test_isolation::unit_tests_start`, the `test-hooks` feature). The test
/// paths in the game's code (each test thread's sandbox, the tests'
/// clipboard, the FE sounds' record) run only then, so a `game` program built
/// beside the tests (one `cargo test` turns `test-hooks` on for every crate it
/// builds) runs as it does without them.
#[inline]
pub fn unit_tests() -> bool {
    #[cfg(feature = "test-hooks")]
    return cfg!(test) || UNIT_TESTS.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "test-hooks"))]
    cfg!(test)
}

/// [`unit_tests`]: set by a test binary over this crate at its start.
#[cfg(feature = "test-hooks")]
pub(crate) static UNIT_TESTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
