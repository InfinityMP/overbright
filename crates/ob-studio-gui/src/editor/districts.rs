//! The districts layer of the World view (View ▸ Districts; docs/modding/map-editor.md, "Districts"): the thirteen
//! neighbourhoods of Bayview's free roam drawn as outlines over the view, each named as the game names it. A click on a
//! name (in the view, or on its row in the tree's Districts branch, which the keyboard and the pad reach like any row)
//! selects the district and opens its panel in the Properties column.
//!
//! Editing (#183): the selected district's corners are round handles and the middles of its edges small ones. A drag of
//! a corner moves it over the ground, a drag of a middle makes a new corner there; Esc puts it back, and the release is
//! one step of the mod's history that writes `records/district.toml`, so Ctrl+Z takes it back like any other step. The
//! panel has the same by numbers, the name, the way back to the game's own and the way into the district's Data row.
//! What is worth saying about the edited districts (an outline that crosses itself, ground two districts share, ground
//! that is in none any more) shows in the panel while a corner is dragged and in the Problems list after it. What a
//! district is, what reads it and the checks: [`ob_studio::districts`].

use std::collections::BTreeMap;

use egui::{Pos2, Rect, RichText, Stroke, Ui};
use glam::{Vec2, Vec3};
use ob_asset_format::districts::{DISTRICT, MAX_CORNERS, MIN_CORNERS, NAMES};
use ob_asset_format::records::File;
use ob_look::theme::THEME_A;
use ob_studio::districts::{self, District, rounded};
use ob_studio::history::{self, Outcome};
use ob_studio::places::DataRow;
use ob_studio::validate::Check;

use super::collision::Proj;
use super::overlay::{colour, label2d};
use super::places::{Ask, ground_at};
use super::state::EditorState;

/// The corner handles' radius, the middle handles', and how far the pointer must go before a press is a drag, in points.
const R: f32 = 6.0;
const R_MIDDLE: f32 = 4.0;
const DRAG_START: f32 = 4.0;

/// A handle of the selected district's outline: a corner, or the middle of the edge after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle {
    pub corner: usize,
    pub middle: bool,
}

/// A corner being dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub district: usize,
    pub handle: Handle,
    /// Corner minus pointer on the ground at the press.
    grab: Vec2,
    /// Where the corner stands now.
    pub now: Vec2,
}

/// The layer's state (view state, never in the mod).
#[derive(Default)]
pub struct Layer {
    pub on: bool,
    /// The game's own districts.
    items: Option<Result<Vec<District>, String>>,
    /// The districts as the mod (and a drag under way) has them, and what is worth saying about them.
    now: Vec<District>,
    found: Vec<Check>,
    /// The selected district (an index into [`Layer::districts`]).
    pub selected: Option<usize>,
    /// The mod's `records/district.toml` as its history has it (None: not read yet), and the text it was read from.
    overlay: Option<File>,
    seen: Option<Option<String>>,
    /// Why that file does not read (the layer then edits nothing).
    pub overlay_problem: Option<String>,
    /// A press on a handle waiting to become a drag, and where the pointer went down.
    press: Option<(Handle, Pos2)>,
    /// A drag under way.
    pub drag: Option<Drag>,
    /// What the window takes next frame.
    pub ask: Option<Ask>,
}

impl Layer {
    /// Read the districts on first use (they exist only in free roam's region).
    pub fn ensure(&mut self, root: &std::path::Path, region: &str) {
        if self.items.is_none() {
            self.items = Some(if region.eq_ignore_ascii_case(ob_studio::places::REGION) {
                Ok(districts::load(root))
            } else {
                Err(format!(
                    "The districts are in free roam's region ({}); this mod is on {region}",
                    ob_studio::places::REGION
                ))
            });
            self.refresh();
        }
    }

    /// Take these districts as the layer's (what a test or another source reads).
    pub fn feed(&mut self, districts: Vec<District>) {
        self.items = Some(Ok(districts));
        self.refresh();
    }

    /// Forget what was read (another mod, another region).
    pub fn reset(&mut self) {
        *self = Layer { on: self.on, ..Layer::default() };
    }

    /// The overlay (an empty one when the mod has none).
    pub fn file(&self) -> File {
        self.overlay.clone().unwrap_or_else(|| File::new(DISTRICT))
    }

    /// The overlay with the drag under way on it; None when the drag's result is refused.
    fn file_now(&self) -> Option<File> {
        let file = self.file();
        let Some(d) = self.drag else { return Some(file) };
        let own = self.originals().get(d.district)?;
        let to = rounded(d.now);
        match d.handle.middle {
            true => own.plan_insert(&file, d.handle.corner, Some(to)).ok(),
            false => own.plan_move(&file, d.handle.corner, to).ok(),
        }
    }

    /// Work out the districts and the findings again.
    fn refresh(&mut self) {
        let Some(file) = self.file_now() else { return };
        self.now = self.originals().iter().map(|d| d.with(&file)).collect();
        self.found = districts::checks(self.originals(), &file);
    }

    /// Take the overlay text the mod's history holds now (None: no such file); it is read again only when it changed.
    pub fn sync_overlay(&mut self, text: Option<&str>) {
        let now = text.map(String::from);
        if self.seen.as_ref() == Some(&now) {
            return;
        }
        self.seen = Some(now);
        (self.overlay, self.overlay_problem) = match districts::read_overlay(text.unwrap_or_default()) {
            Ok(f) => (Some(f), None),
            Err(e) => (None, Some(format!("{}: {e}", districts::FILE))),
        };
        self.refresh();
    }

    /// The game's own districts.
    pub fn originals(&self) -> &[District] {
        match &self.items {
            Some(Ok(v)) => v,
            _ => &[],
        }
    }

    /// The districts as the mod has them.
    pub fn districts(&self) -> &[District] {
        &self.now
    }

    /// What is worth saying about the edited districts (a mod that edits none: nothing).
    pub fn found(&self) -> &[Check] {
        &self.found
    }

    /// Why there are no districts.
    pub fn problem(&self) -> Option<&str> {
        match &self.items {
            Some(Err(e)) => Some(e),
            _ => None,
        }
    }

    /// Select district `i` (None: nothing).
    fn pick(&mut self, i: usize) {
        self.on = true;
        self.selected = Some(i);
    }
}

/// Take the overlay the mod's history holds now into the layer.
pub fn sync(s: &mut EditorState) {
    let text = s.session.history.as_ref().and_then(|h| h.doc(districts::FILE)).map(String::from);
    s.districts.sync_overlay(text.as_deref());
}

/// The findings of the districts the mod edits, for the Problems list: a mod that edits none reads nothing.
pub fn findings(s: &EditorState) -> Vec<Check> {
    let Some(text) = s.session.history.as_ref().and_then(|h| h.doc(districts::FILE)) else { return Vec::new() };
    let Ok(file) = districts::read_overlay(text) else { return Vec::new() };
    if file.entries.is_empty() || !s.session.region.eq_ignore_ascii_case(ob_studio::places::REGION) {
        return Vec::new();
    }
    match s.districts.originals() {
        [] => districts::checks(&districts::load(&s.root), &file),
        own => districts::checks(own, &file),
    }
}

/// `file` as one step of the mod's history, named `label` (an undo step like any other; Ctrl+Z takes it back).
pub fn write(s: &mut EditorState, label: &str, file: &File) -> Result<(), String> {
    if *file == s.districts.file() {
        return Ok(());
    }
    let Some(h) = s.session.history.as_mut() else {
        return Err("Editing a district needs the mod's history: open the mod from Studio".into());
    };
    let docs = BTreeMap::from([(districts::FILE.to_string(), Some(ob_studio::records::write(file)))]);
    match h.transact(history::STUDIO, label, None, &docs, None) {
        Ok(Outcome::Made(_) | Outcome::Unchanged) => {}
        Ok(Outcome::Refused(why)) => return Err(why),
        Ok(o) => return Err(format!("{o:?}")),
        Err(e) => return Err(e.to_string()),
    }
    s.status = label.to_string();
    s.session.sync();
    sync(s);
    Ok(())
}

/// A planned edit into the history; a refused one says why in the status bar.
fn commit(s: &mut EditorState, label: &str, plan: Result<File, String>) {
    if let Err(e) = plan.and_then(|f| write(s, label, &f)) {
        s.status = e;
    }
}

/// Whether the mod can edit the districts here.
fn editable(s: &EditorState) -> bool {
    s.session.history.is_some() && s.districts.overlay_problem.is_none()
}

/// Put the drag's result into the history: one step.
fn finish_drag(s: &mut EditorState) {
    let Some(d) = s.districts.drag else { return };
    let plan = s.districts.file_now().ok_or_else(|| "The corner cannot go there".to_string());
    let label = s.districts.originals().get(d.district).map(|o| {
        let what = if d.handle.middle { "a corner after" } else { "corner" };
        districts::step_label(o, &format!("{what} {} by dragging", d.handle.corner + 1))
    });
    s.districts.drag = None;
    commit(s, &label.unwrap_or_default(), plan);
    s.districts.refresh();
}

/// The screen points of a district's outline, closed; None where a point is behind the camera.
fn screen(d: &District, proj: &Proj) -> Vec<Option<Pos2>> {
    d.outline.iter().map(|p| proj.at(Vec3::new(p.x, p.y, d.z))).collect()
}

/// Where the handles of the selected district are on screen: its corners, then the middles of its edges (none of those
/// while the outline has all the corners the game reads, or a corner is dragged).
pub fn handles_at(layer: &Layer, proj: &Proj) -> Vec<(Handle, Pos2)> {
    let Some(d) = layer.selected.and_then(|i| layer.districts().get(i)) else { return Vec::new() };
    let n = d.outline.len();
    let at = |p: Vec2| proj.at(p.extend(d.z));
    let middles = if n < MAX_CORNERS && layer.drag.is_none() { n } else { 0 };
    let corner = |k: usize| Some((Handle { corner: k, middle: false }, at(d.outline[k])?));
    let middle =
        |k: usize| Some((Handle { corner: k, middle: true }, at((d.outline[k] + d.outline[(k + 1) % n]) * 0.5)?));
    (0..n).filter_map(corner).chain((0..middles).filter_map(middle)).collect()
}

/// Draw the selected district's handles and take a press on one. Whether the pointer is the handles' now.
fn handles(
    s: &mut EditorState,
    ctx: &egui::Context,
    painter: &egui::Painter,
    proj: &Proj,
    rect: Rect,
    hover: Option<Pos2>,
) -> bool {
    if !editable(s) {
        return false;
    }
    let list: Vec<(Handle, Pos2)> = handles_at(&s.districts, proj).into_iter().filter(|h| rect.contains(h.1)).collect();
    let under = hover.and_then(|p| {
        // A corner wins over a middle that lies on it.
        let near = |m: bool| {
            list.iter()
                .filter(|h| h.0.middle == m && h.1.distance(p) <= R + 3.0)
                .min_by(|a, b| a.1.distance(p).total_cmp(&b.1.distance(p)))
                .map(|h| h.0)
        };
        near(false).or_else(|| near(true))
    });
    let dragged = s.districts.drag.map(|d| d.handle.corner + usize::from(d.handle.middle));
    for (h, at) in &list {
        let hot = under == Some(*h) || (!h.middle && dragged == Some(h.corner));
        let r = if h.middle { R_MIDDLE } else { R } + if hot { 2.0 } else { 0.0 };
        painter.circle_filled(*at, r + 1.5, colour::SHADOW);
        painter.circle(
            *at,
            r,
            if h.middle { colour::SHADOW } else { colour::SELECT },
            Stroke::new(1.5, if hot { colour::INK } else { colour::SELECT }),
        );
    }
    let (pressed, down, pointer) =
        ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.interact_pos()));
    if let Some((h, from)) = s.districts.press {
        if !down {
            s.districts.press = None;
        } else if pointer.is_some_and(|p| p.distance(from) > DRAG_START) {
            s.districts.press = None;
            let Some(i) = s.districts.selected else { return true };
            let Some((o, z)) = s.districts.districts().get(i).map(|d| (d.outline.clone(), d.z)) else { return true };
            let at = if h.middle { (o[h.corner] + o[(h.corner + 1) % o.len()]) * 0.5 } else { o[h.corner] };
            if let Some(g) = ground_at(s, ctx, rect, from, z) {
                s.districts.drag = Some(Drag { district: i, handle: h, grab: at - g, now: at });
            }
        }
        ctx.request_repaint();
        return true;
    }
    if let Some(h) = under.filter(|_| pressed && s.districts.drag.is_none()) {
        s.districts.press = pointer.map(|p| (h, p));
    }
    under.is_some()
}

/// A drag under way: the corner follows the pointer; Esc puts it back, the release is the step.
fn drag(s: &mut EditorState, ctx: &egui::Context, rect: Rect) -> bool {
    let Some(d) = s.districts.drag else { return false };
    let (pointer, released, down) =
        ctx.input(|i| (i.pointer.interact_pos(), i.pointer.primary_released(), i.pointer.primary_down()));
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        s.districts.drag = None;
        s.districts.refresh();
        s.status = crate::studio::words::t(crate::studio::words::DRAG_CANCELLED).into();
    } else {
        let z = s.districts.originals().get(d.district).map_or(0.0, |o| o.z);
        if let Some(now) =
            pointer.and_then(|at| ground_at(s, ctx, rect, at, z)).map(|g| g + d.grab).filter(|n| *n != d.now)
        {
            s.districts.drag = Some(Drag { now, ..d });
            s.districts.refresh();
        }
        if released || !down {
            finish_drag(s);
        }
    }
    ctx.request_repaint();
    true
}

/// The layer over the view.
pub struct DistrictsOverlay;

impl super::app::Overlay for DistrictsOverlay {
    fn overlay(&mut self, s: &mut EditorState, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) -> bool {
        if !s.districts.on {
            return false;
        }
        let (root, region) = (s.root.clone(), s.session.region.clone());
        s.districts.ensure(&root, &region);
        sync(s);
        let Some(proj) = Proj::of(s, ctx, rect) else { return false };
        let mut taken = drag(s, ctx, rect);
        let hover = ctx.input(|i| i.pointer.hover_pos()).filter(|p| rect.intersect(painter.clip_rect()).contains(*p));
        let free = hover.is_some_and(|p| ctx.layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background));
        let mut late = Vec::new();
        for (i, d) in s.districts.districts().iter().enumerate() {
            let chosen = s.districts.selected == Some(i);
            let pts = screen(d, &proj);
            let line = |w: f32, c: egui::Color32| {
                for k in 0..pts.len() {
                    if let (Some(a), Some(b)) = (pts[k], pts[(k + 1) % pts.len()]) {
                        painter.line_segment([a, b], Stroke::new(w, c));
                    }
                }
            };
            // A dark rim under the line so it reads on bright ground, then the line.
            line(if chosen { 4.5 } else { 3.5 }, colour::SHADOW);
            line(if chosen { 2.5 } else { 1.5 }, if chosen { colour::SELECT } else { colour::WARN });
            if let Some(at) = proj.at(Vec3::new(d.centre.x, d.centre.y, d.z)).filter(|a| rect.expand(40.0).contains(*a))
            {
                late.push((i, at, d.name.replace('_', " "), chosen));
            }
        }
        taken |= handles(s, ctx, painter, &proj, rect, hover.filter(|_| free));
        for (i, at, name, chosen) in late {
            label2d(painter, at, &name, if chosen { colour::SELECT } else { colour::INK });
            // The name's pill is the click target (the outlines are too large to take clicks from the props).
            let w = painter.layout_no_wrap(name.clone(), egui::FontId::proportional(13.0), colour::INK).size().x;
            let pill = Rect::from_center_size(at, egui::vec2(w + 12.0, 20.0));
            if free && !taken && hover.is_some_and(|h| pill.contains(h)) {
                taken = true;
                if ctx.input(|i| i.pointer.primary_clicked()) {
                    s.districts.selected = Some(i);
                    ctx.request_repaint();
                }
            }
        }
        if let Some(e) = s.districts.problem().or(s.districts.overlay_problem.as_deref()) {
            label2d(painter, rect.center_bottom() - egui::vec2(0.0, 40.0), e, colour::WARN);
        }
        taken
    }
}

/// The tree's Districts branch: a header with the count and a row per district; the small button frames it in the view.
pub struct TreeDistricts;

impl super::state::Panel for TreeDistricts {
    fn ui(&mut self, s: &mut EditorState, ui: &mut Ui) {
        let total = s.districts.districts().len();
        let title = if total > 0 { format!("Districts  ·  {total}") } else { "Districts".to_string() };
        egui::CollapsingHeader::new(RichText::new(title).color(super::props::colour(THEME_A.ink)))
            .id_salt("tree-districts")
            .default_open(false)
            .show(ui, |ui| {
                let (root, region) = (s.root.clone(), s.session.region.clone());
                s.districts.ensure(&root, &region);
                sync(s);
                if let Some(e) = s.districts.problem() {
                    ui.label(RichText::new(e).small().color(super::props::colour(THEME_A.dim)));
                    return;
                }
                let (mut pick, mut go) = (None, None);
                for (i, d) in s.districts.districts().iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(s.districts.selected == Some(i), d.name.replace('_', " ")).clicked() {
                            pick = Some(i);
                        }
                        if ui.small_button("Show").on_hover_text("Fly the view to this district").clicked() {
                            go = Some(i);
                        }
                    });
                }
                if let Some(i) = pick {
                    s.districts.pick(i);
                }
                if let Some(i) = go {
                    s.districts.pick(i);
                    let c: Vec2 = s.districts.districts()[i].centre;
                    s.goal = Some(super::views::Goal::At(c));
                }
            });
    }
}

/// What the panel says about the outline, under the corners.
pub const OUTLINE_NOTE: &str = "Drag a corner in the view, or the middle of an edge to add one. Where two districts share ground, the game takes the one listed first.";

/// A number the panel is changing now, by corner and axis.
fn live_id(corner: usize, axis: usize) -> egui::Id {
    egui::Id::new(("district-live", corner, axis))
}

/// The selected district's panel in the Properties column: its facts, its name, its corners by number, what is worth
/// saying about the edit, the way back to the game's own and the way into its Data row.
pub struct DistrictsPanel;

impl super::state::Panel for DistrictsPanel {
    fn ui(&mut self, s: &mut EditorState, ui: &mut Ui) {
        if !s.districts.on {
            return;
        }
        sync(s);
        let Some(i) = s.districts.selected else { return };
        let (Some(d), Some(own)) = (s.districts.districts().get(i).cloned(), s.districts.originals().get(i).cloned())
        else {
            return;
        };
        let (ink, dim, lime) =
            (super::props::colour(THEME_A.ink), super::props::colour(THEME_A.dim), super::props::colour(THEME_A.lime));
        ui.separator();
        ui.heading(RichText::new(format!("District: {}", d.name)).italics().color(lime));
        if d.name != d.record {
            ui.label(RichText::new(format!("The game's {}", d.record)).small().color(dim));
        }
        let shape = if d.polygon { format!("{} corners", d.outline.len()) } else { "its ground box".to_string() };
        ui.label(
            RichText::new(format!("{shape} · {:.0} m² · middle at {:.1}, {:.1}", d.area, d.centre.x, d.centre.y))
                .small()
                .color(dim),
        );
        ui.label(RichText::new(d.effect()).color(ink));
        let file = s.districts.file();
        let mut edit: Option<(String, Result<File, String>)> = None;
        ui.add_enabled_ui(editable(s), |ui| {
            let mut name = d.known.then(|| d.name.clone());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Name").color(ink));
                egui::ComboBox::from_id_salt("district-name").selected_text(d.title()).show_ui(ui, |ui| {
                    for n in &NAMES[1..] {
                        ui.selectable_value(&mut name, Some(n.to_string()), n.replace('_', " "));
                    }
                    ui.selectable_value(&mut name, None, "No name");
                });
            });
            let picked = name.as_deref().unwrap_or(NAMES[0]);
            if picked != if d.known { d.name.as_str() } else { NAMES[0] } {
                edit = Some((districts::step_label(&own, &format!("name {picked}")), own.plan_name(&file, picked)));
            }
            if ui.add_enabled(own.edited(&file), egui::Button::new("Back to the game's own")).clicked() {
                edit = Some((districts::step_label(&own, "back to the game's"), Ok(own.plan_reset(&file))));
            }
        });
        if ui.button("Open its row in Data").clicked() {
            s.districts.ask = Some(Ask::Data(DataRow { kind: DISTRICT, row: own.record.clone() }));
        }
        for c in s.districts.found() {
            ui.horizontal_wrapped(|ui| {
                super::validate::mark(ui, c);
                ui.label(RichText::new(&c.text).small().color(ink));
            });
        }
        ui.add_enabled_ui(editable(s), |ui| {
            let n = d.outline.len();
            egui::Grid::new("district-corners").num_columns(4).spacing([6.0, 4.0]).show(ui, |ui| {
                for (k, p) in d.outline.iter().enumerate() {
                    ui.label(RichText::new(format!("{}", k + 1)).color(ink));
                    let mut to = *p;
                    let mut done = false;
                    for axis in 0..2 {
                        let id = live_id(k, axis);
                        let live = ui.data(|d| d.get_temp::<f32>(id));
                        let mut v = live.unwrap_or(p[axis]);
                        let r = ui
                            .add(egui::DragValue::new(&mut v).speed(0.5).fixed_decimals(1).suffix(" m"))
                            .on_hover_text(if axis == 0 { "Position east" } else { "Position north" });
                        if r.changed() {
                            ui.data_mut(|d| d.insert_temp(id, v));
                        }
                        if (r.changed() && !r.dragged()) || r.drag_stopped() || (live.is_some() && r.lost_focus()) {
                            ui.data_mut(|d| d.remove_temp::<f32>(id));
                            to[axis] = v;
                            done = true;
                        }
                    }
                    if done && to != *p {
                        edit = Some((
                            districts::step_label(&own, &format!("corner {}", k + 1)),
                            own.plan_move(&file, k, rounded(to)),
                        ));
                    }
                    ui.horizontal(|ui| {
                        let add = ui.add_enabled(n < MAX_CORNERS, egui::Button::new("+").small());
                        if add.on_hover_text("Add a corner halfway to the next one").clicked() {
                            edit = Some((
                                districts::step_label(&own, &format!("a corner after {}", k + 1)),
                                own.plan_insert(&file, k, None),
                            ));
                        }
                        let take = ui.add_enabled(n > MIN_CORNERS, egui::Button::new("-").small());
                        if take.on_hover_text("Remove this corner").clicked() {
                            edit = Some((
                                districts::step_label(&own, &format!("without corner {}", k + 1)),
                                own.plan_remove(&file, k),
                            ));
                        }
                    });
                    ui.end_row();
                }
            });
            ui.label(RichText::new(OUTLINE_NOTE).small().color(dim));
        });
        if let Some((label, plan)) = edit {
            commit(s, &label, plan);
        }
    }
}
