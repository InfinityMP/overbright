//! The editor's shared state: one map mod open on one region (a
//! [`MapSession`]) and the window's own state. Every panel reads and
//! changes this; edits are [`Op`](ob_map::tools::map::ops::Op)s run through
//! [`super::undo::run`], or in-place edits ended by [`commit`], each one
//! undo step.

use std::collections::HashMap;
use std::path::PathBuf;

use glam::Vec3;

use ob_core::draw::camera::Camera;
use ob_formats::formats::roads::RoadNet;
use ob_map::tools::map::format::MapMod;
use ob_menus::tools::map::assets::{GameAssets, MapAssets};
use ob_assets::world::World;

/// Which kind of thing is selected, and so which tools and properties
/// apply: a prop (`Props`) or a race point (`Races`). There are no
/// separate editing modes; selecting in the tree or the view sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Props,
    Races,
}

/// Which part of the mod the editor is brought forward for. `Both` is the editor's own window; Studio's World
/// workspace is `World` (the props: their tree, tools and layer; race layers hidden) and Races is `Races` (the
/// race list, race tools and route layer; the props layer dimmed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Focus {
    #[default]
    Both,
    World,
    Races,
}

/// How every tool that places or moves snaps (one mode for all of them, cycled with `K`): **To surface**
/// (steps, and a prop lands on the ground there; race and collision points snap), **Keep height** (steps, the
/// height stays; the default and what Snap always did), **Free** (nothing snaps).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SnapMode {
    Surface,
    #[default]
    KeepHeight,
    Free,
}

impl SnapMode {
    pub const ALL: [SnapMode; 3] = [SnapMode::Surface, SnapMode::KeepHeight, SnapMode::Free];

    /// The next mode in the cycle.
    pub fn next(self) -> SnapMode {
        match self {
            SnapMode::Surface => SnapMode::KeepHeight,
            SnapMode::KeepHeight => SnapMode::Free,
            SnapMode::Free => SnapMode::Surface,
        }
    }

    /// The mode's name (the menu, the toolbar and the hint line).
    pub fn label(self) -> &'static str {
        use crate::studio::words;
        match self {
            SnapMode::Surface => words::t(words::SNAP_TO_SURFACE),
            SnapMode::KeepHeight => words::t(words::SNAP_KEEP_HEIGHT),
            SnapMode::Free => words::t(words::SNAP_FREE),
        }
    }

    /// Whether points snap at all.
    pub fn snaps(self) -> bool {
        self != SnapMode::Free
    }
}

pub use ob_map::tools::map::ops::RacePoint;
pub use ob_studio::session::{Issue, Level, MapSession};

/// The 3D view's texture pick (Studio's Looks): the window arms it, the viewport answers with the next click.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PickTexture {
    /// The next click in the view names the texture of the surface under it (and selects nothing).
    pub armed: bool,
    /// The answer, until the window takes it: Some(None) is a click that met no surface.
    pub picked: Option<Option<super::viewport::PickedTexture>>,
}

/// The whole editor state: the open mod (`session`: the mod, its world,
/// the undo history) and what only the window has (camera, selection,
/// tools, views).
pub struct EditorState {
    /// The game folder (`NFSU2_ROOT`).
    pub root: PathBuf,
    /// The map mods' folder (`<data>/maps`).
    pub maps: PathBuf,
    /// The mod being edited, its region and world, the undo history
    /// (`session.folder`: its folder name under `maps`).
    pub session: MapSession,
    /// Selected placements (indices into `session.world.placements`).
    pub selection: Vec<usize>,
    /// The race being edited (index into `session.map.races`).
    pub race: Option<usize>,
    /// What a test run starts with besides the place: the car and the
    /// world clock (time of day and weather); empty: the game's own.
    pub run_focus: ob_map::tools::map::link::Focus,
    /// The test target that stays: what F5 tests (the race last chosen with Test race, or the spot of the last
    /// Drive here) until something else is chosen; kept per mod in `.editor/editor.toml` (view state, never in the
    /// mod). The car and clock it starts with are `run_focus`.
    pub test_target: Option<super::testplay::Target>,
    /// The target or the car and clock changed since `editor.toml` was written.
    pub target_dirty: bool,
    /// Where the test run sends its telemetry (`--telemetry`; a local address): Runs' Send telemetry. Off (none)
    /// unless the player turns it on.
    pub run_telemetry: Option<std::net::SocketAddr>,
    /// A kept test run also writes its performance trace beside the run (Runs' Profile test runs; off unless the
    /// player turns it on).
    pub run_profile: bool,
    /// The world animation playing in the view (the Browser's Play in World).
    pub anim_play: Option<super::anim_play::AnimPlay>,
    /// Props left out of the test layer for the one run that is open or starting (Race ▸ Test without selected
    /// props): nothing is saved, and the list is cleared when the run ends.
    pub left_out: Vec<ob_map::tools::map::ops::PropKey>,
    pub point: Option<RacePoint>,
    pub camera: Camera,
    pub mode: Mode,
    /// Which workspace the editor is shown for (Studio sets it; the editor's own window shows both).
    pub focus: Focus,
    /// The road network over the top view (View ▸ Roads).
    pub roads: bool,
    /// The road View ▸ Show nearest road found (drawn with the roads).
    pub nearest_road: Option<super::roads::NearestRoad>,
    /// The collision layer over the view (View ▸ Collision).
    pub collision: super::collision::Show,
    /// What colours the collision layer (View ▸ Collision ▸ By kind / By surface).
    pub collision_colour: super::collision::Colour,
    /// What the layer shows and how it is drawn besides that (kinds switched off, opacity, wireframe, full-height
    /// walls): view state, never in the mod.
    pub collision_look: super::collision::Look,
    /// World: the collision layer also draws the races' barriers (off: permanent walls and free roam's own).
    pub race_barriers: bool,
    /// The places layer (View ▸ Places): shops, garage, car lots, event starts, cash pickups and tips, read only.
    pub places: super::places::Layer,
    /// The districts layer (View ▸ Districts): the free roam's neighbourhoods as outlines, edited as an overlay.
    pub districts: super::districts::Layer,
    /// What the view leaves out (H, Shift+H, this mod's changes only): view state, never in the mod.
    pub filter: super::views::ViewFilter,
    /// Where the camera goes next (a preset, Go to, a saved view); the viewport takes it.
    pub goal: Option<super::views::Goal>,
    /// The mod's saved views (`.editor/editor.toml`).
    pub views: Vec<super::views::SavedView>,
    /// The wall or drawn ground selected in the collision layer.
    pub wall: Option<super::collision::Picked>,
    /// The drawing tool armed (Edit ▸ Draw wall / Draw ground), and what it
    /// draws with.
    pub draw: Option<super::collision::Draw>,
    pub draw_settings: super::collision::DrawSettings,
    /// The simulation's cars drawn as models over the 3D view (Simulate
    /// tab, "Car models").
    pub replay: super::sim::cars::Replay,
    /// Looks' "pick a texture in the 3D view": armed by Studio, answered by the viewport's next click.
    pub pick_texture: PickTexture,
    /// Placed lamps: the tool, the selected lamp, a slider drag in progress.
    pub lamps: super::lamps::LampUi,
    /// Road editing (View ▸ Edit roads): the layer, the selected road and point, the armed tool.
    pub road_edit: super::road_edit::RoadUi,
    /// The status bar's last message.
    pub status: String,
    /// What the last action could not do, and why ([`EditorState::refuse`]); the window that hosts the editor takes
    /// it and shows it, as the message alone may only reach a log.
    pub refused: Option<String>,
    /// The snap mode every placing and moving tool follows.
    pub snap_mode: SnapMode,
    /// Road networks by base track, read on first use through `assets`
    /// (None: unreadable).
    pub nets: HashMap<u16, Option<RoadNet>>,
    /// The game data the editor reads (tracks, road networks): the game
    /// folder's unless given.
    pub assets: Box<dyn MapAssets>,
}

/// A panel of the window.
pub trait Panel {
    fn ui(&mut self, s: &mut EditorState, ui: &mut egui::Ui);
}

impl EditorState {
    /// Say that an action did nothing, and why.
    pub fn refuse(&mut self, why: impl Into<String>) {
        let why = why.into();
        self.status = why.clone();
        self.refused = Some(why);
    }

    /// The region's named neighbourhoods (the game's world map; empty where it names none).
    pub fn places(&self) -> Vec<ob_menus::tools::map::assets::Place> {
        self.assets.places(&self.session.region)
    }

    /// The neighbourhood under the camera.
    pub fn place_name(&self) -> Option<String> {
        let at = self.camera.position.truncate();
        ob_menus::tools::map::assets::place_at(&self.places(), at).map(|p| p.name.clone())
    }

    /// A state for `map` on `world`, a region as loaded without map mods
    /// (`World::load`); `map` is applied to it here. The undo history
    /// starts at `map`.
    pub fn new(
        root: PathBuf,
        region: &str,
        maps: PathBuf,
        folder: &str,
        map: MapMod,
        world: World,
        camera: Camera,
    ) -> EditorState {
        let race = (!map.races.is_empty()).then_some(0);
        let assets = GameAssets::new(root.clone());
        let mut session = MapSession::new(region, folder, map, world);
        session.set_roads(assets.roads_file(region));
        let mut s = EditorState {
            assets: Box::new(assets),
            root,
            maps,
            session,
            selection: Vec::new(),
            race,
            run_focus: Default::default(),
            test_target: None,
            target_dirty: false,
            run_telemetry: None,
            run_profile: false,
            anim_play: None,
            left_out: Vec::new(),
            point: None,
            camera,
            mode: Mode::Props,
            snap_mode: SnapMode::default(),
            focus: Focus::Both,
            roads: true,
            nearest_road: None,
            collision: super::collision::Show::Off,
            collision_colour: super::collision::Colour::Kind,
            collision_look: super::collision::Look::default(),
            race_barriers: false,
            places: Default::default(),
            districts: Default::default(),
            filter: Default::default(),
            goal: None,
            views: Vec::new(),
            wall: None,
            draw: None,
            draw_settings: Default::default(),
            replay: Default::default(),
            pick_texture: PickTexture::default(),
            lamps: Default::default(),
            road_edit: Default::default(),
            status: String::new(),
            refused: None,
            nets: HashMap::new(),
        };
        super::road_edit::sync(&mut s);
        s
    }
}

/// Record the edit just made to `s.session.map` as one undo step named
/// `label` ("Move XC_CONE_01") and apply the mod to the world again.
/// Nothing happens when the mod did not change. (Panels that still edit
/// the mod in place; new code runs an [`Op`](ob_map::tools::map::ops::Op)
/// through [`super::undo::run`].)
pub fn commit(s: &mut EditorState, label: &str) {
    super::undo::commit(s, label);
}

/// Where the world point `p` lands in the viewport `rect` (None behind
/// the camera).
pub fn project(s: &EditorState, rect: egui::Rect, p: Vec3) -> Option<egui::Pos2> {
    let aspect = (rect.width() / rect.height().max(1.0)).max(1e-3);
    let clip = s.camera.view_projection(aspect) * p.extend(1.0);
    if clip.w <= 1e-4 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    Some(egui::pos2(rect.left() + (ndc.x * 0.5 + 0.5) * rect.width(), rect.top() + (0.5 - ndc.y * 0.5) * rect.height()))
}
