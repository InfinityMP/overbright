//! The simulation's boundary (docs/developing/sim-session.md). A tick of the
//! world's simulation is one call, [`Session::step`]: what it reads from
//! outside itself comes in as a [`TickInput`], what the rest of the game
//! takes from it goes out as [`TickEvents`]. The session is a view of the
//! state the simulation owns (the drive, the race, the scene holding the
//! cars, the shared generator), lent by the game's update glue
//! (`update::Game::update_world`) for the tick; it cannot name the game,
//! the renderer, the audio, the window, the HUD or the front end
//! (`scripts/checks/layering.sh`, rule 4). The races, replays and scenes
//! step in `ob_world::session`; free roam's encounters and traffic are
//! stepped here (`roam`) until they move into the crate.

mod roam;

pub(crate) use ob_world::session::{EncounterTick, RaceTick, SceneTick, SimSound, TickEvents, WorldMode};
pub(crate) use roam::RoamInput;

use crate::{AiData, Controls, Encounters, Traffic};
use ob_assets::frontend::career::triggers::RouteTriggers;

/// Everything a tick of the simulation reads from outside itself. The
/// settings are copied (they do not change within a tick); the data
/// handles are shared and immutable.
pub(crate) struct TickInput<'a> {
    /// The tick's dt (one of the tick clock's, `Game::update`).
    pub(crate) dt: f32,
    /// The mode the tick runs in.
    pub(crate) world: WorldMode,
    /// The tick's driving controls (the input queue applied, the
    /// script's hold and the hydraulics: `update::Game::tick_input`).
    pub(crate) controls: Controls,
    /// The player's Lap Info option (the race's lap snapshots).
    pub(crate) lap_info: bool,
    /// The player's camera option (`VIEW_ORDER` index before `min(4)`).
    pub(crate) camera: u8,
    /// The tick's settings (`sim::TickSettings`, taken once per tick).
    pub(crate) settings: crate::sim::TickSettings,
    /// The AI racers' data.
    pub(crate) ai: Option<&'a AiData>,
    /// The region's route triggers.
    pub(crate) route_triggers: &'a RouteTriggers,
    /// What free roam reads from the career and the data.
    pub(crate) roam: Option<&'a RoamInput<'a>>,
}

impl<'a> TickInput<'a> {
    /// What the world crate's step reads of it.
    fn world_input(&self) -> ob_world::session::TickInput<'a> {
        ob_world::session::TickInput {
            dt: self.dt,
            world: self.world,
            controls: self.controls,
            lap_info: self.lap_info,
            camera: self.camera,
            fov_offset: self.settings.fov_offset,
            free_purge: self.settings.free_purge,
            ai: self.ai,
            route_triggers: self.route_triggers,
        }
    }
}

/// The state the simulation owns, lent for one tick: the world crate's
/// (the drive, the race, the scene, the generator) and free roam's.
pub(crate) struct Session<'a> {
    /// The races, replays and scenes (`ob_world::session`).
    pub(crate) world: ob_world::session::Session<'a>,
    /// Free roam's random encounters and outrun.
    pub(crate) encounters: &'a mut Option<Encounters>,
    /// Free roam's traffic.
    pub(crate) traffic: &'a mut Option<Traffic>,
    /// The free-roam racer's style manager (`SimSession::roam_style`).
    pub(crate) roam_style: &'a mut Option<(ob_sim::drift::StyleManager, f32, f32, ob_sim::style::Misc)>,
    /// Free roam's event cameras (`SimSession::roam_camera`).
    pub(crate) roam_camera: &'a mut Option<crate::RaceCamera>,
}

impl Session<'_> {
    /// One tick of the world's simulation: the world crate's step, then
    /// free roam's first phase (the encounter manager's frame; the
    /// career's rules act on it, then `step_roam`).
    pub(crate) fn step(&mut self, input: &TickInput) -> TickEvents {
        let (mut events, roam_due) = self.world.step(&input.world_input());
        if roam_due {
            let dt = self.roam_world_dt(input.dt);
            events.roam_dt = Some(dt);
            events.encounters = Some(self.encounters_frame(dt, input));
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two types stay small: the input is a few copied values and
    /// shared handles, the events a few words and flags (an empty `Vec`
    /// allocates nothing; a scene's end is boxed).
    #[test]
    fn tick_input_and_events_are_small() {
        eprintln!(
            "TickInput {} B, TickEvents {} B, TickSettings {} B",
            std::mem::size_of::<TickInput>(),
            std::mem::size_of::<TickEvents>(),
            std::mem::size_of::<crate::sim::TickSettings>()
        );
        // + the tick's settings (`sim::TickSettings`, 28 B: the switches,
        // the rows the tick's phases and the tick-stepped effects read,
        // the section distances of the tick views, the chase camera's
        // Field Of View offset; 15 B with the draw's reads alone, which put
        // the input at 104 B) and free roam's career input (`RoamInput`, a
        // shared handle), and the player's controls' wheel (`Controls::
        // wheel`, the Wheel Range when a wheel drives, 8 B).
        assert!(std::mem::size_of::<TickInput>() <= 120);
        // + a scene's tick (its end boxed), free roam's encounter
        // tick, the tick's contact sounds (two queues, 48 B) and free
        // roam's world step under the slow motion (8 B).
        assert!(std::mem::size_of::<TickEvents>() <= 120);
    }
}
