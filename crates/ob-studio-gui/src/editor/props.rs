//! Props mode: the move / rotate handles in the viewport, the actions on
//! the selected placements (delete, duplicate, drop to ground, reset to
//! original, upright) and the properties panel of the selection.
//!
//! Every gesture is one [`Op`] run through [`run`] (one undo step): a
//! handle drag moves the world live and runs its op on release, a typed
//! value on Enter or when the field loses focus, a button at once. The mod
//! itself is only ever changed by ops; props another map mod added are
//! left out of a selection's op.

use egui::{Color32, Pos2, Rect, RichText, Stroke, Ui};
use glam::{Mat3, Mat4, Vec3, Vec4};

use super::state::{EditorState, Panel, SnapMode, project};
use super::undo::run;
use ob_core::draw::camera::Camera;
use ob_look::theme::{Rgb, THEME_A};
use ob_assets::tools::map::edit;
use ob_assets::tools::map::edit::{PropState, Refused};
use ob_map::tools::map::ops::{Change, Op, PropKey};
use ob_assets::world::World;

/// Default snap steps.
pub const SNAP_METRES: f32 = 0.25;
pub const SNAP_DEGREES: f32 = 15.0;
/// A placed solid's front: the local axis its face looks along, −y. The
/// game's signs carry their readable side there (their pictures from that
/// side show the sign face, from the others its back), so a prop's
/// heading (where its local x points, [`edit::heading_of`]) is its front
/// turned 90° counter-clockwise: [`heading_facing`].
pub const FRONT: Vec3 = Vec3::NEG_Y;
/// The most selected props whose front arrow is drawn.
const MAX_FRONTS: usize = 32;
/// How near (screen points) the pointer must be to grab a handle.
const GRAB: f32 = 7.0;
/// The handles' length on screen, roughly (points).
const HANDLE_POINTS: f32 = 80.0;

/// A theme colour for egui.
pub fn colour(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

/// The axis colours: x red, y green, z blue (the usual editor convention).
const AXIS: [Color32; 3] =
    [Color32::from_rgb(0xff, 0x6b, 0x5e), Color32::from_rgb(0x8f, 0xe0, 0x6a), Color32::from_rgb(0x5e, 0x9b, 0xff)];

/// The tool the left button works with in the viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool {
    /// Click to select only.
    Select,
    /// Axis handles move the selection.
    #[default]
    Move,
    /// A ring turns the selection about z.
    Rotate,
}

impl Tool {
    pub const ALL: [Tool; 3] = [Tool::Select, Tool::Move, Tool::Rotate];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Move => "Move",
            Tool::Rotate => "Rotate",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Tool::Select => "Q",
            Tool::Move => "W",
            Tool::Rotate => "E",
        }
    }
}

/// The part of the handles under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// A move axis: 0 x, 1 y, 2 z.
    Axis(usize),
    /// The rotate ring.
    Ring,
}

/// A handle drag in progress: the world moves live, one op on release.
#[derive(Clone, Debug)]
struct Drag {
    handle: Handle,
    from: Pos2,
    /// The placements as they were when the drag began.
    live: Live,
    pivot: Vec3,
    /// The ring's start angle (degrees) under the pointer.
    angle: f32,
    verb: &'static str,
    /// A Shift + move drag: the props copied (their keys), the copies
    /// being the dragged placements in the same order. The copy made at
    /// the start is taken back on release and made again where the drag
    /// ended, so the gesture is one undo step.
    copied: Option<Vec<PropKey>>,
}

/// Values typed into the properties panel, not yet applied: the selection they are for, the position the pivot
/// would take and the heading (None: not typed).
#[derive(Clone, Debug, PartialEq)]
pub struct Staged {
    pub of: Vec<usize>,
    pub position: Option<Vec3>,
    pub heading: Option<f32>,
}

impl Staged {
    /// Apply the typed values as one undo step; the staged values are gone either way.
    pub fn apply(self, s: &mut EditorState) {
        if self.of != s.selection {
            return;
        }
        let (Some(pivot_at), live) = (pivot(s), Live::begin(s)) else { return };
        let by = self.position.map(|p| p - pivot_at);
        let (_, rot) = edit::placement_parts(&s.session.world, self.of[0]).unwrap_or((Vec3::ZERO, Mat3::IDENTITY));
        let turn = self.heading.map(|h| h - edit::heading_of(rot));
        live.nudge(s, |q, r| (q + by.unwrap_or(Vec3::ZERO), turn.map_or(r, |t| edit::turned(r, t))));
        let verb = match (by.is_some(), turn.is_some()) {
            (true, false) => "Move",
            (false, true) => "Rotate",
            _ => "Edit",
        };
        live.finish(s, verb);
    }
}

/// Props mode: the tool, the snap settings and the properties panel.
#[derive(Clone, Debug)]
pub struct Props {
    pub tool: Tool,
    pub snap_metres: f32,
    pub snap_degrees: f32,
    drag: Option<Drag>,
    /// A value being dragged in the properties panel (the world moves live; one op on release).
    live: Option<Live>,
    /// Typed values of the properties panel waiting for Enter or Apply; nothing of them is in the world yet.
    staged: Option<Staged>,
    /// Where the Apply button was drawn last frame (a press on it must not count as leaving the field).
    apply_at: Option<Rect>,
    /// Esc put a dragged number back: the rest of that drag changes nothing.
    voided: bool,
    /// The handle under the pointer this frame.
    pub hover: Option<Handle>,
    /// The prop menu's place while it is open (screen), and the turn its
    /// Rotate… item holds (degrees).
    menu_at: Option<Pos2>,
    pub turn_by: f32,
    /// Where the right button went down over the viewport and the camera
    /// then: a click (no move, no flight) opens the prop menu.
    rmb_from: Option<(Pos2, Vec3)>,
    /// The tint being typed in the Look section (nothing of it is in the mod until the field is left).
    tint_shown: Option<[f32; 3]>,
    /// What the texture lists are narrowed to.
    texture_filter: String,
}

impl Default for Props {
    fn default() -> Props {
        Props {
            tool: Tool::Move,
            snap_metres: SNAP_METRES,
            snap_degrees: SNAP_DEGREES,
            drag: None,
            live: None,
            staged: None,
            apply_at: None,
            voided: false,
            hover: None,
            menu_at: None,
            turn_by: 45.0,
            rmb_from: None,
            tint_shown: None,
            texture_filter: String::new(),
        }
    }
}

/// The solid name of placement `i`.
pub fn name(world: &World, i: usize) -> String {
    world.placements.get(i).and_then(|p| world.solids.get(p.solid)).map_or_else(|| format!("#{i}"), |s| s.name.clone())
}

/// Whether placement `i` is a knock-over prop (it carries its own
/// collision and is knocked about by cars).
pub fn knock_over(world: &World, i: usize) -> bool {
    world.smackables.iter().any(|p| p.placement == i)
}

/// What an action on the selection is called in the undo list: the one
/// prop's name, else the count.
#[cfg(test)]
pub(crate) fn label(s: &EditorState, verb: &str) -> String {
    label_of(&s.session.world, verb, &s.selection)
}

/// The pivot of the selection: the mean of the placements' origins.
pub fn pivot(s: &EditorState) -> Option<Vec3> {
    let pts: Vec<Vec3> = s.selection.iter().filter_map(|&i| edit::placement_parts(&s.session.world, i).map(|p| p.0)).collect();
    (!pts.is_empty()).then(|| pts.iter().sum::<Vec3>() / pts.len() as f32)
}

/// The mouse ray through screen point `at` of the viewport `rect`: the eye
/// and a unit direction.
pub fn screen_ray(s: &EditorState, rect: Rect, at: Pos2) -> (Vec3, Vec3) {
    let x = (at.x - rect.min.x) / rect.width().max(1.0) * 2.0 - 1.0;
    let y = 1.0 - (at.y - rect.min.y) / rect.height().max(1.0) * 2.0;
    let aspect = (rect.width() / rect.height().max(1.0)).max(1e-3);
    let inv = s.camera.view_projection(aspect).inverse();
    let (far, near) = (inv * Vec4::new(x, y, 1.0, 1.0), inv * Vec4::new(x, y, 0.0, 1.0));
    let dir = (far.truncate() / far.w - near.truncate() / near.w).normalize_or(s.camera.forward());
    (s.camera.position, dir)
}

/// Where the ray through `at` meets the ground (1.5 km at most).
pub fn ground_under(s: &EditorState, rect: Rect, at: Pos2) -> Option<Vec3> {
    let (eye, dir) = screen_ray(s, rect, at);
    edit::ray_ground(&s.session.world, eye, dir, 1500.0)
}

/// The camera's heading (degrees, the game's convention).
pub fn camera_heading(s: &EditorState) -> f32 {
    let f = s.camera.forward();
    f.y.atan2(f.x).to_degrees()
}

/// The heading (degrees) that turns a prop's front ([`FRONT`]) towards
/// `front` degrees (the game's convention: around +z from +x).
pub fn heading_facing(front: f32) -> f32 {
    wrap(front + 90.0)
}

/// Where a prop's front points (degrees) for a rotation.
pub fn front_of(rotation: Mat3) -> f32 {
    wrap(edit::heading_of(rotation) - 90.0)
}

/// The world direction of a rotation's front ([`FRONT`]), level (None:
/// the prop lies on its front or back).
pub fn front_dir(rotation: Mat3) -> Option<Vec3> {
    let f = -rotation.row(1);
    let flat = Vec3::new(f.x, f.y, 0.0);
    (flat.length() > 0.2).then(|| flat.normalize())
}

/// The heading that turns a prop standing at `at` to face the camera (its
/// front towards the eye; seen from straight above, the camera's own
/// heading turned round).
pub fn heading_to_camera(s: &EditorState, at: Vec3) -> f32 {
    let d = (s.camera.position - at).truncate();
    let front = if d.length() < 1e-3 { camera_heading(s) + 180.0 } else { d.y.atan2(d.x).to_degrees() };
    heading_facing(front)
}

/// The world length at `pivot` that is [`HANDLE_POINTS`] long on screen
/// in the viewport `rect` seen by `cam`.
fn handle_length(cam: &Camera, rect: Rect, pivot: Vec3) -> f32 {
    let d = cam.position.distance(pivot).max(0.5);
    // World metres per screen point at distance d; fov_y clamped only
    // against a degenerate camera, not to a size (the Top overview's is
    // about 2 degrees).
    let fov = cam.fov_y.clamp(1e-4, 3.0);
    d * 2.0 * (fov * 0.5).tan() / rect.height().max(1.0) * HANDLE_POINTS
}

/// Distance from `p` to the segment `a`–`b` (screen points).
fn to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let (ab, ap) = (b - a, p - a);
    let t = (ap.dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}

/// A turn of `degrees` about z through `pivot` applied to a position.
fn turn_about(p: Vec3, pivot: Vec3, degrees: f32) -> Vec3 {
    pivot + Mat3::from_rotation_z(degrees.to_radians()) * (p - pivot)
}

/// Wrap an angle difference into −180…180 degrees.
fn wrap(d: f32) -> f32 {
    (d + 180.0).rem_euclid(360.0) - 180.0
}

// ---- actions on the selection -------------------------------------------

/// The selected placements this mod can edit, with their keys. Another
/// mod's props are left out: an op group is made whole or not at all, so
/// one of them would refuse the rest.
fn editable(s: &EditorState) -> Vec<(usize, PropKey)> {
    s.selection.iter().filter_map(|&i| s.session.key_of(i).map(|k| (i, k))).collect()
}

/// What an action on placements `of` is called in the undo list: the one
/// prop's name, else the count.
fn label_of(world: &World, verb: &str, of: &[usize]) -> String {
    match of {
        [i] => format!("{verb} {}", name(world, *i)),
        sel => format!("{verb} {} props", sel.len()),
    }
}

/// Run `ops` on placements `of` as one undo step named for `verb`. None
/// (and the reason in the status bar) when refused or with nothing to do.
fn run_on(s: &mut EditorState, verb: &str, of: &[usize], ops: Vec<Op>) -> Option<Change> {
    if ops.is_empty() {
        if !s.selection.is_empty() {
            s.refuse(Refused::OtherMod.to_string());
        }
        return None;
    }
    let label = label_of(&s.session.world, verb, of);
    run(s, Op::Group { label, ops }).ok()
}

/// The placements the props an op added are in the world.
fn placements_of(s: &EditorState, added: &[PropKey]) -> Vec<usize> {
    added.iter().filter_map(|k| s.session.placement_of(k)).collect()
}

/// Delete the selection (Del).
pub fn delete_selection(s: &mut EditorState) {
    if s.selection.is_empty() {
        super::collision::remove_picked(s);
        return;
    }
    let (of, ops): (Vec<usize>, Vec<Op>) = editable(s).into_iter().map(|(i, key)| (i, Op::Delete { key })).unzip();
    if run_on(s, "Delete", &of, ops).is_some() {
        s.selection.clear();
    }
}

/// Copy the selection (Ctrl+D): around `at` when given (the ground under
/// the pointer), else one box width to the camera's right. The copies
/// become the selection.
pub fn duplicate_selection(s: &mut EditorState, at: Option<Vec3>) {
    let Some(pivot) = pivot(s) else { return };
    let shift = match at {
        Some(at) => at - pivot,
        None => {
            let r = s
                .selection
                .iter()
                .filter_map(|&i| edit::placement_sphere(&s.session.world, i))
                .map(|c| c.1)
                .fold(1.0, f32::max);
            (s.camera.right() * r * 1.2).truncate().extend(0.0)
        }
    };
    let (of, ops): (Vec<usize>, Vec<Op>) = editable(s)
        .into_iter()
        .filter_map(|(i, key)| {
            let (p, _) = edit::placement_parts(&s.session.world, i)?;
            Some((i, Op::Duplicate { key, position: p + shift }))
        })
        .unzip();
    if let Some(c) = run_on(s, "Duplicate", &of, ops) {
        s.selection = placements_of(s, &c.added);
    }
}

/// Stand each selected placement on the ground under it (End).
pub fn drop_selection(s: &mut EditorState) {
    let (of, ops): (Vec<usize>, Vec<Op>) =
        editable(s).into_iter().map(|(i, key)| (i, Op::DropToGround { key })).unzip();
    if run_on(s, "Drop to ground", &of, ops).is_some_and(|c| !c.changed) {
        s.refuse("No ground under the selection");
    }
}

/// Put the selection back as the original has it (the props this mod
/// moved or deleted; the others have nothing to go back to).
pub fn reset_selection(s: &mut EditorState) {
    let resettable = |s: &EditorState, i: usize| {
        let m = &s.session;
        matches!(edit::prop_state(&m.map, &m.folder, &m.world, &m.region, i), PropState::Moved | PropState::Deleted)
    };
    let (of, ops): (Vec<usize>, Vec<Op>) =
        editable(s).into_iter().filter(|(i, _)| resettable(s, *i)).map(|(i, key)| (i, Op::Reset { key })).unzip();
    if ops.is_empty() {
        if !s.selection.is_empty() {
            s.status = Refused::NotEdited.to_string();
        }
        return;
    }
    run_on(s, "Reset", &of, ops);
}

/// Put the region's texture `to` where the selection's models have `from` (the props whose model has no `from` are
/// left out; with none that can, the reason is in the status bar). One undo step.
pub fn swap_selection(s: &mut EditorState, from: &str, to: &str) {
    let mut why = None;
    let (of, ops): (Vec<usize>, Vec<Op>) = editable(s)
        .into_iter()
        .filter(|(i, _)| match s.session.world.check_swap(*i, from, to) {
            Ok(()) => true,
            Err(e) => {
                why = Some(e);
                false
            }
        })
        .map(|(i, key)| (i, Op::SwapTexture { key, from: from.into(), to: to.into() }))
        .unzip();
    match (ops.is_empty(), why) {
        (true, Some(e)) => s.status = e,
        _ => {
            run_on(s, "Swap texture", &of, ops);
        }
    }
}

/// Multiply the selection's colours by `tint` (None: take the tint back). One undo step.
pub fn tint_selection(s: &mut EditorState, tint: Option<[f32; 3]>) {
    let (of, ops): (Vec<usize>, Vec<Op>) =
        editable(s).into_iter().map(|(i, key)| (i, Op::TintProp { key, tint })).unzip();
    run_on(s, "Tint", &of, ops);
}

/// Take the swapped textures and the tint off the selection (Edit ▸ Revert look); the props with no look have
/// nothing to go back to.
pub fn revert_look_selection(s: &mut EditorState) {
    let (of, ops): (Vec<usize>, Vec<Op>) = editable(s)
        .into_iter()
        .filter(|(_, key)| s.session.map.looks.iter().any(|l| l.key == *key))
        .map(|(i, key)| (i, Op::RevertLook { key }))
        .unzip();
    if ops.is_empty() {
        if !s.selection.is_empty() {
            s.status = crate::studio::words::t(crate::studio::words::NOTHING_TO_REVERT).into();
        }
        return;
    }
    run_on(s, "Revert look", &of, ops);
}

/// Build (or rebuild) the collision of the selected props the mod added from their meshes (Edit ▸ Build collision
/// from mesh, the prop menu, the Properties panel): one undo step. The collision layer is shown so the result is
/// seen; what the build has to say (a thin or open mesh) goes in the status bar and stays in the panel.
pub fn build_collision_selection(s: &mut EditorState) {
    // Named `Prop` here: the key table test scans the sources for `Key::` paths.
    use ob_map::tools::map::ops::PropKey as Prop;
    let (of, ops): (Vec<usize>, Vec<Op>) = editable(s)
        .into_iter()
        .filter(|(_, k)| matches!(k, Prop::Added(_)))
        .map(|(i, key)| (i, Op::BuildMeshCollision { key, surface: None, levels: None, flip: None }))
        .unzip();
    if ops.is_empty() {
        s.status = Refused::NotAdded.to_string();
        return;
    }
    let label = label_of(&s.session.world, "Build collision", &of);
    if let Ok(c) = run(s, Op::Group { label, ops }) {
        if s.collision == super::collision::Show::Off {
            s.collision = super::collision::Show::All;
        }
        if !c.notes.is_empty() {
            s.status = format!("{} (check: {})", s.status, c.notes.join("; "));
        }
    }
}

/// The Collision section's mesh part for added prop `first`: what stands, the build and remove buttons, and the
/// warnings about its mesh.
fn mesh_section(s: &mut EditorState, ui: &mut Ui, first: usize, id: &str, editable: bool) {
    use ob_map::tools::map::ops::CollisionKey as Target;
    use ob_studio::mesh_collision::{Status, edit_of, status, check};
    let st = status(&s.session.map, &s.session.world, id, first);
    ui.horizontal(|ui| match &st {
        Status::None => tag(ui, "no collision from its mesh", colour(THEME_A.dim)),
        Status::Current { faces } => tag(ui, &format!("collision from its mesh: {faces} faces"), colour(THEME_A.ok)),
        Status::Moved { faces } => tag(ui, &format!("moved since built ({faces} faces): rebuild"), colour(THEME_A.warn)),
    });
    let built = edit_of(&s.session.map, id).map(|(_, e)| e.id().unwrap_or_default().to_string());
    ui.horizontal(|ui| {
        let text = if built.is_some() { "Rebuild collision from mesh" } else { "Build collision from mesh" };
        if ui.add_enabled(editable, egui::Button::new(text)).on_hover_text("Walls and floors from the model's triangles").clicked() {
            build_collision_selection(s);
        }
        if let Some(cid) = built
            && ui.add_enabled(editable, egui::Button::new("Remove")).clicked()
        {
            let _ = run(s, Op::RemoveCollision { target: Target::Drawn(cid) });
        }
    });
    for note in check(&s.session.world, first) {
        tag(ui, &note, colour(THEME_A.warn));
    }
}

/// The look the mod gives placement `i`.
fn look_of(s: &EditorState, i: usize) -> Option<&ob_map::tools::map::format::PropLook> {
    let key = s.session.key_of(i)?;
    s.session.map.looks.iter().find(|l| l.key == key && l.region.eq_ignore_ascii_case(&s.session.region))
}

/// Stand the selection upright (heading kept).
pub fn upright_selection(s: &mut EditorState) {
    let (of, ops): (Vec<usize>, Vec<Op>) = editable(s)
        .into_iter()
        .filter_map(|(i, key)| {
            let (position, r) = edit::placement_parts(&s.session.world, i)?;
            Some((i, Op::Place { key, position, rotation: edit::upright(edit::heading_of(r)) }))
        })
        .unzip();
    run_on(s, "Upright", &of, ops);
}

/// Turn the selection by `degrees` about its pivot (counter-clockwise
/// seen from above), one undo step ("Rotate 90°", "Rotate…").
pub fn rotate_selection(s: &mut EditorState, degrees: f32) {
    let Some(pivot) = pivot(s) else { return };
    let (of, ops): (Vec<usize>, Vec<Op>) = editable(s)
        .into_iter()
        .filter_map(|(i, key)| {
            let (p, r) = edit::placement_parts(&s.session.world, i)?;
            Some((i, Op::Place { key, position: turn_about(p, pivot, degrees), rotation: edit::turned(r, degrees) }))
        })
        .unzip();
    run_on(s, "Rotate", &of, ops);
}

/// Turn each selected prop where it stands so its front faces the
/// camera, one undo step ("Face camera").
pub fn face_camera_selection(s: &mut EditorState) {
    let (of, ops): (Vec<usize>, Vec<Op>) = editable(s)
        .into_iter()
        .filter_map(|(i, key)| {
            let (position, r) = edit::placement_parts(&s.session.world, i)?;
            let rotation = edit::with_heading(r, heading_to_camera(s, position));
            Some((i, Op::Place { key, position, rotation }))
        })
        .unzip();
    run_on(s, "Face camera", &of, ops);
}

/// Place a new prop of `solid` standing on the ground at `at`, facing
/// `heading`; it becomes the selection.
pub fn place_new(s: &mut EditorState, solid: &str, at: Vec3, heading: f32) -> Option<usize> {
    let op = Op::Add { solid: solid.into(), position: at, rotation: edit::upright(heading), id: None, ground: true };
    let c = run(s, op).ok()?;
    let i = placements_of(s, &c.added).first().copied();
    s.selection = i.into_iter().collect();
    i
}

/// A live edit of the selection: the placements are moved in the world
/// only (the viewer shows them at once, the mod is untouched) until
/// [`Live::finish`] puts them back and runs the result as one op.
#[derive(Clone, Debug, Default)]
struct Live {
    /// (placement, key, its transform before the edit), for the props
    /// this mod can edit, keyed before anything moved.
    starts: Vec<(usize, PropKey, Mat4)>,
}

impl Live {
    fn begin(s: &EditorState) -> Live {
        let w = &s.session.world;
        Live { starts: editable(s).into_iter().map(|(i, k)| (i, k, w.placements[i].transform)).collect() }
    }

    /// Each placement to `f(position, rotation)` of its start.
    fn set(&self, s: &mut EditorState, f: impl Fn(Vec3, Mat3) -> (Vec3, Mat3)) {
        for (i, _, t) in &self.starts {
            let (p, r) = ob_assets::world::parts_of(*t);
            let (p, r) = f(p, r);
            s.session.world.set_placement_transform(*i, ob_assets::world::transform_of(p, r));
        }
        s.session.world_changed = true;
    }

    /// Each placement moved by `delta` from its start and set down on the ground there (To surface).
    fn set_on_ground(&self, s: &mut EditorState, delta: Vec3) {
        let zs: Vec<f32> = self
            .starts
            .iter()
            .map(|(_, _, t)| super::validate::ground(s, (ob_assets::world::parts_of(*t).0 + delta).truncate()))
            .collect();
        for ((i, _, t), z) in self.starts.iter().zip(zs) {
            let (p, r) = ob_assets::world::parts_of(*t);
            let mut at = p + delta;
            at.z = z;
            s.session.world.set_placement_transform(*i, ob_assets::world::transform_of(at, r));
        }
        s.session.world_changed = true;
    }

    /// Each placement by `f(position, rotation)` from where it is now.
    fn nudge(&self, s: &mut EditorState, f: impl Fn(Vec3, Mat3) -> (Vec3, Mat3)) {
        for (i, ..) in &self.starts {
            let Some((p, r)) = edit::placement_parts(&s.session.world, *i) else { continue };
            let (p, r) = f(p, r);
            s.session.world.set_placement_transform(*i, ob_assets::world::transform_of(p, r));
        }
        s.session.world_changed = true;
    }

    /// Where each placement is now (its key, position, rotation); the
    /// placements back where they started.
    fn take_back(self, s: &mut EditorState) -> Vec<(usize, PropKey, Vec3, Mat3)> {
        let mut out = Vec::new();
        for (i, key, t) in self.starts {
            let Some(now) = s.session.world.placements.get(i).map(|p| p.transform) else { continue };
            if now != t {
                let (p, r) = ob_assets::world::parts_of(now);
                out.push((i, key, p, r));
                s.session.world.set_placement_transform(i, t);
                s.session.world_changed = true;
            }
        }
        out
    }

    /// End the edit: the moved placements as one op named for `verb`.
    fn finish(self, s: &mut EditorState, verb: &str) -> Option<Change> {
        let moved = self.take_back(s);
        let of: Vec<usize> = moved.iter().map(|m| m.0).collect();
        let ops = moved.into_iter().map(|(_, key, position, rotation)| Op::Place { key, position, rotation }).collect();
        if of.is_empty() { None } else { run_on(s, verb, &of, ops) }
    }
}

impl Props {
    /// Whether a handle drag is in progress (the viewport leaves the left
    /// button alone meanwhile).
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }


    /// The handles' world length at `pivot`: [`HANDLE_POINTS`] on screen,
    /// in any view (the Top overview's field of view is a couple of
    /// degrees, its camera kilometres away).
    fn handle_length(s: &EditorState, rect: Rect, pivot: Vec3) -> f32 {
        handle_length(&s.camera, rect, pivot)
    }

    /// The rotate ring's points (screen) around `pivot`.
    fn ring(s: &EditorState, rect: Rect, pivot: Vec3, radius: f32) -> Vec<Option<Pos2>> {
        (0..=48)
            .map(|k| {
                let a = k as f32 / 48.0 * std::f32::consts::TAU;
                project(s, rect, pivot + Vec3::new(a.cos(), a.sin(), 0.0) * radius)
            })
            .collect()
    }

    /// The handle under `p`.
    fn handle_at(&self, s: &EditorState, rect: Rect, pivot: Vec3, p: Pos2) -> Option<Handle> {
        let len = Self::handle_length(s, rect, pivot);
        let c = project(s, rect, pivot)?;
        match self.tool {
            Tool::Select => None,
            Tool::Move => (0..3)
                .filter_map(|k| {
                    let end = project(s, rect, pivot + Vec3::AXES[k] * len)?;
                    let d = to_segment(p, c, end);
                    (d < GRAB && end.distance(c) > 4.0).then_some((k, d))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(k, _)| Handle::Axis(k)),
            Tool::Rotate => {
                let pts = Self::ring(s, rect, pivot, len);
                let near = pts.windows(2).filter_map(|w| Some(to_segment(p, w[0]?, w[1]?))).fold(f32::MAX, f32::min);
                (near < GRAB).then_some(Handle::Ring)
            }
        }
    }

    /// The angle (degrees) about `pivot` at which the ray through `p` meets
    /// the level plane through it.
    fn ring_angle(s: &EditorState, rect: Rect, pivot: Vec3, p: Pos2) -> Option<f32> {
        let (eye, dir) = screen_ray(s, rect, p);
        if dir.z.abs() < 1e-4 {
            return None;
        }
        let t = (pivot.z - eye.z) / dir.z;
        if t <= 0.0 {
            return None;
        }
        let h = eye + dir * t - pivot;
        Some(h.y.atan2(h.x).to_degrees())
    }

    /// The handles of the selection in the viewport `rect`: drawn, and
    /// dragged with the left button (Shift at the start of a move drag
    /// or Alt copies the selection first; the snap mode is the editor's). True while the
    /// pointer is on a handle or a drag runs: the viewport must not pick
    /// with that click.
    pub fn handles(&mut self, s: &mut EditorState, ctx: &egui::Context, painter: &egui::Painter, rect: Rect) -> bool {
        self.hover = None;
        let Some(pivot) = (match &self.drag {
            Some(d) if !s.selection.is_empty() => Some(match d.handle {
                Handle::Ring => d.pivot,
                Handle::Axis(_) => pivot(s).unwrap_or(d.pivot),
            }),
            _ => pivot(s),
        }) else {
            if let Some(d) = self.drag.take() {
                d.live.take_back(s);
            }
            return false;
        };
        let (pointer, pressed, down, released) = ctx.input(|i| {
            (i.pointer.hover_pos(), i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released())
        });
        // Continue or end a drag.
        if self.drag.is_some() {
            if let Some(p) = pointer {
                self.drag_to(s, ctx, rect, p);
            }
            if released || !down {
                let d = self.drag.take().unwrap();
                d.release(s);
            }
            self.draw(s, painter, rect, pivot);
            return true;
        }
        let over = pointer.filter(|p| rect.contains(*p)).and_then(|p| self.handle_at(s, rect, pivot, p));
        self.hover = over;
        if pressed && let (Some(h), Some(p)) = (over, pointer) {
            self.begin(s, ctx, rect, h, p, pivot);
        }
        self.draw(s, painter, rect, pivot);
        over.is_some() || self.drag.is_some()
    }

    fn begin(&mut self, s: &mut EditorState, ctx: &egui::Context, rect: Rect, handle: Handle, from: Pos2, pivot: Vec3) {
        let copy = handle != Handle::Ring && ctx.input(|i| i.modifiers.shift || i.modifiers.alt);
        let copied = if copy { copy_in_place(s) } else { None };
        let verb = match (copied.is_some(), handle) {
            (true, _) => "Copy",
            (_, Handle::Ring) => "Rotate",
            _ => "Move",
        };
        let angle = Self::ring_angle(s, rect, pivot, from).unwrap_or(0.0);
        self.drag = Some(Drag { handle, from, live: Live::begin(s), pivot, angle, verb, copied });
    }

    fn drag_to(&mut self, s: &mut EditorState, _ctx: &egui::Context, rect: Rect, p: Pos2) {
        let mode = s.snap_mode;
        let snapping = mode.snaps();
        let (step_m, step_deg) = (self.snap_metres, self.snap_degrees);
        let Some(d) = self.drag.as_ref() else { return };
        let pivot = d.pivot;
        match d.handle {
            Handle::Axis(k) => {
                let len = Self::handle_length(s, rect, pivot);
                let (Some(c), Some(e)) = (project(s, rect, pivot), project(s, rect, pivot + Vec3::AXES[k] * len))
                else {
                    return;
                };
                let axis = e - c;
                let screen_len = axis.length();
                if screen_len < 4.0 {
                    return;
                }
                let mut by = (p - d.from).dot(axis / screen_len) / screen_len * len;
                if snapping {
                    // The pivot lands on the grid along the axis.
                    by = edit::snap(pivot[k] + by, step_m) - pivot[k];
                }
                let delta = Vec3::AXES[k] * by;
                if mode == SnapMode::Surface && k != 2 {
                    d.live.set_on_ground(s, delta);
                } else {
                    d.live.set(s, |p, r| (p + delta, r));
                }
            }
            Handle::Ring => {
                let Some(a) = Self::ring_angle(s, rect, pivot, p) else { return };
                let mut turn = wrap(a - d.angle);
                if snapping {
                    turn = edit::snap(turn, step_deg);
                }
                d.live.set(s, |p, r| (turn_about(p, pivot, turn), edit::turned(r, turn)));
            }
        }
    }

    fn draw(&self, s: &EditorState, painter: &egui::Painter, rect: Rect, pivot: Vec3) {
        let Some(c) = project(s, rect, pivot) else { return };
        let len = Self::handle_length(s, rect, pivot);
        let active = self.drag.as_ref().map(|d| d.handle).or(self.hover);
        match self.tool {
            Tool::Select => {}
            Tool::Move => {
                for k in 0..3 {
                    let Some(e) = project(s, rect, pivot + Vec3::AXES[k] * len) else { continue };
                    let hot = active == Some(Handle::Axis(k));
                    let col = if hot { colour(THEME_A.play) } else { AXIS[k] };
                    painter.line_segment([c, e], Stroke::new(if hot { 4.0 } else { 2.5 }, col));
                    // The arrow head.
                    let dir = (e - c).normalized();
                    let side = egui::vec2(-dir.y, dir.x) * 5.0;
                    painter.add(egui::Shape::convex_polygon(
                        vec![e + dir * 9.0, e + side, e - side],
                        col,
                        Stroke::NONE,
                    ));
                }
            }
            Tool::Rotate => {
                let hot = active == Some(Handle::Ring);
                let col = if hot { colour(THEME_A.play) } else { AXIS[2] };
                let pts = Self::ring(s, rect, pivot, len);
                for w in pts.windows(2) {
                    if let (Some(a), Some(b)) = (w[0], w[1]) {
                        painter.line_segment([a, b], Stroke::new(if hot { 3.5 } else { 2.0 }, col));
                    }
                }
                if let Some(d) = &self.drag
                    && let Some(&(i, ..)) = d.live.starts.first()
                    && let Some((_, r)) = edit::placement_parts(&s.session.world, i)
                {
                    painter.text(
                        c + egui::vec2(12.0, -12.0),
                        egui::Align2::LEFT_BOTTOM,
                        format!("{:.1}°", edit::heading_of(r)),
                        egui::FontId::proportional(13.0),
                        colour(THEME_A.ink),
                    );
                }
            }
        }
        self.draw_fronts(s, painter, rect, len);
        painter.circle_filled(c, 3.5, colour(THEME_A.play));
    }

    /// A small flat arrow at each selected prop's foot along its front
    /// ([`FRONT`]): where a sign's face looks, which way Face camera turns.
    fn draw_fronts(&self, s: &EditorState, painter: &egui::Painter, rect: Rect, len: f32) {
        let col = colour(THEME_A.lime);
        for (k, &i) in s.selection.iter().take(MAX_FRONTS).enumerate() {
            let Some((p, r)) = edit::placement_parts(&s.session.world, i) else { continue };
            let Some(dir) = front_dir(r) else { continue };
            let (Some(a), Some(b)) = (project(s, rect, p), project(s, rect, p + dir * len * 0.55)) else { continue };
            if a.distance(b) < 6.0 {
                continue;
            }
            let d = (b - a).normalized();
            let side = egui::vec2(-d.y, d.x) * 5.0;
            painter.line_segment([a, b - d * 6.0], Stroke::new(2.0, col));
            painter.add(egui::Shape::convex_polygon(vec![b + d * 3.0, b - d * 7.0 + side, b - d * 7.0 - side], col, Stroke::NONE));
            if k == 0 {
                painter.text(b + d * 6.0, egui::Align2::LEFT_CENTER, "front", egui::FontId::proportional(12.0), col);
            }
        }
    }

    /// The prop menu: a right-click on a prop in the viewport (one that
    /// does not fly the camera) selects it unless it is selected already
    /// and opens the menu there; Shift+F10 opens it at the selection.
    /// Its items act on the selection, each one undo step.
    pub fn context_menu(&mut self, s: &mut EditorState, ctx: &egui::Context, rect: Rect) {
        use egui::PointerButton::Secondary;
        let (pressed, clicked, at) =
            ctx.input(|i| (i.pointer.button_pressed(Secondary), i.pointer.button_clicked(Secondary), i.pointer.interact_pos()));
        if pressed {
            self.rmb_from = at.filter(|p| rect.contains(*p)).map(|p| (p, s.camera.position));
        }
        let mut open = false;
        if clicked
            && let Some((at, eye)) = self.rmb_from.take()
            && s.camera.position.distance(eye) < 1e-3
        {
            let (e, d) = screen_ray(s, rect, at);
            if let Some(hit) = super::viewport::pick_where(&s.session.world, e, d, &|i| super::views::view_hides(s, i)) {
                if !s.selection.contains(&hit.placement) {
                    s.selection = vec![hit.placement];
                }
                self.menu_at = Some(at);
                open = true;
            }
        }
        let key = !ctx.egui_wants_keyboard_input()
            && !s.selection.is_empty()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10));
        if key {
            self.menu_at = Some(pivot(s).and_then(|p| project(s, rect, p)).unwrap_or(rect.center()));
            open = true;
        }
        let Some(at) = self.menu_at else { return };
        let id = egui::Id::unique("editor.prop-menu");
        let shown = egui::Popup::new(id, ctx.clone(), egui::PopupAnchor::Position(at), egui::LayerId::new(egui::Order::Foreground, id))
            .kind(egui::PopupKind::Menu)
            .layout(egui::Layout::top_down_justified(egui::Align::Min))
            .style(egui::containers::menu::menu_style)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
            .show(|ui| self.menu_items(s, ui));
        if shown.is_none() || s.selection.is_empty() {
            self.menu_at = None;
            egui::Popup::close_id(ctx, id);
        }
    }

    /// The prop menu's items (also the Edit menu's turns, `menu`).
    pub fn menu_items(&mut self, s: &mut EditorState, ui: &mut Ui) {
        let what = label_of(&s.session.world, "", &s.selection);
        ui.label(RichText::new(what.trim()).small().color(colour(THEME_A.dim)));
        if ui.button("Rotate 90°").on_hover_text("A quarter turn to the left, seen from above").clicked() {
            rotate_selection(s, 90.0);
            ui.close();
        }
        ui.menu_button("Rotate…", |ui| {
            ui.horizontal(|ui| {
                ui.label("Turn by");
                let r = ui.add(egui::DragValue::new(&mut self.turn_by).range(-180.0..=180.0).speed(1.0).suffix("°"));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Turn").clicked() || enter {
                    rotate_selection(s, self.turn_by);
                    ui.close();
                }
            });
            ui.horizontal(|ui| {
                for (t, by) in [("−90°", -90.0), ("180°", 180.0), ("−15°", -15.0), ("+15°", 15.0)] {
                    if ui.button(t).clicked() {
                        rotate_selection(s, by);
                        ui.close();
                    }
                }
            });
            ui.label(
                RichText::new("Positive turns to the left, seen from above. The Heading in Properties sets it exactly.")
                    .small()
                    .color(colour(THEME_A.dim)),
            );
        });
        if ui.button("Face camera").on_hover_text("Turn its front (the arrow at its foot) towards you").clicked() {
            face_camera_selection(s);
            ui.close();
        }
        ui.separator();
        if ui.button("Drop to ground").clicked() {
            drop_selection(s);
            ui.close();
        }
        if ui.button("Build collision from mesh").clicked() {
            build_collision_selection(s);
            ui.close();
        }
        if ui.button("Duplicate").clicked() {
            duplicate_selection(s, None);
            ui.close();
        }
        if ui.button("Delete").clicked() {
            delete_selection(s);
            ui.close();
        }
    }

    /// The Props keys (not while a text field has the keyboard or the
    /// camera flies): Q / W / E tools, Del delete, End drop to ground,
    /// Ctrl+D duplicate at `cursor` (the ground under the pointer), Esc
    /// clears the selection.
    pub fn keys(&mut self, s: &mut EditorState, ctx: &egui::Context, cursor: Option<Vec3>) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        use egui::{Key, Modifiers};
        let hosted = super::menu::hosted(ctx);
        let (q, w, e, del, end, dup, esc) = ctx.input_mut(|i| {
            use crate::studio::bindings::consume;
            (
                consume(i, super::menu::Tool::Select.id()),
                consume(i, super::menu::Tool::Move.id()),
                consume(i, super::menu::Tool::Rotate.id()),
                consume(i, "editor.delete"),
                consume(i, "editor.drop"),
                !hosted && i.consume_key(Modifiers::COMMAND, Key::D),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        for (hit, tool) in [(q, Tool::Select), (w, Tool::Move), (e, Tool::Rotate)] {
            if hit {
                self.tool = tool;
            }
        }
        if del {
            delete_selection(s);
        }
        if end {
            drop_selection(s);
        }
        if dup {
            duplicate_selection(s, cursor);
        }
        if esc && self.drag.is_some() {
            self.cancel_drag(s);
        } else if esc && let Some(live) = self.live.take() {
            live.take_back(s);
            self.voided = true;
            s.status = crate::studio::words::t(crate::studio::words::DRAG_CANCELLED).into();
        } else if esc {
            if s.draw.is_some() {
                super::collision::step_back(s);
            } else {
                s.selection.clear();
                s.wall = None;
            }
        }
    }
}

impl Props {
    /// Esc during a handle drag: everything is put back exactly as it was before the press (a Shift copy is
    /// taken back too), and nothing is left on the undo stack.
    pub fn cancel_drag(&mut self, s: &mut EditorState) {
        let Some(d) = self.drag.take() else { return };
        d.live.take_back(s);
        if let Some(originals) = d.copied {
            s.session.undo();
            s.selection = originals.iter().filter_map(|k| s.session.placement_of(k)).collect();
        }
        s.status = crate::studio::words::t(crate::studio::words::DRAG_CANCELLED).into();
    }
}

impl Drag {
    /// The end of the drag: its result as one op.
    fn release(self, s: &mut EditorState) {
        let Some(originals) = self.copied else {
            self.live.finish(s, self.verb);
            return;
        };
        // Where each copy ended, then the copy taken back and made there.
        let copies: Vec<usize> = self.live.starts.iter().map(|st| st.0).collect();
        let ends: Vec<Option<Vec3>> =
            copies.iter().map(|&i| edit::placement_parts(&s.session.world, i).map(|p| p.0)).collect();
        self.live.take_back(s);
        s.session.undo();
        let ops: Vec<Op> = originals
            .into_iter()
            .zip(ends)
            .filter_map(|(key, at)| Some(Op::Duplicate { key, position: at? }))
            .collect();
        let of: Vec<usize> = ops
            .iter()
            .filter_map(|op| match op {
                Op::Duplicate { key, .. } => s.session.placement_of(key),
                _ => None,
            })
            .collect();
        if let Some(c) = run_on(s, self.verb, &of, ops) {
            s.selection = placements_of(s, &c.added);
        }
    }
}

/// Copies of the selection at the same places, one undo step; the copies
/// become the selection (the start of a Shift + move drag). The keys of
/// the props copied, in the copies' order (None: nothing copied).
fn copy_in_place(s: &mut EditorState) -> Option<Vec<PropKey>> {
    let (keys, ops): (Vec<PropKey>, Vec<Op>) = editable(s)
        .into_iter()
        .filter_map(|(i, key)| {
            let (p, _) = edit::placement_parts(&s.session.world, i)?;
            Some((key.clone(), Op::Duplicate { key, position: p }))
        })
        .unzip();
    let of = s.selection.clone();
    let c = run_on(s, "Copy", &of, ops)?;
    s.selection = placements_of(s, &c.added);
    (s.selection.len() == keys.len()).then_some(keys)
}

/// A section heading in the panel.
fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).strong().italics().color(colour(THEME_A.lime)));
}

/// A section heading with the Stack chip beside it when several enabled mods change the value (`stack`: this
/// placement's key and the published stack): a click shows the value's rows on Studio's Changes page.
fn heading_stacked(ui: &mut Ui, text: &str, stack: Option<(&crate::studio::stack::Index, &str, &str)>) {
    let n = stack.and_then(|(i, key, field)| i.count(ob_studio::changes::map::PLACEMENT, key, field).map(|n| (n, key, field)));
    match n {
        None => heading(ui, text),
        Some((n, key, field)) => {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(text).strong().italics().color(colour(THEME_A.lime)));
                if crate::studio::stack::chip(ui, n).clicked() {
                    crate::studio::stack::open(ui.ctx(), ob_studio::changes::map::PLACEMENT, key, field);
                }
            });
        }
    }
}

/// A small outlined tag.
pub fn tag(ui: &mut Ui, text: &str, col: Color32) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, col))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| ui.label(RichText::new(text).small().color(col)));
}

/// Did a value field finish its edit this frame (drag released, Enter,
/// focus lost, or a single click step)?
pub(super) fn finished(r: &egui::Response) -> bool {
    r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged() && !r.has_focus())
}

/// The width of the Look section's texture lists.
const LOOK_LIST_W: f32 = 170.0;

/// How wide `text` is on one line.
fn text_width(ui: &Ui, text: RichText) -> f32 {
    use egui::{FontSelection, TextWrapMode, WidgetText};
    WidgetText::from(text).into_galley(ui, Some(TextWrapMode::Extend), f32::INFINITY, FontSelection::Default).size().x
}

impl Props {
    /// The Look section: a texture list for each surface of the model, the tint and Revert look. The first selected
    /// prop is shown; a change goes to every selected prop this mod can edit.
    fn look_section(&mut self, s: &mut EditorState, ui: &mut Ui, first: usize, editable: bool) {
        use crate::studio::words;
        heading(ui, words::t(words::LOOK));
        let surfaces = s.session.world.look_surfaces(first);
        let look = look_of(s, first).cloned();
        let mut swap: Option<(String, String)> = None;
        if surfaces.is_empty() {
            ui.label(RichText::new(words::t(words::NO_SWAPPABLE)).small().color(colour(THEME_A.dim)));
        }
        ui.add_enabled_ui(editable, |ui| {
            for from in &surfaces {
                let now = look.as_ref().and_then(|l| l.swaps.iter().find(|w| w.from == *from)).map(|w| w.to.clone());
                let of = RichText::new(from).small().color(colour(THEME_A.dim));
                // A long texture name has a line of its own over its list.
                let own_line = text_width(ui, of.clone()) + LOOK_LIST_W + 40.0 > ui.available_width();
                if own_line {
                    ui.add(egui::Label::new(of.clone()).wrap());
                }
                ui.horizontal(|ui| {
                    if !own_line {
                        ui.label(of);
                    }
                    egui::ComboBox::from_id_salt(("look-texture", from))
                        .width(LOOK_LIST_W)
                        .selected_text(now.clone().unwrap_or_else(|| words::t(words::TEXTURE_AS_GAME).to_string()))
                        .show_ui(ui, |ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.texture_filter).hint_text(words::t(words::FIND_TEXTURE)));
                            if ui.selectable_label(now.is_none(), words::t(words::TEXTURE_AS_GAME)).clicked() {
                                swap = Some((from.clone(), from.clone()));
                                ui.close();
                            }
                            let want = self.texture_filter.to_ascii_lowercase();
                            let all = s.session.world.swap_choices(from);
                            let mut shown = 0;
                            for t in all.iter().filter(|t| want.is_empty() || t.to_ascii_lowercase().contains(&want)) {
                                if shown == 80 {
                                    ui.label(RichText::new(words::t(words::MORE_TEXTURES)).small().color(colour(THEME_A.dim)));
                                    break;
                                }
                                shown += 1;
                                if ui.selectable_label(now.as_deref() == Some(t.as_str()), t).clicked() {
                                    swap = Some((from.clone(), t.clone()));
                                    ui.close();
                                }
                            }
                        });
                });
            }
            // The tint: three numbers and the colour they make. Left or Enter in a field is one step.
            let current = look.as_ref().and_then(|l| l.tint).unwrap_or([1.0; 3]);
            let mut t = self.tint_shown.unwrap_or(current);
            let mut done = false;
            ui.horizontal(|ui| {
                ui.label(words::t(words::TINT)).on_hover_text(words::t(words::TINT_HINT));
                for (k, axis) in ["R", "G", "B"].into_iter().enumerate() {
                    let r = ui.add(
                        egui::DragValue::new(&mut t[k]).speed(0.01).range(0.0..=ob_map::tools::map::format::MAX_TINT).fixed_decimals(2).prefix(format!("{axis} ")),
                    );
                    done |= finished(&r);
                }
                let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                let (rect, _) = ui.allocate_exact_size(egui::vec2(28.0, 16.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(c(t[0]), c(t[1]), c(t[2])));
                ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, colour(THEME_A.dim)), egui::StrokeKind::Inside);
            });
            self.tint_shown = (t != current).then_some(t);
            if done && t != current {
                self.tint_shown = None;
                tint_selection(s, Some(t).filter(|t| *t != [1.0; 3]));
            }
        });
        if let Some((from, to)) = swap {
            self.texture_filter.clear();
            swap_selection(s, &from, &to);
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(editable && look.is_some(), egui::Button::new(words::t(words::REVERT_LOOK))).clicked() {
                revert_look_selection(s);
            }
        });
        ui.label(RichText::new(words::t(words::LOOK_NOTE)).small().color(colour(THEME_A.dim)));
    }
}

impl Panel for Props {
    /// The properties of the selection.
    fn ui(&mut self, s: &mut EditorState, ui: &mut Ui) {
        use ob_map::tools::map::ops::PropKey as Prop;
        if s.selection.is_empty()
            && let Some(live) = self.live.take()
        {
            live.take_back(s);
        }
        if !s.selection.is_empty() {
            s.wall = None;
        }
        if s.selection.is_empty() && super::collision::panel(s, ui) {
            return;
        }
        let Some(&first) = s.selection.first() else {
            ui.label(RichText::new("Nothing selected").color(colour(THEME_A.dim)));
            ui.label(
                RichText::new("Click a prop in the viewport or the tree, or drag one in from the prop browser.")
                    .small()
                    .color(colour(THEME_A.dim)),
            );
            // (With a place selected the Inspector shows that place's panel below: the lamps stay out of its way.)
            if s.places.selected.is_none() {
                super::lamps::section(s, ui);
                // A district chosen on the map has the room below: its panel follows this column.
                if !(s.districts.on && s.districts.selected.is_some()) {
                    super::road_edit::section(s, ui);
                }
            }
            return;
        };
        if first >= s.session.world.placements.len() {
            s.selection.clear();
            return;
        }
        let state = edit::prop_state(&s.session.map, &s.session.folder, &s.session.world, &s.session.region, first);
        let knock = knock_over(&s.session.world, first);
        // The name and its marks on one line; a name too long for that has a line of its own.
        let title = RichText::new(name(&s.session.world, first)).strong().color(colour(THEME_A.ink));
        let marks = if state == PropState::Original { 90.0 } else { 190.0 };
        let own_line = text_width(ui, title.clone()) + marks > ui.available_width();
        if own_line {
            ui.add(egui::Label::new(title.clone()).wrap());
        }
        ui.horizontal(|ui| {
            if !own_line {
                ui.label(title);
            }
            tag(ui, if knock { "knock-over" } else { "static" }, colour(THEME_A.dim));
            if state != PropState::Original {
                let col = match state {
                    PropState::Deleted => colour(THEME_A.err),
                    PropState::OtherMod => colour(THEME_A.warn),
                    _ => colour(THEME_A.lime),
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    tag(ui, state.name(), col);
                    // A hidden prop: the mods that hide it (the same value, "hidden").
                    if state == PropState::Deleted
                        && let Some(stack) = crate::studio::stack::published(ui.ctx())
                        && let Some(r) = s.session.world.placement_ref(&s.session.region, first)
                        && let key = ob_assets::mod_packs::placement_key(&r)
                        && let Some(n) = stack.count(ob_studio::changes::map::PLACEMENT, &key, "disabled")
                        && crate::studio::stack::chip(ui, n).clicked()
                    {
                        crate::studio::stack::open(ui.ctx(), ob_studio::changes::map::PLACEMENT, &key, "disabled");
                    }
                });
            }
        });
        let origin = match state {
            PropState::Added(_) => "Added by this map mod".to_string(),
            PropState::OtherMod => "Added by another map mod".to_string(),
            _ => match s.session.world.placement_ref(&s.session.region, first) {
                Some(r) => format!(
                    "Original placement · section {} · at {:.2}, {:.2}, {:.2}",
                    r.section, r.at.x, r.at.y, r.at.z
                ),
                None => String::new(),
            },
        };
        ui.label(RichText::new(origin).small().color(colour(THEME_A.dim)));
        let editable = !matches!(state, PropState::OtherMod | PropState::Deleted);
        if let Some(w) = super::lamps::shared_model_warning(s, first) {
            super::lamps::warning_ui(ui, &w);
        }
        ui.separator();

        // Position and rotation: values typed here wait for Enter or Apply (leaving the field or Esc puts them
        // back); dragging a number moves the prop live and is one step on release.
        let sel = s.selection.clone();
        if self.staged.as_ref().is_some_and(|st| st.of != sel) {
            self.staged = None;
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.voided = false;
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let on_apply = self.apply_at.is_some_and(|r| {
            ui.input(|i| i.pointer.primary_down() && i.pointer.hover_pos().is_some_and(|p| r.contains(p)))
        });
        // A field's end: apply on Enter, put back on anything else (a press on Apply is kept for its click).
        let mut apply = false;
        let mut revert = false;
        let mut end = |r: &egui::Response| {
            if r.lost_focus() {
                if enter {
                    apply = true;
                } else if !on_apply {
                    revert = true;
                }
            }
        };

        // The Stack chips: this prop's values that other enabled mods change too (Studio publishes the stack).
        let stack = crate::studio::stack::published(ui.ctx());
        let pkey = s.session.world.placement_ref(&s.session.region, first).map(|r| ob_assets::mod_packs::placement_key(&r));
        let stacked = |field| stack.as_deref().zip(pkey.as_deref()).map(|(i, k)| (i, k, field));
        heading_stacked(ui, "Position (m)", stacked("position"));
        let pivot = pivot(s).unwrap_or_default();
        let shown = self.staged.as_ref().and_then(|st| st.position).unwrap_or(pivot);
        let mut p = shown;
        let mut dropped = false;
        ui.add_enabled_ui(editable, |ui| {
            ui.horizontal(|ui| {
                for (k, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
                    ui.label(RichText::new(axis).color(AXIS[k]));
                    let r = ui.add(egui::DragValue::new(&mut p[k]).speed(0.05).fixed_decimals(2));
                    end(&r);
                    dropped |= r.drag_stopped();
                    if r.dragged() && p != shown && !self.voided {
                        let by = p - pivot;
                        self.live.get_or_insert_with(|| Live::begin(s)).nudge(s, |q, r| (q + by, r));
                    }
                }
            });
        });
        if p != shown && !self.live.is_some() {
            self.staged.get_or_insert(Staged { of: sel.clone(), position: None, heading: None }).position = Some(p);
        }

        heading_stacked(ui, "Rotation", stacked("heading"));
        let (_, rot) = edit::placement_parts(&s.session.world, first).unwrap_or((Vec3::ZERO, Mat3::IDENTITY));
        let h0 = edit::heading_of(rot);
        let h_shown = self.staged.as_ref().and_then(|st| st.heading).unwrap_or(h0);
        let mut h = h_shown;
        ui.add_enabled_ui(editable, |ui| {
            egui::Grid::new("prop-rotation").num_columns(2).show(ui, |ui| {
                ui.label("Heading");
                let r =
                    ui.add(egui::DragValue::new(&mut h).speed(0.5).range(-180.0..=180.0).suffix("°").fixed_decimals(1));
                end(&r);
                dropped |= r.drag_stopped();
                if r.dragged() && h != h_shown && !self.voided {
                    let turn = h - h0;
                    self.live.get_or_insert_with(|| Live::begin(s)).nudge(s, |q, r| (q, edit::turned(r, turn)));
                }
                ui.end_row();
                ui.label("Tilt");
                let t = edit::tilt_of(rot);
                ui.horizontal(|ui| {
                    ui.label(format!("{:.1}°, {:.1}°", t.x, t.y));
                    if ui.button("Upright").on_hover_text("Stand it straight, heading kept").clicked() {
                        upright_selection(s);
                    }
                });
                ui.end_row();
                ui.label("Ground");
                match edit::ground_gap(&s.session.world, first) {
                    Some(g) if g.abs() < 0.05 => tag(ui, "on the ground", colour(THEME_A.ok)),
                    Some(g) if g > 0.0 => tag(ui, &format!("{g:.2} m above the ground"), colour(THEME_A.warn)),
                    Some(g) => tag(ui, &format!("{:.2} m in the ground", -g), colour(THEME_A.warn)),
                    None => tag(ui, "no floor under it", colour(THEME_A.warn)),
                }
                ui.end_row();
            });
        });
        if h != h_shown && self.live.is_none() {
            self.staged.get_or_insert(Staged { of: sel.clone(), position: None, heading: None }).heading = Some(h);
        }
        // The end of a dragged number: one step. (Esc while dragging puts it back: `keys`.)
        if dropped && let Some(live) = self.live.take() {
            let verb = if h != h_shown { "Rotate" } else { "Move" };
            live.finish(s, verb);
        }
        // Apply: shown while values wait.
        if let Some(st) = self.staged.as_ref() {
            let r = ui.horizontal(|ui| {
                let b = ui.add(egui::Button::new(crate::studio::words::t(crate::studio::words::APPLY))).on_hover_text("Enter");
                ui.label(RichText::new(crate::studio::words::t(crate::studio::words::TYPED_VALUE_WAITING)).small().color(colour(THEME_A.dim)));
                b
            });
            self.apply_at = Some(r.inner.rect);
            if r.inner.clicked() {
                apply = true;
            }
            let _ = st;
        } else {
            self.apply_at = None;
        }
        if apply && let Some(st) = self.staged.take() {
            st.apply(s);
        } else if revert {
            self.staged = None;
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let resettable = matches!(state, PropState::Moved | PropState::Deleted);
            if ui.add_enabled(resettable, egui::Button::new("Reset to original")).clicked() {
                reset_selection(s);
            }
            if ui.add_enabled(editable, egui::Button::new("Duplicate")).on_hover_text(super::menu::duplicate_key(ui.ctx())).clicked() {
                duplicate_selection(s, None);
            }
            if ui.add_enabled(editable, egui::Button::new("Delete")).on_hover_text("Del").clicked() {
                delete_selection(s);
            }
        });
        ui.separator();
        self.look_section(s, ui, first, editable);
        ui.separator();
        heading(ui, "Collision");
        ui.label(RichText::new(if knock {
            "Knock-over props carry their own collision: it moves with the prop."
        } else {
            "Static scenery takes its collision with it: a moved piece blocks where it now stands, a deleted one nowhere."
        })
        .small()
        .color(colour(THEME_A.dim)));
        if let Some(Prop::Added(id)) = s.session.key_of(first) {
            mesh_section(s, ui, first, &id, editable);
        }
        if s.selection.len() > 1 {
            heading(ui, &format!("Selection ({})", s.selection.len()));
            ui.label(
                RichText::new("Ctrl+click adds. Moves and turns apply to all, around their centre.")
                    .small()
                    .color(colour(THEME_A.dim)),
            );
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ob_core::draw::camera::Camera;
    use ob_map::tools::map::format::{MapMod, PropEdit};

    /// A flat floor at z = 0 with two cones standing on it and a barrier
    /// 2 m above it (the library's `tools::map::edit` tests use the same).
    fn world() -> ob_assets::world::World {
        use glam::Mat4;
        let solid = |name: &str| ob_formats::formats::solid::Solid {
            name: name.into(),
            hash: ob_formats::formats::hash::bin_hash(name),
            bbox_min: [-0.5, -0.5, 0.0],
            bbox_max: [0.5, 0.5, 1.0],
            textures: Vec::new(),
            vertices: Vec::new(),
            normals: Vec::new(),
            light_materials: Vec::new(),
            indices: Vec::new(),
            materials: Vec::new(),
            mesh_flags: 0,
            markers: Vec::new(),
            light_markers: Vec::new(),
        };
        let mut w = ob_assets::world::World::flat(200.0);
        w.solids = vec![solid("XC_CONE_01"), solid("XC_BARRIER_03")];
        let place = |solid, at: Vec3| ob_assets::world::Placement {
            solid,
            low_solid: None,
            mid_solid: None,
            transform: Mat4::from_translation(at),
            section: 618,
            flags: 0,
            cull_radius: 5.0,
        };
        w.placements = vec![
            place(0, Vec3::new(10.0, 0.0, 0.0)),
            place(0, Vec3::new(20.0, 0.0, 0.0)),
            place(1, Vec3::new(30.0, 0.0, 2.0)),
        ];
        w
    }

    pub(crate) fn state() -> EditorState {
        let world = world();
        let camera = Camera::looking_at(Vec3::new(0.0, -20.0, 10.0), Vec3::new(10.0, 0.0, 0.0));
        EditorState::new("root".into(), "L4RA", "maps".into(), "my-map", MapMod::default(), world, camera)
    }

    /// The Stack chip beside Position when 3 enabled mods change it, and a click on it asks Studio for that value.
    #[test]
    fn the_stack_chip_sits_beside_a_stacked_value_and_a_click_asks_for_it() {
        use crate::studio::stack::{self, Index, Key, Open};
        use ob_studio::changes::{Clash, From};
        let mut s = state();
        s.selection = vec![0];
        let key = ob_assets::mod_packs::placement_key(&s.session.world.placement_ref("L4RA", 0).unwrap());
        let v = |x: f64| Some(toml::Value::Float(x));
        let clash = Clash {
            kind: ob_studio::changes::map::PLACEMENT,
            key: key.clone(),
            field: "position".into(),
            stack: vec![("".into(), v(0.0)), ("a".into(), v(1.0)), ("b".into(), v(2.0)), ("c".into(), v(3.0))],
            winner: From::Other("c".into()),
        };
        let ctx = egui::Context::default();
        let mut p = Props::default();
        let texts = |out: &egui::FullOutput, w: &str| {
            fn walk(s: &egui::Shape, w: &str, v: &mut Vec<egui::Pos2>) {
                match s {
                    egui::Shape::Text(t) if t.galley.text() == w => v.push(t.pos + t.galley.size() / 2.0),
                    egui::Shape::Vec(l) => l.iter().for_each(|s| walk(s, w, v)),
                    _ => {}
                }
            }
            let mut v = vec![];
            out.shapes.iter().for_each(|c| walk(&c.shape, w, &mut v));
            v
        };
        let input = |events: Vec<egui::Event>| egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(320.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut run = |p: &mut Props, s: &mut EditorState, events| {
            crate::editor::run_headless(&ctx, input(events), |ui| p.ui(s, ui))
        };
        // No stack published (the editor's own window), or the value is not stacked: no chip.
        let out = run(&mut p, &mut s, vec![]);
        assert!(texts(&out, "3 mods").is_empty());
        stack::publish(&ctx, std::sync::Arc::new(Index::default()));
        let out = run(&mut p, &mut s, vec![]);
        assert!(texts(&out, "3 mods").is_empty());
        stack::publish(&ctx, std::sync::Arc::new(Index::from_clashes(&[clash])));
        let out = run(&mut p, &mut s, vec![]);
        let at = texts(&out, "3 mods");
        assert_eq!(at.len(), 1, "one chip, beside Position only");
        let ev = |pressed| egui::Event::PointerButton {
            pos: at[0],
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(&mut p, &mut s, vec![egui::Event::PointerMoved(at[0])]);
        run(&mut p, &mut s, vec![ev(true)]);
        run(&mut p, &mut s, vec![ev(false)]);
        assert_eq!(stack::take_open(&ctx), Some(Open(Key::new("placement", &key, "position"))));
    }

    #[test]
    fn selection_actions_are_one_undo_step_each() {
        let mut s = state();
        let n = s.session.world.placements.len();
        // The floating barrier dropped to the ground.
        s.selection = vec![2];
        drop_selection(&mut s);
        assert!(s.session.world.placements[2].transform.w_axis.z.abs() < 1e-4);
        assert_eq!(s.session.undo.undo_label(), Some("Drop to ground XC_BARRIER_03"));
        // Two cones copied 5 m along y: the copies are selected.
        s.selection = vec![0, 1];
        duplicate_selection(&mut s, Some(Vec3::new(15.0, 5.0, 0.0)));
        assert_eq!(s.session.world.placements.len(), n + 2);
        assert_eq!(s.selection.len(), 2);
        assert!(s.selection.iter().all(|&i| i >= n));
        let at: Vec<Vec3> = s.selection.iter().map(|&i| s.session.world.placements[i].transform.w_axis.truncate()).collect();
        assert!(at.contains(&Vec3::new(10.0, 5.0, 0.0)) && at.contains(&Vec3::new(20.0, 5.0, 0.0)), "{at:?}");
        assert!(s.session.adds_changed);
        // Deleting a copy removes its add; deleting an original hides it.
        s.selection = vec![s.selection[0], 0];
        delete_selection(&mut s);
        assert_eq!(s.session.world.placements.len(), n + 1);
        assert!(s.session.map.props.iter().any(|e| matches!(e, PropEdit::Delete { .. })));
        assert!(s.selection.is_empty());
        // Undo takes back the delete only.
        assert!(crate::editor::undo::undo(&mut s));
        assert_eq!(s.session.world.placements.len(), n + 2);
        assert!(s.session.world.placements[0].flags & ob_assets::world::HIDDEN_FLAG == 0);
        // Reset the dropped barrier: back 2 m up, its edit gone.
        s.selection = vec![2];
        reset_selection(&mut s);
        assert_eq!(s.session.world.placements[2].transform.w_axis.z, 2.0);
        assert!(!s.session.map.props.iter().any(|e| matches!(e, PropEdit::Move { .. })));
    }

    #[test]
    fn a_new_prop_stands_on_the_ground_facing_the_heading() {
        let mut s = state();
        let i = place_new(&mut s, "XC_CONE_01", Vec3::new(5.0, 5.0, 0.3), 90.0).unwrap();
        assert_eq!(s.selection, vec![i]);
        let (p, r) = edit::placement_parts(&s.session.world, i).unwrap();
        assert!(p.z.abs() < 1e-4 && (edit::heading_of(r) - 90.0).abs() < 1e-3, "{p}");
        assert_eq!(s.session.undo.undo_label(), Some("Add XC_CONE_01"));
        assert!(place_new(&mut s, "NO_SUCH", Vec3::ZERO, 0.0).is_none());
    }

    /// One frame of the handles in a 1600 x 960 viewport with `events`.
    fn frame(p: &mut Props, s: &mut EditorState, ctx: &egui::Context, shift: bool, events: Vec<egui::Event>) -> bool {
        let rect = viewport();
        let mods = egui::Event::ModifiersChanged(egui::Modifiers { shift, ..Default::default() });
        let events = std::iter::once(mods).chain(events).collect();
        let input = egui::RawInput { screen_rect: Some(rect), events, ..Default::default() };
        let mut taken = false;
        let _ = crate::editor::run_headless(ctx, input, |ui| taken = p.handles(s, ui.ctx(), ui.painter(), rect));
        taken
    }

    fn viewport() -> Rect {
        Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 960.0))
    }

    fn button(at: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    /// Press at `from`, move to `to`, release: a handle drag.
    fn drag(p: &mut Props, s: &mut EditorState, shift: bool, from: Pos2, to: Pos2) {
        let ctx = egui::Context::default();
        frame(p, s, &ctx, shift, vec![egui::Event::PointerMoved(from)]);
        assert!(frame(p, s, &ctx, shift, vec![button(from, true)]), "no handle at {from:?}");
        assert!(p.dragging());
        frame(p, s, &ctx, shift, vec![egui::Event::PointerMoved(to)]);
        frame(p, s, &ctx, shift, vec![button(to, false)]);
        assert!(!p.dragging());
    }

    /// The Top overview over the test props.
    fn top(s: &mut EditorState) {
        let t = crate::editor::camera::TopView { centre: glam::Vec2::new(10.0, 0.0), half_height: 50.0 };
        s.camera = t.camera();
    }

    #[test]
    fn handles_are_their_screen_size_in_every_view() {
        let mut s = state();
        let rect = viewport();
        let pivot = Vec3::new(10.0, 0.0, 0.0);
        for look in ["perspective", "top"] {
            if look == "top" {
                top(&mut s);
            }
            let len = Props::handle_length(&s, rect, pivot);
            let (c, e) = (project(&s, rect, pivot).unwrap(), project(&s, rect, pivot + Vec3::X * len).unwrap());
            // The x axis seen square on in Top, at a slant in the 3D view.
            let on_screen = c.distance(e);
            assert!(on_screen <= HANDLE_POINTS + 1.0 && on_screen > HANDLE_POINTS * 0.5, "{look}: {on_screen}");
            if look == "top" {
                assert!((on_screen - HANDLE_POINTS).abs() < 1.0, "{on_screen}");
            }
        }
    }

    #[test]
    fn a_top_view_drag_moves_a_prop_as_one_op() {
        let mut s = state();
        top(&mut s);
        s.selection = vec![0];
        let mut p = Props::default();
        let rect = viewport();
        let pivot = Vec3::new(10.0, 0.0, 0.0);
        let len = Props::handle_length(&s, rect, pivot);
        let c = project(&s, rect, pivot).unwrap();
        let mid = project(&s, rect, pivot + Vec3::X * len * 0.6).unwrap();
        // 96 points to the right: 10 m at 50 m from the middle to the top.
        drag(&mut p, &mut s, false, mid, mid + egui::vec2(96.0, 0.0));
        let (at, _) = edit::placement_parts(&s.session.world, 0).unwrap();
        assert!((at.x - 20.0).abs() < 0.01 && at.y == 0.0 && at.z == 0.0, "{at} from {c:?}");
        assert_eq!(edit::snap(at.x, SNAP_METRES), at.x, "snapped");
        assert_eq!(s.session.undo.undo_label(), Some("Move XC_CONE_01"));
        assert!(matches!(s.session.map.props.as_slice(), [PropEdit::Move { position, .. }] if *position == at));
        // One step: undo puts it back where it stood.
        assert!(crate::editor::undo::undo(&mut s));
        assert_eq!(edit::placement_parts(&s.session.world, 0).unwrap().0, pivot);
        assert!(s.session.map.props.is_empty() && s.session.undo.undo_label().is_none());
    }

    #[test]
    fn a_ring_drag_turns_and_a_shift_drag_copies_in_one_step() {
        let mut s = state();
        top(&mut s);
        s.selection = vec![0];
        let rect = viewport();
        let pivot = Vec3::new(10.0, 0.0, 0.0);
        let len = Props::handle_length(&s, rect, pivot);
        let mut p = Props { tool: Tool::Rotate, ..Props::default() };
        let east = project(&s, rect, pivot + Vec3::X * len).unwrap();
        let north = project(&s, rect, pivot + Vec3::Y * len).unwrap();
        drag(&mut p, &mut s, false, east, north);
        let (at, r) = edit::placement_parts(&s.session.world, 0).unwrap();
        assert!(
            (edit::heading_of(r) - 90.0).abs() < 1e-3 && at.abs_diff_eq(pivot, 1e-4),
            "{at} {}",
            edit::heading_of(r)
        );
        assert_eq!(s.session.undo.undo_label(), Some("Rotate XC_CONE_01"));

        // Shift + move: a copy where the drag ends, the original kept.
        let n = s.session.world.placements.len();
        let steps = |s: &EditorState| {
            let mut u = s.session.undo.clone();
            std::iter::from_fn(|| u.undo()).count()
        };
        let before = steps(&s);
        p.tool = Tool::Move;
        let mid = project(&s, rect, pivot + Vec3::X * len * 0.6).unwrap();
        drag(&mut p, &mut s, true, mid, mid + egui::vec2(96.0, 0.0));
        assert_eq!(s.session.world.placements.len(), n + 1);
        assert_eq!(steps(&s), before + 1, "one step");
        assert_eq!(s.session.undo.undo_label(), Some("Copy XC_CONE_01"));
        assert_eq!(s.selection, vec![n]);
        let (copy, cr) = edit::placement_parts(&s.session.world, n).unwrap();
        assert!((copy.x - 20.0).abs() < 0.01 && (edit::heading_of(cr) - 90.0).abs() < 1e-3, "{copy}");
        assert!(edit::placement_parts(&s.session.world, 0).unwrap().0.abs_diff_eq(pivot, 1e-4));
        assert!(matches!(s.session.map.props.last(), Some(PropEdit::Add { position, .. }) if *position == copy));
    }

    #[test]
    fn esc_during_a_drag_puts_everything_back_exactly() {
        for copy in [false, true] {
            let mut s = state();
            top(&mut s);
            s.selection = vec![0];
            let mut p = Props::default();
            let rect = viewport();
            let pivot = Vec3::new(10.0, 0.0, 0.0);
            let len = Props::handle_length(&s, rect, pivot);
            let mid = project(&s, rect, pivot + Vec3::X * len * 0.6).unwrap();
            let (n, bytes, label) =
                (s.session.world.placements.len(), s.session.map.write(), s.session.undo.undo_label().map(String::from));
            let ctx = egui::Context::default();
            frame(&mut p, &mut s, &ctx, copy, vec![egui::Event::PointerMoved(mid)]);
            frame(&mut p, &mut s, &ctx, copy, vec![button(mid, true)]);
            frame(&mut p, &mut s, &ctx, copy, vec![egui::Event::PointerMoved(mid + egui::vec2(96.0, 0.0))]);
            assert!(p.dragging());
            assert_ne!(edit::placement_parts(&s.session.world, n * usize::from(copy)).unwrap().0, pivot, "copy {copy}: it moved live");
            let esc = egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            };
            let input = egui::RawInput { screen_rect: Some(rect), events: vec![esc], ..Default::default() };
            let _ = crate::editor::run_headless(&ctx, input, |ui| p.keys(&mut s, ui.ctx(), None));
            assert!(!p.dragging());
            frame(&mut p, &mut s, &ctx, copy, vec![button(mid, false)]);
            assert_eq!(edit::placement_parts(&s.session.world, 0).unwrap().0, pivot, "copy {copy}");
            assert_eq!(s.session.world.placements.len(), n, "copy {copy}: no copy left");
            assert_eq!(s.session.map.write(), bytes, "copy {copy}: the mod is as it was");
            assert_eq!(s.session.undo.undo_label().map(String::from), label, "copy {copy}: no undo step");
            assert_eq!(s.selection, vec![0], "copy {copy}");
        }
    }

    /// A drag of the x arrow of the floating barrier (placement 2) by 100 points under `mode`, with `alt` held.
    fn drag_barrier(mode: SnapMode, alt: bool) -> EditorState {
        let mut s = state();
        top(&mut s);
        s.selection = vec![2];
        s.snap_mode = mode;
        let mut p = Props::default();
        let rect = viewport();
        let pivot = Vec3::new(30.0, 0.0, 2.0);
        let len = Props::handle_length(&s, rect, pivot);
        let mid = project(&s, rect, pivot + Vec3::X * len * 0.6).unwrap();
        let ctx = egui::Context::default();
        let mods = |a| egui::Event::ModifiersChanged(egui::Modifiers { alt: a, ..Default::default() });
        let run = |p: &mut Props, s: &mut EditorState, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(rect), events, ..Default::default() };
            let _ = crate::editor::run_headless(&ctx, input, |ui| {
                p.handles(s, ui.ctx(), ui.painter(), rect);
            });
        };
        let to = mid + egui::vec2(100.0, 0.0);
        run(&mut p, &mut s, vec![mods(alt), egui::Event::PointerMoved(mid)]);
        run(&mut p, &mut s, vec![button(mid, true)]);
        run(&mut p, &mut s, vec![egui::Event::PointerMoved(to)]);
        run(&mut p, &mut s, vec![button(to, false)]);
        assert!(!p.dragging());
        s
    }

    #[test]
    fn the_snap_mode_decides_how_a_drag_lands() {
        let at = |s: &EditorState, i| edit::placement_parts(&s.session.world, i).unwrap().0;
        let keep = drag_barrier(SnapMode::KeepHeight, false);
        let (k, free) = (at(&keep, 2), at(&drag_barrier(SnapMode::Free, false), 2));
        assert_eq!(edit::snap(k.x, SNAP_METRES), k.x, "steps: {k}");
        assert_eq!(k.z, 2.0, "Keep height keeps it");
        assert!(free.x > 40.0 && edit::snap(free.x, SNAP_METRES) != free.x, "Free does not snap: {free}");
        assert_eq!(free.z, 2.0);
        let surface = at(&drag_barrier(SnapMode::Surface, false), 2);
        assert_eq!(surface.x, k.x, "To surface snaps to the same steps");
        assert_eq!(surface.z, 0.0, "and lands on the ground: {surface}");
        assert_eq!(SnapMode::Surface.next(), SnapMode::KeepHeight);
        assert_eq!(SnapMode::Free.next(), SnapMode::Surface);
    }

    #[test]
    fn alt_no_longer_frees_the_snap_and_alt_drag_copies() {
        // Alt held, Keep height: still on the steps, and a copy is made (the original stays).
        let s = drag_barrier(SnapMode::KeepHeight, true);
        assert_eq!(s.session.world.placements.len(), 4, "a copy");
        assert_eq!(s.session.undo.undo_label(), Some("Copy XC_BARRIER_03"));
        let (orig, copy) = (
            edit::placement_parts(&s.session.world, 2).unwrap().0,
            edit::placement_parts(&s.session.world, 3).unwrap().0,
        );
        assert_eq!(orig, Vec3::new(30.0, 0.0, 2.0));
        assert_eq!(edit::snap(copy.x, SNAP_METRES), copy.x, "Alt did not free the snap: {copy}");
    }

    #[test]
    fn typed_values_wait_for_apply_and_are_one_undo_step() {
        let mut s = state();
        s.selection = vec![0];
        let bytes = s.session.map.write();
        // Staged and then put back (leaving the field, Esc): the mod is untouched.
        let staged = Staged { of: vec![0], position: Some(Vec3::new(12.0, 3.0, 0.0)), heading: Some(90.0) };
        assert_eq!(s.session.map.write(), bytes);
        assert!(s.session.undo.undo_label().is_none());
        // Apply: position and heading together, one step.
        staged.clone().apply(&mut s);
        let (at, r) = edit::placement_parts(&s.session.world, 0).unwrap();
        assert_eq!(at, Vec3::new(12.0, 3.0, 0.0));
        assert!((edit::heading_of(r) - 90.0).abs() < 1e-3);
        assert_eq!(s.session.undo.undo_label(), Some("Edit XC_CONE_01"));
        assert!(crate::editor::undo::undo(&mut s));
        assert_eq!(s.session.map.write(), bytes, "one undo step takes all of it back");
        // Staged for another selection is not applied.
        s.selection = vec![1];
        staged.apply(&mut s);
        assert_eq!(s.session.map.write(), bytes);
    }

    #[test]
    fn the_panel_moves_by_ops_and_another_mods_props_are_left_out() {
        let mut s = state();
        // Placement 3: added by another mod (not this one's to edit).
        let i = s.session.world.add_placement("XC_CONE_01", glam::Mat4::from_translation(Vec3::Y * 5.0)).unwrap();
        s.session.world.map_overlay.added.insert(i, ("other".into(), "a1".into()));
        s.selection = vec![i, 1];
        assert_eq!(s.session.key_of(i), None);
        delete_selection(&mut s);
        assert_eq!(s.session.undo.undo_label(), Some("Delete XC_CONE_01"), "{}", s.status);
        assert!(matches!(s.session.map.props.as_slice(), [PropEdit::Delete { .. }]));
        assert!(s.selection.is_empty());
        assert!(crate::editor::undo::undo(&mut s));

        // Live: the world moves, the mod waits for the end of the edit.
        s.selection = vec![0, 1];
        let live = Live::begin(&s);
        live.nudge(&mut s, |p, r| (p + Vec3::Z, r));
        assert_eq!(s.session.world.placements[0].transform.w_axis.z, 1.0);
        assert!(s.session.map.props.is_empty());
        live.finish(&mut s, "Move");
        assert_eq!(s.session.undo.undo_label(), Some("Move 2 props"));
        assert_eq!(s.session.map.props.len(), 2);
        assert_eq!(s.session.world.placements[1].transform.w_axis.z, 1.0);
        // Upright and reset are ops too; reset leaves the unedited alone.
        s.selection = vec![0, 2];
        reset_selection(&mut s);
        assert_eq!(s.session.undo.undo_label(), Some("Reset XC_CONE_01"));
        assert_eq!(s.session.world.placements[0].transform.w_axis.z, 0.0);
        s.selection = vec![2];
        reset_selection(&mut s);
        assert_eq!(s.status, Refused::NotEdited.to_string());
    }

    #[test]
    fn angles_wrap_and_turn_about_a_pivot() {
        assert_eq!(wrap(190.0), -170.0);
        assert_eq!(wrap(-190.0), 170.0);
        assert_eq!(wrap(45.0), 45.0);
        let p = turn_about(Vec3::new(2.0, 1.0, 5.0), Vec3::new(1.0, 1.0, 0.0), 90.0);
        assert!(p.abs_diff_eq(Vec3::new(1.0, 2.0, 5.0), 1e-5), "{p}");
        // A position and its rotation turn the same way.
        let r = edit::turned(Mat3::IDENTITY, 90.0);
        assert!(r.row(0).abs_diff_eq(turn_about(Vec3::X, Vec3::ZERO, 90.0), 1e-5));
    }

    #[test]
    fn a_point_near_a_segment() {
        let (a, b) = (Pos2::new(0.0, 0.0), Pos2::new(10.0, 0.0));
        assert_eq!(to_segment(Pos2::new(5.0, 3.0), a, b), 3.0);
        assert_eq!(to_segment(Pos2::new(-4.0, 3.0), a, b), 5.0);
    }

    /// The prop menu's turns: each is one undo step, named for the prop,
    /// and undo puts the prop back as it was.
    #[test]
    fn the_prop_menus_turns_are_one_undo_step_each() {
        let mut s = state();
        s.selection = vec![0];
        let start = s.session.world.placements[0].transform;
        let heading = |s: &EditorState| edit::heading_of(edit::placement_parts(&s.session.world, 0).unwrap().1);
        rotate_selection(&mut s, 90.0);
        assert!((heading(&s) - 90.0).abs() < 1e-3, "{}", heading(&s));
        assert_eq!(s.session.undo.undo_label(), Some("Rotate XC_CONE_01"));
        rotate_selection(&mut s, -15.0);
        assert!((heading(&s) - 75.0).abs() < 1e-3);
        // Face camera: the front (local −y) towards the eye at (0, −20).
        face_camera_selection(&mut s);
        assert_eq!(s.session.undo.undo_label(), Some("Face camera XC_CONE_01"));
        let (at, r) = edit::placement_parts(&s.session.world, 0).unwrap();
        let to_eye = (s.camera.position - at).truncate().normalize();
        let front = front_dir(r).unwrap().truncate();
        assert!(front.dot(to_eye) > 0.9999, "front {front} towards {to_eye}");
        assert!((at - Vec3::new(10.0, 0.0, 0.0)).length() < 1e-4, "turned where it stands");
        for _ in 0..3 {
            assert!(crate::editor::undo::undo(&mut s));
        }
        assert!(s.session.world.placements[0].transform.abs_diff_eq(start, 1e-4), "undone");
        // Two props turn about their centre.
        s.selection = vec![0, 1];
        rotate_selection(&mut s, 180.0);
        let a = s.session.world.placements[0].transform.w_axis.truncate();
        assert!((a - Vec3::new(20.0, 0.0, 0.0)).length() < 1e-3, "{a}");
        assert_eq!(s.session.undo.undo_label(), Some("Rotate 2 props"));
    }

    /// A new prop from the browser shows its front to the camera.
    #[test]
    fn a_dropped_prop_faces_the_camera() {
        let mut s = state();
        let at = Vec3::new(10.0, 10.0, 0.0);
        let h = heading_to_camera(&s, at);
        let i = place_new(&mut s, "XC_CONE_01", at, h).unwrap();
        let (p, r) = edit::placement_parts(&s.session.world, i).unwrap();
        let to_eye = (s.camera.position - p).truncate().normalize();
        assert!(front_dir(r).unwrap().truncate().dot(to_eye) > 0.9999);
        assert!((front_of(r) - to_eye.y.atan2(to_eye.x).to_degrees()).abs() < 1e-2);
    }

    /// A right-click on a prop (the camera not flown) selects it and opens
    /// the prop menu there; on empty ground, or after a flight, nothing.
    #[test]
    fn a_right_click_on_a_prop_opens_its_menu() {
        let mut s = state();
        let mut p = Props::default();
        let ctx = egui::Context::default();
        let rect = viewport();
        let run = |p: &mut Props, s: &mut EditorState, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(rect), events, ..Default::default() };
            let _ = crate::editor::run_headless(&ctx, input, |ui| p.context_menu(s, ui.ctx(), rect));
        };
        let rmb = |at: Pos2, pressed: bool| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        };
        let on = project(&s, rect, Vec3::new(20.0, 0.0, 0.5)).unwrap();
        let ground = project(&s, rect, Vec3::new(40.0, 40.0, 0.0)).unwrap();
        // Empty ground: no menu.
        run(&mut p, &mut s, vec![egui::Event::PointerMoved(ground), rmb(ground, true)]);
        run(&mut p, &mut s, vec![rmb(ground, false)]);
        assert!(p.menu_at.is_none() && s.selection.is_empty());
        // Flown between press and release: no menu.
        run(&mut p, &mut s, vec![egui::Event::PointerMoved(on), rmb(on, true)]);
        s.camera.position.x += 1.0;
        run(&mut p, &mut s, vec![rmb(on, false)]);
        assert!(p.menu_at.is_none());
        s.camera.position.x -= 1.0;
        // A click on the second cone: it is selected, the menu is open.
        run(&mut p, &mut s, vec![rmb(on, true)]);
        run(&mut p, &mut s, vec![rmb(on, false)]);
        assert_eq!(s.selection, vec![1]);
        assert_eq!(p.menu_at, Some(on));
        run(&mut p, &mut s, vec![]);
        assert!(p.menu_at.is_some(), "stays open");
        // Shift+F10 opens it at the selection too.
        let mut q = Props::default();
        let key = egui::Event::Key {
            key: egui::Key::F10,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        };
        run(&mut q, &mut s, vec![key]);
        assert!(q.menu_at.is_some());
    }

}
