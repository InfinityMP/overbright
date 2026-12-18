//! The places layer of the World view (View ▸ Places, P; docs/modding/map-editor.md, "Places"): the shops, the garage,
//! the car lots, the event starts, the hidden cash pickups and the engage tips of Bayview's free roam drawn over the
//! view, each with the name the game's record has, read only. A click on a place (in the view, or on its row in the
//! tree's Places branch, which the keyboard and the pad reach like any row) selects it and opens its row in Studio's
//! Data page; a place whose record has no Data kind says so instead. The Career board's selected event lights the
//! place it starts at. The records and what is read where: [`ob_studio::places`].
//!
//! Moving places (#183): the shops, the garage, the car lots and the event starts can be dragged in the view. A press on
//! one selects it (a click opens nothing: its panel in the Properties column lists its fields and the way into its
//! Data row), a drag moves its icon over the ground, Esc puts it back, and the release is one step of the mod's
//! history that writes `records/place.toml`, so Ctrl+Z takes it back like any other step. The game side reads that
//! overlay ([`ob_assets::frontend::career::places`]). The height, the heading and the GPS point are fields of the
//! panel too, labelled Experimental. For an event start the panel also says why each of its events is open or locked,
//! naming the rule the Career board's check applies.

use std::collections::BTreeMap;

use egui::{Pos2, Rect, RichText, Ui};
use glam::{Vec2, Vec3};
use ob_asset_format::records::File;
use ob_look::theme::THEME_A;
use ob_studio::history::{self, Outcome};
use ob_studio::places::{self, DataRow, Kind, Place};

use super::collision::Proj;
use super::overlay::{colour, label2d, marker2d};
use super::state::EditorState;

/// Marker radius in points.
const R: f32 = 9.0;
/// In the overview, every name shows below this many metres per point.
const NAMES_BELOW: f32 = 1.2;

/// What a place asked of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Show this row in the Data page.
    Data(DataRow),
}

/// The layer's state (view state, never in the mod).
#[derive(Default)]
pub struct Layer {
    pub on: bool,
    items: Option<Result<Vec<Place>, String>>,
    /// The selected place (an index into [`Layer::places`]).
    pub selected: Option<usize>,
    /// The Career board's selected event (its name): the place that starts it is lit.
    pub board_event: Option<String>,
    /// What the window takes next frame.
    pub ask: Option<Ask>,
    /// The note under the view: why a place opens nothing.
    pub note: Option<String>,
    /// The mod's `records/place.toml` as its history has it, and the text it was read from.
    pub overlay: Moves,
    seen: Option<Option<String>>,
    /// Why that file does not read (the layer then moves nothing).
    pub overlay_problem: Option<String>,
    /// A press on a movable place waiting to become a drag or a click: the place and where the pointer went down.
    press: Option<(usize, Pos2)>,
    /// A drag under way.
    pub drag: Option<Drag>,
}

/// The mod's place overlay (an empty one to start with).
#[derive(Clone, Debug, PartialEq)]
pub struct Moves(pub File);

impl Default for Moves {
    fn default() -> Moves {
        Moves(File::new(ob_asset_format::records::PLACE))
    }
}

/// A place being dragged: its icon's ground point follows the pointer's, keeping where it was grabbed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub place: usize,
    /// Icon minus pointer on the ground at the press.
    grab: Vec2,
    /// Where the icon stands now.
    pub now: Vec2,
}

/// How far the pointer must go (points) before a press on a place is a drag.
const DRAG_START: f32 = 4.0;

impl Layer {
    /// Read the places on first use (they exist only in free roam's region).
    pub fn ensure(&mut self, s_root: &std::path::Path, region: &str) {
        if self.items.is_none() {
            self.items = Some(if region.eq_ignore_ascii_case(places::REGION) {
                places::load(s_root).map_err(|e| format!("{e:#}"))
            } else {
                Err(format!("The places are in free roam's region ({}); this mod is on {region}", places::REGION))
            });
        }
    }

    /// Take these places as the layer's (what a test or another source reads).
    pub fn feed(&mut self, places: Vec<Place>) {
        self.items = Some(Ok(places));
    }

    /// Forget what was read (another mod, another region).
    pub fn reset(&mut self) {
        self.items = None;
        self.selected = None;
        self.note = None;
        self.overlay = Moves::default();
        self.seen = None;
        self.overlay_problem = None;
        self.press = None;
        self.drag = None;
    }

    /// Take the overlay text the mod's history holds now (None: no such file); it is read again only when it changed.
    pub fn sync_overlay(&mut self, text: Option<&str>) {
        let now = text.map(String::from);
        if self.seen.as_ref() == Some(&now) {
            return;
        }
        self.seen = Some(now);
        match places::read_overlay(text.unwrap_or_default()) {
            Ok(f) => (self.overlay, self.overlay_problem) = (Moves(f), None),
            Err(e) => {
                self.overlay = Moves::default();
                self.overlay_problem = Some(format!("{}: {e}", places::FILE));
            }
        }
    }

    /// Where place `i`'s icon stands: the game's spot with the overlay's move, or where a drag has it.
    pub fn shown(&self, i: usize) -> Option<Vec3> {
        let p = self.places().get(i)?;
        Some(match self.drag.filter(|d| d.place == i) {
            Some(d) => d.now.extend(p.at.z),
            None => p.shown(&self.overlay.0),
        })
    }

    /// Whether the place can be dragged: the game has an overlay for it and the mod keeps a history to write to.
    pub fn movable(&self, i: usize) -> bool {
        self.places().get(i).is_some_and(Place::movable) && self.overlay_problem.is_none()
    }

    pub fn places(&self) -> &[Place] {
        match &self.items {
            Some(Ok(v)) => v,
            _ => &[],
        }
    }

    /// Why there are no places.
    pub fn problem(&self) -> Option<&str> {
        match &self.items {
            Some(Err(e)) => Some(e),
            _ => None,
        }
    }

    /// Take place `i`: select it and ask for its Data row, or say why it has none.
    pub fn pick(&mut self, i: usize) {
        let Some(p) = self.places().get(i).cloned() else { return };
        self.selected = Some(i);
        // A place the overlay can move opens its panel (which holds the way into its Data row); the others open
        // their row, or say why they have none.
        if p.movable() {
            self.note = None;
            return;
        }
        match p.data {
            Some(d) => {
                self.note = None;
                self.ask = Some(Ask::Data(d));
            }
            None => self.note = Some(format!("{}: {}", p.name, places::no_row(p.kind))),
        }
    }

    /// The place that starts the board's selected event.
    pub(crate) fn lit(&self, p: &Place) -> bool {
        self.board_event.as_ref().is_some_and(|e| p.events.contains(e))
    }
}

fn tint(k: Kind) -> egui::Color32 {
    match k {
        Kind::Shop => colour::INK,
        Kind::Garage => colour::SELECT,
        Kind::CarLot => colour::WARN,
        Kind::EventStart => egui::Color32::from_rgb(0x7f, 0xc4, 0xf0),
        Kind::CashPickup => egui::Color32::from_rgb(0xf0, 0xd0, 0x6a),
        Kind::Tip => colour::DIM,
    }
}

/// Where each place is on screen (None: behind the camera or out of the view).
pub fn screen(layer: &Layer, proj: &Proj, rect: Rect) -> Vec<Option<Pos2>> {
    (0..layer.places().len())
        .map(|i| layer.shown(i).and_then(|at| proj.at(at)).filter(|a| rect.expand(R).contains(*a)))
        .collect()
}

/// The ground point under screen point `at` in the plane `z` metres up: the overview's x, y, or where the camera's
/// ray meets the plane (None: the ray does not reach it).
pub(super) fn ground_at(s: &EditorState, ctx: &egui::Context, rect: Rect, at: Pos2, z: f32) -> Option<Vec2> {
    match super::viewport::top_view(ctx) {
        Some((top, shown)) => Some(top.to_world(shown, at)),
        None => {
            let (eye, dir) = super::camera::ray(&s.camera, rect, at);
            let t = (z - eye.z) / dir.z;
            (t.is_finite() && t > 0.0).then(|| (eye + dir * t).truncate())
        }
    }
}

/// Take the overlay the mod's history holds now into the layer.
pub fn sync(s: &mut EditorState) {
    let text = s.session.history.as_ref().and_then(|h| h.doc(places::FILE)).map(String::from);
    s.places.sync_overlay(text.as_deref());
}

/// `file` as one step of the mod's history, named `label` (an undo step like any other; Ctrl+Z takes it back).
pub fn write(s: &mut EditorState, label: &str, file: &File) -> Result<(), String> {
    let Some(h) = s.session.history.as_mut() else {
        return Err("Moving a place needs the mod's history: open the mod from Studio".into());
    };
    let docs = BTreeMap::from([(places::FILE.to_string(), Some(places::write_overlay(file)))]);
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

impl Layer {
    /// Put the drag's result into the history: one step; a refused value keeps the place where it was.
    fn finish_drag(s: &mut EditorState) {
        let Some(d) = s.places.drag.take() else { return };
        let Some(p) = s.places.places().get(d.place).cloned() else { return };
        let to = Vec2::new((d.now.x * 100.0).round() / 100.0, (d.now.y * 100.0).round() / 100.0);
        let label = p.step_label("by dragging");
        match p.plan_move(&s.places.overlay.0, to) {
            Ok(f) if f == s.places.overlay.0 => {}
            Ok(f) => {
                if let Err(e) = write(s, &label, &f) {
                    s.status = e;
                }
            }
            Err(e) => s.status = e,
        }
    }
}

/// The layer over the view.
pub struct PlacesOverlay;

impl super::app::Overlay for PlacesOverlay {
    fn overlay(&mut self, s: &mut EditorState, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) -> bool {
        if !s.places.on {
            return false;
        }
        let (root, region) = (s.root.clone(), s.session.region.clone());
        s.places.ensure(&root, &region);
        sync(s);
        let Some(proj) = Proj::of(s, ctx, rect) else { return false };
        let (pointer, pressed, released, down) = ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.primary_down(),
            )
        });
        let mut taken = false;
        // A drag under way: the icon follows the pointer; Esc puts it back, the release is the step.
        if let Some(d) = s.places.drag {
            taken = true;
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                s.places.drag = None;
                s.status = crate::studio::words::t(crate::studio::words::DRAG_CANCELLED).into();
            } else if let Some(g) = pointer
                .zip(s.places.places().get(d.place).map(|p| p.at.z))
                .and_then(|(at, z)| ground_at(s, ctx, rect, at, z))
            {
                s.places.drag = Some(Drag { now: g + d.grab, ..d });
            }
            if s.places.drag.is_some() && (released || !down) {
                Layer::finish_drag(s);
            }
            ctx.request_repaint();
        }
        let at = screen(&s.places, &proj, rect);
        let hover = ctx.input(|i| i.pointer.hover_pos()).filter(|p| rect.intersect(painter.clip_rect()).contains(*p));
        // Over another layer (a menu, a dialog) the layer does not take the pointer.
        let free = hover.is_some_and(|p| ctx.layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background));
        let under = hover.filter(|_| free).and_then(|h| {
            at.iter()
                .enumerate()
                .filter_map(|(i, a)| a.map(|a| (i, a.distance(h))))
                .filter(|(_, d)| *d <= R + 3.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        });
        let names = proj.metres_per_point().is_some_and(|m| m < NAMES_BELOW);
        let mut late = vec![];
        for (i, a) in at.iter().enumerate() {
            let (Some(a), Some(p)) = (a, s.places.places().get(i)) else { continue };
            let chosen = s.places.selected == Some(i) || s.places.lit(p);
            let ring = if chosen { colour::SELECT } else { colour::SHADOW };
            marker2d(
                painter,
                *a,
                if chosen || under == Some(i) { R + 2.0 } else { R },
                tint(p.kind),
                ring,
                Some(p.kind.letter()),
            );
            // A moved place shows where the game has it as a thin ring.
            if p.moved(&s.places.overlay.0) {
                if let Some(o) = proj.at(p.at).filter(|o| rect.expand(R).contains(*o)) {
                    painter.circle_stroke(o, R - 2.0, egui::Stroke::new(1.0, colour::DIM));
                    painter.line_segment([o, *a], egui::Stroke::new(1.0, colour::DIM));
                }
            }
            if chosen || under == Some(i) || names || s.places.drag.is_some_and(|d| d.place == i) {
                late.push((*a, p.name.clone(), chosen));
            }
        }
        for (a, name, chosen) in late {
            label2d(painter, a - egui::vec2(0.0, R + 12.0), &name, if chosen { colour::SELECT } else { colour::INK });
        }
        if let Some(e) = s.places.problem().or(s.places.overlay_problem.as_deref()) {
            label2d(painter, rect.center_bottom() - egui::vec2(0.0, 40.0), e, colour::WARN);
        } else if let Some(n) = &s.places.note {
            label2d(painter, rect.center_bottom() - egui::vec2(0.0, 40.0), n, colour::WARN);
        }
        // A press on a movable place waits to become a drag; released before that, it is a click.
        if let Some((i, from)) = s.places.press {
            taken = true;
            match pointer {
                Some(p) if down && p.distance(from) > DRAG_START => {
                    s.places.press = None;
                    let z = s.places.places().get(i).map_or(0.0, |p| p.at.z);
                    let icon = s.places.shown(i).map_or(Vec2::ZERO, |v| v.truncate());
                    if let Some(g) = ground_at(s, ctx, rect, from, z) {
                        s.places.drag = Some(Drag { place: i, grab: icon - g, now: icon });
                        s.places.selected = Some(i);
                    }
                }
                _ if !down => {
                    s.places.press = None;
                    s.places.pick(i);
                    ctx.request_repaint();
                }
                _ => {}
            }
        }
        if let Some(i) = under {
            if s.places.movable(i) && s.session.history.is_some() {
                if pressed && s.places.drag.is_none() {
                    s.places.press = pointer.map(|p| (i, p));
                    return true;
                }
            } else if ctx.input(|i| i.pointer.primary_clicked()) {
                s.places.pick(i);
                ctx.request_repaint();
            }
            return true;
        }
        taken
    }
}

/// The tree's Places branch: a header with the count, a group per kind, a row per place. Enter / A on a focused row
/// takes it like a click; the small button frames it in the view.
pub struct TreePlaces;

impl super::state::Panel for TreePlaces {
    fn ui(&mut self, s: &mut EditorState, ui: &mut Ui) {
        let total = s.places.places().len();
        let title = if total > 0 { format!("Places  ·  {total}") } else { "Places".to_string() };
        egui::CollapsingHeader::new(RichText::new(title).color(super::props::colour(THEME_A.ink)))
            .id_salt("tree-places")
            .default_open(false)
            .show(ui, |ui| {
                let (root, region) = (s.root.clone(), s.session.region.clone());
                s.places.ensure(&root, &region);
                if let Some(e) = s.places.problem() {
                    ui.label(RichText::new(e).small().color(super::props::colour(THEME_A.dim)));
                    return;
                }
                let mut go = None;
                let mut pick = None;
                for k in Kind::ALL {
                    let rows: Vec<usize> = (0..total).filter(|&i| s.places.places()[i].kind == k).collect();
                    if rows.is_empty() {
                        continue;
                    }
                    egui::CollapsingHeader::new(format!("{}  ·  {}", k.label(), rows.len()))
                        .id_salt(("tree-places", k as u8))
                        .default_open(false)
                        .show(ui, |ui| {
                            for i in rows {
                                let p = &s.places.places()[i];
                                ui.horizontal(|ui| {
                                    let r = ui.selectable_label(s.places.selected == Some(i), &p.name);
                                    if r.clicked() {
                                        pick = Some(i);
                                    }
                                    if ui.small_button("Show").on_hover_text("Fly the view to this place").clicked() {
                                        go = Some(i);
                                    }
                                });
                            }
                        });
                }
                if let Some(i) = pick {
                    s.places.on = true;
                    s.places.pick(i);
                }
                if let Some(i) = go {
                    s.places.on = true;
                    s.places.selected = Some(i);
                    let at: Vec3 = s.places.shown(i).unwrap_or(s.places.places()[i].at);
                    s.goal = Some(super::views::Goal::At(Vec2::new(at.x, at.y)));
                }
            });
    }
}

/// What the experimental fields say about themselves, under the list.
pub const EXPERIMENTAL_NOTE: &str = "Experimental: the game moves the place's trigger, ground box, marker, emitters and GPS point together, but what it does with an unusual height, heading or GPS point was not traced. These fields change the mod only.";

/// A value the panel is changing now (a drag of a number), by the field's key.
fn live_id(key: &str) -> egui::Id {
    egui::Id::new(("places-live", key))
}

/// Why each event that starts at a place is open or locked, with the rule a lock breaks by name.
fn locks_ui(ui: &mut Ui, p: &Place) {
    let (dim, lime) = (super::props::colour(THEME_A.dim), super::props::colour(THEME_A.lime));
    ui.heading(RichText::new("Why is this locked").italics().color(lime));
    for l in &p.locks {
        let (word, colour) = if l.reachable {
            ("opens", super::props::colour(THEME_A.ok))
        } else {
            ("locked", super::overlay::colour::ERROR)
        };
        ui.label(RichText::new(format!("{} · {word}", l.event)).strong().color(colour));
        for line in &l.lines {
            ui.label(RichText::new(line).small().color(dim));
        }
    }
}

/// The selected place's panel in the Properties column: where it is and how far the mod moved it, its fields (the
/// risky ones labelled Experimental), the way back to the game's spot, the way into its Data row, and for an event
/// start why each of its events is open or locked.
pub struct PlacesPanel;

impl super::state::Panel for PlacesPanel {
    fn ui(&mut self, s: &mut EditorState, ui: &mut Ui) {
        if !s.places.on {
            return;
        }
        sync(s);
        let Some(i) = s.places.selected else { return };
        let Some(p) = s.places.places().get(i).cloned() else { return };
        let (ink, dim, lime) =
            (super::props::colour(THEME_A.ink), super::props::colour(THEME_A.dim), super::props::colour(THEME_A.lime));
        ui.separator();
        ui.heading(RichText::new(format!("Place: {}", p.name)).italics().color(lime));
        ui.label(
            RichText::new(format!("{} · icon at {:.1}, {:.1}", p.kind.label().trim_end_matches('s'), p.at.x, p.at.y))
                .small()
                .color(dim),
        );
        // The lock answer comes first: it is what explains an event that does not open.
        if !p.locks.is_empty() {
            locks_ui(ui, &p);
            ui.separator();
        }
        if p.movable() {
            let moved = p.moved(&s.places.overlay.0);
            let by = p.shift(&s.places.overlay.0);
            ui.label(if moved {
                RichText::new(format!(
                    "Moved by {:.2} m {}, {:.2} m {}",
                    by.x.abs(),
                    if by.x < 0.0 { "west" } else { "east" },
                    by.y.abs(),
                    if by.y < 0.0 { "south" } else { "north" }
                ))
                .color(ink)
            } else {
                RichText::new("Where the game puts it").color(dim)
            });
            let mut write_it: Option<(String, File)> = None;
            egui::Grid::new("place-fields").num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
                for f in places::FIELDS.iter().filter(|f| p.marker || !f.needs_marker) {
                    let now = p.value(&s.places.overlay.0, f.key).unwrap_or(0.0);
                    let live = ui.data(|d| d.get_temp::<f64>(live_id(f.key)));
                    let mut v = live.unwrap_or(now);
                    ui.label(RichText::new(f.label).color(ink));
                    let resp = ui
                        .add(egui::DragValue::new(&mut v).speed(0.25).fixed_decimals(2).suffix(format!(" {}", f.unit)));
                    if f.experimental {
                        ui.label(
                            RichText::new(crate::studio::words::t(crate::studio::words::SAVES_EXPERIMENTAL))
                                .small()
                                .color(super::overlay::colour::WARN),
                        );
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                    if resp.changed() {
                        ui.data_mut(|d| d.insert_temp(live_id(f.key), v));
                    }
                    if (resp.changed() && !resp.dragged())
                        || resp.drag_stopped()
                        || (live.is_some() && resp.lost_focus())
                    {
                        ui.data_mut(|d| d.remove_temp::<f64>(live_id(f.key)));
                        match p.plan_field(&s.places.overlay.0, f.key, v) {
                            Ok(file) => write_it = Some((p.step_label(&format!("{} {v:.2}", f.key)), file)),
                            Err(e) => s.status = e,
                        }
                    }
                }
            });
            ui.label(RichText::new(EXPERIMENTAL_NOTE).small().color(dim));
            if let Some((label, file)) = write_it {
                if file != s.places.overlay.0 {
                    if let Err(e) = write(s, &label, &file) {
                        s.status = e;
                    }
                }
            }
            if ui.add_enabled(moved, egui::Button::new("Back to where the game puts it")).clicked() {
                let file = p.plan_reset(&s.places.overlay.0);
                if let Err(e) = write(s, &p.step_label("back"), &file) {
                    s.status = e;
                }
            }
            if matches!(p.kind, Kind::EventStart) && p.events.len() > 1 {
                ui.label(
                    RichText::new(format!("{} events start here; they all move with it.", p.events.len()))
                        .small()
                        .color(dim),
                );
            }
        } else {
            ui.label(RichText::new(places::no_move(p.kind)).small().color(dim));
        }
        // Where it stands is a Data row of its own (a race start also has its event's).
        if let Some(d) = p.place_row() {
            if ui.button("Open its position in Data").clicked() {
                s.places.ask = Some(Ask::Data(d));
            }
        }
        if let Some(d) = p.data.clone() {
            if ui.button("Open its row in Data").clicked() {
                s.places.ask = Some(Ask::Data(d));
            }
        }
    }
}
