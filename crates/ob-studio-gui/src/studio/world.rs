//! The World and Races workspaces: the map editor (src/editor/, docs/modding/map-editor.md) hosted in Studio's
//! window. The editor's parts are the editor library's ([`App::ui`] draws them all in one window, as the tests do); here
//! Studio lays them out: the toolbar in the toolbar row, the mod's tree in the left panel, the properties in the
//! right dock's Inspector, the bottom tabs (Prop browser, Validation, Simulate) after Problems · Log · Jobs, the
//! hint line under the view, and the view itself rendered with the window's one GPU device and egui context.
//!
//! World and Races share one editor on the open mod: World brings the prop tools forward, Races the race tools
//! (the editor's own rule: what is selected picks the tools).

use std::time::Instant;

use egui::{Align2, Rect, Stroke, UiBuilder, pos2, vec2};
use ob_render::render::Gpu;
use ob_look::lamp::Mark;

use ob_core::draw::camera::Camera;
use crate::editor::app::{self, App};
use crate::editor::menu;
use crate::editor::state::{EditorState, Focus, Mode};
use ob_studio::session::Level;
use ob_map::tools::map::ops::RacePoint;
use ob_menus::tools::map::assets::Place;
use ob_map::tools::map::store;
use crate::editor::theme::{font, rgb, tokens};

use super::Studio;
use super::address::{Address, Target};
use ob_studio::changes::map;
use super::changes;
use super::draw;
use super::layout::Layout;
use super::workspace::{Kind, Workspace};
use super::words;

/// The hint line under the view, and the strips over it (points).
pub const STRIP_H: f32 = 26.0;

/// The map editor as Studio hosts it.
pub struct Hosted {
    pub app: App,
    /// The mod folder Studio last asked the editor to open (once per mod, so a mod that fails to open is not
    /// retried every frame).
    asked: Option<String>,
    /// The region the mod is opened on (`--region`), else the mod's own.
    region: Option<String>,
    /// The workspace the editor's tools were last brought forward for.
    tools_for: Option<Workspace>,
    /// The editor's bottom tab as last seen (a part asking for its tab brings it forward).
    seen_tab: &'static str,
    /// What each workspace had when it was left: its selection, camera and layers.
    kept: Vec<(Workspace, Kept)>,
}

/// What the Stack chip's counts were made from (so they are made again only when it changes).
pub(super) struct StackFrom {
    folder: String,
    map: ob_map::tools::map::format::MapMod,
    enabled: Vec<String>,
    at: Instant,
    /// Counts up each time the stack was made again (what a preview made from it is kept against).
    stamp: u64,
}

/// A workspace's own view of the open mod, kept while another workspace shows.
#[derive(Clone, Debug)]
pub(super) struct Kept {
    pub selection: Vec<usize>,
    pub race: Option<usize>,
    pub point: Option<RacePoint>,
    pub camera: Camera,
    pub collision: ob_studio::collision_view::Show,
    pub tab: &'static str,
}

impl Kept {
    fn take(s: &EditorState, tab: &'static str) -> Kept {
        Kept {
            selection: s.selection.clone(),
            race: s.race,
            point: s.point,
            camera: s.camera,
            collision: s.collision,
            tab,
        }
    }
}

/// The editor's focus for a workspace.
pub(super) fn focus_of(ws: Workspace) -> Focus {
    match ws {
        Workspace::World => Focus::World,
        Workspace::Races => Focus::Races,
        _ => Focus::Both,
    }
}

impl Studio {
    /// Host `app` (made with [`App::new_in`] on this window's context) as the World and Races workspaces.
    pub fn attach_editor(&mut self, app: App) {
        let seen_tab = app.tab;
        crate::editor::menu::set_hosted(&app.ctx);
        let mut app = app;
        let sim = app.panels.sim.clone();
        app.panels.tabs.push(("telemetry", words::t(words::TELEMETRY), Box::new(crate::editor::sim::graphs::TelemetryTab(sim.clone()))));
        app.panels.tabs.push((
            "performance",
            words::t(words::PERFORMANCE),
            Box::new(crate::editor::sim::perf::PerfTab::new(sim.clone())),
        ));
        app.panels.tabs.push((
            "difference",
            words::t(words::DIFFERENCE),
            Box::new(crate::editor::sim::difference::DifferenceTab::new(sim)),
        ));
        self.editor = Some(Hosted { app, asked: None, region: None, tools_for: None, seen_tab, kept: Vec::new() });
    }

    /// The region the next mod is opened on in the editor (`--region <code>`), else each mod's own.
    pub fn set_open_region(&mut self, region: &str) {
        if let Some(h) = self.editor.as_mut() {
            h.region = Some(region.to_ascii_uppercase());
        }
    }

    /// The editor shows in this frame: a tool workspace with a mod open in the editor.
    pub fn editing(&self) -> bool {
        self.nav.workspace.kind() == Kind::Tool && self.editor.as_ref().is_some_and(|h| h.app.state.is_some())
    }

    /// The hosted editor's state, while editing.
    pub fn editor_app(&mut self) -> Option<&mut App> {
        if !self.editing() {
            return None;
        }
        self.editor.as_mut().map(|h| &mut h.app)
    }

    /// Before a frame: the open mod opened in the editor on entering World or Races, the tools brought forward
    /// for the workspace, a part's tab request followed.
    pub(super) fn sync_editor(&mut self) {
        let ws = self.nav.workspace;
        // The Mod page has the Browser in its dock: the mod is opened in the editor (its world is the Browser's
        // source) once that dock shows, not before.
        let readable = self.open_mod().is_some_and(|m| !matches!(m.saved, super::home::Saved::Error(_)));
        let mod_dock = ws == Workspace::Mod
            && readable
            && (self.nav.drawer_open || self.last.as_ref().is_some_and(|l| matches!(l.right_dock, super::layout::Dock::Open(_))));
        if ws.kind() != Kind::Tool && !matches!(ws, Workspace::Browser | Workspace::Looks) && !mod_dock {
            return;
        }
        self.open_in_editor();
        // The places layer: the Career board's selected event lights its start; a place that was clicked opens its
        // row in Data (the board's own jump).
        let lit = self.career.card().map(|c| c.row.clone()).filter(|r| !r.is_empty());
        let ask = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).and_then(|s| {
            s.places.board_event = lit;
            s.places.ask.take().or_else(|| s.districts.ask.take())
        });
        if let Some(crate::editor::places::Ask::Data(d)) = ask {
            self.career_ask(super::career::Ask::Data { kind: d.kind, row: d.row });
            return;
        }
        let Some(h) = self.editor.as_mut() else { return };
        if let Some(s) = h.app.state.as_mut()
            && !matches!(ws, Workspace::Browser | Workspace::Looks)
            && ws != Workspace::Mod
            && h.tools_for != Some(ws)
        {
            // Leave the last workspace's selection, camera and layers with it; take this one's back.
            let prev = h.tools_for;
            if let Some(prev) = prev {
                h.kept.retain(|(w, _)| *w != prev);
                h.kept.push((prev, Kept::take(s, h.app.tab)));
            }
            h.tools_for = Some(ws);
            s.focus = focus_of(ws);
            match h.kept.iter().find(|(w, _)| *w == ws).map(|(_, k)| k.clone()) {
                Some(k) => {
                    let n = s.session.world.placements.len();
                    s.selection = k.selection.into_iter().filter(|&i| i < n).collect();
                    s.race = k.race.filter(|&i| i < s.session.map.races.len());
                    s.point = k.point;
                    s.camera = k.camera;
                    s.collision = k.collision;
                    h.app.tab = k.tab;
                }
                None => {
                    // First time here: World starts with the prop browser, Races with the race strip,
                    // and each its own selection.
                    if prev.is_some() {
                        s.selection.clear();
                        s.point = None;
                        s.collision = ob_studio::collision_view::Show::Off;
                    }
                    match ws {
                        Workspace::World => h.app.tab = "browser",
                        Workspace::Races => h.app.tab = crate::editor::race_strip::TAB,
                        _ => {}
                    }
                }
            }
            s.mode = if matches!(ws, Workspace::Races | Workspace::Runs) { Mode::Races } else { Mode::Props };
            if ws == Workspace::Runs {
                // The tab of a run's graphs first; the run's own view (the editor's, with its timeline).
                h.app.tab = "telemetry";
            }
            if matches!(ws, Workspace::Races | Workspace::Runs) && s.race.is_none() && !s.session.map.races.is_empty() {
                s.race = Some(0);
            }
        }
        if h.app.tab != h.seen_tab {
            h.seen_tab = h.app.tab;
            if h.app.tab != "log" {
                self.bottom_tab = super::shell::BottomTab::Editor;
            }
        }
    }

    /// The open mod is open in the editor (once per mod: a mod that fails to open is not retried every frame).
    pub(super) fn open_in_editor(&mut self) {
        let folder = self.open_mod().map(|m| m.folder.clone());
        let Some(h) = self.editor.as_mut() else { return };
        if let Some(folder) = folder
            && h.asked.as_deref() != Some(folder.as_str())
        {
            h.asked = Some(folder.clone());
            h.kept.clear();
            let open = h.app.state.as_ref().is_some_and(|s| s.session.folder == folder);
            if !open && let Err(e) = h.app.open(&folder, h.region.as_deref()) {
                self.verdict = Some(format!("Could not open the mod: {e:#}"));
            }
            h.tools_for = None;
        }
    }

    /// What the editor could not do this frame, shown (its own message line is only the log here).
    pub(super) fn editor_refusals(&mut self) {
        if let Some(why) = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).and_then(|s| s.refused.take()) {
            self.verdict = Some(why);
        }
    }

    /// F5 (Test): the test target that stays, tested again, from any workspace. In World and Races the editor's own
    /// part takes it; elsewhere the mod is opened in the editor out of sight and the same part takes it, so every
    /// workspace starts the same target.
    pub(super) fn test_again(&mut self) {
        if self.open_mod().is_none() {
            self.verdict = Some(words::t(words::OPEN_A_MOD_TO_TEST).into());
            return;
        }
        if !self.editing() {
            self.open_in_editor();
        }
        if self.editor.as_ref().is_none_or(|h| h.app.state.is_none()) {
            return;
        }
        menu::post(&self.ctx, menu::Command::TestAgain);
    }

    /// In the workspaces that do not show the editor: its hooks still run (a posted test, a running test game
    /// polled and its end taken), and what it said goes to the status bar's own line.
    pub(super) fn background_editor(&mut self, ui: &mut egui::Ui) {
        if let Some(h) = self.editor.as_mut().filter(|h| h.app.state.is_some()) {
            h.app.run_hooks(ui);
        }
    }

    /// The test target as the status bar names it (None: nothing chosen yet). The open editor's, else the mod's own
    /// kept one (read once per mod).
    pub(super) fn target_words(&mut self, short: bool) -> Option<String> {
        let folder = self.open_mod()?.folder.clone();
        let live = self
            .editor
            .as_ref()
            .and_then(|h| h.app.state.as_ref())
            .filter(|s| s.session.folder == folder)
            .map(|s| crate::editor::target::state_words(s, short));
        if let Some(w) = live {
            self.kept_target = None;
            return w;
        }
        if self.kept_target.as_ref().is_none_or(|(f, _)| *f != folder) {
            let view = crate::editor::app::ModView::read(&self.maps, &folder);
            let map = store::read_file(&self.maps.join(&folder).join(store::FILE)).unwrap_or_default();
            let name = |id: &str| map.races.iter().find(|r| r.id == id).map(|r| r.name.clone());
            let of = |short| view.test.as_ref().map(|t| crate::editor::target::words(t, &view.focus, &name, short));
            self.kept_target = Some((folder.clone(), (of(false), of(true))));
        }
        self.kept_target.as_ref().and_then(|(_, (full, short_words))| if short { short_words.clone() } else { full.clone() })
    }

    /// The Stack chip's counts for the Properties dock, kept current while the editor shows: made again when the
    /// mod's last step, the open mod or the enabled mods changed (the enabled list is read every couple of seconds),
    /// then published for the editor's parts ([`super::stack::publish`]).
    pub(super) fn refresh_stack(&mut self) {
        if !self.editing() {
            return;
        }
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        let Some(live) = self.editor.as_ref().and_then(|h| h.app.state.as_ref()).filter(|s| s.session.folder == folder)
        else {
            return;
        };
        let map = live.session.undo.current();
        let due = self.stack_from.as_ref().is_none_or(|f| f.folder != folder || f.map != *map || f.at.elapsed().as_secs() >= 2);
        if due {
            let enabled = store::enabled(&self.maps);
            let same = self.stack_from.as_ref().is_some_and(|f| f.folder == folder && f.map == *map && f.enabled == enabled);
            if !same {
                let mods = self.game_mods(&folder, map, &enabled);
                let clashes = ob_studio::changes::map::Game::new(&mods).clashes(&folder);
                self.stack = std::sync::Arc::new(super::stack::Index::from_clashes(&clashes));
            }
            let stamp = self.stack_from.as_ref().map_or(0, |f| f.stamp) + u64::from(!same);
            self.stack_from = Some(StackFrom { folder, map: map.clone(), enabled, at: Instant::now(), stamp });
        }
        super::stack::publish(&self.ctx, self.stack.clone());
    }

    /// The enabled mods as the layering reads them, the open mod as the editor holds it now (on top when it is not
    /// enabled, as turning it on puts it).
    fn game_mods(
        &self,
        folder: &str,
        map: &ob_map::tools::map::format::MapMod,
        enabled: &[String],
    ) -> Vec<(String, ob_map::tools::map::format::MapMod)> {
        let mut mods: Vec<(String, ob_map::tools::map::format::MapMod)> = vec![];
        for f in enabled {
            if f == folder {
                mods.push((f.clone(), map.clone()));
            } else if let Ok(m) = store::read_file(&self.maps.join(f).join(store::FILE)) {
                mods.push((f.clone(), m));
            }
        }
        if !enabled.iter().any(|f| f == folder) {
            mods.push((folder.to_string(), map.clone()));
        }
        mods
    }

    /// The change World and Races draw against the original: the pinned item's preview from the mod as the editor
    /// holds it, so an undo (or any edit) in the view redraws it; none while another workspace shows or the item
    /// no longer differs.
    pub(super) fn refresh_preview(&mut self) {
        let shown = self.editing() && self.ghost_pin.is_some();
        let from = self.stack_from.as_ref().map(|f| (f.stamp, f.folder.clone()));
        let Some((stamp, folder)) = from.filter(|_| shown) else {
            super::preview::publish(&self.ctx, None);
            return;
        };
        if let Some(p) = self.ghost_fixed.clone() {
            super::preview::publish(&self.ctx, Some(p));
            return;
        }
        if self.ghost.as_ref().is_none_or(|(pin, g, _)| *pin != self.ghost_pin || *g != stamp) {
            let f = self.stack_from.as_ref().expect("checked above");
            let mods = self.game_mods(&folder, &f.map, &f.enabled);
            let rows = ob_studio::changes::map::Game::new(&mods).this_mod(&folder);
            let made = self.ghost_pin.as_ref().and_then(|(k, key)| {
                rows.iter().find(|r| r.kind == k.as_str() && r.key == *key).and_then(super::preview::of_row)
            });
            self.ghost = Some((self.ghost_pin.clone(), stamp, made.map(std::sync::Arc::new)));
        }
        super::preview::publish(&self.ctx, self.ghost.as_ref().and_then(|g| g.2.clone()));
    }

    /// `--preview N` of a screenshot: Changes' N-th row shown in World or Races with its change drawn.
    pub fn preview_row(&mut self, i: usize) -> Result<(), String> {
        let folder = self.open_mod().map(|m| m.folder.clone()).ok_or("--preview needs a mod open")?;
        self.workspace(Workspace::Changes);
        self.changes.focus = i.min(self.changes.lines().len().saturating_sub(1));
        let a = self.changes.focused_address().ok_or(format!("{folder} has no row {i} to show"))?;
        let a = Address::parse(&a).map_err(|e| e.to_string())?;
        self.show_change(&a)
    }

    /// A Changes row's Show: the item's place in World or Races, with its change drawn against the original there
    /// when it has one (the item is pinned; Hide in the view's strip lets go).
    pub(super) fn show_change(&mut self, a: &Address) -> Result<(), String> {
        let item = match &a.target {
            Target::Item { kind, key, .. } if kind == map::PLACEMENT || kind == map::RACE => self
                .changes
                .focused_item()
                .filter(|(k, i)| k == kind && *i == key.join("/") && self.changes.focused_preview().is_some()),
            _ => None,
        };
        // A history step or a version compare is a fixed pair of states (the race's route before and after: a race
        // has no original of its own otherwise): its preview is kept as it was shown.
        let fixed = (!matches!(self.changes.mode, changes::Mode::ThisMod | changes::Mode::Clashes) && item.is_some())
            .then(|| self.changes.focused_preview().map(std::sync::Arc::new))
            .flatten();
        let r = self.go(a);
        self.ghost_pin = item;
        self.ghost_fixed = fixed;
        self.ghost = None;
        r
    }

    /// The value whose stack the focus is on: the Changes row, the Data cell, or the selected prop's first value
    /// that other mods change (None: this value has no stack).
    pub(super) fn focused_stack(&self) -> Option<super::stack::Key> {
        let (kind, key, field) = match self.nav.workspace {
            Workspace::Changes => {
                let (k, i, f, _) = self.changes.focused_stack()?;
                (k, i, f)
            }
            Workspace::Data => {
                let (k, i, f, _) = self.data.focused_stack()?;
                (k, i, f)
            }
            _ => {
                let s = self.editor.as_ref()?.app.state.as_ref().filter(|_| self.editing())?;
                let r = s.session.world.placement_ref(&s.session.region, *s.selection.first()?)?;
                let key = ob_assets::mod_packs::placement_key(&r);
                let (f, _) = self.stack.first_of(ob_studio::changes::map::PLACEMENT, &key)?;
                (ob_studio::changes::map::PLACEMENT.to_string(), key, f.to_string())
            }
        };
        Some(super::stack::Key { kind, key, field })
    }

    /// A Stack chip was used (or Show the stack): the value's rows on the Changes page, in Clashes, the value
    /// focused.
    pub(super) fn show_stack(&mut self, k: &super::stack::Key) {
        self.workspace(Workspace::Changes);
        if !self.changes.focus_value(&k.kind, &k.key, &k.field) {
            self.verdict = Some(words::t(words::CHANGES_HAS_NO_ENTRY_FOR_THAT).into());
        }
    }

    /// The open mod's region's neighbourhoods (World and Races only).
    pub(super) fn hoods(&self) -> Vec<Place> {
        if !self.editing() {
            return vec![];
        }
        self.editor.as_ref().and_then(|h| h.app.state.as_ref()).map(|s| s.places()).unwrap_or_default()
    }

    /// Find ▸ Places: the editor's view goes to the neighbourhood's centre.
    pub(super) fn go_hood(&mut self, i: usize) {
        let Some(p) = self.hoods().into_iter().nth(i) else { return };
        let c = p.centre();
        if let Some(s) = self.editor.as_mut().and_then(|h| h.app.state.as_mut()) {
            self.verdict = crate::editor::views::go_to(s, &format!("{:.0}, {:.0}", c.x, c.y)).err();
            s.status = format!("Went to {}", p.name);
        }
    }

    /// The names after the workspace in the address bar: the region, the neighbourhood under the camera, then the
    /// selected prop or race.
    pub(super) fn editor_crumbs(&self) -> Vec<String> {
        let Some(s) = self.editor.as_ref().and_then(|h| h.app.state.as_ref()) else { return vec![] };
        if self.nav.workspace.kind() != Kind::Tool {
            return vec![];
        }
        let mut v = vec![s.session.region.clone()];
        v.extend(s.place_name());
        match self.nav.workspace {
            Workspace::Races => {
                if let Some(r) = s.race.and_then(|i| s.session.map.races.get(i)) {
                    v.push(if r.name.is_empty() { r.id.clone() } else { r.name.clone() });
                }
            }
            Workspace::Runs => {
                let shown = self.editor.as_ref().map(|h| h.app.panels.sim.borrow().shown.clone()).unwrap_or_default();
                if !shown.is_empty() {
                    v.push(shown);
                }
            }
            _ => {
                if let Some(&i) = s.selection.first() {
                    let w = &s.session.world;
                    if let Some(p) = w.placements.get(i) {
                        v.push(w.solids.get(p.solid).map_or_else(|| format!("Prop {i}"), |so| so.name.clone()));
                    }
                }
            }
        }
        v
    }

    /// The selected item's address (`ob://<mod>/placement/<region>/<section>/<index>`, `ob://<mod>/race/<mod>:<id>`).
    pub(super) fn editor_address(&self) -> Option<Address> {
        if self.nav.workspace.kind() != Kind::Tool {
            return None;
        }
        let s = self.editor.as_ref()?.app.state.as_ref()?;
        let pack = s.session.folder.as_str();
        match self.nav.workspace {
            Workspace::Races => {
                let r = s.race.and_then(|i| s.session.map.races.get(i))?;
                Some(Address::item(pack, "race", &[&format!("{pack}:{}", r.id)]))
            }
            Workspace::Runs => None,
            _ => {
                let i = *s.selection.first()?;
                let (sec, n) = s.session.world.original_key(i)?;
                Some(Address::item(pack, "placement", &[&s.session.region, &sec.to_string(), &n.to_string()]))
            }
        }
    }

    /// Show the item `a` names in the editor (its workspace already chosen). Err: why not.
    pub(super) fn editor_go(&mut self, a: &Address) -> Result<(), String> {
        let Target::Item { kind, key, .. } = &a.target else { return Ok(()) };
        self.sync_editor();
        let Some(h) = self.editor.as_mut() else { return Ok(()) };
        let Some(s) = h.app.state.as_mut() else { return Err(words::t(words::THE_MOD_IS_NOT_OPEN_IN).into()) };
        match kind.as_str() {
            "placement" | "prop" => {
                let (region, i) = match key.as_slice() {
                    // Changes' own keys: an original placement as the mod names it (region, section, solid, place,
                    // which of those), a prop the mod added (region, mod:id).
                    [region, _, _, _, _] => {
                        let at = super::preview::prop_ref(&key.join("/")).and_then(|r| s.session.world.find_placement(&r));
                        (region, at)
                    }
                    [region, added] => {
                        let id = added.split_once(':').map_or("", |(_, id)| id);
                        (region, s.session.world.map_overlay.placement_of_add(&s.session.folder, id))
                    }
                    [region, sec, n] => {
                        let at = match (sec.parse::<u32>(), n.parse::<u32>()) {
                            (Ok(sec), Ok(n)) => s.session.world.original_placement(sec, n),
                            _ => return Err(words::t(words::A_PROP_S_ADDRESS_IS_REGION).into()),
                        };
                        (region, at)
                    }
                    _ => return Err(words::t(words::A_PROP_S_ADDRESS_IS_REGION).into()),
                };
                if !region.eq_ignore_ascii_case(&s.session.region) {
                    return Err(format!("This mod is open on {}, not {region}", s.session.region));
                }
                let i = i.ok_or(words::t(words::NO_SUCH_PROP_IN_THIS_REGION))?;
                s.selection = vec![i];
                s.mode = Mode::Props;
                menu::post(&self.ctx, menu::Command::FrameSelection);
                Ok(())
            }
            "road" => {
                let [region, item] = key.as_slice() else { return Err(words::t(words::NO_SUCH_ROAD).into()) };
                if !region.eq_ignore_ascii_case(&s.session.region) {
                    return Err(format!("This mod is open on {}, not {region}", s.session.region));
                }
                if crate::editor::road_edit::go(s, item) { Ok(()) } else { Err(words::t(words::NO_SUCH_ROAD).into()) }
            }
            "race" => {
                let id = key.first().and_then(|k| k.split_once(':')).map(|(_, id)| id).unwrap_or_default();
                let i = s.session.map.races.iter().position(|r| r.id == id).ok_or(words::t(words::NO_SUCH_RACE_IN_THIS_MOD))?;
                s.race = Some(i);
                s.point = None;
                s.mode = Mode::Races;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// The editor's history: true when it did something (saved, took in another program's step).
    pub fn tick(&mut self, now: Instant) -> bool {
        match self.editor.as_mut() {
            Some(h) if h.app.next_tick() <= now => h.app.tick(now),
            _ => false,
        }
    }

    /// When [`Studio::tick`] wants to run next.
    pub fn next_tick(&self) -> Option<Instant> {
        self.editor.as_ref().filter(|h| h.app.state.is_some()).map(|h| h.app.next_tick())
    }

    /// The window's close button: typed text is kept or asked about, then the editor saves (and asks only when that
    /// fails). True: close now.
    pub fn close_requested(&mut self) -> bool {
        if !self.may_close() {
            return false;
        }
        match self.editor.as_mut() {
            Some(h) => h.app.close_requested(),
            None => true,
        }
    }

    /// Render the editor's view (before egui draws the frame), while it shows.
    pub fn render_view(&mut self, gpu: &Gpu, egui_r: &mut egui_wgpu::Renderer, encoder: &mut wgpu::CommandEncoder) {
        if self.editing()
            && let Some(h) = self.editor.as_mut()
        {
            h.app.render_view(gpu, egui_r, encoder);
        } else if self.nav.workspace == Workspace::Bench {
            // The Bench's cars: the game's own models, drawn for the pictures the page asked for this frame.
            let root = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone();
            self.bench_stage.set_root(root);
            let wants = std::mem::take(&mut self.bench.wants);
            self.bench_stage.render(gpu, egui_r, encoder, &wants);
            self.bench.pictures = [self.bench_stage.picture(0), self.bench_stage.picture(1)];
            if self.bench_stage.busy {
                self.ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        } else if self.nav.workspace == Workspace::Browser
            && let Some(h) = self.editor.as_mut()
        {
            // The Browser's model pictures, drawn by the prop browser's renderer (a few a frame).
            h.app.build_thumbs(gpu);
        }
    }

    /// The Bench shows and a car's model is still loading or its picture not yet drawn (a `--shot` waits for it).
    pub fn bench_pictures_pending(&self) -> bool {
        self.nav.workspace == Workspace::Bench
            && (self.bench_stage.busy || self.bench.shown.iter().take(self.bench.wanted_slots()).any(|s| !s))
    }

    /// The Browser shows and the prop pictures it asked for are not all drawn yet (a `--shot` waits for them).
    pub fn browser_pictures_pending(&self) -> bool {
        self.nav.workspace == Workspace::Browser
            && self.editor.as_ref().is_some_and(|h| h.app.panels.browser.borrow().thumbs.pending() > 0)
    }

    /// The editor's toolbar in the toolbar row.
    pub(super) fn editor_toolbar(&mut self, ui: &mut egui::Ui, tb: Rect) {
        let Some(app) = self.editor_app() else { return };
        ui.scope_builder(UiBuilder::new().max_rect(tb.shrink2(vec2(8.0, 0.0))), |ui| {
            ui.set_clip_rect(tb);
            app.toolbar_ui(ui);
        });
    }

    /// The mod's tree in the left panel (under Studio's tab strip).
    pub(super) fn editor_tree(&mut self, ui: &mut egui::Ui, r: Rect) {
        let Some(app) = self.editor_app() else { return };
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            ui.set_clip_rect(r);
            app.tree_ui(ui, false);
        });
    }

    /// The Runs workspace's list in the left panel.
    pub(super) fn runs_left(&mut self, ui: &mut egui::Ui, r: Rect) {
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        let Some(h) = self.editor.as_ref() else { return };
        let sim = h.app.panels.sim.clone();
        let dir = ob_studio::runs::library::dir(&self.maps, &folder);
        // A run the Simulate button just kept is in the list at once.
        if sim.borrow().running() {
            self.runs.changed();
        }
        self.runs.ui(ui, r, &sim, &dir);
    }

    /// The selection's properties in the Inspector.
    pub(super) fn editor_inspector(&mut self, ui: &mut egui::Ui, r: Rect) {
        let Some(app) = self.editor_app() else { return };
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            ui.set_clip_rect(r);
            app.properties_ui(ui);
        });
    }

    /// The editor's bottom tabs after Studio's own (key, title); the editor's Log is Studio's.
    pub(super) fn editor_tabs(&self) -> Vec<(&'static str, &'static str)> {
        match self.editor.as_ref() {
            Some(h) if self.editing() => {
                let ws = self.nav.workspace;
                let runs = ws == Workspace::Runs;
                // World: the props' tabs (no Simulate); Races: the race's (no Prop browser).
                let mut v: Vec<_> = h
                    .app
                    .tab_titles()
                    .into_iter()
                    .filter(|t| t.0 != "log" && (runs || !matches!(t.0, "telemetry" | "performance" | "difference")))
                    .filter(|t| !(ws == Workspace::World && t.0 == crate::editor::sim::TAB))
                    .filter(|t| !(ws == Workspace::Races && t.0 == "browser"))
                    .filter(|t| !(ws == Workspace::World && t.0 == crate::editor::race_strip::TAB))
                    .collect();
                // Runs: its own tabs first (Telemetry, Performance, Difference), so the tab strip's room is not
                // spent before them.
                if runs {
                    v.sort_by_key(|t| ["telemetry", "performance", "difference"].iter().position(|k| *k == t.0).unwrap_or(3));
                }
                v
            }
            _ => vec![],
        }
    }

    /// The editor's tab `key` was picked in the bottom dock.
    pub fn editor_pick_tab(&mut self, key: &'static str) {
        if let Some(h) = self.editor.as_mut() {
            h.app.tab = key;
            h.seen_tab = key;
        }
    }

    /// The editor's tab shown: its key.
    pub(super) fn editor_tab(&self) -> Option<&'static str> {
        self.editor.as_ref().map(|h| h.app.tab)
    }

    /// A bottom tab's body: the editor's tab, its log, or its problems.
    pub(super) fn editor_bottom(&mut self, ui: &mut egui::Ui, r: Rect, what: EditorBody) {
        let time = if self.fixed_clock { 0.15 } else { self.ctx.input(|i| i.time as f32) };
        // The points of the mod's ready list the map checks do not cover (its name, its textures), counted with them.
        let more = self.mod_page.other_problems().into_iter().map(|(level, text)| crate::editor::state::Issue {
            level,
            text,
            race: None,
            at: None,
            prop: None,
            wall: None,
            point: None,
        });
        let Some(app) = self.editor_app() else { return };
        match what {
            EditorBody::Tab => {
                ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
                    ui.set_clip_rect(r);
                    app.tab_ui(ui);
                });
            }
            EditorBody::Log => {
                let saved = app.tab;
                app.tab = "log";
                ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
                    ui.set_clip_rect(r);
                    app.tab_ui(ui);
                });
                app.tab = saved;
            }
            EditorBody::Problems => {
                let t = tokens();
                let p = ui.painter().with_clip_rect(r);
                let mut issues = app.state.as_ref().map(|s| s.session.issues.clone()).unwrap_or_default();
                issues.extend(more);
                let mut y = r.top() + 14.0;
                if issues.is_empty() {
                    draw::lamp(&p, pos2(r.left() + 8.0, y), 10.0, Mark::Ok, 0.0);
                    p.text(
                        pos2(r.left() + 24.0, y),
                        Align2::LEFT_CENTER,
                        super::words::t(words::NO_PROBLEMS),
                        font("body", 15.0),
                        rgb(t.ink),
                    );
                }
                // Each finding with Show, the Validation tab's action (Tab and the arrows reach it, Enter or A takes it);
                // a long list scrolls, a long line ends in an ellipsis.
                let mut shown: Option<usize> = None;
                ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
                    ui.set_clip_rect(r);
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(
                        ui,
                        32.0,
                        issues.len(),
                        |ui, range| {
                            for n in range {
                                let i = &issues[n];
                                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), egui::Sense::hover());
                                let (left, y) = (row.left(), row.center().y);
                                let p = ui.painter();
                                let mark = match i.level {
                                    Level::Error => Mark::Error,
                                    Level::Warning => Mark::Warn,
                                    _ => Mark::Info,
                                };
                                draw::lamp(p, pos2(left + 8.0, y), 10.0, mark, time);
                                let button_w = if i.shows() { 72.0 } else { 0.0 };
                                let text_w = row.width() - 24.0 - button_w - 16.0;
                                let mut job = egui::text::LayoutJob::simple_singleline(
                                    i.text.clone(),
                                    font("body", 15.0),
                                    rgb(t.ink),
                                );
                                job.wrap = egui::text::TextWrapping::truncate_at_width(text_w.max(40.0));
                                let galley = ui.fonts_mut(|f| f.layout_job(job));
                                p.galley(pos2(left + 24.0, y - galley.size().y / 2.0), galley, rgb(t.ink));
                                if i.shows() {
                                    let b = Rect::from_center_size(
                                        pos2(row.right() - button_w / 2.0 - 4.0, y),
                                        vec2(button_w, 26.0),
                                    );
                                    if ui.put(b, egui::Button::new(super::words::t(words::SHOW))).clicked() {
                                        shown = Some(n);
                                    }
                                }
                                ui.painter().line_segment(
                                    [pos2(left, row.bottom()), pos2(row.right(), row.bottom())],
                                    Stroke::new(1.0, draw::rule()),
                                );
                            }
                        },
                    );
                });
                if let (Some(n), Some(st)) = (shown, app.state.as_mut()) {
                    crate::editor::validate::show_issue(st, &issues[n]);
                }
            }
        }
    }

    /// The view: the strips over it (the game window, read-only), the editor's view, the hint line under it.
    pub(super) fn editor_view(&mut self, ui: &mut egui::Ui, l: &Layout) {
        self.editor_view_in(ui, l.view, l.drawer);
    }

    /// The editor's view in `area` (the window's view area, or a pop-out's body); `covered`: the drawer over it.
    pub(super) fn editor_view_in(&mut self, ui: &mut egui::Ui, area: Rect, covered: Option<Rect>) {
        let ctx = self.ctx.clone();
        let Some(app) = self.editor_app() else { return };
        // The mod's checks run every frame the editor is open (not only while Races or Validation is drawn), so the
        // status bar and the Problems dock count what they found, the placement run a few objects at a time.
        if let Some(st) = app.state.as_mut() {
            app.panels.races.borrow_mut().update(st);
        }
        let mut view = area;
        let strip_r = |v: Rect| Rect::from_min_size(v.min, vec2(v.width(), STRIP_H));
        let fill = app::strip_frame().fill;
        if let Some(words) = crate::editor::testplay::strip(&ctx) {
            let r = strip_r(view);
            ui.painter().rect_filled(r, 0.0, fill);
            ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(vec2(10.0, 0.0))), |ui| app::game_strip(ui, &words));
            view.min.y += STRIP_H;
        }
        if let Some(text) = app.read_only() {
            let r = strip_r(view);
            ui.painter().rect_filled(r, 0.0, fill);
            let mut retry = false;
            ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(vec2(10.0, 0.0))), |ui| {
                retry = app::read_only_strip(ui, &text);
            });
            if retry {
                app.retry_write();
            }
            view.min.y += STRIP_H;
        }
        let mut hide = false;
        if let Some(p) = super::preview::published(&ctx) {
            let r = strip_r(view);
            ui.painter().rect_filled(r, 0.0, fill);
            let text = super::preview::strip_words(&p);
            ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(vec2(10.0, 0.0))), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.colored_label(rgb(tokens().lime), egui::RichText::new(text).font(font(crate::editor::theme::SEMI, 13.0)));
                    hide = ui.button(words::t(words::HIDE)).clicked();
                });
            });
            view.min.y += STRIP_H;
        }
        if app.layout.hint {
            let r = Rect::from_min_size(pos2(view.left(), view.bottom() - STRIP_H), vec2(view.width(), STRIP_H));
            ui.painter().rect_filled(r, 0.0, fill);
            ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(vec2(10.0, 0.0))), |ui| app.hint_ui(ui));
            view.max.y -= STRIP_H;
        }
        ui.painter().rect_filled(view, 0.0, draw::page_fill());
        ui.scope_builder(UiBuilder::new().max_rect(view), |ui| {
            ui.set_clip_rect(view);
            app.covered = covered;
            app.view_ui(ui);
        });
        if hide {
            self.ghost_pin = None;
            self.ghost_fixed = None;
        }
    }
}

/// What a bottom tab of the editor shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorBody {
    /// The editor's own tab (`App::tab`).
    Tab,
    Log,
    Problems,
}
