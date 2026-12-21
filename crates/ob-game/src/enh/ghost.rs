//! A ghost: `--ghost <run file>` on a window test run (`--map-race` or `--map-at`) shows the player's car of a
//! recorded run (docs/modding/asset-format/runs.md) as a see-through car in the race, put where it was at each
//! tick of the race clock (docs/modding/studio.md, "Runs"). The ghost only reads the file: it takes no part
//! in the simulation (no contact, no effect on a rival or the traffic, nothing in the state hash), is not asked
//! for by default, and is drawn with the car renderer's own screen-door fade at [`SHARE`].
use crate::*;

use ob_map::tools::map::sim::ghost::{Ghost, GhostRun};

/// How much of the ghost's car is drawn (the car renderer's screen-door share; 1 whole).
pub(crate) const SHARE: f32 = 0.45;

/// The ghost of a test run: the run's player car, its model built from the run's look.
pub(crate) struct GhostCar {
    pub(crate) ghost: Ghost,
    pub(crate) car: Car,
}

impl GhostCar {
    /// The ghost of the run text, for a test of `race` (None: free roam) on `track`. Refused, in words, when the
    /// run is incomplete, of another race or track, or its car cannot be built.
    pub(crate) fn from_text(root: &std::path::Path, text: &str, race: Option<&str>, track: Option<u16>) -> Result<GhostCar> {
        let run = GhostRun::read(text).map_err(|e| anyhow::anyhow!("{e}"))?;
        run.fits(race, track).map_err(|e| anyhow::anyhow!("{e}"))?;
        let parts = run.look.parts.iter().copied().collect();
        let mut car = Car::load_with(root, &run.look.model, &parts)
            .with_context(|| format!("the run's car {}", run.look.model))?;
        car.camber = run.look.camber();
        Ok(GhostCar { ghost: Ghost::new(run), car })
    }
}

impl Game {
    /// `--ghost <file>`, after the test run started: the ghost, or why the run cannot be raced against.
    pub(crate) fn start_ghost(&mut self, t: &crate::shell::cli::MapTest, path: &std::path::Path) -> Result<()> {
        let text = std::fs::read_to_string(path).with_context(|| format!("--ghost {}", path.display()))?;
        let track = self.sim.map_race.as_ref().map(|m| m.track);
        let g = GhostCar::from_text(&self.game_data.root, &text, t.race.as_deref(), track)
            .with_context(|| format!("--ghost {}", path.display()))?;
        log::info!("ghost: {} from {}", g.ghost.run.name, path.display());
        self.ghost = Some(g);
        Ok(())
    }

    /// After each update: the ghost goes to the recorded tick of the race clock (the update count in free roam).
    /// Reads the game, changes nothing in it.
    pub(crate) fn ghost_tick(&mut self) {
        let Some(g) = self.ghost.as_mut() else { return };
        match &self.mode {
            Mode::Race(r) => g.ghost.step(Some(r.timing.clock)),
            Mode::Explore => g.ghost.step(None),
            Mode::Menu(_) => {}
        }
    }

    /// The test run starts over: the ghost with it.
    pub(crate) fn ghost_restart(&mut self) {
        if let Some(g) = self.ghost.as_mut() {
            g.ghost.restart();
        }
    }
}
