//! `ob-game`: the game program as a library (the career: the game's menus,
//! explore mode in Bayview, and races run on the career's events). The
//! `game` program (src/bin/game.rs) is its `main` and nothing else; the
//! split's map and order: docs/developing/game-crate-split.md.
//!
//! Menus: arrow keys move, Enter chooses, Esc goes back. Driving: W/S or
//! the arrows, A/D steer, Space handbrake, C camera. In explore mode Esc
//! opens the crib menu and Enter starts the race at an event marker you
//! are parked at; Tab reads the SMS messages. The career is saved to
//! ~/.local/share/overbright.
//!
//! `game --shot SCREEN out.png` renders a screen headless (main, career,
//! crib, carlot, worldmap, sms, sms_rest, sms_tip, smsbox, smsread, finish …) for checking; `NFSU2_SHOT_MS` sets the front
//! end's time (default 5000 ms) and `NFSU2_SHOT_SIZE=WxH` the size.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result};
#[cfg_attr(not(feature = "dev-harness"), allow(unused_imports))] // used by the dev harness only
use glam::{Quat, Vec2, Vec3};
#[cfg(test)]
use ob_formats::formats::road_data::Locator;
use ob_formats::formats::camera_data::CameraGroup;
use ob_audio::audio::fe;
use ob_audio::audio::mixer::Mixer;
use ob_audio::audio::streams::MusicContext;
use ob_assets::car::{Car, LodDraw};
use ob_sim::chase::{ChaseCamera, VIEW_ORDER};
use ob_sim::drive::{CarState, Controls};

use ob_assets::fog::FogState;
use ob_sim::screen_tint::ScreenTintState;
use ob_sim::sky::TimeOfDay;
use ob_menus::frontend::career;
use ob_menus::frontend::career::{CareerData, Profile};
use ob_menus::frontend::dday;
use ob_menus::frontend::options;
use ob_menus::frontend::options::OptionsKey;
use ob_menus::frontend::graphics;
use ob_menus::frontend::graphics::{DecalItem, Setup};
use ob_menus::frontend::profiles;
use ob_menus::frontend::screens;
use ob_menus::frontend::screens::{McList, McMessage, McOp, Action, CarChoice, Placeholder, CarLot, Dialog, Engage, IconMenu, InGameWorldMap, LotState, McMain, McOutcome, McStep, PartsBrowser, PostRaceResults, QuickRace, ResultsKind, ShopEngage, WorldMap};
use ob_core::input::Key;
use ob_menus::frontend::{Assets, Quad, ScreenState, hud, text_quads};
use ob_menus::frontend::hud::Hud;
use ob_core::race_mode::RaceMode;
use ob_render::render::car::CarRenderer;
use ob_render::render::display::Display;
use ob_render::render::lighting::{CameraAxes, CarLighting};
use ob_render::render::postfx::{Frame as PostFrame, PostFx, Switches};
use ob_render::render::ui::UiRenderer;
use ob_sim::smackable::Props;
use ob_render::render::{Camera, FrameParams, Gpu, HeadlightPool, WorldRenderer, create_depth};
use ob_assets::world::{BarrierSetup, World};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};


// `struct Game` (state.rs).
#[path = "state.rs"]
mod state;
pub(crate) use state::Game;

/// The game's build id (build_support/build_id.rs): the asset caches its
/// code makes are named and checked by it.
pub const BUILD_ID: ob_core::cache::BuildId = ob_core::cache::BuildId::from_hex(env!("OB_BUILD_ID"));

// The game's allocator (allocator.rs).
#[cfg(feature = "mimalloc")]
mod allocator;

/// The developer harness (`dev-harness` only); the `game` program installs
/// its hooks (`dev::hooks::table`) at start.
#[cfg(feature = "dev-harness")]
#[path = "dev/mod.rs"]
pub mod dev;
#[path = "enh/mod.rs"]
mod enh;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::{first_drag, first_race, parity, playthrough, post_race, state_hash};
pub(crate) use enh::{mark, photo};

// The dev hooks' facade (stubs without `dev-harness`).
#[path = "dev_hooks.rs"]
pub mod dev_hooks;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::hooks::SHOT_RAIN_CLOCK;

#[cfg(all(test, feature = "dev-harness"))]
#[path = "tests/mod.rs"]
mod tests;
#[cfg(all(test, feature = "dev-harness"))]
pub(crate) use tests::test_isolation;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::shot::shot;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::shot::hdr::{fake_hdr, hdr_shot};
#[cfg(feature = "dev-harness")]
pub(crate) use dev::shot::fit::{install_fit_list, install_shot_fit, install_shot_hydraulics, install_shot_neon, install_shot_vinyl};
#[cfg(feature = "dev-harness")]
pub(crate) use dev::selftest::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::selftest::free_roam::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::selftest::menus::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::selftest::profile_manager::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::selftest::showcase::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::selftest::customize::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::selftest::drift::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::selftest::garage::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::selftest::audio_lines::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::selftest::dday_paths::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::selftest::resume::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::drivers::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::util::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::flow::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::flow::common::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::flow::outrun::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::flow::rain::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::flow::resume::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::flow::intro_nag::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::flow::soak::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::flow::engine::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::audio_capture::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::bench::{bench, env::*, latency::*, rims::*, scene::*, transitions::*};
#[cfg(feature = "dev-harness")]
pub(crate) use dev::checks::shops::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::headless::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::intro_replay::*;
#[cfg(feature = "dev-harness")]
pub(crate) use dev::misc::*;
#[path = "menus/mod.rs"]
mod menus;
#[path = "career_glue/mod.rs"]
mod career_glue;
#[path = "flow/mod.rs"]
mod flow;
#[path = "shops/mod.rs"]
mod shops;
#[path = "loads/mod.rs"]
mod loads;
pub(crate) use menus::{dialogs::*, keys::online::*, model::*};
pub(crate) use career_glue::{challenges::*, uniques::*};
pub(crate) use flow::{ChainStep, movies::*, race_end::*};
pub(crate) use shops::{graphics::*, performance::*};
pub(crate) use loads::{loading_screen::*, preload::*};
#[path = "sim/mod.rs"]
mod sim;
pub(crate) use render::drive_view::DriveView;
pub(crate) use render::state::RenderState;
pub(crate) use sim::drive::*;
pub(crate) use sim::effects::*;
pub(crate) use sim::event_camera::*;
pub(crate) use loads::cache::*;
#[path = "shell/mod.rs"]
pub mod shell;
pub(crate) use shell::cli::*;
pub(crate) use shell::first_run::*;
pub(crate) use shell::window::*;
pub(crate) use shell::debug_env::*;
#[path = "audio/mod.rs"]
mod audio;
pub(crate) use audio::Audio;
pub(crate) use audio::soundfx::*;
pub(crate) use audio::engine::sound_rpm;
#[path = "input/mod.rs"]
mod input;
pub(crate) use input::*;
#[path = "render/mod.rs"]
mod render;
pub(crate) use render::enh::frame_inputs::*;
pub(crate) use render::enh::post::*;
#[cfg_attr(not(feature = "dev-harness"), allow(unused_imports))] // used by the dev harness only
pub(crate) use render::frame::*;
pub(crate) use render::native::car_lod::*;
pub(crate) use render::native::cars::*;
pub(crate) use render::native::cover::*;
pub(crate) use render::native::flares::*;
pub(crate) use render::native::fog::*;
pub(crate) use render::native::glows::*;
pub(crate) use render::native::markers::*;
pub(crate) use render::native::motion_blur::*;
pub(crate) use render::native::particles::*;
pub(crate) use render::native::rear_view::*;
pub(crate) use render::native::shadows::*;
#[path = "garage/mod.rs"]
mod garage;
pub(crate) use garage::{draw::*, request::*, rig::*, scene::*};
#[path = "hud/mod.rs"]
mod hud_glue;
#[path = "ui/mod.rs"]
mod ui;
#[path = "dyno/mod.rs"]
mod dyno;
#[path = "car_build.rs"]
mod car_build;
pub(crate) use dyno::consts::*;
#[path = "effects_glue.rs"]
mod effects_glue;
#[path = "update/mod.rs"]
mod update;
#[path = "online_presence.rs"]
mod online_presence;
#[path = "online_lobby.rs"]
mod online_lobby;
#[path = "online_race.rs"]
mod online_race;
#[path = "online_session.rs"]
mod online_session;
#[path = "online_career_apply.rs"]
mod online_career_apply;
#[path = "online_challenge.rs"]
mod online_challenge;
#[path = "online_report.rs"]
mod online_report;
#[path = "online_traffic.rs"]
mod online_traffic;
#[path = "online_world.rs"]
mod online_world;
#[path = "online_world_chat.rs"]
mod online_world_chat;
#[path = "trials/mod.rs"]
mod trials;

