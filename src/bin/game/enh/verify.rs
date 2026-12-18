//! The game's world source for the re-simulation library (`ob_verify`, docs/developing/verify.md): a recorded test
//! race's world built from the run's header and the player's own game files and mods, as the recording game built it
//! (the header's seed, the start-up's draws, the map mod's race on its base event's set-up), then handed to an
//! `ob_world::World` (`Game::race_world`). The library puts the run's inputs back on that world and compares; nothing
//! else of the game runs.
use crate::*;

use ob_map::tools::map::sim::format::SimMode;
use ob_verify::{RunFile, Start, WorldSource};

/// A map mod's test races, re-simulated from their runs.
#[cfg_attr(not(test), allow(dead_code, reason = "the game's tests use it now; Studio's and the game's verify commands come with #728"))]
pub(crate) struct GameSource {
    /// The mod folder the run's race is in (a run names its race, not its mod).
    pub(crate) folder: String,
}

#[cfg_attr(not(test), allow(dead_code, reason = "the game's tests use it now; Studio's and the game's verify commands come with #728"))]
impl GameSource {
    /// What this game is for the verifier: this build, and the gameplay data and settings the source re-simulates
    /// under, worded by the same functions the recorder writes a run's `data=` and `settings=` with
    /// (`Game::run_header`). A run recorded with another gameplay mod (or none, where this game has one) is refused.
    pub(crate) fn here(&self) -> ob_verify::Here {
        let kb_steer = options::Settings::load().enh.pad.kb_steer;
        ob_verify::Here::this_build(ob_assets::mod_packs::gameplay::data_hash(), &crate::enh::sim_stream::gameplay_settings(kb_steer))
    }
}

impl WorldSource for GameSource {
    fn start(&mut self, run: &RunFile) -> std::result::Result<Start, String> {
        let h = &run.header;
        if h.mode != SimMode::Race {
            return Err(
                "a free-roam run: its traffic and street racers are the game's, not the world crate's yet".into()
            );
        }
        let mut game = Game::new().map_err(|e| format!("the game's data: {e:#}"))?;
        game.profile = None;
        let t = crate::shell::cli::MapTest {
            folder: self.folder.clone(),
            race: Some(h.race.clone()),
            car: (!h.car.is_empty()).then(|| h.car.clone()),
            clock: h.clock,
            at: h.at,
            ..Default::default()
        };
        // As the recording started: its seed, the start-up's draws, the test.
        game.rng = ob_core::game_rng::GameRng::boot(h.seed);
        game.boot_draws();
        game.start_map_test(&t).map_err(|e| format!("the run's race: {e:#}"))?;
        if !matches!(game.mode, Mode::Race(_)) || game.sim.drive.is_none() {
            return Err("the run's race did not start".into());
        }
        let kb_steer = game.settings.enh.pad.kb_steer_times();
        let hydraulics = game.hydraulics_level();
        Ok(Start { world: game.race_world(), kb_steer, hydraulics })
    }
}
