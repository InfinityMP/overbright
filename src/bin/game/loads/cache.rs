use crate::*;
use ob_world::race::EXPLORE_REGION;

/// Values computed once a run for their key, by whichever thread asks
/// first; a thread asking while one is being computed waits for it (the
/// menus' preload and the load that needs it never compute it twice). A
/// failure is not kept.
pub(crate) type MemoCell<V> = std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<V>>>>;
pub(crate) struct Memo<K, V>(pub(crate) std::sync::Mutex<Option<HashMap<K, MemoCell<V>>>>);

/// G35: the run's caches of what the game files give (were statics in
/// the functions below), on `GameData::caches`; shared with the load
/// threads.
#[derive(Default)]
pub(crate) struct Caches {
    /// [`free_roam_routes`]'s networks, by the career's stage and the version of the mods' road edits.
    pub(crate) free_roam: Memo<(PathBuf, u32, u64), ob_formats::formats::ai_routes::RouteFile>,
    /// [`encounter_routes`]'s routes.
    pub(crate) encounter: Memo<(PathBuf, u32, Option<(usize, bool, usize)>, u64), ob_sim::ai::route::AiRoutes>,
    /// [`typed_cameras`]'s groups.
    pub(crate) typed_cameras: std::sync::OnceLock<std::sync::Arc<Vec<CameraGroup>>>,
    /// FrontB's light setups (`frontend_rig_hash`).
    pub(crate) rig_setups: std::sync::OnceLock<HashMap<u32, [ob_render::render::lighting::RigLight; 3]>>,
    /// PathsFreeRoam.bin's reset zones (`free_roam_reset_zones`).
    pub(crate) reset_zones: std::sync::OnceLock<Vec<ob_sim::ai::route::ResetZone>>,
}

impl<K, V> Default for Memo<K, V> {
    fn default() -> Self {
        Memo::new()
    }
}

impl<K, V> Memo<K, V> {
    pub(crate) const fn new() -> Self {
        Memo(std::sync::Mutex::new(None))
    }
}

impl<K: std::hash::Hash + Eq, V> Memo<K, V> {
    pub(crate) fn get(&self, key: K, make: impl FnOnce() -> Result<V>) -> Result<std::sync::Arc<V>> {
        let cell = self.0.lock().unwrap().get_or_insert_with(HashMap::new).entry(key).or_default().clone();
        let mut slot = cell.lock().unwrap();
        if let Some(v) = slot.as_ref() {
            return Ok(v.clone());
        }
        let v = std::sync::Arc::new(make()?);
        *slot = Some(v.clone());
        Ok(v)
    }
}

/// RoutesFreeRoam.bin pruned as free roam loads it for career `stage`
/// (`RouteFile::finalize_free_roam_paths` with PathsFreeRoam.bin): the same
/// files give the same network, so it is made once a run (it took ~17 ms
/// at every free roam start, twice: the traffic's and the encounters').
pub(crate) fn free_roam_routes(
    caches: &Caches,
    root: &std::path::Path,
    stage: u32,
) -> Result<std::sync::Arc<ob_formats::formats::ai_routes::RouteFile>> {
    caches.free_roam.get((root.to_path_buf(), stage, ob_map::tools::map::roads::version()), || {
        let path = ob_core::game_fs::path(&root, &format!("TRACKS/ROUTES{EXPLORE_REGION}/RoutesFreeRoam.bin"));
        let mut file = ob_formats::formats::ai_routes::RouteFile::parse(
            &ob_core::game_fs::read_route(&path).with_context(|| format!("reading {}", path.display()))?,
        );
        let paths = ob_core::game_fs::path(&root, &format!("TRACKS/ROUTES{EXPLORE_REGION}/PathsFreeRoam.bin"));
        file.finalize_free_roam_paths(
            &ob_core::game_fs::read_route(&paths).with_context(|| format!("reading {}", paths.display()))?,
            4000,
            stage,
        );
        Ok(file)
    })
}

/// The encounter racers' routes: [`free_roam_routes`] with the racing
/// speeds for the racers' best `class`, `suv` and the speed `mode`
/// (`AiRoutes::racing_speeds`, ~40 ms, a function of these alone), made
/// once a run for each.
pub(crate) fn encounter_routes(
    caches: &Caches,
    root: &std::path::Path,
    stage: u32,
    curves: Option<&ob_sim::ai::route::ClassCurves>,
    speeds: Option<(usize, bool, usize)>,
) -> Result<std::sync::Arc<ob_sim::ai::route::AiRoutes>> {
    let speeds = speeds.filter(|_| curves.is_some());
    caches.encounter.get((root.to_path_buf(), stage, speeds, ob_map::tools::map::roads::version()), || {
        let file = (*free_roam_routes(caches, root, stage)?).clone();
        let mut routes = ob_sim::ai::route::AiRoutes {
            file,
            track: 4000,
            backward: false,
            race_coords: false,
            resets: Vec::new(),
            blocks: Vec::new(),
        };
        if let (Some(curves), Some((class, suv, mode))) = (curves, speeds) {
            routes.racing_speeds(curves, class, suv, mode, None);
        }
        Ok(routes)
    })
}

/// The typed track cameras of GLOBAL/InGameCommon.bun (0x8003B202, the
/// camera manager +0x14: NOS, Jump, Speed, Corner, Burnout, PowerSlide).
pub(crate) fn typed_cameras(caches: &Caches, root: &std::path::Path) -> std::sync::Arc<Vec<CameraGroup>> {
    caches
        .typed_cameras
        .get_or_init(|| {
            std::sync::Arc::new(ob_assets::cameras::groups(root, "GLOBAL/InGameCommon.bun", ob_formats::formats::camera_data::TYPED_CAMERAS))
        })
        .clone()
}

/// The run's caches and the game folder as the world crate's route source (`ob_world::encounters::RouteCache`).
pub(crate) struct GameRoutes {
    pub(crate) caches: std::sync::Arc<Caches>,
    pub(crate) root: PathBuf,
}

impl ob_world::encounters::RouteCache for GameRoutes {
    fn free_roam(&self, stage: u32) -> Result<std::sync::Arc<ob_formats::formats::ai_routes::RouteFile>> {
        free_roam_routes(&self.caches, &self.root, stage)
    }
    fn encounter(
        &self,
        stage: u32,
        curves: Option<&ob_sim::ai::route::ClassCurves>,
        speeds: Option<(usize, bool, usize)>,
    ) -> Result<std::sync::Arc<ob_sim::ai::route::AiRoutes>> {
        encounter_routes(&self.caches, &self.root, stage, curves, speeds)
    }
}
