//! What of the game runs beside the world's ticks in a headless run (`ob_world::world_loop::TickSide`): the opt-in
//! Outrun Variety's loads in free roam, counted on the game's tick clock, and, for a run recorded with sound under the
//! native rules, the sound's part of every tick. Natively the sound's random draws are on the shared generator
//! (docs/original/rng.md), which the state hash's root covers, so such a run's replay makes them again.
use crate::*;
use ob_world::session::RaceTick;
use ob_world::world_loop::TickSide;
use ob_world::{RoamCareer, TickReport, World};

/// The game beside a world it has handed over (`Game::on_world`).
pub(crate) struct GameSide<'a> {
    pub(crate) game: &'a mut Game,
    /// The sound's part of each tick too (a mixer is open, with no device).
    pub(crate) sound: bool,
}

/// A world with nothing in it, standing in while its state is the game's.
fn vacant() -> World {
    World::lend(None, (None, None), None, (None, None), Default::default(), Default::default())
}

impl GameSide<'_> {
    /// `f` on the game with the world's state in its place, as the game's own update has it.
    fn with_state(&mut self, world: &mut World, f: impl FnOnce(&mut Game)) {
        let (stamps, settings) = (world.stamps, world.settings);
        let resets = world.roam.as_mut().map(|r| std::mem::take(&mut r.env.resets)).unwrap_or_default();
        let game = &mut *self.game;
        game.settings.players[0].camera = settings.camera;
        game.give_world(std::mem::replace(world, vacant()));
        f(game);
        *world = game.take_world(game.pacing.tick_settings);
        (world.stamps, world.settings) = (stamps, settings);
        if let Some(r) = world.roam.as_mut() {
            r.env.resets = resets;
        }
    }
}

impl TickSide for GameSide<'_> {
    fn before(&mut self, world: &mut World, dt: f32) {
        if self.sound && world.outcome.is_none() {
            self.with_state(world, |game| {
                game.step_begin(dt);
                game.update_begin(dt);
            });
        } else {
            self.game.pacing.clocks.begin();
        }
    }

    fn career(&mut self) -> Option<&mut dyn RoamCareer> {
        Some(&mut *self.game)
    }

    fn after(&mut self, world: &mut World, report: TickReport, dt: f32) {
        // The race's end is the run's: nothing of the run file is left for the sound to reach.
        if self.sound && world.outcome.is_none() {
            self.with_state(world, |game| {
                let (race, scene) = game.take_report(report);
                if matches!(game.mode, Mode::Explore) {
                    let _ = game.update_roam(dt, scene);
                } else if race == Some(RaceTick::Go) {
                    game.tick_camera_motion(dt);
                }
                game.update_end(dt, (true, true));
                game.step_rest(dt);
            });
        } else {
            self.game.pacing.clocks.tick(dt, true, true);
        }
    }
}
