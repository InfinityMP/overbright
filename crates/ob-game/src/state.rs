//! The game's state: `struct Game` and its owner structs' roots,
//! `GameData`, and `Game::new`. The owners live with their behaviour
//! (`shell::cadence::Pacing`, `loads::Loads`, `sim::SimSession` …).
use crate::*;
use ob_world::race::AiData;

/// Ray Traced reflections (docs/notes/graphics/reflections.md "Ray-traced reflections (experimental)"): the frame's
/// ray-query scene (the world, the cars where they are) for `ssr`.
/// `player`: the player's car and pose, `others`: [`rt_cars`].




pub struct Game {
    /// The game's data read at the start ([`GameData`]).
    pub game_data: GameData,
    pub profile: Option<Profile>,
    pub mode: Mode,
    /// The simulation's session ([`sim::SimSession`]).
    pub sim: Box<sim::SimSession>,
    /// The render-side state ([`render::state::RenderState`]): the
    /// drive's, cars', kept region's, crowd's and garage's GPU objects.
    pub render: Box<render::state::RenderState>,
    /// The window and input devices ([`shell::window::Platform`]).
    pub platform: Box<shell::window::Platform>,
    /// The frame clock and cadence ([`shell::cadence::Pacing`]).
    pub pacing: shell::cadence::Pacing,
    /// The loads in progress and ahead ([`loads::Loads`]).
    pub loads: Box<loads::Loads>,
    /// The harness's and the tests' state ([`dev_hooks::DevState`]).
    #[cfg_attr(not(any(test, feature = "dev-harness")), allow(dead_code))] // empty in the shipping build
    pub dev: dev_hooks::DevState,
    /// The tick snapshots S_{n−1}, S_n ([`shell::cadence::Interp`]).
    pub interp: Box<shell::cadence::Interp>,
    /// The overbright level on the tick ([`render::visuals::Visuals`]).
    pub visuals: render::visuals::Visuals,
    /// The HUD's state ([`hud_glue::HudState`]).
    pub hud_state: hud_glue::HudState,
    /// The races' flow ([`flow::RaceFlow`]).
    pub race_flow: flow::RaceFlow,
    /// The Quick Race set-up ([`menus::car_select::QuickRaceState`]).
    pub quick: menus::car_select::QuickRaceState,
    /// A test run's focus clock (`--map-clock`, Studio's link): the world
    /// clock a drive starts at, when no developer override names one.
    pub(crate) test_clock: Option<f32>,
    /// The run file a window test run writes as it is driven (`--record`, `enh::sim_stream`).
    pub recorder: Option<crate::enh::sim_stream::Recorder>,
    /// The recorded run shown as a see-through car (`--ghost`, `enh::ghost`); read-only: not part of the run.
    pub ghost: Option<crate::enh::ghost::GhostCar>,
    /// Other players' cars (`online_presence`): inert unless a feed is attached; never in the sim.
    pub online: crate::online_presence::RemoteCars,
    /// Online play (experimental): the connection and the sprint flow; inert (`net` None) unless the launcher asked.
    pub online_play: Box<crate::online_race::OnlinePlay>,
    /// Verified time trials (#734): None unless the launcher set verified play up with a server listed.
    pub trials: Option<crate::trials::Trials>,
    /// Infinity's lobbies and friends: None unless the Infinity Launcher started the game.
    pub infinity: Option<crate::infinity::Infinity>,
    /// A recorded run's inputs driving the player's car (`--replay`, `enh::replay`): a replay, or the part of a
    /// run before the player takes over. None: the player's own input (the game's).
    pub feed: Option<crate::enh::replay::Feed>,
    /// The front end's state between screens ([`menus::FeState`]).
    pub fe: menus::FeState,
    /// The save points and customize session ([`menus::save_flow::SaveFlow`]).
    pub save_flow: menus::save_flow::SaveFlow,
    /// The dyno and tuning ([`dyno::DynoTuning`]).
    pub dyno: Box<dyno::DynoTuning>,
    /// The career's free roam ([`career_glue::CareerWorld`]).
    pub career_world: career_glue::CareerWorld,
    /// The options (the profile's options block), saved beside the career.
    pub settings: options::Settings,
    /// The graphics card's PCI vendor and device, for the detail estimate.
    pub(crate) card: (u32, u32),
    /// The shops ([`shops::ShopState`]).
    pub shop: shops::ShopState,
    pub rng: ob_core::game_rng::GameRng,
    /// The scenes playing ([`flow::scenes::Scenes`]).
    pub(crate) scenes: Box<flow::scenes::Scenes>,
    /// The front end's garage ([`garage::GarageFe`]).
    pub garage_fe: garage::GarageFe,
    /// Photo mode (docs/playing/photo-mode.md), up over the pause menu.
    pub photo: Option<photo::Photo>,
    /// The free camera (docs/modding/map-editor.md; `--editor` only), up over the
    /// explore pause menu.
    pub free_camera: Option<crate::enh::free_camera::FreeCamera>,
    /// Controller extras (Rumble): the model and the gear it last saw.
    pub rumble: ob_settings::pad::extras::Rumble,
    pub(crate) rumble_gear: Option<usize>,
    /// Rumble: the wheels' suspension compression at the last tick.
    pub rumble_travel: Option<[f32; 4]>,
    /// Show Off and the cover shots ([`career_glue::covers::Showcase`]).
    pub showcase: Box<career_glue::covers::Showcase>,
    /// The game's sounds: opened with the window, so headless runs
    /// (`--shot`, `--selftest`) stay silent.
    pub audio: Option<Box<Audio>>,
    /// The rules a verified session runs under ([`ob_world::SessionRules`]); off, and never switched on, in
    /// single-player: the offline game is unchanged.
    pub session_rules: ob_world::SessionRules,
    /// Whether the run kept to those rules (never marked while they are off).
    pub(crate) session_verdict: ob_world::Verdict,
}

/// `Game` stays small: its big owners (`sim`, `render`, `platform`, `loads`, `scenes`, `dyno`, …) and the sounds are
/// on the heap. Unoptimized (debug) builds keep a stack slot for each by-value copy of a `Game` (the `Result` from
/// `Game::new`, its `unwrap`, the binding): at 220 KB a few nested frames holding a game ran a 2 MB test thread out of
/// stack (`tests::kept_world::lamp_layers_follow_a_kept_drives_barriers`, the nightly of 2026-12-21). A field that
/// grows this past the bound belongs in a `Box`.
const _: () = assert!(std::mem::size_of::<Game>() <= 32 * 1024, "Game is too big for the stack: box its large fields");

/// The game's data read at the start (read-only after boot; were
/// `Game` fields; `career` was `data`).
pub struct GameData {
    pub root: PathBuf,
    pub assets: Assets,
    pub career: CareerData,
    /// The part database (GLOBALB 0x80034602).
    pub parts: ob_formats::formats::part_data::PartDb,
    /// The car types: GLOBALB's 46 in type-index order, then the added cars of the mounted packs (positions from
    /// `ob_assets::car::NATIVE_CAR_TYPES` on; each one's type index is its `handling.type_index`, from 47). Native
    /// tables and the native save read only the first 46.
    pub car_types: Vec<ob_assets::car::CarType>,
    /// The car-type records as stored, for the shops' ratings.
    pub car_records: Vec<(String, Vec<u8>)>,
    /// The style points' trick table (GLOBALB chunk 0x34A07).
    pub(crate) tricks: Vec<ob_sim::drift::TrickDef>,
    /// The preset rides (GLOBALB 0x30220).
    pub presets: Vec<ob_assets::car::Preset>,
    /// MAGAZINES_FRONTEND.BIN's photo-shoot cameras and setups.
    pub magazines: Option<ob_formats::formats::magazine_data::Magazines>,
    /// G35: the run's caches of what the game files give.
    pub caches: std::sync::Arc<Caches>,
}

impl GameData {
    /// The type index the program's engine sound tables are read at for the car type `name`: its place for a base
    /// type; for an added one the car its pack names as its engine, else its base car
    /// (`ob_assets::car::added::sound_index_of`); 0 for a name the game does not have.
    pub(crate) fn sound_type(&self, name: &str) -> usize {
        match self.car_types.iter().position(|t| t.name == name) {
            Some(i) if i < ob_assets::car::NATIVE_CAR_TYPES => i,
            Some(i) => ob_assets::car::added::sound_index_of(self.car_types[i].handling.type_index),
            None => 0,
        }
    }
}

impl Game {
    /// The game's data and state (the headless modes' and the tests'; the
    /// window's start is [`Game::new_beside`]).
    #[cfg_attr(not(any(test, feature = "dev-harness")), allow(dead_code))]
    pub fn new() -> Result<Game> {
        Ok(Self::new_beside(|| (), || ())?.0)
    }

    /// [`Game::new`], with `early` run on this thread once the options are
    /// in force (the window's start puts its device's opening on a thread
    /// there) and `beside` run on it while the front end's packages and the
    /// career's data load on their threads (the window's event loop is made
    /// meanwhile). What the game loads and how is unchanged.
    pub(crate) fn new_beside<A, B>(early: impl FnOnce() -> A, beside: impl FnOnce() -> B) -> Result<(Game, A, B)> {
        // Unit tests that run both ends of a connection here give it patience (tests/mod.rs, `calm_net`).
        #[cfg(any(all(test, feature = "dev-harness"), feature = "test-hooks"))]
        if crate::dev_hooks::unit_tests() {
            ob_online::test_net::calm_net();
        }
        // Unit tests build games that may save: they keep their profile and
        // options in a directory of their own, never the player's — the
        // process's (for any thread a test spawns), and each test thread
        // its own data folder and current profile, and a hold on the
        // process-wide settings (`test_isolation`, docs/developing/test-determinism.md).
        #[cfg(any(all(test, feature = "dev-harness"), feature = "test-hooks"))]
        if crate::dev_hooks::unit_tests() {
            static ISOLATE: std::sync::Once = std::sync::Once::new();
            ISOLATE.call_once(|| {
                let dir = std::env::temp_dir().join(format!("nfsu2-unittest-{}", std::process::id()));
                // SAFETY: done once, before any test reads the variable.
                unsafe { std::env::set_var("XDG_DATA_HOME", &dir) };
            });
            crate::test_isolation::enter();
        }
        // A new tick clock: the ticks published to the tick-stepped
        // effects start over. Another game made before in this process (the
        // tests) left its own mark; one below this game's ticks made its
        // first ticks count as published, so the effects (the light probes,
        // LOD Fade) skipped them.
        ob_render::render::enh::tick_views::rewind();
        ob_render::render::enh::tick_views::publish(None);
        // The debug knobs as the environment holds them now.
        reload_debug_env();
        let settings = options::Settings::load();
        // g_TextureFiltering (custom 20) from this game's options, which the
        // renderers read when they build their samplers
        // (`display::texture_sampler`). The frame puts it in force again at
        // its start, but the main menu's garage builds its platform and FE
        // car renderers in the tick before the first frame: there they took
        // the level another game in the same process (the tests) left with
        // its last frame, and drew differently from the same scene built
        // later (the flaky
        // `the_main_menus_scene_made_during_the_title_draws_the_same`). One
        // game per process: no renderer exists before the window, whose
        // start puts the same level in force, so nothing drawn changes.
        ob_render::render::display::set_texture_filter(settings.custom[20]);
        ob_assets::hd_ui_pack::initialize(settings.enh.hd_ui);
        let perf_overlay = ob_menus::overlay::Overlay::new(&settings.overlay);
        let early = early();
        let root = ob_core::game_root();
        let _t = ob_core::prof::span("Game::new");
        // The map mods' road edits are in every route file read from here on (none without such a mod).
        ob_assets::tools::map::road_source::use_mods();
        // The front end's packages and the career's data load side by side.
        let (assets, data, beside) = std::thread::scope(|s| {
            let assets = s.spawn(|| Assets::load(&root));
            let data = s.spawn(|| CareerData::load(&root));
            let beside = beside();
            (assets.join().unwrap(), data.join().unwrap(), beside)
        });
        let (assets, mut data) = (assets?, data?);
        let route_triggers = career::RouteTriggers::load(&root);
        let globalb = ob_assets::car::shared_file(&ob_core::game_fs::path(&root, "GLOBAL/GLOBALB.BUN"))?;
        let mut parts = ob_asset_format::game_tables::part_db(&globalb)?;
        let mut car_types = ob_assets::car::parse_car_types(&globalb)?;
        // Opt-in (`enh.car_sound_tuner`): a Car Sound Tuner install's car sound records (scripts/CarSoundData), read
        // the way its plugin reads them; off, the executable's.
        ob_audio::audio::car::tuner::install(
            &root,
            &car_types.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            settings.enh.car_sound_tuner,
        );
        let mut car_records = ob_assets::car::car_type_records(&globalb)?;
        let tricks = ob_sim::drift::parse_tricks(&globalb);
        let ai = match (ob_sim::ai::route::AiTuning::parse(&globalb), ob_sim::opponents::Bounds::parse(&globalb)) {
            (Some(tuning), Some(bounds)) => Some(AiData { tuning, presets: ob_sim::ai::route::Presets::parse(&globalb), bounds, curves: ob_sim::ai::route::ClassCurves::parse(&globalb) }),
            _ => None,
        };
        let presets = ob_assets::car::parse_presets(&globalb);
        let started = Instant::now();
        let menu = IconMenu::new("UI_Main", None, screens::MAIN_MENU.to_vec(), 0.0);
        // The native profiles (`profiles`): one profile on disk is loaded at
        // once, several wait for the boot's list.
        career::NativeContext::init_with(&data, &parts, &car_types);
        // Added cars (mod packs, docs/modding/add-on-cars.md): their types after the 46 and their part groups after
        // the last, for the lists that offer them and the car loads. The native save's context above holds the base
        // set's alone; with no added car nothing changes.
        let added = ob_assets::car::added::registry();
        if !added.added().is_empty() {
            added.extend_part_db(&mut parts);
            car_types.extend(ob_assets::car::added::added_car_types());
            // The career car's record (ratings, the racers' pace) and the car lot's logo, as for an original car.
            for t in &car_types[ob_assets::car::NATIVE_CAR_TYPES.min(car_types.len())..] {
                if let Some((_, r)) = ob_assets::car::added::added_record(&t.name) {
                    car_records.push((t.name.clone(), r));
                }
                data.makes.insert(t.name.clone(), t.manufacturer.clone());
            }
        }
        // The packs' add-on parts (docs/modding/add-on-parts.md): last in their slots' walks, so the shops list
        // them after the original's. The native context above holds none.
        let addon = ob_assets::car::addon_parts::extend_part_db(&mut parts);
        if !addon.vinyls.vinyls.is_empty() {
            log::info!("add-on vinyls: {}", addon.vinyls.vinyls.iter().map(|v| format!("{} ({})", v.id, v.source)).collect::<Vec<_>>().join(", "));
        }
        if !addon.parts.is_empty() {
            log::info!("add-on parts: {}", addon.parts.iter().map(|p| format!("{} ({})", p.name, p.source)).collect::<Vec<_>>().join(", "));
        }
        let boot_profiles = profiles::boot();
        if let profiles::Boot::One(name) = &boot_profiles
            && let Err(e) = profiles::load(name)
        {
            eprintln!("profile {name}: {e:#}");
        }
        let mut game = Game {
            game_data: GameData {
                root,
                assets,
                career: data,
                parts,
                car_types,
                car_records,
                tricks,
                presets,
                magazines: None,
                caches: Default::default(),
            },
            profile: Profile::load(),
            mode: Mode::Menu(Menu::Icons(menu, MenuKind::Main)),
            sim: Box::new(sim::SimSession::new(route_triggers, ai)),
            render: Default::default(),
            platform: Box::new(shell::window::Platform::new(perf_overlay)),
            pacing: shell::cadence::Pacing::new(started),
            loads: Default::default(),
            dev: Default::default(),
            interp: Default::default(),
            visuals: Default::default(),
            hud_state: Default::default(),
            race_flow: Default::default(),
            quick: Default::default(),
            test_clock: None,
            recorder: None,
            ghost: None,
            online: Default::default(),
            online_play: Default::default(),
            trials: None,
            infinity: None,
            feed: None,
            fe: menus::FeState::new(boot_profiles),
            save_flow: Default::default(),
            dyno: Default::default(),
            career_world: Default::default(),
            settings,
            card: (0, 0),
            shop: Default::default(),
            rng: ob_core::game_rng::GameRng::default(),
            scenes: Default::default(),
            garage_fe: Default::default(),
            photo: None,
            free_camera: None,
            rumble: Default::default(),
            rumble_gear: None,
            rumble_travel: None,
            showcase: Default::default(),
            audio: None,
            session_rules: ob_world::SessionRules::OFF,
            session_verdict: ob_world::Verdict::default(),
        };
        game.boot_draws();
        Ok((game, early, beside))
    }

    /// The front end's milliseconds on ticks: the package
    /// clock (`ob_core::game_clock`, 20, 19, 20 package ms per 1/60 s tick,
    /// 40 per 1/30 s scene tick, 0x5662D0) over the FEng rate 1.2, so a
    /// screen's script time 1.2 × (now − its start) is the package clock's.
    /// Every screen, menu timer and HUD package reads this; it moves only
    /// in `Game::update`, never with the wall clock or a drawn frame, so it
    /// is the same at every display rate. The harness may pin it
    /// (`Pacing::clock`). Wall time is read for presentation only
    /// (`now_ms(started)` / `Instant`: docs/original/uncapped-fps.md, "Game time").
    pub fn now(&self) -> f32 {
        match self.pacing.clock {
            Some(c) => (c * 1000.0) as f32,
            None => self.pacing.clocks.fe_ms(),
        }
    }

    /// The real-time clock 0x8651A8 (1/4000 s) as this tick and the draw
    /// after it read it (`GameClock::real_tick`): what the original's C++
    /// menu timers stamp and test. A clock the harness pinned
    /// (`Pacing::clock`) gives its own time, as `now` does.
    pub fn real_now(&self) -> u64 {
        match self.pacing.clock {
            Some(c) => (c * 4000.0).max(0.0).round() as u64,
            None => self.pacing.clocks.real_tick,
        }
    }

    /// [`Game::now`] in seconds.
    pub fn seconds(&self) -> f32 {
        match self.pacing.clock {
            Some(c) => c as f32,
            None => self.pacing.clocks.fe_ms() / 1000.0,
        }
    }

}
