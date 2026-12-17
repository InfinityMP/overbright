//! Overbright's world crate (ARCHITECTURE.md "Layers"): the world's simulation for the player's car, with no window,
//! graphics card, audio device or game pad. [`World::new`] builds it from a [`WorldSetup`] and a seed, [`World::step`]
//! advances it one tick from [`TickInputs`] and returns a [`TickReport`] that drawing, sound and the HUD read.
//! On the simulation layer (`ob-sim`) and the layers below it.
//!
//! The pieces: [`player`] (the drive state: the car, its world, the chase view, the world clock, the impact shake),
//! [`progress`] (a racer's run along the route), [`draw_id`] (a drawn object's id, the renderers' key) and
//! [`sim_world`] (the `World` itself).

pub mod ai;
pub mod draw_id;
pub mod encounters;
pub mod drive_style;
pub mod event_camera;
pub mod explore;
pub mod player;
pub mod progress;
pub mod public_check;
pub mod race;
pub mod replay;
pub mod rules;
pub mod session;
pub mod setup;
pub mod sim_world;
pub mod state_hash;
pub mod stream;
pub mod traffic;
pub mod world_loop;

// The names the moved modules (`ai`, `race`, `replay`, `traffic`, `encounters`, `event_camera`, `explore`) share,
// as the game's root once gave them (they read `use crate::*;`).
#[allow(unused_imports)]
mod shared {
    pub use glam::{Quat, Vec2, Vec3};
    pub use ob_assets::car::{Car, LodDraw};
    pub use ob_assets::world::World as Region;
    pub use ob_core::race_mode::RaceMode;
    pub use ob_formats::formats::roads::Locator;
    pub use ob_map::frontend::career::Route;
    pub use ob_sim::chase::{ChaseCamera, VIEW_ORDER};
    pub use ob_sim::drive::{CarState, Controls};
    pub use ob_sim::sky::TimeOfDay;
    pub use ob_assets::frontend::career::triggers::RouteTriggers;
    pub use ob_formats::formats::bundle::chunks;
    pub use ob_formats::formats::camera_tracks::{CameraGroup, ROUTE_CAMERAS, parse_camera_tracks};
    pub use ob_sim::smackable::Props;
    pub use ob_sim::track_camera::TrackDirector;
    pub use anyhow::{Context, Result};
    pub use ob_core::debug_env::debug_env;
    pub use std::collections::{HashMap, HashSet};
}
#[allow(unused_imports)]
pub(crate) use shared::*;
#[allow(unused_imports)]
pub(crate) use {ai::autopilot::*, ai::drag_steer::*, ai::mover::*, ai::racer::*, ai::rival::*, event_camera::*};
#[allow(unused_imports)]

#[allow(unused_imports)]
pub(crate) use {race::frame::*, race::step::*, race::*, replay::camera::*, replay::playback::*, replay::record::*};
#[allow(unused_imports)]
pub(crate) use {replay::snapshot::*, traffic::place::*, traffic::think::*, traffic::*};
pub(crate) use draw_id::*;
pub(crate) use {encounters::ai::*, encounters::draw::*, encounters::*};
pub(crate) use player::{lift_car, world_steps};
pub(crate) use drive_style::*;

pub use player::Drive;
pub use rules::{CATCH_UP_CAP, SessionRules, Verdict};
pub use replay::snapshot::{
    DriveSnapshot, EncounterCarSnapshot, EncounterSnapshot, RaceExtra, RaceKey, RaceSnapshot, RoamKey, RoamSnapshot,
    SetupKey, TrafficExtra, WorldSnapshot,
};
pub use replay::state_diff::FieldDifference;
pub use replay::state_file::StateFile;
pub use sim_world::{
    DriveSlot, RaceEnv, RaceSettings, Roam, RoamCareer, RoamEnv, TickInputs, TickReport, World, WorldSetup, step_drive,
};

// The test kit (crates/ob-testkit, docs/developing/testing.md) for this crate's unit tests, bound to this crate.
#[cfg(test)]
mod testkit {
    ob_testkit::bind!();
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod setup_tests;

#[cfg(test)]
mod state_tests;

#[cfg(test)]
mod restore_tests;

#[cfg(test)]
mod crossbuild_tests;

#[cfg(test)]
mod roam_tests;
