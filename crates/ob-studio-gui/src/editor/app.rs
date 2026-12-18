//! The editor's window contents without the window: the layout (menu,
//! toolbar, mod tree, viewport, properties, bottom tabs, status bar), the
//! dialogs, opening / making / saving a mod (the mod's history: every step
//! in its journal, saved at quiet points, the restore prompt, one writer
//! per mod), the command line, and painting one frame with egui-wgpu
//! into any texture (the window's, or an off-screen one for `--shot`).

use ob_look::words;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context as _, Result, bail, ensure};
use glam::Vec3;

use super::menu;
use super::state::{EditorState, Mode, Panel};
use super::theme;
use super::undo;
use ob_core::draw::camera::Camera;
use ob_render::render::Gpu;
use ob_studio::history;
use ob_studio::history::History;
use ob_map::tools::map::format::{MapMod, valid_id, valid_region};
use ob_map::tools::map::store;
use ob_assets::world::World;
pub use parts::race_ground;

/// The region a new mod starts on.
pub const DEFAULT_REGION: &str = "L4RA";
/// How often the open mod's history looks for work (saving at a quiet
/// point, another program's changes and requests).
pub const TICK_EVERY: Duration = Duration::from_secs(1);
/// An older editor's autosave in the mod's `.editor/` folder: offered once
/// on opening, never written.
pub const AUTOSAVE: &str = store::AUTOSAVE;
/// Who holds a mod open in this editor (the history's lock and steps).
pub const PROGRAM: &str = history::STUDIO;
/// Editor-only state in the mod's `.editor/` folder (camera, region, panel
/// sizes); not exported.
pub const EDITOR_TOML: &str = store::EDITOR_TOML;
/// How many recently opened mods the File menu lists.
pub const RECENT: usize = 8;

// --- files ------------------------------------------------------------------

/// Write `m` as `<maps>/<folder>/map.obmap`: through a temporary file,
/// flushed to the disk, then renamed over the old one, so a crash or a
/// full disk leaves the old file whole.
pub fn save_mod(maps: &Path, folder: &str, m: &MapMod) -> Result<PathBuf> {
    ensure!(valid_id(folder), "`{folder}` is not a map mod folder name (a-z, 0-9, - and _)");
    let path = maps.join(folder).join(store::FILE);
    ob_core::platform::fs::write_atomic(&path, m.write().as_bytes(), true)
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(path)
}

pub fn autosave_path(maps: &Path, folder: &str) -> PathBuf {
    store::editor_dir(maps, folder).join(AUTOSAVE)
}

/// Remove an older editor's autosave (once its changes are restored or
/// discarded).
pub fn remove_autosave(maps: &Path, folder: &str) {
    let p = autosave_path(maps, folder);
    if p.exists()
        && let Err(e) = std::fs::remove_file(&p)
    {
        log::warn!("editor: could not remove {}: {e}", p.display());
    }
}

/// An older editor's autosave to offer on opening: newer than the saved mod
/// (or the mod is missing), readable, and different from `saved`. With its
/// time.
pub fn pending_autosave(maps: &Path, folder: &str, saved: Option<&MapMod>) -> Option<(MapMod, SystemTime)> {
    let auto = autosave_path(maps, folder);
    let at = std::fs::metadata(&auto).and_then(|m| m.modified()).ok()?;
    let file = maps.join(folder).join(store::FILE);
    if let Ok(t) = std::fs::metadata(&file).and_then(|m| m.modified())
        && t > at
    {
        return None;
    }
    let m = match store::read_file(&auto) {
        Ok(m) => m,
        Err(e) => {
            log::warn!("editor: autosave not readable: {e:#}");
            return None;
        }
    };
    (saved != Some(&m)).then_some((m, at))
}

/// The resizable panels' sizes (points): the tree's and the properties'
/// widths, the bottom tabs' height. None: the panel's default.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct PanelSizes {
    pub tree: Option<f32>,
    pub properties: Option<f32>,
    pub bottom: Option<f32>,
}

/// A size worth keeping: finite and within what any window gives a panel.
fn panel_size(v: f32) -> Option<f32> {
    (v.is_finite() && (40.0..=8192.0).contains(&v)).then_some(v)
}

/// Editor-only state of a mod (`.editor/editor.toml`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ModView {
    pub region: Option<String>,
    pub camera: Option<(Vec3, f32, f32)>,
    pub panels: PanelSizes,
    /// The saved views (View ▸ Views).
    pub views: Vec<super::views::SavedView>,
    /// The test target that stays (F5) and the car and clock it starts with.
    pub test: Option<super::testplay::Target>,
    pub focus: ob_map::tools::map::link::Focus,
}

impl ModView {
    pub fn read(maps: &Path, folder: &str) -> ModView {
        let Ok(text) = std::fs::read_to_string(store::editor_dir(maps, folder).join(EDITOR_TOML)) else {
            return ModView::default();
        };
        let Ok(t) = toml::from_str::<toml::Table>(&text) else { return ModView::default() };
        let region = t.get("region").and_then(|v| v.as_str()).filter(|r| valid_region(r)).map(str::to_string);
        let f = |k: &str| {
            t.get(k).and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64))).map(|v| v as f32)
        };
        let camera = match (t.get("camera").and_then(|v| v.as_array()), f("yaw"), f("pitch")) {
            (Some(a), Some(yaw), Some(pitch)) if a.len() == 3 => {
                let c: Vec<f32> = a
                    .iter()
                    .filter_map(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
                    .map(|v| v as f32)
                    .collect();
                (c.len() == 3 && c.iter().all(|v| v.is_finite())).then(|| (Vec3::new(c[0], c[1], c[2]), yaw, pitch))
            }
            _ => None,
        };
        let panels = PanelSizes {
            tree: f("tree_width").and_then(panel_size),
            properties: f("properties_width").and_then(panel_size),
            bottom: f("bottom_height").and_then(panel_size),
        };
        let num = |v: &toml::Value| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)).map(|v| v as f32);
        let views = t
            .get("views")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| {
                        let v = v.as_table()?;
                        let name = v.get("name")?.as_str()?.trim().to_string();
                        let c: Vec<f32> = v.get("camera")?.as_array()?.iter().filter_map(num).collect();
                        let (yaw, pitch) = (num(v.get("yaw")?)?, num(v.get("pitch")?)?);
                        let collision = match v.get("collision").and_then(|c| c.as_str()) {
                            Some("invisible") => super::collision::Show::Invisible,
                            Some("all") => super::collision::Show::All,
                            _ => super::collision::Show::Off,
                        };
                        let flag = |k: &str| v.get(k).and_then(|b| b.as_bool()).unwrap_or(false);
                        (!name.is_empty() && c.len() == 3 && c.iter().chain([&yaw, &pitch]).all(|f| f.is_finite()))
                            .then(|| super::views::SavedView {
                                name,
                                camera: (Vec3::new(c[0], c[1], c[2]), yaw, pitch),
                                collision,
                                race_barriers: flag("race_barriers"),
                                mod_only: flag("mod_only"),
                            })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let (test, focus) = super::target::read(&t);
        ModView { region, camera, panels, views, test, focus }
    }

    pub fn write(&self, maps: &Path, folder: &str) -> Result<()> {
        let mut s = String::from("# Overbright map editor: this mod's view (not part of the mod).\n");
        if let Some(r) = &self.region {
            s.push_str(&format!("region = \"{r}\"\n"));
        }
        if let Some((p, yaw, pitch)) = self.camera {
            s.push_str(&format!("camera = [{:?}, {:?}, {:?}]\nyaw = {:?}\npitch = {:?}\n", p.x, p.y, p.z, yaw, pitch));
        }
        for (key, v) in [
            ("tree_width", self.panels.tree),
            ("properties_width", self.panels.properties),
            ("bottom_height", self.panels.bottom),
        ] {
            if let Some(v) = v.and_then(panel_size) {
                s.push_str(&format!("{key} = {:?}\n", v.round()));
            }
        }
        for v in &self.views {
            let (p, yaw, pitch) = v.camera;
            let collision = match v.collision {
                super::collision::Show::Off => "off",
                super::collision::Show::Invisible => "invisible",
                super::collision::Show::All => "all",
            };
            s.push_str(&format!(
                "\n[[views]]\nname = {:?}\ncamera = [{:?}, {:?}, {:?}]\nyaw = {:?}\npitch = {:?}\ncollision = \"{collision}\"\nrace_barriers = {}\nmod_only = {}\n",
                v.name, p.x, p.y, p.z, yaw, pitch, v.race_barriers, v.mod_only
            ));
        }
        s.push_str(&super::target::write(self.test.as_ref(), &self.focus));
        ob_core::platform::fs::write_atomic(&store::editor_dir(maps, folder).join(EDITOR_TOML), s.as_bytes(), false)?;
        Ok(())
    }
}

/// The region a mod is edited on: the command line's, else editor.toml's,
/// else its first edit's, else the first race's base region (L4RA).
pub fn mod_region(cli: Option<&str>, view: &ModView, m: &MapMod) -> String {
    cli.map(str::to_string)
        .or_else(|| view.region.clone())
        .or_else(|| m.props.first().map(|e| e.region().to_ascii_uppercase()))
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The recently opened mods' list's file name.
pub const RECENT_FILE: &str = "editor-recent.txt";

/// The recently opened mods' list: in Overbright's own folder
/// (`platform::dirs::config`, so a portable install's `data/` and the
/// locations file are honoured) for the map mods' folder in use; beside
/// another maps folder given with `--maps`.
fn recent_file(maps: &Path) -> PathBuf {
    if maps == ob_core::platform::dirs::maps() {
        return ob_core::platform::dirs::config().join(RECENT_FILE);
    }
    maps.parent().unwrap_or(maps).join(RECENT_FILE)
}

/// The recently opened mods, newest first.
pub fn recent(maps: &Path) -> Vec<String> {
    std::fs::read_to_string(recent_file(maps))
        .map(|t| t.lines().map(str::trim).filter(|l| valid_id(l)).map(str::to_string).take(RECENT).collect())
        .unwrap_or_default()
}

fn note_recent(maps: &Path, folder: &str) {
    let mut list = recent(maps);
    list.retain(|f| f != folder);
    list.insert(0, folder.to_string());
    list.truncate(RECENT);
    let _ = ob_core::platform::fs::write_atomic(&recent_file(maps), (list.join("\n") + "\n").as_bytes(), false);
}

// --- command line -------------------------------------------------------------

/// `--hover` values and the toolbar items they name.
const HOVER: [(&str, &str); 3] = [("simulate", "Simulate"), ("drive-here", "Drive here"), ("test-race", "Test race")];

/// The map editor's options (Studio's World and Races, and the tests): `[--mod <folder>] [--region <code>] [--maps <dir>]
/// [--shot out.png --size WxH [--scale F] [--mode props|races] [--view 3d|street|whole|top] [--light work|game] [--tab <name>]]`
#[derive(Clone, Debug, PartialEq)]
pub struct Cli {
    pub folder: Option<String>,
    pub region: Option<String>,
    /// The map mods' folder (default `<data>/maps`).
    pub maps: Option<PathBuf>,
    pub shot: Option<PathBuf>,
    pub size: (u32, u32),
    pub scale: f32,
    /// Which side of the selection is in front (`--mode props|races`):
    /// the properties panel and the tools follow it.
    pub mode: Option<Mode>,
    /// A toolbar tool picked (`--tool select|move|rotate|checkpoint|start|finish|grid`).
    pub tool: Option<menu::Tool>,
    /// The 3D view's look (`--view street|whole|top`).
    pub look: Option<String>,
    /// Work light or Game look (`--light work|game`).
    pub light: Option<String>,
    pub tab: Option<String>,
    /// A placed lamp selected for the shot (`--lamp ID`).
    pub lamp: Option<String>,
    /// A prop this mod added, selected for the shot (`--added ID`).
    pub added: Option<String>,
    /// Placements selected for the shot (`--select 12,40`).
    pub select: Vec<usize>,
    /// A recorded simulation to show (`--sim stream.txt[@seconds[:car[:chase]]]`, the car followed).
    pub sim: Option<String>,
    /// A toolbar button the pointer rests on, its tooltip shown
    /// (`--hover simulate|drive-here|test-race`).
    pub hover: Option<String>,
    /// A help page open (`--dialog how-to-test|controls`).
    pub dialog: Option<String>,
    /// Test race or Drive here started in the first frame (`--run
    /// test-race|drive-here`; only with `OB_GAME_EXE` naming a stand-in).
    pub run: Option<menu::Command>,
    /// The collision layer shown (`--collision off|invisible|all`).
    pub collision: Option<super::collision::Show>,
    /// The districts layer shown, with district N selected (`--districts`, `--district N`).
    pub districts: Option<Option<usize>>,
    /// The roads layer shown for editing, with this road selected (`--roads`, `--road KEY`).
    pub road: Option<Option<String>>,
    /// The 3D camera placed (`--camera x,y,z[,yaw,pitch]`, metres and
    /// degrees; yaw 0 looks along +Y).
    pub camera: Option<[f32; 5]>,
}

impl Default for Cli {
    fn default() -> Cli {
        Cli {
            folder: None,
            region: None,
            maps: None,
            shot: None,
            size: (1600, 900),
            scale: 1.0,
            mode: None,
            tool: None,
            look: None,
            light: None,
            tab: None,
            lamp: None,
            added: None,
            select: Vec::new(),
            sim: None,
            hover: None,
            dialog: None,
            run: None,
            collision: None,
            districts: None,
            road: None,
            camera: None,
        }
    }
}

pub const USAGE: &str = "usage: [--mod <folder>] [--region <code>] [--maps <dir>]\n       --shot out.png [--size WxH] [--scale F] [--mod <folder>] [--region <code>] [--mode props|races] [--tool <name>] [--view 3d|street|whole|top] [--light work|game] [--tab browser|validation|race|simulate|log] [--select N,M] [--lamp ID] [--added ID] [--sim stream.txt[,more.txt…][@seconds[:car[:chase]]]] [--hover simulate|drive-here|test-race] [--dialog how-to-test|controls] [--run test-race|drive-here] [--collision off|invisible|all] [--districts] [--district N] [--roads] [--road KEY] [--camera x,y,z[,yaw,pitch]]";

impl Cli {
    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Cli> {
        let mut c = Cli::default();
        let mut it = args.into_iter();
        while let Some(a) = it.next() {
            let mut val = |name: &str| it.next().with_context(|| format!("{name} needs a value\n{USAGE}"));
            match a.as_str() {
                "--mod" => {
                    let f = val("--mod")?;
                    ensure!(valid_id(&f), "--mod: `{f}` is not a map mod folder name (a-z, 0-9, - and _)");
                    c.folder = Some(f);
                }
                "--region" => {
                    let r = val("--region")?.to_ascii_uppercase();
                    ensure!(valid_region(&r), "--region: `{r}` is not a region code (as L4RA)");
                    c.region = Some(r);
                }
                "--maps" => c.maps = Some(PathBuf::from(val("--maps")?)),
                "--shot" => c.shot = Some(PathBuf::from(val("--shot")?)),
                "--size" => {
                    let s = val("--size")?;
                    let (w, h) = s.split_once(['x', 'X']).with_context(|| format!("--size: `{s}` is not WxH"))?;
                    let (w, h): (u32, u32) = (w.parse()?, h.parse()?);
                    ensure!((64..=8192).contains(&w) && (64..=8192).contains(&h), "--size: {w}x{h} outside 64..8192");
                    c.size = (w, h);
                }
                "--scale" => {
                    let s: f32 = val("--scale")?.parse()?;
                    ensure!((0.5..=4.0).contains(&s), "--scale: {s} outside 0.5..4");
                    c.scale = s;
                }
                "--mode" => {
                    c.mode = Some(match val("--mode")?.as_str() {
                        "props" => Mode::Props,
                        "races" => Mode::Races,
                        m => bail!("--mode: `{m}` (props or races)"),
                    })
                }
                "--tool" => {
                    let v = val("--tool")?.to_ascii_lowercase().replace(['-', '_'], " ");
                    c.tool =
                        Some(menu::Tool::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(&v)).with_context(
                            || format!("--tool: `{v}` (select, move, rotate, checkpoint, start, finish, grid or ai-line)"),
                        )?);
                }
                "--view" => {
                    let v = val("--view")?;
                    match v.as_str() {
                        "3d" => {}
                        "street" | "whole" | "top" => c.look = Some(v.clone()),
                        v => bail!("--view: `{v}` (3d, street, whole or top)"),
                    }
                }
                "--light" => {
                    let v = val("--light")?;
                    ensure!(v == "work" || v == "game", "--light: `{v}` (work or game)");
                    c.light = Some(v);
                }
                "--tab" => c.tab = Some(val("--tab")?.to_ascii_lowercase()),
                "--lamp" => c.lamp = Some(val("--lamp")?),
                "--added" => c.added = Some(val("--added")?),
                "--sim" => c.sim = Some(val("--sim")?),
                "--hover" => {
                    let v = val("--hover")?.to_ascii_lowercase();
                    ensure!(HOVER.iter().any(|h| h.0 == v), "--hover: `{v}` (simulate, drive-here or test-race)");
                    c.hover = Some(v);
                }
                "--dialog" => {
                    let v = val("--dialog")?.to_ascii_lowercase();
                    ensure!(v == "how-to-test" || v == "controls", "--dialog: `{v}` (how-to-test or controls)");
                    c.dialog = Some(v);
                }
                "--run" => {
                    let v = val("--run")?.to_ascii_lowercase();
                    c.run = Some(match v.as_str() {
                        "test-race" => menu::Command::TestRace,
                        "drive-here" => menu::Command::DriveHere,
                        "record-drive" => menu::Command::RecordDrive,
                        _ => bail!("--run: `{v}` (test-race, drive-here or record-drive)"),
                    });
                    // A shot never starts the real game (it would open a window).
                    ensure!(
                        std::env::var_os("OB_GAME_EXE").is_some_and(|p| !p.is_empty()),
                        "--run needs OB_GAME_EXE naming a stand-in game"
                    );
                }
                "--collision" => {
                    let v = val("--collision")?.to_ascii_lowercase();
                    c.collision = Some(
                        super::collision::Show::parse(&v)
                            .with_context(|| format!("--collision: `{v}` (off, invisible or all)"))?,
                    );
                }
                "--districts" => c.districts = Some(c.districts.flatten()),
                "--district" => c.districts = Some(Some(val("--district")?.parse().context("--district: not a number")?)),
                "--roads" => c.road = Some(c.road.flatten()),
                "--road" => c.road = Some(Some(val("--road")?)),
                "--camera" => {
                    let v = val("--camera")?;
                    let n: Vec<f32> = v
                        .split(',')
                        .map(|x| x.trim().parse::<f32>())
                        .collect::<Result<_, _>>()
                        .with_context(|| format!("--camera: `{v}` is not x,y,z[,yaw,pitch]"))?;
                    ensure!(n.len() == 3 || n.len() == 5, "--camera: `{v}` is not x,y,z[,yaw,pitch]");
                    c.camera =
                        Some([n[0], n[1], n[2], n.get(3).copied().unwrap_or(0.0), n.get(4).copied().unwrap_or(0.0)]);
                }
                "--select" => {
                    let v = val("--select")?;
                    c.select = v
                        .split(',')
                        .map(|x| x.trim().parse::<usize>())
                        .collect::<Result<_, _>>()
                        .with_context(|| format!("--select: `{v}` is not a list of placement numbers"))?;
                }
                "-h" | "--help" => bail!("{USAGE}"),
                other => bail!("unknown argument `{other}`\n{USAGE}"),
            }
        }
        ensure!(c.folder.is_some() || c.region.is_none(), "--region needs --mod");
        Ok(c)
    }
}

// --- panels -----------------------------------------------------------------

/// What `paint` hands the viewport before egui draws: the device, egui's
/// renderer (to register the world's texture) and this frame's encoder.
pub struct Gfx<'a> {
    pub gpu: &'a Gpu,
    pub egui: &'a mut egui_wgpu::Renderer,
    pub encoder: &'a mut wgpu::CommandEncoder,
}

/// The centre panel: drawn as a panel, then given the GPU to render what
/// it showed.
pub trait Viewport: Panel {
    fn render(&mut self, _s: &mut EditorState, _gfx: &mut Gfx<'_>) {}
    /// Switch the 3D view's look by name (`street`, `whole`, `top`).
    fn set_look(&mut self, _s: &mut EditorState, _look: &str) {}
    /// The camera a save keeps: the 3D one while the top-down overview
    /// shows.
    fn kept_camera(&self, s: &EditorState) -> Camera {
        s.camera
    }
    /// Draw every frame at this animation time (seconds) instead of the
    /// time since the start: `--shot` pictures are then the same on every
    /// run.
    fn fix_clock(&mut self, _seconds: f32) {}
    /// Studio's shading mode of the view (`ob_render::render::SHADE_*`; 0 the game's own draw).
    fn set_shade(&mut self, _shade: u8) {}
}

/// The window's panels. The editor's parts register here
/// ([`Panels::standard`]); the shell owns only the layout.
pub struct Panels {
    /// The centre (3D view / map).
    pub viewport: Box<dyn Viewport>,
    /// The left column (the mod tree), top to bottom.
    pub tree: Vec<Box<dyn Panel>>,
    /// The right column (properties of the selection).
    pub properties: Vec<Box<dyn Panel>>,
    /// The bottom tabs: (key for `--tab`, title, panel).
    pub tabs: Vec<(&'static str, &'static str, Box<dyn Panel>)>,
    /// Buttons at the toolbar's right, before Drive here and Test race
    /// (Simulate).
    pub run_tools: Vec<Box<dyn Panel>>,
    /// The props' tool and snap settings (the toolbar's Select / Move /
    /// Rotate / Snap).
    pub props: parts::Shared<super::props::Props>,
    /// The race tools and road snapping (the toolbar's race slot).
    pub races: parts::Shared<super::races::Races>,
    /// The prop browser (its pictures are drawn after the egui pass,
    /// [`App::render_view`]).
    pub browser: parts::Shared<super::browser::Browser>,
    /// The simulation (the Simulate tab, its button, hook and overlay).
    pub sim: super::sim::panel::Shared,
    /// Called every frame after the layout (no visible place): handlers of
    /// menu commands such as Test race.
    pub hooks: Vec<Box<dyn Panel>>,
    /// Drawn over the viewport, before it handles the pointer: handles,
    /// drop targets, the keys that act in the viewport.
    pub overlays: Vec<Box<dyn Overlay>>,
    /// Strips under the 3D view / map, inside the centre (the simulation's
    /// timeline); each shows only while it has something to show.
    pub under_view: Vec<Box<dyn Panel>>,
}

/// The overlays' layer order: below the view's look buttons (an egui layer that is no area draws after the areas of
/// its order, so the same order would put the route over the buttons).
pub const OVERLAY_ORDER: egui::Order = egui::Order::Background;

/// Something drawn over the viewport `rect` with `painter` (a layer above
/// the viewport's image). Returns true when it takes the pointer this
/// frame (a handle under it or dragged): the viewport then does not pick
/// or start a camera drag with that click ([`pointer_taken`]).
pub trait Overlay {
    fn overlay(&mut self, s: &mut EditorState, ctx: &egui::Context, painter: &egui::Painter, rect: egui::Rect) -> bool;
}

fn pointer_taken_id() -> egui::Id {
    egui::Id::unique("editor.pointer_taken")
}

/// Whether an overlay took the pointer this frame (the viewport asks
/// before picking).
pub fn pointer_taken(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(pointer_taken_id()).unwrap_or(false))
}

fn covered_id() -> egui::Id {
    egui::Id::unique("editor.covered")
}

/// Say which part of the view a panel covers ([`App::covered`]): the overlays and the view's own buttons are neither drawn
/// nor clicked there. They are painted in layers above the panel.
pub(super) fn set_covered(ctx: &egui::Context, by: Option<egui::Rect>) {
    ctx.data_mut(|d| d.insert_temp(covered_id(), by));
}

/// What is left of the view `rect` beside the panel over it ([`set_covered`]).
pub(super) fn uncovered(ctx: &egui::Context, rect: egui::Rect) -> egui::Rect {
    let by = ctx.data(|d| d.get_temp::<Option<egui::Rect>>(covered_id())).flatten();
    match by.filter(|c| c.intersects(rect)) {
        Some(c) => rect.with_max_x(c.left().clamp(rect.left(), rect.right())),
        None => rect,
    }
}

/// Whether the pointer is over the panel that lies over the view `rect` ([`set_covered`]).
pub(super) fn on_panel(ctx: &egui::Context, rect: egui::Rect) -> bool {
    let free = uncovered(ctx, rect);
    ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| rect.contains(p) && !free.contains(p))
}

/// Whether the camera flies (right button held over the viewport): the
/// single-letter keys are then the camera's.
pub fn flying(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.pointer.secondary_down())
}

impl Panels {
    /// The editor's panels. Each part adds itself here.
    pub fn standard() -> Panels {
        let props = std::rc::Rc::new(std::cell::RefCell::new(super::props::Props::default()));
        let browser = std::rc::Rc::new(std::cell::RefCell::new(super::browser::Browser::default()));
        let sim = super::sim::panel::Shared::default();
        let races = std::rc::Rc::new(std::cell::RefCell::new(super::races::Races::new()));
        // Select at the start: a click selects, nothing is armed (the
        // race tools start at Select on their own).
        props.borrow_mut().tool = super::props::Tool::Select;
        Panels {
            viewport: Box::new(super::viewport::Viewport::new()),
            tree: vec![Box::new(parts::TreeRaces(races.clone())), Box::new(parts::TreeProps), Box::new(super::places::TreePlaces), Box::new(super::districts::TreeDistricts), Box::new(super::road_edit::TreeRoads)],
            properties: vec![
                Box::new(parts::PropsPanel(props.clone())),
                Box::new(parts::RacesPanel(races.clone())),
                Box::new(super::places::PlacesPanel),
                Box::new(super::districts::DistrictsPanel),
            ],
            tabs: vec![
                ("browser", "Prop browser", Box::new(parts::BrowserTab(browser.clone()))),
                (super::race_strip::TAB, "Race", Box::new(parts::RaceStripTab(races.clone()))),
                ("validation", "Validation", Box::new(parts::RacesValidation(races.clone()))),
                (super::stream_tab::TAB, "Streaming", Box::new(super::stream_tab::StreamTab::default())),
                (super::sim::TAB, "Simulate", Box::new(super::sim::SimTab(sim.clone()))),
            ],
            run_tools: vec![Box::new(super::sim::SimTool(sim.clone()))],
            hooks: vec![
                Box::new(super::testplay::TestPanel { races: Some(races.clone()), ..Default::default() }),
                Box::new(parts::RacesHook(races.clone())),
                Box::new(super::sim::SimHook(sim.clone())),
            ],
            overlays: vec![
                Box::new(parts::Follow(races.clone())),
                // Under the props' and races' marks.
                Box::new(crate::studio::preview::GhostOverlay),
                Box::new(super::collision::CollisionOverlay::default()),
                Box::new(super::districts::DistrictsOverlay),
                Box::new(super::places::PlacesOverlay),
                Box::new(super::testplay::SpawnMarker),
                Box::new(super::lamps::LampOverlay),
                Box::new(super::road_edit::RoadsOverlay),
                Box::new(parts::PropsOverlay { props: props.clone(), browser: browser.clone() }),
                Box::new(parts::RacesOverlay { races: races.clone(), dragging: false }),
                Box::new(super::sim::SimOverlay(sim.clone())),
            ],
            under_view: vec![Box::new(super::sim::Timeline(sim.clone()))],
            sim,
            props,
            races,
            browser,
        }
    }
}

/// The parts' panels as the shell places them: one `Props` and one
/// `Browser` shared by their panel, toolbar and viewport overlay.
mod parts {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::{EditorState, Overlay, Panel, flying};
    use crate::editor::browser::Browser;
    use crate::editor::menu::{self, Command};
    use crate::editor::props::{self, Props};
    use crate::editor::races::Races;
    use crate::editor::state::{Focus, Mode};
    use crate::editor::{tree_props, tree_races};

    pub type Shared<T> = Rc<RefCell<T>>;

    /// The properties of the selected props.
    pub struct PropsPanel(pub Shared<Props>);

    impl Panel for PropsPanel {
        fn ui(&mut self, s: &mut EditorState, ui: &mut egui::Ui) {
            if s.mode == Mode::Props {
                if !s.selection.is_empty() {
                    s.lamps.selected = None;
                }
                if (!s.selection.is_empty() || s.lamps.selected.is_some() || s.wall.is_some()) && s.road_edit.armed.is_none() {
                    s.road_edit.selected = None;
                }
                if crate::editor::lamps::panel(s, ui) || crate::editor::road_edit::panel(s, ui) {
                    return;
                }
                self.0.borrow_mut().ui(s, ui);
            }
        }
    }

    pub struct BrowserTab(pub Shared<Browser>);

    impl Panel for BrowserTab {
        fn ui(&mut self, s: &mut EditorState, ui: &mut egui::Ui) {
            self.0.borrow_mut().ui(s, ui);
        }
    }

    /// The tree's Props branch; its "frame" asks the viewport to frame the
    /// selection. Picking a prop there brings the prop tools forward.
    pub struct TreeProps;

    impl Panel for TreeProps {
        fn ui(&mut self, s: &mut EditorState, ui: &mut egui::Ui) {
            let before = s.selection.clone();
            if let Some(tree_props::Event::Frame) = tree_props::ui(s, ui) {
                menu::post(ui.ctx(), Command::FrameSelection);
            }
            if s.selection != before && !s.selection.is_empty() {
                s.mode = Mode::Props;
            }
        }
    }

    /// No modes: the tools follow the selection. Runs first over the
    /// viewport each frame: a race tool stays armed only while the race's
    /// side has the selection (a prop picked anywhere disarms it).
    pub struct Follow(pub Shared<Races>);

    impl Overlay for Follow {
        fn overlay(
            &mut self,
            s: &mut EditorState,
            _: &egui::Context,
            painter: &egui::Painter,
            rect: egui::Rect,
        ) -> bool {
            let mut r = self.0.borrow_mut();
            match s.focus {
                // World: the props' side only.
                Focus::World => s.mode = Mode::Props,
                // Races: the race's side only, the props layer dimmed under the route.
                Focus::Races => {
                    if s.mode == Mode::Props {
                        s.mode = Mode::Races;
                        s.selection.clear();
                    }
                    painter.rect_filled(
                        rect,
                        0.0,
                        crate::editor::theme::rgb(crate::editor::theme::tokens().page).gamma_multiply(0.5),
                    );
                }
                Focus::Both => {}
            }
            if s.mode == Mode::Props && r.tool != crate::editor::races::Tool::Select {
                r.tool = crate::editor::races::Tool::Select;
            }
            false
        }
    }

    /// Props mode in the viewport: the handles, a tile dropped from the
    /// browser, the Props keys (not while the camera flies) and the Edit
    /// menu's prop commands.
    pub struct PropsOverlay {
        pub props: Shared<Props>,
        pub browser: Shared<Browser>,
    }

    impl Overlay for PropsOverlay {
        fn overlay(
            &mut self,
            s: &mut EditorState,
            ctx: &egui::Context,
            painter: &egui::Painter,
            rect: egui::Rect,
        ) -> bool {
            let mut taken = self.browser.borrow_mut().drop_target(s, ctx, painter, rect);
            if s.mode != Mode::Props {
                return taken;
            }
            let mut p = self.props.borrow_mut();
            taken |= p.handles(s, ctx, painter, rect);
            let cursor = ctx
                .input(|i| i.pointer.hover_pos())
                .filter(|at| rect.contains(*at))
                .and_then(|at| props::ground_under(s, rect, at));
            if !flying(ctx) {
                p.keys(s, ctx, cursor);
            }
            if menu::take(ctx, Command::Delete) {
                props::delete_selection(s);
            }
            if menu::take(ctx, Command::Duplicate) {
                props::duplicate_selection(s, cursor);
            }
            if menu::take(ctx, Command::DropToGround) {
                props::drop_selection(s);
            }
            if menu::take(ctx, Command::RevertLook) {
                props::revert_look_selection(s);
            }
            if menu::take(ctx, Command::Rotate90) {
                props::rotate_selection(s, 90.0);
            }
            if menu::take(ctx, Command::FaceCamera) {
                props::face_camera_selection(s);
            }
            if menu::take(ctx, Command::BuildCollision) {
                props::build_collision_selection(s);
            }
            if menu::take(ctx, Command::SelectStreet) {
                crate::editor::street::select_street(s);
            }
            p.context_menu(s, ctx, rect);
            if menu::take(ctx, Command::SelectAllOfSolid)
                && let Some(solid) =
                    s.selection.first().and_then(|&i| s.session.world.plain_solid(i))
            {
                let hidden = ob_assets::world::HIDDEN_FLAG;
                s.selection = (0..s.session.world.placements.len())
                    .filter(|&i| {
                        s.session.world.plain_solid(i) == Some(solid)
                            && s.session.world.placements[i].flags & hidden == 0
                    })
                    .collect();
                s.status =
                    format!("Selected {} of {}", s.selection.len(), props::name(&s.session.world, s.selection[0]));
            }
            taken
        }
    }

    /// The tree's Races branch.
    pub struct TreeRaces(pub Shared<Races>);

    impl Panel for TreeRaces {
        fn ui(&mut self, s: &mut EditorState, ui: &mut egui::Ui) {
            tree_races::tree(&mut self.0.borrow_mut(), s, ui);
        }
    }

    /// The race and its selected point (while the race's side has the
    /// selection).
    pub struct RacesPanel(pub Shared<Races>);

    impl Panel for RacesPanel {
        fn ui(&mut self, s: &mut EditorState, ui: &mut egui::Ui) {
            if s.mode == Mode::Races {
                self.0.borrow_mut().properties(s, ui);
            }
        }
    }

    /// The Validation tab: the races' checks with Show and their fixes.
    pub struct RacesValidation(pub Shared<Races>);

    impl Panel for RacesValidation {
        fn ui(&mut self, s: &mut EditorState, ui: &mut egui::Ui) {
            self.0.borrow_mut().validation(s, ui);
        }
    }

    /// The Race tab: the selected race as one strip.
    pub struct RaceStripTab(pub Shared<Races>);

    impl Panel for RaceStripTab {
        fn ui(&mut self, s: &mut EditorState, ui: &mut egui::Ui) {
            self.0.borrow_mut().strip(s, ui);
        }
    }

    /// Race ▸ New race, every frame.
    pub struct RacesHook(pub Shared<Races>);

    impl Panel for RacesHook {
        fn ui(&mut self, s: &mut EditorState, ui: &mut egui::Ui) {
            if menu::take(ui.ctx(), Command::NewRace) {
                self.0.borrow_mut().new_race(s);
            }
        }
    }

    /// The races over the viewport in every view (the current race bright
    /// with its grid, lines and checkpoints, the others' routes dim), and
    /// in each of them (3D, Top, Map) the left button for them:
    /// - a race tool armed: a click picks a point of the selected race or
    ///   uses the tool on the ground under the mouse; a drag moves the
    ///   picked point (one undo step on release). In Top and Map the
    ///   ground is the x/y under the mouse at the road's height there
    ///   ([`race_ground`]), never a ray from the camera far above;
    /// - otherwise (Select, Move, Rotate): a click on a race point (of any
    ///   race) selects it and may drag it; a click anywhere else is the
    ///   props' (the viewport picks), so it never adds.
    ///
    /// Del, the race keys while the race's side has the selection. The
    /// hint for the tool is the shell's hint line.
    pub struct RacesOverlay {
        pub races: Shared<Races>,
        pub dragging: bool,
    }

    /// The ground under screen point `at` for the race tools: in
    /// Top the world x/y under it at the road's height there (the highest
    /// floor, as a snapped point gets it); in 3D where the mouse ray meets
    /// the ground.
    pub fn race_ground(s: &EditorState, ctx: &egui::Context, rect: egui::Rect, at: egui::Pos2) -> Option<glam::Vec3> {
        let xy = match crate::editor::viewport::top_view(ctx) {
            Some((top, shown)) => top.to_world(shown, at),
            None => return props::ground_under(s, rect, at),
        };
        Some(xy.extend(crate::editor::validate::ground(s, xy)))
    }

    impl Overlay for RacesOverlay {
        fn overlay(
            &mut self,
            s: &mut EditorState,
            ctx: &egui::Context,
            painter: &egui::Painter,
            rect: egui::Rect,
        ) -> bool {
            // World: the race layers are hidden.
            if s.focus == Focus::World {
                return false;
            }
            let mut r = self.races.borrow_mut();
            r.update(s);
            r.paint_overlay(s, painter, rect, crate::editor::viewport::top_view(ctx).is_some());
            if s.mode == Mode::Races {
                if !flying(ctx) {
                    r.keys(s, ctx);
                }
                if menu::take(ctx, Command::Delete) {
                    r.delete_selected(s);
                }
            }
            let (pointer, pressed, down, mods) = ctx
                .input(|i| (i.pointer.hover_pos(), i.pointer.primary_pressed(), i.pointer.primary_down(), i.modifiers));
            let over = pointer.filter(|p| {
                rect.contains(*p) && ctx.layer_id_at(*p).is_none_or(|l| l.order == egui::Order::Background)
            });
            if self.dragging {
                if down {
                    if let Some(at) = pointer.and_then(|p| race_ground(s, ctx, rect, p)) {
                        r.drag(s, at);
                    }
                    return true;
                }
                r.release(s);
                self.dragging = false;
                return true;
            }
            if !pressed || flying(ctx) || super::pointer_taken(ctx) {
                return false;
            }
            let Some(at) = over.and_then(|p| race_ground(s, ctx, rect, p)) else { return false };
            let radius = crate::editor::races::pick_radius(crate::editor::viewport::top_view(ctx));
            r.pick_m = Some(radius);
            let armed = s.mode == Mode::Races && r.tool != crate::editor::races::Tool::Select;
            if armed {
                r.click(s, at, mods.shift);
                self.dragging = r.is_dragging();
                return true;
            }
            // Select / Move / Rotate: a race point under the mouse, the
            // selected race's first.
            let order = s.race.into_iter().chain((0..s.session.map.races.len()).filter(|k| Some(*k) != s.race));
            let hit = order
                .filter_map(|k| {
                    s.session
                        .map
                        .races
                        .get(k)
                        .and_then(|race| crate::editor::races::pick(race, at.truncate(), radius))
                        .map(|p| (k, p))
                })
                .next();
            match hit {
                Some((k, _)) => {
                    (s.race, s.mode) = (Some(k), Mode::Races);
                    r.click(s, at, false);
                    self.dragging = r.is_dragging();
                    true
                }
                None => {
                    // The props' click: the viewport picks.
                    if s.mode == Mode::Races {
                        s.point = None;
                        s.mode = Mode::Props;
                    }
                    false
                }
            }
        }
    }
}

// --- the app ------------------------------------------------------------------

/// A dialog over the window.
#[derive(Clone, Debug)]
pub enum Dialog {
    NewMod {
        folder: String,
        name: String,
        region: String,
    },
    OpenMod {
        list: Vec<String>,
        pick: Option<String>,
    },
    Details {
        name: String,
        author: String,
        description: String,
    },
    /// `derived`: the mod's textures made from the original game's pixels
    /// (the warning shows first, and the yes is "Export anyway").
    Export {
        path: String,
        derived: usize,
    },
    /// Export as a mod pack file (`derived` as in [`Dialog::Export`]).
    ExportPack {
        path: String,
        derived: usize,
    },
    Import {
        path: String,
    },
    /// Unsaved steps found on opening: the history's (`old` None), or an
    /// older editor's autosave newer than the saved mod.
    Restore {
        age: Duration,
        old: Option<MapMod>,
    },
    /// Unsaved changes before `then`.
    Unsaved {
        then: Then,
    },
    Message {
        title: String,
        text: String,
    },
    Controls,
    /// Help ▸ How to test your race.
    HowToTest,
    /// View ▸ Go to…: `error` is what the last try said.
    GoTo {
        query: String,
        error: String,
    },
    /// View ▸ Views ▸ Save view…
    SaveView {
        name: String,
    },
    /// Before sharing while a test run leaves `n` props out; Share goes on to the export (`pack`: the pack).
    LeftOut {
        n: usize,
        pack: bool,
    },
    /// Race ▸ Test car and clock…: `car` empty is the game's own, `clock` empty the load's own.
    TestFocus {
        car: String,
        clock: String,
        error: String,
    },
}

/// What waits on the unsaved-changes question.
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    Quit,
    Open(String),
    New,
    OpenList,
}

/// Opens a region's world (the window and tests pass their own).
pub type Loader = Box<dyn FnMut(&Path, &str) -> Result<World>>;

pub struct App {
    pub ctx: egui::Context,
    pub state: Option<EditorState>,
    pub panels: Panels,
    pub root: PathBuf,
    pub maps: PathBuf,
    pub loader: Loader,
    pub dialog: Option<Dialog>,
    /// The bottom tab shown (its key).
    pub tab: &'static str,
    /// Every status message, oldest first (the Log tab).
    pub log: Vec<String>,
    last_status: String,
    /// When the open mod's history last looked for work.
    last_tick: Instant,
    /// Why the last save at a quiet point failed (status bar).
    pub save_note: String,
    /// The open mod's texture list (`looks.toml`) as its pack data (`textures/`) was last written from.
    looks_written: Option<String>,
    models_written: Option<String>,
    /// The models list's text that did not follow into the folders: told once, tried again when the text changes.
    models_failed: Failed,
    /// The open mod's texture files, watched for another program's writes.
    pack_watch: ob_studio::looks::work::PackWatch,
    /// The window should close.
    pub quit: bool,
    /// Last frame's time on the CPU (status bar).
    pub frame_ms: f32,
    /// The commands posted last frame that no part took (logged; a test
    /// keeps it empty).
    pub untaken: Vec<menu::Command>,
    /// Which panels are open.
    pub layout: Layout,
    /// The view's rectangle in the last frame (points).
    pub view_rect: egui::Rect,
    /// What lies over the view this frame (the inspector's drawer in a narrow window): the overlays neither draw nor
    /// take the pointer there.
    pub covered: Option<egui::Rect>,
    /// The tree was a rail in the last frame.
    pub tree_rail: bool,
    /// A fixed clock (`--shot`): no frame time in the status bar, the
    /// view's animations at a fixed time, so two runs give the same
    /// picture.
    pub fixed_clock: bool,
    /// The toolbar item a `--shot` rests the pointer on (its name).
    pub shot_hover: Option<&'static str>,
    /// egui's texture changes (the font atlas, images) not yet uploaded:
    /// every frame's are kept until `paint` applies them, so a frame that is
    /// not painted (a lost surface, a test without a GPU) loses none.
    textures: PendingTextures,
    /// The frame's actions, run at its end ([`App::end_frame`]).
    pending: Vec<menu::Action>,
    /// When this frame started (the status bar's UI time).
    started: Instant,
}

/// Texture changes egui has handed out and the renderer has not applied yet.
/// egui asserts (debug builds) that a `TexturesDelta` is handled before it is
/// dropped; when the editor itself goes away there is no renderer left to
/// apply them to, so they are dropped on purpose then.
#[derive(Default)]
pub(crate) struct PendingTextures(pub(crate) egui::TexturesDelta);

impl Drop for PendingTextures {
    fn drop(&mut self) {
        self.0.clear();
    }
}

/// From this window width (points) up the tree opens by itself; below it
/// it is a rail until it is unfolded.
pub const WIDE: f32 = 1400.0;
/// `panel` at a size kept in `editor.toml` (clamped to `range`) for this
/// frame; egui keeps it from then on, and dragging works as before.
fn sized(panel: egui::Panel, restore: Option<f32>, range: std::ops::RangeInclusive<f32>) -> egui::Panel {
    match restore {
        Some(v) => panel.exact_size(v.clamp(*range.start(), range.end().max(*range.start()))),
        None => panel,
    }
}

/// The toolbar's height (points).
pub const TOOLBAR_H: f32 = 40.0;

/// Which panels are open.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// The tree (None: by the window's width, [`WIDE`]).
    pub tree: Option<bool>,
    pub properties: bool,
    /// The bottom tabs (folded: only their strip).
    pub bottom: bool,
    /// The hint line under the view.
    pub hint: bool,
    /// The panels' sizes as they were drawn last (kept in `editor.toml`).
    pub sizes: PanelSizes,
    /// Sizes read from `editor.toml`, each given to its panel the next
    /// time it is drawn open.
    pub restore: PanelSizes,
}

impl Default for Layout {
    fn default() -> Layout {
        Layout {
            tree: None,
            properties: true,
            bottom: true,
            hint: true,
            sizes: PanelSizes::default(),
            restore: PanelSizes::default(),
        }
    }
}

impl App {
    pub fn new(root: PathBuf, maps: PathBuf, loader: Loader) -> App {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        App::new_in(ctx, root, maps, loader)
    }

    /// An editor drawing with a host's egui context (Studio's window: one
    /// context, one GPU device).
    pub fn new_in(ctx: egui::Context, root: PathBuf, maps: PathBuf, loader: Loader) -> App {
        App {
            ctx,
            state: None,
            panels: Panels::standard(),
            root,
            maps,
            loader,
            dialog: None,
            tab: "browser",
            log: Vec::new(),
            last_status: String::new(),
            last_tick: Instant::now(),
            save_note: String::new(),
            looks_written: None,
            models_written: None,
            models_failed: Failed::default(),
            pack_watch: Default::default(),
            quit: false,
            frame_ms: 0.0,
            untaken: Vec::new(),
            layout: Layout::default(),
            view_rect: egui::Rect::NOTHING,
            covered: None,
            tree_rail: false,
            fixed_clock: false,
            shot_hover: None,
            textures: PendingTextures::default(),
            pending: Vec::new(),
            started: Instant::now(),
        }
    }

    /// The window title.
    pub fn title(&self) -> String {
        match &self.state {
            Some(s) => {
                let name =
                    if s.session.map.name.is_empty() { s.session.folder.as_str() } else { s.session.map.name.as_str() };
                format!(
                    "Overbright Map Editor (preview) — {name} · {}{}",
                    s.session.region,
                    if s.session.dirty { " ●" } else { "" }
                )
            }
            None => "Overbright Map Editor (preview)".into(),
        }
    }

    fn say(&mut self, text: impl Into<String>) {
        let text = text.into();
        log::info!("editor: {text}");
        if let Some(s) = self.state.as_mut() {
            s.status = text.clone();
        }
        self.last_status = text.clone();
        self.log.push(text);
    }

    fn fail(&mut self, title: &str, e: anyhow::Error) {
        log::warn!("editor: {title}: {e:#}");
        self.log.push(format!("{title}: {e:#}"));
        self.dialog = Some(Dialog::Message { title: title.into(), text: format!("{e:#}") });
    }

    /// Open the mod in `folder` (on `region`, else its own): the world
    /// loaded, the mod applied, its history opened (read-only when another
    /// program has the mod open), and the restore prompt when the history
    /// holds unsaved steps (or an older editor's autosave is newer).
    /// The mod open now (its folder name).
    pub fn open_folder(&self) -> Option<&str> {
        self.state.as_ref().map(|s| s.session.folder.as_str())
    }

    pub fn open(&mut self, folder: &str, region: Option<&str>) -> Result<()> {
        ensure!(valid_id(folder), "`{folder}` is not a map mod folder name (a-z, 0-9, - and _)");
        // The mod open until now keeps its view.
        self.keep_view();
        if self.state.as_ref().is_some_and(|s| s.session.folder == folder) {
            // Its lock goes before the mod is opened again.
            self.state = None;
        }
        match store::move_old_sidecars(&self.maps, folder) {
            Ok(0) => {}
            Ok(n) => log::info!("editor: {n} editor file(s) of {folder} moved into {}", store::EDITOR_DIR),
            Err(e) => log::warn!("editor: {folder}'s editor files not moved: {e:#}"),
        }
        let dir = self.maps.join(folder);
        let edir = store::editor_dir(&self.maps, folder);
        let file = dir.join(store::FILE);
        let saved = if file.exists() { Some(store::read_file(&file)?) } else { None };
        let old = pending_autosave(&self.maps, folder, saved.as_ref());
        ensure!(
            saved.is_some() || old.is_some() || edir.join(history::JOURNAL).is_file(),
            "no map mod `{folder}` in {}",
            self.maps.display()
        );
        // Every file the mod's history keeps (the map and the texture list), so a step another program sends
        // for either is written when this one saves.
        let mut h = History::open(&dir, &edir, &ob_studio::mod_docs(&dir), PROGRAM, Arc::new(history::disk::Real))
            .with_context(|| format!("opening the history of {folder}"))?;
        self.looks_written = std::fs::read_to_string(dir.join(ob_studio::looks::FILE)).ok();
        self.models_written = std::fs::read_to_string(dir.join(ob_studio::browser::model_loop::FILE)).ok();
        self.pack_watch = ob_studio::looks::work::PackWatch::new(&dir);
        let pending = h.pending().map(|p| p.at);
        let read_only = !h.writable();
        if read_only || (pending.is_some() && saved.is_none()) {
            // A read-only view shows the writer's steps; with the file
            // gone only the unsaved steps are left: take them as they are.
            h.restore();
        }
        let map = saved.clone().unwrap_or_default();
        let view = ModView::read(&self.maps, folder);
        let region = mod_region(region, &view, &map);
        let world = (self.loader)(&self.root, &region).with_context(|| format!("loading region {region}"))?;
        let camera = match view.camera {
            Some((p, yaw, pitch)) => Camera::new(p, yaw, pitch),
            None => start_camera(&world, &map),
        };
        self.layout.restore = view.panels;
        let mut s = EditorState::new(self.root.clone(), &region, self.maps.clone(), folder, map, world, camera);
        s.session.keep_in(h);
        s.views = view.views.clone();
        s.test_target = view.test.clone();
        s.run_focus = view.focus.clone();
        s.status = format!("Opened {folder}");
        self.state = Some(s);
        self.last_tick = Instant::now();
        self.save_note.clear();
        note_recent(&self.maps, folder);
        self.say(format!("Opened {folder} on {region}"));
        if read_only {
            return Ok(());
        }
        if let Some(at) = pending.filter(|_| saved.is_some()) {
            let age = Duration::from_millis(history::now_ms().saturating_sub(at));
            self.dialog = Some(Dialog::Restore { age, old: None });
        } else if let Some((m, at)) = old {
            if saved.is_none() && pending.is_none() {
                // Only the autosave is left: take it as it is.
                self.restore_old(m);
            } else if pending.is_none() {
                self.dialog = Some(Dialog::Restore {
                    age: SystemTime::now().duration_since(at).unwrap_or_default(),
                    old: Some(m),
                });
            }
        }
        Ok(())
    }

    /// Make a new mod `folder` (named `name`) on `region` and open it (Studio's New mod and the command line's
    /// `pack create` make it the same way, `ob_studio::create`).
    pub fn new_mod(&mut self, folder: &str, name: &str, region: &str) -> Result<()> {
        ob_studio::create::create(&self.maps, folder, name, region)?;
        let region = region.trim().to_ascii_uppercase();
        ModView { region: Some(region.clone()), camera: None, panels: self.layout.sizes, ..Default::default() }
            .write(&self.maps, folder)?;
        self.open(folder, Some(&region))
    }

    /// Save the open mod now (Ctrl+S): its file through a temporary file
    /// and a rename, and the history notes it.
    pub fn save(&mut self) -> Result<()> {
        let Some(s) = self.state.as_mut() else { return Ok(()) };
        match s.session.history.as_mut() {
            Some(h) => h.save()?,
            None => {
                save_mod(&s.maps, &s.session.folder, &s.session.map)?;
            }
        }
        s.session.dirty = false;
        self.keep_view();
        self.save_note.clear();
        self.follow_looks();
        let Some(s) = self.state.as_ref() else { return Ok(()) };
        let f = s.session.folder.clone();
        self.say(format!("Saved {f}"));
        Ok(())
    }

    /// Write the open mod's view (region, camera, panel sizes) to its
    /// `editor.toml` (on save and when the window closes).
    pub fn keep_view(&mut self) {
        let Some(s) = self.state.as_ref() else { return };
        let c = self.panels.viewport.kept_camera(s);
        let mut panels = self.layout.sizes;
        // A panel not drawn open since the mod was opened keeps its size.
        let r = self.layout.restore;
        panels.tree = r.tree.or(panels.tree);
        panels.properties = r.properties.or(panels.properties);
        panels.bottom = r.bottom.or(panels.bottom);
        let view = ModView {
            region: Some(s.session.region.clone()),
            camera: Some((c.position, c.yaw, c.pitch)),
            panels,
            views: s.views.clone(),
            test: s.test_target.clone(),
            focus: s.run_focus.clone(),
        };
        if let Err(e) = view.write(&s.maps, &s.session.folder) {
            log::warn!("editor: {EDITOR_TOML} not written: {e:#}");
        }
    }

    /// Keep the test target and its car and clock with the mod's view when they changed (so F5 still tests the same
    /// thing after the window is closed).
    pub fn keep_target(&mut self) {
        if self.state.as_mut().is_some_and(|s| std::mem::take(&mut s.target_dirty)) {
            self.keep_view();
        }
    }

    /// Run the hooks (a running test is polled, a posted test command taken) without the editor's view being drawn:
    /// Studio does this in its other workspaces, so F5 and a test game's end work from anywhere.
    pub fn run_hooks(&mut self, ui: &mut egui::Ui) {
        let Some(s) = self.state.as_mut() else { return };
        for h in self.panels.hooks.iter_mut() {
            h.ui(s, ui);
        }
        self.untaken = menu::clear_commands(ui.ctx());
        self.keep_target();
    }

    /// Save the current camera and layers as the view `name` (View ▸ Views ▸ Save view…), kept in
    /// `editor.toml` with the mod (never in the mod itself).
    pub fn save_view(&mut self, name: &str) {
        let Some(s) = self.state.as_mut() else { return };
        let c = self.panels.viewport.kept_camera(s);
        if super::views::save_view(s, name, &c) {
            s.status = format!("Saved view {}", name.trim());
            self.keep_view();
        }
    }

    /// Take an older editor's autosave as one undoable step; the file is
    /// not offered again.
    pub fn restore_old(&mut self, m: MapMod) {
        if let Some(s) = self.state.as_mut() {
            s.session.map = m;
            undo::apply_map(s);
            super::commit(s, "Restore unsaved changes");
            if s.session.note.is_none() {
                remove_autosave(&s.maps, &s.session.folder);
            }
        }
        self.say("Restored unsaved changes");
    }

    /// Keep the unsaved steps the history found on opening.
    pub fn restore_pending(&mut self) {
        if let Some(s) = self.state.as_mut()
            && let Some(h) = s.session.history.as_mut()
        {
            h.restore();
            s.session.sync();
            undo::follow(s);
        }
        self.say("Restored unsaved changes");
    }

    /// Go back to the mod's file: the unsaved steps found on opening are
    /// taken back as one step (Undo brings them back); an older editor's
    /// autosave is removed.
    pub fn discard_pending(&mut self, old: bool) {
        let Some(s) = self.state.as_mut() else { return };
        if old {
            remove_autosave(&s.maps, &s.session.folder);
        } else if let Some(h) = s.session.history.as_mut()
            && let Err(e) = h.discard()
        {
            let e = anyhow::Error::from(e);
            self.fail("Could not discard the unsaved changes", e);
            return;
        } else {
            s.session.sync();
            undo::follow(s);
        }
        self.say("Discarded the unsaved changes");
    }

    /// Do what the open mod's history has due: save at a quiet point, take
    /// in another program's changes and requests (they become steps the
    /// view follows). True when the view changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        self.last_tick = now;
        let Some(s) = self.state.as_mut() else { return false };
        let Some(h) = s.session.history.as_mut() else { return false };
        let t = match h.tick(now) {
            Ok(t) => t,
            Err(e) => {
                let note = format!("Not saved: {e}");
                if note != self.save_note {
                    log::warn!("editor: {note}");
                    self.save_note = note;
                    return true;
                }
                return false;
            }
        };
        let mut changed = std::mem::take(&mut self.save_note).len() > 0 || t.saved;
        s.session.dirty = h.writable() && h.unsaved();
        if t.saved || !t.outside.is_empty() {
            self.follow_looks();
        }
        // Texture files another program wrote (while the pack data follows the list): one step each.
        let mut outside: Vec<String> = t.outside.iter().filter_map(|q| self.outside_label(*q)).collect();
        if let Some(s) = self.state.as_mut()
            && let Some(h) = s.session.history.as_mut()
            && h.doc(ob_studio::looks::FILE) == self.looks_written.as_deref()
        {
            let dir = s.maps.join(&s.session.folder);
            let edir = h.editor_dir().to_path_buf();
            match self.pack_watch.take(h, &dir, &edir) {
                Ok(l) => outside.extend(l),
                Err(e) => log::warn!("editor: texture files not taken in: {e}"),
            }
        }
        let Some(s) = self.state.as_mut() else { return changed };
        if !outside.is_empty() || !t.answered.is_empty() || t.reloaded {
            if s.session.sync() {
                undo::follow(s);
                s.status = "Changed by another program".into();
            }
            if let Some(l) = outside.last() {
                s.status = l.clone();
            }
            changed = true;
        }
        changed
    }

    /// The label of the history step `seq`.
    fn outside_label(&self, seq: u64) -> Option<String> {
        let h = self.state.as_ref()?.session.history.as_ref()?;
        h.steps().iter().find(|s| s.seq == seq).map(|s| s.label.clone())
    }

    /// After the mod's files were written: its pack data (`textures/`) follows the texture list when a step
    /// changed it (a `looks import` sent through the inbox, undo of a paint), as `looks import` does when it
    /// writes the mod itself.
    fn follow_looks(&mut self) {
        let Some(s) = self.state.as_ref() else { return };
        let Some(h) = s.session.history.as_ref() else { return };
        let dir = s.maps.join(&s.session.folder);
        let now = h.doc(ob_studio::looks::FILE).map(str::to_string);
        let models = h.doc(ob_studio::browser::model_loop::FILE).map(str::to_string);
        if self.models_failed.is_new(models.as_deref()) {
            match ob_studio::browser::model_loop::follow(&dir, h.editor_dir(), self.models_written.as_deref(), models.as_deref()) {
                Ok(_) => {
                    self.models_failed = Failed::default();
                    self.models_written = models;
                }
                Err(e) => {
                    let note = format!("Models not written: {e}");
                    log::warn!("editor: {note}");
                    self.save_note = note;
                    self.models_failed.remember(models.as_deref());
                }
            }
        }
        match ob_studio::looks::work::follow(&dir, h.editor_dir(), self.looks_written.as_deref(), now.as_deref()) {
            Ok(_) => self.looks_written = now,
            Err(e) => {
                let note = format!("Textures not written: {e}");
                log::warn!("editor: {note}");
                self.save_note = note;
            }
        }
    }

    /// When [`App::tick`] next has work (for the window's wait).
    pub fn next_tick(&self) -> Instant {
        self.last_tick + TICK_EVERY
    }

    /// The open mod is read-only (another program has it open): who.
    pub fn read_only(&self) -> Option<String> {
        let h = self.state.as_ref()?.session.history.as_ref()?;
        let by = h.read_only_by()?;
        Some(match by {
            Some(o) => format!("Read-only: {} (process {}) has this mod open.", o.program, o.pid),
            None => "Read-only: another program has this mod open.".to_string(),
        })
    }

    /// Try again to open the mod for writing (the read-only banner's
    /// button).
    pub fn retry_write(&mut self) {
        let Some(s) = self.state.as_mut() else { return };
        let Some(h) = s.session.history.as_mut() else { return };
        match h.retry_write(PROGRAM) {
            Ok(true) => {
                s.session.sync();
                undo::follow(s);
                self.say("The mod is open for writing");
            }
            Ok(false) => self.say("Still open in another program"),
            Err(e) => self.fail("Could not open the mod for writing", e.into()),
        }
    }

    /// Unsaved steps written before the mod is left: false when the save
    /// failed (the steps stay in the history; the next opening offers
    /// them).
    fn flush(&mut self) -> bool {
        if !self.state.as_ref().is_some_and(|s| s.session.dirty) {
            return true;
        }
        match self.save() {
            Ok(()) => true,
            Err(e) => {
                log::warn!("editor: saving before leaving the mod: {e:#}");
                false
            }
        }
    }

    /// The Export (zip) or Export pack dialog for the open mod. What is shared is always the whole mod: the
    /// left-out set of a running test never reaches the export.
    pub fn open_export(&mut self, pack: bool) {
        let Some(s) = &self.state else { return };
        let derived = ob_map::tools::map::share::derived(&self.maps.join(&s.session.folder)).len();
        if pack {
            // The exports folder, the pack's own file name (`<id>-1.0.0.obpk`).
            let path = ob_core::platform::dirs::exports().join(ob_studio::share::pack_file_name(
                &s.session.folder,
                &ob_studio::share::PackOpts::default(),
            ));
            self.dialog = Some(Dialog::ExportPack { path: path.display().to_string(), derived });
        } else {
            // Overbright's exports folder (made by the export), never the home folder itself.
            let path = ob_map::tools::map::share::default_zip(&ob_core::platform::dirs::exports(), &s.session.folder);
            self.dialog = Some(Dialog::Export { path: path.display().to_string(), derived });
        }
    }

    /// The window was asked to close: true when it may.
    pub fn close_requested(&mut self) -> bool {
        if !self.flush() {
            self.dialog = Some(Dialog::Unsaved { then: Then::Quit });
            false
        } else {
            self.keep_view();
            self.quit = true;
            true
        }
    }

    fn after_unsaved(&mut self, then: Then) {
        match then {
            Then::Quit => {
                self.keep_view();
                self.quit = true;
            }
            Then::Open(f) => {
                if let Err(e) = self.open(&f, None) {
                    self.fail("Could not open the mod", e);
                }
            }
            Then::New => self.dialog = Some(new_dialog()),
            Then::OpenList => self.dialog = Some(Dialog::OpenMod { list: store::list(&self.maps), pick: None }),
        }
    }

    /// Save the unsaved steps first (ask when that fails), then do `then`.
    fn guarded(&mut self, then: Then) {
        if !self.flush() {
            self.dialog = Some(Dialog::Unsaved { then });
        } else {
            self.after_unsaved(then);
        }
    }

    /// Run a menu / toolbar / key action.
    pub fn act(&mut self, a: menu::Action) {
        use menu::Action as A;
        match a {
            A::NewMod => self.guarded(Then::New),
            A::OpenMod => self.guarded(Then::OpenList),
            A::OpenRecent(f) => self.guarded(Then::Open(f)),
            A::Save => {
                if let Err(e) = self.save() {
                    self.fail("Could not save", e);
                }
            }
            A::Details => {
                if let Some(s) = &self.state {
                    self.dialog = Some(Dialog::Details {
                        name: s.session.map.name.clone(),
                        author: s.session.map.author.clone(),
                        description: s.session.map.description.clone(),
                    });
                }
            }
            A::Export | A::ExportPack => {
                let pack = matches!(a, A::ExportPack);
                match self.state.as_ref().map(|s| s.left_out.len()) {
                    Some(n) if n > 0 => self.dialog = Some(Dialog::LeftOut { n, pack }),
                    _ => self.open_export(pack),
                }
            }
            A::Import => self.dialog = Some(Dialog::Import { path: String::new() }),
            A::Quit => {
                self.close_requested();
            }
            A::Undo => {
                if let Some(s) = self.state.as_mut()
                    && undo::undo(s)
                {
                    let t = s.status.clone();
                    self.say(t);
                }
            }
            A::Redo => {
                if let Some(s) = self.state.as_mut()
                    && undo::redo(s)
                {
                    let t = s.status.clone();
                    self.say(t);
                }
            }
            A::Tool(t) => {
                if let Some(s) = self.state.as_mut() {
                    let p = &self.panels;
                    menu::set_tool(s, &mut p.props.borrow_mut(), &mut p.races.borrow_mut(), t);
                }
            }
            A::Hint(on) => self.layout.hint = on,
            A::Snap(m) => {
                if let Some(s) = self.state.as_mut() {
                    s.snap_mode = m;
                    s.status = format!("{}: {}", crate::studio::words::t(crate::studio::words::SNAP), m.label());
                }
            }
            A::Collision(c) => {
                if let Some(s) = self.state.as_mut() {
                    s.collision = c;
                }
            }
            A::CollisionColour(c) => {
                if let Some(s) = self.state.as_mut() {
                    s.collision_colour = c;
                }
            }
            A::CollisionKind(c) => {
                if let Some(s) = self.state.as_mut() {
                    s.collision_look.toggle(c);
                }
            }
            A::CollisionEveryKind => {
                if let Some(s) = self.state.as_mut() {
                    s.collision_look.show_every_kind();
                }
            }
            A::CollisionOpacity(p) => {
                if let Some(s) = self.state.as_mut() {
                    s.collision_look.set_opacity(p);
                }
            }
            A::CollisionWireframe => {
                if let Some(s) = self.state.as_mut() {
                    s.collision_look.wireframe = !s.collision_look.wireframe;
                }
            }
            A::CollisionFullHeight => {
                if let Some(s) = self.state.as_mut() {
                    s.collision_look.full_height = !s.collision_look.full_height;
                }
            }
            A::Places => {
                if let Some(s) = self.state.as_mut() {
                    s.places.on = !s.places.on;
                }
            }
            A::Districts => {
                if let Some(s) = self.state.as_mut() {
                    s.districts.on = !s.districts.on;
                }
            }
            A::EditRoads => {
                if let Some(s) = self.state.as_mut() {
                    s.road_edit.on = !s.road_edit.on;
                    if !s.road_edit.on {
                        s.road_edit.armed = None;
                    }
                }
            }
            A::AddRoad => {
                if let Some(s) = self.state.as_mut() {
                    super::road_edit::arm_road(s);
                }
            }
            A::RaceBarriers => {
                if let Some(s) = self.state.as_mut() {
                    s.race_barriers = !s.race_barriers;
                }
            }
            A::Goal(g) => {
                if let Some(s) = self.state.as_mut() {
                    s.goal = Some(g);
                }
            }
            A::GoTo => self.dialog = Some(Dialog::GoTo { query: String::new(), error: String::new() }),
            A::TestFocus => {
                if let Some(s) = self.state.as_ref() {
                    let f = &s.run_focus;
                    self.dialog = Some(Dialog::TestFocus {
                        car: f.car.clone().unwrap_or_default(),
                        clock: f.clock.map(|c| c.to_string()).unwrap_or_default(),
                        error: String::new(),
                    });
                }
            }
            A::HideSelected => {
                if let Some(s) = self.state.as_mut() {
                    super::views::hide_selected(s);
                }
            }
            A::IsolateSelected => {
                if let Some(s) = self.state.as_mut() {
                    super::views::isolate_selected(s);
                }
            }
            A::ShowAll => {
                if let Some(s) = self.state.as_mut() {
                    super::views::show_all(s);
                }
            }
            A::ModOnly => {
                if let Some(s) = self.state.as_mut() {
                    let on = !s.filter.mod_only;
                    s.filter.set_mod_only(on);
                    s.status = if on { "Showing this mod's changes only".into() } else { "Showing every prop".into() };
                }
            }
            A::SaveView => self.dialog = Some(Dialog::SaveView { name: String::new() }),
            A::RecallView(i) => {
                if let Some(s) = self.state.as_mut()
                    && let Some(v) = s.views.get(i).cloned()
                {
                    v.recall(s);
                }
            }
            A::DeleteView(i) => {
                if let Some(s) = self.state.as_mut()
                    && i < s.views.len()
                {
                    let v = s.views.remove(i);
                    s.status = format!("Deleted view {}", v.name);
                    self.keep_view();
                }
            }
            A::Draw(d) => {
                if let Some(s) = self.state.as_mut() {
                    // What is drawn shows in the collision layer.
                    if s.collision == super::collision::Show::Off {
                        s.collision = super::collision::Show::Invisible;
                    }
                    s.selection.clear();
                    s.wall = None;
                    s.road_edit.armed = None;
                    s.draw = Some(d);
                }
            }
            A::Roads => {
                if let Some(s) = self.state.as_mut() {
                    s.roads = !s.roads;
                }
            }
            A::ShowNearestRoad => {
                if let Some(s) = self.state.as_mut() {
                    super::roads::show_nearest(s);
                }
            }
            A::Tab(t) => self.tab = t,
            A::Controls => self.dialog = Some(Dialog::Controls),
            A::HowToTest => self.dialog = Some(Dialog::HowToTest),
        }
    }

    /// Lay out one frame: menu bar, toolbar, status bar; the tree (or its
    /// rail) at the left, the properties at the right, the bottom tabs and
    /// the hint line under the view, the view in the middle.
    /// The whole window as the map editor draws it on its own: the menu bar,
    /// the toolbar, the status bar, the tree, the properties, the bottom
    /// tabs, the hint line and the view, each as an egui panel. Studio lays
    /// out the same parts itself (its World and Races workspaces): both call
    /// [`App::begin_frame`], the parts, then [`App::end_frame`].
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let width = ui.max_rect().width();
        self.begin_frame(ui.ctx());
        egui::Panel::top("menu").show(ui, |ui| self.menu_bar_ui(ui));
        if self.state.is_some() {
            egui::Panel::top("toolbar").exact_size(TOOLBAR_H).show(ui, |ui| self.toolbar_ui(ui));
        }
        egui::Panel::bottom("status").exact_size(26.0).show(ui, |ui| menu::status(self, ui));
        // While Test race or Drive here has the game window open.
        if self.state.is_some()
            && let Some(words) = super::testplay::strip(ui.ctx())
        {
            // The hint line's look, over the view.
            egui::Panel::top("game-window")
                .exact_size(26.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(strip_frame())
                .show(ui, |ui| game_strip(ui, &words));
        }
        // Another program has the mod open: the hint line's look over the
        // view, with who and a way to try again.
        if let Some(text) = self.read_only() {
            let mut retry = false;
            egui::Panel::top("read-only")
                .exact_size(26.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(strip_frame())
                .show(ui, |ui| retry = read_only_strip(ui, &text));
            if retry {
                self.retry_write();
            }
        }
        if self.state.is_some() {
            let wide = width >= WIDE;
            self.tree_rail = !self.layout.tree.unwrap_or(wide);
            if !self.tree_rail {
                let range = 180.0..=(width * 0.4).max(200.0);
                let panel = egui::Panel::left("tree")
                    .resizable(true)
                    .default_size(if wide { 270.0 } else { 230.0 })
                    .size_range(range.clone());
                let restore = self.layout.restore.tree.take();
                let mut fold = false;
                let r = sized(panel, restore, range).show(ui, |ui| fold = self.tree_ui(ui, true));
                if fold {
                    self.layout.tree = Some(false);
                }
                self.layout.sizes.tree = Some(r.response.rect.width());
            } else {
                let labels = super::tree::rail_labels(self.state.as_ref());
                let mut open = false;
                egui::Panel::left("tree-rail").exact_size(super::tree::RAIL).resizable(false).show(ui, |ui| {
                    ui.vertical_centered(|ui| open = super::tree::rail(ui, &labels, super::tree::Fold::Right));
                });
                if open {
                    self.layout.tree = Some(true);
                }
            }
            let title = "Properties";
            if self.layout.properties {
                let range = 200.0..=(width * 0.4).max(220.0);
                let panel = egui::Panel::right("properties")
                    .resizable(true)
                    .default_size(if wide { 320.0 } else { 300.0 })
                    .size_range(range.clone());
                let restore = self.layout.restore.properties.take();
                let mut fold = false;
                let r = sized(panel, restore, range).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    fold = super::tree::header(ui, title, super::tree::Fold::Right);
                    self.properties_ui(ui);
                });
                if fold {
                    self.layout.properties = false;
                }
                self.layout.sizes.properties = Some(r.response.rect.width());
            } else {
                let mut open = false;
                egui::Panel::right("properties-rail").exact_size(super::tree::RAIL).resizable(false).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        open = super::tree::rail(ui, &[title.to_string()], super::tree::Fold::Left)
                    });
                });
                if open {
                    self.layout.properties = true;
                }
            }
            self.take_tab_request(ui.ctx());
            if self.layout.bottom {
                // Simulate shows its results table with the events under
                // it: the panel is at least tall enough for a grid of
                // racers.
                let min = self.tab_min_height();
                let panel = egui::Panel::bottom("tabs").resizable(true).default_size(190.0).min_size(min);
                let max = (ui.available_height() - 120.0).max(min);
                let restore = self.layout.restore.bottom.take();
                let mut fold = false;
                let r = sized(panel, restore, min..=max).show(ui, |ui| {
                    fold = self.tab_strip(ui, true);
                    ui.separator();
                    self.tab_ui(ui);
                });
                if fold {
                    self.layout.bottom = false;
                }
                self.layout.sizes.bottom = Some(r.response.rect.height());
            } else {
                let mut open = false;
                egui::Panel::bottom("tabs-folded")
                    .exact_size(34.0)
                    .resizable(false)
                    .show(ui, |ui| open = self.tab_strip(ui, false));
                if open {
                    self.layout.bottom = true;
                }
            }
            if self.layout.hint {
                egui::Panel::bottom("hint")
                    .exact_size(26.0)
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(strip_frame())
                    .show(ui, |ui| self.hint_ui(ui));
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(theme::rgb(theme::tokens().page)))
                .show(ui, |ui| self.view_ui(ui));
        } else {
            let mut actions = Vec::new();
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(theme::rgb(theme::tokens().page)).inner_margin(40.0))
                .show(ui, |ui| self.welcome(ui, &mut actions));
            self.pending.extend(actions);
        }
        self.end_frame(ui.ctx());
    }

    // --- the parts, for whichever window hosts them ---

    /// Start a frame: the editor's own keys read (its tools, undo, test).
    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        self.started = Instant::now();
        // A world animation playing (Browser, Animations): stepped here, Esc puts it back.
        if let Some(st) = self.state.as_mut()
            && super::anim_play::playing(st)
        {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                super::anim_play::stop(st);
            } else {
                super::anim_play::step(st, ctx.input(|i| i.stable_dt).clamp(0.0, 0.1));
                ctx.request_repaint();
            }
        }
        let mut actions = std::mem::take(&mut self.pending);
        menu::shortcuts(self, ctx, &mut actions);
        if super::modes::take_help_request(ctx) {
            actions.push(menu::Action::HowToTest);
        }
        self.pending = actions;
    }

    /// End a frame: the status message logged, the dialogs drawn, the
    /// frame's actions run.
    pub fn end_frame(&mut self, ctx: &egui::Context) {
        self.keep_target();
        if let Some(s) = self.state.as_ref()
            && s.status != self.last_status
        {
            let t = s.status.clone();
            self.say(t);
        }
        self.dialogs(ctx);
        for a in std::mem::take(&mut self.pending) {
            self.act(a);
        }
        self.untaken = menu::clear_commands(ctx);
        self.frame_ms = self.started.elapsed().as_secs_f32() * 1000.0;
    }

    /// Run `a` at the end of this frame (a host's menu or key).
    pub fn post_action(&mut self, a: menu::Action) {
        self.pending.push(a);
    }

    /// The editor's own menu bar (File, Edit, View, Race, Help).
    pub fn menu_bar_ui(&mut self, ui: &mut egui::Ui) {
        let mut actions = std::mem::take(&mut self.pending);
        menu::bar(self, ui, &mut actions);
        self.pending = actions;
    }

    /// One of the editor's menus' items (`f`: [`menu::edit_items`] …) into
    /// a host's menu.
    pub fn menu_items(&mut self, ui: &mut egui::Ui, f: impl FnOnce(&App, &mut egui::Ui, &mut Vec<menu::Action>)) {
        let mut actions = std::mem::take(&mut self.pending);
        f(self, ui, &mut actions);
        self.pending = actions;
    }

    /// The toolbar, in `ui`'s whole rectangle.
    pub fn toolbar_ui(&mut self, ui: &mut egui::Ui) {
        let mut actions = std::mem::take(&mut self.pending);
        menu::toolbar(self, ui, &mut actions);
        self.pending = actions;
    }

    /// The mod's tree (with its title and fold button when `header`). True
    /// when the fold button was clicked.
    pub fn tree_ui(&mut self, ui: &mut egui::Ui, header: bool) -> bool {
        let Some(s) = self.state.as_mut() else { return false };
        super::tree::show(s, ui, &mut self.panels.tree, &mut self.pending, header)
    }

    /// The selection's properties, scrolling both ways.
    pub fn properties_ui(&mut self, ui: &mut egui::Ui) {
        let Some(s) = self.state.as_mut() else { return };
        let p = &mut self.panels;
        // Both ways: a part wider than the panel scrolls instead of
        // drawing past its edge.
        egui::ScrollArea::both().id_salt("properties").auto_shrink([false, false]).show(ui, |ui| {
            for t in p.properties.iter_mut() {
                t.ui(s, ui);
            }
            if p.properties.is_empty() {
                ui.weak("Nothing selected.");
            }
        });
    }

    /// The bottom tabs: (key, title), the Log last.
    pub fn tab_titles(&self) -> Vec<(&'static str, &'static str)> {
        self.panels.tabs.iter().map(|t| (t.0, t.1)).chain([("log", "Log")]).collect()
    }

    /// A part asked for its tab this frame (Simulate): it shows, unfolded.
    pub fn take_tab_request(&mut self, ctx: &egui::Context) {
        if let Some(k) = super::sim::panel::take_tab_request(ctx) {
            self.tab = k;
            self.layout.bottom = true;
        }
    }

    /// The bottom panel's least height for the tab shown.
    pub fn tab_min_height(&self) -> f32 {
        if self.tab == super::sim::TAB { super::sim::panel::MIN_HEIGHT } else { 80.0 }
    }

    /// The tab strip, with the fold button at its right. True when the
    /// fold button was clicked.
    fn tab_strip(&mut self, ui: &mut egui::Ui, open: bool) -> bool {
        let titles = self.tab_titles();
        let current = self.tab;
        let actions = &mut self.pending;
        let mut fold = false;
        ui.horizontal(|ui| {
            for &(key, title) in &titles {
                let label = egui::RichText::new(title).font(theme::font(theme::LABEL, 15.0));
                let on = open && current == key;
                let label = if on { label.color(theme::lime()) } else { label };
                if ui.selectable_label(on, label).clicked() {
                    actions.push(menu::Action::Tab(key));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dir = if open { super::tree::Fold::Down } else { super::tree::Fold::Up };
                fold = super::tree::chevron(ui, dir).clicked();
            });
        });
        fold
    }

    /// The bottom tab shown (`self.tab`), scrolling.
    pub fn tab_ui(&mut self, ui: &mut egui::Ui) {
        let Some(s) = self.state.as_mut() else { return };
        let p = &mut self.panels;
        let tab = self.tab;
        let log = &self.log;
        egui::ScrollArea::both().id_salt("tab").auto_shrink([false, false]).stick_to_bottom(tab == "log").show(
            ui,
            |ui| {
                if tab == "log" {
                    for l in log {
                        ui.label(l);
                    }
                } else if let Some((_, _, panel)) = p.tabs.iter_mut().find(|t| t.0 == tab) {
                    panel.ui(s, ui);
                }
            },
        );
    }

    /// The hint line's contents.
    pub fn hint_ui(&mut self, ui: &mut egui::Ui) {
        let Some(s) = self.state.as_ref() else { return };
        let p = &self.panels;
        menu::hint_line(s, &p.props.borrow(), &p.races.borrow(), ui, &mut self.pending);
    }

    /// The view (3D or map) in `ui`'s whole rectangle, with the overlays.
    pub fn view_ui(&mut self, ui: &mut egui::Ui) {
        let Some(s) = self.state.as_mut() else { return };
        let p = &mut self.panels;
        // The strips under the view first: the view takes what is left.
        for u in p.under_view.iter_mut() {
            u.ui(s, ui);
        }
        let rest = ui.available_rect_before_wrap();
        ui.scope_builder(egui::UiBuilder::new().max_rect(rest), |ui| {
            Self::view_rest(s, p, &mut self.view_rect, self.covered, ui)
        });
    }

    /// The view in the centre's rectangle left by the strips under it.
    fn view_rest(
        s: &mut EditorState,
        p: &mut Panels,
        view_rect: &mut egui::Rect,
        covered: Option<egui::Rect>,
        ui: &mut egui::Ui,
    ) {
        // The overlays first (their own layer above the viewport's image),
        // so the viewport knows whether they took the pointer; each sees
        // whether one before it did.
        let rect = ui.max_rect();
        *view_rect = rect;
        let layer = egui::LayerId::new(OVERLAY_ORDER, egui::Id::unique("editor.viewport.overlay"));
        set_covered(ui.ctx(), covered);
        let free = uncovered(ui.ctx(), rect);
        let painter = ui.ctx().layer_painter(layer).with_clip_rect(free);
        // A press on a panel over the view is the panel's.
        let mut taken = on_panel(ui.ctx(), rect);
        ui.ctx().data_mut(|d| d.insert_temp(pointer_taken_id(), taken));
        for o in p.overlays.iter_mut() {
            taken |= o.overlay(s, ui.ctx(), &painter, rect);
            ui.ctx().data_mut(|d| d.insert_temp(pointer_taken_id(), taken));
        }
        p.viewport.ui(s, ui);
        for h in p.hooks.iter_mut() {
            h.ui(s, ui);
        }
    }

    /// Render the view the last frame laid out (before egui draws).
    pub fn render_view(&mut self, gpu: &Gpu, egui_r: &mut egui_wgpu::Renderer, encoder: &mut wgpu::CommandEncoder) {
        if let Some(s) = self.state.as_mut() {
            let mut gfx = Gfx { gpu, egui: egui_r, encoder };
            self.panels.viewport.render(s, &mut gfx);
            // The prop browser's pictures still to draw (a few a frame; the
            // browser asks for the next frame while any are left).
            self.panels.browser.borrow_mut().thumbs.build(gpu, &s.session.region, &s.session.world);
        }
    }

    /// Draw the prop pictures still queued (the Browser workspace, which has no editor view to render).
    pub fn build_thumbs(&mut self, gpu: &Gpu) {
        if let Some(s) = self.state.as_ref() {
            self.panels.browser.borrow_mut().thumbs.build(gpu, &s.session.region, &s.session.world);
        }
    }

    fn welcome(&mut self, ui: &mut egui::Ui, actions: &mut Vec<menu::Action>) {
        ui.vertical(|ui| {
            ui.label(egui::RichText::new("Overbright Map Editor").font(theme::font(theme::TITLE, 30.0)).color(theme::lime()));
            ui.add_space(6.0);
            ui.label("Move, add and remove props and build your own races on the game's roads. Map mods never change the game's files.");
            ui.add_space(4.0);
            ui.colored_label(
                theme::warn(),
                "Preview: the editor works but is not finished. Keep a copy of map mods you care about.",
            );
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                if ui.add(theme::main_action("New map mod…")).clicked() {
                    actions.push(menu::Action::NewMod);
                }
                if ui.button("Open map mod…").clicked() {
                    actions.push(menu::Action::OpenMod);
                }
                if ui.button("Import…").clicked() {
                    actions.push(menu::Action::Import);
                }
            });
            let recent = recent(&self.maps);
            if !recent.is_empty() {
                ui.add_space(22.0);
                ui.label(theme::title("Recent"));
                for f in recent {
                    if ui.link(&f).clicked() {
                        actions.push(menu::Action::OpenRecent(f));
                    }
                }
            }
            ui.add_space(22.0);
            ui.weak(format!("Map mods folder: {}", self.maps.display()));
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.dialog.take() else { return };
        let mut keep = true;
        let mut then: Option<Box<dyn FnOnce(&mut App)>> = None;
        let modal = egui::Modal::new(egui::Id::unique("editor.dialog")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            match &mut d {
                Dialog::NewMod { folder, name, region } => {
                    ui.label(theme::title("New map mod"));
                    egui::Grid::new("new").num_columns(2).show(ui, |ui| {
                        ui.label("Name");
                        ui.text_edit_singleline(name);
                        ui.end_row();
                        ui.label("Folder");
                        ui.text_edit_singleline(folder);
                        ui.end_row();
                        ui.label("Region");
                        ui.text_edit_singleline(region);
                        ui.end_row();
                    });
                    if folder.is_empty() {
                        ui.weak(format!("Folder: {}", folder_from(name)));
                    }
                    ui.horizontal(|ui| {
                        if ui.add(theme::main_action(words::t(words::CREATE))).clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            let f = if folder.is_empty() { folder_from(name) } else { folder.clone() };
                            let (n, r) = (name.clone(), region.clone());
                            then = Some(Box::new(move |app: &mut App| {
                                if let Err(e) = app.new_mod(&f, &n, &r) {
                                    app.fail("Could not make the mod", e);
                                }
                            }));
                            keep = false;
                        }
                        if ui.button(words::t(words::CANCEL)).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::OpenMod { list, pick } => {
                    ui.label(theme::title("Open map mod"));
                    if list.is_empty() {
                        ui.weak("No map mods yet.");
                    }
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for f in list.iter() {
                            let r = ui.selectable_label(pick.as_deref() == Some(f.as_str()), f);
                            if r.clicked() {
                                *pick = Some(f.clone());
                            }
                            if r.double_clicked() {
                                *pick = Some(f.clone());
                                keep = false;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.add_enabled(pick.is_some(), theme::main_action(words::t(words::OPEN))).clicked() {
                            keep = false;
                        }
                        if ui.button(words::t(words::CANCEL)).clicked() {
                            *pick = None;
                            keep = false;
                        }
                    });
                    if !keep && let Some(f) = pick.clone() {
                        then = Some(Box::new(move |app: &mut App| {
                            if let Err(e) = app.open(&f, None) {
                                app.fail("Could not open the mod", e);
                            }
                        }));
                    }
                }
                Dialog::Details { name, author, description } => {
                    ui.label(theme::title("Mod details"));
                    egui::Grid::new("details").num_columns(2).show(ui, |ui| {
                        ui.label("Name");
                        ui.text_edit_singleline(name);
                        ui.end_row();
                        ui.label("Author");
                        ui.text_edit_singleline(author);
                        ui.end_row();
                        ui.label("Description");
                        ui.text_edit_multiline(description);
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        if ui.add(theme::main_action(words::t(words::OK))).clicked() {
                            let (n, a, de) = (name.clone(), author.clone(), description.clone());
                            then = Some(Box::new(move |app: &mut App| {
                                if let Some(s) = app.state.as_mut() {
                                    let _ = super::undo::run(s, ob_map::tools::map::ops::Op::Details { name: n, author: a, description: de });
                                }
                            }));
                            keep = false;
                        }
                        if ui.button(words::t(words::CANCEL)).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Export { path, derived } => {
                    ui.label(theme::title("Export map mod"));
                    ui.label("A .zip file, or a folder (the map and the mod's textures):");
                    ui.text_edit_singleline(path);
                    if *derived > 0 {
                        ui.label(theme::title(words::t(words::DERIVED_TITLE)));
                        ui.label(ob_map::tools::map::share::derived_warning(*derived));
                    }
                    let (yes, ok) = if *derived > 0 { (words::t(words::EXPORT_ANYWAY), true) } else { ("Export", false) };
                    ui.horizontal(|ui| {
                        if ui.add(theme::main_action(yes)).clicked() {
                            let p = PathBuf::from(path.trim());
                            then = Some(Box::new(move |app: &mut App| app.export(&p, ok)));
                            keep = false;
                        }
                        if ui.button(words::t(words::CANCEL)).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::ExportPack { path, derived } => {
                    ui.label(theme::title("Export as mod pack"));
                    ui.label("A .obpk file, or a folder: the placements, races and textures of the mod, as the mods page of the launcher takes them:");
                    ui.text_edit_singleline(path);
                    if *derived > 0 {
                        ui.label(theme::title(words::t(words::DERIVED_TITLE)));
                        ui.label(ob_map::tools::map::share::derived_warning(*derived));
                    }
                    let (yes, ok) = if *derived > 0 { (words::t(words::EXPORT_ANYWAY), true) } else { ("Export", false) };
                    ui.horizontal(|ui| {
                        if ui.add(theme::main_action(yes)).clicked() {
                            let p = PathBuf::from(path.trim());
                            then = Some(Box::new(move |app: &mut App| app.export_pack(&p, ok)));
                            keep = false;
                        }
                        if ui.button(words::t(words::CANCEL)).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Import { path } => {
                    ui.label(theme::title("Import map mod"));
                    ui.label("A .zip file or a folder holding map.obmap:");
                    ui.text_edit_singleline(path);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!path.trim().is_empty(), theme::main_action("Import")).clicked() {
                            let p = PathBuf::from(path.trim());
                            then = Some(Box::new(move |app: &mut App| app.import(&p)));
                            keep = false;
                        }
                        if ui.button(words::t(words::CANCEL)).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::GoTo { query, error } => {
                    ui.label(theme::title("Go to"));
                    ui.label("Coordinates (x, y), a prop's name, or a race point (start, finish, checkpoint 3):");
                    let edit = ui.text_edit_singleline(query);
                    edit.request_focus();
                    if !error.is_empty() {
                        ui.colored_label(theme::error(), error.as_str());
                    }
                    ui.horizontal(|ui| {
                        let go = ui.add_enabled(!query.trim().is_empty(), theme::main_action("Go")).clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if go && !query.trim().is_empty() {
                            let r = self.state.as_mut().map(|s| super::views::go_to(s, query)).unwrap_or(Ok(()));
                            match r {
                                Ok(()) => keep = false,
                                Err(e) => *error = e,
                            }
                        }
                        if ui.button(words::t(words::CANCEL)).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::SaveView { name } => {
                    ui.label(theme::title("Save view"));
                    ui.label("Name (the same name replaces that view):");
                    ui.text_edit_singleline(name).request_focus();
                    ui.horizontal(|ui| {
                        let ok = !name.trim().is_empty();
                        if (ui.add_enabled(ok, theme::main_action(words::t(words::SAVE))).clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Enter)))
                            && ok
                        {
                            let n = name.clone();
                            then = Some(Box::new(move |app: &mut App| app.save_view(&n)));
                            keep = false;
                        }
                        if ui.button(words::t(words::CANCEL)).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::LeftOut { n, pack } => {
                    ui.label(theme::title("Share"));
                    ui.label(words::left_out_line(*n));
                    ui.horizontal(|ui| {
                        if ui.add(theme::main_action(words::t(words::SHARE))).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            let pack = *pack;
                            then = Some(Box::new(move |app: &mut App| app.open_export(pack)));
                            keep = false;
                        }
                        if ui.button(words::t(words::CANCEL)).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::TestFocus { car, clock, error } => {
                    ui.label(theme::title("Test car and clock"));
                    ui.label("The car a test run drives (a car's name in the game, like 240SX; empty: the save's or the first Quick Race car):");
                    ui.text_edit_singleline(car);
                    ui.label("The world clock it starts at, in seconds (1 to 3600; sets the time of day and weather; empty: a new load's):");
                    ui.text_edit_singleline(clock);
                    if !error.is_empty() {
                        ui.colored_label(theme::error(), error.as_str());
                    }
                    ui.horizontal(|ui| {
                        if ui.add(theme::main_action(words::t(words::OK))).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            match parse_focus(car, clock) {
                                Ok(f) => {
                                    if let Some(s) = self.state.as_mut() {
                                        s.status = if f.is_empty() {
                                            "Test runs start with the game's own car and clock".into()
                                        } else {
                                            format!("Test runs start with{}; an open game starts over with the next change", f.words())
                                        };
                                        if s.run_focus != f {
                                            s.target_dirty = true;
                                        }
                                        s.run_focus = f;
                                    }
                                    keep = false;
                                }
                                Err(e) => *error = e,
                            }
                        }
                        if ui.button(words::t(words::CANCEL)).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Restore { age, old } => {
                    ui.label(theme::title("Restore unsaved changes?"));
                    ui.label(format!("This mod has changes from {} that were not saved.", ago(*age)));
                    ui.horizontal(|ui| {
                        if ui.add(theme::main_action(words::t(words::RESTORE))).clicked() {
                            let m = old.clone();
                            then = Some(Box::new(move |app: &mut App| match m {
                                Some(m) => app.restore_old(m),
                                None => app.restore_pending(),
                            }));
                            keep = false;
                        }
                        if ui.button("Discard them").clicked() {
                            let old = old.is_some();
                            then = Some(Box::new(move |app: &mut App| app.discard_pending(old)));
                            keep = false;
                        }
                    });
                }
                Dialog::Unsaved { then: next } => {
                    ui.label(theme::title("Save changes?"));
                    ui.label(
                        "The mod's changes could not be saved. They stay in its history: opening it offers them again.",
                    );
                    ui.horizontal(|ui| {
                        if ui.add(theme::main_action(words::t(words::SAVE))).clicked() {
                            let n = next.clone();
                            then = Some(Box::new(move |app: &mut App| match app.save() {
                                Ok(()) => app.after_unsaved(n),
                                Err(e) => app.fail("Could not save", e),
                            }));
                            keep = false;
                        }
                        if ui.button("Don't save").clicked() {
                            let n = next.clone();
                            then = Some(Box::new(move |app: &mut App| app.after_unsaved(n)));
                            keep = false;
                        }
                        if ui.button(words::t(words::CANCEL)).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Message { title, text } => {
                    ui.label(
                        egui::RichText::new(title.as_str()).font(theme::font(theme::TITLE, 17.0)).color(theme::error()),
                    );
                    ui.label(text.as_str());
                    if ui.button(words::t(words::OK)).clicked() {
                        keep = false;
                    }
                }
                Dialog::HowToTest => {
                    ui.label(theme::title(super::modes::HELP_TITLE));
                    let h = (ui.ctx().content_rect().height() - 160.0).max(200.0);
                    ui.set_max_width(560.0);
                    egui::ScrollArea::vertical().max_height(h).show(ui, |ui| {
                        for (head, text) in super::modes::help() {
                            ui.add_space(6.0);
                            ui.label(egui::RichText::new(head).font(theme::font(theme::LABEL, 15.0)).color(theme::lime()));
                            ui.label(text);
                        }
                    });
                    ui.add_space(6.0);
                    if ui.button("Close").clicked() {
                        keep = false;
                    }
                }
                Dialog::Controls => {
                    ui.label(theme::title("Controls"));
                    let h = (ui.ctx().content_rect().height() - 160.0).max(200.0);
                    egui::ScrollArea::vertical().max_height(h).show(ui, |ui| {
                        for (group, rows) in menu::controls() {
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(group).font(theme::font(theme::LABEL, 15.0)).color(theme::lime()));
                            egui::Grid::new(("controls", group)).num_columns(2).striped(true).show(ui, |ui| {
                                for (k, v) in rows {
                                    ui.label(egui::RichText::new(k).font(theme::font(theme::SEMI, 14.0)));
                                    ui.label(v);
                                    ui.end_row();
                                }
                            });
                        }
                    });
                    if ui.button("Close").clicked() {
                        keep = false;
                    }
                }
            }
        });
        if modal.should_close() && !matches!(d, Dialog::Restore { .. } | Dialog::Unsaved { .. }) {
            keep = false;
        }
        if keep {
            self.dialog = Some(d);
        }
        if let Some(f) = then {
            f(self);
        }
    }

    /// Export the mod as a shared copy (`ob_map::tools::map::share`: the map
    /// and its textures; `derived_ok`: the yes to textures from the original
    /// game's pixels).
    fn export(&mut self, to: &Path, derived_ok: bool) {
        let Some(folder) = self.state.as_ref().map(|s| s.session.folder.clone()) else { return };
        let r = (|| -> Result<()> {
            if self.state.as_ref().is_some_and(|s| s.session.dirty) {
                self.save()?;
            }
            if let Some(p) = to.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(p).with_context(|| format!("making {}", p.display()))?;
            }
            ob_studio::share::export(&self.maps, &folder, to, derived_ok)?;
            Ok(())
        })();
        match r {
            Ok(()) => self.say(format!("Exported {folder} to {}", to.display())),
            Err(e) => self.fail("Could not export", e),
        }
    }

    /// Export the mod as a mod pack file (`ob_studio::share::export_pack`; `derived_ok` as for [`Self::export`]).
    fn export_pack(&mut self, to: &Path, derived_ok: bool) {
        let Some(folder) = self.state.as_ref().map(|s| s.session.folder.clone()) else { return };
        let r = (|| -> Result<ob_assets::mod_packs::Exported> {
            if self.state.as_ref().is_some_and(|s| s.session.dirty) {
                self.save()?;
            }
            let o = ob_studio::share::PackOpts { derived_ok, ..Default::default() };
            Ok(ob_studio::share::export_pack(&self.maps.join(&folder), &folder, to, &o)?)
        })();
        match r {
            Ok(e) => self.say(format!("Exported {folder} as a mod pack to {}", e.to.display())),
            Err(e) => self.fail("Could not export", e),
        }
    }

    fn import(&mut self, from: &Path) {
        match ob_map::tools::map::share::import(&self.maps, from).map_err(anyhow::Error::msg) {
            Ok(f) => {
                self.say(format!("Imported {f}"));
                self.guarded(Then::Open(f));
            }
            Err(e) => self.fail("Could not import", e),
        }
    }

    // --- painting ---

    /// Run one frame of the UI. Its texture changes are kept for the next
    /// `paint` (the output's `textures_delta` is left empty).
    pub fn frame(&mut self, raw: egui::RawInput) -> egui::FullOutput {
        let ctx = self.ctx.clone();
        let mut full = ctx.run_ui(raw, |ui| self.ui(ui));
        self.textures.0.append(std::mem::take(&mut full.textures_delta));
        full
    }

    /// Paint `full` into `target` (`size` pixels): textures uploaded, the
    /// viewport rendered, egui drawn over a cleared page. Returns the
    /// command buffers to submit, in order.
    pub fn paint(
        &mut self,
        gpu: &Gpu,
        egui_r: &mut egui_wgpu::Renderer,
        target: &wgpu::TextureView,
        size: (u32, u32),
        full: egui::FullOutput,
    ) -> Vec<wgpu::CommandBuffer> {
        let mut full = full;
        // Every frame's texture changes since the last paint, in order.
        let mut textures = std::mem::take(&mut self.textures.0);
        textures.append(std::mem::take(&mut full.textures_delta));
        for (id, deltas) in &textures.set {
            for delta in deltas {
                egui_r.update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("editor") });
        self.render_view(gpu, egui_r, &mut encoder);
        let jobs = self.ctx.tessellate(full.shapes, full.pixels_per_point);
        let screen =
            egui_wgpu::ScreenDescriptor { size_in_pixels: [size.0, size.1], pixels_per_point: full.pixels_per_point };
        let mut out = egui_r.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &screen);
        {
            let page = theme::tokens().page;
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: f64::from(page.0) / 255.0,
                                g: f64::from(page.1) / 255.0,
                                b: f64::from(page.2) / 255.0,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            egui_r.render(&mut pass, &jobs, &screen);
        }
        out.push(encoder.finish());
        for id in &textures.free {
            egui_r.free_texture(id);
        }
        // Applied: uploaded above, freed after the frame's draw.
        textures.clear();
        out
    }
}

/// The hint line's frame (the strips over and under the view).
pub fn strip_frame() -> egui::Frame {
    egui::Frame::NONE.fill(theme::over_page(theme::tokens().slab)).inner_margin(egui::Margin::symmetric(10, 0))
}

/// While Test race or Drive here has the game window open: what it shows.
pub fn game_strip(ui: &mut egui::Ui, words: &str) {
    ui.horizontal_centered(|ui| ui.add(egui::Label::new(menu::game_job(words)).truncate()));
}

/// Another program has the mod open: who, and "Try again" (true when
/// clicked).
pub fn read_only_strip(ui: &mut egui::Ui, text: &str) -> bool {
    let mut retry = false;
    ui.horizontal_centered(|ui| {
        ui.colored_label(theme::warn(), egui::RichText::new(text).font(theme::font(theme::SEMI, 13.0)));
        retry = ui.button("Try again").clicked();
    });
    retry
}

/// A folder name from a mod's name ("Casino sprints" → casino-sprints).
pub fn folder_from(name: &str) -> String {
    ob_studio::create::folder_from(name)
}

fn new_dialog() -> Dialog {
    Dialog::NewMod { folder: String::new(), name: String::new(), region: DEFAULT_REGION.into() }
}

/// "3 minutes ago".
pub fn ago(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..=59 => "less than a minute ago".into(),
        60..=119 => "a minute ago".into(),
        120..=3599 => format!("{} minutes ago", s / 60),
        3600..=7199 => "an hour ago".into(),
        7200..=86_399 => format!("{} hours ago", s / 3600),
        _ => format!("{} days ago", s / 86_400),
    }
}

/// Where a mod opens without a kept camera: above its first race's start,
/// else above the region's middle.
pub fn start_camera(world: &World, m: &MapMod) -> Camera {
    let start = m.races.iter().find_map(|r| r.start.or_else(|| r.grid.first().copied()));
    if let Some(sp) = start {
        let back = Vec3::new(-sp.heading.sin(), -sp.heading.cos(), 0.0);
        let eye = sp.position + back * 40.0 + Vec3::Z * 25.0;
        return Camera::looking_at(eye, sp.position);
    }
    if world.placements.is_empty() {
        return Camera::new(Vec3::new(0.0, -100.0, 80.0), 0.0, -0.5);
    }
    ob_render::render::overview_camera(world)
}

// --- off-screen shot ------------------------------------------------------------

/// Render the whole window off-screen into a PNG (`--shot`): a few frames
/// so the layout settles, then the last one read back. No window.
pub fn shot(app: &mut App, gpu: &Gpu, size: (u32, u32), scale: f32, out: &Path) -> Result<()> {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut egui_r = egui_wgpu::Renderer::new(
        &gpu.device,
        format,
        egui_wgpu::RendererOptions {
            msaa_samples: 1,
            depth_stencil_format: None,
            dithering: false,
            predictable_texture_filtering: true,
        },
    );
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("editor shot"),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size.0 as f32 / scale, size.1 as f32 / scale));
    // The same picture on every run: no clocks.
    app.fixed_clock = true;
    app.panels.viewport.fix_clock(SHOT_CLOCK);
    if app.shot_hover.is_some() {
        app.ctx.all_styles_mut(|s| s.interaction.tooltip_delay = 0.0);
    }
    // A tooltip or a dialog needs a few more frames to fade in.
    let frames = if app.shot_hover.is_some() || app.dialog.is_some() { 12 } else { 4 };
    // And until the prop browser's pictures are all drawn (a few a frame),
    // plus one frame to show them.
    let mut frame = 0;
    let mut settle = 0;
    loop {
        let pending = app.panels.browser.borrow().thumbs.pending();
        settle = if pending > 0 { 0 } else { settle + 1 };
        if frame >= frames && settle >= 2 || frame >= frames + SHOT_PICTURE_FRAMES {
            break;
        }
        // The pointer on the item named, once the toolbar has laid out.
        let at = app
            .shot_hover
            .and_then(|name| menu::toolbar_fit(&app.ctx)?.items.iter().find(|i| i.0 == name).map(|i| i.1.center()));
        let mut raw = egui::RawInput {
            screen_rect: Some(rect),
            time: Some(frame as f64 / 60.0),
            predicted_dt: 1.0 / 60.0,
            focused: true,
            events: at.map(|p| vec![egui::Event::PointerMoved(p)]).unwrap_or_default(),
            ..Default::default()
        };
        raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        let full = app.frame(raw);
        let bufs = app.paint(gpu, &mut egui_r, &view, size, full);
        gpu.queue.submit(bufs);
        frame += 1;
    }
    let bytes_per_row = (size.0 * 4).div_ceil(256) * 256;
    let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("editor shot readback"),
        size: u64::from(bytes_per_row * size.1),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: None },
        },
        wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
    );
    gpu.queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    gpu.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })?;
    let mapped = slice.get_mapped_range()?;
    let mut pixels = Vec::with_capacity((size.0 * size.1 * 4) as usize);
    for row in mapped.chunks(bytes_per_row as usize).take(size.1 as usize) {
        pixels.extend_from_slice(&row[..(size.0 * 4) as usize]);
    }
    if let Some(d) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d)?;
    }
    image::save_buffer(out, &pixels, size.0, size.1, image::ColorType::Rgba8)?;
    if app.state.is_some() {
        println!("{}", layout_line(&app.ctx));
    }
    Ok(())
}

/// The most frames a `--shot` adds for the prop browser's pictures.
const SHOT_PICTURE_FRAMES: usize = 400;

/// The animation time of a `--shot` (seconds).
pub const SHOT_CLOCK: f32 = 10.0;

/// The `--shot` log's verdict on the toolbar: "editor layout: toolbar
/// fits …" or "editor layout: toolbar clipped: …" (scripts/checks/
/// studio_shots.sh fails a cell on the latter or without either).
pub fn layout_line(ctx: &egui::Context) -> String {
    match menu::toolbar_fit(ctx) {
        None => "editor layout: toolbar clipped: no toolbar laid out".into(),
        Some(f) => {
            let p = f.problems();
            if p.is_empty() {
                format!(
                    "editor layout: toolbar fits ({:.0} points wide, tier {}): {}",
                    f.bar.width(),
                    f.tier,
                    f.names().join(" · ")
                )
            } else {
                format!("editor layout: toolbar clipped: {}", p.join("; "))
            }
        }
    }
}

/// Apply the shot's `--mode`, `--tool`, `--view` and `--tab`.
pub fn apply_cli_view(app: &mut App, cli: &Cli) {
    if let Some(s) = app.state.as_mut() {
        if let Some(m) = cli.mode {
            s.mode = m;
        }
        if let Some(look) = &cli.look {
            app.panels.viewport.set_look(s, look);
        }
        if let Some(light) = &cli.light {
            app.panels.viewport.set_look(s, light);
        }
        if let Some(c) = cli.collision {
            s.collision = c;
        }
        if let Some(n) = cli.districts {
            s.districts.on = true;
            s.districts.selected = n;
        }
        if let Some(road) = &cli.road {
            s.road_edit.on = true;
            if let Some(k) = road.as_ref().and_then(|k| k.parse().ok()) {
                let shown = s.session.road_view().road(&k).map(|r| (r.points[r.points.len() / 2].position, r.length()));
                super::road_edit::select(s, k, None);
                if let Some((middle, length)) = shown {
                    let back = (length * 0.5).clamp(30.0, 250.0);
                    s.camera = ob_core::draw::camera::Camera::looking_at(middle + glam::Vec3::new(-0.6 * back, -0.8 * back, 0.8 * back), middle);
                }
            }
        }
        if let Some([x, y, z, yaw, pitch]) = cli.camera {
            s.camera.position = glam::Vec3::new(x, y, z);
            (s.camera.yaw, s.camera.pitch) = (yaw.to_radians(), pitch.to_radians());
        }
        if let Some(id) = &cli.lamp
            && let Some(l) = s.session.lamp(id)
        {
            s.lamps.selected = Some(id.clone());
            let at = l.position;
            s.camera = ob_core::draw::camera::Camera::looking_at(at + glam::Vec3::new(-18.0, -26.0, 10.0), at - glam::Vec3::Z * 2.0);
        }
        if let Some(id) = &cli.added
            && let Some(i) = s.session.world.map_overlay.placement_of_add(&s.session.folder, id)
        {
            s.selection = vec![i];
            menu::post(&app.ctx, menu::Command::FrameSelection);
        }
        if !cli.select.is_empty() {
            s.selection = cli.select.iter().copied().filter(|&i| i < s.session.world.placements.len()).collect();
            // The 3D view (also Top) framed on it, as F does: the viewport
            // takes the command in the shot's first frame.
            if !s.selection.is_empty() {
                menu::post(&app.ctx, menu::Command::FrameSelection);
            }
        }
    }
    if let Some(t) = cli.tool {
        app.act(menu::Action::Tool(t));
    }
    if let Some(f) = &cli.sim {
        super::sim::panel::load_recording(&app.ctx, f);
    }
    app.shot_hover = cli.hover.as_deref().and_then(|h| HOVER.iter().find(|x| x.0 == h)).map(|x| x.1);
    match cli.dialog.as_deref() {
        Some("how-to-test") => app.act(menu::Action::HowToTest),
        Some("controls") => app.act(menu::Action::Controls),
        _ => {}
    }
    if let Some(c) = cli.run {
        menu::post(&app.ctx, c);
    }
    if let Some(t) = &cli.tab {
        if t == "log" {
            app.tab = "log";
        } else if let Some(k) = app.panels.tabs.iter().find(|x| x.0 == t.as_str()).map(|x| x.0) {
            app.tab = k;
        } else {
            log::warn!("editor: no tab `{t}`");
        }
    }
}

#[cfg(test)]
#[path = "races_views_tests.rs"]
mod races_views_tests;

#[cfg(test)]
mod tests {
    use glam::{Mat3, Vec2};

    use super::*;
    use crate::testkit::Scratch;
    use ob_map::tools::map::format::{CustomRace, PropEdit, RaceKind};

    fn app(s: &Scratch) -> App {
        App::new(s.path().join("game"), s.path().join("maps"), Box::new(|_, _| Ok(World::default())))
    }

    fn add(solid: &str, x: f32) -> PropEdit {
        PropEdit::Add { section: None,
            id: "a1".into(),
            region: "L4RA".into(),
            solid: solid.into(),
            position: Vec3::new(x, 0.0, 0.0),
            rotation: Mat3::IDENTITY,
        }
    }

    #[test]
    fn cli_flags() {
        let p = |a: &[&str]| Cli::parse(a.iter().map(|s| s.to_string()));
        assert_eq!(p(&[]).unwrap(), Cli::default());
        let c = p(&[
            "--mod",
            "docks",
            "--region",
            "l4ra",
            "--shot",
            "o.png",
            "--size",
            "1280x720",
            "--mode",
            "races",
            "--view",
            "top",
            "--tab",
            "Validation",
            "--scale",
            "1.5",
            "--select",
            "3,7",
            "--tool",
            "Checkpoint",
        ])
        .unwrap();
        assert_eq!(c.folder.as_deref(), Some("docks"));
        assert_eq!(c.region.as_deref(), Some("L4RA"));
        assert_eq!(c.select, vec![3, 7]);
        assert_eq!(c.tool, Some(menu::Tool::Checkpoint));
        assert_eq!(c.shot, Some(PathBuf::from("o.png")));
        assert_eq!(
            (c.size, c.scale, c.mode, c.look.as_deref(), c.tab.as_deref()),
            ((1280, 720), 1.5, Some(Mode::Races), Some("top"), Some("validation"))
        );
        assert_eq!(p(&["--view", "3d"]).unwrap().look, None);
        assert!(p(&["--view", "map"]).is_err(), "the Map is the top view now");
        for look in ["street", "whole", "top"] {
            assert_eq!(p(&["--view", look]).unwrap().look.as_deref(), Some(look));
        }
        assert_eq!(c.light, None);
        for light in ["work", "game"] {
            assert_eq!(p(&["--light", light]).unwrap().light.as_deref(), Some(light));
        }
        assert!(p(&["--light", "bright"]).is_err());
        assert_eq!(p(&["--hover", "Test-Race"]).unwrap().hover.as_deref(), Some("test-race"));
        assert!(p(&["--hover", "save"]).is_err());
        assert_eq!(p(&["--dialog", "how-to-test"]).unwrap().dialog.as_deref(), Some("how-to-test"));
        assert!(p(&["--dialog", "about"]).is_err());
        // `--run` only with a stand-in game named (a shot never starts the real one).
        if std::env::var_os("OB_GAME_EXE").is_none() {
            assert!(p(&["--run", "test-race"]).unwrap_err().to_string().contains("OB_GAME_EXE"));
        }
        assert!(p(&["--run", "fly"]).is_err());
        for bad in [
            &["--mod"][..],
            &["--mod", "../up"],
            &["--region", "L4RA"],
            &["--mod", "a", "--region", "nope!"],
            &["--size", "12x9"],
            &["--size", "big"],
            &["--mode", "drift"],
            &["--view", "side"],
            &["--select", "1,x"],
            &["--tool", "lasso"],
            &["--frobnicate"],
        ] {
            assert!(p(bad).is_err(), "{bad:?} accepted");
        }
    }

    #[test]
    fn save_is_atomic_and_keeps_the_history() {
        let s = Scratch::new("editor-save");
        let maps = s.path().join("maps");
        let m = MapMod { name: "Docks".into(), props: vec![add("XC_CONE_01", 1.0)], ..Default::default() };
        let path = save_mod(&maps, "docks", &m).unwrap();
        assert_eq!(store::read_file(&path).unwrap(), m);
        assert!(save_mod(&maps, "../up", &m).is_err());
        let left: Vec<_> = std::fs::read_dir(maps.join("docks")).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, vec![std::ffi::OsString::from(store::FILE)], "no temporary file left");

        let mut a = app(&s);
        a.open("docks", None).unwrap();
        assert!(a.dialog.is_none() && a.read_only().is_none());
        assert!(store::editor_dir(&maps, "docks").join(history::JOURNAL).is_file());
        a.state.as_mut().unwrap().session.map.name = "Docks 2".into();
        crate::editor::commit(a.state.as_mut().unwrap(), "Rename");
        assert!(a.state.as_ref().unwrap().session.dirty);
        assert_eq!(store::read_file(&path).unwrap().name, "Docks", "not written before a quiet point");
        a.save().unwrap();
        assert!(!autosave_path(&maps, "docks").exists(), "no autosave file any more");
        assert!(!a.state.as_ref().unwrap().session.dirty);
        assert_eq!(store::read_file(&path).unwrap().name, "Docks 2");
        assert_eq!(ModView::read(&maps, "docks").region.as_deref(), Some("L4RA"));
        assert_eq!(recent(&maps), vec!["docks".to_string()]);
        assert!(a.open("../up", None).is_err() && a.open("nothing", None).is_err());
        assert!(!maps.join("nothing").exists(), "a mod that is not there is not made");
    }

    fn props(a: &App) -> usize {
        a.state.as_ref().unwrap().session.map.props.len()
    }

    fn add_prop(a: &mut App, x: f32) {
        let st = a.state.as_mut().unwrap();
        let mut p = add("XC_CONE_01", x);
        if let PropEdit::Add { id, .. } = &mut p {
            *id = format!("a{}", st.session.map.props.len() + 1);
        }
        st.session.map.props.push(p);
        crate::editor::commit(st, "Add XC_CONE_01");
    }

    /// Steps are written at a quiet point; steps a crash kept from the file
    /// come back through the restore prompt, or are taken back as one
    /// undoable step.
    #[test]
    fn quiet_point_saves_and_restore_prompt() {
        let s = Scratch::new("editor-history");
        let maps = s.path().join("maps");
        let file = maps.join("yard").join(store::FILE);
        let mut a = app(&s);
        a.new_mod("yard", "Yard", "l4ra").unwrap();
        assert!(a.new_mod("yard", "Yard", "L4RA").is_err(), "an existing mod is never overwritten");
        assert_eq!(a.state.as_ref().unwrap().session.region, "L4RA");
        add_prop(&mut a, 2.0);
        let t0 = Instant::now();
        a.tick(t0);
        assert!(store::read_file(&file).unwrap().props.is_empty(), "not before a quiet point");
        assert!(a.state.as_ref().unwrap().session.dirty);
        assert!(a.tick(t0 + history::QUIET + Duration::from_secs(1)), "the save shows");
        assert_eq!(store::read_file(&file).unwrap().props.len(), 1);
        assert!(!a.state.as_ref().unwrap().session.dirty);
        // One more step, then the editor stops before a quiet point.
        add_prop(&mut a, 3.0);
        let unsaved = a.state.as_ref().unwrap().session.map.clone();
        drop(a);

        let mut b = app(&s);
        b.open("yard", None).unwrap();
        assert!(matches!(b.dialog, Some(Dialog::Restore { old: None, .. })), "no restore prompt: {:?}", b.dialog);
        assert_eq!(props(&b), 1, "the file until answered");
        b.tick(Instant::now() + Duration::from_secs(3600));
        assert_eq!(store::read_file(&file).unwrap().props.len(), 1, "nothing written while the prompt waits");
        b.restore_pending();
        let st = b.state.as_mut().unwrap();
        assert_eq!(st.session.map, unsaved);
        assert!(st.session.dirty);
        assert!(crate::editor::undo::undo(st), "the steps of the last run are undoable");
        assert_eq!(props(&b), 1);
        b.act(menu::Action::Redo);
        b.save().unwrap();
        assert_eq!(store::read_file(&file).unwrap(), unsaved);
        drop(b);

        // Discarded: back to the file, as one step Undo takes back.
        let mut c = app(&s);
        c.open("yard", None).unwrap();
        assert!(c.dialog.is_none(), "saved: no prompt");
        add_prop(&mut c, 4.0);
        drop(c);
        let mut d = app(&s);
        d.open("yard", None).unwrap();
        assert!(matches!(d.dialog, Some(Dialog::Restore { old: None, .. })));
        d.dialog = None;
        d.discard_pending(false);
        assert_eq!(d.state.as_ref().unwrap().session.map, unsaved);
        assert_eq!(d.state.as_ref().unwrap().session.undo_label(), Some("Discard unsaved changes"));
        d.act(menu::Action::Undo);
        assert_eq!(props(&d), 3, "undo brings the discarded steps back");
    }

    /// An older editor's autosave is offered once through the same prompt,
    /// and never written again.
    #[test]
    fn an_older_autosave_is_offered_once() {
        let s = Scratch::new("editor-old-autosave");
        let maps = s.path().join("maps");
        let saved = MapMod { name: "Old".into(), ..Default::default() };
        let unsaved = MapMod { name: "Old".into(), props: vec![add("XC_CONE_01", 1.0)], ..Default::default() };
        let older = |restore: bool| {
            save_mod(&maps, "old", &saved).unwrap();
            let auto = autosave_path(&maps, "old");
            std::fs::create_dir_all(auto.parent().unwrap()).unwrap();
            std::fs::write(&auto, unsaved.write()).unwrap();
            let later = SystemTime::now() + Duration::from_secs(5);
            std::fs::File::options().write(true).open(&auto).unwrap().set_modified(later).unwrap();
            let mut a = app(&s);
            a.open("old", None).unwrap();
            let Some(Dialog::Restore { old: Some(m), .. }) = a.dialog.take() else { panic!("{:?}", a.dialog) };
            assert_eq!(m, unsaved);
            if restore {
                a.restore_old(m);
            } else {
                a.discard_pending(true);
            }
            assert!(!auto.exists(), "offered once");
            a
        };
        let mut a = older(true);
        let st = a.state.as_mut().unwrap();
        assert_eq!(st.session.map, unsaved);
        assert_eq!(st.session.undo_label(), Some("Restore unsaved changes"));
        a.tick(Instant::now() + Duration::from_secs(60));
        assert_eq!(store::read_file(&maps.join("old").join(store::FILE)).unwrap(), unsaved, "saved at a quiet point");
        assert!(!autosave_path(&maps, "old").exists(), "never written");
        drop(a);
        let mut b = app(&s);
        b.open("old", None).unwrap();
        assert!(b.dialog.is_none());
        drop(b);
        let a = older(false);
        assert_eq!(a.state.as_ref().unwrap().session.map, saved);
    }

    #[test]
    fn undo_redo_through_the_app() {
        let s = Scratch::new("editor-undo");
        let mut a = app(&s);
        a.new_mod("u", "", "L4RA").unwrap();
        let st = a.state.as_mut().unwrap();
        let mut r = CustomRace::new("sprint", 1, RaceKind::Sprint);
        r.checkpoints = vec![Vec2::ZERO, Vec2::X * 100.0];
        st.session.map.races.push(r);
        crate::editor::commit(st, "New race");
        st.race = Some(0);
        assert_eq!(st.session.undo_label(), Some("New race"));
        a.act(menu::Action::Undo);
        let st = a.state.as_ref().unwrap();
        assert!(st.session.map.races.is_empty() && st.race.is_none());
        assert_eq!(st.session.redo_label(), Some("New race"));
        a.act(menu::Action::Redo);
        assert_eq!(a.state.as_ref().unwrap().session.map.races.len(), 1);
        assert!(a.log.iter().any(|l| l.contains("Undone: New race")));
        // The steps outlive the window.
        assert!(a.close_requested());
        drop(a);
        let mut b = app(&s);
        b.open("u", None).unwrap();
        assert_eq!(b.state.as_ref().unwrap().session.undo_label(), Some("New race"));
        b.act(menu::Action::Undo);
        assert!(b.state.as_ref().unwrap().session.map.races.is_empty());
    }

    /// Leaving a mod with unsaved steps saves them; only a save that fails
    /// asks (the steps stay in the history either way).
    #[test]
    fn quitting_with_changes_saves_them() {
        let s = Scratch::new("editor-quit");
        let mut a = app(&s);
        assert!(a.close_requested());
        let mut a = app(&s);
        a.new_mod("q", "", "L4RA").unwrap();
        let st = a.state.as_mut().unwrap();
        st.session.map.description = "x".into();
        crate::editor::commit(st, "Mod details");
        assert!(a.close_requested() && a.quit);
        let file = s.path().join("maps/q").join(store::FILE);
        assert_eq!(store::read_file(&file).unwrap().description, "x");
        drop(a);
        // The file cannot be written (a folder took its name).
        let mut a = app(&s);
        a.open("q", None).unwrap();
        let st = a.state.as_mut().unwrap();
        st.session.map.description = "y".into();
        crate::editor::commit(st, "Mod details");
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(!a.close_requested());
        assert!(matches!(a.dialog, Some(Dialog::Unsaved { then: Then::Quit })) && !a.quit);
        // Don't save: the step stays in the history, the next opening offers it.
        a.dialog = None;
        a.after_unsaved(Then::Quit);
        assert!(a.quit);
        drop(a);
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, MapMod { description: "x".into(), ..Default::default() }.write()).unwrap();
        let mut b = app(&s);
        b.open("q", None).unwrap();
        assert!(matches!(b.dialog, Some(Dialog::Restore { old: None, .. })), "{:?}", b.dialog);
        b.restore_pending();
        assert_eq!(b.state.as_ref().unwrap().session.map.description, "y");
    }

    /// A second program on an open mod gets it read-only, with who has it,
    /// and follows the writer's steps; it can write once the writer let go.
    #[test]
    fn a_second_opener_is_read_only() {
        let s = Scratch::new("editor-read-only");
        let mut a = app(&s);
        a.new_mod("ro", "", "L4RA").unwrap();
        let mut b = app(&s);
        b.open("ro", None).unwrap();
        let banner = b.read_only().expect("read-only");
        assert!(banner.contains(&format!("{PROGRAM} (process {})", std::process::id())), "{banner}");
        add_prop(&mut b, 1.0);
        let st = b.state.as_ref().unwrap();
        assert!(st.session.map.props.is_empty() && st.status.starts_with("Not kept: read-only"), "{}", st.status);
        assert!(!st.session.dirty);
        add_prop(&mut a, 1.0);
        assert!(b.tick(Instant::now()), "the writer's step shows");
        assert_eq!(props(&b), 1);
        b.retry_write();
        assert!(b.read_only().is_some(), "still held");
        drop(a);
        b.retry_write();
        assert!(b.read_only().is_none());
        add_prop(&mut b, 2.0);
        assert_eq!(props(&b), 2);
    }

    /// A change another program sends while the mod is open (the command
    /// line's way): made as a step at the next tick, answered, and followed
    /// by the view.
    #[test]
    fn a_sent_change_is_made_and_followed() {
        use ob_studio::history::inbox;
        let s = Scratch::new("editor-inbox");
        let mut a = app(&s);
        a.new_mod("in", "", "L4RA").unwrap();
        let edir = store::editor_dir(&s.path().join("maps"), "in");
        let sent = MapMod { name: "Sent".into(), ..Default::default() };
        let r = inbox::Request {
            id: inbox::new_id(),
            author: "command line".into(),
            label: "Rename".into(),
            base: None,
            docs: [(store::FILE.to_string(), Some(sent.write()))].into(),
        };
        inbox::submit(&edir, &r).unwrap();
        assert!(a.tick(Instant::now()));
        assert!(matches!(inbox::reply(&edir, &r.id), Some(inbox::Reply::Ok { .. })));
        let st = a.state.as_ref().unwrap();
        assert_eq!(st.session.map.name, "Sent");
        assert_eq!(st.session.undo_label(), Some("command line: Rename"));
    }

    /// `looks import` while the editor has the mod open: the paint goes
    /// through the inbox, and the editor, which makes the step, also writes
    /// `looks.toml` and the texture where the game reads it when it saves;
    /// Undo there takes the texture away again.
    #[test]
    fn a_sent_paint_is_written_by_the_editor() {
        use ob_studio::looks::work::{Imported, Workbench};
        use ob_studio::looks::{self, Domain, Original, TextureId, Textures};
        struct One;
        impl Textures for One {
            fn original(&self, _: TextureId) -> Option<Original> {
                Some(Original { name: "ROAD".into(), width: 4, height: 2, rgba: vec![9; 32], used_by: vec![] })
            }
        }
        let road = TextureId::new(Domain::World, 0x1A2B_3C4D);
        let s = Scratch::new("editor-looks-inbox");
        let maps = s.path().join("maps");
        let mut a = app(&s);
        a.new_mod("paint", "", "L4RA").unwrap();
        let (dir, edir) = (maps.join("paint"), store::editor_dir(&maps, "paint"));
        // The command line's `looks open --blank`, a paint, `looks import`.
        let mut w = Workbench::open(&dir, &edir);
        let f = w.start(&looks::Looks::default(), road, &One, true).unwrap();
        std::fs::write(w.path(&f), looks::encode_png(4, 2, &[200, 0, 0, 255].repeat(8)).unwrap()).unwrap();
        let saved = w.read_now(road).unwrap();
        let mut h = History::open(&dir, &edir, &ob_studio::mod_docs(&dir), "cli", Arc::new(history::disk::Real)).unwrap();
        assert!(!h.writable(), "the editor holds the mod");
        assert!(matches!(w.import(&mut h, "cli", &saved).unwrap(), Imported::Sent(_)));
        drop(h);
        assert!(a.tick(Instant::now()), "the step is made");
        assert_eq!(a.state.as_ref().unwrap().session.undo_label(), Some("cli: Paint ROAD"));
        // The history stamps its own last change with the real clock inside that tick, which under load can be
        // later than any time taken before it: the quiet point is measured from after the tick.
        a.tick(Instant::now() + history::QUIET + Duration::from_secs(1));
        let pack = dir.join(looks::PACK_DIR).join(road.pack_file());
        assert!(dir.join(looks::FILE).is_file(), "looks.toml written by the editor's save");
        assert_eq!(std::fs::read(&pack).ok(), Some(saved.png.clone()), "the texture where the game reads it");
        a.act(menu::Action::Undo);
        a.save().unwrap();
        assert!(!pack.exists() && !dir.join(looks::FILE).exists(), "undo takes the paint away again");
    }

    /// Another program writing the file while the mod is open: one step the
    /// view follows and Undo takes back.
    #[test]
    fn an_outside_write_is_an_undoable_step() {
        let s = Scratch::new("editor-outside");
        let maps = s.path().join("maps");
        let mut a = app(&s);
        a.new_mod("out", "", "L4RA").unwrap();
        let by_hand = MapMod { name: "By hand".into(), ..Default::default() };
        std::fs::write(maps.join("out").join(store::FILE), by_hand.write()).unwrap();
        assert!(a.tick(Instant::now() + Duration::from_secs(10)));
        let st = a.state.as_ref().unwrap();
        assert_eq!(st.session.map.name, "By hand");
        assert_eq!(st.status, "Outside change: map.obmap");
        a.act(menu::Action::Undo);
        assert!(a.state.as_ref().unwrap().session.map.name.is_empty());
    }

    /// Another program writing a texture file of the mod: one step named by the file, which Undo takes back.
    #[test]
    fn an_outside_texture_file_is_an_undoable_step() {
        let s = Scratch::new("editor-outside-texture");
        let maps = s.path().join("maps");
        let mut a = app(&s);
        a.new_mod("tex", "", "L4RA").unwrap();
        let dir = maps.join("tex");
        let file = dir.join("textures/world/0000000A.png");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, ob_studio::looks::encode_png(2, 2, &[9, 9, 9, 255].repeat(4)).unwrap()).unwrap();
        assert!(a.tick(Instant::now() + Duration::from_secs(10)));
        let st = a.state.as_ref().unwrap();
        assert_eq!(st.status, "Outside change: textures/world/0000000A.png");
        let h = st.session.history.as_ref().unwrap();
        assert!(h.doc(ob_studio::looks::FILE).is_some_and(|t| t.contains("world:0x0000000A")));
        assert_eq!(h.steps().last().unwrap().author, history::OUTSIDE);
        a.save().unwrap();
        a.act(menu::Action::Undo);
        a.save().unwrap();
        assert!(!file.exists(), "undo takes the texture away again");
    }

    #[test]
    fn helpers() {
        assert_eq!(folder_from("Casino Sprints!"), "casino-sprints");
        assert_eq!(folder_from("  "), "my-map");
        assert_eq!(ago(Duration::from_secs(10)), "less than a minute ago");
        assert_eq!(ago(Duration::from_secs(600)), "10 minutes ago");
        let s = Scratch::new("editor-view");
        let maps = s.path().join("maps");
        let panels = PanelSizes { tree: Some(300.0), properties: None, bottom: Some(240.0) };
        let v = ModView {
            region: Some("L4RA".into()),
            camera: Some((Vec3::new(1.5, -2.0, 30.25), 0.5, -0.25)),
            panels,
            views: Vec::new(),
            test: Some(crate::editor::testplay::Target::Race("dock".into())),
            focus: ob_map::tools::map::link::Focus { car: Some("240SX".into()), clock: Some(600.0) },
        };
        v.write(&maps, "v").unwrap();
        assert_eq!(ModView::read(&maps, "v"), v);
        assert!(store::editor_dir(&maps, "v").join(EDITOR_TOML).is_file());
        std::fs::write(store::editor_dir(&maps, "v").join(EDITOR_TOML), "tree_width = 1e9\nbottom_height = -3\n")
            .unwrap();
        assert_eq!(ModView::read(&maps, "v").panels, PanelSizes::default(), "nonsense sizes are dropped");
        let m = MapMod {
            props: vec![PropEdit::Add { section: None,
                id: "a1".into(),
                region: "l4rb".into(),
                solid: "X".into(),
                position: Vec3::ZERO,
                rotation: Mat3::IDENTITY,
            }],
            ..Default::default()
        };
        assert_eq!(mod_region(None, &ModView::default(), &m), "L4RB");
        assert_eq!(mod_region(Some("L4RA"), &ModView::default(), &m), "L4RA");
        assert_eq!(mod_region(None, &ModView::default(), &MapMod::default()), DEFAULT_REGION);
    }

    fn frame_at(a: &mut App, w: f32, h: f32) {
        let _ = a.frame(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
            ..Default::default()
        });
    }

    /// The panels' sizes are kept in the mod's `editor.toml` and come back
    /// when it is opened again.
    #[test]
    fn panel_sizes_are_kept_with_the_mod() {
        let s = Scratch::new("editor-panel-sizes");
        let maps = s.path().join("maps");
        let mut a = app(&s);
        a.new_mod("p", "Panels", "L4RA").unwrap();
        for _ in 0..2 {
            frame_at(&mut a, 1600.0, 960.0);
        }
        let first = a.layout.sizes;
        assert!(first.tree.is_some() && first.properties.is_some() && first.bottom.is_some(), "{first:?}");
        let wanted = PanelSizes { tree: Some(333.0), properties: Some(251.0), bottom: Some(277.0) };
        let mut v = ModView::read(&maps, "p");
        v.panels = wanted;
        v.write(&maps, "p").unwrap();
        // One program writes a mod at a time.
        drop(a);
        let mut b = app(&s);
        b.open("p", None).unwrap();
        for _ in 0..3 {
            frame_at(&mut b, 1600.0, 960.0);
        }
        let near = |x: Option<f32>, y: Option<f32>| (x.unwrap() - y.unwrap()).abs() < 1.0;
        let got = b.layout.sizes;
        assert!(near(got.tree, wanted.tree) && near(got.properties, wanted.properties), "{got:?}");
        assert!(near(got.bottom, wanted.bottom), "{got:?}");
        // Closing writes what is drawn (a changed size included).
        b.layout.sizes.tree = Some(290.0);
        assert!(b.close_requested());
        assert_eq!(ModView::read(&maps, "p").panels.tree, Some(290.0));
        drop(b);
        // A panel never drawn open keeps its kept size.
        let mut c = app(&s);
        c.open("p", None).unwrap();
        c.layout.properties = false;
        for _ in 0..2 {
            frame_at(&mut c, 1600.0, 960.0);
        }
        c.save().unwrap();
        assert_eq!(ModView::read(&maps, "p").panels.properties, Some(251.0));
    }

    /// An older editor's files beside `map.obmap` move into `.editor/` when
    /// the mod is opened, and are used from there.
    #[test]
    fn old_editor_files_move_on_open() {
        let s = Scratch::new("editor-old-sidecars");
        let maps = s.path().join("maps");
        let m = MapMod { name: "Old".into(), ..Default::default() };
        save_mod(&maps, "old", &m).unwrap();
        let dir = maps.join("old");
        std::fs::write(dir.join(EDITOR_TOML), "region = \"L4RB\"\n").unwrap();
        std::fs::write(dir.join("tested.txt"), "dock 0000000000000001\n").unwrap();
        let mut unsaved = m.clone();
        unsaved.description = "unsaved".into();
        std::fs::write(dir.join(AUTOSAVE), unsaved.write()).unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options().write(true).open(dir.join(AUTOSAVE)).unwrap().set_modified(later).unwrap();
        let mut a = app(&s);
        a.open("old", None).unwrap();
        for name in [EDITOR_TOML, "tested.txt", AUTOSAVE] {
            assert!(!dir.join(name).exists() && store::editor_dir(&maps, "old").join(name).is_file(), "{name}");
        }
        assert_eq!(a.state.as_ref().unwrap().session.region, "L4RB", "the moved view is read");
        assert!(matches!(&a.dialog, Some(Dialog::Restore { old: Some(map), .. }) if *map == unsaved), "{:?}", a.dialog);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "map.obmap and .editor/");
    }

    /// One frame of the whole layout runs without a GPU (open and welcome).
    #[test]
    fn layout_runs_headless() {
        let s = Scratch::new("editor-layout");
        let mut a = app(&s);
        let raw = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
            ..Default::default()
        };
        let _ = a.frame(raw());
        a.new_mod("l", "Layout", "L4RA").unwrap();
        for _ in 0..2 {
            let out = a.frame(raw());
            assert!(!out.shapes.is_empty());
        }
        assert_eq!(a.title(), "Overbright Map Editor (preview) — Layout · L4RA");
    }

    /// The toolbar at every window size of the resolution matrix (in
    /// points: the sizes at display scale 1, 1.25, 1.5 and 2 down to the
    /// smallest window) and in every state: nothing cut off or on top of
    /// another item, the same buttons in the same order; the view keeps
    /// room for its look bar; the tree is a rail below [`WIDE`].
    #[test]
    fn toolbar_fits_everywhere_in_one_order() {
        use crate::editor::menu::{Action, Tool};
        let s = Scratch::new("editor-toolbar");
        let mut a = app(&s);
        a.new_mod("t", "A mod with a rather long name to show", "L4RA").unwrap();
        let sizes = [
            (960.0, 600.0),
            (1024.0, 768.0),
            (1280.0, 720.0),
            (1280.0, 800.0),
            (1280.0, 1024.0),
            (1366.0, 768.0),
            (1440.0, 900.0),
            (1536.0, 864.0),
            (1600.0, 900.0),
            (1600.0, 960.0),
            (1680.0, 1050.0),
            (1706.0, 960.0),
            (1920.0, 1080.0),
            (1920.0, 1200.0),
            (2560.0, 1080.0),
            (2560.0, 1440.0),
            (3440.0, 1440.0),
            (3840.0, 2160.0),
        ];
        let order = [
            "Select",
            "Move",
            "Rotate",
            "Snap",
            "Checkpoint",
            "Start",
            "Finish",
            "Grid",
            "AI line",
            "Undo",
            "Redo",
            "Save",
            "Simulate",
            "Drive here",
            "Test race",
        ];
        let mut race = crate::editor::validate::tests::sprint(&[(20.0, 0.0), (200.0, 0.0)]);
        race.name = "Casino sprint".into();
        for state in 0..4 {
            let st = a.state.as_mut().unwrap();
            match state {
                0 => {}
                1 => {
                    st.session.map.races = vec![race.clone()];
                    st.race = Some(0);
                    crate::editor::commit(st, "New race");
                    a.act(Action::Tool(Tool::Checkpoint));
                }
                2 => a.act(Action::Tool(Tool::Move)),
                _ => {
                    a.layout.tree = Some(true);
                    a.layout.properties = false;
                    a.layout.bottom = false;
                }
            }
            for (w, h) in sizes {
                let raw = || egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                    ..Default::default()
                };
                for _ in 0..3 {
                    let _ = a.frame(raw());
                }
                let fit = menu::toolbar_fit(&a.ctx).expect("a toolbar");
                assert_eq!(fit.problems(), Vec::<String>::new(), "{w}x{h}, state {state}: {}", layout_line(&a.ctx));
                let names: Vec<&str> = fit.names().into_iter().filter(|n| *n != "Race").collect();
                assert_eq!(names, order, "{w}x{h}, state {state}");
                assert!(
                    a.view_rect.width() >= crate::editor::viewport::LOOK_BAR_WIDTH + 20.0,
                    "{w}x{h}, state {state}: the view is {} points wide",
                    a.view_rect.width()
                );
                assert!(a.view_rect.height() >= 150.0, "{w}x{h}, state {state}: the view is {}", a.view_rect.height());
                if state < 3 {
                    assert_eq!(a.tree_rail, w < WIDE, "{w}x{h}");
                }
                assert!(layout_line(&a.ctx).starts_with("editor layout: toolbar fits"));
            }
        }
    }

    /// File ▸ Export proposes `<folder>.zip` in Overbright's exports folder, never in the home folder itself,
    /// and an export there makes the folder.
    #[test]
    fn export_proposes_the_exports_folder() {
        let s = Scratch::new("editor-export");
        let mut a = app(&s);
        a.new_mod("docks", "", "L4RA").unwrap();
        a.act(menu::Action::Export);
        let Some(Dialog::Export { path, .. }) = &a.dialog else { panic!("{:?}", a.dialog) };
        let proposed = PathBuf::from(path);
        assert_eq!(proposed, ob_core::platform::dirs::exports().join("docks.zip"));
        assert_ne!(proposed.parent(), ob_core::platform::dirs::home().as_deref(), "not the home folder");
        a.dialog = None;
        let to = s.path().join("exports").join("docks.zip");
        a.export(&to, false);
        assert!(to.is_file(), "the folder is made and the file written");
    }

    /// File ▸ Export as mod pack… proposes `<id>-1.0.0.obpk` in the exports folder and writes the pack there.
    #[test]
    fn export_as_mod_pack_writes_an_obpk() {
        let s = Scratch::new("editor-export-pack");
        let mut a = app(&s);
        a.new_mod("docks", "", "L4RA").unwrap();
        a.act(menu::Action::ExportPack);
        let Some(Dialog::ExportPack { path, .. }) = &a.dialog else { panic!("{:?}", a.dialog) };
        assert_eq!(PathBuf::from(path), ob_core::platform::dirs::exports().join("docks-1.0.0.obpk"));
        a.dialog = None;
        let to = s.path().join("exports").join("docks-1.0.0.obpk");
        a.export_pack(&to, false);
        assert!(to.is_file(), "the pack file is written");
    }

    /// Sharing while a test leaves props out asks first, only while the left-out set is non-empty; Share goes on
    /// to the export, and what is exported is the whole mod.
    #[test]
    fn sharing_asks_while_props_are_left_out_and_exports_the_whole_mod() {
        use ob_map::tools::map::ops::PropKey as Named;
        let s = Scratch::new("editor-leftout-ask");
        let mut a = app(&s);
        a.new_mod("docks", "", "L4RA").unwrap();
        let add = ob_map::tools::map::format::PropEdit::Add { section: None,
            id: "a1".into(),
            region: "L4RA".into(),
            solid: "XO_CONE_01".into(),
            position: glam::Vec3::ZERO,
            rotation: glam::Mat3::IDENTITY,
        };
        a.state.as_mut().unwrap().session.map.props.push(add);
        {
            let st = a.state.as_ref().unwrap();
            ob_map::tools::map::store::save(&st.maps, &st.session.folder, &st.session.map).unwrap();
        }
        for pack in [false, true] {
            let act = if pack { menu::Action::ExportPack } else { menu::Action::Export };
            a.act(act.clone());
            assert!(matches!(a.dialog, Some(Dialog::Export { .. } | Dialog::ExportPack { .. })), "no question when nothing is left out");
            a.dialog = None;
            a.state.as_mut().unwrap().left_out = vec![Named::Added("a1".into())];
            a.act(act);
            assert!(matches!(a.dialog, Some(Dialog::LeftOut { n: 1, pack: p }) if p == pack), "{:?}", a.dialog);
            assert_eq!(words::left_out_line(1), "1 prop is left out of the running test. They stay in what you share.");
            a.open_export(pack);
            assert!(matches!(a.dialog, Some(Dialog::Export { .. } | Dialog::ExportPack { .. })), "Share goes on");
            a.dialog = None;
            a.state.as_mut().unwrap().left_out.clear();
        }
        a.state.as_mut().unwrap().left_out = vec![Named::Added("a1".into())];
        let to = s.path().join("exports").join("docks.zip");
        a.export(&to, false);
        assert!(to.is_file());
        let imported = s.path().join("again");
        ob_map::tools::map::store::import(&imported, &to).unwrap();
        let m = ob_map::tools::map::store::read_file(&imported.join("docks").join(ob_map::tools::map::store::FILE)).unwrap();
        assert_eq!(m.props.len(), 1, "the left-out prop is in what was shared");
    }
}

/// The test focus the Race ▸ Test car and clock dialog's two fields name (each empty: the game's own).
pub fn parse_focus(car: &str, clock: &str) -> Result<ob_map::tools::map::link::Focus, String> {
    let (car, clock) = (car.trim(), clock.trim());
    let f = ob_map::tools::map::link::Focus {
        car: (!car.is_empty()).then(|| car.to_string()),
        clock: if clock.is_empty() { None } else { Some(clock.parse::<f32>().map_err(|_| format!("`{clock}` is not a number of seconds"))?) },
    };
    if !f.car.as_deref().is_none_or(ob_map::tools::map::link::valid_car) {
        return Err("A car name has letters, digits, - and _ only (like 240SX)".into());
    }
    if !f.valid() {
        return Err(format!("The clock is 1 to {} seconds", ob_map::tools::map::link::MAX_CLOCK));
    }
    Ok(f)
}

/// The text of a list that could not be followed, so the failure is told once and not at every tick.
#[derive(Default)]
struct Failed(Option<Option<String>>);

impl Failed {
    /// Whether `text` is not the one that failed (it is tried, and told when it fails again).
    fn is_new(&self, text: Option<&str>) -> bool {
        self.0.as_ref().is_none_or(|f| f.as_deref() != text)
    }
    fn remember(&mut self, text: Option<&str>) {
        self.0 = Some(text.map(str::to_string));
    }
}

#[cfg(test)]
mod failed_tests {
    use super::Failed;

    #[test]
    fn a_failed_text_is_told_once_and_a_changed_text_is_tried_again() {
        let mut f = Failed::default();
        assert!(f.is_new(Some("bad")));
        f.remember(Some("bad"));
        for _ in 0..3 {
            assert!(!f.is_new(Some("bad")), "the same text is not tried and told again");
        }
        assert!(f.is_new(Some("fixed")));
        assert!(f.is_new(None));
        f.remember(None);
        assert!(!f.is_new(None));
    }
}
