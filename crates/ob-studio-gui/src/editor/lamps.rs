//! Placed lamps in the map editor (docs/modding/map-editor.md "Placed lamps"): a lamp is placed by a click, selected
//! by a click on its marker, changed with sliders whose result shows in the view while they are dragged, and removed.
//!
//! Every change is one [`Op`] (`lamps put` / `lamps remove`, one undo step); while a slider is dragged the lamp is
//! changed in place in the mod and the world is lit again without a step ([`ob_studio::session::MapSession::preview_lamp`]),
//! and the release makes the step from the values the lamp had before the drag.

use egui::{Color32, Pos2, Rect, RichText, Stroke, Ui};
use glam::Vec3;

use super::app::{Overlay, flying, pointer_taken};
use super::overlay::{Overlay as Marks, colour as mark};
use super::state::{EditorState, Focus, Mode};
use super::undo::run;
use ob_look::theme::THEME_A;
use ob_map::tools::map::format::{MAX_LAMP_RADIUS, MIN_LAMP_RADIUS, PlacedLamp};
use ob_map::tools::map::ops::Op;

/// How high above the ground a new lamp is put (a street lamp's head), metres.
pub const LAMP_HEIGHT: f32 = 5.0;
/// The strength slider's top: a colour of 255 at 0.45 is as bright as the city's own lamps, so twice the default
/// is plenty; the file and the command line go to 4.
pub const SLIDER_STRENGTH_MAX: f32 = 2.0;
/// How near (screen points) a click must be to a lamp's marker to pick it.
const PICK_POINTS: f32 = 12.0;

/// What only the window knows about lamps.
#[derive(Default)]
pub struct LampUi {
    /// Place a lamp with the next click in the view.
    pub armed: bool,
    /// The selected lamp's id.
    pub selected: Option<String>,
    /// The lamp as it was before a slider drag began (the drag is shown in the mod in place).
    live: Option<PlacedLamp>,
    /// Where the sliders were drawn last: (name, rect). The tests read them.
    pub widgets: Vec<(&'static str, Rect)>,
}

impl LampUi {
    /// A slider drag or typed value is on show and not yet a step.
    pub fn dragging(&self) -> bool {
        self.live.is_some()
    }
}

/// The next free id: `lamp-1`, `lamp-2`, …
fn new_id(s: &EditorState) -> String {
    (1..).map(|n| format!("lamp-{n}")).find(|id| s.session.lamp(id).is_none()).unwrap_or_default()
}

/// Place a lamp at the ground point `ground` (its head [`LAMP_HEIGHT`] above it) as one undo step, and select it.
pub fn place(s: &mut EditorState, ground: Vec3) -> Option<String> {
    let id = new_id(s);
    let at = ground + Vec3::Z * LAMP_HEIGHT;
    let op = Op::PutLamp { id: id.clone(), position: Some(at.to_array()), colour: None, radius: None, inner: None, intensity: None };
    run(s, op).ok()?;
    s.selection.clear();
    s.lamps.selected = Some(id.clone());
    s.lamps.armed = false;
    Some(id)
}

/// Remove the selected lamp (one undo step).
pub fn remove_selected(s: &mut EditorState) {
    let Some(id) = s.lamps.selected.take() else { return };
    cancel(s);
    let _ = run(s, Op::RemoveLamp { id });
}

/// Show `l` in the view without a step (a slider on its way); the first call keeps the lamp as it was.
pub fn preview(s: &mut EditorState, l: PlacedLamp) {
    if s.lamps.live.is_none() {
        s.lamps.live = s.session.lamp(&l.id).cloned();
    }
    s.session.preview_lamp(l);
}

/// Make the step of a drag: the lamp takes `l` as one undo step ("Change lamp ID") from the values it had before.
pub fn commit(s: &mut EditorState, l: PlacedLamp) {
    let before = s.lamps.live.take().or_else(|| s.session.lamp(&l.id).cloned());
    if let (Some(before), Some(k)) = (before, s.session.map.lamps.iter().position(|x| x.id == l.id)) {
        // The mod goes back to the old values first, so the op sees what it changes.
        s.session.map.lamps[k] = before;
    }
    let op = Op::PutLamp {
        id: l.id.clone(),
        position: Some(l.position.to_array()),
        colour: Some(l.colour),
        radius: Some(l.radius),
        inner: Some(l.inner),
        intensity: Some(l.intensity),
    };
    let _ = run(s, op);
}

/// Put a drag in progress back (Esc).
pub fn cancel(s: &mut EditorState) {
    if let Some(before) = s.lamps.live.take() {
        s.session.preview_lamp(before);
    }
}

/// The lamp's marker colour: its own colour, light enough to see against the night.
fn marker_colour(l: &PlacedLamp) -> Color32 {
    let c = l.colour.map(|v| (v as f32 * 0.6 + 100.0).min(255.0) as u8);
    Color32::from_rgb(c[0], c[1], c[2])
}

/// The world point under the pointer at `at` in the view `rect` (the overview reads the ground's height from the
/// world).
pub(super) fn ground_at(s: &EditorState, ctx: &egui::Context, rect: Rect, at: Pos2) -> Option<Vec3> {
    match super::viewport::top_view(ctx) {
        Some((top, shown)) => {
            let xy = top.to_world(shown, at);
            Some(xy.extend(super::validate::ground(s, xy)))
        }
        None => super::props::ground_under(s, rect, at),
    }
}

/// The lamp whose marker is within [`PICK_POINTS`] of `at`.
fn pick(s: &EditorState, rect: Rect, at: Pos2) -> Option<String> {
    s.session
        .map
        .lamps
        .iter()
        .filter_map(|l| super::state::project(s, rect, l.position).map(|p| (p.distance(at), l)))
        .filter(|(d, _)| *d <= PICK_POINTS)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, l)| l.id.clone())
}

/// The lamps' marks over the view and their clicks: a click places a lamp while the tool is armed, else picks a
/// lamp's marker. Runs before the props' overlay, so a click on a marker is not a prop pick.
pub struct LampOverlay;

impl Overlay for LampOverlay {
    fn overlay(&mut self, s: &mut EditorState, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) -> bool {
        if s.focus == Focus::Races || s.mode != Mode::Props {
            return false;
        }
        let o = Marks::new(painter, &s.camera, rect);
        for l in &s.session.map.lamps {
            let picked = s.lamps.selected.as_deref() == Some(l.id.as_str());
            if picked {
                // The reach and the full-strength radius on the ground below the lamp.
                let ring = |r: f32, col: Color32| {
                    let pts: Vec<Vec3> = (0..48)
                        .map(|k| {
                            let a = k as f32 / 48.0 * std::f32::consts::TAU;
                            l.position + Vec3::new(a.cos() * r, a.sin() * r, 0.0)
                        })
                        .collect();
                    o.polyline(&pts, true, col, 1.5);
                };
                ring(l.radius, mark::SELECT);
                ring(l.inner, mark::DIM);
            }
            let ring = if picked { mark::SELECT } else { mark::INK };
            o.marker(l.position, if picked { 7.0 } else { 5.0 }, marker_colour(l), ring, None);
        }
        let typing = ctx.egui_wants_keyboard_input();
        if !typing && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if s.lamps.live.is_some() {
                cancel(s);
            } else if s.lamps.armed {
                s.lamps.armed = false;
            } else {
                s.lamps.selected = None;
            }
        }
        if !typing && s.lamps.selected.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
            remove_selected(s);
        }
        if s.lamps.armed {
            super::overlay::label2d(painter, rect.left_top() + egui::vec2(120.0, 16.0), "Click to place a lamp · Esc stops", mark::SELECT);
        }
        let (pointer, pressed) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_pressed()));
        let over = pointer.filter(|p| rect.contains(*p) && ctx.layer_id_at(*p).is_none_or(|l| l.order == egui::Order::Background));
        let Some(at) = over.filter(|_| pressed && !flying(ctx) && !pointer_taken(ctx)) else { return false };
        if s.lamps.armed {
            if let Some(g) = ground_at(s, ctx, rect, at) {
                place(s, g);
            }
            return true;
        }
        match pick(s, rect, at) {
            Some(id) => {
                cancel(s);
                s.lamps.selected = Some(id);
                s.selection.clear();
                true
            }
            None => {
                // A click anywhere else lets go of the lamp (the props' click then picks as always).
                if s.lamps.live.is_none() {
                    s.lamps.selected = None;
                }
                false
            }
        }
    }
}

/// Did a value field finish its edit this frame (released, Enter, focus lost, or a click on the track)?
pub(super) fn finished(r: &egui::Response) -> bool {
    r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged() && !r.has_focus())
}

pub(super) fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).strong().italics().color(super::props::colour(THEME_A.lime)));
}

pub(super) fn dim(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().color(super::props::colour(THEME_A.dim)));
}

/// The selected lamp's panel (true: it took the Properties column).
pub fn panel(s: &mut EditorState, ui: &mut Ui) -> bool {
    let Some(id) = s.lamps.selected.clone() else {
        s.lamps.live = None;
        return false;
    };
    let Some(cur) = s.session.lamp(&id).cloned() else {
        s.lamps.selected = None;
        s.lamps.live = None;
        return false;
    };
    s.lamps.widgets.clear();
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("Lamp {id}")).strong().color(super::props::colour(THEME_A.ink)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            super::props::tag(ui, "added by this map mod", super::props::colour(THEME_A.lime));
        });
    });
    dim(ui, "A light, not a model. It lights cars and the props this map mod added or moved, not the original scenery.");
    ui.separator();
    let mut l = cur.clone();
    let mut done = false;
    let slider = |ui: &mut Ui, name: &'static str, widgets: &mut Vec<(&'static str, Rect)>, s: egui::Slider<'_>| {
        let r = ui.add(s);
        widgets.push((name, r.rect));
        (r.changed(), finished(&r))
    };
    let mut widgets = Vec::new();
    ui.spacing_mut().slider_width = 150.0;
    heading(ui, "Position (m)");
    ui.horizontal(|ui| {
        for (k, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
            ui.label(axis);
            let r = ui.add(egui::DragValue::new(&mut l.position[k]).speed(0.05).fixed_decimals(2));
            done |= finished(&r);
        }
    });
    heading(ui, "Colour");
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(28.0, 16.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(l.colour[0], l.colour[1], l.colour[2]));
        ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, super::props::colour(THEME_A.dim)), egui::StrokeKind::Inside);
    });
    egui::Grid::new("lamp-sliders").num_columns(2).show(ui, |ui| {
        for (k, name) in ["Red", "Green", "Blue"].into_iter().enumerate() {
            ui.label(name);
            let mut v = l.colour[k] as f32;
            let (_, f) = slider(ui, name, &mut widgets, egui::Slider::new(&mut v, 0.0..=255.0).step_by(1.0));
            l.colour[k] = v.round() as u8;
            done |= f;
            ui.end_row();
        }
        ui.label("Reach (m)").on_hover_text("How far the light goes: it falls to nothing at this distance. The city's lamps reach 30.");
        let old = l.radius;
        let (_, f) = slider(
            ui,
            "Reach",
            &mut widgets,
            egui::Slider::new(&mut l.radius, MIN_LAMP_RADIUS..=MAX_LAMP_RADIUS).logarithmic(true).fixed_decimals(1),
        );
        done |= f;
        if l.radius != old && old > 0.0 {
            // A longer reach keeps the lamp's proportions, as the command does.
            l.inner = l.inner * l.radius / old;
        }
        ui.end_row();
        ui.label("Inner (m)").on_hover_text("Full strength inside this distance, then it falls to nothing at the reach.");
        let (_, f) = slider(ui, "Inner", &mut widgets, egui::Slider::new(&mut l.inner, 0.0..=l.radius).fixed_decimals(1));
        done |= f;
        ui.end_row();
        ui.label("Strength").on_hover_text("How bright. A colour of 255 at 0.45 is as bright as the city's own lamps; the default lamp is orange at 0.5.");
        let (_, f) = slider(
            ui,
            "Strength",
            &mut widgets,
            egui::Slider::new(&mut l.intensity, 0.0..=SLIDER_STRENGTH_MAX).fixed_decimals(2),
        );
        done |= f;
        ui.end_row();
    });
    s.lamps.widgets = widgets;
    dim(ui, "The city's own lamps are about 0.45 at a colour of 255 and reach 30 m; more is brighter than the game's lamps.");
    dim(ui, "The view shows the light as you drag. For the night as the game draws it, pick Game look at the view's top right.");
    if l != cur {
        preview(s, l.clone());
    }
    if done {
        commit(s, l);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button("Remove lamp").on_hover_text("Del").clicked() {
            remove_selected(s);
        }
    });
    true
}

/// The Lamps section of the Properties column when nothing is selected: place one, and the lamps the mod has.
pub fn section(s: &mut EditorState, ui: &mut Ui) {
    heading(ui, "Lamps");
    ui.horizontal(|ui| {
        let label = if s.lamps.armed { "Click in the view…" } else { "Place lamp" };
        if ui
            .selectable_label(s.lamps.armed, label)
            .on_hover_text("A light for the night: click in the view to put one down; Esc stops")
            .clicked()
        {
            s.lamps.armed = !s.lamps.armed;
        }
    });
    let lamps: Vec<(String, [u8; 3])> = s.session.map.lamps.iter().map(|l| (l.id.clone(), l.colour)).collect();
    if lamps.is_empty() {
        dim(ui, "None yet. A lamp lights cars and the props this map mod added or moved.");
    }
    for (id, c) in lamps {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 4.0, Color32::from_rgb(c[0], c[1], c[2]));
            if ui.selectable_label(false, &id).clicked() {
                s.lamps.selected = Some(id.clone());
                s.selection.clear();
            }
        });
    }
}

/// The warning of the Properties panel for placement `i`, when it holds: its model is also used by other
/// placements. None when there is nothing to warn about.
pub fn shared_model_warning(s: &EditorState, i: usize) -> Option<String> {
    use ob_assets::tools::map::edit::{PropState, prop_state};
    let state = prop_state(&s.session.map, &s.session.folder, &s.session.world, &s.session.region, i);
    if !matches!(state, PropState::Added(_) | PropState::Moved) {
        return None;
    }
    let n = s.session.world.model_sharers(i);
    (n > 0).then(|| {
        let others = if n == 1 { "1 other placement uses".to_string() } else { format!("{n} other placements use") };
        format!(
            "{others} this model. The game has no light for scenery at night: the light is part of each model's own \
             colours, made for the place it was built for. So this prop's light (its neighbours' and any lamp's) is made \
             on a copy of the model for this prop alone. The others keep the model and the light it has, so lighting or \
             moving this prop does not change them, and every prop lit like this adds one model copy."
        )
    })
}

/// Draw the warning (a framed note in the warning colour).
pub fn warning_ui(ui: &mut Ui, text: &str) {
    let col = super::props::colour(THEME_A.warn);
    egui::Frame::new().stroke(Stroke::new(1.0, col)).corner_radius(6.0).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
        ui.label(RichText::new("Shared model").strong().small().color(col));
        ui.label(RichText::new(text).small().color(col));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::props::tests::state;

    fn lamp(s: &EditorState) -> PlacedLamp {
        s.session.lamp("lamp-1").cloned().unwrap()
    }

    /// A prop added beside the lamp, so the lamp's light has a prop to light.
    fn add_prop(s: &mut EditorState) {
        use ob_formats::formats::solid::Vertex;
        let v = (0..3).map(|k| Vertex { position: [k as f32, 0.0, 0.0], color: [100, 100, 100, 255], uv: [0.0, 0.0] }).collect::<Vec<_>>();
        s.session.world.solids[0].vertices = v;
        s.selection = vec![0];
        crate::editor::props::duplicate_selection(s, Some(Vec3::new(14.0, 3.0, 0.0)));
    }

    #[test]
    fn a_click_places_a_lamp_as_one_step_and_undo_takes_it_away() {
        let mut s = state();
        let id = place(&mut s, Vec3::new(12.0, 0.0, 0.0)).unwrap();
        assert_eq!(id, "lamp-1");
        assert_eq!(s.lamps.selected.as_deref(), Some("lamp-1"));
        assert_eq!(s.session.map.lamps.len(), 1);
        assert_eq!(lamp(&s).position, Vec3::new(12.0, 0.0, LAMP_HEIGHT));
        // The default lamp is the original's brightness, not a glaring one.
        assert_eq!((lamp(&s).colour, lamp(&s).intensity), ([255, 190, 110], 0.5));
        assert_eq!(s.session.undo.undo_label(), Some("Place lamp lamp-1"));
        assert!(crate::editor::undo::undo(&mut s));
        assert!(s.session.map.lamps.is_empty());
        assert!(crate::editor::undo::redo(&mut s));
        assert_eq!(place(&mut s, Vec3::ZERO).unwrap(), "lamp-2", "ids are not reused while taken");
    }

    #[test]
    fn a_dragged_value_lights_the_view_at_once_and_is_one_step_on_release() {
        let mut s = state();
        add_prop(&mut s);
        place(&mut s, Vec3::new(14.0, 3.0, 0.0)).unwrap();
        let steps = s.session.undo.undo_label().map(str::to_string);
        let lit = |s: &EditorState| s.session.world.map_overlay.looks.pooled;
        let before = lit(&s);
        assert!(before > 0, "the added prop is in the lamp's pool");
        s.session.adds_changed = false;
        // Dragging: the mod and the view change, the history does not.
        let mut l = lamp(&s);
        l.radius = 1.0;
        l.inner = 0.3;
        preview(&mut s, l.clone());
        assert!(s.lamps.dragging());
        assert_eq!(lamp(&s).radius, 1.0);
        assert_eq!(lit(&s), 0, "a 1 m reach no longer reaches the prop: the view followed the slider");
        assert!(s.session.adds_changed, "the viewport is asked to draw again");
        assert_eq!(s.session.undo.undo_label().map(str::to_string), steps, "no step while dragging");
        // Released: one step, from the values before the drag.
        l.radius = 40.0;
        l.inner = 13.0;
        preview(&mut s, l.clone());
        commit(&mut s, l);
        assert!(!s.lamps.dragging());
        assert_eq!(s.session.undo.undo_label(), Some("Change lamp lamp-1"));
        assert_eq!(lamp(&s).radius, 40.0);
        assert_eq!(lit(&s), before);
        assert!(crate::editor::undo::undo(&mut s));
        assert_eq!(lamp(&s).radius, 30.0, "undo goes back to the values before the whole drag");
        assert!(crate::editor::undo::redo(&mut s));
        assert_eq!(lamp(&s).radius, 40.0);
    }

    #[test]
    fn escape_puts_a_drag_back_and_remove_is_one_step() {
        let mut s = state();
        place(&mut s, Vec3::ZERO).unwrap();
        let mut l = lamp(&s);
        l.intensity = 1.5;
        preview(&mut s, l);
        cancel(&mut s);
        assert_eq!(lamp(&s).intensity, 0.5);
        assert!(!s.lamps.dragging());
        remove_selected(&mut s);
        assert!(s.session.map.lamps.is_empty());
        assert_eq!(s.session.undo.undo_label(), Some("Remove lamp lamp-1"));
        assert!(crate::editor::undo::undo(&mut s));
        assert_eq!(lamp(&s).intensity, 0.5);
    }

    #[test]
    fn the_shared_model_warning_names_the_other_placements() {
        let mut s = state();
        // An original prop and a prop nobody shares a model with: nothing to say.
        assert_eq!(shared_model_warning(&s, 0), None);
        add_prop(&mut s);
        let copy = s.selection[0];
        let w = shared_model_warning(&s, copy).expect("an added prop whose model two original props use");
        assert!(w.starts_with("2 other placements use this model"), "{w}");
        assert!(w.contains("copy of the model for this prop alone"), "{w}");
        assert_eq!(shared_model_warning(&s, 0), None, "an original prop has no copy of its own");
        // A moved prop on a model of its own (the barrier) does not warn.
        s.selection = vec![2];
        crate::editor::props::rotate_selection(&mut s, 90.0);
        assert_eq!(shared_model_warning(&s, 2), None);
    }

    /// The panel's sliders drive the same path: a drag on Strength changes the lamp live and ends in one step.
    #[test]
    fn the_strength_slider_changes_the_lamp_and_ends_in_one_step() {
        let mut s = state();
        place(&mut s, Vec3::new(12.0, 0.0, 0.0)).unwrap();
        let ctx = egui::Context::default();
        let input = |events: Vec<egui::Event>| egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 700.0))),
            events,
            ..Default::default()
        };
        let mut frame = |s: &mut EditorState, events| {
            crate::editor::run_headless(&ctx, input(events), |ui| {
                panel(s, ui);
            });
        };
        frame(&mut s, vec![]);
        frame(&mut s, vec![]);
        let r = s.lamps.widgets.iter().find(|w| w.0 == "Strength").expect("a Strength slider").1;
        let y = r.center().y;
        let ev = |pressed| egui::Event::PointerButton {
            pos: Pos2::new(r.left() + 20.0, y),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(&mut s, vec![egui::Event::PointerMoved(Pos2::new(r.left() + 20.0, y))]);
        frame(&mut s, vec![ev(true)]);
        let to = Pos2::new(r.left() + 100.0, y);
        frame(&mut s, vec![egui::Event::PointerMoved(to)]);
        frame(&mut s, vec![egui::Event::PointerMoved(Pos2::new(to.x + 1.0, y))]);
        assert!(s.lamps.dragging(), "the drag shows at once");
        assert!(lamp(&s).intensity != 0.5);
        assert_eq!(s.session.undo.undo_label(), Some("Place lamp lamp-1"), "no step yet");
        let mid = lamp(&s).intensity;
        frame(&mut s, vec![egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]);
        frame(&mut s, vec![]);
        assert!(!s.lamps.dragging());
        assert_eq!(s.session.undo.undo_label(), Some("Change lamp lamp-1"));
        assert!((lamp(&s).intensity - mid).abs() < 0.2, "{} vs {mid}", lamp(&s).intensity);
        assert!(crate::editor::undo::undo(&mut s));
        assert_eq!(lamp(&s).intensity, 0.5);
    }
}
