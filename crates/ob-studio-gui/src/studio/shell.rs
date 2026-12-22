//! Studio's window (docs/modding/studio.md): the menu bar with the address bar and Find, the rail, the docks, the
//! legend row and the status bar around the current workspace, laid out by [`super::layout`] and driven by
//! [`super::nav`]. Draws through egui into any target, so `--shot` renders it off-screen.

use std::path::PathBuf;

use egui::{Align2, Color32, CornerRadius, Pos2, Rect, RichText, Stroke, StrokeKind, UiBuilder, pos2, vec2};
use ob_look::lamp::Mark;
use ob_look::legends::{GlyphSet, InputKind, KeySet, glyphs_in};

use crate::editor::menu;
use crate::editor::theme::{self, SEMI, TITLE, font, rgb, tokens};

use super::address::{Address, CRUMB, Places, STUDIO, Target};
use super::browser;
use super::changes::{self, Ask};
use super::data;
use super::draw::{self, Card, Source, SummaryRow};
use super::focus::{self, Spot, Spots};
use super::guide::{self, Guide};
use super::home::{self, ModSummary, Saved};
use super::inside::{FindItem, PLACES_SHOWN};
use super::bench;
use super::bench_stage;
use super::career;
use super::live;
use super::hud;
use super::looks;
use super::layout::{self, Dock, Layout, Memory, Want};
use super::memory::Memories;
use super::mod_page::{self, Act};
use super::bindings;
use super::nav::{self, Area, Command, KEYS, Level, Nav, Pad};
use super::new_mod;
use super::settings;
use super::words;
use super::workspace::{Kind, Workspace};
use super::windows::Dock as Pop;
use ob_studio::create::Template;

/// The menus, left to right (Test and Mod fold into Go and File on narrow windows).
const MENUS: [&str; 7] = [words::FILE, words::EDIT, words::VIEW, words::GO, words::TEST, words::MOD, words::HELP];
/// Home's "what each place does" rows, in rail order.
pub(super) const PLACES: [Workspace; 17] = [
    Workspace::World,
    Workspace::Races,
    Workspace::Looks,
    Workspace::Browser,
    Workspace::Runs,
    Workspace::Hud,
    Workspace::Bench,
    Workspace::Cars,
    Workspace::Career,
    Workspace::Saves,
    Workspace::Data,
    Workspace::Changes,
    Workspace::Agents,
    Workspace::Automation,
    Workspace::Mod,
    Workspace::Live,
    Workspace::Settings,
];
/// What the car registry was built for: the game folder, the mod's list of added cars, the mod's folder.
type CarsKey = (Option<std::path::PathBuf>, Option<String>, Option<std::path::PathBuf>);
/// The height of Home's "N more…" row under the mod rows.
pub const MORE_H: f32 = 34.0;

/// Home's "start something new" rows: Empty map mod, the templates, the sample (in that order; as many as fit).
const NEW_ROWS: [Template; 4] = [Template::Empty, Template::Sprint, Template::Circuit, Template::Sample];
/// The sample race pack's folder in your mods.
pub const SAMPLE_FOLDER: &str = "sample-race-pack";
/// Between two menus.
const MENU_GAP: f32 = 16.0;

pub use super::focus::RightTab;

/// The bottom dock's shared tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottomTab {
    Problems,
    Log,
    Jobs,
    /// The Agents tab, the same page as the right dock's.
    Agents,
    /// The map editor's tab shown (World and Races: Prop browser, Validation, Simulate).
    Editor,
}

/// One Studio window.
/// A key of the Data page that is the shell's.
enum DataKey {
    Paste(String),
    Copy,
    All,
    Export,
    Import,
    AddLanguage,
    AddString,
}

pub struct Studio {
    pub ctx: egui::Context,
    /// The mods' folder.
    pub maps: PathBuf,
    pub mods: Vec<ModSummary>,
    /// The open mod (an index into `mods`).
    pub open: Option<usize>,
    pub nav: Nav,
    pub places: Places,
    pub memories: Memories,
    pub right_tab: RightTab,
    pub bottom_tab: BottomTab,
    /// The windows: the docks popped out and where they stand, the shading mode of each 3D view.
    pub windows: super::windows::Windows,
    /// `windows` changed since the program saved it.
    pub windows_dirty: bool,
    /// Pad buttons waiting for a pop-out's next frame.
    pub(super) pop_pad: Vec<Pad>,
    /// A `--shot` of a pop-out's window.
    pub shot_popout: Option<super::windows::Dock>,
    /// The address bar's text while it shows the address (Ctrl+L).
    pub address_edit: String,
    pub find_text: String,
    /// A verdict on an address that could not be followed.
    pub verdict: Option<String>,
    /// Help ▸ Controls is open.
    pub controls: bool,
    /// The size of the last frame's layout (logical points) and the layout.
    pub last: Option<Layout>,
    /// A fixed clock (`--shot`): busy lamps stand still.
    pub fixed_clock: bool,
    /// Set by File ▸ Quit.
    pub quit: bool,
    /// The map editor, hosted as the World and Races workspaces ([`super::world`]).
    pub editor: Option<super::world::Hosted>,
    /// egui's texture changes not yet painted (as the editor keeps them): a frame that is not painted (a test
    /// without a GPU) loses none, and none is dropped unapplied.
    pub(crate) textures: crate::editor::app::PendingTextures,
    /// The Changes page.
    pub changes: changes::Page,
    /// The Data page.
    pub data: data::Page,
    /// The Mod page.
    pub mod_page: mod_page::Page,
    /// The open mod's files as last read ([`super::undo`]).
    pub(super) seen: Option<super::undo::Seen>,
    /// The message under the address bar as drawn: its text, when it came up and where it is.
    verdict_shown: Option<(String, f64, Rect)>,
    /// The message is good news (its lamp and edge are not the warning's).
    pub(super) verdict_ok: Option<String>,
    /// The question before the window closes with text that is not kept ([`super::close_ask`]).
    pub close_ask: Option<super::close_ask::Ask>,
    pub(super) close_anyway: bool,
    /// A page was left with a value that was refused: said once.
    pub(super) typed_waits: bool,
    /// The Settings page.
    pub settings: settings::Page,
    /// The performance overlay's figures (filled only while the setting is on).
    pub(super) perf: super::perf::Meter,
    /// The Agents page.
    pub agents: super::agents::Page,
    /// The Conflicts page and the Extensions page ([`super::lists`]).
    pub conflicts: super::lists::Page,
    pub extensions: super::lists::Page,
    /// The Saves page.
    pub saves: super::lists::Page,
    /// The Cars workspace ([`super::cars`], on the same rows-and-chips page).
    pub cars: super::lists::Page,
    /// The Automation page.
    pub automation: super::automation::Page,
    /// The Browser workspace.
    pub browser: browser::Page,
    /// The open mod's kept test target as the status bar says it (full, short), read from its view file once per
    /// mod while the editor does not have the mod open ([`Studio::target_words`]).
    pub(super) kept_target: Option<(String, (Option<String>, Option<String>))>,
    /// Which values of the open mod other enabled mods change too (the Stack chip on the Properties dock), and what
    /// it was made from ([`Studio::refresh_stack`]).
    pub(super) stack: std::sync::Arc<super::stack::Index>,
    pub(super) stack_from: Option<super::world::StackFrom>,
    /// The item whose change World and Races draw against the original ([`super::preview`]): set by a Changes row's
    /// Show, cleared by the strip's Hide.
    pub ghost_pin: Option<(String, String)>,
    /// The preview of a history step or a version compare, kept as it was shown (those do not follow the mod).
    pub(super) ghost_fixed: Option<std::sync::Arc<super::preview::Preview>>,
    /// The pinned item's preview and what it was made from (the pin, the stack's generation).
    pub(super) ghost: Option<(Option<(String, String)>, u64, Option<std::sync::Arc<super::preview::Preview>>)>,
    /// The Looks workspace.
    pub looks: looks::Page,
    /// The model file being watched while it is edited in an outside program (Browser, Watch edits).
    pub model_watch: Option<ob_studio::browser::model_loop::Watcher>,
    model_watch_seen: (usize, Option<String>),
    pub hud: hud::Page,
    /// The Career board.
    pub career: career::Page,
    pub(super) career_tried: bool,
    /// The Bench workspace: a car on a turntable, its launch test, the dyno, two cars side by side.
    pub bench: bench::Page,
    /// The game's car models for the Bench's pictures.
    pub bench_stage: bench_stage::Stage,
    /// The game folder the Browser's sounds and language files are read from, looked up on first use.
    pub(super) game: Option<Option<std::path::PathBuf>>,
    /// The game's car textures Looks paints (made when Looks first needs them, for the game folder in use).
    car_textures: Option<(std::path::PathBuf, std::sync::Arc<ob_studio::looks::cars::CarTextures>)>,
    /// The game's records of each record kind (the Data page's Cars, Parts and Preset cars), read once per game
    /// folder.
    /// The car registry over the game's data for the open mod's list: what it was built for, and it.
    cars_registry: Option<(CarsKey, Option<std::sync::Arc<ob_studio::cars::PackRegistry>>)>,
    /// The career's event names of the game folder they were read for (the Cars workspace's unlock row).
    cars_events_of: Option<(Option<std::path::PathBuf>, Vec<String>)>,
    record_originals: Vec<(std::path::PathBuf, &'static str, std::sync::Arc<Vec<Vec<u8>>>)>,
    /// The game's strings of the language in use (read once per game folder and language).
    pub(crate) text_originals: Option<(std::path::PathBuf, String, std::sync::Arc<Vec<ob_studio::strings::Original>>)>,
    /// The sound output of the Browser's Play button: opened by the first click, never before.
    pub(super) player: Option<ob_studio::player::Player>,
    /// The Runs workspace's list.
    pub runs: super::runs::Page,
    /// The New mod dialog, while it is open.
    pub new_mod: Option<new_mod::Dialog>,
    /// The Import dialog, when it is open.
    pub import: Option<super::import_dialog::Dialog>,
    /// The first row of Find's list shown (the list is cut to the window around the focused row).
    pub find_first: usize,
    /// The Strings tab's Add language / Add string dialog, while it is open.
    pub strings_form: Option<super::strings_form::Dialog>,
    /// The Live page's Add a server dialog.
    pub live_form: Option<super::live_form::Dialog>,
    /// The Live page (`--live-fixture` fills it for a picture).
    pub live: super::lists::Page,
    /// The Engine sounds dialogs (Use for a car, Add a recording).
    pub engine_form: Option<super::engine_form::Dialog>,
    pub media_form: Option<super::media_form::Dialog>,
    /// Home's focused control (keyboard and pad): an index into [`Studio::home_targets`].
    pub home_focus: usize,
    /// How many of Home's mod rows the last frame had room for.
    home_rows: usize,
    /// Home shows a "N more…" row under the mod rows (not every mod fit).
    home_more: bool,
    /// How many of Home's "what each place does" rows the last frame had room for.
    home_places: usize,
    /// How many of Home's "start something new" rows (Empty map mod, the templates, the sample) it had room for.
    home_new: usize,
    /// A tutorial, while it runs.
    pub guide: Option<Guide>,
    /// Where the tutorial's card was drawn in the last frame (the layout check counts it as a part).
    pub guide_rect: Option<Rect>,
    /// The shell's own controls and the focus inside each area ([`focus`]).
    pub spots: Spots,
    /// The Find list's focused entry (↑ ↓, the D-pad).
    pub find_focus: usize,
    /// The places list under ← (a right-click on it) is open.
    pub places_menu: bool,
    /// What the last Repair said (Home shows it under the card): the lamp and the report's lines.
    pub repair_report: Option<(Mark, Vec<String>)>,
    /// The keys and the pad are in the Browser tab of the right dock (Enter on its tab; Esc / B back to the tabs).
    pub browser_dock_in: bool,
    /// The keys and the pad are in the Agents tab of a dock (right or bottom): its rows have them.
    pub agents_dock_in: bool,
}

/// What one of Home's controls does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeAct {
    /// Repair the open mod's map file (the command line's `pack repair`).
    Repair,
    /// Show the open mod's folder (a mod that does not read and has no safe repair).
    ShowFolder,
    GoToWorld,
    MakeARace,
    OpenAMod,
    NewMod,
    /// Open one of your mods (an index into `mods`).
    Mod(usize),
    /// "N more…": the full list of your mods (Find, on its mods).
    MoreMods,
    /// Go to a workspace ("what each place does").
    Place(Workspace),
    /// Start a tutorial (START HERE).
    StartTutorial(guide::Tutorial),
    /// A new mod from a template (the New mod dialog with it), or the sample race pack (opened).
    Template(Template),
    /// The tutorial card's main action (the step's button) and its second one.
    GuideMain,
    GuideSecond,
}

impl Studio {
    /// A window on the mods in `maps`, with `folder` open when given.
    pub fn new(maps: PathBuf, folder: Option<&str>) -> Studio {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mods = home::all(&maps);
        let open = folder.and_then(|f| mods.iter().position(|m| m.folder == f));
        let memories = open.map(|i| Memories::load(&mods[i].dir)).unwrap_or_default();
        let mut s = Studio {
            ctx,
            maps: maps.clone(),
            mods,
            open,
            nav: Nav::new(Workspace::Home),
            places: Places::default(),
            memories,
            right_tab: RightTab::Inspector,
            bottom_tab: BottomTab::Problems,
            windows: Default::default(),
            windows_dirty: false,
            pop_pad: Vec::new(),
            shot_popout: None,
            address_edit: String::new(),
            find_text: String::new(),
            verdict: None,
            controls: false,
            last: None,
            fixed_clock: false,
            quit: false,
            editor: None,
            textures: Default::default(),
            changes: changes::Page::new(maps.clone()),
            ghost_pin: None,
            ghost_fixed: None,
            ghost: None,
            data: data::Page::default(),
            mod_page: mod_page::Page::new(maps.clone()),
            seen: None,
            verdict_shown: None,
            verdict_ok: None,
            close_ask: None,
            close_anyway: false,
            typed_waits: false,
            settings: Default::default(),
            perf: Default::default(),
            agents: super::agents::Page::new(maps.clone()),
            conflicts: super::lists::Page::new(maps.clone(), super::lists::Which::Conflicts),
            extensions: super::lists::Page::new(maps.clone(), super::lists::Which::Extensions),
            saves: super::lists::Page::new(maps.clone(), super::lists::Which::Saves),
            cars: super::lists::Page::new(maps.clone(), super::lists::Which::Cars),
            automation: super::automation::Page::new(maps.clone()),
            browser: browser::Page::new(),
            kept_target: None,
            stack: Default::default(),
            stack_from: None,
            looks: looks::Page::new(),
            model_watch: None,
            model_watch_seen: (0, None),
            hud: hud::Page::new(),
            career: career::Page::new(),
            career_tried: false,
            bench: bench::Page::new(),
            bench_stage: Default::default(),
            game: None,
            car_textures: None,
            cars_registry: None,
            cars_events_of: None,
            record_originals: Vec::new(),
            text_originals: None,
            player: None,
            runs: Default::default(),
            new_mod: None,
            import: None,
            find_first: 0,
            strings_form: None,
            live_form: None,
            live: super::lists::Page::new(maps.clone(), super::lists::Which::Live),
            engine_form: None,
            media_form: None,
            home_focus: 0,
            home_rows: 6,
            home_more: false,
            home_places: 4,
            guide: None,
            guide_rect: None,
            home_new: NEW_ROWS.len(),
            spots: Spots::default(),
            find_focus: 0,
            places_menu: false,
            repair_report: None,
            browser_dock_in: false,
            agents_dock_in: false,
        };
        let here = s.address();
        s.places.go(here);
        s.check_open();
        s
    }

    /// The open mod's checks as the Mod page makes them (the status bar's counts, the Problems tab), read when a
    /// mod opens and again when World or Races is left.
    fn check_open(&mut self) {
        let f = self.open_mod().map(|m| m.folder.clone());
        if f.is_some() {
            self.mod_page.load(f.as_deref());
        }
    }

    pub fn open_mod(&self) -> Option<&ModSummary> {
        self.open.map(|i| &self.mods[i])
    }

    /// The pack id addresses of this window start with.
    fn pack(&self) -> String {
        self.open_mod().map_or_else(|| STUDIO.to_string(), |m| m.folder.clone())
    }

    /// Where the window is, as an address.
    pub fn address(&self) -> Address {
        if let Some(a) = self.editor_address() {
            return a;
        }
        let pack =
            if self.nav.workspace == Workspace::Home || self.open.is_none() { STUDIO.to_string() } else { self.pack() };
        let mut a = Address::view(&pack, self.nav.workspace.view());
        if self.nav.workspace == Workspace::Changes {
            a.target = Target::View { view: "changes".into(), query: self.changes.mode.query() };
        }
        a
    }

    /// Where the window is, as names ("Harbour edits › World").
    pub fn crumbs(&self) -> Vec<String> {
        let mut v = vec![];
        if let Some(m) = self.open_mod() {
            v.push(m.name.clone());
        } else {
            v.push(words::t(words::STUDIO).to_string());
        }
        v.push(self.nav.workspace.name().to_string());
        v.extend(self.editor_crumbs());
        if self.nav.workspace == Workspace::Changes {
            v.push(self.changes.mode.name().to_string());
        }
        if self.nav.workspace == Workspace::Browser
            && let Some(n) = self.browser.crumb()
        {
            v.push(n);
        }
        if self.nav.workspace == Workspace::Looks
            && let Some(n) = self.looks.crumb()
        {
            v.push(n);
        }
        if self.nav.workspace == Workspace::Hud
            && let Some(n) = self.hud.crumb()
        {
            v.push(n);
        }
        if self.nav.workspace == Workspace::Career
            && let Some(n) = self.career.crumb()
        {
            v.push(n);
        }
        if self.nav.workspace == Workspace::Bench
            && let Some(n) = self.bench.crumb()
        {
            v.push(n);
        }
        v
    }

    /// Go to an address (typed, pasted, from Find or from back/forward). A screen of the open mod or of Studio
    /// is followed; anything else gets a verdict instead of a silent jump.
    pub fn go(&mut self, a: &Address) -> Result<(), String> {
        let ok_pack = a.pack == STUDIO || Some(a.pack.as_str()) == self.open_mod().map(|m| m.folder.as_str());
        if !ok_pack {
            if let Some(i) = self.mods.iter().position(|m| m.folder == a.pack) {
                self.switch_mod(i);
            } else {
                return Err(format!("No mod {} in your mods folder", a.pack));
            }
        }
        match &a.target {
            Target::View { view, query } => {
                let w = Workspace::from_view(&format!("@{view}"))
                    .ok_or_else(|| format!("Studio has no screen @{view} yet"))?;
                if w == Workspace::Data && (self.open.is_none() || a.pack == STUDIO) {
                    return Err(words::t(words::DATA_SHOWS_A_MOD_OPEN_ONE).into());
                }
                if w == Workspace::Agents && (self.open.is_none() || a.pack == STUDIO) {
                    return Err(words::t(words::AGENTS_SHOW_A_MOD_OPEN_ONE).into());
                }
                if w == Workspace::Conflicts && (self.open.is_none() || a.pack == STUDIO) {
                    return Err(words::t(words::CONFLICTS_SHOW_A_MOD_OPEN_ONE).into());
                }
                if w == Workspace::Automation && (self.open.is_none() || a.pack == STUDIO) {
                    return Err(words::t(words::AUTOMATION_SHOW_A_MOD_OPEN_ONE).into());
                }
                if w == Workspace::Changes {
                    if self.open.is_none() || a.pack == STUDIO {
                        return Err(words::t(words::CHANGES_SHOWS_A_MOD_OPEN_ONE).into());
                    }
                    let m = changes::Mode::from_query(query).ok_or_else(|| format!("Changes has no view {a}"))?;
                    self.changes.mode = m;
                }
                // Data on one row (a place's or a district's from Changes).
                let asked = |n: &str| query.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
                if let (Workspace::Data, Some(kind)) = (w, asked("kind")) {
                    let kind = ob_studio::data::all_kinds()
                        .into_iter()
                        .find(|k| *k == kind)
                        .ok_or_else(|| format!("Data has no kind {kind}"))?;
                    self.career_ask(career::Ask::Data { kind, row: asked("row").unwrap_or_default() });
                    return Ok(());
                }
                self.workspace(w);
                Ok(())
            }
            Target::Item { kind, key, .. } if kind == ob_studio::changes::looks::TEXTURE => {
                // A texture has no view of its own yet: its row on Changes.
                if self.open.is_none() || a.pack == STUDIO {
                    return Err(words::t(words::CHANGES_SHOWS_A_MOD_OPEN_ONE).into());
                }
                self.workspace(Workspace::Changes);
                if !self.changes.focus_item(kind, &key.join("/")) {
                    return Err(format!("{} does not paint {}", a.pack, key.join("/")));
                }
                Ok(())
            }
            Target::Item { kind, .. } => {
                // The items' own places come with their workspaces (World, Races); until then show the workspace.
                let w = match kind.as_str() {
                    "placement" | "prop" | "road" => Workspace::World,
                    "race" => Workspace::Races,
                    _ => return Err(format!("Studio cannot show a {kind} yet")),
                };
                self.workspace(w);
                self.editor_go(a)
            }
        }
    }

    pub(super) fn switch_mod(&mut self, i: usize) {
        if self.open != Some(i) && !self.keep_typed() {
            // It belongs to the mod that is left: the text is named, then gone with it.
            let text = self.data.editing.take().or(self.mod_page.editing.take()).unwrap_or_default();
            self.verdict = Some(words::typed_dropped(&text));
        }
        self.ghost_pin = None;
        self.ghost_fixed = None;
        self.open = Some(i);
        self.repair_report = None;
        self.memories = Memories::load(&self.mods[i].dir);
        if self.nav.workspace == Workspace::Changes || self.nav.workspace == Workspace::Data {
            self.changes.ensure(Some(&self.mods[i].folder.clone()));
        }
        if self.nav.workspace == Workspace::Data {
            self.data_reload();
        }
        if self.nav.workspace == Workspace::Agents {
            self.agents.load(Some(&self.mods[i].folder.clone()));
        }
        self.load_lists(Some(&self.mods[i].folder.clone()));
        if self.nav.workspace == Workspace::Automation {
            self.automation.load(Some(&self.mods[i].folder.clone()));
        }
        if self.nav.workspace == Workspace::Mod {
            self.mod_page.load(Some(&self.mods[i].folder.clone()));
        } else {
            self.check_open();
        }
    }

    pub(super) fn workspace(&mut self, w: Workspace) {
        if w == Workspace::Changes || w == Workspace::Data {
            // Read again on every visit: World may have changed the mod since.
            match self.open_mod().map(|m| m.folder.clone()) {
                Some(f) => self.changes.load(&f),
                None => self.changes.ensure(None),
            }
            if w == Workspace::Data {
                if self.nav.workspace != Workspace::Data {
                    self.data_enter();
                } else {
                    self.data_reload();
                }
            }
        }
        if w == Workspace::Agents {
            let f = self.open_mod().map(|m| m.folder.clone());
            self.agents.load(f.as_deref());
        }
        if w == Workspace::Cars {
            self.cars_feed();
        }
        if w == Workspace::Live {
            self.live.live.load();
        }
        if w == Workspace::Career {
            self.career_feed();
        }
        if w == Workspace::Saves {
            // Only here: the game's profile folder is read when the page is opened, not before.
            self.saves.load(None);
        }
        if matches!(w, Workspace::Conflicts | Workspace::Extensions) {
            let f = self.open_mod().map(|m| m.folder.clone());
            self.load_lists(f.as_deref());
        }
        if w == Workspace::Automation {
            let f = self.open_mod().map(|m| m.folder.clone());
            self.automation.load(f.as_deref());
        }
        if w == Workspace::Mod || (self.nav.workspace.kind() == Kind::Tool && w.kind() == Kind::Page) {
            let f = self.open_mod().map(|m| m.folder.clone());
            self.mod_page.load(f.as_deref());
        }
        if self.nav.workspace != w {
            self.nav.workspace = w;
            self.nav.area = Area::View;
            self.nav.level = Level::Area;
            self.nav.drawer_open = false;
        }
        let here = self.address();
        self.places.go(here);
    }

    pub(super) fn layout_now(&self) -> Layout {
        let size = self.last.as_ref().map_or(vec2(1536.0, 864.0), |l| l.size);
        layout::layout(size.x, size.y, &self.want())
    }

    pub fn want(&self) -> Want {
        Want {
            legend: self.nav.legend(),
            memory: self.memories.get(self.nav.workspace),
            drawer_open: self.nav.drawer_open,
            reading: self.nav.workspace == Workspace::Runs,
            page_dock: self.nav.workspace == Workspace::Mod,
            wide: self.nav.workspace.wide(),
            ..Want::new(self.nav.workspace.kind())
        }
    }

    /// Run a command from a key (`pad` None) or a pad.
    /// Open on `w` as the launcher's `--workspace` asks (a window run). The same command as the rail's click, so the
    /// workspace's own entry work happens; a welcome note of a brand-new mod shows inside it, it does not replace it.
    pub fn open_on(&mut self, w: Workspace) {
        self.command(Command::Workspace(w), None);
    }

    pub fn command(&mut self, c: Command, pad: Option<InputKind>) {
        let l = self.layout_now();
        let before = self.nav.workspace;
        match c {
            Command::LastPlace => {
                self.nav.run(c, pad, &l);
                if let Some(a) = self.places.back().cloned() {
                    let _ = self.go_quiet(&a);
                }
                return;
            }
            Command::PrevWorkspace | Command::NextWorkspace
                if pad.is_some() && self.nav.workspace == Workspace::Live && self.nav.area == Area::View && !self.live.typing() =>
            {
                // LB / RB walk the Live page's tabs (Ctrl+PgUp / Ctrl+PgDn still step the rail).
                if self.live.live.walk_tab(if c == Command::NextWorkspace { 1 } else { -1 }) {
                    return;
                }
            }
            Command::NextPlace => {
                self.nav.run(c, pad, &l);
                if let Some(a) = self.places.forward().cloned() {
                    let _ = self.go_quiet(&a);
                }
                return;
            }
            Command::EditAddress => self.address_edit = self.address().to_string(),
            Command::Back if self.verdict.is_some() => {
                self.verdict = None;
                return;
            }
            // Out of the dock's Browser rows to its tabs.
            Command::Back if self.in_browser_dock() && !self.nav.find_open && !self.nav.address_text => {
                self.browser_dock_in = false;
                self.nav.level = Level::Area;
                return;
            }
            Command::Back if self.in_agents_dock() && !self.nav.find_open && !self.nav.address_text => {
                self.agents_dock_in = false;
                self.nav.level = Level::Area;
                return;
            }
            Command::Back if self.pick_armed() => {
                if let Some(s) = self.editor.as_mut().and_then(|h| h.app.state.as_mut()) {
                    s.pick_texture.armed = false;
                    s.status = words::t(words::PICK_CANCELLED).into();
                }
                return;
            }
            Command::CopyAddress => self.ctx.copy_text(self.address().to_string()),
            Command::Shading => {
                self.nav.run(c, pad, &l);
                self.next_shade();
                return;
            }
            Command::PopOut => {
                self.nav.run(c, pad, &l);
                self.pop_out_focused();
                return;
            }
            Command::NewMod => {
                self.nav.run(c, pad, &l);
                self.open_new_mod();
                return;
            }
            Command::ImportFile => {
                self.nav.run(c, pad, &l);
                self.open_import();
                return;
            }
            Command::Tutorial => {
                self.nav.run(c, pad, &l);
                if self.guide.is_some() {
                    self.guide_main()
                } else {
                    self.start_tutorial(guide::Tutorial::FirstMod)
                }
                return;
            }
            // In World and Races: the map editor's undo, redo and Test race.
            Command::Undo | Command::Redo | Command::Test if self.editing() => {
                self.nav.run(c, pad, &l);
                if let Some(app) = self.editor_app() {
                    match c {
                        Command::Undo => app.post_action(crate::editor::menu::Action::Undo),
                        Command::Redo => app.post_action(crate::editor::menu::Action::Redo),
                        _ => crate::editor::menu::post(&self.ctx, crate::editor::menu::Command::TestAgain),
                    }
                }
                return;
            }
            // Anywhere else: the same history, one step.
            Command::Undo | Command::Redo => {
                self.nav.run(c, pad, &l);
                self.history_step(c == Command::Redo);
                return;
            }
            // Anywhere else: the same test target, tested again (the editor's part takes it out of sight).
            Command::Test => {
                self.nav.run(c, pad, &l);
                self.test_again();
                return;
            }
            _ => {}
        }
        if let Some(w) = self.nav.run(c, pad, &l)
            && w != before
        {
            self.nav.workspace = before;
            self.workspace(w);
        }
        if self.nav.crumb_back && self.nav.workspace != Workspace::Home && self.nav.workspace.kind() == Kind::Page {
            // A page's back link: the place before.
            self.nav.crumb_back = false;
            self.command(Command::LastPlace, pad);
        }
    }

    /// Follow `a` without making a new place (back and forward).
    pub(super) fn go_quiet(&mut self, a: &Address) -> Result<(), String> {
        if let Target::View { view, query } = &a.target
            && let Some(w) = Workspace::from_view(&format!("@{view}"))
        {
            if w == Workspace::Changes
                && let Some(m) = changes::Mode::from_query(query)
            {
                self.changes.set_mode(m);
            }
            if w == Workspace::Mod {
                let f = self.open_mod().map(|m| m.folder.clone());
                self.mod_page.load(f.as_deref());
            }
            if w == Workspace::Agents {
                let f = self.open_mod().map(|m| m.folder.clone());
                self.agents.load(f.as_deref());
            }
            if w == Workspace::Automation {
                let f = self.open_mod().map(|m| m.folder.clone());
                self.automation.load(f.as_deref());
            }
            self.nav.workspace = w;
            self.nav.area = Area::View;
            self.nav.level = Level::Area;
            return Ok(());
        }
        Err("not a screen".into())
    }

    /// The pad's left stick, `x` in -1..1 (polled): on Looks it moves the before / after divider; elsewhere it does
    /// nothing. True when something moved (a redraw is wanted).
    pub fn stick(&mut self, x: f32, kind: InputKind) -> bool {
        if !self.on_looks_rows() || !self.looks.stick(x) {
            return false;
        }
        self.nav.input = kind;
        true
    }

    /// A pad button.
    pub fn pad(&mut self, b: Pad, kind: InputKind) {
        if self.verdict.is_some() && b == Pad::B && !self.dialog_up() {
            self.verdict = None;
            return;
        }
        self.verdict_seen();
        if self.close_ask.is_some() {
            self.nav.input = kind;
            match b {
                Pad::Left | Pad::Right => self.close_ask_key(egui::Key::ArrowLeft),
                Pad::A => self.close_ask_key(egui::Key::Enter),
                Pad::B => self.close_ask_key(egui::Key::Escape),
                _ => {}
            }
            return;
        }
        if self.strings_form.is_some() {
            self.nav.input = kind;
            match b {
                Pad::Up => self.strings_form_key(egui::Key::ArrowUp, false),
                Pad::Down => self.strings_form_key(egui::Key::ArrowDown, false),
                Pad::Left => self.strings_form_key(egui::Key::ArrowLeft, false),
                Pad::Right => self.strings_form_key(egui::Key::ArrowRight, false),
                Pad::A => self.strings_form_key(egui::Key::Enter, false),
                Pad::B => self.strings_form_key(egui::Key::Escape, false),
                _ => {}
            }
            return;
        }
        if self.live_form.is_some() {
            self.nav.input = kind;
            match b {
                Pad::Up => self.live_form_key(egui::Key::ArrowUp, false),
                Pad::Down => self.live_form_key(egui::Key::ArrowDown, false),
                Pad::Left => self.live_form_key(egui::Key::ArrowLeft, false),
                Pad::Right => self.live_form_key(egui::Key::ArrowRight, false),
                Pad::A => self.live_form_key(egui::Key::Enter, false),
                Pad::B => self.live_form_key(egui::Key::Escape, false),
                _ => {}
            }
            return;
        }
        if self.media_form.is_some() {
            self.nav.input = kind;
            match b {
                Pad::Up => self.media_form_key(egui::Key::ArrowUp, false),
                Pad::Down => self.media_form_key(egui::Key::ArrowDown, false),
                Pad::Left => self.media_form_key(egui::Key::ArrowLeft, false),
                Pad::Right => self.media_form_key(egui::Key::ArrowRight, false),
                Pad::A => self.media_form_key(egui::Key::Enter, false),
                Pad::B => self.media_form_key(egui::Key::Escape, false),
                _ => {}
            }
            return;
        }
        if self.engine_form.is_some() {
            self.nav.input = kind;
            match b {
                Pad::Up => self.engine_form_key(egui::Key::ArrowUp, false),
                Pad::Down => self.engine_form_key(egui::Key::ArrowDown, false),
                Pad::Left => self.engine_form_key(egui::Key::ArrowLeft, false),
                Pad::Right => self.engine_form_key(egui::Key::ArrowRight, false),
                Pad::A => self.engine_form_key(egui::Key::Enter, false),
                Pad::B => self.engine_form_key(egui::Key::Escape, false),
                _ => {}
            }
            return;
        }
        if self.import.is_some() {
            self.nav.input = kind;
            match b {
                Pad::Up => self.import_key(egui::Key::ArrowUp, false),
                Pad::Down => self.import_key(egui::Key::ArrowDown, false),
                Pad::A => self.import_key(egui::Key::Enter, false),
                Pad::B => self.import_key(egui::Key::Escape, false),
                _ => {}
            }
            return;
        }
        if self.new_mod.is_some() {
            self.nav.input = kind;
            match b {
                Pad::Up => self.new_mod_key(egui::Key::ArrowUp, false),
                Pad::Down => self.new_mod_key(egui::Key::ArrowDown, false),
                Pad::A => self.new_mod_key(egui::Key::Enter, false),
                Pad::B => self.new_mod_key(egui::Key::Escape, false),
                _ => {}
            }
            return;
        }
        if self.places_menu && b == Pad::B {
            self.places_menu = false;
            return;
        }
        if self.nav.find_open {
            // The Find list: the D-pad moves, A runs the entry, B closes.
            self.nav.input = kind;
            match b {
                Pad::Up => return self.find_step(-1),
                Pad::Down => return self.find_step(1),
                Pad::A => return self.find_enter(),
                _ => {}
            }
        }
        if self.on_spots() {
            let key = match b {
                Pad::Up => Some(egui::Key::ArrowUp),
                Pad::Down => Some(egui::Key::ArrowDown),
                Pad::Left => Some(egui::Key::ArrowLeft),
                Pad::Right => Some(egui::Key::ArrowRight),
                Pad::A => Some(egui::Key::Enter),
                _ => None,
            };
            if let Some(k) = key {
                self.nav.input = kind;
                self.spot_key(k, false);
                return;
            }
        }
        if self.on_home_rows() {
            let done = match b {
                Pad::Up => Some(self.home_step(-1)),
                Pad::Down => Some(self.home_step(1)),
                Pad::A => Some(self.home_activate()),
                _ => None,
            };
            if done.is_some() {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                return;
            }
        }
        if self.on_changes_rows() {
            let done = match b {
                Pad::Up => Some(self.changes.step_focus(-1, false)),
                Pad::Down => Some(self.changes.step_focus(1, false)),
                Pad::A => Some(self.changes.toggle_pick()),
                _ => None,
            };
            if done.is_some() {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                return;
            }
        }
        if self.on_data_rows() {
            let done = match b {
                Pad::Up if !self.data.typing() => Some(self.data.step_row(-1, false)),
                Pad::Down if !self.data.typing() => Some(self.data.step_row(1, false)),
                Pad::Left if !self.data.typing() => Some(self.data.step_col(-1, false)),
                Pad::Right if !self.data.typing() => Some(self.data.step_col(1, false)),
                Pad::View if !self.data.typing() => {
                    self.data.toggle_extend();
                    Some(true)
                }
                Pad::A => {
                    self.data_activate();
                    Some(true)
                }
                Pad::B if self.data.back() => Some(true),
                _ => None,
            };
            if done.is_some() {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                return;
            }
        }
        if self.nav.workspace == Workspace::Runs
            && self.nav.area == Area::Left
            && self.editing()
            && matches!(b, Pad::Up | Pad::Down | Pad::A)
        {
            // The list in the left panel: the D-pad moves over the runs, A opens the one it is on (Compare,
            // Rename and Delete are in X's menu).
            self.nav.input = kind;
            self.nav.level = Level::Row;
            match b {
                Pad::Up => self.runs.step(&self.ctx.clone(), -1),
                Pad::Down => self.runs.step(&self.ctx.clone(), 1),
                _ => self.runs.key = Some(egui::Key::Enter),
            }
            return;
        }
        if self.on_browser_rows() {
            let handled = match b {
                Pad::Up => Some(self.browser.step_focus(-1)).map(|_| None),
                Pad::Down => Some(self.browser.step_focus(1)).map(|_| None),
                Pad::Left => Some(self.browser.step_chip(-1)).map(|_| None),
                Pad::Right => Some(self.browser.step_chip(1)).map(|_| None),
                Pad::A => Some(self.browser.activate()),
                Pad::X => Some(self.browser.export_or_area_act()),
                _ => None,
            };
            if let Some(act) = handled {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                if let Some(a) = act {
                    self.browser_act(a);
                }
                return;
            }
        }
        if self.on_looks_rows() {
            let handled = match b {
                Pad::Up => Some(self.looks.step_focus(-1)).map(|_| None),
                Pad::Down => Some(self.looks.step_focus(1)).map(|_| None),
                // ◀ ▶ move the before / after divider; X chooses which of the three buttons A presses.
                Pad::Left => Some(self.looks.nudge(-looks::STEP)).map(|_| None),
                Pad::Right => Some(self.looks.nudge(looks::STEP)).map(|_| None),
                Pad::X => Some(self.looks.step_button(1)).map(|_| None),
                Pad::A => Some(self.looks.activate()),
                _ => None,
            };
            if let Some(act) = handled {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                if let Some(a) = act {
                    self.looks_act(a);
                }
                return;
            }
        }
        if self.on_bench_rows() {
            let act = match b {
                Pad::Up => Some(self.bench.vertical(-1, false)),
                Pad::Down => Some(self.bench.vertical(1, false)),
                Pad::Left => Some(self.bench.horizontal(-1, false)),
                Pad::Right => Some(self.bench.horizontal(1, false)),
                Pad::A => Some(self.bench.activate()),
                Pad::B if self.bench.back() => Some(None),
                _ => None,
            };
            if let Some(act) = act {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                if let Some(a) = act {
                    self.bench_ask(a);
                }
                return;
            }
        }
        if self.on_career_rows() {
            let act = match b {
                Pad::Up => {
                    self.career.vertical(-1);
                    Some(None)
                }
                Pad::Down => {
                    self.career.vertical(1);
                    Some(None)
                }
                Pad::Left => {
                    self.career.horizontal(-1);
                    Some(None)
                }
                Pad::Right => {
                    self.career.horizontal(1);
                    Some(None)
                }
                Pad::A => Some(self.career.activate()),
                Pad::B if self.career.back() => Some(None),
                _ => None,
            };
            if let Some(act) = act {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                if let Some(a) = act {
                    self.career_ask(a);
                }
                return;
            }
        }
        if self.on_hud_rows() {
            let act = match b {
                Pad::Up => Some(self.hud.step_focus(-1)).map(|_| None),
                Pad::Down => Some(self.hud.step_focus(1)).map(|_| None),
                Pad::Left => Some(self.hud.change(-1, false)),
                Pad::Right => Some(self.hud.change(1, false)),
                Pad::A => Some(self.hud.activate()),
                Pad::B if self.hud.back() => Some(None),
                _ => None,
            };
            if let Some(act) = act {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                if let Some(a) = act {
                    self.hud_act(a);
                }
                return;
            }
        }
        if self.on_settings_rows() && self.settings.pad(b) {
            self.nav.input = kind;
            return;
        }
        if self.on_settings_rows() {
            let act = match b {
                Pad::Up => Some(self.settings.step_focus(-1)).map(|_| None),
                Pad::Down => Some(self.settings.step_focus(1)).map(|_| None),
                Pad::Left => Some(self.settings.change(-1)),
                Pad::Right => Some(self.settings.change(1)),
                Pad::A => Some(self.settings.activate()),
                Pad::B if self.settings.back() => Some(None),
                _ => None,
            };
            if let Some(act) = act {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                if let Some(a) = act {
                    self.settings_act(a);
                }
                return;
            }
        }
        if self.on_agents_rows() {
            let act = match b {
                Pad::Up => Some(self.agents.step_focus(-1)).map(|_| None),
                Pad::Down => Some(self.agents.step_focus(1)).map(|_| None),
                Pad::Left => Some(self.agents.change(-1)),
                Pad::Right => Some(self.agents.change(1)),
                Pad::A => Some(self.agents.activate()),
                _ => None,
            };
            if let Some(act) = act {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                if let Some(a) = act {
                    self.agents_act(a);
                }
                return;
            }
        }
        if self.on_lists_rows() {
            let mut handled = true;
            if let Some(page) = self.lists_open() {
                match b {
                    Pad::Up => _ = page.step_focus(-1),
                    Pad::Down => _ = page.step_focus(1),
                    Pad::Left => page.change(-1),
                    Pad::Right => page.change(1),
                    Pad::A => _ = page.activate(),
                    Pad::B if page.back() => {}
                    // Live: X opens the action panel on the focused row, Y undoes the newest action in its window.
                    Pad::X if page.which == super::lists::Which::Live && !page.typing() => page.live_panel(),
                    Pad::Y if page.which == super::lists::Which::Live && !page.typing() => page.live_undo_newest(),
                    _ => handled = false,
                }
            }
            if handled {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                return;
            }
        }
        if self.on_automation_rows() {
            let act = match b {
                Pad::Up => Some(self.automation.step_focus(-1)).map(|_| None),
                Pad::Down => Some(self.automation.step_focus(1)).map(|_| None),
                Pad::Left => Some(self.automation.change(-1)),
                Pad::Right => Some(self.automation.change(1)),
                Pad::A => Some(self.automation.activate()),
                Pad::B if self.automation.back() => Some(None),
                _ => None,
            };
            if let Some(act) = act {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                if let Some(a) = act {
                    self.automation_act(a);
                }
                return;
            }
        }
        if self.on_mod_rows() {
            let act = match b {
                Pad::Up => Some(self.mod_page.step_focus(-1)).map(|_| None),
                Pad::Down => Some(self.mod_page.step_focus(1)).map(|_| None),
                Pad::A => Some(self.mod_page.activate()),
                Pad::B if self.mod_page.back() => Some(None),
                _ => None,
            };
            if let Some(act) = act {
                self.nav.input = kind;
                self.nav.level = Level::Row;
                if let Some(a) = act {
                    self.mod_act(a);
                }
                return;
            }
        }
        // A page's own command on a pad button: read while that page's rows have the focus.
        if let Some(id) = bindings::pad_local(b, self.nav.workspace)
            && self.local_ready(id)
        {
            self.nav.input = kind;
            self.run_local(id);
            return;
        }
        if let Some(c) = nav::pad_command(b) {
            self.command(c, Some(kind));
        }
    }

    /// Whether page command `id` is read now: the page is shown and its rows (not a text field) have the focus, as for
    /// its key.
    fn local_ready(&self, id: &str) -> bool {
        match id.split('.').next() {
            Some("data") => self.on_data_rows() && !self.data.typing(),
            Some("bench") => self.on_bench_rows() && !self.bench.typing(),
            Some("browser") => self.on_browser_rows(),
            Some("looks") => self.on_looks_rows(),
            Some("runs") => self.nav.workspace == Workspace::Runs && self.runs.row_focused(&self.ctx),
            Some("stream") => self.editing() && self.nav.workspace == Workspace::World,
            _ => false,
        }
    }

    /// Page command `id`, as its key does it (the key and the pad button both come here).
    fn run_local(&mut self, id: &str) {
        match id {
            "data.select_all" => {
                self.data.select_all();
            }
            "data.export" => self.data_ask(Some(data::Ask::Export)),
            "data.import" => self.data_ask(Some(data::Ask::Import)),
            "data.add_language" => self.data_ask(Some(data::Ask::AddLanguage)),
            "data.add_string" => self.data_ask(Some(data::Ask::AddString)),
            "data.dyno_prev" | "data.dyno_next" => {
                if self.data.on_dyno() {
                    self.data.dyno.step_car(if id == "data.dyno_prev" { -1 } else { 1 });
                }
            }
            "bench.run" => self.bench.run(),
            "bench.prove" => self.bench.go_key(bench::Start::Prove),
            "bench.find" => self.bench.go_key(bench::Start::Find),
            "bench.spin" => self.bench.turn_key(),
            "stream.open" => {
                self.bottom_tab = BottomTab::Editor;
                self.editor_pick_tab(crate::editor::stream_tab::TAB);
            }
            "browser.export" => match self.browser.export_act() {
                Some(a) => self.browser_act(a),
                None => self.verdict = Some(words::t(words::CHOOSE_A_MODEL_OR_SOUND_TO_EXPORT).into()),
            },
            "browser.export_area" => self.browser_act(browser::Act::ExportArea),
            "browser.import" => match self.browser.import_act() {
                Some(a) => self.browser_act(a),
                None => self.verdict = Some(words::t(words::CHOOSE_A_MODEL_TO_BRING_BACK).into()),
            },
            "browser.engine_use" => match self.browser.engine_use_act() {
                Some(a) => self.browser_act(a),
                None => self.verdict = Some(words::t(words::CHOOSE_AN_ENGINE_RECORDING).into()),
            },
            "browser.engine_add" => self.browser_act(browser::Act::AddEngine),
            "browser.media_add" => self.browser_act(browser::Act::AddMedia),
            "browser.media_remove" => match self.browser.media_remove_act() {
                Some(a) => self.browser_act(a),
                None => self.verdict = Some(words::t(words::MEDIA_CHOOSE_FILE).into()),
            },
            "browser.media_undo" => self.browser_act(browser::Act::RestoreMedia),
            "browser.watch" => match self.browser.watch_act() {
                Some(a) => self.browser_act(a),
                None => self.verdict = Some(words::t(words::CHOOSE_A_MODEL_TO_WATCH).into()),
            },
            "looks.blank" => {
                if let Some(a) = self.looks.blank_act() {
                    self.looks_act(a);
                }
            }
            "looks.pick" => {
                if let Some(a) = self.looks.pick_act() {
                    self.looks_act(a);
                }
            }
            "looks.swap" => self.looks.swap_sides(),
            "looks.layout" => self.looks.toggle_layout(),
            _ if id.starts_with("runs.") => {
                self.runs.key = super::keymap::LOCAL.iter().find(|l| l.id == id).map(|l| l.key.key);
            }
            _ => {}
        }
    }

    // --- a new mod -------------------------------------------------------------------------------------------

    /// Open the New mod dialog (Home's Empty map mod, File ▸ New mod…, Ctrl+N).
    pub fn open_new_mod(&mut self) {
        self.nav.find_open = false;
        self.nav.address_text = false;
        self.verdict = None;
        if self.new_mod.is_none() {
            self.new_mod = Some(new_mod::Dialog::new());
        }
    }

    /// Whether a dialog of the shell's own is up (it has the keys and the pad).
    pub fn dialog_up(&self) -> bool {
        self.close_ask.is_some() || self.new_mod.is_some() || self.import.is_some() || self.strings_form.is_some() || self.live_form.is_some() || self.engine_form.is_some() || self.media_form.is_some()
    }

    /// Open the Import dialog (the Mod page's Import row, File ▸ Import…, Ctrl+Shift+I): a file goes into the open
    /// mod, so without one the window says so.
    pub fn open_import(&mut self) {
        self.nav.find_open = false;
        self.nav.address_text = false;
        self.verdict = None;
        if self.open_mod().is_none() {
            self.verdict = Some(words::t(words::IMPORT_OPEN_A_MOD_FIRST).to_string());
            return;
        }
        if self.import.is_none() {
            self.import = Some(super::import_dialog::Dialog::new());
        }
    }

    /// File ▸ Export as mod pack… with no editor on screen: the open mod's pack in the exports folder, under its
    /// own file name; a mod whose textures come from the game's pixels is refused with the reason, as the editor's
    /// dialog asks first.
    fn export_pack_here(&mut self) {
        let Some(m) = self.open_mod() else { return };
        let (dir, folder) = (m.dir.clone(), m.folder.clone());
        let opts = ob_studio::share::PackOpts::default();
        let to = ob_core::platform::dirs::exports().join(ob_studio::share::pack_file_name(&folder, &opts));
        self.verdict = Some(match ob_studio::share::export_pack(&dir, &folder, &to, &opts) {
            Ok(e) => format!("Exported {folder} as a mod pack to {}", e.to.display()),
            Err(e) => format!("Could not export: {e}"),
        });
    }

    fn import_key(&mut self, key: egui::Key, shift: bool) {
        use super::import_dialog::Ask;
        let Some(dir) = self.open_mod().map(|m| m.dir.clone()) else {
            self.import = None;
            return;
        };
        let Some(d) = self.import.as_mut() else { return };
        let ask = match key {
            egui::Key::Tab => {
                d.step(if shift { -1 } else { 1 });
                None
            }
            egui::Key::ArrowDown => {
                d.step(1);
                None
            }
            egui::Key::ArrowUp => {
                d.step(-1);
                None
            }
            egui::Key::Enter => d.activate(&dir),
            egui::Key::Escape => Some(Ask::Cancel),
            _ => None,
        };
        if let Some(a) = ask {
            self.import_ask(a);
        }
    }

    fn import_ask(&mut self, a: super::import_dialog::Ask) {
        use super::import_dialog::Ask;
        match a {
            Ask::Cancel => self.import = None,
            Ask::Import(file) => {
                let Some((dir, folder)) = self.open_mod().map(|m| (m.dir.clone(), m.folder.clone())) else {
                    self.import = None;
                    return;
                };
                match ob_studio::import::import(&file, &dir) {
                    Ok(written) => {
                        self.import = None;
                        self.mod_page.load(Some(&folder));
                        self.mod_page.note = Some((
                            ob_look::lamp::Mark::Ok,
                            format!("{} {}", words::t(words::IMPORT_DONE), written.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")),
                        ));
                    }
                    Err(e) => {
                        if let Some(d) = self.import.as_mut() {
                            d.forget();
                            d.failed = Some(e.to_string());
                        }
                    }
                }
            }
        }
    }

    /// Use for a car on the engine recording `name`: the car starts on the Bench's.
    pub fn engine_form_use(&mut self, name: String) {
        self.verdict = None;
        if self.open_mod().is_none() {
            self.verdict = Some(words::t(words::IMPORT_OPEN_A_MOD_FIRST).to_string());
            return;
        }
        let Some(game) = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone() else {
            self.verdict = Some(words::t(words::GAME_FOLDER_NOT_SET).into());
            return;
        };
        let mut cars = ob_studio::engine_sounds::car_types(&game);
        let added = self.doc_text(ob_studio::cars::FILE);
        cars.extend(ob_studio::cars::read(added.as_deref()).unwrap_or_default().cars.into_iter().map(|c| c.name));
        self.engine_form = Some(super::engine_form::Dialog::use_for_car(name, cars, self.bench.car.as_deref()));
    }

    /// Add a recording: a GIN file into the open mod.
    pub fn engine_form_add(&mut self) {
        self.verdict = None;
        if self.open_mod().is_none() {
            self.verdict = Some(words::t(words::IMPORT_OPEN_A_MOD_FIRST).to_string());
            return;
        }
        self.engine_form = Some(super::engine_form::Dialog::add_recording());
    }

    /// Add a file: a sound, a speech line or a movie into the open mod.
    pub fn media_form_open(&mut self) {
        self.verdict = None;
        if self.open_mod().is_none() {
            self.verdict = Some(words::t(words::IMPORT_OPEN_A_MOD_FIRST).to_string());
            return;
        }
        let game = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone();
        self.media_form = Some(super::media_form::Dialog::new(game));
    }

    fn media_form_key(&mut self, key: egui::Key, shift: bool) {
        use super::media_form::Ask;
        let Some(d) = self.media_form.as_mut() else { return };
        let ask = match key {
            egui::Key::Tab => {
                d.step(if shift { -1 } else { 1 });
                None
            }
            egui::Key::ArrowDown => {
                d.step(1);
                None
            }
            egui::Key::ArrowUp => {
                d.step(-1);
                None
            }
            egui::Key::ArrowLeft => {
                d.pick(-1);
                None
            }
            egui::Key::ArrowRight => {
                d.pick(1);
                None
            }
            egui::Key::Enter => d.activate(),
            egui::Key::Escape => Some(Ask::Cancel),
            _ => None,
        };
        if let Some(a) = ask {
            self.media_form_ask(a);
        }
    }

    fn media_form_ask(&mut self, a: super::media_form::Ask) {
        use super::media_form::Ask;
        let Some((dir, folder)) = self.open_mod().map(|m| (m.dir.clone(), m.folder.clone())) else {
            self.media_form = None;
            return;
        };
        let game = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone();
        match a {
            Ask::Cancel => self.media_form = None,
            Ask::Add { file, audio, place } => match ob_studio::media_files::add(&dir, game.as_deref(), &file, audio.as_deref(), &place) {
                Ok(done) => {
                    self.media_form = None;
                    self.browser.reload_media();
                    self.mod_page.load(Some(&folder));
                    self.verdict = Some(words::media_added(&done.place.describe(), &done.replaced));
                }
                Err(e) => {
                    if let Some(d) = self.media_form.as_mut() {
                        d.forget();
                        d.failed = Some(e.why);
                    }
                }
            },
        }
    }

    fn engine_form_key(&mut self, key: egui::Key, shift: bool) {
        use super::engine_form::Ask;
        let Some(d) = self.engine_form.as_mut() else { return };
        let ask = match key {
            egui::Key::Tab => {
                d.step(if shift { -1 } else { 1 });
                None
            }
            egui::Key::ArrowDown => {
                d.step(1);
                None
            }
            egui::Key::ArrowUp => {
                d.step(-1);
                None
            }
            egui::Key::ArrowLeft => {
                d.pick(-1);
                None
            }
            egui::Key::ArrowRight => {
                d.pick(1);
                None
            }
            egui::Key::Enter => d.activate(),
            egui::Key::Escape => Some(Ask::Cancel),
            _ => None,
        };
        if let Some(a) = ask {
            self.engine_form_ask(a);
        }
    }

    fn engine_form_ask(&mut self, a: super::engine_form::Ask) {
        use super::engine_form::Ask;
        let Some((dir, folder)) = self.open_mod().map(|m| (m.dir.clone(), m.folder.clone())) else {
            self.engine_form = None;
            return;
        };
        let game = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone();
        let all = ob_studio::engine_sounds::list(game.as_deref(), Some(&dir));
        let done: Result<String, String> = match a {
            Ask::Cancel => {
                self.engine_form = None;
                return;
            }
            Ask::Use { recording, car, levels } => {
                ob_studio::engine_sounds::assign_named(&dir, game.as_deref(), &all, &car, &levels, Some(&recording), None)
                    .map(|a| words::engine_use_done(&a.car, a.recording.as_deref().unwrap_or_default()))
                    .map_err(|e| e.why)
            }
            Ask::Add { file, name } => {
                ob_studio::engine_sounds::add_file(&dir, &all, &file, Some(&name)).map(|a| words::engine_added(&a.name, a.replaces)).map_err(|e| e.why)
            }
        };
        match done {
            Ok(line) => {
                self.engine_form = None;
                self.browser.reload_engines();
                self.mod_page.load(Some(&folder));
                self.verdict = Some(line);
            }
            Err(e) => {
                if let Some(d) = self.engine_form.as_mut() {
                    d.forget();
                    d.failed = Some(e);
                }
            }
        }
    }

    /// Home's templates: the New mod dialog, the mod to start from `t`; the sample: opened (made the first time).
    pub fn open_template(&mut self, t: Template) {
        if t == Template::Sample {
            return self.open_sample();
        }
        self.open_new_mod();
        if let Some(d) = self.new_mod.as_mut() {
            d.template = t;
        }
    }

    /// The sample race pack: your copy of it opened on Home (made from the template the first time; your changes
    /// to it stay yours).
    pub fn open_sample(&mut self) {
        if !self.mods.iter().any(|m| m.folder == SAMPLE_FOLDER) {
            if let Err(e) = self.create_mod_from(SAMPLE_FOLDER, words::t(words::SAMPLE_RACE_PACK), Template::Sample) {
                log::warn!("studio: the sample: {e}");
                return;
            }
        }
        self.mods = home::all(&self.maps);
        if let Some(i) = self.mods.iter().position(|m| m.folder == SAMPLE_FOLDER) {
            self.switch_mod(i);
        }
        self.workspace(Workspace::Home);
        self.home_focus = 0;
    }

    /// A key in the New mod dialog: Tab / arrows move, Enter takes, Esc cancels.
    fn new_mod_key(&mut self, key: egui::Key, shift: bool) {
        let maps = self.maps.clone();
        let Some(d) = self.new_mod.as_mut() else { return };
        let ask = match key {
            egui::Key::Tab => {
                d.step(if shift { -1 } else { 1 });
                None
            }
            egui::Key::ArrowDown => {
                d.step(1);
                None
            }
            egui::Key::ArrowUp => {
                d.step(-1);
                None
            }
            egui::Key::Enter => d.activate(&maps),
            egui::Key::Escape => Some(new_mod::Ask::Cancel),
            _ => None,
        };
        if let Some(a) = ask {
            self.new_mod_ask(a);
        }
    }

    fn new_mod_ask(&mut self, a: new_mod::Ask) {
        match a {
            new_mod::Ask::Cancel => self.new_mod = None,
            new_mod::Ask::Create { folder, name, template } => match self.create_mod_from(&folder, &name, template) {
                Ok(()) => self.new_mod = None,
                Err(e) => {
                    if let Some(d) = self.new_mod.as_mut() {
                        d.failed = Some(e.to_string());
                    }
                }
            },
        }
    }

    /// Make the mod `name` in `folder` (the way every program makes one) and open it on Home, which says "Your new
    /// mod is ready".
    pub fn create_mod(&mut self, folder: &str, name: &str) -> Result<(), ob_studio::create::Refused> {
        self.create_mod_from(folder, name, Template::Empty)
    }

    /// [`Studio::create_mod`], the mod starting from `template`.
    pub fn create_mod_from(
        &mut self,
        folder: &str,
        name: &str,
        template: Template,
    ) -> Result<(), ob_studio::create::Refused> {
        ob_studio::create::create_from(&self.maps, folder, name, crate::editor::app::DEFAULT_REGION, template)?;
        self.mods = home::all(&self.maps);
        if let Some(i) = self.mods.iter().position(|m| m.folder == folder) {
            self.switch_mod(i);
        }
        if let Some(g) = self.guide.as_mut().filter(|g| g.step == guide::Step::MakeMod) {
            g.made = Some(folder.to_string());
        }
        self.workspace(Workspace::Home);
        self.home_focus = 0;
        Ok(())
    }

    // --- Home's controls ------------------------------------------------------------------------------------

    /// Your mods in Home's order: the open one first.
    fn home_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.mods.len()).collect();
        order.sort_by_key(|i| Some(*i) != self.open);
        order
    }

    /// Home's controls in their order: the card's actions, your mods, then Empty map mod.
    pub fn home_targets(&self) -> Vec<HomeAct> {
        let mut v = match self.open_mod() {
            _ if self.guide.is_some() => vec![HomeAct::GuideMain, HomeAct::GuideSecond],
            Some(m) if m.repairable => vec![HomeAct::Repair, HomeAct::OpenAMod],
            Some(m) if m.unreadable().is_some() => vec![HomeAct::ShowFolder, HomeAct::OpenAMod],
            Some(_) => vec![HomeAct::GoToWorld, HomeAct::MakeARace],
            None => vec![HomeAct::OpenAMod, HomeAct::NewMod],
        };
        v.extend(PLACES.into_iter().take(self.home_places).map(HomeAct::Place));
        if self.guide.is_none() {
            v.extend(guide::Tutorial::ALL.map(HomeAct::StartTutorial));
        }
        v.extend(self.home_order().into_iter().take(self.home_rows.min(6)).map(HomeAct::Mod));
        if self.home_more {
            v.push(HomeAct::MoreMods);
        }
        v.push(HomeAct::NewMod);
        v.extend(NEW_ROWS[1..].iter().take(self.home_new.saturating_sub(1)).map(|t| HomeAct::Template(*t)));
        v
    }

    fn home_step(&mut self, d: i32) {
        let n = self.home_targets().len() as i32;
        self.home_focus = (self.home_focus as i32 + d).clamp(0, n - 1) as usize;
    }

    fn home_activate(&mut self) {
        if let Some(a) = self.home_targets().get(self.home_focus).copied() {
            self.home_act(a);
        }
    }

    pub(super) fn home_act(&mut self, a: HomeAct) {
        match a {
            HomeAct::Repair => self.repair_open(),
            HomeAct::ShowFolder => self.show_folder(),
            HomeAct::GoToWorld => self.workspace(Workspace::World),
            HomeAct::MakeARace => self.workspace(Workspace::Races),
            HomeAct::OpenAMod => self.find_mods(),
            HomeAct::NewMod => self.open_new_mod(),
            HomeAct::Mod(i) => {
                self.switch_mod(i);
                self.home_focus = 0;
            }
            HomeAct::MoreMods => self.find_mods(),
            HomeAct::Place(w) => self.workspace(w),
            HomeAct::StartTutorial(t) => self.start_tutorial(t),
            HomeAct::Template(t) => self.open_template(t),
            HomeAct::GuideMain => self.guide_main(),
            HomeAct::GuideSecond => self.guide_second(),
        }
    }

    /// Home's controls have the keys (↑ ↓, Enter / A): its page has focus and nothing is typed or open.
    fn on_home_rows(&self) -> bool {
        self.nav.workspace == Workspace::Home
            && self.nav.area == Area::View
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
            && !self.dialog_up()
    }

    /// The Browser's lines have the keys (↑ ↓, Enter / A, ← → on its chips), the search field the typed letters.
    pub(super) fn on_browser_rows(&self) -> bool {
        (self.nav.workspace == Workspace::Browser && self.nav.area == Area::View || self.in_browser_dock())
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
            && !self.dialog_up()
    }

    /// The keys and the pad are in the right dock's Browser tab.
    pub(super) fn in_browser_dock(&self) -> bool {
        self.browser_dock_in
            && self.nav.area == Area::Right
            && self.dock_tab() == RightTab::Browser
            && (self.nav.workspace.kind() == Kind::Tool || self.nav.workspace == Workspace::Mod)
    }

    /// The keys and the pad are in the Agents tab of the right or the bottom dock.
    pub(super) fn in_agents_dock(&self) -> bool {
        self.agents_dock_in
            && match self.nav.area {
                Area::Right => self.dock_tab() == RightTab::Agents && self.nav.workspace.kind() == Kind::Tool,
                Area::Bottom => self.bottom_tab == BottomTab::Agents,
                _ => false,
            }
    }

    /// The right dock's tab now: the Mod page's dock holds the Browser only.
    pub(super) fn dock_tab(&self) -> RightTab {
        if self.nav.workspace == Workspace::Mod { RightTab::Browser } else { self.right_tab }
    }

    /// The Looks rows have the keys (↑ ↓, Enter / A), the search field the typed letters.
    pub(super) fn on_looks_rows(&self) -> bool {
        self.nav.workspace == Workspace::Looks
            && self.nav.area == Area::View
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
            && !self.dialog_up()
    }

    /// Do what the Looks page asks: open a texture in the paint program (and watch it), or wait in World for a
    /// click on a surface.
    /// The Bench rows have the keys (↑ ↓ ← →, Enter / A, Esc / B; R and Space).
    pub(super) fn on_bench_rows(&self) -> bool {
        self.nav.workspace == Workspace::Bench
            && self.nav.area == Area::View
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
            && !self.dialog_up()
    }

    /// The mod's car overlay file as its history holds it now (the editor's, when it has the mod open).
    fn bench_text(&self) -> Option<String> {
        let folder = self.open_mod()?.folder.clone();
        let file = ob_studio::records::file_of(ob_studio::records::CAR);
        let hosted = self
            .editor
            .as_ref()
            .and_then(|h| h.app.state.as_ref())
            .filter(|s| s.session.folder == folder)
            .and_then(|s| s.session.history.as_ref());
        match hosted {
            Some(h) => h.doc(file).map(str::to_string),
            None => std::fs::read_to_string(self.maps.join(&folder).join(file)).ok(),
        }
    }

    /// What the Bench's Runs and Find views read: the open mod's runs, the player's mods, the game.
    fn bench_env(&mut self) -> bench::Env {
        let runs_dir = self.open_mod().map(|m| ob_studio::runs::library::dir(&self.maps, &m.folder));
        bench::Env {
            runs_dir,
            mods_dir: ob_assets::mod_packs::mods_dir(),
            exe: crate::editor::testplay::game_exe(),
            game_root: self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone(),
        }
    }

    /// The open mod as the game plays it (its run copy, written now), for the rate check and the search: from the
    /// editor when it has the mod open, else from the mod's file.
    fn bench_run_copy(&self) -> Option<std::path::PathBuf> {
        let folder = self.open_mod()?.folder.clone();
        let hosted = self.editor.as_ref().and_then(|h| h.app.state.as_ref()).filter(|s| s.session.folder == folder);
        if let Some(s) = hosted {
            return crate::editor::testplay::write_run_copy(s).ok();
        }
        let map = ob_map::tools::map::store::read_file(&self.maps.join(&folder).join(ob_map::tools::map::store::FILE)).ok()?;
        ob_map::tools::map::store::write_run_copy(&self.maps, &folder, &map).ok()
    }

    /// What the Bench's Dyno asks: the same edits, opt-in and test drive as the Data page's, with the note shown on
    /// the Bench.
    pub(super) fn bench_ask(&mut self, a: data::Ask) {
        match a {
            data::Ask::Dyno { edits, label } => {
                self.dyno_edits(&edits, &label);
                self.bench.note = self.data.note.take();
            }
            data::Ask::Beyond(on) => {
                self.dyno_beyond(on);
                self.bench.note = self.data.note.take();
            }
            data::Ask::TestDrive => self.command(Command::Test, None),
            _ => {}
        }
    }

    /// The Career board has the keys (↑ ↓ ← →, Enter / A, Esc / B).
    pub(super) fn on_career_rows(&self) -> bool {
        self.nav.workspace == Workspace::Career
            && self.nav.area == Area::View
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
            && !self.dialog_up()
    }

    /// The HUD rows have the keys (↑ ↓ ← →, Enter / A, Esc / B).
    pub(super) fn on_hud_rows(&self) -> bool {
        self.nav.workspace == Workspace::Hud
            && self.nav.area == Area::View
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
            && !self.dialog_up()
    }

    /// The mod's HUD layout file as its history holds it now (the editor's, when it has the mod open).
    fn hud_text(&self) -> Option<String> {
        self.doc_text(ob_studio::hud::FILE)
    }

    /// A document of the open mod as its history holds it now (the editor's, when it has the mod open).
    pub(super) fn doc_text(&self, doc: &str) -> Option<String> {
        let folder = self.open_mod()?.folder.clone();
        let hosted = self
            .editor
            .as_ref()
            .and_then(|h| h.app.state.as_ref())
            .filter(|s| s.session.folder == folder)
            .and_then(|s| s.session.history.as_ref());
        match hosted {
            Some(h) => h.doc(doc).map(str::to_string),
            None => std::fs::read_to_string(self.maps.join(&folder).join(doc)).ok(),
        }
    }

    /// The Cars workspace is given what the window knows: the game's car names and the mod's list of added cars.
    pub(super) fn cars_feed(&mut self) {
        let bases: Vec<String> = self
            .records_of(ob_studio::records::CAR)
            .map(|o| o.iter().map(|r| ob_asset_format::records::record_name(ob_studio::records::CAR, r)).collect())
            .unwrap_or_default();
        let text = self.doc_text(ob_studio::cars::FILE);
        let has_mod = self.open_mod().is_some();
        self.cars.cars.feed(bases, text.as_deref(), has_mod);
        // The add-on parts file is read as it is: the history keeps no copy of it.
        let parts = self.doc_text(ob_assets::car::addon_parts::FILE).or_else(|| {
            let folder = self.open_mod()?.folder.clone();
            std::fs::read_to_string(self.maps.join(folder).join(ob_assets::car::addon_parts::FILE)).ok()
        });
        self.cars.cars.feed_parts(parts.as_deref());
        // The add-on vinyls likewise, with the mod's folder for their pictures.
        if let Some(folder) = self.open_mod().map(|m| self.maps.join(&m.folder)) {
            let vinyls = std::fs::read_to_string(folder.join(ob_assets::car::addon_vinyls::FILE)).ok();
            self.cars.cars.feed_vinyls(vinyls.as_deref(), &folder);
        } else {
            self.cars.cars.feed_vinyls(None, std::path::Path::new(""));
        }
        let reg = self.pack_registry(text.clone());
        self.cars.cars.set_registry(reg);
        self.cars_events();
        let others = self.open_mod().map(|m| ob_studio::cars::others_of(&m.dir)).unwrap_or_default();
        self.cars.cars.set_others(others);
        self.builds_feed();
    }

    /// The career's event names go to the Cars workspace, read once per game folder.
    fn cars_events(&mut self) {
        let game = self.game.clone().flatten();
        if self.cars_events_of.as_ref().is_some_and(|(g, _)| *g == game) {
            return;
        }
        let events = game.as_deref().and_then(|g| ob_studio::cars::career_events(g).ok()).unwrap_or_default();
        self.cars.cars.set_events(events.clone());
        self.cars_events_of = Some((game, events));
    }

    /// The registry over the game's data for the open mod's list of added cars (`text`), made again only when the game,
    /// the list or the mod changes; None without the game or a mod. The Cars workspace and the car builds both ask
    /// their questions of it.
    fn pack_registry(&mut self, text: Option<String>) -> Option<std::sync::Arc<ob_studio::cars::PackRegistry>> {
        let has_mod = self.open_mod().is_some();
        let game = self.game.clone().flatten();
        let dir = self.open_mod().map(|m| m.dir.clone());
        let key: CarsKey = (game.clone(), text.clone(), dir.clone());
        if self.cars_registry.as_ref().is_none_or(|(k, _)| *k != key) {
            let reg = game
                .as_deref()
                .filter(|_| has_mod)
                .and_then(|g| ob_studio::cars::PackRegistry::open(g, text.as_deref(), dir.as_deref()).ok())
                .map(std::sync::Arc::new);
            self.cars_registry = Some((key, reg));
        }
        self.cars_registry.as_ref().and_then(|(_, r)| r.clone())
    }

    /// The car builds of the open mod go to the Cars workspace and the Saves page, with the cars the mod packs
    /// switched on add (what a build of an added car needs).
    pub(super) fn builds_feed(&mut self) {
        let dir = self.open_mod().map(|m| self.maps.join(&m.folder));
        let list = dir.as_deref().map(ob_studio::builds::list).unwrap_or_default();
        let others: Vec<(String, std::path::PathBuf)> = ob_assets::mod_packs::roots();
        let packs = ob_studio::builds::installed_cars(&others);
        let reg = self.pack_registry(self.doc_text(ob_studio::cars::FILE));
        self.cars.cars.feed_builds(list.clone());
        self.saves.saves.feed_builds(dir.is_some(), list, packs, reg);
    }

    /// The first build of an added car, kept in the mod (needs the game's part tables).
    pub(super) fn cars_stock_build(&mut self, car: &str) {
        use ob_look::lamp::Mark;
        let Some(dir) = self.open_mod().map(|m| self.maps.join(&m.folder)) else { return };
        let note = (|| -> anyhow::Result<String> {
            let Some(game) = ob_assets::qol::setup::game_root() else { anyhow::bail!("the game folder is not set") };
            let cat = ob_studio::saves::parts::Catalogue::load(&game)?;
            let text = self.doc_text(ob_studio::cars::FILE);
            let added = ob_studio::cars::read(text.as_deref()).map_err(anyhow::Error::msg)?;
            let bases: Vec<String> = self
                .records_of(ob_studio::records::CAR)
                .map(|o| o.iter().map(|r| ob_asset_format::records::record_name(ob_studio::records::CAR, r)).collect())
                .unwrap_or_default();
            // The game's registry; the stand-in only when it does not read.
            let b = match self.pack_registry(text) {
                Some(real) => ob_studio::builds::stock(&cat, &*real, car, &format!("{car} stock"))?,
                None => {
                    let mut reg = ob_studio::cars::StubRegistry::new(bases, added);
                    reg.others = ob_studio::builds::installed_cars(&ob_assets::mod_packs::roots());
                    ob_studio::builds::stock(&cat, &reg, car, &format!("{car} stock"))?
                }
            };
            ob_studio::builds::save(&dir, &b)?;
            Ok(words::build_kept(&b.name))
        })();
        self.cars.note = Some(match note {
            Ok(m) => (Mark::Ok, m),
            Err(e) => (Mark::Error, format!("{e:#}")),
        });
        self.builds_feed();
    }

    /// A car build the Saves page keeps (one file of the mod's `builds/`, not a step of its history).
    pub(super) fn builds_keep(&mut self) {
        let Some(b) = self.saves.saves.keep.take() else { return };
        let Some(dir) = self.open_mod().map(|m| self.maps.join(&m.folder)) else { return };
        if let Err(e) = ob_studio::builds::save(&dir, &b) {
            self.cars.note = Some((ob_look::lamp::Mark::Error, format!("{e:#}")));
        }
        self.builds_feed();
    }

    /// The Career board reads the game's career data once, when the page is first shown.
    pub(super) fn career_feed(&mut self) {
        use ob_studio::career_board::{CareerSource, GameCareer};
        if self.career.has_board() || self.career_tried {
            return;
        }
        self.career_tried = true;
        let board = match self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone() {
            Some(root) => GameCareer::load(&root).map(|g| (g.board(), g.report())).map_err(|e| format!("{e:#}")),
            None => Err(words::t(words::CAREER_NO_GAME).to_string()),
        };
        match board {
            Ok((b, report)) => {
                self.career.feed(Ok(b));
                self.career.feed_report(&report);
            }
            Err(e) => self.career.feed(Err(e)),
        }
    }

    /// What the Career board asked for: its event's rows in the Data grid.
    pub(super) fn career_ask(&mut self, a: career::Ask) {
        let career::Ask::Data { kind, row } = a;
        match ob_studio::data::all_kinds().into_iter().find(|k| *k == kind) {
            Some(k) => {
                // Coming to the page first: it opens on the first kind with values, which the asked kind then replaces.
                self.open_on(Workspace::Data);
                let rows = self.data_rows(k);
                self.data.set_kind(k, &rows);
                self.data.focus_key(&row);
            }
            None => self.career.note = Some(words::t(words::CAREER_NO_KIND).into()),
        }
    }

    /// What the Cars workspace asked for: a step of the mod's history, the Bench on a car, or the Data page.
    pub(super) fn cars_asks(&mut self) {
        use super::cars::Ask;
        let Some(ask) = self.cars.cars.ask.take() else { return };
        match ask {
            Ask::Commit { label, text } => {
                let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
                let docs = std::collections::BTreeMap::from([(ob_studio::cars::FILE.to_string(), text)]);
                let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
                if let Err(e) = self.changes.edit_docs(session, &folder, &docs, &label) {
                    let note = format!("{}: {e}", words::t(words::NOT_CHANGED));
                    self.cars.note = Some((ob_look::lamp::Mark::Error, note));
                }
                self.changes.load(&folder);
                self.cars_feed();
            }
            Ask::CommitParts { label, text } => {
                let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
                let docs = std::collections::BTreeMap::from([(ob_studio::cars::parts::FILE.to_string(), text)]);
                let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
                if let Err(e) = self.changes.edit_docs(session, &folder, &docs, &label) {
                    let note = format!("{}: {e}", words::t(words::NOT_CHANGED));
                    self.cars.note = Some((ob_look::lamp::Mark::Error, note));
                }
                self.changes.load(&folder);
                self.cars_feed();
            }
            Ask::Bench(car) => {
                self.bench.car = Some(car);
                self.open_on(Workspace::Bench);
            }
            Ask::StockBuild(car) => self.cars_stock_build(&car),
            Ask::RemoveBuild(id) => {
                if let Some(dir) = self.open_mod().map(|m| self.maps.join(&m.folder)) {
                    let _ = ob_studio::builds::remove(&dir, &id);
                }
                self.builds_feed();
            }
            Ask::Data => {
                let rows = self.data_rows(ob_studio::records::CAR);
                self.data.set_kind(ob_studio::records::CAR, &rows);
                self.open_on(Workspace::Data);
            }
        }
    }

    /// An edit of the HUD from the native layout: one step of the mod's history.
    pub(super) fn hud_act(&mut self, a: hud::Act) {
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        let mut layout = ob_studio::hud::read(self.hud_text().as_deref()).unwrap_or_default();
        let (label, result) = match &a {
            hud::Act::Edit { package, guid, edit } => {
                let changed = ob_studio::hud::apply(&mut layout, package, *guid, *edit);
                (edit.label(), changed.then(|| layout.write()))
            }
            hud::Act::Start => (
                words::t(words::HUD_STEP_START).to_string(),
                match self.hud.native_text() {
                    Some(t) if self.hud_text().is_none() => Some(t),
                    _ => None,
                },
            ),
        };
        let Some(text) = result else { return };
        let text = if matches!(a, hud::Act::Edit { .. }) && layout.is_empty() { None } else { Some(text) };
        let docs = std::collections::BTreeMap::from([(ob_studio::hud::FILE.to_string(), text)]);
        let hosted = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).filter(|s| s.session.folder == folder);
        let r: anyhow::Result<()> = match hosted {
            Some(st) => (|| {
                let h = st.session.history.as_mut().ok_or_else(|| anyhow::anyhow!("the mod's history is not open"))?;
                h.commit(ob_studio::history::STUDIO, &label, docs)?;
                h.save()?;
                st.session.sync();
                Ok(())
            })(),
            None => (|| {
                let dir = self.maps.join(&folder);
                let mut h = ob_studio::history::History::open(
                    &dir,
                    &ob_map::tools::map::store::editor_dir(&self.maps, &folder),
                    &ob_studio::mod_docs(&dir),
                    ob_studio::history::STUDIO,
                    std::sync::Arc::new(ob_studio::history::disk::Real),
                )?;
                if let Some(owner) = h.read_only_by() {
                    let who = owner.map_or("another program".to_string(), |o| o.program.clone());
                    anyhow::bail!("{who} has this mod open; changes wait until it closes the mod");
                }
                h.commit(ob_studio::history::STUDIO, &label, docs)?;
                h.save()?;
                Ok(())
            })(),
        };
        self.hud.note = r.err().map(|e| format!("Not changed: {e:#}"));
        if let Some(n) = &self.hud.note {
            self.verdict = Some(n.clone());
        }
    }

    pub(super) fn looks_act(&mut self, a: looks::Act) {
        match a {
            looks::Act::Pick => {
                let Some(s) = self.editor.as_mut().and_then(|h| h.app.state.as_mut()) else {
                    self.verdict = Some(words::t(words::NO_MOD_OPEN_OPEN_ONE_FOR_LOOKS).into());
                    return;
                };
                s.pick_texture.armed = true;
                s.pick_texture.picked = None;
                s.status = words::t(words::CLICK_A_SURFACE_TO_OPEN_ITS_TEXTURE).into();
                self.workspace(Workspace::World);
            }
            looks::Act::Open { id, blank } => {
                let cars = self.cars_for_looks();
                let Studio { editor, looks, .. } = self;
                let Some(s) = editor.as_ref().and_then(|h| h.app.state.as_ref()) else { return };
                let dir = s.maps.join(&s.session.folder);
                let edir = s.session.history.as_ref().map(|h| h.editor_dir().to_path_buf()).unwrap_or_else(|| dir.join(".editor"));
                let text = s.session.history.as_ref().and_then(|h| h.doc(ob_studio::looks::FILE)).map(str::to_string);
                let src = looks::Source {
                    region: &s.session.region,
                    world: &s.session.world,
                    cars: cars.as_deref(),
                    mod_props: s.session.map.props.len(),
                    dir: &dir,
                    edir: &edir,
                    looks_text: text.as_deref(),
                };
                if let Err(e) = looks.open(&src, id, blank) {
                    self.verdict = Some(e);
                }
            }
        }
    }

    /// Is the 3D view waiting for a click that picks a texture?
    /// The car textures of the game folder in use (None without one).
    fn cars_for_looks(&mut self) -> Option<std::sync::Arc<ob_studio::looks::cars::CarTextures>> {
        let root = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone()?;
        if self.car_textures.as_ref().is_none_or(|c| c.0 != root) {
            let cars = std::sync::Arc::new(ob_studio::looks::cars::CarTextures::new(&root));
            self.car_textures = Some((root, cars));
        }
        self.car_textures.as_ref().map(|c| c.1.clone())
    }

    pub fn pick_armed(&self) -> bool {
        self.editor.as_ref().and_then(|h| h.app.state.as_ref()).is_some_and(|s| s.pick_texture.armed)
    }

    /// After a frame: a click the viewport answered with a surface's texture opens it in Looks.
    pub(super) fn take_pick(&mut self) {
        let Some(s) = self.editor.as_mut().and_then(|h| h.app.state.as_mut()) else { return };
        let Some(picked) = s.pick_texture.picked.take() else { return };
        match picked {
            Some(p) => {
                s.status = p.name.clone();
                self.looks.select(p.hash);
                self.workspace(Workspace::Looks);
            }
            None => self.verdict = Some(words::t(words::NO_SURFACE_UNDER_THAT_CLICK).into()),
        }
    }

    /// Take a Browser result to where it is worked on: a model to World, a texture to Looks (Changes).
    pub(super) fn browser_act(&mut self, a: browser::Act) {
        match a {
            browser::Act::ShowModel { solid, name, placement } => {
                // Chosen in the prop browser too, so Ctrl+D in World places another.
                if let Some(h) = self.editor.as_ref() {
                    h.app.panels.browser.borrow_mut().chosen = Some(name.clone());
                }
                let addr = placement.and_then(|pi| {
                    let s = self.editor.as_ref()?.app.state.as_ref()?;
                    let (sec, n) = s.session.world.original_key(pi)?;
                    Some(Address::item(
                        &s.session.folder,
                        "placement",
                        &[&s.session.region, &sec.to_string(), &n.to_string()],
                    ))
                });
                let _ = solid;
                match addr {
                    Some(a) => {
                        self.workspace(Workspace::World);
                        self.verdict = self.go(&a).err();
                    }
                    None => {
                        self.workspace(Workspace::World);
                        self.verdict =
                            Some(format!("{name} is not placed in this region: it is chosen, Ctrl+D places it"));
                    }
                }
            }
            browser::Act::ExportModel { solid, name } => {
                let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
                let Some(st) = self.editor.as_ref().and_then(|h| h.app.state.as_ref()) else { return };
                let game = ob_assets::qol::setup::game_root();
                let dir = ob_studio::browser::gltf::reference_dir_in(&self.maps, &folder);
                self.verdict = Some(match st.session.world.solids.get(solid) {
                    None => format!("{name} is not in the loaded region"),
                    Some(s) => {
                        match ob_studio::browser::gltf::write_reference(
                            &dir,
                            game.as_deref(),
                            s,
                            &st.session.world.textures,
                            &st.session.region,
                        ) {
                            Ok(r) => format!(
                                "{name} exported to {}: from your game files, for your own 3D program, never shared with the mod",
                                r.gltf.parent().unwrap_or(&dir).display()
                            ),
                            Err(e) => format!("{name} was not exported: {e}"),
                        }
                    }
                });
            }
            browser::Act::PlaySound { bank, sample, name } => {
                let Some(game) = self.game.clone().flatten() else {
                    self.verdict = Some(words::t(words::GAME_FOLDER_NOT_SET).into());
                    return;
                };
                let m = ob_studio::browser::media::GameMedia::new(&game);
                use ob_studio::browser::media::Media;
                self.verdict = match m.pcm(&bank, sample) {
                    None => Some(format!("{name} cannot be decoded: only the banks' own codec plays")),
                    Some(pcm) => self
                        .player
                        .get_or_insert_with(ob_studio::player::Player::new)
                        .play(pcm.rate, pcm.samples)
                        .err(),
                };
            }
            browser::Act::ExportSound { bank, sample, name } => {
                let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
                let Some(game) = self.game.clone().flatten() else {
                    self.verdict = Some(words::t(words::GAME_FOLDER_NOT_SET).into());
                    return;
                };
                let m = ob_studio::browser::media::GameMedia::new(&game);
                let dir = ob_studio::browser::gltf::reference_dir_in(&self.maps, &folder);
                let sound = ob_studio::browser::media::Sound {
                    bank,
                    name: name.clone(),
                    samples: vec![sample],
                    rate: 0,
                    frames: 0,
                    playable: true,
                };
                self.verdict = Some(match ob_studio::browser::media::write_wav(&dir, Some(&game), &m, &sound) {
                    Ok(f) => format!(
                        "{name} written to {}: from your game files, for your own use, never shared with the mod",
                        f.parent().unwrap_or(&dir).display()
                    ),
                    Err(e) => format!("{name} was not written: {e}"),
                });
            }
            browser::Act::PlayAnimation { kind, index, name } => {
                let Some(st) = self.editor.as_mut().and_then(|h| h.app.state.as_mut()) else { return };
                if crate::editor::anim_play::which(st) == Some((kind, index)) {
                    crate::editor::anim_play::stop(st);
                    self.browser.playing = None;
                    return;
                }
                match crate::editor::anim_play::start(st, kind, index) {
                    Err(e) => self.verdict = Some(e),
                    Ok(()) => {
                        // The camera looks at it from a little way off.
                        let at = match kind {
                            ob_studio::browser::views::AnimKind::Loop => st.session.world.loops.get(index).map(|l| l.transform.w_axis.truncate()),
                            ob_studio::browser::views::AnimKind::Door => st.session.world.doors.get(index).map(|d| d.transform.w_axis.truncate()),
                        };
                        if let Some(c) = at {
                            crate::editor::camera::frame(&mut st.camera, c, 25.0, 1.6);
                        }
                        st.status = format!("{name}: {}", words::t(words::PLAYING_ANIMATION));
                        self.browser.playing = Some((kind, index));
                        self.workspace(Workspace::World);
                    }
                }
            }
            browser::Act::PlaySpeech { bank, entry, record, name } => {
                self.verdict = match self.browser.media_ref().and_then(|m| m.speech_pcm(&bank, entry, record)) {
                    None => Some(format!("{name} cannot be decoded")),
                    Some(pcm) => self
                        .player
                        .get_or_insert_with(ob_studio::player::Player::new)
                        .play(pcm.rate, pcm.samples)
                        .err(),
                };
            }
            browser::Act::PlayEngine { name } => {
                // The sound bench: the rpm sweep through the game's granular player, played on this click only.
                let Some(game) = self.game.clone().flatten() else {
                    self.verdict = Some(words::t(words::GAME_FOLDER_NOT_SET).into());
                    return;
                };
                let mod_dir = self.open_mod().map(|m| m.dir.clone());
                let all = ob_studio::engine_sounds::list(Some(&game), mod_dir.as_deref());
                let sweep = ob_studio::engine_sounds::named(&all, &name).ok_or_else(|| format!("{name} is not an engine recording")).and_then(|r| {
                    let g = ob_studio::engine_sounds::gin_of(r)?;
                    Ok(ob_studio::engine_sounds::sweep_gin(g, r.header.min_rpm, r.header.max_rpm, 6.0, true))
                });
                self.verdict = match sweep {
                    Err(e) => Some(e),
                    Ok((rate, s)) => self
                        .player
                        .get_or_insert_with(ob_studio::player::Player::new)
                        .play(rate, s.into_iter().map(f32::from).collect())
                        .err(),
                };
            }
            browser::Act::ExportEngine { name } => {
                let Some(folder) = self.open_mod().map(|m| m.dir.clone()) else { return };
                let Some(game) = self.game.clone().flatten() else {
                    self.verdict = Some(words::t(words::GAME_FOLDER_NOT_SET).into());
                    return;
                };
                let m = folder;
                let all = ob_studio::engine_sounds::list(Some(&game), Some(&m));
                let dir = ob_studio::browser::gltf::reference_dir(&m);
                self.verdict = Some(match ob_studio::engine_sounds::named(&all, &name) {
                    None => format!("{name} is not an engine recording"),
                    Some(r) => match ob_studio::engine_sounds::write_sweep(&dir, Some(&game), r, r.header.min_rpm, r.header.max_rpm, 6.0) {
                        Ok((f, ..)) => format!("{name}'s rpm sweep written to {}: for your own use, never shared with the mod", f.display()),
                        Err(e) => format!("{name}'s rpm sweep was not written: {e}"),
                    },
                });
            }
            browser::Act::AssignEngine { name } => {
                let Some(folder) = self.open_mod().map(|m| m.dir.clone()) else { return };
                let Some(car) = self.bench.car.clone() else {
                    self.verdict = Some(words::t(words::BENCH_CAR_FIRST).into());
                    return;
                };
                let m = folder;
                self.verdict = Some(match ob_studio::engine_sounds::assign(&m, &car, &[0, 1, 2, 3], Some(&name), None) {
                    Ok(_) => {
                        self.browser.reload_engines();
                        format!("{car} plays {name} in this mod (every engine level)")
                    }
                    Err(e) => format!("{name} was not given to {car}: {e}"),
                });
            }
            browser::Act::UseEngine { name } => self.engine_form_use(name),
            browser::Act::AddEngine => self.engine_form_add(),
            browser::Act::AddMedia => self.media_form_open(),
            browser::Act::RemoveMedia { rel } => {
                let Some((dir, folder)) = self.open_mod().map(|m| (m.dir.clone(), m.folder.clone())) else { return };
                self.verdict = Some(match ob_studio::media_files::remove(&dir, &rel) {
                    Ok(m) => {
                        self.browser.reload_media();
                        self.mod_page.load(Some(&folder));
                        words::media_removed(&m.place)
                    }
                    Err(e) => e.why,
                });
            }
            browser::Act::RestoreMedia => {
                let Some((dir, folder)) = self.open_mod().map(|m| (m.dir.clone(), m.folder.clone())) else {
                    self.verdict = Some(words::t(words::MEDIA_NO_MOD).into());
                    return;
                };
                self.verdict = Some(match ob_studio::media_files::restore(&dir) {
                    Ok(m) => {
                        self.browser.reload_media();
                        self.mod_page.load(Some(&folder));
                        words::media_restored(&m.files)
                    }
                    Err(e) => e.why,
                });
            }
            browser::Act::ExportMedia => {
                let Some(dir) = self.open_mod().map(|m| m.dir.clone()) else {
                    self.verdict = Some(words::t(words::MEDIA_NO_MOD).into());
                    return;
                };
                let game = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone();
                let to = dir.join(".editor").join("reference").join("media");
                self.verdict = Some(match ob_studio::media_files::export(&dir, game.as_deref(), &to) {
                    Ok(f) => words::media_exported(f.len(), &to.display().to_string()),
                    Err(e) => e,
                });
            }
            browser::Act::ExportArea => {
                let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
                let Some(st) = self.editor.as_ref().and_then(|h| h.app.state.as_ref()) else { return };
                let game = ob_assets::qol::setup::game_root();
                let dir = ob_studio::browser::gltf::reference_dir_in(&self.maps, &folder);
                let w = &st.session.world;
                let radius = ob_studio::browser::gltf::AREA_RADIUS;
                self.verdict = Some(
                    match ob_studio::browser::gltf::write_area(
                        &dir,
                        game.as_deref(),
                        &w.placements,
                        &w.solids,
                        &w.textures,
                        &st.session.region,
                        st.camera.position,
                        radius,
                    ) {
                        Ok(r) => format!(
                            "The area around the camera ({} placements of {} models within {radius} m) exported to {}: from your game files, for your own 3D program, never shared with the mod",
                            r.placements,
                            r.models,
                            r.files.gltf.parent().unwrap_or(&dir).display()
                        ),
                        Err(e) => format!("The area was not exported: {e}"),
                    },
                );
            }
            browser::Act::ImportModel { solid, name } => {
                let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
                let Some(st) = self.editor.as_ref().and_then(|h| h.app.state.as_ref()) else { return };
                let world = &st.session.world;
                self.verdict = Some(match world.solids.get(solid) {
                    None => format!("{name} is not in the loaded region"),
                    Some(orig) => {
                        let file = ob_studio::browser::gltf::reference_dir_in(&self.maps, &folder)
                            .join(format!("{}.gltf", ob_studio::browser::gltf::file_stem(&orig.name)));
                        if !file.is_file() {
                            format!("{name} has no exported file to bring back: Export glTF (Ctrl+E) first, edit it, then Bring back")
                        } else {
                            let done = ob_studio::browser::worker::read(&file)
                                .and_then(|f| ob_studio::browser::import::map_onto(&f, orig, &world.textures))
                                .map_err(|r| r.to_string())
                                .and_then(|imp| {
                                    ob_studio::browser::import::write_model(
                                        &self.maps.join(&folder),
                                        &imp,
                                        &world.textures,
                                        &st.session.region,
                                        false,
                                    )
                                    .map(|k| (imp, k))
                                });
                            match done {
                                Ok((imp, k)) => format!(
                                    "{name} brought back as a mod model ({} triangles) in {}: from your game files, local-only, never shared with the mod",
                                    imp.solid.indices.len() / 3,
                                    k.dir.display()
                                ),
                                Err(e) => format!("{name} was not brought back: {e}"),
                            }
                        }
                    }
                });
            }
            browser::Act::WatchModel { solid, name } => {
                let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
                let Some(st) = self.editor.as_ref().and_then(|h| h.app.state.as_ref()) else { return };
                let game = ob_assets::qol::setup::game_root();
                let dir = self.maps.join(&folder);
                let edir = ob_map::tools::map::store::editor_dir(&self.maps, &folder);
                let world = &st.session.world;
                let verdict = match world.solids.get(solid) {
                    None => format!("{name} is not in the loaded region"),
                    Some(orig) => {
                        let file = ob_studio::browser::gltf::reference_dir(&dir)
                            .join(format!("{}.gltf", ob_studio::browser::gltf::file_stem(&orig.name)));
                        // Not exported yet: the export is the file to edit.
                        let made = if file.is_file() {
                            Ok(())
                        } else {
                            ob_studio::browser::gltf::write_reference(
                                &ob_studio::browser::gltf::reference_dir(&dir),
                                game.as_deref(),
                                orig,
                                &world.textures,
                                &st.session.region,
                            )
                            .map(|_| ())
                        };
                        match made {
                            Err(e) => format!("{name} was not exported: {e}"),
                            Ok(()) => {
                                let used = orig
                                    .textures
                                    .iter()
                                    .filter_map(|h| world.textures.get(h).map(|t| (*h, t.clone())))
                                    .collect();
                                if let Some(mut old) = self.model_watch.take() {
                                    old.stop();
                                }
                                self.model_watch = Some(ob_studio::browser::model_loop::Watcher::start(
                                    &dir,
                                    &edir,
                                    &file,
                                    orig.clone(),
                                    used,
                                    &st.session.region,
                                ));
                                self.model_watch_seen = (0, None);
                                format!(
                                    "Watching {}: open {} in your 3D program; each save is one undo step, new objects are marked as your own",
                                    name,
                                    file.display()
                                )
                            }
                        }
                    }
                };
                self.verdict = Some(verdict);
            }
            browser::Act::OpenTexture { hash, name: _ } => {
                // Looks: the texture is the focused row, with Open in paint program there (painted or not yet).
                if self.open_mod().is_none() {
                    return;
                }
                self.looks.select(hash);
                self.workspace(Workspace::Looks);
            }
        }
    }

    /// The Settings page's rows have the keys (↑ ↓ between rows, ← → the choice, Enter / A the next choice).
    pub(super) fn on_settings_rows(&self) -> bool {
        self.nav.workspace == Workspace::Settings
            && self.nav.area == Area::View
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
    }

    /// The Mod page's rows have the keys (↑ ↓, Enter / A), as the Changes page's do.
    fn on_mod_rows(&self) -> bool {
        self.nav.workspace == Workspace::Mod
            && self.nav.area == Area::View
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
    }

    /// Do what the Mod page asks: follow an address, keep a detail as one step, export.
    pub fn mod_act(&mut self, a: Act) {
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        match a {
            Act::Repair => self.repair_open(),
            Act::ShowFolder => self.show_folder(),
            Act::Convert => self.mod_page.convert(),
            Act::Import => self.open_import(),
            Act::Vcs => {
                let dir = self.maps.join(&folder).display().to_string();
                let (code, lines) = ob_studio::cli::run_for_window(&["vcs", "init", "--mod", &dir]);
                self.mod_page.note = Some(if code == ob_studio::cli::OK {
                    (ob_look::lamp::Mark::Ok, words::t(words::VERSION_CONTROL_DONE).to_string())
                } else {
                    (ob_look::lamp::Mark::Error, lines.first().cloned().unwrap_or_default())
                });
                self.mod_page.load(Some(&folder));
            }
            Act::Report => {
                let hosted =
                    self.editor.as_mut().filter(|h| h.app.state.as_ref().is_some_and(|s| s.session.folder == folder));
                if let Some(h) = hosted
                    && let Err(e) = h.app.save()
                {
                    self.mod_page.note = Some((ob_look::lamp::Mark::Error, format!("Could not save first: {e:#}")));
                    return;
                }
                self.mod_page.make_report();
            }
            Act::Go(a) => match Address::parse(&a) {
                Ok(a) => self.verdict = self.go(&a).err(),
                Err(e) => self.verdict = Some(e.to_string()),
            },
            Act::Detail(line, text) => {
                // The map editor has the mod open (World, Races): the step goes through it, so it is the one writer.
                let hosted =
                    self.editor.as_mut().and_then(|h| h.app.state.as_mut()).filter(|s| s.session.folder == folder);
                let r = match hosted {
                    Some(st) => {
                        let mut edited = st.session.map.clone();
                        let changed = mod_page::apply(&mut edited, line, &text);
                        if changed {
                            let (name, author, description) = (edited.name, edited.author, edited.description);
                            let _ = crate::editor::undo::run(
                                st,
                                ob_map::tools::map::ops::Op::Details { name, author, description },
                            );
                        }
                        let saved = self.editor.as_mut().map_or(Ok(()), |h| h.app.save());
                        saved.map(|()| changed)
                    }
                    None => mod_page::set_detail(&self.maps, &folder, line, &text),
                };
                match r {
                    Ok(true) => {
                        self.mod_page.note = Some((ob_look::lamp::Mark::Ok, format!("{} changed", line.label())))
                    }
                    Ok(false) => {}
                    Err(e) => {
                        self.mod_page.note = Some((ob_look::lamp::Mark::Error, format!("Not changed: {e:#}")));
                        self.mod_page.reopen(line, text);
                    }
                }
                self.mod_page.load(Some(&folder));
                self.refresh_mod(&folder);
            }
            Act::Export { derived_ok } => {
                let hosted =
                    self.editor.as_mut().filter(|h| h.app.state.as_ref().is_some_and(|s| s.session.folder == folder));
                if let Some(h) = hosted
                    && let Err(e) = h.app.save()
                {
                    self.mod_page.note = Some((ob_look::lamp::Mark::Error, format!("Could not save first: {e:#}")));
                    return;
                }
                self.mod_page.load(Some(&folder));
                self.mod_page.export(derived_ok);
            }
        }
    }

    /// Repair the open mod's map file: the command line's `pack repair` (the same code, as one step of the mod's
    /// history, "Repair mod"). What it says is kept for Home's rows; the mod's summary is read again.
    pub fn repair_open(&mut self) {
        let Some((folder, dir)) = self.open_mod().filter(|m| m.repairable).map(|m| (m.folder.clone(), m.dir.clone()))
        else {
            return;
        };
        // The map editor cannot have a file that does not read open, so Studio is not holding the mod's history.
        let dir_text = dir.to_string_lossy().to_string();
        let (code, lines) = ob_studio::cli::run_for_window(&["pack", "repair", "--mod", &dir_text]);
        let ok = code == ob_studio::cli::OK;
        self.repair_report = Some((if ok { Mark::Ok } else { Mark::Error }, lines));
        self.mod_page.load(Some(&folder));
        self.refresh_mod(&folder);
    }

    /// Show the open mod's folder in the system's file manager.
    pub(super) fn show_folder(&mut self) {
        let Some(dir) = self.open_mod().map(|m| m.dir.clone()) else { return };
        if let Err(e) = crate::editor::crash_note::open_path(&dir) {
            self.verdict = Some(format!("{}: {e}", dir.display()));
        }
    }

    /// Read the mod's summary again (its name on Home and in the status bar).
    pub(super) fn refresh_mod(&mut self, folder: &str) {
        let mods = home::all(&self.maps);
        if let Some(i) = mods.iter().position(|m| m.folder == folder) {
            self.mods = mods;
            self.open = Some(i);
        }
    }

    /// The Changes page's rows have the keys (↑ ↓, Enter / A): its view has focus and nothing is typed or open.
    fn on_changes_rows(&self) -> bool {
        self.nav.workspace == Workspace::Changes
            && self.nav.area == Area::View
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
    }

    fn typing_in_lists(&self) -> bool {
        match self.nav.workspace {
            Workspace::Conflicts => self.conflicts.typing(),
            Workspace::Extensions => self.extensions.typing(),
            Workspace::Saves => self.saves.typing(),
            Workspace::Cars => self.cars.typing(),
            Workspace::Live => self.live.typing(),
            _ => false,
        }
    }

    /// Read the Conflicts and Extensions pages again.
    pub fn load_lists(&mut self, folder: Option<&str>) {
        self.conflicts.load(folder);
        self.extensions.load(folder);
    }

    /// The Conflicts or Extensions page that is open, when the keys are on its rows.
    pub(super) fn lists_open(&mut self) -> Option<&mut super::lists::Page> {
        match self.nav.workspace {
            Workspace::Conflicts => Some(&mut self.conflicts),
            Workspace::Extensions => Some(&mut self.extensions),
            Workspace::Saves => Some(&mut self.saves),
            Workspace::Cars => Some(&mut self.cars),
            Workspace::Live => Some(&mut self.live),
            _ => None,
        }
    }

    /// The Conflicts or Extensions page has the keys: its view has focus and nothing else is typed.
    pub(super) fn on_lists_rows(&self) -> bool {
        matches!(self.nav.workspace, Workspace::Conflicts | Workspace::Extensions | Workspace::Saves | Workspace::Cars | Workspace::Live)
            && self.nav.area == Area::View
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
    }

    /// The Agents page's rows have the keys (↑ ↓ ← →, Enter / A): its view has focus and nothing else is typed.
    pub(super) fn on_agents_rows(&self) -> bool {
        (self.nav.workspace == Workspace::Agents && self.nav.area == Area::View || self.in_agents_dock())
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
    }

    /// The Automation page's rows have the keys (↑ ↓ ← →, Enter / A): its view has focus; while a text is typed in, the text has them.
    fn on_automation_rows(&self) -> bool {
        self.nav.workspace == Workspace::Automation
            && self.nav.area == Area::View
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
    }

    /// What the Automation page asked for: the clipboard is the window's, the rest is the page's.
    pub(super) fn automation_act(&mut self, a: super::automation::Act) {
        if let super::automation::Act::Copy(text) = a {
            self.ctx.copy_text(text);
            self.automation.note = Some((ob_look::lamp::Mark::Ok, words::t(words::COPIED).into()));
        } else {
            self.automation.act(&a);
        }
    }

    /// What the Agents page asked for: the clipboard is the window's, the rest is the page's.
    pub(super) fn agents_act(&mut self, a: super::agents::Act) {
        if let super::agents::Act::Copy(text) = a {
            self.ctx.copy_text(text);
            self.agents.note = Some((ob_look::lamp::Mark::Ok, words::t(words::COPIED).into()));
        } else if let super::agents::Act::Go(a) = a {
            match Address::parse(&a) {
                Ok(a) => self.verdict = self.go(&a).err(),
                Err(e) => self.verdict = Some(e.to_string()),
            }
        } else {
            self.agents.act(&a);
        }
    }

    /// The Data page's rows and cells have the keys (↑ ↓ ← →, Enter / A): its view has focus and nothing else is typed.
    fn on_data_rows(&self) -> bool {
        self.nav.workspace == Workspace::Data
            && self.nav.area == Area::View
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
    }

    /// Coming to the Data page: its table on the first kind this mod has values of, from the Changes page's rows.
    pub fn data_enter(&mut self) {
        let rows = self.changes.data().map(|d| d.rows.clone()).unwrap_or_default();
        self.data.open_on_values(&rows);
        self.data_reload();
    }

    /// The Changes page's rows, as the Data page's table has them.
    pub fn data_reload(&mut self) {
        let rows = self.data_rows(self.data.kind);
        self.data.index = self.changes.data().map(|d| d.index.clone()).unwrap_or_default();
        self.data.load(&rows);
        if self.data.kind == ob_studio::records::CAR {
            self.dyno_feed();
        }
    }

    /// The Dyno view's inputs: the game's car records and this mod's overlay.
    fn dyno_feed(&mut self) {
        let kind = ob_studio::records::CAR;
        let originals = self.records_for_mod(kind);
        let mine = self
            .open_mod()
            .map(|m| m.folder.clone())
            .and_then(|f| std::fs::read_to_string(self.maps.join(f).join(ob_studio::records::file_of(kind))).ok())
            .and_then(|t| ob_studio::records::read(kind, &t).ok())
            .unwrap_or_else(|| ob_asset_format::records::File::new(kind));
        self.data.dyno.feed(originals, mine);
    }

    /// The Dyno's edits of one car as one undo step, held to the game's own range unless the mod opted in.
    fn dyno_edits(&mut self, edits: &[ob_studio::data::CellEdit], label: &str) {
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        let Some(originals) = self.records_for_mod(ob_studio::records::CAR) else {
            self.data.wrote(Err(words::t(words::GAME_FOLDER_NOT_SET).into()));
            return;
        };
        let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
        let done = self.changes.edit_dyno(session, &folder, &originals, edits, label);
        self.changes.load(&folder);
        self.data_reload();
        self.data.wrote(match done {
            Ok(l) => Ok(format!("{l} · {}", words::t(words::TAKES_IT_BACK))),
            Err(e) => Err(format!("{}: {e}", words::t(words::NOT_CHANGED))),
        });
    }

    /// "Beyond the original's limits" turned on or off, as one undo step.
    fn dyno_beyond(&mut self, on: bool) {
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
        let done = self.changes.set_beyond_limits(session, &folder, on);
        self.changes.load(&folder);
        self.data_reload();
        self.data.wrote(match done {
            Ok(l) => Ok(format!("{l} · {}", words::t(words::TAKES_IT_BACK))),
            Err(e) => Err(format!("{}: {e}", words::t(words::NOT_CHANGED))),
        });
    }

    /// The rows of `kind` for the Data page: the Changes page's, or for a kind of the game's own records the
    /// originals with this mod's overlay (`records/<kind>.toml`) on them.
    fn data_rows(&mut self, kind: &str) -> Vec<ob_studio::changes::Row> {
        if kind == ob_studio::strings::KIND {
            let (Some(folder), Some((language, originals))) = (self.open_mod().map(|m| m.folder.clone()), self.texts_of()) else {
                return Vec::new();
            };
            let path = self.maps.join(&folder).join(ob_studio::strings::file_of(&language));
            let mine = ob_studio::strings::read(&std::fs::read_to_string(path).unwrap_or_default()).unwrap_or_default();
            let key = ob_assets::mod_packs::strings::key_of(&language);
            ob_assets::mod_packs::ensure_mounted();
            let layers = ob_assets::mod_packs::strings::layers(&key);
            let above = layers.iter().position(|l| l.0 == folder).map_or(Vec::new(), |i| layers[i + 1..].to_vec());
            return ob_studio::strings::rows(&originals, &mine, &above);
        }
        let Some(kind) = ob_studio::records::kind(kind) else {
            return self.changes.data().map(|d| d.rows.clone()).unwrap_or_default();
        };
        let (Some(folder), Some(originals)) = (self.open_mod().map(|m| m.folder.clone()), self.records_for_mod(kind)) else {
            return Vec::new();
        };
        let path = self.maps.join(&folder).join(ob_studio::records::file_of(kind));
        let text = std::fs::read_to_string(path).unwrap_or_default();
        ob_studio::records::rows_from_text(kind, &originals, &text)
    }

    /// The language the strings tab works in (the one the game is set to) and the game's strings of it.
    fn texts_of(&mut self) -> Option<(String, std::sync::Arc<Vec<ob_studio::strings::Original>>)> {
        let root = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone()?;
        let language = ob_assets::qol::setup::language_in_use(&root);
        if let Some((r, l, v)) = &self.text_originals
            && *r == root
            && *l == language
        {
            return Some((language, v.clone()));
        }
        let v = std::sync::Arc::new(ob_studio::strings::originals(&root, &language).ok()?);
        self.text_originals = Some((root, language.clone(), v.clone()));
        Some((language, v))
    }

    /// Strings cells written in the mod's history as one undo step.
    fn data_strings(&mut self, edits: &[ob_studio::data::CellEdit], label: &str, refused: &str) {
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        let Some((language, originals)) = self.texts_of() else {
            self.data.wrote(Err(format!("{refused}: {}", words::t(words::GAME_FOLDER_NOT_SET))));
            return;
        };
        let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
        let done = self.changes.edit_strings(session, &folder, &language, &originals, edits, label);
        self.changes.load(&folder);
        self.data_reload();
        self.data.wrote(match done {
            Ok(l) => Ok(format!("{l} · {}", words::t(words::TAKES_IT_BACK))),
            Err(e) => Err(format!("{refused}: {e}")),
        });
    }

    /// The game's records of `kind` and, for cars, the open mod's added cars (each a copy of the car it names): the
    /// records the Data page and the Dyno show and the mod's overlay may name.
    fn records_for_mod(&mut self, kind: &'static str) -> Option<std::sync::Arc<Vec<Vec<u8>>>> {
        let base = self.records_of(kind)?;
        if kind != ob_studio::records::CAR {
            return Some(base);
        }
        let text = self.open_mod().and_then(|m| std::fs::read_to_string(self.maps.join(&m.folder).join(ob_studio::cars::FILE)).ok());
        if text.is_none() {
            return Some(base);
        }
        Some(std::sync::Arc::new(ob_studio::records::with_added_cars(kind, &base, text.as_deref())))
    }

    /// The game's records of `kind` as its files store them (read once per game folder).
    fn records_of(&mut self, kind: &'static str) -> Option<std::sync::Arc<Vec<Vec<u8>>>> {
        let root = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone()?;
        if let Some((_, _, v)) = self.record_originals.iter().find(|(r, k, _)| *r == root && *k == kind) {
            return Some(v.clone());
        }
        let v = std::sync::Arc::new(ob_studio::records::originals(&root, kind).ok()?);
        self.record_originals.retain(|(_, k, _)| *k != kind);
        self.record_originals.push((root, kind, v.clone()));
        Some(v)
    }

    /// Record cells written in the mod's history as one undo step.
    fn data_records(&mut self, kind: &'static str, edits: &[ob_studio::data::CellEdit], label: &str, refused: &str) {
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        let Some(originals) = self.records_for_mod(kind) else {
            self.data.wrote(Err(format!("{refused}: {}", words::t(words::GAME_FOLDER_NOT_SET))));
            return;
        };
        let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
        let done = self.changes.edit_records(session, &folder, kind, &originals, edits, label);
        self.changes.load(&folder);
        self.data_reload();
        self.data.wrote(match done {
            Ok(l) => Ok(format!("{l} · {}", words::t(words::TAKES_IT_BACK))),
            Err(e) => Err(format!("{refused}: {e}")),
        });
    }

    /// Write `text` in a cell of the Data page as one undo step: in the editor session that writes the mod when
    /// World or Races has it open, else (races only; props need World's loaded city) in the mod's history.
    pub fn data_edit(&mut self, kind: &'static str, key: &str, field: &'static str, text: &str) {
        if kind == ob_studio::strings::KIND {
            let edits = [ob_studio::data::CellEdit { key: key.to_string(), field, text: text.to_string() }];
            let language = self.texts_of().map(|t| t.0).unwrap_or_default();
            let label = ob_studio::strings::label(&language, &edits);
            return self.data_strings(&edits, &label, words::t(words::NOT_CHANGED));
        }
        if let Some(kind) = ob_studio::records::kind(kind) {
            let edits = [ob_studio::data::CellEdit { key: key.to_string(), field, text: text.to_string() }];
            let label = ob_studio::records::label(kind, &edits);
            return self.data_records(kind, &edits, &label, words::t(words::NOT_CHANGED));
        }
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
        let done = self.changes.edit_cell(session, &folder, kind, key, field, text);
        self.changes.load(&folder);
        self.data_reload();
        self.data.wrote(match done {
            Ok(l) => Ok(format!("{l} · {}", words::t(words::TAKES_IT_BACK))),
            Err(e) => Err(format!("{}: {e}", words::t(words::NOT_CHANGED))),
        });
    }

    /// Enter / pad A on the Data page.
    fn data_activate(&mut self) {
        let ask = self.data.activate();
        self.data_ask(ask);
    }

    /// What the Data page asked of the shell.
    pub(super) fn data_ask(&mut self, ask: Option<data::Ask>) {
        match ask {
            Some(data::Ask::Edit { kind, key, field, text }) => self.data_edit(kind, &key, field, &text),
            Some(data::Ask::Changes { kind, key }) => self.data_show_changes(kind, &key),
            Some(data::Ask::Cells { kind, edits, label, refused }) => self.data_cells(kind, &edits, &label, &refused),
            Some(data::Ask::Copy(text)) => self.ctx.copy_text(text),
            Some(data::Ask::Export) => self.data_export(),
            Some(data::Ask::Import) => self.data_import(),
            Some(data::Ask::AddLanguage) => self.strings_form_open(super::strings_form::Mode::Language),
            Some(data::Ask::AddString) => self.strings_form_open(super::strings_form::Mode::String),
            Some(data::Ask::Dyno { edits, label }) => self.dyno_edits(&edits, &label),
            Some(data::Ask::Beyond(on)) => self.dyno_beyond(on),
            Some(data::Ask::TestDrive) => self.command(Command::Test, None),
            Some(data::Ask::Moved) | None => {}
        }
    }

    /// Open Add language or Add string on the Strings tab (a key or the X menu; the page's buttons ask the same).
    pub fn strings_form_open(&mut self, mode: super::strings_form::Mode) {
        use super::strings_form::{Dialog, Mode};
        if self.data.kind != ob_studio::strings::KIND {
            self.data.note = Some(words::t(words::ADD_LANGUAGE_FIRST).into());
            return;
        }
        let (Some(folder), Some(root)) = (
            self.open_mod().map(|m| m.folder.clone()),
            self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone(),
        ) else {
            self.data.wrote(Err(words::t(words::GAME_FOLDER_NOT_SET).into()));
            return;
        };
        let dir = self.maps.join(folder);
        self.nav.find_open = false;
        self.nav.address_text = false;
        self.verdict = None;
        self.strings_form = Some(match mode {
            Mode::Language => Dialog::language(ob_assets::qol::setup::game_languages(&root), dir),
            Mode::String => {
                let first = self.texts_of().map(|t| t.0).unwrap_or_default();
                Dialog::string(ob_studio::strings::known_languages(&root, &dir), &first)
            }
        });
    }

    /// A key in the Add language / Add string dialog: Tab / arrows move, Enter takes, Esc cancels.
    fn strings_form_key(&mut self, key: egui::Key, shift: bool) {
        let Some(d) = self.strings_form.as_mut() else { return };
        let ask = match key {
            egui::Key::Tab => {
                d.step(if shift { -1 } else { 1 });
                None
            }
            egui::Key::ArrowDown => {
                d.step(1);
                None
            }
            egui::Key::ArrowUp => {
                d.step(-1);
                None
            }
            egui::Key::ArrowLeft => {
                d.pick(-1);
                None
            }
            egui::Key::ArrowRight => {
                d.pick(1);
                None
            }
            egui::Key::Enter => d.activate(),
            egui::Key::Escape => Some(super::strings_form::Ask::Cancel),
            _ => None,
        };
        if let Some(a) = ask {
            self.strings_form_ask(a);
        }
    }

    /// What the Live page asked of the window: its Add a server dialog.
    pub(super) fn live_asks(&mut self) {
        let Some(live::Ask::AddServer(way)) = self.live.live.ask.take() else { return };
        self.nav.find_open = false;
        self.nav.address_text = false;
        self.verdict = None;
        let mut d = super::live_form::Dialog::new(way, self.live.live.store.servers.clone());
        // The key Make an operator key made is the one the key way most likely wants.
        if let Some(f) = &self.live.live.last_key_file {
            d.texts[3] = f.clone();
        }
        self.live_form = Some(d);
    }

    /// A key in the Add a server dialog: Tab / arrows move, Enter takes, Esc cancels.
    fn live_form_key(&mut self, key: egui::Key, shift: bool) {
        use super::live_form::Ask;
        let Some(d) = self.live_form.as_mut() else { return };
        let ask = match key {
            egui::Key::Tab => {
                d.step(if shift { -1 } else { 1 });
                None
            }
            egui::Key::ArrowDown => {
                d.step(1);
                None
            }
            egui::Key::ArrowUp => {
                d.step(-1);
                None
            }
            egui::Key::ArrowLeft => {
                d.pick(-1);
                None
            }
            egui::Key::ArrowRight => {
                d.pick(1);
                None
            }
            egui::Key::Enter => d.activate(),
            egui::Key::Escape => Some(Ask::Cancel),
            _ => None,
        };
        if let Some(a) = ask {
            self.live_form_ask(a);
        }
    }

    /// What the dialog asked: keep the server, or say why not and keep the dialog.
    fn live_form_ask(&mut self, a: super::live_form::Ask) {
        use super::live_form::Ask;
        match a {
            Ask::Cancel => self.live_form = None,
            Ask::Add(s) => {
                let name = s.name.clone();
                match self.live.live.store.add(s) {
                    Ok(()) => {
                        self.live_form = None;
                        self.live.note = Some((
                            ob_look::lamp::Mark::Ok,
                            match self.live.live.store.file() {
                                Some(f) => words::live_saved_at(&f.display().to_string()),
                                None => name,
                            },
                        ));
                    }
                    Err(e) => {
                        if let Some(d) = self.live_form.as_mut() {
                            d.failed = Some(words::live_not_saved(&e));
                        }
                    }
                }
            }
        }
    }

    /// What the dialog asked: write it as one step, or say why not and keep the dialog.
    fn strings_form_ask(&mut self, a: super::strings_form::Ask) {
        use super::strings_form::Ask;
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
        let done = match a {
            Ask::Cancel => {
                self.strings_form = None;
                return;
            }
            Ask::AddLanguage(added) => {
                let label = format!("{} {}", words::t(words::ADD_LANGUAGE), added.name);
                self.changes.add_language(session, &folder, &added, &label)
            }
            Ask::AddString { label, texts } => {
                let Some(root) = self.game.clone().flatten() else {
                    return self.strings_form_failed(words::t(words::GAME_FOLDER_NOT_SET).into());
                };
                let mut sets = Vec::new();
                for (language, text) in texts {
                    let originals = match ob_studio::strings::originals(&root, &language) {
                        Ok(o) => o,
                        // The game's strings, read once for the tab's own language (a test gives them).
                        Err(_) => match self.text_originals.as_ref().filter(|(r, l, _)| *r == root && *l == language) {
                            Some((_, _, v)) => v.to_vec(),
                            None => {
                                return self.strings_form_failed(format!(
                                    "{language}: {}",
                                    words::t(words::GAME_FOLDER_NOT_SET)
                                ));
                            }
                        },
                    };
                    let edit = ob_studio::data::CellEdit {
                        key: format!("{}:{label}", ob_studio::strings::KIND),
                        field: "text",
                        text,
                    };
                    sets.push((language, originals, vec![edit]));
                }
                let step = format!("{} {label}", words::t(words::ADD_STRING));
                let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
                self.changes.edit_strings_in(session, &folder, &sets, &step)
            }
        };
        match done {
            Ok(l) => {
                self.strings_form = None;
                self.data.note = Some(format!("{l} · {}", words::t(words::TAKES_IT_BACK)));
                self.changes.load(&folder);
                self.data_reload();
            }
            Err(e) => self.strings_form_failed(e),
        }
    }

    fn strings_form_failed(&mut self, why: String) {
        if let Some(d) = self.strings_form.as_mut() {
            d.failed = Some(why);
        }
    }

    /// Several cells of the Data page as one undo step (a fill, a paste, an import).
    fn data_cells(&mut self, kind: &'static str, edits: &[ob_studio::data::CellEdit], label: &str, refused: &str) {
        if kind == ob_studio::strings::KIND {
            return self.data_strings(edits, label, refused);
        }
        if let Some(kind) = ob_studio::records::kind(kind) {
            return self.data_records(kind, edits, label, refused);
        }
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
        let done = self.changes.edit_cells(session, &folder, kind, edits, label);
        self.changes.load(&folder);
        self.data_reload();
        self.data.wrote(match done {
            Ok(l) => Ok(format!("{l} · {}", words::t(words::TAKES_IT_BACK))),
            Err(e) => Err(format!("{refused}: {e}")),
        });
    }

    /// Where the table's file is: the mod's reference folder, the place a model's export goes too (never the game's).
    fn data_table_file(&self) -> Option<std::path::PathBuf> {
        let folder = self.open_mod()?.folder.clone();
        let dir = ob_studio::browser::gltf::reference_dir(&self.maps.join(folder));
        Some(dir.join(format!("{}.csv", self.data.kind)))
    }

    /// Write the shown table as CSV.
    fn data_export(&mut self) {
        if self.data.kind == ob_studio::strings::KIND {
            return self.strings_export();
        }
        let (Some(file), Some(g)) = (self.data_table_file(), self.data.grid.as_ref()) else { return };
        let game = self.game.clone().flatten();
        match ob_studio::data::export_file(g, &file, game.as_deref()) {
            Ok(()) => self.data.note = Some(format!("{} {}", words::t(words::TABLE_WRITTEN_TO), file.display())),
            Err(e) => self.data.refuse(format!("{}: {e}", words::t(words::NOT_EXPORTED))),
        }
    }

    /// Bring the table's file back as edits.
    fn data_import(&mut self) {
        if self.data.kind == ob_studio::strings::KIND {
            return self.strings_import();
        }
        let Some(file) = self.data_table_file() else { return };
        if !file.is_file() {
            self.data.refuse(words::t(words::NO_TABLE_FILE_YET).into());
            return;
        }
        let ask = match ob_studio::data::read_file(&file) {
            Ok(text) => self.data.import(&text),
            Err(e) => {
                self.data.refuse(format!("{}: {e}", words::t(words::NOT_IMPORTED)));
                None
            }
        };
        self.data_ask(ask);
    }

    /// The translator's tables of the strings tab: `strings-<language>.csv` and `.po` in the mod's reference folder.
    fn strings_tables(&mut self) -> Option<(String, std::path::PathBuf, std::path::PathBuf)> {
        let folder = self.open_mod()?.folder.clone();
        let (language, _) = self.texts_of()?;
        let dir = ob_studio::browser::gltf::reference_dir(&self.maps.join(folder));
        let key = ob_assets::mod_packs::strings::key_of(&language);
        Some((language, dir.join(format!("strings-{key}.csv")), dir.join(format!("strings-{key}.po"))))
    }

    /// Write the strings as both translators' tables: every string with the original beside this mod's text.
    fn strings_export(&mut self) {
        let (Some(folder), Some((language, csv, po)), Some((_, originals))) =
            (self.open_mod().map(|m| m.folder.clone()), self.strings_tables(), self.texts_of())
        else {
            return;
        };
        let mine = std::fs::read_to_string(self.maps.join(folder).join(ob_studio::strings::file_of(&language)))
            .ok()
            .and_then(|t| ob_studio::strings::read(&t).ok())
            .unwrap_or_default();
        let lines = ob_studio::strings::lines(&originals, &mine, false);
        let key = ob_assets::mod_packs::strings::key_of(&language);
        let done = (|| -> std::io::Result<()> {
            if let Some(d) = csv.parent() {
                std::fs::create_dir_all(d)?;
            }
            ob_core::platform::fs::write_atomic(&csv, ob_studio::strings::export(&lines, &key, false).as_bytes(), false)?;
            ob_core::platform::fs::write_atomic(&po, ob_studio::strings::export(&lines, &key, true).as_bytes(), false)
        })();
        match done {
            Ok(()) => self.data.note = Some(format!("{} {} · {}", words::t(words::TABLE_WRITTEN_TO), csv.display(), po.display())),
            Err(e) => self.data.refuse(format!("{}: {e}", words::t(words::NOT_EXPORTED))),
        }
    }

    /// Bring a translator's table back (the newer of the two files) as one undo step.
    fn strings_import(&mut self) {
        let Some((language, csv, po)) = self.strings_tables() else { return };
        let newest = [&po, &csv]
            .into_iter()
            .filter_map(|p| Some((std::fs::metadata(p).ok()?.modified().ok()?, p)))
            .max_by_key(|x| x.0)
            .map(|x| x.1.clone());
        let Some(file) = newest else {
            self.data.refuse(words::t(words::NO_TABLE_FILE_YET).into());
            return;
        };
        let (Some(folder), Some((_, originals))) = (self.open_mod().map(|m| m.folder.clone()), self.texts_of()) else { return };
        let mine = std::fs::read_to_string(self.maps.join(folder).join(ob_studio::strings::file_of(&language)))
            .ok()
            .and_then(|t| ob_studio::strings::read(&t).ok())
            .unwrap_or_default();
        let got = std::fs::read(&file)
            .map_err(|e| e.to_string())
            .and_then(|b| ob_studio::strings::import(&String::from_utf8_lossy(&b), ob_studio::strings::is_po(&file.to_string_lossy()), false));
        match got {
            Ok(got) => {
                let edits = ob_studio::strings::edits_of(&got, &mine, &originals);
                if edits.is_empty() {
                    self.data.note = Some(words::t(words::NOTHING_TO_CHANGE).into());
                } else {
                    let label = format!("{} {} ({})", words::t(words::IMPORT_TABLE), words::t(words::LABEL_STRINGS), edits.len());
                    self.data_strings(&edits, &label, words::t(words::NOT_IMPORTED));
                }
            }
            Err(e) => self.data.refuse(format!("{}: {e}", words::t(words::NOT_IMPORTED))),
        }
    }

    /// A Data row's entry on the Changes page.
    pub(super) fn data_show_changes(&mut self, kind: &str, key: &str) {
        self.workspace(Workspace::Changes);
        if !self.changes.focus_item(kind, key) {
            self.verdict = Some(words::t(words::CHANGES_HAS_NO_ENTRY_FOR_THAT).into());
        }
    }

    /// The keys of this frame's input that are the shell's: taken out of the input, run.
    fn take_keys(&mut self, raw: &mut egui::RawInput) {
        if self.close_ask.is_some() {
            self.close_ask_keys(raw);
            return;
        }
        if self.strings_form.is_some() {
            // The dialog has the keys: Tab, the arrows up and down (left and right on the language), Enter and Esc
            // are its own; the rest types.
            let on_language =
                self.strings_form.as_ref().is_some_and(|d| d.part() == super::strings_form::Part::Language);
            let mut keys = vec![];
            raw.events.retain(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if !modifiers.command
                        && !modifiers.alt
                        && (matches!(
                            key,
                            egui::Key::Tab
                                | egui::Key::ArrowUp
                                | egui::Key::ArrowDown
                                | egui::Key::Enter
                                | egui::Key::Escape
                        ) || on_language && matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight)) =>
                {
                    keys.push((*key, modifiers.shift));
                    false
                }
                egui::Event::Key { modifiers, key, .. }
                    if modifiers.command
                        && !matches!(
                            key,
                            egui::Key::A | egui::Key::C | egui::Key::V | egui::Key::X | egui::Key::Z | egui::Key::Y
                        ) =>
                {
                    false
                }
                egui::Event::PointerButton { pressed: true, .. } => {
                    self.nav.mouse();
                    true
                }
                _ => true,
            });
            for (key, shift) in keys {
                self.nav.input = InputKind::Keyboard;
                self.strings_form_key(key, shift);
            }
            return;
        }
        if self.live_form.is_some() {
            // The dialog has the keys: Tab, the arrows up and down (left and right on the way), Enter and Esc are
            // its own; the rest types.
            let on_way = self.live_form.as_ref().is_some_and(|d| d.part() == super::live_form::Part::Way);
            let mut keys = vec![];
            raw.events.retain(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if !modifiers.command
                        && !modifiers.alt
                        && (matches!(
                            key,
                            egui::Key::Tab | egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::Enter | egui::Key::Escape
                        ) || on_way && matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight)) =>
                {
                    keys.push((*key, modifiers.shift));
                    false
                }
                egui::Event::Key { modifiers, key, .. }
                    if modifiers.command
                        && !matches!(
                            key,
                            egui::Key::A | egui::Key::C | egui::Key::V | egui::Key::X | egui::Key::Z | egui::Key::Y
                        ) =>
                {
                    false
                }
                egui::Event::PointerButton { pressed: true, .. } => {
                    self.nav.mouse();
                    true
                }
                _ => true,
            });
            for (key, shift) in keys {
                self.nav.input = InputKind::Keyboard;
                self.live_form_key(key, shift);
            }
            return;
        }
        if self.media_form.is_some() {
            // The dialog has the keys: Tab, the arrows up and down (left and right on the kind), Enter and Esc are its own;
            // the rest types.
            let on_kind = self.media_form.as_ref().is_some_and(|d| d.part() == super::media_form::Part::Kind);
            let mut keys = vec![];
            raw.events.retain(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if !modifiers.command
                        && !modifiers.alt
                        && (matches!(key, egui::Key::Tab | egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::Enter | egui::Key::Escape)
                            || on_kind && matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight)) =>
                {
                    keys.push((*key, modifiers.shift));
                    false
                }
                egui::Event::Key { modifiers, key, .. }
                    if modifiers.command
                        && !matches!(key, egui::Key::A | egui::Key::C | egui::Key::V | egui::Key::X | egui::Key::Z | egui::Key::Y) =>
                {
                    false
                }
                egui::Event::PointerButton { pressed: true, .. } => {
                    self.nav.mouse();
                    true
                }
                _ => true,
            });
            for (key, shift) in keys {
                self.nav.input = InputKind::Keyboard;
                self.media_form_key(key, shift);
            }
            return;
        }
        if self.engine_form.is_some() {
            // The dialog has the keys: Tab, the arrows up and down (left and right on the levels), Enter and Esc
            // are its own; the rest types.
            let on_levels = self.engine_form.as_ref().is_some_and(|d| {
                matches!(d.mode, super::engine_form::Mode::Use { .. }) && d.part() == super::engine_form::Part::Second
            });
            let mut keys = vec![];
            raw.events.retain(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if !modifiers.command
                        && !modifiers.alt
                        && (matches!(
                            key,
                            egui::Key::Tab
                                | egui::Key::ArrowUp
                                | egui::Key::ArrowDown
                                | egui::Key::Enter
                                | egui::Key::Escape
                        ) || on_levels && matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight)) =>
                {
                    keys.push((*key, modifiers.shift));
                    false
                }
                egui::Event::Key { modifiers, key, .. }
                    if modifiers.command
                        && !matches!(
                            key,
                            egui::Key::A | egui::Key::C | egui::Key::V | egui::Key::X | egui::Key::Z | egui::Key::Y
                        ) =>
                {
                    false
                }
                egui::Event::PointerButton { pressed: true, .. } => {
                    self.nav.mouse();
                    true
                }
                _ => true,
            });
            for (key, shift) in keys {
                self.nav.input = InputKind::Keyboard;
                self.engine_form_key(key, shift);
            }
            return;
        }
        if self.import.is_some() {
            // The dialog has the keys: Tab, the arrows up and down, Enter and Esc are its own; the rest types.
            let mut keys = vec![];
            raw.events.retain(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if !modifiers.command
                        && !modifiers.alt
                        && matches!(
                            key,
                            egui::Key::Tab
                                | egui::Key::ArrowUp
                                | egui::Key::ArrowDown
                                | egui::Key::Enter
                                | egui::Key::Escape
                        ) =>
                {
                    keys.push((*key, modifiers.shift));
                    false
                }
                // Shortcuts never reach the window under the dialog (the map editor's own keys among them).
                egui::Event::Key { modifiers, key, .. }
                    if modifiers.command
                        && !matches!(
                            key,
                            egui::Key::A | egui::Key::C | egui::Key::V | egui::Key::X | egui::Key::Z | egui::Key::Y
                        ) =>
                {
                    false
                }
                egui::Event::PointerButton { pressed: true, .. } => {
                    self.nav.mouse();
                    true
                }
                _ => true,
            });
            for (key, shift) in keys {
                self.nav.input = InputKind::Keyboard;
                self.import_key(key, shift);
            }
            return;
        }
        if self.new_mod.is_some() {
            // The dialog has the keys: Tab, the arrows up and down, Enter and Esc are its own; the rest types.
            let mut keys = vec![];
            raw.events.retain(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if !modifiers.command
                        && !modifiers.alt
                        && matches!(
                            key,
                            egui::Key::Tab
                                | egui::Key::ArrowUp
                                | egui::Key::ArrowDown
                                | egui::Key::Enter
                                | egui::Key::Escape
                        ) =>
                {
                    keys.push((*key, modifiers.shift));
                    false
                }
                // Shortcuts never reach the window under the dialog (the map editor's own keys among them).
                egui::Event::Key { modifiers, key, .. }
                    if modifiers.command
                        && !matches!(
                            key,
                            egui::Key::A | egui::Key::C | egui::Key::V | egui::Key::X | egui::Key::Z | egui::Key::Y
                        ) =>
                {
                    false
                }
                egui::Event::PointerButton { pressed: true, .. } => {
                    self.nav.mouse();
                    true
                }
                _ => true,
            });
            for (key, shift) in keys {
                self.nav.input = InputKind::Keyboard;
                self.new_mod_key(key, shift);
            }
            return;
        }
        let mut cmds = vec![];
        let typing = self.nav.address_text
            || self.nav.find_open
            || (self.nav.workspace == Workspace::Mod && self.mod_page.editing.is_some())
            || self.conflicts.typing() && self.nav.workspace == Workspace::Conflicts
            || self.extensions.typing() && self.nav.workspace == Workspace::Extensions
            || self.saves.typing() && self.nav.workspace == Workspace::Saves
            || self.cars.typing() && self.nav.workspace == Workspace::Cars
            || self.live.typing() && self.nav.workspace == Workspace::Live
            || (self.nav.workspace == Workspace::Automation && self.automation.is_typing())
            || (self.nav.workspace == Workspace::Data && self.data.typing())
            || (self.nav.workspace == Workspace::Bench && self.bench.typing());
        // In World and Races the map editor has its own keys: its undo, redo and F5 (its shortcuts read them),
        // and while its view, tree or docks have focus the keys that act inside an area.
        let editing = self.editing() && !typing;
        let inside = editing && matches!(self.nav.area, Area::View | Area::Left | Area::Bottom);
        let rows = self.on_changes_rows()
            || (self.on_mod_rows() && self.mod_page.editing.is_none())
            || self.on_agents_rows()
            || (self.on_lists_rows() && !self.typing_in_lists())
            || (self.on_automation_rows() && !self.automation.is_typing())
            || self.on_home_rows()
            || self.on_browser_rows()
            || self.on_looks_rows()
            || self.on_hud_rows()
            || self.on_career_rows()
            || (self.on_bench_rows() && !self.bench.typing())
            || self.on_settings_rows();
        let settings_rows = self.on_settings_rows();
        let data_rows = self.on_data_rows() && !self.data.typing();
        let agents_rows = self.on_agents_rows() || (self.on_automation_rows() && !self.automation.is_typing());
        let browser_rows = self.on_browser_rows();
        let hud_rows = self.on_hud_rows() || self.on_career_rows() || (self.on_bench_rows() && !self.bench.typing());
        let bench_keys = self.on_bench_rows() && !self.bench.typing();
        let mut bench_run_key = false;
        let mut stream_key = false;
        let mut bench_go: Option<bench::Start> = None;
        let mut bench_spin_key = false;
        let browser_chips = browser_rows && self.browser.focus < browser::FIRST_RESULT;
        let mut chip_keys = vec![];
        let mut export_key = false;
        let mut area_key = false;
        let mut import_key = false;
        let mut watch_key = false;
        let mut engine_use_key = false;
        let mut engine_add_key = false;
        let mut media_add_key = false;
        let mut media_remove_key = false;
        let mut media_undo_key = false;
        let looks_rows = self.on_looks_rows();
        let pick_armed = self.pick_armed();
        let mut pick_cancel = false;
        let mut blank_key = false;
        let mut pick_key = false;
        // The before / after divider's keys: arrows and Home / End (while the search field is empty; with Ctrl always,
        // as the field keeps the plain ones for its cursor), Ctrl+R swaps the sides, Ctrl+T slider or side by side.
        let divider_free = looks_rows && self.looks.query.is_empty();
        let mut divider_keys: Vec<(egui::Key, bool)> = vec![];
        let mut swap_key = false;
        let mut layout_key = false;
        let runs_rows = self.nav.workspace == Workspace::Runs && self.runs.row_focused(&self.ctx);
        let mut runs_steps: Vec<i32> = vec![];
        let mut runs_key = None;
        let spots = self.on_spots();
        let find = self.nav.find_open;
        let places_menu = self.places_menu;
        let mut row_keys = vec![];
        let mut data_acts: Vec<DataKey> = vec![];
        let mut spot_keys = vec![];
        let mut find_keys = vec![];
        let capturing = self.nav.workspace == Workspace::Settings && self.settings.in_keys && self.settings.keys.capturing();
        let mut captured: Vec<nav::Key> = vec![];
        raw.events.retain(|e| match e {
            // The Keys and pads section waits for a key: it is every key's, Esc cancels.
            egui::Event::Key { key, pressed: true, modifiers, .. } if capturing => {
                captured.push(nav::Key { key: *key, ctrl: modifiers.command, shift: modifiers.shift, alt: modifiers.alt });
                false
            }
            egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) if capturing => false,
            egui::Event::Paste(t) if data_rows => {
                data_acts.push(DataKey::Paste(t.clone()));
                false
            }
            egui::Event::Copy if data_rows => {
                data_acts.push(DataKey::Copy);
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if data_rows
                    && ["data.select_all", "data.export", "data.import", "data.add_language", "data.add_string"]
                        .iter()
                        .any(|id| bindings::hit(id, *key, modifiers)) =>
            {
                data_acts.push(if bindings::hit("data.select_all", *key, modifiers) {
                    DataKey::All
                } else if bindings::hit("data.export", *key, modifiers) {
                    DataKey::Export
                } else if bindings::hit("data.import", *key, modifiers) {
                    DataKey::Import
                } else if bindings::hit("data.add_language", *key, modifiers) {
                    DataKey::AddLanguage
                } else {
                    DataKey::AddString
                });
                false
            }
            // The Dyno's car steps: the page reads them as Page Up / Page Down.
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if data_rows && (bindings::hit("data.dyno_prev", *key, modifiers) || bindings::hit("data.dyno_next", *key, modifiers)) =>
            {
                row_keys.push((if bindings::hit("data.dyno_prev", *key, modifiers) { egui::Key::PageUp } else { egui::Key::PageDown }, false));
                false
            }
            egui::Event::Key { key, pressed: true, .. } if places_menu && *key == egui::Key::Escape => {
                find_keys.push(*key);
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if find
                    && !modifiers.command
                    && !modifiers.alt
                    && matches!(key, egui::Key::ArrowUp | egui::Key::ArrowDown) =>
            {
                find_keys.push(*key);
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if browser_rows
                    && !modifiers.command
                    && !modifiers.alt
                    && matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight) =>
            {
                // On a chip line they change the chip; on a result they move the cursor in the search field.
                if browser_chips {
                    chip_keys.push(if *key == egui::Key::ArrowLeft { -1 } else { 1 });
                    false
                } else {
                    true
                }
            }
            egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } if pick_armed => {
                pick_cancel = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if editing && self.nav.workspace == Workspace::World && bindings::hit("stream.open", *key, modifiers) =>
            {
                stream_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if bench_keys && bindings::hit("bench.run", *key, modifiers) => {
                bench_run_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if bench_keys && bindings::hit("bench.prove", *key, modifiers) => {
                bench_go = Some(bench::Start::Prove);
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if bench_keys && bindings::hit("bench.find", *key, modifiers) => {
                bench_go = Some(bench::Start::Find);
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if bench_keys && bindings::hit("bench.spin", *key, modifiers) => {
                bench_spin_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if looks_rows && bindings::hit("looks.blank", *key, modifiers) =>
            {
                blank_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if looks_rows
                    && !modifiers.alt
                    && matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight | egui::Key::Home | egui::Key::End)
                    && (divider_free || modifiers.command) =>
            {
                divider_keys.push((*key, modifiers.shift));
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if looks_rows && bindings::hit("looks.swap", *key, modifiers) =>
            {
                swap_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if looks_rows && bindings::hit("looks.layout", *key, modifiers) =>
            {
                layout_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if looks_rows && bindings::hit("looks.pick", *key, modifiers) =>
            {
                pick_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if browser_rows && bindings::hit("browser.export", *key, modifiers) =>
            {
                export_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if browser_rows && bindings::hit("browser.export_area", *key, modifiers) =>
            {
                area_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if browser_rows && bindings::hit("browser.watch", *key, modifiers) =>
            {
                watch_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if browser_rows && bindings::hit("browser.engine_use", *key, modifiers) =>
            {
                engine_use_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if browser_rows && bindings::hit("browser.engine_add", *key, modifiers) =>
            {
                engine_add_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if browser_rows && bindings::hit("browser.media_add", *key, modifiers) =>
            {
                media_add_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if browser_rows && bindings::hit("browser.media_remove", *key, modifiers) =>
            {
                media_remove_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if browser_rows && bindings::hit("browser.media_undo", *key, modifiers) =>
            {
                media_undo_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } if browser_rows && bindings::hit("browser.import", *key, modifiers) =>
            {
                import_key = true;
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if runs_rows
                    && !modifiers.command
                    && !modifiers.alt
                    && !modifiers.shift
                    && matches!(key, egui::Key::ArrowUp | egui::Key::ArrowDown) =>
            {
                runs_steps.push(if *key == egui::Key::ArrowUp { -1 } else { 1 });
                false
            }
            // The list's own keys: the editor must not see them (Delete would delete its selection).
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if runs_rows && bindings::runs_action(*key, modifiers).is_some() =>
            {
                runs_key = bindings::runs_action(*key, modifiers);
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if (rows || data_rows)
                    && !modifiers.command
                    && !modifiers.alt
                    && (matches!(
                        key,
                        egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::Enter | egui::Key::Tab
                    ) || ((data_rows || hud_rows || agents_rows || settings_rows || self.on_lists_rows()) && matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight))) =>
            {
                row_keys.push((*key, modifiers.shift));
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if spots
                    && !modifiers.command
                    && !modifiers.alt
                    && matches!(
                        key,
                        egui::Key::ArrowUp
                            | egui::Key::ArrowDown
                            | egui::Key::ArrowLeft
                            | egui::Key::ArrowRight
                            | egui::Key::Enter
                            | egui::Key::Tab
                    ) =>
            {
                spot_keys.push((*key, modifiers.shift));
                false
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } => {
                let k = nav::Key { key: *key, ctrl: modifiers.command, shift: modifiers.shift, alt: modifiers.alt };
                match nav::key_command(k) {
                    Some(Command::Undo | Command::Redo | Command::Test) if editing => true,
                    Some(Command::Back | Command::Select | Command::Move | Command::Change) if inside => true,
                    // A field on a page does not hold the workspaces' keys: its text is kept (`keep_left_pages`) or waits.
                    Some(c @ (Command::Workspace(_) | Command::NextWorkspace | Command::PrevWorkspace))
                        if !self.nav.address_text && !self.nav.find_open =>
                    {
                        cmds.push(c);
                        false
                    }
                    // While typing, only the keys that leave the field are the shell's.
                    Some(c)
                        if typing
                            && !matches!(
                                c,
                                Command::Back
                                    | Command::Select
                                    | Command::NextArea
                                    | Command::PrevArea
                                    | Command::NewMod
                            ) =>
                    {
                        true
                    }
                    Some(c) => {
                        cmds.push(c);
                        false
                    }
                    None => true,
                }
            }
            egui::Event::PointerButton { pressed: true, .. } | egui::Event::MouseWheel { .. } => {
                self.nav.mouse();
                true
            }
            _ => true,
        });
        for chord in captured.into_iter().take(1) {
            self.nav.input = InputKind::Keyboard;
            self.settings.keys.capture_key(chord);
        }
        for key in find_keys {
            self.nav.input = InputKind::Keyboard;
            match key {
                egui::Key::ArrowUp => self.find_step(-1),
                egui::Key::ArrowDown => self.find_step(1),
                _ => self.places_menu = false,
            }
        }
        for (key, shift) in spot_keys {
            self.nav.input = InputKind::Keyboard;
            self.spot_key(key, shift);
        }
        if runs_key.is_some() {
            self.runs.key = runs_key;
        }
        for d in runs_steps {
            self.nav.input = InputKind::Keyboard;
            self.runs.step(&self.ctx, d);
        }
        for d in chip_keys {
            self.nav.input = InputKind::Keyboard;
            self.browser.step_chip(d);
        }
        for (on, id) in [(export_key, "browser.export"), (area_key, "browser.export_area")] {
            if on {
                self.nav.input = InputKind::Keyboard;
                self.run_local(id);
            }
        }
        if pick_cancel {
            self.nav.input = InputKind::Keyboard;
            self.command(Command::Back, None);
        }
        for (key, shift) in divider_keys {
            self.nav.input = InputKind::Keyboard;
            self.nav.level = Level::Row;
            let step = if shift { looks::BIG_STEP } else { looks::STEP };
            match key {
                egui::Key::ArrowLeft => _ = self.looks.nudge(-step),
                egui::Key::ArrowRight => _ = self.looks.nudge(step),
                egui::Key::Home => self.looks.to_end(false),
                _ => self.looks.to_end(true),
            }
        }
        for (on, id) in [
            (stream_key, "stream.open"),
            (bench_run_key, "bench.run"),
            (bench_go == Some(bench::Start::Prove), "bench.prove"),
            (bench_go == Some(bench::Start::Find), "bench.find"),
            (bench_spin_key, "bench.spin"),
            (swap_key, "looks.swap"),
            (layout_key, "looks.layout"),
            (blank_key, "looks.blank"),
            (pick_key, "looks.pick"),
            (import_key, "browser.import"),
            (watch_key, "browser.watch"),
            (engine_use_key, "browser.engine_use"),
            (engine_add_key, "browser.engine_add"),
            (media_add_key, "browser.media_add"),
            (media_remove_key, "browser.media_remove"),
            (media_undo_key, "browser.media_undo"),
        ] {
            if on {
                self.nav.input = InputKind::Keyboard;
                self.run_local(id);
            }
        }
        for act in data_acts {
            self.nav.input = InputKind::Keyboard;
            let ask = match act {
                DataKey::Paste(t) => self.data.paste(&t),
                DataKey::Copy => self.data.copy(),
                DataKey::All => {
                    self.data.select_all();
                    None
                }
                DataKey::Export => Some(data::Ask::Export),
                DataKey::Import => Some(data::Ask::Import),
                DataKey::AddLanguage => Some(data::Ask::AddLanguage),
                DataKey::AddString => Some(data::Ask::AddString),
            };
            self.data_ask(ask);
        }
        for (key, shift) in row_keys {
            self.nav.input = InputKind::Keyboard;
            self.nav.level = Level::Row;
            if key == egui::Key::Tab {
                let d = if shift { -1 } else { 1 };
                if !self.page_step(d) {
                    self.tab_out(d);
                }
                continue;
            }
            if self.nav.workspace == Workspace::Home {
                match key {
                    egui::Key::ArrowUp => self.home_step(-1),
                    egui::Key::ArrowDown => self.home_step(1),
                    _ => self.home_activate(),
                }
                continue;
            }
            if self.nav.workspace == Workspace::Settings {
                let act = match key {
                    egui::Key::ArrowUp => {
                        self.settings.step_focus(-1);
                        None
                    }
                    egui::Key::ArrowDown => {
                        self.settings.step_focus(1);
                        None
                    }
                    egui::Key::ArrowLeft => self.settings.change(-1),
                    egui::Key::ArrowRight => self.settings.change(1),
                    _ => self.settings.activate(),
                };
                if let Some(a) = act {
                    self.settings_act(a);
                }
                continue;
            }
            if self.nav.workspace == Workspace::Data {
                match key {
                    egui::Key::ArrowUp => _ = self.data.step_row(-1, shift),
                    egui::Key::ArrowDown => _ = self.data.step_row(1, shift),
                    egui::Key::ArrowLeft => _ = self.data.step_col(-1, shift),
                    egui::Key::ArrowRight => _ = self.data.step_col(1, shift),
                    egui::Key::PageUp | egui::Key::PageDown => {
                        if self.data.on_dyno() {
                            self.data.dyno.step_car(if key == egui::Key::PageUp { -1 } else { 1 });
                        }
                    }
                    _ => self.data_activate(),
                }
                continue;
            }
            if self.nav.workspace == Workspace::Browser || self.in_browser_dock() {
                match key {
                    egui::Key::ArrowUp => {
                        self.browser.step_focus(-1);
                    }
                    egui::Key::ArrowDown => {
                        self.browser.step_focus(1);
                    }
                    _ => {
                        if let Some(a) = self.browser.activate() {
                            self.browser_act(a);
                        }
                    }
                }
                continue;
            }
            if self.nav.workspace == Workspace::Bench {
                let act = match key {
                    egui::Key::ArrowUp => self.bench.vertical(-1, shift),
                    egui::Key::ArrowDown => self.bench.vertical(1, shift),
                    egui::Key::ArrowLeft => self.bench.horizontal(-1, shift),
                    egui::Key::ArrowRight => self.bench.horizontal(1, shift),
                    _ => self.bench.activate(),
                };
                if let Some(a) = act {
                    self.bench_ask(a);
                }
                continue;
            }
            if self.nav.workspace == Workspace::Career {
                let act = match key {
                    egui::Key::ArrowUp => {
                        self.career.vertical(-1);
                        None
                    }
                    egui::Key::ArrowDown => {
                        self.career.vertical(1);
                        None
                    }
                    egui::Key::ArrowLeft => {
                        self.career.horizontal(-1);
                        None
                    }
                    egui::Key::ArrowRight => {
                        self.career.horizontal(1);
                        None
                    }
                    _ => self.career.activate(),
                };
                if let Some(a) = act {
                    self.career_ask(a);
                }
                continue;
            }
            if self.nav.workspace == Workspace::Hud {
                let act = match key {
                    egui::Key::ArrowUp => {
                        self.hud.step_focus(-1);
                        None
                    }
                    egui::Key::ArrowDown => {
                        self.hud.step_focus(1);
                        None
                    }
                    egui::Key::ArrowLeft => self.hud.change(-1, shift),
                    egui::Key::ArrowRight => self.hud.change(1, shift),
                    _ => self.hud.activate(),
                };
                if let Some(a) = act {
                    self.hud_act(a);
                }
                continue;
            }
            if self.nav.workspace == Workspace::Looks {
                match key {
                    egui::Key::ArrowUp => {
                        self.looks.step_focus(-1);
                    }
                    egui::Key::ArrowDown => {
                        self.looks.step_focus(1);
                    }
                    _ => {
                        if let Some(a) = self.looks.activate() {
                            self.looks_act(a);
                        }
                    }
                }
                continue;
            }
            if let Some(page) = self.lists_open() {
                match key {
                    egui::Key::ArrowUp => _ = page.step_focus(-1),
                    egui::Key::ArrowDown => _ = page.step_focus(1),
                    egui::Key::ArrowLeft => page.change(-1),
                    egui::Key::ArrowRight => page.change(1),
                    _ => _ = page.activate(),
                }
                continue;
            }
            if self.nav.workspace == Workspace::Automation {
                let act = match key {
                    egui::Key::ArrowUp => {
                        self.automation.step_focus(-1);
                        None
                    }
                    egui::Key::ArrowDown => {
                        self.automation.step_focus(1);
                        None
                    }
                    egui::Key::ArrowLeft => self.automation.change(-1),
                    egui::Key::ArrowRight => self.automation.change(1),
                    _ => self.automation.activate(),
                };
                if let Some(a) = act {
                    self.automation_act(a);
                }
                continue;
            }
            if self.nav.workspace == Workspace::Agents || self.in_agents_dock() {
                let act = match key {
                    egui::Key::ArrowUp => {
                        self.agents.step_focus(-1);
                        None
                    }
                    egui::Key::ArrowDown => {
                        self.agents.step_focus(1);
                        None
                    }
                    egui::Key::ArrowLeft => self.agents.change(-1),
                    egui::Key::ArrowRight => self.agents.change(1),
                    _ => self.agents.activate(),
                };
                if let Some(a) = act {
                    self.agents_act(a);
                }
                continue;
            }
            if self.nav.workspace == Workspace::Mod {
                match key {
                    egui::Key::ArrowUp => self.mod_page.step_focus(-1),
                    egui::Key::ArrowDown => self.mod_page.step_focus(1),
                    _ => {
                        if let Some(a) = self.mod_page.activate() {
                            self.mod_act(a);
                        }
                    }
                }
                continue;
            }
            match key {
                egui::Key::ArrowUp => self.changes.step_focus(-1, shift),
                egui::Key::ArrowDown => self.changes.step_focus(1, shift),
                _ => self.changes.toggle_pick(),
            }
        }
        for c in cmds {
            if c == Command::Back && self.verdict.is_some() {
                self.verdict = None;
                continue;
            }
            if self.nav.workspace == Workspace::Settings && c == Command::Back && self.settings.back() {
                continue;
            }
            if self.nav.workspace == Workspace::Hud && c == Command::Back && self.on_hud_rows() && self.hud.back() {
                continue;
            }
            if self.nav.workspace == Workspace::Career && c == Command::Back && self.on_career_rows() && self.career.back() {
                continue;
            }
            if self.nav.workspace == Workspace::Bench && self.on_bench_rows() {
                if c == Command::Back && self.bench.back() {
                    continue;
                }
                if c == Command::Select && self.bench.typing() {
                    if let Some(a) = self.bench.activate() {
                        self.bench_ask(a);
                    }
                    continue;
                }
            }
            if self.nav.workspace == Workspace::Automation && c == Command::Back && self.automation.back() {
                continue;
            }
            if self.nav.workspace == Workspace::Automation && c == Command::Select && self.automation.is_typing() {
                if let Some(a) = self.automation.activate() {
                    self.automation_act(a);
                }
                continue;
            }
            if self.nav.workspace == Workspace::Data {
                if c == Command::Select && self.data.editing.is_some() {
                    self.data_activate();
                    continue;
                }
                if c == Command::Back && self.data.back() {
                    continue;
                }
            }
            if let Some(page) = self.lists_open() {
                if c == Command::Select && page.typing() {
                    page.activate();
                    continue;
                }
                if c == Command::Back && page.back() {
                    continue;
                }
            }
            if self.nav.workspace == Workspace::Mod {
                // The text field: Enter keeps it (one step), Esc leaves it; the warning: Enter exports, Esc not.
                if c == Command::Select && (self.mod_page.editing.is_some() || self.mod_page.confirm) {
                    if let Some(a) = self.mod_page.activate() {
                        self.mod_act(a);
                    }
                    continue;
                }
                if c == Command::Back && self.mod_page.back() {
                    continue;
                }
            }
            if c == Command::Select && self.nav.address_text {
                self.nav.input = InputKind::Keyboard;
                self.nav.address_text = false;
                self.nav.level = Level::Area;
                match Address::parse(&self.address_edit) {
                    Ok(a) => self.verdict = self.go(&a).err(),
                    Err(e) => self.verdict = Some(e.to_string()),
                }
                continue;
            }
            if c == Command::Select && self.nav.find_open {
                self.find_enter();
                continue;
            }
            self.command(c, None);
        }
    }

    /// The model watcher's news (a save taken in, or why one was not) go to the verdict line.
    fn poll_model_watch(&mut self) {
        let Some(w) = self.model_watch.as_ref() else { return };
        let s = w.state();
        let now = (s.takes, s.error.clone());
        if now == self.model_watch_seen {
            return;
        }
        self.model_watch_seen = now;
        self.verdict = match (s.error, s.last) {
            (Some(e), _) => Some(format!("{}: not taken in: {e}", w.model)),
            (None, Some(l)) => Some(format!("Watching {}: last save taken in: {l}", w.model)),
            _ => None,
        };
    }

    /// One frame. Its texture changes are kept for the next paint (the output's `textures_delta` is left empty).
    pub fn frame(&mut self, mut raw: egui::RawInput) -> egui::FullOutput {
        self.poll_model_watch();
        self.sync_editor();
        self.apply_shade();
        if self.browser_dock_in && !self.in_browser_dock() {
            self.browser_dock_in = false;
        }
        if self.agents_dock_in && !self.in_agents_dock() {
            self.agents_dock_in = false;
        }
        self.guide_frame();
        self.verdict_events(&raw);
        self.take_mouse_places(&mut raw);
        self.take_keys(&mut raw);
        self.keep_left_pages();
        self.follow_history();
        self.follow_checks();
        self.editor_refusals();
        let ctx = self.ctx.clone();
        self.spots.begin();
        self.refresh_stack();
        self.refresh_preview();
        // The performance overlay (Settings; off: not even the clock is read).
        let timing = super::access::perf_overlay().then(std::time::Instant::now);
        let mut full = ctx.run_ui(raw, |ui| {
            self.declare_popouts(ui.ctx());
            self.ui(ui);
            if timing.is_some() {
                self.perf.draw(&ctx, ui.max_rect());
            }
        });
        if let Some(began) = timing {
            self.perf.frame(began, began.elapsed());
        }
        self.spots.end();
        if let Some(o) = super::stack::take_open(&ctx) {
            self.show_stack(&o.0);
        }
        self.take_pick();
        self.textures.0.append(std::mem::take(&mut full.textures_delta));
        full
    }

    /// Register one of the shell's controls drawn at `r` ([`focus`]); true when it has the focus and keys or a pad
    /// are in use (the selection fill drawn under it when `fill`; the ring comes after everything).
    fn spot(&mut self, p: &egui::Painter, a: Area, s: Spot, r: Rect, fill: bool) -> bool {
        let f = self.spots.add(a, s, r) && self.nav.area == a && self.nav.legend();
        if f && fill {
            focus::fill(p, r);
        }
        f
    }

    fn time(&self) -> f32 {
        if self.fixed_clock { 0.15 } else { self.ctx.input(|i| i.time as f32) }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        let screen = ui.max_rect();
        // Rows and hit targets: 24 points, 32 while a pad is used.
        let row = if self.nav.input.is_pad() { 32.0 } else { 24.0 };
        ui.style_mut().spacing.interact_size.y = row;
        let mut want = self.want();
        // The menus' and the mod name's widths as drawn.
        let mw = |s: &str, f: egui::FontId| ui.painter().layout_no_wrap(s.to_string(), f, Color32::WHITE).size().x;
        // Each menu: its word in the button face with the buttons' padding, and the gap between menus.
        let pad = MENU_GAP + 4.0;
        want.menus_w = MENUS.iter().map(|m| mw(words::t(m), egui::TextStyle::Button.resolve(ui.style())) + pad).sum::<f32>();
        want.mod_name_w = mw(&self.open_mod().map_or(String::new(), |m| m.name.clone()), font(SEMI, 15.0)) + 26.0;
        let l = layout::layout(screen.width(), screen.height(), &want);
        ui.painter().rect_filled(screen, 0.0, draw::page_fill());
        if l.too_small {
            ui.painter().text(
                screen.center(),
                Align2::CENTER_CENTER,
                words::t(words::TOO_SMALL),
                font("body", 15.0),
                rgb(tokens().ink),
            );
            self.last = Some(l);
            return;
        }
        let editing = self.editing();
        if editing && let Some(app) = self.editor_app() {
            app.begin_frame(ui.ctx());
        }
        self.menu_bar(ui, &l);
        self.rail(ui, &l);
        match self.nav.workspace.kind() {
            Kind::Page => {
                self.page(ui, &l);
                if self.nav.workspace == Workspace::Mod {
                    self.right_area(ui, &l);
                }
            }
            Kind::Tool => self.tool(ui, &l),
        }
        if !editing {
            self.background_editor(ui);
        }
        self.guide_rect = None;
        if self.nav.workspace != Workspace::Home && !self.dialog_up() {
            self.guide_card(ui, &l);
        }
        if let Some(r) = l.legend {
            self.legend(ui, r);
        }
        self.status(ui, &l);
        self.focus_line(ui, &l);
        match self.verdict.clone() {
            Some(v) => self.verdict_box(ui, &l, &v),
            None => self.verdict_shown = None,
        }
        if self.nav.find_open {
            self.find_list(ui, &l);
        }
        if self.places_menu {
            self.places_list(ui, &l);
        }
        if self.nav.level == Level::Menu {
            self.focus_menu(ui, &l);
        }
        if self.controls {
            self.controls_window(ui);
        }
        if self.strings_form.is_some() {
            let focused = self.nav.legend();
            let ask = self.strings_form.as_mut().and_then(|d| d.draw(ui, screen, focused));
            if let Some(a) = ask {
                self.strings_form_ask(a);
            }
        }
        if self.live_form.is_some() {
            let focused = self.nav.legend();
            let ask = self.live_form.as_mut().and_then(|d| d.draw(ui, screen, focused));
            if let Some(a) = ask {
                self.live_form_ask(a);
            }
        }
        if self.new_mod.is_some() {
            let maps = self.maps.clone();
            let focused = self.nav.legend();
            let ask = self.new_mod.as_mut().and_then(|d| d.draw(ui, screen, &maps, focused));
            if let Some(a) = ask {
                self.new_mod_ask(a);
            }
        }
        if self.engine_form.is_some() {
            let focused = self.nav.legend();
            let ask = self.engine_form.as_mut().and_then(|d| d.draw(ui, screen, focused));
            if let Some(a) = ask {
                self.engine_form_ask(a);
            }
        }
        if self.media_form.is_some() {
            let focused = self.nav.legend();
            let ask = self.media_form.as_mut().and_then(|d| d.draw(ui, screen, focused));
            if let Some(a) = ask {
                self.media_form_ask(a);
            }
        }
        if self.import.is_some() {
            let dir = self.open_mod().map(|m| m.dir.clone()).unwrap_or_default();
            let focused = self.nav.legend();
            let ask = self.import.as_mut().and_then(|d| d.draw(ui, screen, &dir, focused));
            if let Some(a) = ask {
                self.import_ask(a);
            }
        }
        self.close_ask_draw(ui, screen);
        if editing && let Some(app) = self.editor_app() {
            app.end_frame(ui.ctx());
            // The editor's own Quit (Ctrl+Q) closes the window.
            if app.quit {
                self.quit = true;
            }
        }
        self.last = Some(l);
    }

    // --- menu bar -------------------------------------------------------------------------------------------

    fn menu_bar(&mut self, ui: &mut egui::Ui, l: &Layout) {
        let t = tokens();
        let p = ui.painter().clone();
        p.rect_filled(l.menu.bar, 0.0, draw::page_fill());
        p.line_segment([l.menu.bar.left_bottom(), l.menu.bar.right_bottom()], Stroke::new(1.0, draw::rule()));
        ui.scope_builder(UiBuilder::new().max_rect(l.menu.menus), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = MENU_GAP;
                ui.style_mut().visuals.button_frame = false;
                let short = l.menu.short_menus;
                ui.menu_button(words::t(words::FILE), |ui| {
                    if ui.add(egui::Button::new(words::t(words::NEW_MOD)).shortcut_text(bindings::label("new_mod"))).clicked() {
                        self.open_new_mod();
                    }
                    if ui.add(egui::Button::new(words::t(words::IMPORT)).shortcut_text(bindings::label("import_file"))).clicked() {
                        self.open_import();
                    }
                    ui.separator();
                    if short {
                        ui.label(RichText::new(words::t(words::MOD)).color(rgb(t.dim)));
                        self.mod_menu(ui);
                        ui.separator();
                    }
                    if let Some(app) = self.editor_app() {
                        app.menu_items(ui, menu::mod_file_items);
                        ui.separator();
                    } else if self.open_mod().is_some() {
                        // Off the editor's pages the mod is still open: its pack exports from here.
                        if ui.button(words::t(words::EXPORT_AS_MOD_PACK)).clicked() {
                            self.export_pack_here();
                            ui.close();
                        }
                        ui.separator();
                    }
                    if ui.button(words::t(words::QUIT)).clicked() && self.close_requested() {
                        self.quit = true;
                    }
                });
                ui.menu_button(words::t(words::EDIT), |ui| {
                    if let Some(app) = self.editor_app() {
                        app.menu_items(ui, menu::edit_items);
                        ui.separator();
                    } else if let Some(c) = self.undo_items(ui) {
                        self.command(c, None);
                        ui.close();
                    }
                    if (self.nav.workspace == Workspace::Browser || self.in_browser_dock()) && self.browser.engine_use_act().is_some() {
                        ui.separator();
                        let has = true;
                        if ui
                            .add_enabled(has, egui::Button::new(words::t(words::ENGINE_USE_FOR_CAR)).shortcut_text(bindings::label("browser.engine_use")))
                            .clicked()
                        {
                            self.run_local("browser.engine_use");
                        }
                        if ui
                            .add(egui::Button::new(words::t(words::ENGINE_ADD)).shortcut_text(bindings::label("browser.engine_add")))
                            .clicked()
                        {
                            self.run_local("browser.engine_add");
                        }
                        ui.separator();
                    }
                    if (self.nav.workspace == Workspace::Browser || self.in_browser_dock()) && self.browser.query.kind == ob_studio::browser::Kind::Media {
                        ui.separator();
                        for (label, id) in [
                            (words::MEDIA_ADD, "browser.media_add"),
                            (words::MEDIA_REMOVE, "browser.media_remove"),
                            (words::MEDIA_UNDO, "browser.media_undo"),
                        ] {
                            if ui.add(egui::Button::new(words::t(label)).shortcut_text(bindings::label(id))).clicked() {
                                self.run_local(id);
                            }
                        }
                        ui.separator();
                    }
                    if self.nav.workspace == Workspace::Data && self.data.kind == ob_studio::strings::KIND {
                        ui.separator();
                        if ui
                            .add(egui::Button::new(words::t(words::ADD_LANGUAGE)).shortcut_text(bindings::label("data.add_language")))
                            .clicked()
                        {
                            self.strings_form_open(super::strings_form::Mode::Language);
                        }
                        if ui
                            .add(egui::Button::new(words::t(words::ADD_STRING)).shortcut_text(bindings::label("data.add_string")))
                            .clicked()
                        {
                            self.strings_form_open(super::strings_form::Mode::String);
                        }
                        ui.separator();
                    }
                    if ui.add(egui::Button::new(words::t(words::COPY_ADDRESS)).shortcut_text(bindings::label("copy_address"))).clicked() {
                        self.command(Command::CopyAddress, None);
                    }
                });
                ui.menu_button(words::t(words::VIEW), |ui| {
                    if let Some(app) = self.editor_app() {
                        app.menu_items(ui, menu::view_items);
                        ui.separator();
                    }
                    self.shading_menu(ui);
                    if let Some(d) = self.focused_dock() {
                        let (word, pop) = if self.popped(d) { (words::DOCK_BACK, false) } else { (words::POP_OUT, true) };
                        if ui.add(egui::Button::new(format!("{} · {}", words::t(word), d.name())).shortcut_text(bindings::label("pop_out"))).clicked() {
                            if pop { self.pop_out(d) } else { self.dock_back(d) }
                        }
                    }
                    if ui.button(words::t(words::RESET_LAYOUT)).clicked() {
                        self.reset_layout();
                    }
                });
                ui.menu_button(words::t(words::GO), |ui| {
                    // Every place: the rail's, then Changes and Data (the pages that open over World).
                    for w in Workspace::ALL.into_iter().chain(Workspace::PAGES) {
                        if ui.add(egui::Button::new(w.name()).shortcut_text(bindings::workspace_label(w))).clicked()
                        {
                            self.workspace(w);
                        }
                    }
                    ui.separator();
                    if ui.add(egui::Button::new(words::t(words::FIND_2)).shortcut_text(bindings::label("find"))).clicked() {
                        self.command(Command::Find, None);
                    }
                    if ui.add(egui::Button::new(words::t(words::ADDRESS)).shortcut_text(bindings::label("edit_address"))).clicked() {
                        self.command(Command::EditAddress, None);
                    }
                    if short {
                        ui.separator();
                        if let Some(app) = self.editor_app() {
                            app.menu_items(ui, menu::race_items);
                        } else if ui
                            .add_enabled(
                                self.open_mod().is_some(),
                                egui::Button::new(words::t(words::TEST_AGAIN)).shortcut_text("F5"),
                            )
                            .clicked()
                        {
                            self.command(Command::Test, None);
                        }
                    }
                });
                if !short {
                    ui.menu_button(words::t(words::TEST), |ui| {
                        if let Some(app) = self.editor_app() {
                            app.menu_items(ui, menu::race_items);
                        } else if ui
                            .add_enabled(
                                self.open_mod().is_some(),
                                egui::Button::new(words::t(words::TEST_AGAIN)).shortcut_text("F5"),
                            )
                            .clicked()
                        {
                            self.command(Command::Test, None);
                        }
                    });
                    ui.menu_button(words::t(words::MOD), |ui| self.mod_menu(ui));
                }
                ui.menu_button(words::t(words::HELP), |ui| {
                    if ui.add(egui::Button::new(words::t(words::TUTORIAL)).shortcut_text("F1")).clicked() {
                        self.start_tutorial(guide::Tutorial::FirstMod);
                    }
                    if ui.button(words::t(words::RACE_TUTORIAL_ROW)).clicked() {
                        self.start_tutorial(guide::Tutorial::FirstRace);
                    }
                    if ui.button(words::t(words::CONTROLS)).clicked() {
                        self.controls = true;
                    }
                    if let Some(app) = self.editor_app() {
                        ui.separator();
                        ui.label(RichText::new(words::t(words::MAP_EDITOR)).color(rgb(t.dim)));
                        app.menu_items(ui, menu::help_items);
                    }
                });
            });
        });
        // ← →
        let bf = l.menu.back_fwd;
        let half = Rect::from_min_size(bf.min + vec2(0.0, 4.0), vec2(bf.width() / 2.0 - 2.0, bf.height() - 8.0));
        for (i, (txt, can, c, spot)) in [
            ("←", self.places.can_back(), Command::LastPlace, Spot::Back),
            ("→", self.places.can_forward(), Command::NextPlace, Spot::Forward),
        ]
        .into_iter()
        .enumerate()
        {
            let r = half.translate(vec2(i as f32 * (half.width() + 4.0), 0.0));
            let resp = super::draw::named(ui.interact(r, egui::Id::unique(("backfwd", i)), egui::Sense::click()), words::t(if i == 0 { words::BACK } else { words::FORWARD }));
            if !self.spot(&p, Area::Address, spot, r, true) {
                p.rect_filled(r, 4.0, theme::over(t.button_fill, t.page));
            }
            let col = if can { rgb(t.ink) } else { rgb(t.disabled) };
            p.text(r.center(), Align2::CENTER_CENTER, txt, font(SEMI, 15.0), col);
            if resp.clicked() && can {
                self.command(c, None);
            }
            // A right-click on ← lists the places you were.
            if i == 0 && resp.secondary_clicked() && can {
                self.nav.mouse();
                self.places_menu = true;
            }
        }
        // The address: names, or the address itself after Ctrl+L.
        let a = l.menu.address.shrink2(vec2(0.0, 4.0));
        self.spot(&p, Area::Address, Spot::Address, a, false);
        p.rect_filled(a, 4.0, theme::over(t.field, t.page));
        p.rect_stroke(a, 4.0, Stroke::new(1.0, theme::over(t.field_edge, t.page)), StrokeKind::Inside);
        if self.nav.address_text {
            let te =
                egui::TextEdit::singleline(&mut self.address_edit).frame(egui::Frame::NONE).font(font("body", 14.0));
            let resp = ui.put(a.shrink2(vec2(8.0, 2.0)), te);
            resp.request_focus();
        } else {
            let mut x = a.left() + 10.0;
            let crumbs = self.crumbs();
            let n = crumbs.len();
            let mut clip = p.clone();
            clip.set_clip_rect(a.shrink(2.0));
            for (i, c) in crumbs.iter().enumerate() {
                let (f, col) =
                    if i + 1 == n { (font(SEMI, 15.0), rgb(t.ink)) } else { (font("body", 15.0), rgb(t.dim)) };
                let r = clip.text(pos2(x, a.center().y), Align2::LEFT_CENTER, c, f, col);
                x = r.right();
                if i + 1 < n {
                    let r = clip.text(
                        pos2(x + 6.0, a.center().y),
                        Align2::LEFT_CENTER,
                        CRUMB.trim(),
                        font("body", 15.0),
                        rgb(t.dim),
                    );
                    x = r.right() + 6.0;
                }
            }
            // The Ctrl+L hint only where the names leave room for it (a long address would run into it).
            let hint_w = p
                .layout_no_wrap(bindings::label("edit_address"), font(SEMI, 11.0), rgb(t.dim))
                .size()
                .x;
            if a.width() > 240.0 && x + 12.0 + hint_w <= a.right() - 10.0 {
                p.text(
                    pos2(a.right() - 10.0, a.center().y),
                    Align2::RIGHT_CENTER,
                    &bindings::label("edit_address"),
                    font(SEMI, 11.0),
                    rgb(t.dim),
                );
            }
            if super::draw::named(ui.interact(a, egui::Id::unique("address"), egui::Sense::click()), words::ADDRESS).clicked() {
                self.command(Command::EditAddress, None);
            }
        }
        // Find.
        let f = l.menu.find.shrink2(vec2(0.0, 4.0));
        self.spot(&p, Area::Address, Spot::Find, f, false);
        p.rect_filled(f, 4.0, theme::over(t.field, t.page));
        p.rect_stroke(f, 4.0, Stroke::new(1.0, theme::over(t.field_edge, t.page)), StrokeKind::Inside);
        let cap_w = draw::glyph_width(&p, ob_look::legends::Glyph::Key(bindings::intern_label("find")));
        let show_cap = f.width() > cap_w + 70.0;
        if show_cap {
            draw::key_cap_right(&p, bindings::intern_label("find"), f.right() - 4.0, f.center().y);
        }
        let text_r = Rect::from_min_max(
            f.min + vec2(8.0, 2.0),
            pos2(f.right() - if show_cap { cap_w + 8.0 } else { 6.0 }, f.bottom() - 2.0),
        );
        if self.nav.find_open {
            let te =
                egui::TextEdit::singleline(&mut self.find_text).frame(egui::Frame::NONE).hint_text(words::FIND_HINT);
            ui.put(text_r, te).request_focus();
        } else {
            let mut clip = p.clone();
            clip.set_clip_rect(text_r);
            clip.text(
                pos2(text_r.left(), f.center().y),
                Align2::LEFT_CENTER,
                words::t(words::FIND_HINT),
                font("body", 15.0),
                rgb(t.placeholder),
            );
            if super::draw::named(ui.interact(f, egui::Id::unique("find"), egui::Sense::click()), words::FIND).clicked() {
                self.command(Command::Find, None);
            }
        }
        // The open mod's name with its lamp.
        let m = l.menu.mod_name;
        if let Some(md) = self.open_mod() {
            let mark = match md.saved {
                Saved::Error(_) => Mark::Error,
                Saved::Behind => Mark::Warn,
                Saved::Saving => Mark::Info,
                Saved::Saved => Mark::Ok,
            };
            draw::lamp(&p, pos2(m.left() + 8.0, m.center().y), 9.0, mark, 0.0);
            p.text(pos2(m.left() + 20.0, m.center().y), Align2::LEFT_CENTER, &md.name, font(SEMI, 15.0), rgb(t.ink));
        }
    }

    /// How long the message under the address bar stays (seconds): time to read it, never minutes.
    fn verdict_stays(text: &str) -> f64 {
        (5.0 + text.chars().count() as f64 / 15.0).min(15.0)
    }

    /// A key, a button or a click came: the message under the address bar has been seen and goes; what was pressed
    /// does its own thing. (One that only just came up stays: the key was not an answer to it.)
    fn verdict_seen(&mut self) {
        let Some((text, since, _)) = &self.verdict_shown else { return };
        if self.verdict.as_ref() == Some(text) && (self.fixed_clock || self.ctx.input(|i| i.time) - since > 0.7) {
            self.verdict = None;
        }
    }

    /// The keys and clicks of this frame that end the message (Esc is its own key and only closes it).
    fn verdict_events(&mut self, raw: &egui::RawInput) {
        let Some((_, _, r)) = &self.verdict_shown else { return };
        let seen = raw.events.iter().any(|e| match e {
            egui::Event::Key { key, pressed: true, repeat: false, .. } => *key != egui::Key::Escape,
            egui::Event::PointerButton { pressed: true, pos, .. } => !r.contains(*pos),
            _ => false,
        });
        if seen {
            self.verdict_seen();
        }
    }

    /// Why an address was not followed, what was undone, what an action came to: a message under the address bar
    /// (the launcher's message box: its left edge in the mark's colour). It goes by itself after some seconds, with
    /// the next key or click, or with Esc or B.
    fn verdict_box(&mut self, ui: &mut egui::Ui, l: &Layout, text: &str) {
        let now = ui.input(|i| i.time);
        let since = self.verdict_shown.as_ref().filter(|v| v.0 == text).map_or(now, |v| v.1);
        let left = Self::verdict_stays(text) - (now - since);
        if left <= 0.0 && !self.fixed_clock {
            self.verdict = None;
            self.verdict_shown = None;
            return;
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left.clamp(0.05, 15.0)));
        let t = tokens();
        let p = ui.painter().clone();
        let a = l.menu.address;
        let (mark, edge) = match self.verdict_ok.as_deref() == Some(text) {
            true => (Mark::Ok, t.lime),
            false => (Mark::Warn, t.warn),
        };
        let galley = p.layout(text.to_string(), font("body", 15.0), rgb(t.ink), a.width().max(320.0) - 40.0);
        let r =
            Rect::from_min_size(pos2(a.left(), a.bottom() + 4.0), vec2(a.width().max(320.0), galley.size().y + 20.0));
        p.rect_filled(r, 6.0, rgb(t.dialog));
        p.rect_filled(
            Rect::from_min_size(r.min, vec2(4.0, r.height())),
            CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 },
            rgb(edge),
        );
        draw::lamp(&p, pos2(r.left() + 18.0, r.top() + 10.0 + 9.0), 10.0, mark, 0.0);
        p.galley(pos2(r.left() + 32.0, r.top() + 10.0), galley, rgb(t.ink));
        self.verdict_shown = Some((text.to_string(), since, r));
        let word = if mark == Mark::Ok { words::MARK_OK } else { words::MARK_WARN };
        if super::draw::named(ui.interact(r, egui::Id::unique("verdict"), egui::Sense::click()), words::t(word)).clicked() {
            self.verdict = None;
        }
    }

    fn mod_menu(&mut self, ui: &mut egui::Ui) {
        let mut pick = None;
        for (i, m) in self.mods.iter().enumerate() {
            if ui.add(egui::Button::selectable(Some(i) == self.open, &m.name)).clicked() {
                pick = Some(i);
            }
        }
        if self.mods.is_empty() {
            ui.label(RichText::new(words::t(words::NO_MODS_YET)).color(rgb(tokens().dim)));
        }
        if let Some(i) = pick {
            self.switch_mod(i);
        }
    }

    fn reset_layout(&mut self) {
        self.memories.set(self.nav.workspace, Memory::default());
        if let Some(m) = self.open_mod()
            && let Err(e) = self.memories.save(&m.dir)
        {
            log::warn!("studio: {e:#}");
        }
    }

    // --- rail -----------------------------------------------------------------------------------------------

    fn rail(&mut self, ui: &mut egui::Ui, l: &Layout) {
        let t = tokens();
        let p = ui.painter().clone();
        let r = l.rail;
        p.rect_filled(r, 0.0, draw::page_fill());
        p.line_segment(
            [r.right_top() + vec2(-1.0, 6.0), r.right_bottom() + vec2(-1.0, 0.0)],
            Stroke::new(2.0, rgb(t.rail)),
        );
        let names = l.rail_names;
        let (slots, heads) = layout::rail_slots(r, names);
        for (word, at) in heads {
            p.text(at, Align2::CENTER_CENTER, word, font("body", 11.0), rgb(t.dim));
        }
        for (w, slot) in slots {
            let current = Some(w) == self.nav.workspace.rail_lit();
            let resp = super::draw::named(ui.interact(slot, egui::Id::unique(("rail", w.name())), egui::Sense::click()), w.name());
            let focused = self.spot(&p, Area::Rail, Spot::Rail(w), slot, !current);
            if current {
                p.rect_filled(slot, 6.0, theme::over(t.slab, t.page));
                // The launcher's page mark: a ringed dot on the rail line.
                let c = pos2(r.right() - 1.0, slot.center().y - if names { 18.0 } else { 0.0 });
                p.circle_filled(c, 7.0, draw::page_fill());
                p.circle_stroke(c, 6.0, Stroke::new(1.5, rgb(t.dot)));
                p.circle_filled(c, 3.0, rgb(t.dot));
            } else if resp.hovered() && !focused {
                p.rect_filled(slot, 6.0, theme::over(t.hover, t.page));
            }
            let col = if current { rgb(t.lime) } else { rgb(t.ink) };
            // A slot under its full 74 points (twelve entries on a short rail) keeps the three lines in the same
            // proportions: the icon, the name and the key.
            let (ys, sizes) = layout::rail_lines(slot.height());
            let icon_c = if names { pos2(slot.center().x, slot.top() + ys[0]) } else { slot.center() };
            draw::rail_icon(&p, w, icon_c, col);
            if names {
                p.text(
                    pos2(slot.center().x, slot.top() + ys[1]),
                    Align2::CENTER_CENTER,
                    w.name(),
                    draw::label_font(sizes[0]),
                    col,
                );
                p.text(
                    pos2(slot.center().x, slot.top() + ys[2]),
                    Align2::CENTER_CENTER,
                    bindings::workspace_label(w),
                    font("body", sizes[1]),
                    rgb(t.dim),
                );
            } else {
                resp.clone().on_hover_text(format!("{} · {}", w.name(), bindings::workspace_label(w)));
            }
            if resp.clicked() {
                self.nav.mouse();
                self.workspace(w);
            }
        }
    }

    // --- pages ----------------------------------------------------------------------------------------------

    fn page(&mut self, ui: &mut egui::Ui, l: &Layout) {
        let t = tokens();
        let p = ui.painter().clone();
        let slab = l.view;
        p.rect_filled(slab, 10.0, theme::over(t.slab, t.page));
        p.rect_stroke(slab, 10.0, Stroke::new(1.0, theme::over(t.slab_edge, t.slab.over(t.page))), StrokeKind::Inside);
        let inner = slab.shrink2(vec2(36.0, 28.0));
        match self.nav.workspace {
            Workspace::Home => self.home(ui, inner),
            Workspace::Changes => {
                let inner = slab.shrink2(vec2(20.0, 14.0));
                let focused = self.nav.area == Area::View && self.nav.legend();
                // The game's textures for the Looks rows' thumbnails: from the region World has loaded.
                if let Some(s) = self.editor.as_ref().and_then(|h| h.app.state.as_ref()) {
                    self.changes.feed_originals(ui.ctx(), &s.session.world);
                    self.changes.feed_visibility(&s.session.world.visibility);
                }
                let (ask, _) = self.changes.draw(ui, inner, focused, self.time());
                match ask {
                    Some(Ask::TakeTheirs(g, v)) => {
                        let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
                        self.changes.take_theirs(g, v, session);
                    }
                    Some(Ask::KeepYours(g, v)) => self.changes.keep_yours(g, v),
                    Some(Ask::Go(a)) if a == "back" => self.command(Command::LastPlace, None),
                    Some(Ask::Go(a)) => match Address::parse(&a) {
                        Ok(a) => self.verdict = self.show_change(&a).err(),
                        Err(e) => self.verdict = Some(e.to_string()),
                    },
                    Some(Ask::Moved) => {
                        let here = self.address();
                        self.places.go(here);
                    }
                    None => {}
                }
            }
            Workspace::Data => {
                let inner = slab.shrink2(vec2(20.0, 14.0));
                let focused = self.nav.area == Area::View && self.nav.legend();
                self.data.pad_hint = self.nav.input != InputKind::Keyboard && self.nav.input != InputKind::Mouse;
                let (ask, _) = self.data.draw(ui, inner, focused);
                // What is typed is kept first; a refused value holds its table.
                if self.data.kind_pick.is_some() && self.data.editing.is_some() {
                    let kept = self.data.activate();
                    self.data_ask(kept);
                }
                if let Some(k) = self.data.kind_pick.take().filter(|_| self.data.editing.is_none()) {
                    let rows = self.data_rows(k);
                    self.data.set_kind(k, &rows);
                    self.data_reload();
                }
                if self.data.kind == ob_studio::records::CAR
                    && let Some(car) = self.data.dyno_open.take()
                {
                    self.data.dyno.open(&car);
                }
                self.data_ask(ask);
                for a in std::mem::take(&mut self.data.queued) {
                    self.data_ask(Some(a));
                }
            }
            Workspace::Browser => {
                let inner = slab.shrink2(vec2(20.0, 14.0));
                let focused = self.nav.area == Area::View && self.nav.legend();
                self.browser_draw(ui, inner, focused, false);
            }
            Workspace::Bench => {
                let inner = slab.shrink2(vec2(20.0, 14.0));
                let focused = self.nav.area == Area::View && self.nav.legend();
                let text = self.bench_text();
                let added = self.doc_text(ob_studio::cars::FILE);
                let originals = self.records_of(ob_studio::records::CAR);
                let env = self.bench_env();
                let src = bench::Source { originals, text: text.as_deref(), added: added.as_deref(), has_mod: self.open_mod().is_some(), env };
                if let Some(a) = self.bench.draw(ui, inner, focused, src) {
                    self.bench_ask(a);
                }
                if let Some(what) = self.bench.take_start() {
                    let map = self.bench_run_copy();
                    let ctx = self.ctx.clone();
                    self.bench.begin(what, &ctx, map);
                }
            }
            Workspace::Hud => {
                let inner = slab.shrink2(vec2(20.0, 14.0));
                let focused = self.nav.area == Area::View && self.nav.legend();
                let text = self.hud_text();
                let game = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone();
                let mod_dir = self.open_mod().map(|m| m.dir.clone());
                let src = mod_dir.as_deref().map(|d| hud::Source { game: game.as_deref(), dir: Some(d), text: text.as_deref() });
                if let Some(a) = self.hud.draw(ui, inner, focused, src) {
                    self.hud_act(a);
                }
            }
            Workspace::Looks => {
                let inner = slab.shrink2(vec2(20.0, 14.0));
                let focused = self.nav.area == Area::View && self.nav.legend();
                let typing = self.on_looks_rows();
                let has_mod_open = self.open_mod().is_some();
                let cars = if has_mod_open { self.cars_for_looks() } else { None };
                let a = {
                    let Studio { editor, looks, .. } = self;
                    match editor.as_ref().and_then(|h| h.app.state.as_ref()) {
                        Some(s) if has_mod_open => {
                            let dir = s.maps.join(&s.session.folder);
                            let edir = s.session.history.as_ref().map(|h| h.editor_dir().to_path_buf());
                            let text = s.session.history.as_ref().and_then(|h| h.doc(ob_studio::looks::FILE)).map(str::to_string);
                            let edir = edir.unwrap_or_else(|| dir.join(".editor"));
                            let src = looks::Source {
                                region: &s.session.region,
                                world: &s.session.world,
                                cars: cars.as_deref(),
                                mod_props: s.session.map.props.len(),
                                dir: &dir,
                                edir: &edir,
                                looks_text: text.as_deref(),
                            };
                            looks.draw(ui, inner, focused, typing, Some(src))
                        }
                        _ => looks.draw(ui, inner, focused, typing, None),
                    }
                };
                if let Some(a) = a {
                    self.looks_act(a);
                }
            }
            Workspace::Mod => {
                let focused = self.nav.area == Area::View && self.nav.legend();
                if let Some(a) = self.mod_page.draw(ui, inner, focused, self.time()) {
                    self.mod_act(a);
                }
            }
            Workspace::Agents => {
                let focused = self.nav.area == Area::View && self.nav.legend();
                if let Some(a) = self.agents.draw(ui, inner, focused, self.time()) {
                    self.agents_act(a);
                }
                if std::mem::take(&mut self.agents.changed)
                    && let Some(f) = self.open_mod().map(|m| m.folder.clone())
                {
                    self.refresh_mod(&f);
                }
            }
            Workspace::Career => {
                let inner = slab.shrink2(vec2(20.0, 14.0));
                let focused = self.nav.area == Area::View && self.nav.legend();
                self.career_feed();
                let time = self.time();
                if let Some(a) = self.career.draw(ui, inner, focused, time) {
                    self.career_ask(a);
                }
            }
            Workspace::Live => {
                let focused = self.nav.area == Area::View && self.nav.legend();
                let time = self.time();
                self.live.draw(ui, inner, focused, time);
                if let Some(text) = self.live.copy.take() {
                    self.ctx.copy_text(text);
                }
                self.live_asks();
            }
            Workspace::Cars => {
                let focused = self.nav.area == Area::View && self.nav.legend();
                let time = self.time();
                self.cars_feed();
                self.cars.draw(ui, inner, focused, time);
                self.cars_asks();
            }
            w @ (Workspace::Conflicts | Workspace::Extensions | Workspace::Saves) => {
                let focused = self.nav.area == Area::View && self.nav.legend();
                let time = self.time();
                if w == Workspace::Saves {
                    self.builds_feed();
                }
                let page = match w {
                    Workspace::Conflicts => &mut self.conflicts,
                    Workspace::Saves => &mut self.saves,
                    _ => &mut self.extensions,
                };
                page.draw(ui, inner, focused, time);
                if std::mem::take(&mut page.changed)
                    && let Some(f) = self.open_mod().map(|m| m.folder.clone())
                {
                    self.refresh_mod(&f);
                }
                if w == Workspace::Saves {
                    self.builds_keep();
                }
            }
            Workspace::Automation => {
                let focused = self.nav.area == Area::View && self.nav.legend();
                if let Some(a) = self.automation.draw(ui, inner, focused, self.time()) {
                    self.automation_act(a);
                }
                if std::mem::take(&mut self.automation.changed)
                    && let Some(f) = self.open_mod().map(|m| m.folder.clone())
                {
                    self.refresh_mod(&f);
                }
            }
            _ => {
                let focused = self.nav.area == Area::View && self.nav.legend();
                if let Some(a) = self.settings.draw(ui, inner, focused) {
                    self.settings_act(a);
                }
            }
        }
    }

    /// The Browser, drawn into `inner`: the Browser workspace's page and the Browser tab of the right dock draw the
    /// same page (`compact`: in the dock, without its title line). What it asks for is taken at once.
    pub(super) fn browser_draw(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool, compact: bool) {
        let here = if compact { self.browser_dock_in } else { self.nav.area == Area::View };
        let typing = here
            && self.nav.level != Level::Menu
            && !self.nav.find_open
            && !self.nav.address_text
            && !self.dialog_up();
        let has_mod = self.open_mod().is_some();
        let a = {
            let game = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone();
            let Studio { editor, browser, .. } = self;
            browser.compact = compact;
            browser.mod_dir = self.open.map(|i| self.mods[i].dir.clone());
            // The animation playing in World, as the editor has it (Esc there stops it).
            browser.playing = editor.as_ref().and_then(|h| h.app.state.as_ref()).and_then(crate::editor::anim_play::which);
            let a = match editor.as_ref().and_then(|h| h.app.state.as_ref().map(|s| (h, s))) {
                Some((h, s)) if has_mod => {
                    let mut guard = h.app.panels.browser.borrow_mut();
                    let src = browser::Source {
                        region: &s.session.region,
                        world: &s.session.world,
                        mod_props: s.session.map.props.len(),
                        thumbs: Some(&mut guard.thumbs),
                        game: game.as_deref(),
                    };
                    browser.draw(ui, inner, focused, typing, Some(src))
                }
                _ => browser.draw(ui, inner, focused, typing, None),
            };
            browser.compact = false;
            a
        };
        if let Some(a) = a {
            self.browser_act(a);
        }
    }

    /// A choice on the Settings page: put in force, applied to the window and kept in the settings file.
    pub fn settings_act(&mut self, a: settings::Act) {
        use super::access::{self, UiSize};
        use crate::editor::weak::{self, Pref};
        let settings::Act(row, k) = a;
        match row {
            settings::Row::WorldView => weak::set_pref(Pref::ALL[k.min(Pref::ALL.len() - 1)]),
            settings::Row::UiSize => access::set_ui_size(UiSize::ALL[k.min(UiSize::ALL.len() - 1)]),
            settings::Row::HighContrast => access::set_high_contrast(k == 1),
            settings::Row::ReducedMotion => access::set_reduced_motion(k == 1),
            settings::Row::PerfOverlay => {
                access::set_perf_overlay(k == 1);
                self.perf.clear();
            }
            settings::Row::Keys => {
                self.settings.in_keys = true;
                self.settings.keys.row = 1;
                self.settings.keys.cell = 0;
                return;
            }
        }
        access::apply(&self.ctx);
        access::save();
    }

    fn home(&mut self, ui: &mut egui::Ui, inner: Rect) {
        let t = tokens();
        let p = ui.painter().clone();
        let title = self.open_mod().map_or(words::t(words::STUDIO).to_string(), |m| m.name.clone());
        p.text(inner.left_top(), Align2::LEFT_TOP, &title, font(TITLE, 36.0), rgb(t.lime));
        let top = inner.top() + 64.0;
        let wide = inner.width() >= 760.0;
        let left_w = if wide { inner.width() * 0.58 } else { inner.width() };
        let left = Rect::from_min_size(pos2(inner.left(), top), vec2(left_w, inner.bottom() - top));
        let right = Rect::from_min_max(pos2(inner.left() + left_w + 28.0, top), inner.max);

        // The verdict card (the launcher's Game check): lamp, title, its words, the actions; as high as its words.
        // While the tutorial runs, it is the tutorial's card.
        let guide = self.guide.clone();
        let damage = self.open_mod().and_then(|m| match &m.saved {
            Saved::Error(why) => Some((why.clone(), m.repairable)),
            _ => None,
        });
        let (head, line, go) = match self.open_mod() {
            None => (words::t(words::NO_MOD_TITLE).to_string(), words::t(words::NO_MOD_LINE).to_string(), None),
            Some(_) if damage.is_some() => {
                let (why, repairable) = damage.clone().unwrap_or_default();
                if repairable {
                    (words::t(words::REPAIR_TITLE).to_string(), format!("{why}. {}", words::t(words::REPAIR_LINE)), None)
                } else {
                    (words::t(words::CANNOT_READ_TITLE).to_string(), format!("{why}. {}", words::t(words::CANNOT_READ_LINE)), None)
                }
            }
            Some(m) if m.read_only_by.is_some() => (
                words::t(words::READ_ONLY_TITLE).to_string(),
                format!(
                    "{} has it open. You can look; changes wait until it closes the mod.",
                    m.read_only_by.clone().unwrap_or_default()
                ),
                Some(Workspace::World),
            ),
            Some(m) if m.changes() == 0 => {
                (words::t(words::READY_TITLE).to_string(), words::t(words::READY_LINE).to_string(), Some(Workspace::World))
            }
            Some(m) => (
                home::plural(m.changes(), "change", "changes"),
                words::t(words::CHANGED_LINE).to_string(),
                Some(Workspace::World),
            ),
        };
        let kicker = guide.as_ref().map(Guide::kicker);
        let c = match &guide {
            Some(g) => Card {
                step: g.number(),
                kicker: kicker.as_deref(),
                head: g.title(),
                line: g.line(),
                main: g.step.act().1,
                second: guide::second_word(g),
                warn: false,
            },
            None => Card {
                step: None,
                kicker: None,
                head: &head,
                line: &line,
                main: match (&damage, go.is_some()) {
                    (Some((_, true)), _) => words::t(words::REPAIR),
                    (Some(_), _) => words::t(words::SHOW_ITS_FOLDER),
                    (_, true) => words::t(words::GO_TO_WORLD),
                    _ => words::t(words::OPEN_A_MOD),
                },
                second: match (&damage, go.is_some()) {
                    (Some(_), _) => words::t(words::OPEN_A_MOD),
                    (_, true) => words::t(words::MAKE_A_RACE),
                    _ => words::t(words::NEW_MOD),
                },
                warn: damage.is_some(),
            },
        };
        // Home's controls (keyboard and pad focus): the ring on the focused one while a key or a pad is used.
        let targets = self.home_targets();
        let ring = self.nav.legend() && self.nav.area == Area::View && !self.dialog_up();
        let focus = targets.get(self.home_focus).copied();
        let mut target = 0usize;
        let mut acted = None;
        let take = |r: Rect, clicked: bool, target: &mut usize, acted: &mut Option<HomeAct>| {
            let i = *target;
            *target += 1;
            if ring && i == self.home_focus && focus.is_some() {
                focus::ring(&p, r.expand(5.0));
            }
            if clicked {
                *acted = targets.get(i).copied();
            }
        };
        let (card, a, b) = draw::card(ui, &p, left.min, left.width(), &c, theme::over(t.panel, t.slab.over(t.page)));
        take(a.rect, a.clicked(), &mut target, &mut acted);
        take(b.rect, b.clicked(), &mut target, &mut acted);

        // The summary rows, then the busy line (the launcher's Game check): what runs now.
        let mut rows: Vec<SummaryRow> = match self.open_mod() {
            Some(m) => vec![
                SummaryRow::new(if m.unreadable().is_some() { Mark::Info } else { Mark::Ok }, words::t(words::CHANGES), m.changes_text()),
                SummaryRow::new(
                    if m.in_game { Mark::Ok } else { Mark::Info },
                    words::t(words::IN_YOUR_GAME),
                    if m.in_game { words::t(words::IN_GAME_ON_SHORT) } else { words::t(words::OFF_IN_GAME) },
                ),
                match &m.saved {
                    Saved::Saved => SummaryRow::new(Mark::Ok, words::t(words::ROW_SAVED), words::t(words::AUTOMATICALLY)),
                    Saved::Behind => SummaryRow::new(Mark::Warn, words::t(words::ROW_SAVED), words::t(words::SAVING_BEHIND)),
                    Saved::Saving => SummaryRow::new(Mark::Info, words::t(words::ROW_SAVED), words::t(words::SAVING)),
                    Saved::Error(e) => SummaryRow::new(Mark::Error, words::t(words::ROW_SAVED), e.clone()),
                },
                SummaryRow::new(
                    if m.read_only_by.is_some() {
                        Mark::Warn
                    } else if m.unreadable().is_some() {
                        Mark::Info
                    } else {
                        Mark::Ok
                    },
                    words::t(words::ROW_OPEN_FOR),
                    match &m.read_only_by {
                        None if m.unreadable().is_some() => words::t(words::OPEN_WHEN_IT_READS).into(),
                        Some(o) => words::looking_only_row(o),
                        None => words::t(words::ONLY_THIS_WINDOW).into(),
                    },
                ),
            ],
            None => vec![SummaryRow::new(Mark::Info, words::t(words::ROW_YOUR_MODS), home::plural(self.mods.len(), "mod", "mods"))],
        };
        if let Some((mark, lines)) = &self.repair_report {
            let label = if *mark == Mark::Ok { words::t(words::REPAIRED_TITLE) } else { words::t(words::NOT_REPAIRED) };
            for (i, l) in lines.iter().take(4).enumerate() {
                rows.push(SummaryRow::new(*mark, if i == 0 { label } else { "" }, l.clone()));
            }
        }
        if let Some(job) = self.jobs().first() {
            rows.push(SummaryRow::busy(words::t(words::JOBS), job.line()));
        }
        let label_w = (left.width() * 0.35).min(200.0);
        let mut y = draw::summary_rows(&p, left, card.bottom() + 10.0, &rows, label_w, self.time());

        // What each place does: a row per place, as many as fit (left column). Every place is listed (the rail's and
        // Changes and Data); when the tall rows do not all fit they take one line each.
        y += 24.0;
        let mut places = 0;
        let tall = y + 22.0 + 42.0 * PLACES.len() as f32 <= inner.bottom();
        let step = if tall { 42.0 } else { 23.0 };
        if y + 22.0 + step <= inner.bottom() {
            p.text(pos2(left.left(), y), Align2::LEFT_TOP, words::t(words::PLACES), font("body", 12.0), rgb(t.dim));
            y += 22.0;
            for w in PLACES {
                if y + step > inner.bottom() {
                    break;
                }
                places += 1;
                let row = Rect::from_min_size(pos2(left.left(), y), vec2(left.width(), step - 2.0));
                let resp = super::draw::named(ui.interact(row, egui::Id::unique(("home.place", w.name())), egui::Sense::click()), w.name());
                if resp.hovered() {
                    p.rect_filled(row, 6.0, theme::over(t.hover, t.slab.over(t.page)));
                }
                let (name_y, what_y) = if tall { (12.0, 30.0) } else { (row.height() / 2.0, row.height() / 2.0) };
                draw::rail_icon(&p, w, pos2(row.left() + 16.0, row.center().y), rgb(t.lime));
                p.text(
                    pos2(row.left() + 40.0, row.top() + name_y),
                    Align2::LEFT_CENTER,
                    w.name(),
                    draw::label_font(16.0),
                    rgb(t.ink),
                );
                let key = bindings::workspace_label(w);
                p.text(
                    pos2(row.right() - 8.0, row.top() + name_y),
                    Align2::RIGHT_CENTER,
                    &key,
                    font("body", 12.0),
                    rgb(t.dim),
                );
                let mut clip = p.clone();
                clip.set_clip_rect(row);
                let (what_x, what_w) =
                    if tall { (40.0, row.width() - 48.0) } else { (130.0, row.width() - 130.0 - 76.0) };
                let what = draw::elide(&p, w.what(), font("body", 13.0), what_w, false);
                clip.text(
                    pos2(row.left() + what_x, row.top() + what_y),
                    Align2::LEFT_CENTER,
                    what,
                    font("body", 13.0),
                    rgb(t.dim),
                );
                take(row, resp.clicked(), &mut target, &mut acted);
                y += step;
            }
        }
        self.home_places = places;

        // Your mods and something new.
        let (col, mut y) = if wide { (right, right.top() + 6.0) } else { (left, y + 24.0) };
        if guide.is_none() {
            p.text(pos2(col.left(), y), Align2::LEFT_TOP, words::t(words::START_HERE), font("body", 12.0), rgb(t.dim));
            y += 22.0;
            for (n, tut) in guide::Tutorial::ALL.into_iter().enumerate() {
                let row = Rect::from_min_size(pos2(col.left(), y), vec2(col.width(), 56.0));
                let resp = super::draw::named(ui.interact(row, egui::Id::unique(("home.tutorial", n)), egui::Sense::click()), tut.row().0);
                p.rect_filled(
                    row,
                    6.0,
                    theme::over(if resp.hovered() { t.hover } else { t.panel }, t.slab.over(t.page)),
                );
                let c = pos2(row.left() + 20.0, row.center().y);
                p.circle_filled(c, 10.0, rgb(t.lime));
                p.text(c, Align2::CENTER_CENTER, (n + 1).to_string(), font(SEMI, 13.0), rgb(t.on_play));
                let (head, line) = tut.row();
                p.text(
                    pos2(row.left() + 40.0, row.top() + 19.0),
                    Align2::LEFT_CENTER,
                    head,
                    draw::label_font(18.0),
                    rgb(t.ink),
                );
                let mut clip = p.clone();
                clip.set_clip_rect(row);
                let line = draw::elide(&p, line, font("body", 13.0), row.width() - 48.0, false);
                clip.text(
                    pos2(row.left() + 40.0, row.top() + 40.0),
                    Align2::LEFT_CENTER,
                    line,
                    font("body", 13.0),
                    rgb(t.dim),
                );
                take(row, resp.clicked(), &mut target, &mut acted);
                y += 60.0;
            }
            y += 14.0;
        }
        p.text(pos2(col.left(), y), Align2::LEFT_TOP, words::t(words::FIND_MODS), font("body", 12.0), rgb(t.dim));
        let heading_y = y;
        y += 22.0;
        let mut rows_drawn = 0;
        // Room for the new rows under your mods, one mod row still left: all four as tall as your mods' rows, else
        // all four a line lower (a short window), else as many as fit (Empty map mod always).
        let mods_h = if self.mods.is_empty() { 30.0 } else { 60.0 };
        let room = inner.bottom() - y - mods_h - 36.0 - 22.0;
        let n = NEW_ROWS.len();
        let step = if room >= 60.0 * n as f32 { 60.0 } else { 46.0 };
        let new_rows = ((room / step).floor() as usize).clamp(1, n);
        let new_h = 36.0 + step * new_rows as f32 + 22.0 * (new_rows == n) as u8 as f32;
        // As many rows as the slab has room for, and a "N more…" row for the rest when there are any (the full list
        // is Find's, on your mods).
        let room_rows = |extra: f32| (((inner.bottom() - new_h - y - extra) + 4.0) / 60.0).floor().max(0.0) as usize;
        let total = self.mods.len();
        let fit = total.min(6).min(room_rows(0.0));
        // Not all fit: the rows leave room for the "more" row under them, or, in a window with room for one row
        // only, the link sits at the end of the heading and the rows stay.
        let (shown, more_row) = match (fit < total, room_rows(MORE_H).min(fit)) {
            (false, _) => (fit, false),
            (true, 0) => (fit, false),
            (true, k) => (k, true),
        };
        let more = total - shown;
        for (i, m) in self.home_order().into_iter().map(|i| (i, &self.mods[i])).take(shown) {
            rows_drawn += 1;
            let row = Rect::from_min_size(pos2(col.left(), y), vec2(col.width(), 56.0));
            let open = Some(i) == self.open;
            if open {
                p.rect_filled(row, 6.0, theme::over(t.panel, t.slab.over(t.page)));
                p.rect_stroke(
                    row,
                    6.0,
                    Stroke::new(1.0, theme::over(t.tag_edge, t.slab.over(t.page))),
                    StrokeKind::Inside,
                );
            }
            let src = if open { Source::Yours } else { Source::AnotherMod };
            draw::source_mark(&p, pos2(row.left() + 20.0, row.center().y), 10.0, src);
            p.text(
                pos2(row.left() + 40.0, row.top() + 19.0),
                Align2::LEFT_CENTER,
                &m.name,
                draw::label_font(18.0),
                rgb(t.ink),
            );
            let sub = if open { format!("open · {}", m.line()) } else { m.line() };
            let sub = draw::elide(&p, &sub, font("body", 13.0), row.width() - 48.0, false);
            p.text(pos2(row.left() + 40.0, row.top() + 40.0), Align2::LEFT_CENTER, sub, font("body", 13.0), rgb(t.dim));
            let clicked = super::draw::named(ui.interact(row, egui::Id::unique(("mod", i)), egui::Sense::click()), m.name.clone()).clicked();
            take(row, clicked, &mut target, &mut acted);
            y += 60.0;
        }
        if more > 0 && !more_row {
            let text = format!("{more} {}", words::t(words::MORE).to_lowercase());
            let g = p.layout_no_wrap(text, draw::label_font(13.0), rgb(t.lime));
            let at = pos2(col.right() - g.size().x, heading_y - 2.0);
            let row = Rect::from_min_size(at, g.size()).expand2(vec2(4.0, 2.0));
            let resp = super::draw::named(ui.interact(row, egui::Id::unique("home.more"), egui::Sense::click()), words::MORE);
            p.galley(at, g, rgb(t.lime));
            take(row, resp.clicked(), &mut target, &mut acted);
        }
        if more > 0 && more_row {
            let row = Rect::from_min_size(pos2(col.left(), y), vec2(col.width(), MORE_H - 4.0));
            let resp = super::draw::named(ui.interact(row, egui::Id::unique("home.more"), egui::Sense::click()), words::MORE);
            if resp.hovered() {
                p.rect_filled(row, 6.0, theme::over(t.hover, t.slab.over(t.page)));
            }
            p.text(
                pos2(row.left() + 40.0, row.center().y),
                Align2::LEFT_CENTER,
                format!("{more} {}", words::t(words::MORE).to_lowercase()),
                draw::label_font(15.0),
                rgb(t.lime),
            );
            take(row, resp.clicked(), &mut target, &mut acted);
            y += MORE_H;
        }
        if self.mods.is_empty() {
            p.text(pos2(col.left(), y), Align2::LEFT_TOP, words::t(words::NONE_YET), font("body", 15.0), rgb(t.dim));
            y += 30.0;
        }
        y += 14.0;
        p.text(pos2(col.left(), y), Align2::LEFT_TOP, words::t(words::START_NEW), font("body", 12.0), rgb(t.dim));
        y += 22.0;
        // Empty map mod and the templates: rows as your mods are, which open the New mod dialog; the sample under
        // its own heading.
        for (k, tpl) in NEW_ROWS.into_iter().take(new_rows).enumerate() {
            if tpl == Template::Sample {
                y += 8.0;
                p.text(pos2(col.left(), y), Align2::LEFT_TOP, words::t(words::SAMPLE), font("body", 12.0), rgb(t.dim));
                y += 14.0;
            }
            let row = Rect::from_min_size(pos2(col.left(), y), vec2(col.width(), step - 4.0));
            let resp = super::draw::named(ui.interact(row, egui::Id::unique(("home.new", k)), egui::Sense::click()), new_mod::template_words(tpl).0);
            if resp.hovered() {
                p.rect_filled(row, 6.0, theme::over(t.hover, t.slab.over(t.page)));
            }
            let c = pos2(row.left() + 20.0, row.center().y);
            match tpl {
                Template::Empty => {
                    p.circle_stroke(c, 9.0, Stroke::new(1.5, rgb(t.lime)));
                    p.line_segment([c - vec2(4.5, 0.0), c + vec2(4.5, 0.0)], Stroke::new(1.5, rgb(t.lime)));
                    p.line_segment([c - vec2(0.0, 4.5), c + vec2(0.0, 4.5)], Stroke::new(1.5, rgb(t.lime)));
                }
                // A race's mark: the Races place's own icon.
                _ => draw::rail_icon(&p, Workspace::Races, c, rgb(t.lime)),
            }
            let (head, line) = new_mod::template_words(tpl);
            // A short window: the same row a line lower (the place rows' sizes).
            let (head_y, line_y, head_size, line_size) =
                if step < 60.0 { (13.0, 31.0, 16.0, 12.5) } else { (19.0, 40.0, 18.0, 13.0) };
            p.text(
                pos2(row.left() + 40.0, row.top() + head_y),
                Align2::LEFT_CENTER,
                head,
                draw::label_font(head_size),
                rgb(t.ink),
            );
            let mut clip = p.clone();
            clip.set_clip_rect(row);
            clip.text(
                pos2(row.left() + 40.0, row.top() + line_y),
                Align2::LEFT_CENTER,
                line,
                font("body", line_size),
                rgb(t.dim),
            );
            take(row, resp.clicked(), &mut target, &mut acted);
            y += step;
        }
        self.home_new = new_rows;
        let _ = target;
        self.home_rows = rows_drawn;
        self.home_more = more > 0;
        if self.home_focus >= self.home_targets().len() {
            self.home_focus = 0;
        }
        if let Some(a) = acted {
            self.nav.mouse();
            self.home_act(a);
        }
    }

    // --- tool workspaces ------------------------------------------------------------------------------------

    fn tool(&mut self, ui: &mut egui::Ui, l: &Layout) {
        let t = tokens();
        let p = ui.painter().clone();
        let base = t.slab.over(t.page);
        let editing = self.editing();
        if let Some(tb) = l.toolbar {
            p.rect_filled(tb, 0.0, draw::panel_fill());
            p.line_segment([tb.left_bottom(), tb.right_bottom()], Stroke::new(1.0, draw::rule()));
        }
        if let Some(tb) = l.toolbar.filter(|_| editing) {
            self.editor_toolbar(ui, tb);
        } else if let Some(tb) = l.toolbar {
            let pill_r = Rect::from_min_size(pos2(tb.right() - 160.0, tb.top() + 6.0), vec2(150.0, 28.0));
            self.spot(&p, Area::Toolbar, Spot::Test, pill_r.expand(3.0), false);
            if ui.put(pill_r, theme::main_action(&bindings::test_label())).clicked() {
                self.command(Command::Test, None);
            }
            p.text(
                pos2(tb.left() + 12.0, tb.center().y),
                Align2::LEFT_CENTER,
                words::t(if self.open_mod().is_some_and(|m| m.unreadable().is_some()) { words::HOME_HAS_ITS_REPAIR } else { words::TOOLS_COME }),
                draw::label_font(15.0),
                rgb(t.dim),
            );
        }
        // The view.
        if editing && self.popped(Pop::View) {
            p.rect_filled(l.view, 0.0, draw::page_fill());
            self.popped_note(ui, l.view, Pop::View);
        } else if editing {
            self.editor_view(ui, l);
        } else {
            p.rect_filled(l.view, 0.0, draw::page_fill());
            // A mod that does not read says so here too: the editor cannot open it.
            let (title, line) = match self.open_mod().and_then(|m| Some((m.name.clone(), m.unreadable()?))) {
                Some((name, _)) => (format!("{name} {}", words::does_not_read()), words::t(words::HOME_HAS_ITS_REPAIR)),
                None => (words::t(words::VIEW_3D).to_string(), words::t(words::VIEW_PLACEHOLDER)),
            };
            p.text(l.view.center() - vec2(0.0, 14.0), Align2::CENTER_CENTER, title, font(TITLE, 22.0), rgb(t.ink));
            p.text(
                l.view.center() + vec2(0.0, 14.0),
                Align2::CENTER_CENTER,
                line,
                font("body", 15.0),
                rgb(t.dim),
            );
        }
        // Left panel.
        if let Some(r) = l.left {
            p.rect_filled(r, 0.0, draw::panel_fill());
            p.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, draw::rule()));
            match l.left_dock {
                Dock::Open(_) => {
                    let runs = editing && self.nav.workspace == Workspace::Runs;
                    tabs(&p, r, &[if runs { words::t(words::RUNS) } else { words::t(words::MOD) }], 0, self.nav.area == Area::Left);
                    let body = r.shrink2(vec2(12.0, 0.0)).with_min_y(r.top() + 44.0);
                    if runs && self.popped(Pop::Runs) {
                        self.popped_note(ui, body, Pop::Runs);
                    } else if runs {
                        self.runs_left(ui, body);
                    } else if editing {
                        self.editor_tree(ui, body);
                    } else {
                        self.mod_tree(&p, body);
                    }
                }
                _ => strip(&p, r, if editing && self.nav.workspace == Workspace::Runs { words::t(words::RUNS) } else { words::t(words::MOD) }),
            }
            if l.left_dock == Dock::Folded
                && super::draw::named(ui.interact(r, egui::Id::unique("left-strip"), egui::Sense::click()), words::t(words::SHOW_PANEL)).clicked()
            {
                self.set_memory(|m| m.left_folded = Some(false));
            }
        }
        // Bottom dock.
        if let Some(r) = l.bottom {
            p.rect_filled(r, 0.0, draw::panel_fill());
            p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, draw::rule()));
            // Problems · Log · Jobs, then the map editor's own tabs (World, Races).
            let extra = self.editor_tabs();
            let mut names = vec![words::t(words::PROBLEMS), words::t(words::LOG), words::t(words::JOBS), words::t(words::AGENTS)];
            names.extend(extra.iter().map(|t| t.1));
            let shown_tab = if self.bottom_tab == BottomTab::Editor { self.editor_tab() } else { None };
            let sel = match self.bottom_tab {
                BottomTab::Problems => 0,
                BottomTab::Log => 1,
                BottomTab::Jobs => 2,
                BottomTab::Agents => 3,
                BottomTab::Editor => 4 + extra.iter().position(|t| Some(t.0) == shown_tab).unwrap_or(0),
            };
            let rects = tabs(&p, r, &names, sel, self.nav.area == Area::Bottom);
            if !editing {
                for (i, tr) in rects.iter().enumerate() {
                    self.spot(&p, Area::Bottom, Spot::BottomTab(i), *tr, false);
                }
            }
            if matches!(l.bottom_dock, Dock::Open(_)) {
                let body = r.with_min_y(r.top() + 42.0).shrink2(vec2(12.0, 0.0));
                use super::world::EditorBody;
                match self.bottom_tab {
                    BottomTab::Log if self.popped(Pop::Log) => self.popped_note(ui, body, Pop::Log),
                    BottomTab::Agents => self.agents_in_dock(ui, body.expand2(vec2(6.0, 0.0)), Area::Bottom),
                    BottomTab::Editor if editing => self.editor_bottom(ui, body, EditorBody::Tab),
                    BottomTab::Log if editing => self.editor_bottom(ui, body, EditorBody::Log),
                    BottomTab::Problems if editing => self.editor_bottom(ui, body, EditorBody::Problems),
                    tab => {
                        // The shell's own lists: what the checks found, the jobs that run.
                        let mut lines: Vec<(Mark, String)> = match tab {
                            BottomTab::Problems => self.problem_lines(),
                            BottomTab::Jobs => self.jobs().iter().map(|j| (Mark::Busy, j.line())).collect(),
                            _ => vec![],
                        };
                        if lines.is_empty() {
                            let line = match tab {
                                BottomTab::Problems => words::t(words::NO_PROBLEMS),
                                BottomTab::Jobs => words::t(words::NO_JOBS),
                                _ => words::t(words::NOTHING_LOGGED),
                            };
                            lines.push((Mark::Ok, line.to_string()));
                        }
                        let time = self.time();
                        let mut clip = p.clone();
                        clip.set_clip_rect(body);
                        for (i, (mark, line)) in lines.into_iter().enumerate() {
                            let row = Rect::from_min_size(
                                pos2(body.left() - 6.0, body.top() + 2.0 + i as f32 * 30.0),
                                vec2(body.width() + 12.0, 28.0),
                            );
                            if row.bottom() > body.bottom() {
                                break;
                            }
                            if !editing {
                                self.spot(&clip, Area::Bottom, Spot::BottomRow(i), row, true);
                            }
                            draw::lamp(&clip, pos2(row.left() + 14.0, row.center().y), 10.0, mark, time);
                            clip.text(
                                pos2(row.left() + 30.0, row.center().y),
                                Align2::LEFT_CENTER,
                                line,
                                font("body", 15.0),
                                rgb(t.ink),
                            );
                        }
                    }
                }
            }
            for (i, tr) in rects.into_iter().enumerate() {
                if super::draw::named(ui.interact(tr, egui::Id::unique(("btab", i)), egui::Sense::click()), names.get(i).copied().unwrap_or_default()).clicked() {
                    self.pick_bottom_tab(i);
                }
            }
        }
        self.right_area(ui, l);
        let _ = base;
        // The docks' inner edges: drag to size them (kept per workspace, as the folds are).
        let side_max = l.size.x * layout::SIDE_MAX_FRAC;
        if let (Some(r), Dock::Open(_)) = (l.left, l.left_dock) {
            let edge = Rect::from_min_max(pos2(r.right() - 3.0, r.top()), pos2(r.right() + 3.0, r.bottom()));
            self.resize(ui, "left", edge, egui::CursorIcon::ResizeHorizontal, |m, at| {
                m.left_w = Some((at.x - r.left()).clamp(layout::LEFT_MIN, side_max.max(layout::LEFT_MIN)));
            });
        }
        if let (Some(r), Dock::Open(_)) = (l.right, l.right_dock) {
            let edge = Rect::from_min_max(pos2(r.left() - 3.0, r.top()), pos2(r.left() + 3.0, r.bottom()));
            self.resize(ui, "right", edge, egui::CursorIcon::ResizeHorizontal, |m, at| {
                m.right_w = Some((r.right() - at.x).clamp(layout::RIGHT_MIN, side_max.max(layout::RIGHT_MIN)));
            });
        }
        if let (Some(r), Dock::Open(_)) = (l.bottom, l.bottom_dock) {
            let edge = Rect::from_min_max(pos2(r.left(), r.top() - 3.0), pos2(r.right(), r.top() + 3.0));
            self.resize(ui, "bottom", edge, egui::CursorIcon::ResizeVertical, |m, at| {
                m.bottom_h = Some((r.bottom() - at.y).clamp(layout::BOTTOM_DRAG_MIN, layout::BOTTOM_MAX));
            });
        }
    }

    /// A dock's edge to drag: while dragged, `set` sizes the dock in the workspace's memory from the pointer; the
    /// size is kept (written) when the drag ends.
    fn resize(
        &mut self,
        ui: &mut egui::Ui,
        id: &'static str,
        edge: Rect,
        cursor: egui::CursorIcon,
        set: impl Fn(&mut Memory, Pos2),
    ) {
        let resp = super::draw::named(ui.interact(edge, egui::Id::unique(("resize", id)), egui::Sense::drag()), words::t(words::RESIZE_PANEL));
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(cursor);
            let mid = edge.center();
            let line = if edge.width() < edge.height() {
                [pos2(mid.x, edge.top()), pos2(mid.x, edge.bottom())]
            } else {
                [pos2(edge.left(), mid.y), pos2(edge.right(), mid.y)]
            };
            ui.painter().line_segment(line, Stroke::new(2.0, rgb(tokens().lime)));
        }
        if resp.dragged()
            && let Some(at) = resp.interact_pointer_pos()
        {
            self.nav.mouse();
            let mut m = self.memories.get(self.nav.workspace);
            set(&mut m, at);
            self.memories.set(self.nav.workspace, m);
        }
        if resp.drag_stopped() {
            self.set_memory(|_| {});
        }
    }

    fn set_memory(&mut self, f: impl FnOnce(&mut Memory)) {
        let mut m = self.memories.get(self.nav.workspace);
        f(&mut m);
        self.memories.set(self.nav.workspace, m);
        if let Some(md) = self.open_mod()
            && let Err(e) = self.memories.save(&md.dir)
        {
            log::warn!("studio: {e:#}");
        }
    }

    fn mod_tree(&mut self, p: &egui::Painter, r: Rect) {
        let t = tokens();
        let Some(m) = self.open_mod() else {
            p.text(r.left_top() + vec2(0.0, 8.0), Align2::LEFT_TOP, words::t(words::NO_MOD_TITLE), font("body", 15.0), rgb(t.dim));
            return;
        };
        if m.unreadable().is_some() {
            p.text(r.left_top() + vec2(0.0, 8.0), Align2::LEFT_TOP, words::t(words::DOES_NOT_READ), font("body", 15.0), rgb(t.dim));
            return;
        }
        let rows = [
            (format!("Props · {}", m.moved + m.added + m.hidden), 0.0),
            (format!("Moved · {}", m.moved), 18.0),
            (format!("Added · {}", m.added), 18.0),
            (format!("Hidden · {}", m.hidden), 18.0),
            (format!("Races · {}", m.races), 0.0),
        ];
        let mut y = r.top() + 4.0;
        for (i, (text, indent)) in rows.into_iter().enumerate() {
            let row = Rect::from_min_size(pos2(r.left() - 6.0, y), vec2(r.width() + 12.0, 28.0));
            self.spot(p, Area::Left, Spot::Tree(i), row, true);
            p.text(
                pos2(r.left() + indent, row.center().y),
                Align2::LEFT_CENTER,
                text,
                draw::label_font(15.0),
                rgb(t.ink),
            );
            y += 30.0;
        }
    }

    /// The right dock, or its strip and drawer (a tool workspace's, and the Mod page's Browser).
    fn right_area(&mut self, ui: &mut egui::Ui, l: &Layout) {
        let t = tokens();
        let p = ui.painter().clone();
        if let Some(r) = l.right {
            p.rect_filled(r, 0.0, draw::panel_fill());
            p.line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0, draw::rule()));
            match l.right_dock {
                Dock::Open(_) => self.right_dock(ui, &p, r),
                _ => strip(&p, r, if self.nav.workspace == Workspace::Mod { words::t(words::BROWSER) } else { words::t(words::INSPECTOR) }),
            }
            if !matches!(l.right_dock, Dock::Open(_))
                && super::draw::named(ui.interact(r, egui::Id::unique("right-strip"), egui::Sense::click()), words::t(words::SHOW_PANEL)).clicked()
            {
                if matches!(l.right_dock, Dock::Drawer { .. }) {
                    self.nav.drawer_open = !self.nav.drawer_open;
                } else {
                    self.set_memory(|m| m.right_folded = Some(false));
                }
            }
        }
        if let Some(d) = l.drawer {
            p.rect_filled(d.translate(vec2(-6.0, 0.0)), 0.0, Color32::from_black_alpha(90));
            p.rect_filled(d, 0.0, rgb(t.dialog));
            p.line_segment([d.left_top(), d.left_bottom()], Stroke::new(1.0, theme::over(t.dialog_edge, t.dialog)));
            self.right_dock(ui, &p, d);
        }
    }

    fn right_dock(&mut self, ui: &mut egui::Ui, p: &egui::Painter, r: Rect) {
        let t = tokens();
        let page = self.nav.workspace.kind() == Kind::Page;
        let now = self.dock_tab();
        let (all, names): (Vec<RightTab>, Vec<&str>) = if page {
            (vec![RightTab::Browser], vec![words::t(words::BROWSER)])
        } else {
            (
                vec![RightTab::Inspector, RightTab::History, RightTab::Help, RightTab::Browser, RightTab::Agents],
                vec![
                    words::t(words::INSPECTOR),
                    words::t(words::HISTORY),
                    words::t(words::HELP),
                    words::t(words::BROWSER),
                    words::t(words::AGENTS),
                ],
            )
        };
        let sel = all.iter().position(|t| *t == now).unwrap_or(0);
        let rects = tabs_fit(p, r, &names, sel, self.nav.area == Area::Right && !self.browser_dock_in);
        for (tab, tr) in all.into_iter().zip(rects) {
            self.spot(p, Area::Right, Spot::RightTab(tab), tr, false);
            let i = tab as usize;
            if super::draw::named(ui.interact(tr, egui::Id::unique(("rtab", i)), egui::Sense::click()), words::t([words::INSPECTOR, words::HISTORY, words::HELP, words::BROWSER][i.min(3)])).clicked() && !page {
                self.right_tab = tab;
            }
        }
        let body = r.with_min_y(r.top() + 48.0).shrink2(vec2(14.0, 0.0));
        let mut clip = p.clone();
        clip.set_clip_rect(body);
        match now {
            RightTab::Browser if self.popped(Pop::Browser) => self.popped_note(ui, body, Pop::Browser),
            RightTab::Browser => {
                // The same page as the Browser workspace's, below the tabs; a click in it puts the keys there.
                let inner = body.expand2(vec2(6.0, 0.0)).with_min_y(body.top() + 4.0);
                let focused = self.in_browser_dock() && self.nav.legend();
                if ui.input(|i| i.pointer.primary_pressed())
                    && ui.input(|i| i.pointer.interact_pos()).is_some_and(|at| inner.contains(at))
                {
                    self.nav.mouse();
                    self.nav.area = Area::Right;
                    self.browser_dock_in = true;
                }
                self.browser_draw(ui, inner, focused, true);
            }
            RightTab::Agents => self.agents_in_dock(ui, body.expand2(vec2(6.0, 0.0)).with_min_y(body.top() + 4.0), Area::Right),
            RightTab::Inspector if self.editing() => self.editor_inspector(ui, body),
            RightTab::Inspector => {
                clip.text(body.left_top(), Align2::LEFT_TOP, words::t(words::NOTHING_SELECTED), font(TITLE, 20.0), rgb(t.lime));
                clip.text(
                    body.left_top() + vec2(0.0, 32.0),
                    Align2::LEFT_TOP,
                    words::t(words::INSPECTOR_EMPTY),
                    font("body", 14.0),
                    rgb(t.dim),
                );
                let mut y = body.top() + 74.0;
                for (src, word) in
                    [(Source::Original, "original"), (Source::Yours, "yours"), (Source::AnotherMod, "another mod wins")]
                {
                    draw::source_mark(&clip, pos2(body.left() + 6.0, y + 8.0), 10.0, src);
                    clip.text(
                        pos2(body.left() + 20.0, y + 8.0),
                        Align2::LEFT_CENTER,
                        word,
                        font("body", 14.0),
                        rgb(t.ink),
                    );
                    y += 24.0;
                }
            }
            RightTab::History => {
                let line = self
                    .next_step(false)
                    .map_or(words::t(words::NO_STEPS).to_string(), |s| format!("Last step: {s}"));
                let row = Rect::from_min_size(body.left_top() - vec2(6.0, 0.0), vec2(body.width() + 12.0, 28.0));
                self.spot(&clip, Area::Right, Spot::RightRow(0), row, true);
                clip.text(pos2(body.left(), row.center().y), Align2::LEFT_CENTER, line, font("body", 15.0), rgb(t.ink));
            }
            RightTab::Help => {
                let mut y = body.top();
                for (i, k) in KEYS.iter().take(10).enumerate() {
                    let row = Rect::from_min_size(pos2(body.left() - 6.0, y), vec2(body.width() + 12.0, 24.0));
                    if row.bottom() > body.bottom() {
                        break;
                    }
                    self.spot(&clip, Area::Right, Spot::RightRow(i), row, true);
                    let cy = row.center().y;
                    clip.text(pos2(body.left(), cy), Align2::LEFT_CENTER, k.keys_now(), font(SEMI, 13.0), rgb(t.ink));
                    clip.text(
                        pos2(body.left() + 150.0, cy),
                        Align2::LEFT_CENTER,
                        words::t(k.word),
                        draw::label_font(13.0),
                        rgb(t.dim),
                    );
                    y += 24.0;
                }
            }
        }
    }

    /// The Agents page in a dock's body (the right dock's or the bottom dock's tab): the same page and the same
    /// keys as the Agents workspace; a click in it puts the keys there.
    fn agents_in_dock(&mut self, ui: &mut egui::Ui, inner: Rect, area: Area) {
        if self.agents.data.is_none() && let Some(f) = self.open_mod().map(|m| m.folder.clone()) {
            self.agents.load(Some(&f));
        }
        if ui.input(|i| i.pointer.primary_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|at| inner.contains(at)) {
            self.nav.mouse();
            self.nav.area = area;
            self.agents_dock_in = true;
        }
        let focused = self.in_agents_dock() && self.nav.legend();
        self.agents.dock = true;
        let act = self.agents.draw(ui, inner, focused, self.time());
        self.agents.dock = false;
        if let Some(a) = act {
            self.agents_act(a);
        }
        if std::mem::take(&mut self.agents.changed)
            && let Some(f) = self.open_mod().map(|m| m.folder.clone())
        {
            self.refresh_mod(&f);
        }
    }

    // --- legend row, status bar, focus ----------------------------------------------------------------------

    fn legend(&self, ui: &mut egui::Ui, r: Rect) {
        let t = tokens();
        let p = ui.painter().clone();
        p.rect_filled(r, 0.0, draw::page_fill());
        p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, draw::rule()));
        let set = GlyphSet::for_input(self.nav.input);
        let mut x = r.right() - 12.0;
        let cy = r.center().y;
        let mut left_edge = r.right();
        for (btn, word) in self.nav.legend_roles().into_iter().rev() {
            let gs = glyphs_in(set, KeySet::Studio, btn);
            if gs.is_empty() {
                continue;
            }
            let lw = p.layout_no_wrap(word.to_string(), draw::label_font(17.0), Color32::WHITE).size().x;
            let gw: f32 = gs.iter().map(|g| draw::glyph_width(&p, *g)).sum::<f32>() + 4.0 * (gs.len() as f32 - 1.0);
            let item = gw + 8.0 + lw;
            if x - item < r.left() + 12.0 {
                break;
            }
            x -= lw;
            p.text(pos2(x, cy), Align2::LEFT_CENTER, word, draw::label_font(17.0), rgb(t.ink));
            x -= 8.0 + gw;
            let mut gx = x;
            for g in gs {
                gx += draw::glyph(&p, *g, gx, cy) + 4.0;
            }
            x -= 22.0;
            left_edge = x;
        }
        if r.right() >= layout::DRAWER_FROM_W {
            let note = if self.nav.input.is_pad() { words::t(words::LEGEND_NOTE_PAD) } else { words::t(words::LEGEND_NOTE_KEYS) };
            let mut clip = p.clone();
            clip.set_clip_rect(Rect::from_min_max(r.min, pos2(left_edge, r.bottom())));
            clip.text(pos2(r.left() + 16.0, cy), Align2::LEFT_CENTER, note, font("body", 14.0), rgb(t.dim));
        }
    }

    fn status(&mut self, ui: &mut egui::Ui, l: &Layout) {
        let t = tokens();
        let p = ui.painter().clone();
        let r = l.status;
        p.rect_filled(r, 0.0, draw::page_fill());
        p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, draw::rule()));
        let cy = r.center().y;
        let f = font("body", 13.0);
        let (target_full, target_short) = (self.target_words(false), self.target_words(true));
        let editor =
            self.editor.as_ref().filter(|_| self.editing()).and_then(|h| h.app.state.as_ref().map(|s| (&h.app, s)));
        // In World and Races: the open editor's own save state.
        let saved = match editor {
            Some((app, _)) if !app.save_note.is_empty() => Some(Saved::Error(app.save_note.clone())),
            // Saved only once the files have the steps: until the next quiet point they are in the journal (kept
            // through a crash, offered back on the next start) and the bar says so.
            Some((_, s)) => Some(match s.session.history.as_ref() {
                Some(h) if h.pending().is_some() => Saved::Behind,
                Some(h) if h.unsaved() => Saved::Saving,
                _ => Saved::Saved,
            }),
            None => self.open_mod().map(|m| m.saved.clone()),
        };
        let live_undo = if self.nav.workspace == Workspace::Live { self.live.live.undo_status() } else { None };
        let (mark, text) = match saved.as_ref() {
            None => (Mark::Info, words::t(words::NO_MOD_TITLE).to_string()),
            Some(Saved::Saved) => (Mark::Ok, words::t(words::SAVED).to_string()),
            Some(Saved::Saving) => (Mark::Info, words::t(words::SAVING).to_string()),
            Some(Saved::Behind) => (Mark::Warn, words::t(words::SAVING_BEHIND).to_string()),
            Some(Saved::Error(e)) => (Mark::Error, e.clone()),
        };
        // A long disk problem (a file that does not read) leaves room for the right side.
        let text = draw::elide(&p, &text, f.clone(), r.width() * 0.5, false);
        draw::lamp(&p, pos2(r.left() + 14.0, cy), 10.0, mark, 0.0);
        let col = if mark == Mark::Error { rgb(t.err) } else { rgb(t.ink) };
        let mut x = p.text(pos2(r.left() + 26.0, cy), Align2::LEFT_CENTER, text, f.clone(), col).right();
        if let Some(m) = self.open_mod() {
            // While editing, the editor's own word on who else has the mod open.
            let others = match editor {
                Some((app, _)) => app.read_only().map(|_| "another program".to_string()),
                None => m.read_only_by.clone(),
            };
            if let Some(o) = &others {
                x = p
                    .text(
                        pos2(x + 18.0, cy),
                        Align2::LEFT_CENTER,
                        format!("Looking only: {o} has it"),
                        f.clone(),
                        rgb(t.warn),
                    )
                    .right();
            } else if let Some(s) = self.next_step(false) {
                x = p
                    .text(pos2(x + 18.0, cy), Align2::LEFT_CENTER, format!("Undo: {s}"), f.clone(), rgb(t.ink))
                    .right();
            }
        }
        // Live: the last action of the server still inside its undo window.
        if let Some(line) = &live_undo {
            let line = draw::elide(&p, line, f.clone(), (r.width() * 0.45).max(120.0), false);
            x = p.text(pos2(x + 18.0, cy), Align2::LEFT_CENTER, line, f.clone(), rgb(t.ink)).right();
        }
        // Right: problems, then whether the mod is in the game; the optional ones drop on narrow windows.
        let mut right = r.right() - 12.0;
        if let Some(m) = self.open_mod() {
            let (a, b) =
                if m.in_game { (words::t(words::IN_GAME_ON), "") } else { (words::t(words::IN_GAME_OFF), words::t(words::TURN_ON_IN_LAUNCHER)) };
            if !b.is_empty() {
                right = p.text(pos2(right, cy), Align2::RIGHT_CENTER, b, f.clone(), rgb(t.lime)).left();
            }
            right = p.text(pos2(right, cy), Align2::RIGHT_CENTER, a, f.clone(), rgb(t.ink)).left();
        }
        // What F5 tests (the test target that stays), in full, then without the car and clock, else not at all.
        for line in [target_full, target_short].into_iter().flatten() {
            let w = p.layout_no_wrap(line.clone(), f.clone(), Color32::WHITE).size().x + 18.0;
            if right - 24.0 - w > x + 24.0 {
                right = p.text(pos2(right - 24.0, cy), Align2::RIGHT_CENTER, line, f.clone(), rgb(t.ink)).left();
                break;
            }
        }
        // The busy job line (the oldest job; the Jobs tab lists them all), then what the checks found. Both are
        // optional: they drop when the bar has no room (narrow windows first).
        let wide = l.size.x >= layout::DRAWER_FROM_W;
        let time = self.time();
        if let Some(job) = self.jobs().first() {
            let line = job.line();
            let w = p.layout_no_wrap(line.clone(), f.clone(), Color32::WHITE).size().x + 18.0;
            if right - 24.0 - w > x + 24.0 {
                let left = p.text(pos2(right - 24.0, cy), Align2::RIGHT_CENTER, line, f.clone(), rgb(t.ink)).left();
                draw::lamp(&p, pos2(left - 10.0, cy), 10.0, Mark::Busy, time);
                right = left - 18.0;
            }
        }
        // Weak-GPU mode of the world view (while the editor shows).
        if editor.is_some()
            && let Some(g) = crate::editor::weak::status_words()
        {
            let w = p.layout_no_wrap(g.clone(), f.clone(), Color32::WHITE).size().x + 18.0;
            if right - 24.0 - w > x + 24.0 {
                let left = p.text(pos2(right - 24.0, cy), Align2::RIGHT_CENTER, g, f.clone(), rgb(t.warn)).left();
                right = left - 18.0;
            }
        }
        // The test game's link: connected or not (while a test runs).
        if let Some(g) = crate::editor::testplay::link_words(&self.ctx) {
            let on = g == crate::editor::testplay::GAME_CONNECTED;
            let w = p.layout_no_wrap(g.clone(), f.clone(), Color32::WHITE).size().x + 18.0;
            if right - 24.0 - w > x + 24.0 {
                let left = p
                    .text(
                        pos2(right - 24.0, cy),
                        Align2::RIGHT_CENTER,
                        g,
                        f.clone(),
                        if on { rgb(t.lime) } else { rgb(t.warn) },
                    )
                    .left();
                right = left - 18.0;
            }
        }
        let mut clicked = false;
        if wide && let Some(c) = self.counts() {
            let (a, b) = c.words();
            let bw =
                b.as_ref().map_or(0.0, |b| p.layout_no_wrap(format!(" · {b}"), f.clone(), Color32::WHITE).size().x);
            let aw = p.layout_no_wrap(a.clone(), f.clone(), Color32::WHITE).size().x;
            let end = right - 24.0;
            if end - aw - bw > x + 24.0 {
                if let Some(b) = b {
                    let left = p.text(pos2(end, cy), Align2::RIGHT_CENTER, b, f.clone(), rgb(t.warn)).left();
                    p.text(pos2(left, cy), Align2::RIGHT_CENTER, " · ", f.clone(), rgb(t.ink));
                }
                let col = if c.problems > 0 { rgb(t.err) } else { rgb(t.ink) };
                p.text(pos2(end - bw, cy), Align2::RIGHT_CENTER, a, f.clone(), col);
                // A click shows them: the Problems tab while the map editor has the mod, else the Mod page's list.
                let hit = Rect::from_min_max(pos2(end - bw - aw - 4.0, r.top()), pos2(end + 4.0, r.bottom()));
                clicked = super::draw::named(ui.interact(hit, egui::Id::unique("status-problems"), egui::Sense::click()), words::PROBLEMS).clicked();
            }
        }
        if clicked {
            self.nav.mouse();
            if self.editing() {
                self.set_memory(|m| m.bottom_folded = Some(false));
                self.bottom_tab = BottomTab::Problems;
            } else {
                self.workspace(Workspace::Mod);
            }
        }
    }

    /// The focused area: a 2 px lime line along its top (only while keys or a pad are used).
    fn focus_line(&self, ui: &mut egui::Ui, l: &Layout) {
        if !self.nav.legend() {
            return;
        }
        let r = match self.nav.area {
            Area::Rail => Some(l.rail),
            Area::Address => Some(l.menu.address.shrink2(vec2(0.0, 4.0))),
            Area::Toolbar => l.toolbar,
            Area::Left => l.left,
            Area::View => Some(l.view),
            Area::Right => l.drawer.or(l.right),
            Area::Bottom => l.bottom,
        };
        if let Some(r) = r {
            ui.painter().line_segment(
                [r.left_top() + vec2(0.0, 1.0), r.right_top() + vec2(0.0, 1.0)],
                Stroke::new(2.0, rgb(tokens().lime)),
            );
        }
        // The focused control inside the area: its ring, over everything the area drew.
        if self.spot_area()
            && let Some(r) = self.spots.focused_rect(self.nav.area)
        {
            focus::ring(ui.painter(), r);
        }
    }

    /// Find's list under its field: Go to, your mods, Commands (with their keys), Places you were. A click, or Enter / A on
    /// the focused entry, takes it.
    fn find_list(&mut self, ui: &mut egui::Ui, l: &Layout) {
        let t = tokens();
        let f = l.menu.find;
        let w = 420.0f32.min(l.size.x - 24.0);
        let at = pos2((f.right() - w).max(12.0), f.bottom() + 2.0);
        let items = self.find_items();
        self.find_focus = self.find_focus.min(items.len().saturating_sub(1));
        let ring = self.nav.legend();
        let names: Vec<String> = items
            .iter()
            .map(|i| match i {
                FindItem::Go(ws) => ws.name().to_string(),
                FindItem::Mod(i) => self.mods.get(*i).map_or(String::new(), |m| m.name.clone()),
                FindItem::Run(c) => KEYS.iter().find(|k| k.command == *c).map_or("", |k| words::t(k.word)).to_string(),
                FindItem::Place(n) => self.places.back_list().nth(n - 1).map_or(String::new(), |a| self.place_name(a)),
                FindItem::Hood(i) => self.hoods().get(*i).map_or(String::new(), |p| p.name.clone()),
            })
            .collect();
        let keys: Vec<String> = items
            .iter()
            .map(|i| match i {
                FindItem::Go(ws) => bindings::workspace_label(*ws),
                FindItem::Mod(i) => {
                    if Some(*i) == self.open {
                        "open".to_string()
                    } else {
                        String::new()
                    }
                }
                FindItem::Run(c) => KEYS.iter().find(|k| k.command == *c).map_or(String::new(), |k| k.keys_now()),
                FindItem::Place(_) | FindItem::Hood(_) => String::new(),
            })
            .collect();
        let mut run = None;
        egui::Area::new(egui::Id::unique("find-list"))
            .fixed_pos(at)
            .fade_in(false)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(w - 16.0);
                    // One row per place and command, tight. A list taller than the window shows the stretch around the
                    // focused row (the window moves with it), so every entry stays reachable at any window size.
                    ui.spacing_mut().interact_size.y = 22.0;
                    let room = (l.size.y - at.y - 40.0).max(120.0);
                    let kind = |i: &FindItem| std::mem::discriminant(i);
                    let (row_h, head_h) = (ui.spacing().interact_size.y + ui.spacing().item_spacing.y, 18.0);
                    let span = |a: usize, b: usize| {
                        // The height of items a..=b with the heading above each kind.
                        (a..=b).map(|k| row_h + if k == a || kind(&items[k]) != kind(&items[k - 1]) { head_h } else { 0.0 }).sum::<f32>()
                    };
                    let last = items.len().saturating_sub(1);
                    let mut first = self.find_first.min(last);
                    if self.find_focus < first {
                        first = self.find_focus;
                    }
                    while first < self.find_focus.min(last) && span(first, self.find_focus.min(last)) > room {
                        first += 1;
                    }
                    self.find_first = first;
                    let mut end = first;
                    while end < last && span(first, end + 1) <= room {
                        end += 1;
                    }
                    let mut head = None;
                    for (k, item) in items.iter().enumerate().take(end + 1).skip(first) {
                        let h = match item {
                            FindItem::Go(_) => words::t(words::FIND_GO_TO),
                            FindItem::Mod(_) => words::t(words::FIND_MODS),
                            FindItem::Run(_) => words::t(words::FIND_COMMANDS),
                            FindItem::Place(_) => words::t(words::PLACES_YOU_WERE),
                            FindItem::Hood(_) => words::t(words::FIND_PLACES),
                        };
                        if head != Some(h) {
                            head = Some(h);
                            ui.label(RichText::new(h).font(font("body", 11.0)).color(rgb(t.dim)));
                        }
                        let focused = k == self.find_focus;
                        let b = egui::Button::new(&names[k]).shortcut_text(&keys[k]).frame(false);
                        let resp = ui.add_sized(vec2(ui.available_width(), ui.spacing().interact_size.y), b);
                        if focused && ring {
                            focus::ring(ui.painter(), resp.rect);
                        }
                        if resp.clicked() {
                            run = Some(*item);
                        }
                    }
                });
            });
        if let Some(i) = run {
            self.nav.mouse();
            self.find_run(i);
        }
    }

    /// The places you were, under ← (a right-click on it): newest first; a click goes back to one.
    fn places_list(&mut self, ui: &mut egui::Ui, l: &Layout) {
        let names: Vec<String> = self.places.back_list().take(PLACES_SHOWN).map(|a| self.place_name(a)).collect();
        let at = l.menu.back_fwd.left_bottom() + vec2(0.0, 2.0);
        let mut pick = None;
        let mut away = false;
        egui::Area::new(egui::Id::unique("places-list"))
            .fixed_pos(at)
            .fade_in(false)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(260.0);
                    ui.label(RichText::new(words::t(words::PLACES_YOU_WERE)).font(font("body", 11.0)).color(rgb(tokens().dim)));
                    for (n, name) in names.iter().enumerate() {
                        if ui.add(egui::Button::new(name).frame(false)).clicked() {
                            pick = Some(n + 1);
                        }
                    }
                });
                away = ui.input(|i| i.pointer.any_pressed()) && !ui.ui_contains_pointer();
            });
        if let Some(n) = pick {
            self.places_menu = false;
            self.go_back(n);
        } else if away || names.is_empty() {
            self.places_menu = false;
        }
    }

    /// The focused thing's menu (Shift+F10, the Menu key, the pad's X), beside the focused area.
    fn focus_menu(&mut self, ui: &mut egui::Ui, l: &Layout) {
        let t = tokens();
        let at = match self.nav.area {
            Area::Rail => l.rail.right_top() + vec2(8.0, 40.0),
            Area::Address => l.menu.address.left_bottom() + vec2(0.0, 4.0),
            Area::Right => l.drawer.or(l.right).map_or(l.view.center(), |r| r.left_top() + vec2(20.0, 120.0)),
            Area::Left => l.left.map_or(l.view.center(), |r| r.left_top() + vec2(20.0, 120.0)),
            Area::Bottom => l.bottom.map_or(l.view.center(), |r| r.left_top() + vec2(40.0, 10.0)),
            Area::Toolbar | Area::View => l.view.left_top() + vec2(40.0, 40.0),
        };
        let mut pick = None;
        let mut pick_changes = None;
        let mut take: Option<(bool, (usize, usize))> = None;
        let mut pick_runs = None;
        let mut pick_stack: Option<super::stack::Key> = None;
        let mut pick_form: Option<super::strings_form::Mode> = None;
        let mut pick_engine: Option<bool> = None;
        let mut pick_media: Option<&'static str> = None;
        egui::Area::new(egui::Id::unique("focus-menu"))
            .fixed_pos(at)
            .fade_in(false)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(240.0);
                    if let Some(c) = self.undo_items(ui) {
                        pick = Some(c);
                    }
                    ui.separator();
                    let _ = ui.add_enabled(false, egui::Button::new(words::t(words::TEST_HERE)).shortcut_text(words::SHIFT_F5));
                    if self.nav.workspace == Workspace::Changes && self.nav.area == Area::View {
                        ui.separator();
                        let can = !self.changes.reset_picks().is_empty();
                        if ui.add_enabled(can, egui::Button::new(words::t(words::RESET_TO_ORIGINAL))).clicked() {
                            pick_changes = Some(true);
                        }
                        let loser = self.changes.focused_loser();
                        if ui.add_enabled(loser.is_some(), egui::Button::new(words::t(words::TAKE_THEIRS))).clicked() {
                            take = loser.map(|l| (true, l));
                        }
                        if ui.add_enabled(loser.is_some(), egui::Button::new(words::t(words::KEEP_YOURS))).clicked() {
                            take = loser.map(|l| (false, l));
                        }
                        // Show only where the row leads somewhere, in its own words (a race in Races, a
                        // texture in History).
                        if let Some((word, _)) = self.changes.focused_jump()
                            && ui.add(egui::Button::new(word)).clicked()
                        {
                            pick_changes = Some(false);
                        }
                    }
                    if self.nav.workspace == Workspace::Runs && self.nav.area == Area::Left {
                        ui.separator();
                        let has = self.runs.cursor.is_some();
                        for (word, key) in [
                            (words::t(words::OPEN), egui::Key::Enter),
                            (words::t(words::COMPARE_WITH_THE_RUN_SHOWN), egui::Key::C),
                            (words::t(words::REPLAY_CHECK), egui::Key::R),
                            (words::t(words::TAKE_OVER_HERE), egui::Key::T),
                            (words::t(words::RACE_AGAINST_IT), egui::Key::G),
                            (words::t(words::MAKE_A_RACE), egui::Key::M),
                            (words::t(words::RENAME), egui::Key::F2),
                            (words::t(words::DELETE), egui::Key::Delete),
                        ] {
                            if ui.add_enabled(has, egui::Button::new(word)).clicked() {
                                pick_runs = Some(key);
                            }
                        }
                    }
                    // The value's stack on the Changes page: where the Stack chip leads (it is only offered where
                    // other enabled mods change the focused value).
                    if matches!(self.nav.workspace, Workspace::Changes | Workspace::Data) || self.editing() {
                        let stack = self.focused_stack();
                        let r = ui.add_enabled(stack.is_some(), egui::Button::new(words::t(words::SHOW_THE_STACK)));
                        let r = if stack.is_none() { r.on_disabled_hover_text(words::t(words::NO_STACK_HERE)) } else { r };
                        if r.clicked() {
                            pick_stack = stack;
                        }
                    }
                    if (self.nav.workspace == Workspace::Browser || self.in_browser_dock()) && self.browser.engine_use_act().is_some() {
                        ui.separator();
                        let has = true;
                        if ui
                            .add_enabled(has, egui::Button::new(words::t(words::ENGINE_USE_FOR_CAR)).shortcut_text(bindings::label("browser.engine_use")))
                            .clicked()
                        {
                            pick_engine = Some(true);
                        }
                        if ui
                            .add(egui::Button::new(words::t(words::ENGINE_ADD)).shortcut_text(bindings::label("browser.engine_add")))
                            .clicked()
                        {
                            pick_engine = Some(false);
                        }
                        ui.separator();
                    }
                    if (self.nav.workspace == Workspace::Browser || self.in_browser_dock()) && self.browser.query.kind == ob_studio::browser::Kind::Media {
                        ui.separator();
                        for (label, id) in [
                            (words::MEDIA_ADD, "browser.media_add"),
                            (words::MEDIA_REMOVE, "browser.media_remove"),
                            (words::MEDIA_UNDO, "browser.media_undo"),
                        ] {
                            if ui.add(egui::Button::new(words::t(label)).shortcut_text(bindings::label(id))).clicked() {
                                pick_media = Some(id);
                            }
                        }
                        ui.separator();
                    }
                    if self.nav.workspace == Workspace::Data && self.data.kind == ob_studio::strings::KIND {
                        ui.separator();
                        if ui
                            .add(egui::Button::new(words::t(words::ADD_LANGUAGE)).shortcut_text(bindings::label("data.add_language")))
                            .clicked()
                        {
                            pick_form = Some(super::strings_form::Mode::Language);
                        }
                        if ui
                            .add(egui::Button::new(words::t(words::ADD_STRING)).shortcut_text(bindings::label("data.add_string")))
                            .clicked()
                        {
                            pick_form = Some(super::strings_form::Mode::String);
                        }
                        ui.separator();
                    }
                    if ui.add(egui::Button::new(words::t(words::COPY_ADDRESS)).shortcut_text(bindings::label("copy_address"))).clicked() {
                        pick = Some(Command::CopyAddress);
                    }
                    ui.label(RichText::new(self.address().to_string()).font(font("body", 12.0)).color(rgb(t.dim)));
                });
            });
        if let Some(c) = pick {
            self.command(c, None);
            self.nav.level = Level::Row;
        }
        if let Some(id) = pick_media {
            self.nav.level = Level::Row;
            self.run_local(id);
        }
        if let Some(use_it) = pick_engine {
            self.nav.level = Level::Row;
            self.run_local(if use_it { "browser.engine_use" } else { "browser.engine_add" });
        }
        if let Some(m) = pick_form {
            self.nav.level = Level::Row;
            self.strings_form_open(m);
        }
        if pick_runs.is_some() {
            self.runs.key = pick_runs;
            self.nav.level = Level::Row;
        }
        if let Some(k) = pick_stack {
            self.nav.level = Level::Row;
            self.show_stack(&k);
        }
        if let Some((theirs, (g, v))) = take {
            if theirs {
                let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
                self.changes.take_theirs(g, v, session);
            } else {
                self.changes.keep_yours(g, v);
            }
            self.nav.level = Level::Row;
        }
        match pick_changes {
            Some(true) => {
                let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
                self.changes.reset_with(session);
                self.nav.level = Level::Row;
            }
            Some(false) => {
                self.nav.level = Level::Row;
                if let Some(a) = self.changes.focused_address().and_then(|a| Address::parse(&a).ok()) {
                    self.verdict = self.show_change(&a).err();
                }
            }
            None => {}
        }
    }

    fn controls_window(&mut self, ui: &mut egui::Ui) {
        let mut open = true;
        egui::Window::new(words::t(words::CONTROLS)).open(&mut open).collapsible(false).resizable(false).show(ui.ctx(), |ui| {
            egui::Grid::new("controls").striped(true).show(ui, |ui| {
                for k in KEYS {
                    ui.label(RichText::new(k.keys_now()).font(font(SEMI, 13.0)));
                    ui.label(RichText::new(words::t(k.word)).font(draw::label_font(14.0)));
                    ui.label(words::t(k.help));
                    ui.end_row();
                }
            });
        });
        self.controls = open;
    }
}

/// A dock's tab strip at the top of `r`: the current tab filled (lime while the dock has focus).
/// Returns the tabs' rectangles (the ones that fit), to click. A tab is 88 wide, wider for a longer name.
fn tabs(p: &egui::Painter, r: Rect, names: &[&str], sel: usize, focused: bool) -> Vec<Rect> {
    tabs_with(p, r, names, sel, focused, 24.0, 88.0)
}

/// Tabs for a dock with more of them: snugger, so every name fits the dock's width.
fn tabs_fit(p: &egui::Painter, r: Rect, names: &[&str], sel: usize, focused: bool) -> Vec<Rect> {
    tabs_with(p, r, names, sel, focused, 14.0, 0.0)
}

fn tabs_with(
    p: &egui::Painter,
    r: Rect,
    names: &[&str],
    sel: usize,
    focused: bool,
    pad: f32,
    min_w: f32,
) -> Vec<Rect> {
    let t = tokens();
    let mut out = vec![];
    let mut x = r.left() + 6.0;
    for (i, n) in names.iter().enumerate() {
        let w = (p.layout_no_wrap(n.to_string(), draw::label_font(16.0), Color32::WHITE).size().x + pad).max(min_w);
        let tr = Rect::from_min_size(pos2(x, r.top() + 4.0), vec2(w, 28.0));
        x += w + 4.0;
        if tr.right() > r.right() {
            break;
        }
        out.push(tr);
        if i == sel {
            let fill = if focused { rgb(t.lime) } else { theme::over(t.pressed, t.slab.over(t.page)) };
            p.rect_filled(tr, 4.0, fill);
        }
        let col = if i == sel && focused {
            rgb(t.on_play)
        } else if i == sel {
            rgb(t.lime)
        } else {
            rgb(t.ink)
        };
        p.text(tr.center(), Align2::CENTER_CENTER, *n, draw::label_font(16.0), col);
    }
    out
}

/// A folded panel's strip with its name written upwards.
fn strip(p: &egui::Painter, r: Rect, name: &str) {
    let t = tokens();
    let g = p.layout_no_wrap(name.to_string(), draw::label_font(14.0), rgb(t.ink));
    let pos = Pos2::new(r.center().x - g.size().y / 2.0, r.top() + 16.0 + g.size().x);
    p.add(egui::epaint::TextShape::new(pos, g, rgb(t.ink)).with_angle(-std::f32::consts::FRAC_PI_2));
}
