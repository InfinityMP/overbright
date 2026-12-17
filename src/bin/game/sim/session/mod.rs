//! The simulation's boundary (docs/developing/sim-session.md). A tick of the world's simulation is one call,
//! [`Session::step`] (free roam's second phase, [`Session::step_roam`]): what it reads from outside itself comes in
//! as a [`TickInput`], what the rest of the game takes from it goes out as [`TickEvents`]. The session is a view of
//! the state the simulation owns, lent by the game's update glue (`update::Game::sim_step`). It lives in the world
//! crate (`ob_world::session`) and cannot name the game, the renderer, the audio, the window, the HUD or the front end.

pub(crate) use ob_world::session::{
    EncounterTick, RaceTick, RoamInput, RoamSession as Session, SceneTick, SimSound, TickEvents, TickInput, WorldMode,
};
