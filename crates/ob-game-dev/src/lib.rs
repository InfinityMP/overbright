//! `ob-game-dev`: the developer harness (`dev`: shots, parity, self-tests, flows, bench, playthrough, audio capture) and
//! the game's unit tests (`tests`), over the game library `ob-game` (docs/developing/game-crate-split.md, step 3). The
//! `game` program built with `dev-harness` installs the harness's hooks at its start
//! (`ob_game::dev_hooks::install(ob_game_dev::dev::hooks::table())`); a shipped build has none of this crate.
//!
//! The moved files read the game as they did inside it: `use crate::*` takes the game's root (`ob_game::*`, below)
//! and this crate's own names, and a `crate::<module>` path names the game's module.
// The whole crate is the `dev-harness` feature: without it (a plain build of the workspace) it is empty.
#![cfg(feature = "dev-harness")]

// The game's root: its modules and the names it exports (crates/ob-game/src/lib.rs). Its modules are named too, so they
// win over a harness module of the same name that a glob below brings (as they did at the game's root).
#[allow(unused_imports)]
pub(crate) use ob_game::*;
#[allow(unused_imports)]
pub(crate) use ob_game::{
    audio, car_build, career_glue, dev_hooks, dyno, effects_glue, enh, flow, garage, hud_glue, input, loads, menus,
    online_career_apply, online_challenge, online_lobby, online_presence, online_race, online_report, online_session,
    online_traffic, online_world, online_world_chat, render, shell, shops, sim, state, trials, ui, update,
};

// The game root's own imports, which the moved files read through `use crate::*` as they did there.
pub(crate) use std::collections::{HashMap, HashSet};
pub(crate) use std::sync::Arc;
pub(crate) use std::time::Instant;

pub(crate) use anyhow::{Context, Result};
pub(crate) use glam::{Quat, Vec2, Vec3};
#[cfg(test)]
pub(crate) use ob_formats::formats::road_data::Locator;
pub(crate) use ob_audio::audio::mixer::Mixer;
pub(crate) use ob_audio::audio::streams::MusicContext;
pub(crate) use ob_assets::car::Car;
#[cfg(test)]
pub(crate) use ob_sim::chase::{ChaseCamera, VIEW_ORDER};
pub(crate) use ob_sim::drive::{CarState, Controls};

pub(crate) use ob_sim::sky::TimeOfDay;
pub(crate) use ob_menus::frontend::career;
pub(crate) use ob_menus::frontend::career::Profile;
pub(crate) use ob_menus::frontend::dday;
pub(crate) use ob_menus::frontend::options;
pub(crate) use ob_menus::frontend::graphics;
pub(crate) use ob_menus::frontend::profiles;
pub(crate) use ob_menus::frontend::screens;
pub(crate) use ob_menus::frontend::screens::{McList, McOp, Action, CarChoice, Dialog, Engage, IconMenu, LotState, McMain, McStep, PostRaceResults, ResultsKind, ShopEngage};
#[cfg(test)]
pub(crate) use ob_menus::frontend::screens::CarLot;
pub(crate) use ob_core::input::Key;
pub(crate) use ob_menus::frontend::Quad;
#[cfg(test)]
pub(crate) use ob_menus::frontend::hud;
pub(crate) use ob_core::race_mode::RaceMode;
pub(crate) use ob_render::render::car::CarRenderer;
pub(crate) use ob_render::render::display::Display;
pub(crate) use ob_render::render::lighting::CameraAxes;
pub(crate) use ob_render::render::postfx::{Frame as PostFrame, PostFx, Switches};
pub(crate) use ob_render::render::ui::UiRenderer;
pub(crate) use ob_render::render::{Gpu, WorldRenderer, create_depth};
#[cfg(test)]
pub(crate) use ob_assets::world::World;
pub(crate) use winit::keyboard::KeyCode;

/// The developer harness; the `game` program installs its hooks (`dev::hooks::table`) at start.
#[path = "dev/mod.rs"]
pub mod dev;
pub(crate) use dev::{first_drag, first_race, parity, playthrough, post_race, state_hash};

/// The game's unit tests (they were `ob-game`'s; docs/developing/testing.md).
#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

// The harness's names, read by its files and the tests through `use crate::*`.
pub(crate) use dev::shot::shot;
pub(crate) use dev::shot::hdr::{fake_hdr, hdr_shot};
pub(crate) use dev::shot::fit::{install_fit_list, install_shot_fit, install_shot_hydraulics, install_shot_neon, install_shot_vinyl};
pub(crate) use dev::selftest::*;
pub(crate) use dev::selftest::free_roam::*;
pub(crate) use dev::selftest::menus::*;
pub(crate) use dev::selftest::profile_manager::*;
pub(crate) use dev::selftest::showcase::*;
pub(crate) use dev::selftest::customize::*;
pub(crate) use dev::selftest::drift::*;
pub(crate) use dev::selftest::garage::*;
pub(crate) use dev::selftest::audio_lines::*;
pub(crate) use dev::selftest::dday_paths::*;
pub(crate) use dev::selftest::resume::*;
pub(crate) use dev::drivers::*;
pub(crate) use dev::util::*;
pub(crate) use dev::flow::*;
pub(crate) use dev::flow::common::*;
pub(crate) use dev::flow::outrun::*;
pub(crate) use dev::flow::rain::*;
pub(crate) use dev::flow::resume::*;
pub(crate) use dev::flow::intro_nag::*;
pub(crate) use dev::flow::soak::*;
pub(crate) use dev::flow::engine::*;
pub(crate) use dev::audio_capture::*;
pub(crate) use dev::bench::{bench, env::*, latency::*, rims::*, scene::*, transitions::*};
pub(crate) use dev::checks::shops::*;
pub(crate) use dev::headless::*;
pub(crate) use dev::intro_replay::*;
pub(crate) use dev::misc::*;

// The harness's methods on `Game` (extension traits: `Game` is ob-game's, an inherent `impl` must live there).
pub(crate) use dev::mouse_shots::GameMouseExt;
pub(crate) use dev::selftest::session::GameSessionExt;
pub(crate) use dev::teleport::GameTeleportExt;
pub(crate) use dev::ticks::GameTicksExt;
