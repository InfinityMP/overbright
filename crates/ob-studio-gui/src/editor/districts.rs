//! The districts layer of the World view (View ▸ Districts; docs/modding/map-editor.md, "Districts"): the thirteen
//! neighbourhoods of Bayview's free roam drawn as outlines over the view, each named as the game names it, read only.
//! A click on a name (in the view, or on its row in the tree's Districts branch, which the keyboard and the pad reach
//! like any row) selects the district and opens its panel in the Properties column. What a district is and what reads
//! it: [`ob_studio::districts`]. Nothing here writes: a district is route data of the region, which a pack changes only
//! by carrying the whole file.

use egui::{Pos2, Rect, RichText, Stroke, Ui};
use glam::{Vec2, Vec3};
use ob_look::theme::THEME_A;
use ob_studio::districts::{self, District};

use super::collision::Proj;
use super::overlay::{colour, label2d};
use super::state::EditorState;

/// The layer's state (view state, never in the mod).
#[derive(Default)]
pub struct Layer {
    pub on: bool,
    items: Option<Result<Vec<District>, String>>,
    /// The selected district (an index into [`Layer::districts`]).
    pub selected: Option<usize>,
}

impl Layer {
    /// Read the districts on first use (they exist only in free roam's region).
    pub fn ensure(&mut self, root: &std::path::Path, region: &str) {
        if self.items.is_none() {
            self.items = Some(if region.eq_ignore_ascii_case(ob_studio::places::REGION) {
                Ok(districts::load(root))
            } else {
                Err(format!("The districts are in free roam's region ({}); this mod is on {region}", ob_studio::places::REGION))
            });
        }
    }

    /// Take these districts as the layer's (what a test or another source reads).
    pub fn feed(&mut self, districts: Vec<District>) {
        self.items = Some(Ok(districts));
    }

    /// Forget what was read (another mod, another region).
    pub fn reset(&mut self) {
        self.items = None;
        self.selected = None;
    }

    pub fn districts(&self) -> &[District] {
        match &self.items {
            Some(Ok(v)) => v,
            _ => &[],
        }
    }

    /// Why there are no districts.
    pub fn problem(&self) -> Option<&str> {
        match &self.items {
            Some(Err(e)) => Some(e),
            _ => None,
        }
    }
}

/// The screen points of a district's outline, closed; None where a point is behind the camera.
fn screen(d: &District, proj: &Proj) -> Vec<Option<Pos2>> {
    d.outline.iter().map(|p| proj.at(Vec3::new(p.x, p.y, d.z))).collect()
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
        let Some(proj) = Proj::of(s, ctx, rect) else { return false };
        let hover = ctx.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));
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
            if let Some(at) = proj.at(Vec3::new(d.centre.x, d.centre.y, d.z)).filter(|a| rect.expand(40.0).contains(*a)) {
                late.push((i, at, d.name.replace('_', " "), chosen));
            }
        }
        let mut taken = false;
        for (i, at, name, chosen) in late {
            label2d(painter, at, &name, if chosen { colour::SELECT } else { colour::INK });
            // The name's pill is the click target (the outlines are too large to take clicks from the props).
            let w = painter.layout_no_wrap(name.clone(), egui::FontId::proportional(13.0), colour::INK).size().x;
            let pill = Rect::from_center_size(at, egui::vec2(w + 12.0, 20.0));
            if free && hover.is_some_and(|h| pill.contains(h)) {
                taken = true;
                if ctx.input(|i| i.pointer.primary_clicked()) {
                    s.districts.selected = Some(i);
                    ctx.request_repaint();
                }
            }
        }
        if let Some(e) = s.districts.problem() {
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
                    s.districts.on = true;
                    s.districts.selected = Some(i);
                }
                if let Some(i) = go {
                    s.districts.on = true;
                    s.districts.selected = Some(i);
                    let c: Vec2 = s.districts.districts()[i].centre;
                    s.goal = Some(super::views::Goal::At(c));
                }
            });
    }
}

/// What the panel says about itself, under the facts.
pub const READ_ONLY_NOTE: &str = "Read only: a district is part of the region's route data. A pack changes it only by carrying that whole file (world/L4RA/routes/paths.toml), which Studio does not edit yet.";

/// The selected district's panel in the Properties column.
pub struct DistrictsPanel;

impl super::state::Panel for DistrictsPanel {
    fn ui(&mut self, s: &mut EditorState, ui: &mut Ui) {
        if !s.districts.on {
            return;
        }
        let Some(d) = s.districts.selected.and_then(|i| s.districts.districts().get(i)).cloned() else { return };
        let (ink, dim, lime) = (
            super::props::colour(THEME_A.ink),
            super::props::colour(THEME_A.dim),
            super::props::colour(THEME_A.lime),
        );
        ui.separator();
        ui.heading(RichText::new(format!("District: {}", d.name)).italics().color(lime));
        let shape = if d.polygon { format!("{} corners", d.outline.len()) } else { "its ground box".to_string() };
        ui.label(RichText::new(format!("{shape} · {:.0} m² · middle at {:.1}, {:.1}", d.area, d.centre.x, d.centre.y)).small().color(dim));
        ui.label(RichText::new(format!("Box {:.0}, {:.0} to {:.0}, {:.0} · name 0x{:08X}", d.min.x, d.min.y, d.max.x, d.max.y, d.hash)).small().color(dim));
        ui.label(RichText::new(d.effect()).color(ink));
        ui.label(RichText::new(READ_ONLY_NOTE).small().color(dim));
    }
}
