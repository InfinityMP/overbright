//! Overbright's world crate (ARCHITECTURE.md "Layers"): the world's simulation for the player's car, with no window,
//! graphics card, audio device or game pad. [`World::new`] builds it from a [`WorldSetup`] and a seed, [`World::step`]
//! advances it one tick from [`TickInputs`] and returns a [`TickReport`] that drawing, sound and the HUD read.
//! On the simulation layer (`ob-sim`) and the layers below it.
//!
//! The pieces: [`player`] (the drive state: the car, its world, the chase view, the world clock, the impact shake),
//! [`progress`] (a racer's run along the route), [`draw_id`] (a drawn object's id, the renderers' key) and
//! [`sim_world`] (the `World` itself).

pub mod draw_id;
pub mod player;
pub mod progress;
pub mod sim_world;

pub use player::Drive;
pub use sim_world::{TickInputs, TickReport, World, WorldSetup, step_drive};

// The test kit (crates/ob-testkit, docs/developing/testing.md) for this crate's unit tests, bound to this crate.
#[cfg(test)]
mod testkit {
    ob_testkit::bind!();
}

#[cfg(test)]
mod tests;
