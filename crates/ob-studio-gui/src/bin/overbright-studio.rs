//! `overbright-studio`: Overbright Studio's window (src/studio/, docs/modding/studio.md), a preview: the shell
//! with Home, and the map editor as its World and Races workspaces. The game folder is `NFSU2_ROOT`, else the one the launcher kept.
//!
//! ```text
//! overbright-studio [--mod <name|folder>] [--region <code>] [--maps <dir>]  the window, with that mod open (its folder name in the
//!                                                        mods folder, or its folder's path)
//! overbright-studio --shot out.png [--size WxH] [--scale F] [--mod <folder>] [--maps <dir>]
//!                   [--workspace home|world|races|looks|browser|runs|hud|bench|cars|career|mod|settings|changes|data|agents|automation|conflicts|extensions|saves|live] [--input mouse|keyboard|xbox|playstation|deck]
//!                   [--focus rail|address|toolbar|left|view|right|bottom] [--drawer] [--access high-contrast,reduced-motion,perf,ui=150] [--files] [--warning] [--find] [--address]
//!                   [--run NAME] [--compare NAME] [--car ID] [--at SECONDS] [--dyno CAR]
//!                   [--bench-view turntable|launch|dyno|compare|runs|find] [--bench-car CAR] [--bench-with CAR] [--bench-go prove|find]
//!                   [--select N] [--preview N] [--collision off|invisible|all] [--districts] [--district N] [--roads] [--road KEY] [--search WORDS] [--kind models|textures|sounds|strings|engines (Browser) | career|placement|race|car|part|preset|event|stage|... (Data)] [--row N] [--places] [--keys N [--keys-clash]] [--job WORDS] [--right-tab inspector|history|help|browser|agents] [--bottom-tab agents] [--install-from PATH] [--live-fixture FILE] [--live-servers FILE] [--live-view servers|add-local|add-ssh|add-key] [--live-tab overview|players|cases|audit] [--live-case N] [--live-panel kick|mute|unmute|ban[:N]] [--editor-tab telemetry|performance|difference] [--tool select|move|rotate|checkpoint|start|finish|grid] [--view 3d|street|whole|top] [--light work|game] [--tab browser|validation|race|simulate|log] [--lamp ID] [--added ID] [--sim stream.txt[,more.txt…][@seconds[:car[:chase]]]] [--hover simulate|drive-here|test-race] [--dialog how-to-test|controls] [--camera x,y,z[,yaw,pitch]] [--shading game|textured|unlit|vertex|wire] [--popout runs|log|browser|view] [--open-row] [--new-mod NAME] [--import FILE] [--import FILE] [--add-language NAME | --add-string LABEL (with --kind strings)]
//!                                   the whole window drawn off-screen into a PNG (no window)
//! ```
//! A `--shot` prints one line "studio layout: fits …" or "studio layout: clipped: …" (the clip and overlap check).

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context as _, Result, bail};
use ob_render::render::Gpu;
use ob_look::legends::InputKind;
use ob_studio_gui::editor::app::App;
use ob_studio_gui::studio::focus::RightTab;
use ob_studio_gui::studio::nav::{Area, Pad};
use ob_studio_gui::studio::windows::{Dock as PopDock, Monitor, Placement, Windows};
use ob_studio_gui::studio::workspace::Workspace;
use egui_winit::accesskit_winit;
use ob_studio_gui::studio::{Studio, layout, shot, words};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

const USAGE: &str = "usage: overbright-studio [--mod <folder>] [--region <code>] [--maps <dir>]\n       overbright-studio --shot out.png [--size WxH] [--scale F] [--mod <folder>] [--maps <dir>] [--workspace home|world|races|looks|browser|runs|hud|bench|cars|career|mod|settings|changes|data|agents|automation|conflicts|extensions|saves|live] [--input mouse|keyboard|xbox|playstation|deck] [--focus rail|address|toolbar|left|view|right|bottom] [--drawer] [--access high-contrast,reduced-motion,perf,ui=150] [--files] [--warning] [--find] [--address] [--select N] [--preview N] [--row N] [--places] [--keys N [--keys-clash]] [--keys N [--keys-clash]] [--job WORDS] [--right-tab inspector|history|help|browser|agents] [--bottom-tab agents] [--install-from PATH] [--live-fixture FILE] [--live-servers FILE] [--live-view servers|add-local|add-ssh|add-key] [--live-tab overview|players|cases|audit] [--live-case N] [--live-panel kick|mute|unmute|ban[:N]] [--saves-profiles DIR] [--saves-work DIR] [--saves-open NAME] [--saves-section career|cars|unlocks|stats|settings|compare] [--saves-edit FIELD=VALUE] [--saves-against profile|backup|NAME] [--saves-apply] [--saves-last] [--open-row] [--new-mod NAME] [--import FILE] [--import FILE] [--add-language NAME] [--add-string LABEL] [--engine-use RECORDING [--engine-car CAR]] [--engine-add FILE] [--tutorial 1-6] [--race-tutorial 1-7] [--dyno CAR] [--bench-view turntable|launch|dyno|compare|runs|find] [--bench-car CAR] [--bench-with CAR] [--bench-go prove|find]";

#[derive(Default)]
struct Cli {
    folder: Option<String>,
    maps: Option<PathBuf>,
    shot: Option<PathBuf>,
    size: Option<(u32, u32)>,
    scale: Option<f32>,
    workspace: Option<Workspace>,
    input: Option<InputKind>,
    focus: Option<Area>,
    drawer: bool,
    /// The window's accessibility choices for this picture, `high-contrast,reduced-motion,perf,ui=150` (a `--shot`;
    /// the saved settings are not touched).
    access: Option<String>,
    /// The Mod page: its Files fold open (`--files`), the warning before exporting textures from the original
    /// game's pixels up (`--warning`).
    files: bool,
    warning: bool,
    /// Automation: Enter on the focused row (`--row`), so the form editor shows (a `--shot`).
    open_row: bool,
    find: bool,
    address: bool,
    /// The placement selected in World; on Changes, the focused value row (a `--shot`).
    select: Option<usize>,
    /// The Changes row whose change World or Races draws against the original (a `--shot`).
    preview: Option<usize>,
    /// The Browser's search text and kind (a `--shot`).
    search: Option<String>,
    collision: Option<ob_studio_gui::editor::collision::Show>,
    kind: Option<String>,
    dyno: Option<String>,
    /// The Bench's view, car and the car it is compared with (a `--shot`).
    bench_view: Option<String>,
    bench_car: Option<String>,
    bench_with: Option<String>,
    bench_go: Option<String>,
    /// Runs: the run opened, the run compared with it, the car whose telemetry shows, the time shown (a `--shot`).
    run: Option<String>,
    compare: Option<String>,
    car: Option<u32>,
    at: Option<f32>,
    /// The New mod dialog open with this name typed (a `--shot`).
    new_mod: Option<String>,
    import: Option<String>,
    /// The Strings tab's Add language (the name typed) or Add string (the label typed) dialog open (a `--shot`).
    add_language: Option<String>,
    add_string: Option<String>,
    /// The Engine sounds dialogs open (a `--shot`): Use for a car on this recording (`--engine-car` typed), or Add a recording (`--engine-add` the file typed).
    engine_use: Option<String>,
    engine_car: Option<String>,
    engine_add: Option<String>,
    /// The Mod media chip's Add a file dialog open (a `--shot`), with this file typed; `--media-kind sound|speech|movie` and `--media-place` (bank, entry, record or name, separated by commas) fill the rest.
    media_add: Option<String>,
    media_kind: Option<String>,
    media_place: Option<String>,
    /// The first tutorial ("Your first mod") at this step (1 … 5, 6: the last card) on the open mod (a `--shot`).
    tutorial: Option<usize>,
    /// The race tutorial at this step (1 … 6, 7: the last card) on the open mod (a `--shot`).
    race_tutorial: Option<usize>,
    /// The focused area's control at this index (`--row`, a `--shot`).
    row: Option<usize>,
    /// The places under ← open, after a walk through World and Mod (a `--shot`).
    places: bool,
    /// Settings with the keys and pads section open at this row, with a clash shown (`--keys [N] [--keys-clash]`; a `--shot`).
    keys: Option<usize>,
    keys_clash: bool,
    /// A running job's words (as a test run says them; a `--shot`).
    job: Option<String>,
    /// The right dock's tab (`--right-tab inspector|history|help|browser`, a `--shot`).
    right_tab: Option<RightTab>,
    /// The bottom dock's tab shown (`--bottom-tab agents`, a `--shot`).
    bottom_tab_agents: bool,
    /// The Extensions page with the install dialog for this folder or .zip (a `--shot`).
    install_from: Option<String>,
    /// The Saves page: the folder of profiles to read, the folder for copies, the profile to open a copy of, the
    /// part shown and the edits typed as `field=value` (`--saves-profiles`, `--saves-work`, `--saves-open`,
    /// `--saves-section`, `--saves-edit`, a `--shot`).
    saves_profiles: Option<String>,
    /// The Live page: a recorded fixture to draw from, the file of saved servers to use, and a view (`--live-fixture`,
    /// `--live-servers`, `--live-view`, a `--shot`).
    live_fixture: Option<String>,
    live_servers: Option<String>,
    live_view: Option<String>,
    /// The Live page's tab, an open case (its number in the list), and an open action panel (`kick|mute|unmute|ban`
    /// for the first player, or the open case; `kick:N` for player N), as a picture asks.
    live_tab: Option<String>,
    live_case: Option<usize>,
    live_panel: Option<String>,
    saves_work: Option<String>,
    saves_open: Option<String>,
    saves_section: Option<String>,
    /// What the Compare part compares with (`--saves-against`, a `--shot`): profile, backup or another profile or copy.
    saves_against: Option<String>,
    saves_edit: Vec<String>,
    /// Apply the draft after the edits, so the page shows the apply summary (`--saves-apply`, a `--shot`).
    saves_apply: bool,
    /// Put the focus on the Saves page's last row, so the page is scrolled to it (`--saves-last`, a `--shot`).
    saves_last: bool,
    /// Runs: the bottom tab shown (`--editor-tab telemetry|performance|difference`, a `--shot`).
    editor_tab: Option<String>,
    /// The map editor's own shot options, as the editor reads them (`--tool`, `--view`, `--light`, `--tab`, `--sim`,
    /// `--hover`, `--dialog`, `--camera` with their values), for World and Races.
    editor_view: Vec<String>,
    /// The region the mod opens on (`--region L4RA`), else the mod's own.
    region: Option<String>,
    /// The 3D view's shading mode (`--shading game|textured|unlit|vertex|wire`, a `--shot`).
    shading: Option<ob_studio_gui::studio::windows::Shade>,
    /// The shot is of this pop-out's window (`--popout runs|log|browser|view`).
    popout: Option<PopDock>,
}

fn parse(args: impl Iterator<Item = String>) -> Result<Cli> {
    let mut c = Cli::default();
    let mut it = args;
    while let Some(a) = it.next() {
        let mut val = |name: &str| it.next().with_context(|| format!("{name} needs a value\n{USAGE}"));
        match a.as_str() {
            "--mod" => c.folder = Some(val("--mod")?),
            "--region" => {
                let r = val("--region")?.to_ascii_uppercase();
                anyhow::ensure!(ob_map::tools::map::format::valid_region(&r), "--region: `{r}` is not a region code (as L4RA)");
                c.region = Some(r);
            }
            "--maps" => c.maps = Some(PathBuf::from(val("--maps")?)),
            "--shot" => c.shot = Some(PathBuf::from(val("--shot")?)),
            "--size" => {
                let v = val("--size")?;
                let (w, h) = v.split_once('x').context("--size: WxH")?;
                c.size = Some((w.parse()?, h.parse()?));
            }
            "--scale" => c.scale = Some(val("--scale")?.parse()?),
            "--workspace" => {
                let v = val("--workspace")?;
                c.workspace = Some(
                    Workspace::ALL
                        .into_iter()
                        .chain(Workspace::PAGES)
                        .find(|w| w.name().eq_ignore_ascii_case(&v))
                        .with_context(|| format!("--workspace {v}?"))?,
                );
            }
            "--input" => {
                c.input = Some(match val("--input")?.as_str() {
                    "mouse" => InputKind::Mouse,
                    "keyboard" => InputKind::Keyboard,
                    "xbox" => InputKind::Xbox,
                    "playstation" => InputKind::PlayStation,
                    "deck" => InputKind::Deck,
                    v => bail!("--input {v}?"),
                })
            }
            "--focus" => {
                let v = val("--focus")?;
                c.focus = Some(
                    Area::ALL
                        .into_iter()
                        .find(|a| a.name().to_ascii_lowercase().starts_with(&v))
                        .with_context(|| format!("--focus {v}?"))?,
                );
            }
            "--drawer" => c.drawer = true,
            "--access" => c.access = Some(val("--access")?),
            "--row" => c.row = Some(val("--row")?.parse()?),
            "--dyno" => c.dyno = Some(val("--dyno")?),
            "--bench-view" => c.bench_view = Some(val("--bench-view")?),
            "--bench-car" => c.bench_car = Some(val("--bench-car")?),
            "--bench-with" => c.bench_with = Some(val("--bench-with")?),
            "--bench-go" => c.bench_go = Some(val("--bench-go")?),
            "--places" => c.places = true,
            "--keys" => c.keys = Some(val("--keys")?.parse()?),
            "--keys-clash" => c.keys_clash = true,
            "--tool" => c.editor_view.extend(["--tool".to_string(), val("--tool")?]),
            "--view" => c.editor_view.extend(["--view".to_string(), val("--view")?]),
            "--light" => c.editor_view.extend(["--light".to_string(), val("--light")?]),
            "--tab" => c.editor_view.extend(["--tab".to_string(), val("--tab")?]),
            "--lamp" => c.editor_view.extend(["--lamp".to_string(), val("--lamp")?]),
            "--added" => c.editor_view.extend(["--added".to_string(), val("--added")?]),
            "--sim" => c.editor_view.extend(["--sim".to_string(), val("--sim")?]),
            "--hover" => c.editor_view.extend(["--hover".to_string(), val("--hover")?]),
            "--dialog" => c.editor_view.extend(["--dialog".to_string(), val("--dialog")?]),
            "--camera" => c.editor_view.extend(["--camera".to_string(), val("--camera")?]),
            "--districts" => c.editor_view.push("--districts".to_string()),
            "--district" => c.editor_view.extend(["--district".to_string(), val("--district")?]),
            "--roads" => c.editor_view.push("--roads".to_string()),
            "--road" => c.editor_view.extend(["--road".to_string(), val("--road")?]),
            "--editor-tab" => c.editor_tab = Some(val("--editor-tab")?),
            "--job" => c.job = Some(val("--job")?),
            "--right-tab" => {
                c.right_tab = Some(match val("--right-tab")?.as_str() {
                    "inspector" => RightTab::Inspector,
                    "history" => RightTab::History,
                    "help" => RightTab::Help,
                    "browser" => RightTab::Browser,
                    "agents" => RightTab::Agents,
                    v => bail!("--right-tab {v}?"),
                })
            }
            "--install-from" => c.install_from = Some(val("--install-from")?),
            "--live-fixture" => c.live_fixture = Some(val("--live-fixture")?),
            "--live-servers" => c.live_servers = Some(val("--live-servers")?),
            "--live-view" => c.live_view = Some(val("--live-view")?),
            "--live-tab" => c.live_tab = Some(val("--live-tab")?),
            "--live-case" => c.live_case = Some(val("--live-case")?.parse()?),
            "--live-panel" => c.live_panel = Some(val("--live-panel")?),
            "--saves-profiles" => c.saves_profiles = Some(val("--saves-profiles")?),
            "--saves-work" => c.saves_work = Some(val("--saves-work")?),
            "--saves-open" => c.saves_open = Some(val("--saves-open")?),
            "--saves-section" => c.saves_section = Some(val("--saves-section")?),
            "--saves-against" => c.saves_against = Some(val("--saves-against")?),
            "--saves-edit" => c.saves_edit.push(val("--saves-edit")?),
            "--saves-apply" => c.saves_apply = true,
            "--saves-last" => c.saves_last = true,
            "--bottom-tab" => match val("--bottom-tab")?.as_str() {
                "agents" => c.bottom_tab_agents = true,
                v => bail!("--bottom-tab {v}?"),
            },
            "--shading" => {
                let v = val("--shading")?;
                c.shading = Some(ob_studio_gui::studio::windows::Shade::from_key(&v).with_context(|| format!("--shading {v}?"))?);
            }
            "--popout" => {
                let v = val("--popout")?;
                c.popout = Some(PopDock::from_key(&v).with_context(|| format!("--popout {v}?"))?);
            }
            "--files" => c.files = true,
            "--warning" => c.warning = true,
            "--open-row" => c.open_row = true,
            "--find" => c.find = true,
            "--address" => c.address = true,
            "--select" => c.select = Some(val("--select")?.parse()?),
            "--preview" => c.preview = Some(val("--preview")?.parse()?),
            "--collision" => {
                let v = val("--collision")?;
                c.collision = Some(
                    ob_studio_gui::editor::collision::Show::parse(&v.to_ascii_lowercase())
                        .with_context(|| format!("--collision {v}? (off, invisible or all)"))?,
                );
            }
            "--search" => c.search = Some(val("--search")?),
            "--kind" => c.kind = Some(val("--kind")?),
            "--run" => c.run = Some(val("--run")?),
            "--compare" => c.compare = Some(val("--compare")?),
            "--car" => c.car = Some(val("--car")?.parse()?),
            "--at" => c.at = Some(val("--at")?.parse()?),
            "--new-mod" => c.new_mod = Some(val("--new-mod")?),
            "--import" => c.import = Some(val("--import")?),
            "--add-language" => c.add_language = Some(val("--add-language")?),
            "--add-string" => c.add_string = Some(val("--add-string")?),
            "--engine-use" => c.engine_use = Some(val("--engine-use")?),
            "--engine-car" => c.engine_car = Some(val("--engine-car")?),
            "--engine-add" => c.engine_add = Some(val("--engine-add")?),
            "--media-add" => c.media_add = Some(val("--media-add")?),
            "--media-kind" => c.media_kind = Some(val("--media-kind")?),
            "--media-place" => c.media_place = Some(val("--media-place")?),
            "--race-tutorial" => {
                let n: usize = val("--race-tutorial")?.parse()?;
                if !(1..=7).contains(&n) {
                    bail!("--race-tutorial: 1 … 7");
                }
                c.race_tutorial = Some(n);
            }
            "--tutorial" => {
                let n: usize = val("--tutorial")?.parse()?;
                if !(1..=6).contains(&n) {
                    bail!("--tutorial: 1 … 6");
                }
                c.tutorial = Some(n);
            }
            "--version" => {}
            other => bail!("unknown argument {other}\n{USAGE}"),
        }
    }
    Ok(c)
}

fn game_root() -> PathBuf {
    ob_assets::qol::setup::game_root().unwrap_or_else(|| PathBuf::from("."))
}

/// Studio on the mods folder, with the map editor hosted on the same egui context. `--mod` takes a mod's folder
/// name or the path of its folder; one that is neither, or does not read, is an error, not a window with no mod.
fn new_studio(cli: &Cli) -> Result<Studio> {
    let mut maps = cli.maps.clone().unwrap_or_else(ob_map::tools::map::store::maps_dir);
    let mut folder = None;
    if let Some(arg) = cli.folder.as_deref() {
        let (m, f) = ob_studio_gui::studio::home::find_mod(&maps, arg).map_err(anyhow::Error::msg)?;
        maps = m;
        folder = Some(f);
    }
    let mut s = Studio::new(maps.clone(), folder.as_deref());
    // The words in the game's language, from the mod packs that are on (docs/modding/translations.md); English
    // (no table) when the game folder is not known or no pack brings the language.
    if let Some(root) = ob_assets::qol::setup::game_root() {
        ob_studio_gui::studio::words::install_language(&ob_assets::qol::setup::language_in_use(&root));
    }
    if let Some(f) = &folder
        && s.open.is_none()
    {
        let why = ob_studio_gui::studio::home::summary(&maps, f).err().map_or_else(String::new, |e| format!(": {e:#}"));
        bail!("the mod {f} in {} does not read{why}", maps.display());
    }
    // The same asset layer as the game's (`NFSU2_BASE`, default the active base set): World reads the collision, and
    // what else a graduated unit holds as open files, from the player's own copy; with none it reads the game folder.
    if ob_core::game_fs::mounted().is_none() {
        ob_assets::asset_layer::mount_from_env(&game_root());
    }
    let editor = App::new_in(
        s.ctx.clone(),
        game_root(),
        maps,
        Box::new(|root, region| ob_assets::world::World::load(root, region)),
    );
    s.attach_editor(editor);
    if let Some(r) = &cli.region {
        s.set_open_region(r);
    }
    ob_studio_gui::editor::weak::load();
    ob_studio_gui::studio::access::load();
    ob_studio_gui::studio::access::apply(&s.ctx);
    // OB_STUDIO_WEAK=auto|full|weak overrides the saved choice for this run (shots, testing).
    if let Some(p) = std::env::var("OB_STUDIO_WEAK").ok().and_then(|v| ob_studio_gui::editor::weak::Pref::parse(&v)) {
        ob_studio_gui::editor::weak::set_pref(p);
    }
    Ok(s)
}

fn main() -> ExitCode {
    // A portable install keeps the driver's shader caches in its data folder too, as the game does
    // (`platform::dirs::driver_cache_vars`; nothing otherwise).
    let portable = ob_core::platform::dirs::portable_base();
    for (name, dir) in ob_core::platform::dirs::driver_cache_vars(
        ob_core::platform::dirs::Os::CURRENT,
        &|n: &str| std::env::var_os(n),
        portable.as_deref(),
    ) {
        // SAFETY: set before any thread is started.
        unsafe { std::env::set_var(name, dir) };
    }
    ob_core::console::attach();
    let logger = || env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"));
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("{} studio (preview)", ob_core::build_info::version_line());
        return ExitCode::SUCCESS;
    }
    let cli = match parse(std::env::args().skip(1)) {
        Ok(c) => c,
        Err(e) => {
            let _ = logger().try_init();
            ob_core::console::fatal(&format!("{e:#}"));
            return ExitCode::from(2);
        }
    };
    // A window run keeps a log and a note that goes with a clean end (the launcher shows its crash report
    // window for a note left behind); a picture does neither.
    if cli.shot.is_none() {
        let inner = logger().build();
        let filter = inner.filter();
        ob_core::studio_run::begin("Overbright Studio", Box::new(inner), filter);
    } else {
        let _ = logger().try_init();
    }
    let r = if cli.shot.is_some() { run_shot(&cli) } else { window(cli) };
    // Whatever returns here is an end the program chose (a quit, or an error it tells the player).
    ob_core::studio_run::finish();
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            ob_core::console::fatal(&format!("overbright-studio: {e:#}"));
            ExitCode::FAILURE
        }
    }
}

/// The Data page's tab a `--kind` names: a kind (`event`), a tab as the page shows it (`Props`, `Preset cars`, `Stages`) or
/// `career` (its first tab). Anything else is an error that lists what is taken.
fn data_kind(k: &str) -> Result<&'static str> {
    let want = k.trim().to_lowercase();
    let kinds = ob_studio::data::all_kinds();
    if want == "career" {
        return Ok(ob_studio::records::CAREER_KINDS[0]);
    }
    kinds
        .iter()
        .copied()
        .find(|x| *x == k || ob_studio_gui::studio::data::kind_name(x).to_lowercase() == want)
        .ok_or_else(|| {
            let tabs: Vec<String> = kinds.iter().map(|x| format!("{x} ({})", ob_studio_gui::studio::data::kind_name(x))).collect();
            anyhow::anyhow!("--kind {k}: not a Data tab; one of career, {}", tabs.join(", "))
        })
}

fn run_shot(cli: &Cli) -> Result<()> {
    let out = cli.shot.clone().context("--shot needs a path")?;
    let size = cli.size.unwrap_or((1920, 1080));
    let scale = cli.scale.unwrap_or_else(|| ob_studio_gui::studio::access::ui_scale(size.0, size.1));
    let mut s = new_studio(cli)?;
    if let Some(list) = &cli.access {
        use ob_studio_gui::studio::access;
        for w in list.split(',').map(str::trim).filter(|w| !w.is_empty()) {
            match w {
                "high-contrast" => access::set_high_contrast(true),
                "reduced-motion" => access::set_reduced_motion(true),
                "perf" => access::set_perf_overlay(true),
                _ => match w.strip_prefix("ui=").and_then(access::UiSize::parse) {
                    Some(u) => access::set_ui_size(u),
                    None => bail!("--access {w}?"),
                },
            }
        }
        access::apply(&s.ctx);
    }
    if cli.places {
        use ob_studio_gui::studio::nav::Command;
        s.command(Command::Workspace(Workspace::World), None);
        s.command(Command::Workspace(Workspace::Mod), None);
        s.nav.mouse();
        s.places_menu = true;
    }
    if let Some(row) = cli.keys {
        s.settings.in_keys = true;
        s.settings.keys.row = row;
        if cli.keys_clash {
            // Test taking Find's key: the banner shows what it meets (nothing is saved).
            s.settings.keys.capture = Some(ob_studio_gui::studio::keys_page::Capture { id: "test".into(), pad: false });
            s.settings.keys.capture_key(ob_studio_gui::studio::nav::Key { key: egui::Key::K, ctrl: true, shift: false, alt: false });
        }
    }
    if let Some(j) = &cli.job {
        ob_studio_gui::editor::testplay::set_strip(&s.ctx, Some(j.clone()));
    }
    if let Some(w) = cli.workspace {
        s.nav.workspace = w;
        if w == Workspace::Changes {
            let folder = s.open_mod().map(|m| m.folder.clone());
            s.changes.ensure(folder.as_deref());
        }
        if w == Workspace::Data {
            let folder = s.open_mod().map(|m| m.folder.clone());
            s.changes.ensure(folder.as_deref());
            s.data_enter();
            // `--kind placement|race|car|part|preset`: the Data page's tab.
            s.data.kind_pick = cli.kind.as_deref().map(data_kind).transpose()?;
            // `--dyno CAR` (with `--kind car`): the Cars table's Dyno view on that car.
            s.data.dyno_open = cli.dyno.clone();
        }
        if w == Workspace::Agents {
            let folder = s.open_mod().map(|m| m.folder.clone());
            s.agents.load(folder.as_deref());
        }
        if matches!(w, Workspace::Conflicts | Workspace::Extensions) {
            let folder = s.open_mod().map(|m| m.folder.clone());
            s.load_lists(folder.as_deref());
            if let Some(from) = &cli.install_from {
                s.extensions.show_install(from);
            }
        }
        if w == Workspace::Live {
            // A picture never reads the player's own list of servers: a file is given, or the list is empty.
            match &cli.live_servers {
                Some(f) => s.live.live.set_file(f.into()),
                None => s.live.live.set_file(std::env::temp_dir().join(format!("ob-live-none-{}.toml", std::process::id()))),
            }
            if let Some(f) = &cli.live_fixture {
                s.live.live.load_fixture(std::path::Path::new(f)).map_err(anyhow::Error::msg)?;
            }
            match cli.live_view.as_deref() {
                None => {}
                Some("servers") => s.live.live.servers_open = true,
                Some(v @ ("add-local" | "add-ssh" | "add-key")) => {
                    use ob_studio_gui::studio::live::WayKind;
                    let way = match v {
                        "add-local" => WayKind::Local,
                        "add-ssh" => WayKind::Ssh,
                        _ => WayKind::Key,
                    };
                    s.live_form = Some(ob_studio_gui::studio::live_form::Dialog::new(way, s.live.live.store.servers.clone()));
                }
                Some(v) => bail!("--live-view {v}?"),
            }
            if let Some(t) = &cli.live_tab {
                use ob_studio_gui::studio::live::Tab;
                let tab = match t.as_str() {
                    "overview" => Tab::Overview,
                    "players" => Tab::Players,
                    "cases" => Tab::Cases,
                    "audit" => Tab::Audit,
                    v => bail!("--live-tab {v}?"),
                };
                s.live.live.tab = Tab::ALL.iter().position(|x| *x == tab).unwrap_or(0);
            }
            if let Some(i) = cli.live_case {
                s.live.live.poll();
                if let Some(id) = s.live.live.nth_case(i) {
                    let _ = s.live.live.activate(id, 0);
                }
            }
            if let Some(p) = &cli.live_panel {
                use ob_studio_gui::studio::live::{Id, Tab};
                let (kind, n) = p.split_once(':').map_or((p.as_str(), 0), |(k, n)| (k, n.parse().unwrap_or(0)));
                let k = match kind {
                    "kick" => 0,
                    "mute" | "unmute" => 1,
                    "ban" => 2,
                    v => bail!("--live-panel {v}?"),
                };
                s.live.live.poll();
                if s.live.live.tab == Tab::ALL.iter().position(|x| *x == Tab::Cases).unwrap_or(2) {
                    s.live.live.open_panel_on(Id::CaseAct, k);
                } else if let Some(id) = s.live.live.nth_player(n) {
                    s.live.live.open_panel_on(id, k);
                }
            }
        }
        if w == Workspace::Saves {
            if let (Some(p), Some(d)) = (&cli.saves_profiles, &cli.saves_work) {
                s.saves.saves.set_roots(p.into(), d.into());
                // Car names and the part picker from NFSU2_ROOT only (never the kept game folder), so a shot is
                // the same on every machine that gives the same game.
                s.saves.saves.set_game(std::env::var_os("NFSU2_ROOT").filter(|v| !v.is_empty()).map(Into::into));
            }
            if let Some(n) = &cli.saves_open {
                s.saves.saves.open_named(n)?;
            }
            for e in &cli.saves_edit {
                s.saves.saves.edit_text(e)?;
            }
            if let Some(a) = &cli.saves_against {
                s.saves.saves.set_against_named(a)?;
            }
            if let Some(sec) = &cli.saves_section {
                s.saves.saves.set_section_named(sec)?;
                // The first row of the part (the parts picker on Cars), so the page scrolls to it; after the edits,
                // which put the Draft row above it.
                use ob_studio_gui::studio::saves::Id;
                let rows = s.saves.lines();
                let at = rows
                    .iter()
                    .position(|l| matches!(l, ob_studio_gui::studio::lists::Line::Save(Id::PickPart(_))))
                    .or_else(|| rows.iter().position(|l| matches!(l, ob_studio_gui::studio::lists::Line::Save(Id::PickCar(_)))).filter(|_| sec.as_str() == "cars"))
                    .or_else(|| rows.iter().position(|l| matches!(l, ob_studio_gui::studio::lists::Line::Save(Id::Edit(_) | Id::Part(_) | Id::CompareWith | Id::Against))));
                s.saves.focus = at.unwrap_or(s.saves.focus);
            }
            if cli.saves_last {
                s.saves.step_focus(10_000);
            }
            if cli.saves_apply
                && let ob_studio_gui::studio::saves::Act::Note(n) = s.saves.saves.activate(ob_studio_gui::studio::saves::Id::Draft, 0)
            {
                s.saves.note = n;
            }
        }
        if w == Workspace::Automation {
            let folder = s.open_mod().map(|m| m.folder.clone());
            s.automation.load(folder.as_deref());
        }
        if w == Workspace::Mod {
            let folder = s.open_mod().map(|m| m.folder.clone());
            s.mod_page.load(folder.as_deref());
            s.mod_page.files_open = cli.files;
            s.mod_page.confirm = cli.warning;
        }
    }
    if let Some(n) = cli.race_tutorial {
        use ob_studio_gui::studio::guide::{Guide, Tutorial};
        let ws = s.nav.workspace;
        s.start_tutorial(Tutorial::FirstRace);
        let folder = s.open_mod().map(|m| m.folder.clone());
        // The steps' own buttons up to step n (in Races: the race made, its start and points placed as they do).
        if let Some(g) = s.guide.as_mut() {
            g.made = folder;
        }
        s.nav.workspace = ws;
        if ws == Workspace::Races {
            for k in 2..n.min(5) {
                if let Some(g) = s.guide.as_mut() {
                    g.step = Guide::step_at(Tutorial::FirstRace, k);
                }
                s.guide_main();
                shot::frames(&mut s, size, scale, 3);
            }
        }
        if let Some(g) = s.guide.as_mut() {
            g.step = Guide::step_at(Tutorial::FirstRace, n);
        }
    }
    if let Some(n) = cli.tutorial {
        use ob_studio_gui::studio::guide::{Guide, Step, Tutorial};
        let ws = s.nav.workspace;
        s.start_tutorial(Tutorial::FirstMod);
        let folder = s.open_mod().map(|m| m.folder.clone());
        if let Some(g) = s.guide.as_mut() {
            g.made = folder;
            g.step = Guide::step_at(Tutorial::FirstMod, n);
        }
        s.nav.workspace = ws;
        // Past Go to a street in World: Take me there, as the step's button does.
        if n >= 3 && ws == Workspace::World {
            if let Some(g) = s.guide.as_mut() {
                g.step = Step::GoToStreet;
            }
            s.guide_main();
            shot::frames(&mut s, size, scale, 2);
            if let Some(g) = s.guide.as_mut() {
                g.step = Guide::step_at(Tutorial::FirstMod, n);
            }
        }
    }
    if let Some(i) = cli.input {
        s.nav.input = i;
    }
    if let Some(m) = cli.shading {
        s.set_shade(m);
    }
    s.shot_popout = cli.popout;
    if let Some(a) = cli.focus {
        s.nav.area = a;
    }
    s.nav.drawer_open = cli.drawer;
    if let Some(t) = cli.right_tab {
        s.right_tab = t;
    }
    if cli.bottom_tab_agents {
        s.bottom_tab = ob_studio_gui::studio::shell::BottomTab::Agents;
    }
    if let Some(i) = cli.row {
        // One frame draws the area's controls, then the focus on the one asked for.
        shot::frames(&mut s, size, scale, 1);
        if s.nav.workspace == Workspace::Automation {
            s.automation.focus = i;
            if cli.open_row {
                let _ = s.automation.activate();
            }
        }
        if let Some(a) = cli.focus {
            s.spots.set(a, i);
        }
    }
    if let Some(i) = cli.preview {
        // The Changes row's Show: World or Races with the change drawn against the original, and frames for the
        // mod to open and the pin to publish.
        s.preview_row(i).map_err(anyhow::Error::msg)?;
        shot::frames(&mut s, size, scale, 3);
    }
    if cli.find {
        s.nav.find_open = true;
    }
    if cli.address {
        s.command(ob_studio_gui::studio::nav::Command::EditAddress, None);
        s.nav.input = cli.input.unwrap_or(InputKind::Keyboard);
    }
    if s.nav.workspace == Workspace::Runs {
        // Frames so the mod opens in the editor; then the run, the run compared and the car.
        shot::frames(&mut s, size, scale, 3);
        if let Some(folder) = s.open_mod().map(|m| m.folder.clone()) {
            let dir = ob_studio_gui::editor::sim::library::dir(&s.maps, &folder);
            let sim = s.editor.as_ref().map(|h| h.app.panels.sim.clone());
            if let (Some(sim), Some(r)) = (sim.as_ref(), cli.run.as_deref()) {
                let ctx = s.ctx.clone();
                s.runs.open(&dir, sim, &ctx, r);
                shot::frames(&mut s, size, scale, 3);
                if let Some(c) = cli.compare.as_deref() {
                    s.runs.compare(&dir, sim, c);
                }
                let mut b = sim.borrow_mut();
                b.tele_car = cli.car;
                if let Some(t) = cli.at {
                    let rec = b.rec.clone();
                    b.play.seek_frame(&rec, t);
                }
            }
        }
        if let Some(t) = cli.editor_tab.as_deref().and_then(|t| ["telemetry", "performance", "difference"].into_iter().find(|k| *k == t)) {
            s.editor_pick_tab(t);
        }
        shot::frames(&mut s, size, scale, 3);
    } else if s.nav.workspace == Workspace::Bench {
        // The cars come from the game's records at once; the turntable stands still at its first angle, the launch is
        // shown whole.
        s.bench.spin = false;
        if let Some(v) = cli.bench_view.as_deref().and_then(ob_studio_gui::studio::bench::View::from_word) {
            s.bench.view = v;
        }
        s.bench.car = cli.bench_car.clone();
        s.bench.other = cli.bench_with.clone();
        shot::frames(&mut s, size, scale, 3);
        // The rate check or the search, started as its key does; the shot waits until it ends.
        match cli.bench_go.as_deref() {
            Some("prove") => s.bench.go_key(ob_studio_gui::studio::bench::Start::Prove),
            Some("find") => s.bench.go_key(ob_studio_gui::studio::bench::Start::Find),
            _ => {}
        }
        if cli.bench_go.is_some() {
            shot::frames(&mut s, size, scale, 3);
            let mut waited = 0;
            while (s.bench.runs.job.is_some() || s.bench.find.job.is_some()) && waited < 4800 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                shot::frames(&mut s, size, scale, 1);
                waited += 1;
            }
        }
        if let Some(i) = cli.select {
            s.bench.focus_row(i);
        }
        shot::frames(&mut s, size, scale, 3);
    } else if s.nav.workspace == Workspace::Hud {
        // The game's HUD is read on a thread: frames until it shows (at most 30 s), then the focused row.
        for _ in 0..120 {
            shot::frames(&mut s, size, scale, 2);
            if !s.hud.parts().is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        if let Some(i) = cli.select {
            s.hud.focus_row(i);
        }
        shot::frames(&mut s, size, scale, 3);
    } else if s.nav.workspace == Workspace::Looks {
        // Frames so the mod opens in the editor, then the search and the focused row.
        shot::frames(&mut s, size, scale, 3);
        if let Some(t) = &cli.search {
            s.looks.query = t.clone();
        }
        shot::frames(&mut s, size, scale, 2);
        if let Some(i) = cli.select {
            s.looks.focus = i;
        }
    } else if s.nav.workspace == Workspace::Browser {
        use ob_studio::browser::Kind;
        // Frames so the mod opens in the editor and the index is made, then the search and the focused result.
        shot::frames(&mut s, size, scale, 2);
        if let Some(t) = &cli.search {
            s.browser.query.text = t.clone();
        }
        match cli.kind.as_deref() {
            Some("models") => s.browser.query.kind = Kind::Models,
            Some("textures") => s.browser.query.kind = Kind::Textures,
            Some("sounds") => s.browser.query.kind = Kind::Sounds,
            Some("strings") => s.browser.query.kind = Kind::Strings,
            Some("menus") => s.browser.query.kind = Kind::Menus,
            Some("fonts") => s.browser.query.kind = Kind::Fonts,
            Some("animations") => s.browser.query.kind = Kind::Animations,
            Some("magazines") => s.browser.query.kind = Kind::Magazines,
            Some("movies") => s.browser.query.kind = Kind::Movies,
            Some("speech") => s.browser.query.kind = Kind::Speech,
            Some("engines") => s.browser.query.kind = Kind::Engines,
            Some("media") => s.browser.query.kind = Kind::Media,
            _ => {}
        }
        shot::frames(&mut s, size, scale, 2);
        if let Some(i) = cli.select {
            s.browser.focus = ob_studio_gui::studio::browser::FIRST_RESULT + i;
        }
    } else if let Some(i) = cli.select
        && s.nav.workspace == Workspace::Looks
    {
        // Frames so the rows are made, then the focused texture.
        shot::frames(&mut s, size, scale, 2);
        s.looks.focus = i.min(s.looks.lines().saturating_sub(1));
    } else if let Some(i) = cli.select
        && s.nav.workspace == Workspace::Career
    {
        // Frames so the board is drawn, then N columns right.
        shot::frames(&mut s, size, scale, 2);
        s.career.horizontal(i as i32);
        // `--row N` (Career): N cards down, so a card with links can be the one shown.
        s.career.vertical(cli.row.unwrap_or(0) as i32);
        if cli.open_row {
            let _ = s.career.activate();
        }
    } else if let Some(i) = cli.select
        && s.nav.workspace == Workspace::Changes
    {
        s.changes.focus = i.min(s.changes.lines().len().saturating_sub(1));
    } else if let Some(i) = cli.select
        && s.nav.workspace == Workspace::Cars
    {
        // Frames so the game's cars and the mod's are listed, then the focused row.
        shot::frames(&mut s, size, scale, 2);
        s.cars.focus = i.min(s.cars.lines().len().saturating_sub(1));
    } else if let Some(i) = cli.select {
        // One frame so World opens the mod, then the selection.
        shot::frames(&mut s, size, scale, 1);
        if let Some(st) = s.editor.as_mut().and_then(|h| h.app.state.as_mut()) {
            st.selection = vec![i];
        }
    }
    if let (Some(k), Workspace::Data) = (cli.search.as_deref(), s.nav.workspace) {
        // Frames so the grid loads, then the focus on the row named.
        shot::frames(&mut s, size, scale, 2);
        let _ = s.data.focus_key(k);
        shot::frames(&mut s, size, scale, 1);
    }
    if let Some(c) = cli.collision {
        // One frame so World opens the mod, then the layer.
        shot::frames(&mut s, size, scale, 1);
        if let Some(st) = s.editor.as_mut().and_then(|h| h.app.state.as_mut()) {
            st.collision = c;
        }
    }
    if !cli.editor_view.is_empty() {
        // One frame so World opens the mod, then the editor's own view options (tool, look, light, tab, a saved
        // simulation, a tooltip, a help page, the camera).
        let view = ob_studio_gui::editor::app::Cli::parse(cli.editor_view.iter().cloned())?;
        shot::frames(&mut s, size, scale, 1);
        if let Some(h) = s.editor.as_mut() {
            ob_studio_gui::editor::app::apply_cli_view(&mut h.app, &view);
        }
    }
    if let Some(name) = &cli.new_mod {
        s.open_new_mod();
        if let Some(d) = s.new_mod.as_mut() {
            d.name = name.clone();
        }
    }
    if let Some(file) = &cli.import {
        s.open_import();
        if let Some(d) = s.import.as_mut() {
            d.path = file.clone();
        }
    }
    for (mode, text) in [
        (ob_studio_gui::studio::strings_form::Mode::Language, &cli.add_language),
        (ob_studio_gui::studio::strings_form::Mode::String, &cli.add_string),
    ] {
        if let Some(text) = text {
            // The Strings tab is the one shown (the dialogs belong to it).
            s.data.kind = ob_studio::strings::KIND;
            s.data.kind_pick = None;
            s.data_reload();
            s.strings_form_open(mode);
            if let Some(d) = s.strings_form.as_mut() {
                d.name = text.clone();
            }
        }
    }
    if let Some(rec) = &cli.engine_use {
        s.engine_form_use(rec.clone());
        if let (Some(d), Some(car)) = (s.engine_form.as_mut(), &cli.engine_car) {
            d.first = car.clone();
        }
    }
    if let Some(file) = &cli.engine_add {
        s.engine_form_add();
        if let Some(d) = s.engine_form.as_mut() {
            d.first = file.clone();
        }
    }
    if let Some(file) = &cli.media_add {
        s.media_form_open();
        if let Some(d) = s.media_form.as_mut() {
            d.file = file.clone();
            d.set_place(cli.media_kind.as_deref().unwrap_or("sound"), cli.media_place.as_deref().unwrap_or_default());
        }
    }
    let gpu = pollster::block_on(Gpu::new(None, Gpu::new_instance()))?;
    let l = shot::shot(&mut s, &gpu, size, scale, &out)?;
    // The editor's history closed as a window closes (its lock released).
    s.close_requested();
    let p = l.problems();
    if l.too_small {
        println!("studio layout: under the smallest window: one line");
    } else if p.is_empty() {
        println!("studio layout: fits ({:.0} x {:.0} points, scale {scale})", l.size.x, l.size.y);
    } else {
        println!("studio layout: clipped: {}", p.join("; "));
    }
    // In World and Races: the map editor's toolbar in its row (scripts/checks/studio_shots.sh fails a cell on "clipped").
    if let Some(h) = s.editor.as_ref().filter(|h| h.app.state.is_some() && s.editing()) {
        println!("{}", ob_studio_gui::editor::app::layout_line(&h.app.ctx));
    }
    println!("wrote {} ({}x{})", out.display(), size.0, size.1);
    Ok(())
}

struct Win {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    egui: egui_winit::State,
    renderer: egui_wgpu::Renderer,
}

/// What the window's own thread is told from elsewhere: the system's accessibility service (a screen reader) asking
/// for the window's tree, or acting on a control (accesskit_winit calls from its own thread).
enum UserEvent {
    Access(accesskit_winit::Event),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(e: accesskit_winit::Event) -> Self {
        UserEvent::Access(e)
    }
}

/// A pop-out's window: it shares the main window's device and egui renderer.
struct PopWin {
    dock: PopDock,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    egui: egui_winit::State,
    repaint_at: Option<Instant>,
    last: Instant,
}

struct Runner {
    /// To hand the accessibility adapter ([`egui_winit::State::init_accesskit`]) a way to wake the loop.
    proxy: winit::event_loop::EventLoopProxy<UserEvent>,
    studio: Studio,
    win: Option<Win>,
    pops: Vec<PopWin>,
    /// The pop-out that has the keyboard focus (None: the main window), where the pad goes.
    pad_to: Option<PopDock>,
    /// `studio.windows` was last saved at this time (saved a moment after it changes).
    saved_at: Option<Instant>,
    pads: Option<gilrs::Gilrs>,
    repaint_at: Option<Instant>,
    error: Option<anyhow::Error>,
    /// The left stick's x and the pad that moved it (polled while held: Looks' divider follows it).
    stick: Option<(f32, InputKind)>,
}

/// A pad button as Studio's role (the same places on every pad).
fn pad_button(b: gilrs::Button) -> Option<Pad> {
    use gilrs::Button as G;
    Some(match b {
        G::South => Pad::A,
        G::East => Pad::B,
        G::West => Pad::X,
        G::North => Pad::Y,
        G::LeftTrigger => Pad::LB,
        G::RightTrigger => Pad::RB,
        G::LeftTrigger2 => Pad::LT,
        G::RightTrigger2 => Pad::RT,
        G::DPadUp => Pad::Up,
        G::DPadDown => Pad::Down,
        G::DPadLeft => Pad::Left,
        G::DPadRight => Pad::Right,
        G::Start => Pad::Start,
        G::Select => Pad::View,
        _ => return None,
    })
}

/// The glyph set a pad wants, from its name.
fn pad_kind(name: &str) -> InputKind {
    let n = name.to_ascii_lowercase();
    if n.contains("steam deck") {
        InputKind::Deck
    } else if n.contains("playstation") || n.contains("dualshock") || n.contains("dualsense") || n.contains("sony") {
        InputKind::PlayStation
    } else {
        InputKind::Xbox
    }
}

impl Runner {
    fn open_window(&mut self, el: &ActiveEventLoop) -> Result<Win> {
        let attrs = Window::default_attributes()
            .with_title("Overbright Studio (preview)")
            // Hidden until the accessibility adapter is attached (it needs the window not yet shown).
            .with_visible(false)
            .with_window_icon(ob_render::platform::icon::window_icon())
            .with_inner_size(winit::dpi::LogicalSize::new(1600.0, 900.0))
            .with_min_inner_size(winit::dpi::LogicalSize::new(layout::WINDOW_MIN.0, layout::WINDOW_MIN.1));
        let window = Arc::new(el.create_window(attrs)?);
        let instance = Gpu::new_instance();
        let surface = instance.create_surface(window.clone())?;
        let gpu = pollster::block_on(Gpu::new(Some(&surface), instance))?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .context("the window cannot be drawn on this GPU")?;
        let caps = surface.get_capabilities(&gpu.adapter);
        if let Some((format, space)) = ob_render::render::display::sdr_surface_format(&caps) {
            config.format = format;
            config.color_space = space;
        }
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&gpu.device, &config);
        let max_tex = gpu.device.limits().max_texture_dimension_2d as usize;
        let mut egui = egui_winit::State::new(
            self.studio.ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(max_tex),
        );
        // The system's accessibility service (AT-SPI on Linux, UI Automation on Windows) asks for the tree only
        // when a screen reader is running; until then nothing of it is built (`UserEvent::Access`).
        egui.init_accesskit(el, &window, self.proxy.clone());
        window.set_visible(true);
        let renderer = egui_wgpu::Renderer::new(
            &gpu.device,
            config.format,
            egui_wgpu::RendererOptions { msaa_samples: 1, ..Default::default() },
        );
        Ok(Win { window, surface, config, gpu, egui, renderer })
    }

    fn redraw(&mut self) {
        let Some(w) = self.win.as_mut() else { return };
        // The UI scale by the window's size (Studio's rule) times the system's.
        let phys = w.window.inner_size();
        let sys = w.window.scale_factor() as f32;
        let ui = ob_studio_gui::studio::access::ui_scale(
            (phys.width as f32 / sys) as u32,
            (phys.height as f32 / sys) as u32,
        );
        self.studio.ctx.set_zoom_factor(ui);
        let raw = w.egui.take_egui_input(&w.window);
        let mut full = self.studio.frame(raw);
        let platform = std::mem::take(&mut full.platform_output);
        ob_studio_gui::clip::after_frame(&platform);
        w.egui.handle_platform_output(&w.window, platform);
        self.repaint_at =
            full.viewport_output.get(&egui::ViewportId::ROOT).and_then(|v| Instant::now().checked_add(v.repaint_delay));
        let frame = match w.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                w.surface.configure(&w.gpu.device, &w.config);
                w.window.request_redraw();
                return;
            }
            _ => return,
        };
        let view = frame.texture.create_view(&Default::default());
        let bufs =
            shot::paint(&mut self.studio, &w.gpu, &mut w.renderer, &view, (w.config.width, w.config.height), full);
        w.gpu.queue.submit(bufs);
        w.window.pre_present_notify();
        w.gpu.queue.present(frame);
    }

    /// The monitors the system lists, as Studio's file keeps them.
    fn monitors(el: &ActiveEventLoop) -> Vec<Monitor> {
        el.available_monitors()
            .map(|m| Monitor {
                name: m.name().unwrap_or_default(),
                x: m.position().x,
                y: m.position().y,
                w: m.size().width,
                h: m.size().height,
            })
            .collect()
    }

    /// Where pop-out `p` stands now.
    fn placement(p: &PopWin) -> Placement {
        let pos = p.window.outer_position().unwrap_or_default();
        let size = p.window.inner_size();
        let monitor = p.window.current_monitor().and_then(|m| m.name()).unwrap_or_default();
        Placement { x: pos.x, y: pos.y, w: size.width, h: size.height, monitor }
    }

    /// Open the windows of the docks popped out and close those docked back.
    fn sync_pops(&mut self, el: &ActiveEventLoop) {
        let Some(main) = self.win.as_ref() else { return };
        self.pops.retain(|p| self.studio.windows.is_open(p.dock));
        if self.pad_to.is_some_and(|d| !self.studio.windows.is_open(d)) {
            self.pad_to = None;
        }
        let monitors = Self::monitors(el);
        for d in self.studio.windows.open.clone() {
            if self.pops.iter().any(|p| p.dock == d) {
                continue;
            }
            let (dw, dh) = match d {
                PopDock::Runs => (520, 680),
                PopDock::Log => (900, 320),
                PopDock::Browser => (560, 720),
                PopDock::View => (1100, 700),
            };
            let saved = self
                .studio
                .windows
                .placed
                .get(&d)
                .map(|p| ob_studio_gui::studio::windows::fit(p, &monitors))
                .unwrap_or(Placement { x: 0, y: 0, w: dw, h: dh, monitor: String::new() });
            let mut attrs = Window::default_attributes()
                .with_title(format!("{} · {}", words::t(words::STUDIO), d.name()))
                .with_window_icon(ob_render::platform::icon::window_icon())
                .with_inner_size(winit::dpi::PhysicalSize::new(saved.w, saved.h))
                .with_min_inner_size(winit::dpi::PhysicalSize::new(
                    ob_studio_gui::studio::windows::MIN_SIZE.0,
                    ob_studio_gui::studio::windows::MIN_SIZE.1,
                ));
            if self.studio.windows.placed.contains_key(&d) {
                attrs = attrs.with_position(winit::dpi::PhysicalPosition::new(saved.x, saved.y));
            }
            let made = el.create_window(attrs).map_err(anyhow::Error::from).and_then(|w| {
                let window = Arc::new(w);
                let surface = main.gpu.instance.create_surface(window.clone())?;
                let size = window.inner_size();
                let mut config = main.config.clone();
                config.width = size.width.max(1);
                config.height = size.height.max(1);
                let caps = surface.get_capabilities(&main.gpu.adapter);
                if !caps.formats.contains(&config.format) {
                    bail!("the window's format is not drawable here");
                }
                surface.configure(&main.gpu.device, &config);
                let egui = egui_winit::State::new(
                    self.studio.ctx.clone(),
                    d.viewport_id(),
                    &window,
                    Some(window.scale_factor() as f32),
                    None,
                    Some(main.gpu.device.limits().max_texture_dimension_2d as usize),
                );
                Ok(PopWin { dock: d, window, surface, config, egui, repaint_at: None, last: Instant::now() })
            });
            match made {
                Ok(p) => {
                    p.window.request_redraw();
                    self.pops.push(p);
                }
                Err(e) => {
                    log::warn!("studio: no window for {}: {e}", d.key());
                    self.studio.dock_back(d);
                }
            }
        }
    }

    /// Draw pop-out `i`'s window.
    fn redraw_pop(&mut self, i: usize) {
        let (Some(w), Some(p)) = (self.win.as_mut(), self.pops.get_mut(i)) else { return };
        let phys = p.window.inner_size();
        let sys = p.window.scale_factor() as f32;
        let ui = layout::ui_scale((phys.width as f32 / sys) as u32, (phys.height as f32 / sys) as u32);
        self.studio.ctx.set_zoom_factor(ui);
        let raw = p.egui.take_egui_input(&p.window);
        let (mut full, _back) = self.studio.popout_frame(p.dock, raw);
        let platform = std::mem::take(&mut full.platform_output);
        p.egui.handle_platform_output(&p.window, platform);
        p.repaint_at = full.viewport_output.get(&p.dock.viewport_id()).and_then(|v| Instant::now().checked_add(v.repaint_delay));
        p.last = Instant::now();
        if !self.studio.windows.is_open(p.dock) {
            return;
        }
        let frame = match p.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                p.surface.configure(&w.gpu.device, &p.config);
                p.window.request_redraw();
                return;
            }
            _ => return,
        };
        let view = frame.texture.create_view(&Default::default());
        let bufs = shot::paint(&mut self.studio, &w.gpu, &mut w.renderer, &view, (p.config.width, p.config.height), full);
        w.gpu.queue.submit(bufs);
        p.window.pre_present_notify();
        w.gpu.queue.present(frame);
    }

    /// Keep the windows' file: a moment after a change, and always on the way out.
    fn save_windows(&mut self, now: Instant, force: bool) {
        if !self.studio.windows_dirty {
            return;
        }
        let due = self.saved_at.is_none_or(|t| now.duration_since(t) >= std::time::Duration::from_millis(500));
        if force || due {
            self.studio.windows.save();
            self.studio.windows_dirty = false;
            self.saved_at = Some(now);
        }
    }

    fn poll_pads(&mut self) -> bool {
        let Some(g) = self.pads.as_mut() else { return false };
        let mut any = false;
        while let Some(ev) = g.next_event() {
            if let gilrs::EventType::AxisChanged(gilrs::Axis::LeftStickX, v, _) = ev.event {
                let kind = pad_kind(g.gamepad(ev.id).name());
                self.stick = (v.abs() >= 0.3).then_some((v, kind));
            }
            if let gilrs::EventType::ButtonPressed(b, _) = ev.event
                && let Some(p) = pad_button(b)
            {
                let kind = pad_kind(g.gamepad(ev.id).name());
                match self.pad_to {
                    Some(d) => {
                        self.studio.popout_pad(d, p, kind);
                    }
                    None => self.studio.pad(p, kind),
                }
                any = true;
            }
        }
        if let Some((x, kind)) = self.stick {
            any |= self.studio.stick(x, kind);
        }
        any
    }
}

impl ApplicationHandler<UserEvent> for Runner {
    fn user_event(&mut self, _el: &ActiveEventLoop, event: UserEvent) {
        let Some(w) = self.win.as_mut() else { return };
        let UserEvent::Access(accesskit_winit::Event { window_event, .. }) = event;
        match window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                self.studio.ctx.enable_accesskit();
                w.window.request_redraw();
            }
            accesskit_winit::WindowEvent::ActionRequested(request) => {
                w.egui.on_accesskit_action_request(request);
                w.window.request_redraw();
            }
            accesskit_winit::WindowEvent::AccessibilityDeactivated => self.studio.ctx.disable_accesskit(),
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() {
            return;
        }
        match self.open_window(el) {
            Ok(w) => {
                w.window.request_redraw();
                self.win = Some(w);
            }
            Err(e) => {
                self.error = Some(e);
                el.exit();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(i) = self.pops.iter().position(|p| p.window.id() == id) {
            let p = &mut self.pops[i];
            match event {
                WindowEvent::CloseRequested => {
                    let d = p.dock;
                    self.studio.dock_back(d);
                    self.sync_pops(el);
                    if let Some(w) = self.win.as_ref() {
                        w.window.request_redraw();
                    }
                }
                WindowEvent::Focused(true) => self.pad_to = Some(p.dock),
                WindowEvent::Resized(size) => {
                    p.config.width = size.width.max(1);
                    p.config.height = size.height.max(1);
                    if let Some(w) = self.win.as_ref() {
                        p.surface.configure(&w.gpu.device, &p.config);
                    }
                    let (d, pl) = (p.dock, Self::placement(p));
                    self.studio.popout_placed(d, pl);
                    p.window.request_redraw();
                }
                WindowEvent::Moved(_) => {
                    let (d, pl) = (p.dock, Self::placement(p));
                    self.studio.popout_placed(d, pl);
                }
                WindowEvent::RedrawRequested => {
                    self.redraw_pop(i);
                    self.sync_pops(el);
                }
                _ => {
                    let r = p.egui.on_window_event(&p.window, &event);
                    if r.repaint {
                        p.window.request_redraw();
                    }
                }
            }
            return;
        }
        let Some(w) = self.win.as_mut() else { return };
        if matches!(event, WindowEvent::Focused(true)) {
            self.pad_to = None;
        }
        match event {
            WindowEvent::CloseRequested => {
                // The map editor saves first (and asks only when that fails).
                if self.studio.close_requested() {
                    self.save_windows(Instant::now(), true);
                    el.exit();
                } else {
                    w.window.request_redraw();
                }
                return;
            }
            WindowEvent::Resized(size) => {
                w.config.width = size.width.max(1);
                w.config.height = size.height.max(1);
                w.surface.configure(&w.gpu.device, &w.config);
                w.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                self.redraw();
                self.sync_pops(el);
                if self.studio.quit {
                    self.save_windows(Instant::now(), true);
                    el.exit();
                }
                return;
            }
            _ => {}
        }
        ob_studio_gui::clip::before_event(&mut w.egui, &event);
        let r = w.egui.on_window_event(&w.window, &event);
        if r.repaint {
            w.window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let pads = self.poll_pads();
        let Some(main) = self.win.as_ref().map(|w| w.window.clone()) else { return };
        let now = Instant::now();
        // The run note names the mod open (name only).
        ob_core::studio_run::set_open(self.studio.open_mod().map(|m| m.folder.as_str()));
        // The map editor's history: saving at quiet points, steps from other programs.
        if pads || self.studio.tick(now) {
            main.request_redraw();
            for p in &self.pops {
                p.window.request_redraw();
            }
        }
        for p in self.pops.iter_mut() {
            // The pop-outs follow the log, the runs and the view: at least ten times a second.
            if now.duration_since(p.last) >= std::time::Duration::from_millis(100) || p.repaint_at.is_some_and(|t| t <= now) {
                p.repaint_at = None;
                p.window.request_redraw();
            }
        }
        self.save_windows(now, false);
        self.sync_pops(el);
        // Pads are polled: wake at least ten times a second.
        let mut wake = now + std::time::Duration::from_millis(100);
        if let Some(t) = self.repaint_at {
            if t <= now {
                self.repaint_at = None;
                main.request_redraw();
            } else {
                wake = wake.min(t);
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(wake));
    }
}

/// A window run opens where `--workspace` says (the launcher's Open in Studio asks for World); without it, Home.
fn start_workspace(s: &mut Studio, cli: &Cli) {
    if let Some(w) = cli.workspace {
        s.open_on(w);
    }
}

fn window(cli: Cli) -> Result<()> {
    let el = EventLoop::<UserEvent>::with_user_event().build()?;
    let proxy = el.create_proxy();
    let studio = new_studio(&cli)?;
    let pads = gilrs::Gilrs::new().ok();
    let mut studio = studio;
    studio.windows = Windows::load();
    start_workspace(&mut studio, &cli);
    let mut r = Runner { proxy, studio, win: None, pops: Vec::new(), pad_to: None, saved_at: None, pads, repaint_at: None, error: None, stick: None };
    el.run_app(&mut r)?;
    match r.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the launcher starts for Open in Studio: the window run comes up on the workspace it asked for.
    #[test]
    fn a_window_run_starts_on_the_workspace_asked_for() {
        let dir = std::env::temp_dir().join(format!("ob-studio-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let args = ["--maps", dir.to_str().unwrap(), "--workspace", "world"];
        let cli = parse(args.iter().map(|a| a.to_string())).unwrap();
        let mut s = Studio::new(dir.clone(), None);
        s.create_mod("start-here", "Start here").expect("made");
        start_workspace(&mut s, &cli);
        assert_eq!(s.nav.workspace, Workspace::World);
        let none = parse(["--maps", dir.to_str().unwrap()].iter().map(|a| a.to_string())).unwrap();
        let mut s = Studio::new(dir.clone(), Some("start-here"));
        start_workspace(&mut s, &none);
        assert_eq!(s.nav.workspace, Workspace::Home);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
