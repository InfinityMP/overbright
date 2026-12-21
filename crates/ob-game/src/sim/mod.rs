#![deny(clippy::disallowed_methods)] // order audit (docs/developing/determinism.md)

pub(crate) mod event_camera;
pub(crate) mod drive;
pub(crate) mod effects;





pub(crate) mod rng;
pub(crate) mod tick_settings;


use crate::*;
use ob_world::player::Drive;
use ob_world::encounters::Encounters;
use ob_world::race::{AiData, Race, RaceCamera, SceneCrowd, ShopRun};
use ob_world::traffic::Traffic;
pub(crate) use tick_settings::TickSettings;

/// The simulation's session: the drive, the AI's data and the game's
/// random numbers' users (traffic, encounters), the races kept for pause
/// and replay, the free-roam style, zone and triggers, and the game clock
/// (were `Game` fields).
pub(crate) struct SimSession {
    pub(crate) drive: Option<Drive>,
    /// What only the drawing reads of the drive (`Some` exactly when
    /// `drive` is).
    pub(crate) view: Option<DriveView>,
    /// The scene holding the cars: a shop's drive-in or drive-out, a race's start or ending, the career's start, the
    /// dyno (`ob_sim::shop_scene`); the world's tick plays it (`ob_world::session::RoamSession`).
    pub(crate) scene: Option<ShopRun>,
    /// The race start scene's characters (`ob_assets::character`): the starter and the crowd, played on to the
    /// scene's end (header +0x28) after the green light ends the scene's camera.
    pub(crate) crowd: Option<SceneCrowd>,
    /// A race paused by the pause menu.
    pub(crate) paused_race: Option<Race>,
    /// The last finished race with its recording, for the post-race
    /// menu's Replay.
    pub(crate) replay: Option<Race>,
    /// The race difficulty 0x89E7F4 and the AI racers' throttle level
    /// 0x89E804 as the last set-up left them (`ob_sim::difficulty`). The
    /// difficulty is read by the skill rows (0x4FED00, 0x5261F0), the
    /// Quick Race catch-up scale, the drift assist, the AI's drift rate,
    /// the drift board and the drag shift window.
    pub(crate) race_globals: ob_sim::difficulty::RaceGlobals,
    /// The game clock (0x865188) in ms: it runs in free roam only.
    pub(crate) clock_ms: f32,
    /// The region's route triggers (event markers, shops, photo spots).
    pub(crate) route_triggers: career::RouteTriggers,
    /// The player's zone (+0x9B0 the kind-0x11 trigger, +0x9B4 the last
    /// one seen, +0x9B8 its `NEIGHBOURHOOD_` hash; a new player object
    /// per world load, so reset with the free-roam style).
    pub(crate) zone: (Option<usize>, Option<usize>, u32),
    /// The free-roam racer's style manager, the total already turned into
    /// nitrous (racer +0x194) and its clock; dropped when a race starts
    /// (**inferred**: the free-roam racer is set up again after a race).
    pub(crate) roam_style: Option<(ob_sim::drift::StyleManager, f32, f32, ob_sim::style::Misc)>,
    /// The player's camera director's event cameras in free roam (race
    /// status 4 there, so Car_Crash's crash camera and the jump camera of
    /// 0x604750 run as in a race); a new director per free-roam start
    /// (**inferred**), dropped when a race starts.
    pub(crate) roam_camera: Option<RaceCamera>,
    /// The AI racers' data, and the game's random numbers (0x7EA624).
    pub(crate) ai: Option<AiData>,
    /// Explore mode's traffic, kept while the region stays loaded.
    pub(crate) traffic: Option<Traffic>,
    /// Career free roam's random encounters and outrun (race status
    /// +0xC40), rebuilt with free roam.
    pub(crate) encounters: Option<Encounters>,
    /// Photo-shoot spots found so far, by trigger name.
    pub(crate) spots: std::cell::RefCell<HashMap<u32, Option<career::Trigger>>>,
    /// View 1's lens drops as the start-up drew them (0x5C2FA0 →
    /// 0x61E160 → 0x6140A0; [`Game::boot_draws`]), handed to every world's
    /// weather object.
    pub(crate) lens: ob_sim::weather::LensSetup,
    /// The traffic models' paint counts (0x412840's draws).
    pub(crate) traffic_paints: Vec<u32>,
    /// The main menu's car render info draw is still to come
    /// (`Game::menu_car_draw`).
    pub(crate) menu_car_pending: bool,
    /// The contact sounds (impacts, scrape pushes) the physics
    /// posted, waiting for the audio's `impact_sounds` (were process-wide
    /// queues in `ob_audio::audio`); the tick's come in `TickEvents::contacts`.
    pub(crate) contact_sounds: ob_sim::drive::ContactSounds,
    /// The world's collision stamp counters (the pair list's order, the
    /// contact records' identities): the game's one world numbers its
    /// pairs and records from these, lent to each tick (`Game::update`).
    pub(crate) collision_stamps: ob_sim::drive::CollisionStamps,
    /// The map editor's custom race being raced (its route in place of
    /// its base track's, `Game::map_race_route`); None outside one.
    pub(crate) map_race: Option<ob_map::tools::map::format::CustomRace>,
}

impl SimSession {
    /// The values `Game::new` starts with (`route_triggers` and `ai` are
    /// read from the game files there).
    pub(crate) fn new(route_triggers: career::RouteTriggers, ai: Option<AiData>) -> SimSession {
        SimSession {
            drive: None,
            view: None,
            scene: None,
            crowd: None,
            paused_race: None,
            replay: None,
            race_globals: Default::default(),
            clock_ms: 0.0,
            route_triggers,
            zone: (None, None, 0),
            roam_style: None,
            roam_camera: None,
            ai,
            traffic: None,
            encounters: None,
            spots: Default::default(),
            lens: Default::default(),
            traffic_paints: Vec::new(),
            menu_car_pending: false,
            contact_sounds: Default::default(),
            collision_stamps: Default::default(),
            map_race: None,
        }
    }
}
