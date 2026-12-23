//! The HUD as a picture for Studio's HUD view: each top-level element's place and canvas rectangle under a layout
//! (docs/modding/hud-layout.md). The HUD is stepped with a representative race so every element shows, and its
//! quads are read back with the element they belong to; nothing is drawn and nothing is kept.

use glam::Vec2;

use super::{Hud, Input, package_for};
use crate::frontend::feng::layout::{layout_tagged, with_hud_layout};
use ob_assets::hud_layout::{Adjust, HudLayout};
use ob_core::race_mode::RaceMode;

use super::super::Assets;

/// The race modes whose HUD package differs, in the order the view offers them.
pub const MODES: [RaceMode; 4] = [RaceMode::FreeRoam, RaceMode::Drag, RaceMode::Drift, RaceMode::StreetX];

/// One top-level element of a HUD package, as the view shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The package without `.fng` (`HUD_SingleRace`).
    pub package: String,
    /// The element's object id, as `hud-layout.toml` keys it.
    pub guid: u32,
    /// The picture or kind the object is named by, for the list.
    pub label: String,
    /// Where the native rule puts it on a wide screen (x, y: -1, 0, 1), with the layout's anchor applied.
    pub place: (i8, i8),
    /// The element's rectangle on the 640 × 480 canvas, offsets and size already applied (corners, top left first).
    pub rect: [Vec2; 2],
    /// An in-game HUD element (moved by the HUD's reach, not the front end's).
    pub hud: bool,
}

/// The package the view shows for `mode`.
pub fn package_name(assets: &Assets, mode: RaceMode) -> Option<String> {
    let n = package_for(mode);
    assets.package(n).map(|p| p.name.trim_end_matches(".fng").to_string())
}

/// The elements `mode`'s HUD shows under `layout`, by object id. An element a layout hides is still listed (the view
/// draws it as a ghost), so its offsets can be changed back.
pub fn parts(assets: &Assets, mode: RaceMode, layout: &HudLayout) -> Vec<Part> {
    let Some(package) = assets.package(package_for(mode)).or_else(|| assets.package(super::PACKAGE)) else {
        return Vec::new();
    };
    let name = package.name.trim_end_matches(".fng").to_string();
    let mut shown = layout.clone();
    if let Some(entries) = shown.objects.get_mut(&name) {
        for a in entries.values_mut() {
            *a = Adjust { hidden: false, ..*a };
        }
    }
    let mut hud = Hud::default();
    let mut input = Input {
        race: mode,
        racing: true,
        career: true,
        racers: 6,
        field: 6,
        laps: 3,
        speed: 40.0,
        rpm: 5200.0,
        redline: 7000.0,
        max_rpm: 8000.0,
        gear: 3,
        clock: 62.0,
        ..Default::default()
    };
    input.options.gauges = true;
    input.options.map = true;
    let quads = with_hud_layout(shown, || {
        // Long enough for the elements that slide in to be in place.
        for step in 0..8 {
            hud.step(assets, &input, step as f32 * 400.0);
            input.clock += 0.4;
        }
        layout_tagged(assets, package, &hud.state, 3200.0)
    });
    let mut out: Vec<Part> = Vec::new();
    for (guid, q) in quads {
        if q.place.fill || q.angle != 0.0 {
            continue;
        }
        let (lo, hi) = (q.rect[0].min(q.rect[1]), q.rect[0].max(q.rect[1]));
        if let Some(p) = out.iter_mut().find(|p| p.guid == guid) {
            p.rect = [p.rect[0].min(lo), p.rect[1].max(hi)];
            continue;
        }
        let at = |v: Vec2| format!("{} × {} at {}, {}", v.x as i32, v.y as i32, lo.x as i32, lo.y as i32);
        let object = package.objects.iter().find(|o| o.guid == guid);
        let label = object
            .and_then(|o| package.resources.get(o.resource as usize))
            .map(|r| r.name.clone())
            .filter(|n| !n.is_empty() && !n.starts_with('('))
            .unwrap_or_else(|| format!("Box {}", at(hi - lo)));
        // The minimap's many car, cop and route markers are not elements to place one by one.
        if label.starts_with("Minimap_Icon") {
            continue;
        }
        out.push(Part {
            package: name.clone(),
            guid,
            label,
            place: (q.place.x, q.place.y),
            rect: [lo, hi],
            hud: q.place.hud,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The elements of every mode's HUD, on the real game's files: some show, each has a rectangle on the canvas,
    /// and an anchor in the layout is the place the element reports.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn every_mode_has_parts_and_an_anchor_moves_one() {
        let assets = Assets::load(&crate::testkit::game_root()).unwrap();
        for mode in MODES {
            let native = parts(&assets, mode, &HudLayout::default());
            assert!(native.len() >= 3, "{mode:?}: {} parts", native.len());
            for p in &native {
                assert!(p.rect[0].x <= p.rect[1].x && p.rect[0].y <= p.rect[1].y);
            }
            let first = &native[0];
            let mut l = HudLayout::default();
            l.objects
                .entry(first.package.clone())
                .or_default()
                .insert(first.guid, Adjust { anchor: Some((1, 1)), dx: 10.0, ..Default::default() });
            let moved = parts(&assets, mode, &l);
            let again = moved.iter().find(|p| p.guid == first.guid).unwrap();
            assert_eq!(again.place, (1, 1));
            assert!((again.rect[0].x - first.rect[0].x - 10.0).abs() < 0.5, "an offset moves the rectangle");
            // Hidden: still listed.
            l.objects.get_mut(&first.package).unwrap().get_mut(&first.guid).unwrap().hidden = true;
            assert!(parts(&assets, mode, &l).iter().any(|p| p.guid == first.guid));
        }
    }

    /// The sizes of the resolution matrix (scripts/checks/resolutions.py, `MATRIX`).
    fn matrix() -> Vec<(u32, u32)> {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/checks/resolutions.py")).unwrap();
        let body = text.split("MATRIX = [").nth(1).unwrap().split("\n]").next().unwrap();
        let mut out = Vec::new();
        for part in body.split('(').skip(1) {
            let mut it = part.split(|c: char| !c.is_ascii_digit()).filter(|t| !t.is_empty());
            if let (Some(w), Some(h)) = (it.next(), it.next()) {
                out.push((w.parse().unwrap(), h.parse().unwrap()));
            }
        }
        out
    }

    /// Anchors hold on every size of the resolution matrix: with every top-level element anchored to each side in
    /// turn (the HUD Layout setting Centered and Full Width), no element that was on the screen leaves it, an element
    /// anchored to a side is never farther from it than the same element centred, and at 4:3 nothing moves.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn anchors_hold_on_every_size_of_the_resolution_matrix() {
        use ob_assets::hud_layout::ANCHORS;
        use ob_core::draw::ui_frame::{Place, UiFrame};
        let sizes = matrix();
        assert!(sizes.len() >= 25, "{} sizes read", sizes.len());
        let assets = Assets::load(&crate::testkit::game_root()).unwrap();
        let mut checked = 0;
        for mode in MODES {
            let native = parts(&assets, mode, &HudLayout::default());
            for anchor in ANCHORS {
                let mut l = HudLayout::default();
                for p in &native {
                    l.objects.entry(p.package.clone()).or_default().insert(p.guid, Adjust { anchor: Some(anchor), ..Default::default() });
                }
                let anchored = parts(&assets, mode, &l);
                assert_eq!(anchored.len(), native.len(), "{mode:?} {anchor:?}: anchoring changes what is drawn");
                for &(w, h) in &sizes {
                    for full in [false, true] {
                        let frame = UiFrame::with_hud((w, h), full);
                        let px = |p: &Part, place: Place| {
                            let (a, b) = (frame.to_pixels(p.rect[0], place), frame.to_pixels(p.rect[1], place));
                            (a.min(b), a.max(b))
                        };
                        for (n, a) in native.iter().zip(&anchored) {
                            assert_eq!(a.guid, n.guid);
                            assert_eq!(a.rect, n.rect, "an anchor moves no canvas coordinate");
                            let place = Place { x: a.place.0, y: a.place.1, fill: false, stretch: false, hud: a.hud, bleed: false };
                            assert_eq!(a.place, anchor, "{mode:?} {}: the anchor is the place", a.label);
                            let (lo, hi) = px(a, place);
                            let (nlo, nhi) = px(n, Place { x: n.place.0, y: n.place.1, fill: false, stretch: false, hud: n.hud, bleed: false });
                            let inside = |lo: Vec2, hi: Vec2| lo.x >= -1.5 && lo.y >= -1.5 && hi.x <= w as f32 + 1.5 && hi.y <= h as f32 + 1.5;
                            if inside(nlo, nhi) {
                                assert!(inside(lo, hi), "{mode:?} {} at {w}x{h} (full {full}) leaves the screen: {lo} {hi}", a.label);
                            }
                            let (clo, _) = px(a, Place { x: 0, y: 0, ..place });
                            if w * 3 == h * 4 {
                                assert!((lo - clo).abs().max_element() < 0.01, "at 4:3 nothing moves: {} {w}x{h}", a.label);
                            }
                            match anchor.0 {
                                -1 => assert!(lo.x <= clo.x + 0.01),
                                1 => assert!(lo.x >= clo.x - 0.01),
                                _ => assert!((lo.x - clo.x).abs() < 0.01),
                            }
                            match anchor.1 {
                                -1 => assert!(lo.y <= clo.y + 0.01),
                                1 => assert!(lo.y >= clo.y - 0.01),
                                _ => assert!((lo.y - clo.y).abs() < 0.01),
                            }
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert!(checked > 5000, "{checked} placements checked");
    }
}
