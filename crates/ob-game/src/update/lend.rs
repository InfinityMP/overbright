//! The game's state lent to the world crate for a tick: `ob_world::World` runs every mode's tick (a race, free roam, the
//! race's ending scene behind the post-race screens), the game's own fields moved into it and back
//! (`World::lend`, `World::into_lent_parts`). The headless runs (`enh::sim_stream`, `enh::replay`) keep the world for
//! a whole run through the same two functions.
use crate::*;
use ob_world::race::RaceOutcome;
use ob_world::{RaceEnv, RaceSettings, Roam, RoamEnv, TickInputs, TickReport, World};

impl Game {
    /// The options a world's tick reads, as the tick's settings `ticks` and the play setup have them.
    pub(crate) fn race_settings(&self, ticks: crate::sim::TickSettings) -> RaceSettings {
        RaceSettings {
            lap_info: self.settings.players[0].lap_info,
            camera: self.settings.players[0].camera,
            fov_offset: Some(ticks.fov_offset),
            free_purge: ticks.free_purge,
        }
    }

    /// The game's state as a `World`, taken out of the game (which stands in free roam with no drive until
    /// [`Game::give_world`]; a menu stays): the drive, the scene and its characters, the shared generator, and the
    /// race with what it reads (`Mode::Race`), free roam's traffic, encounters and their state (`Mode::Explore`), or
    /// what the menus' tick reads.
    pub(crate) fn take_world(&mut self, ticks: crate::sim::TickSettings) -> World {
        let settings = self.race_settings(ticks);
        let (ai, route_triggers) = (self.sim.ai.take(), std::mem::take(&mut self.sim.route_triggers));
        let mut roam = None;
        let race = match std::mem::replace(&mut self.mode, Mode::Explore) {
            Mode::Race(race) => (Some(race), Some(RaceEnv { ai, route_triggers })),
            Mode::Menu(m) => {
                self.mode = Mode::Menu(m);
                (None, Some(RaceEnv { ai, route_triggers }))
            }
            Mode::Explore => {
                // 0x513D30 / 0x513E00: no outrun offered or engaged while a world
                // challenge runs (career +0xC08 = 0x85B948 set).
                let challenge =
                    self.career_world.challenge.is_some() && self.profile.is_some() && !self.race_flow.quick_free_run;
                roam = Some(Roam {
                    traffic: self.sim.traffic.take(),
                    encounters: self.sim.encounters.take(),
                    style: self.sim.roam_style.take(),
                    camera: self.sim.roam_camera.take(),
                    env: RoamEnv {
                        ai,
                        route_triggers,
                        tricks: std::mem::take(&mut self.game_data.tricks),
                        metric: self.settings.metric,
                        challenge,
                        outrun_road_gap: ticks.outrun_road_gap,
                        career: None,
                        resets: Default::default(),
                    },
                });
                (None, None)
            }
        };
        let rng = std::mem::take(&mut self.rng);
        World::lend(self.sim.drive.take(), race, roam, (self.sim.scene.take(), self.sim.crowd.take()), rng, settings)
    }

    /// [`Game::take_world`]'s state put back. Returns how the race ended, when it is over (it is back as the mode's
    /// race all the same: the flow's `finish_race` goes on from there).
    pub(crate) fn give_world(&mut self, world: World) -> Option<RaceOutcome> {
        let p = world.into_lent_parts();
        (self.sim.drive, self.sim.scene, self.sim.crowd, self.rng) = (p.drive, p.scene, p.crowd, p.rng);
        if let Some(env) = p.race_env {
            (self.sim.ai, self.sim.route_triggers) = (env.ai, env.route_triggers);
        }
        if let Some(race) = p.race {
            self.mode = Mode::Race(race);
        }
        if let Some(roam) = p.roam {
            (self.sim.traffic, self.sim.encounters, self.sim.roam_style, self.sim.roam_camera) =
                (roam.traffic, roam.encounters, roam.style, roam.camera);
            (self.sim.ai, self.sim.route_triggers, self.game_data.tricks) =
                (roam.env.ai, roam.env.route_triggers, roam.env.tricks);
        }
        p.outcome
    }

    /// The world's tick of the game's update, in whatever mode it is, and the race's outcome when the tick ended it.
    /// The collisions number from the stamps the update has lent around the whole tick.
    pub(super) fn world_tick(&mut self, dt: f32, controls: Controls) -> (TickReport, Option<RaceOutcome>) {
        let mut world = self.take_world(self.pacing.tick_settings);
        let report = world.step_lent(&TickInputs { controls, dt }, self);
        (report, self.give_world(world))
    }

    /// A frame of the scene holding the cars outside the tick (its start, its skip), on the world.
    pub(crate) fn world_scene_frame(&mut self, dt: f32) -> Option<ob_world::session::SceneTick> {
        let mut world = self.take_world(self.pacing.tick_settings);
        let tick = world.scene_frame(dt);
        self.give_world(world);
        tick
    }
}
