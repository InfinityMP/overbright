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
use ob_formats::formats::camera_data::CameraGroup;
use ob_audio::audio::fe;
use ob_audio::audio::mixer::Mixer;
use ob_audio::audio::streams::MusicContext;
use ob_assets::car::{Car, LodDraw};
use ob_sim::chase::{ChaseCamera, VIEW_ORDER};
use ob_sim::drive::{CarState, Controls};

use ob_assets::fog::FogState;
use ob_sim::screen_tint::ScreenTintState;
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
pub mod state;
pub use state::Game;

/// The game's build id (build_support/build_id.rs): the asset caches its
/// code makes are named and checked by it.
pub const BUILD_ID: ob_core::cache::BuildId = ob_core::cache::BuildId::from_hex(env!("OB_BUILD_ID"));

// The game's allocator (allocator.rs).
#[cfg(feature = "mimalloc")]
pub mod allocator;

#[path = "enh/mod.rs"]
pub mod enh;
pub use enh::{mark, photo};

// The dev hooks' facade (stubs without `dev-harness`); the developer harness
// is the crate `ob-game-dev` over this one (docs/developing/game-crate-split.md, step 3).
#[path = "dev_hooks.rs"]
pub mod dev_hooks;
#[cfg(feature = "dev-harness")]
pub use dev_hooks::SHOT_RAIN_CLOCK;

/// The unit tests' isolation (their sandboxes and holds on the process's
/// settings): the game's tests in `ob-game-dev` (`test-hooks`).
#[cfg(feature = "test-hooks")]
#[path = "test_isolation.rs"]
pub mod test_isolation;
#[path = "menus/mod.rs"]
pub mod menus;
#[path = "career_glue/mod.rs"]
pub mod career_glue;
#[path = "flow/mod.rs"]
pub mod flow;
#[path = "shops/mod.rs"]
pub mod shops;
#[path = "loads/mod.rs"]
pub mod loads;
pub use menus::{dialogs::*, keys::online::*, model::*};
pub use career_glue::{challenges::*, uniques::*};
pub use flow::{ChainStep, movies::*, race_end::*};
pub use shops::{graphics::*, performance::*};
pub use loads::{loading_screen::*, preload::*};
#[path = "sim/mod.rs"]
pub mod sim;
pub use render::drive_view::DriveView;
pub use render::state::RenderState;
pub use sim::drive::*;
pub use sim::effects::*;
pub use sim::event_camera::*;
pub use loads::cache::*;
#[path = "shell/mod.rs"]
pub mod shell;
pub use shell::cli::*;
pub(crate) use shell::first_run::*;
pub use shell::window::*;
pub use shell::debug_env::*;
#[path = "audio/mod.rs"]
pub mod audio;
pub use audio::Audio;
pub(crate) use audio::soundfx::*;
pub use audio::engine::sound_rpm;
#[path = "input/mod.rs"]
pub mod input;
pub use input::*;
#[path = "render/mod.rs"]
pub mod render;
pub(crate) use render::enh::frame_inputs::*;
pub(crate) use render::enh::post::*;
#[cfg_attr(not(feature = "dev-harness"), allow(unused_imports))] // used by the dev harness only
pub use render::frame::*;
pub use render::native::car_lod::*;
pub(crate) use render::native::cars::*;
pub use render::native::cover::*;
pub(crate) use render::native::flares::*;
pub(crate) use render::native::fog::*;
pub use render::native::glows::*;
pub use render::native::markers::*;
pub use render::native::motion_blur::*;
pub(crate) use render::native::particles::*;
pub(crate) use render::native::rear_view::*;
pub(crate) use render::native::shadows::*;
#[path = "garage/mod.rs"]
pub mod garage;
pub use garage::{draw::*, request::*, scene::*};
pub(crate) use garage::rig::*;
#[path = "hud/mod.rs"]
pub mod hud_glue;
#[path = "ui/mod.rs"]
pub mod ui;
#[path = "dyno/mod.rs"]
pub mod dyno;
#[path = "car_build.rs"]
pub mod car_build;
pub use dyno::consts::*;
#[path = "effects_glue.rs"]
pub mod effects_glue;
#[path = "update/mod.rs"]
pub mod update;
#[path = "online_presence.rs"]
pub mod online_presence;
#[path = "online_lobby.rs"]
pub mod online_lobby;
#[path = "online_race.rs"]
pub mod online_race;
#[path = "online_session.rs"]
pub mod online_session;
#[path = "online_career_apply.rs"]
pub mod online_career_apply;
#[path = "online_challenge.rs"]
pub mod online_challenge;
#[path = "online_report.rs"]
pub mod online_report;
#[path = "online_traffic.rs"]
pub mod online_traffic;
#[path = "online_spawn.rs"]
pub mod online_spawn;
#[path = "online_tyres.rs"]
pub mod online_tyres;
#[path = "online_world.rs"]
pub mod online_world;
#[path = "online_world_chat.rs"]
pub mod online_world_chat;
#[path = "trials/mod.rs"]
pub mod trials;
// The Infinity network (the Launcher's sign-in, its lobbies, the records server): docs/developing/infinity.md.
#[path = "infinity/mod.rs"]
pub mod infinity;

