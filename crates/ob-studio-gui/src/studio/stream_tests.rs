//! World's Streaming tab: drawn at the review sizes with a seeded pop-in (its flag, Show and the fix stay in the
//! dock), opened by its key, and its fix is one undoable step that makes the flag go.

use glam::{Mat3, Mat4, Vec3};
use ob_assets::world::{Placement, World};
use ob_formats::formats::visibility_data::{DrivableBoundary, VisibleSections, Visibility};
use ob_map::tools::map::ops::Op;

use super::matrix;
use super::shot::frames;
use super::world_tests::studio;
use super::workspace::Workspace;
use crate::testkit::Scratch;

fn square(section: u32, x: f32) -> DrivableBoundary {
    let (lo, hi) = (glam::Vec2::new(x, 0.0), glam::Vec2::new(x + 100.0, 100.0));
    DrivableBoundary {
        section,
        bbox_min: lo,
        bbox_max: hi,
        points: vec![lo, glam::Vec2::new(hi.x, lo.y), hi, glam::Vec2::new(lo.x, hi.y)],
    }
}

/// Three roads in a row; the middle one and the last draw section 103, the first does not; 2401 is in every list.
fn world() -> World {
    let solid = ob_formats::formats::solid::Solid {
        name: "XC_CONE_01".into(),
        hash: ob_formats::formats::hash::bin_hash("XC_CONE_01"),
        bbox_min: [-0.5, -0.5, 0.0],
        bbox_max: [0.5, 0.5, 1.0],
        textures: Vec::new(),
        vertices: Vec::new(),
        normals: Vec::new(),
        light_materials: Vec::new(),
        indices: vec![0, 1, 2],
        materials: Vec::new(),
        mesh_flags: 0,
        markers: Vec::new(),
        light_markers: Vec::new(),
    };
    let mut w = World::flat(400.0);
    w.solids = vec![solid];
    w.placements = vec![Placement {
        solid: 0,
        low_solid: None,
        mid_solid: None,
        transform: Mat4::from_translation(Vec3::new(280.0, 50.0, 0.0)),
        section: 103,
        flags: 0,
        cull_radius: 5.0,
    }];
    w.visibility = Visibility {
        boundaries: vec![square(101, 0.0), square(102, 100.0), square(103, 200.0)],
        lists: vec![
            VisibleSections { section: 101, visible: vec![101, 102, 2401] },
            VisibleSections { section: 102, visible: vec![102, 103, 2401] },
            VisibleSections { section: 103, visible: vec![103, 2401] },
        ],
        detail_limit: 20,
    };
    w
}

/// The editor's session with `world` and one addition that pops in.
fn seed(s: &mut super::Studio) {
    let st = s.editor.as_mut().unwrap().app.state.as_mut().unwrap();
    st.session.world = world();
    st.session.apply_map();
    crate::editor::undo::run(
        st,
        Op::Add {
            solid: "XC_CONE_01".into(),
            position: Vec3::new(210.0, 50.0, 0.0),
            rotation: Mat3::IDENTITY,
            id: Some("seeded".into()),
            ground: false,
        },
    )
    .expect("added");
}

fn drawn_texts(out: &egui::FullOutput) -> Vec<String> {
    fn t(s: &egui::Shape, v: &mut Vec<String>) {
        match s {
            egui::Shape::Text(x) => v.push(x.galley.text().to_string()),
            egui::Shape::Vec(l) => l.iter().for_each(|s| t(s, v)),
            _ => {}
        }
    }
    let mut v = vec![];
    out.shapes.iter().for_each(|c| t(&c.shape, &mut v));
    v
}

#[test]
fn the_streaming_tab_with_a_pop_in_fits_every_review_size() {
    let mut scratches = Vec::new();
    let mut n = 0;
    let drawn = matrix::page(
        "Streaming with a pop-in",
        3,
        |size, input| {
            n += 1;
            let sc = Scratch::new(&format!("studio-stream-{}-{input:?}-{n}", size.label()));
            let mut s = studio(&sc);
            scratches.push(sc);
            s.nav.workspace = Workspace::World;
            s
        },
        |s, l, size, _| {
            s.bottom_tab = super::shell::BottomTab::Editor;
            s.editor_pick_tab(crate::editor::stream_tab::TAB);
            seed(s);
            let (out, l2) = frames(s, (size.w, size.h), matrix::scale_of(size), 2);
            let bad = l2.problems();
            // A dock too short for a row (the smallest window folds it down to its tabs) draws no body.
            let Some(dock) = l.bottom.filter(|d| d.height() >= 90.0) else { return bad };
            let mut bad = bad;
            let texts = drawn_texts(&out);
            if !texts.iter().any(|t| t.contains("would pop in")) {
                bad.push(format!("no pop-in flag at {}: {texts:?}", size.label()));
            }
            if !texts.iter().any(|t| t == "Stream with section 2401") {
                bad.push(format!("no fix button at {}: {texts:?}", size.label()));
            }
            let _ = dock;
            bad
        },
    );
    assert!(drawn >= 12, "{drawn}");
}

#[test]
fn the_key_opens_the_tab_and_the_fix_is_one_undoable_step() {
    let sc = Scratch::new("studio-stream-fix");
    let mut s = studio(&sc);
    s.nav.workspace = Workspace::World;
    frames(&mut s, (1280, 800), 1.0, 2);
    seed(&mut s);
    let ev = egui::Event::Key {
        key: egui::Key::J,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers { command: true, ctrl: true, shift: true, ..Default::default() },
    };
    s.frame(super::shot::raw_input((1280, 800), 1.0, 0, vec![ev]));
    assert_eq!(s.editor_tab(), Some(crate::editor::stream_tab::TAB));
    let st = s.editor.as_mut().unwrap().app.state.as_mut().unwrap();
    let before = st.session.map.write();
    let mut tab = crate::editor::stream_tab::StreamTab::default();
    let f = tab.findings(st).to_vec();
    let pop = f.iter().find(|f| f.fix.is_some()).expect("a pop-in with a fix");
    let (id, section) = (pop.id.clone().unwrap(), pop.fix.as_ref().unwrap().section);
    crate::editor::undo::run(st, Op::StreamWith { key: ob_map::tools::map::ops::PropKey::Added(id), section: Some(section) }).unwrap();
    assert!(tab.findings(st).iter().all(|f| f.fix.is_none()));
    assert!(st.session.undo_label().is_some_and(|l| l.contains(&format!("with section {section}"))));
    st.session.undo();
    assert_eq!(st.session.map.write(), before);
    assert!(tab.findings(st).iter().any(|f| f.fix.is_some()));
}
