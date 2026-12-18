//! Road editing in the view, with clicks and drags from above over the town of two crossing streets (road 1 along x,
//! road 2 along y, meeting at (200, 0)).

use super::*;
use crate::editor::camera::TopView;
use ob_menus::tools::map::assets::GivenAssets;

#[path = "../../../ob-formats/src/formats/route_edit/town.rs"]
mod town;

pub(crate) fn state() -> EditorState {
    let mut s = crate::editor::props::tests::state();
    s.session.set_roads(town::town());
    s.assets = Box::new(GivenAssets { roads: town::town(), ..Default::default() });
    s.road_edit.on = true;
    s
}

const RECT: Rect = Rect { min: Pos2::ZERO, max: Pos2::new(1000.0, 800.0) };

/// The view from above, half a metre a point, over the crossing.
fn top() -> TopView {
    TopView { centre: Vec2::new(200.0, 0.0), half_height: 200.0 }
}

fn at(x: f32, y: f32) -> Pos2 {
    let m = top().metres_per_point(RECT);
    Pos2::new(RECT.center().x + (x - 200.0) / m, RECT.center().y - y / m)
}

struct Mouse(egui::Context);

impl Mouse {
    fn new() -> Mouse {
        let ctx = egui::Context::default();
        crate::editor::viewport::publish_top(&ctx, Some((top(), RECT)));
        Mouse(ctx)
    }

    fn frame(&self, s: &mut EditorState, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput { screen_rect: Some(RECT), events, ..Default::default() };
        crate::editor::run_headless(&self.0, input, |ui| {
            let painter = ui.painter().clone();
            RoadsOverlay.overlay(s, ui.ctx(), &painter, RECT);
        })
    }

    fn button(p: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    fn drag(&self, s: &mut EditorState, from: Pos2, to: Pos2) {
        self.frame(s, vec![egui::Event::PointerMoved(from)]);
        self.frame(s, vec![Self::button(from, true)]);
        self.frame(s, vec![egui::Event::PointerMoved(to)]);
        self.frame(s, vec![Self::button(to, false)]);
        self.frame(s, vec![]);
    }

    fn click(&self, s: &mut EditorState, p: Pos2) {
        self.drag(s, p, p);
    }

    fn key(&self, s: &mut EditorState, key: egui::Key) {
        self.frame(
            s,
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
    }
}

#[test]
fn a_click_selects_a_road_and_a_drag_of_its_point_is_one_step() {
    let (mut s, m) = (state(), Mouse::new());
    m.click(&mut s, at(70.0, 1.0));
    assert_eq!(s.road_edit.selected, Some(RoadKey::Original(1)));
    // Point 3 stands at (60, 0).
    m.frame(&mut s, vec![egui::Event::PointerMoved(at(60.0, 0.0))]);
    m.frame(&mut s, vec![Mouse::button(at(60.0, 0.0), true)]);
    m.frame(&mut s, vec![egui::Event::PointerMoved(at(60.0, 12.0))]);
    assert!(s.road_edit.dragging() && s.session.undo.undo_label().is_none(), "no step while dragging");
    m.frame(&mut s, vec![Mouse::button(at(60.0, 12.0), false)]);
    assert_eq!(s.session.undo.undo_label(), Some("Move point 4 of road 1"));
    let v = s.session.road_view();
    let p = v.road(&RoadKey::Original(1)).unwrap().point(&PointKey::Index(3)).unwrap().position;
    assert!((p.y - 12.0).abs() < 0.6 && (p.x - 60.0).abs() < 0.6, "{p}");
    // A click on a point alone selects it and is no step; Esc lets go of the point, then of the road.
    m.click(&mut s, at(80.0, 0.0));
    assert_eq!(s.road_edit.point, Some(PointKey::Index(4)));
    assert_eq!(s.session.undo.undo_label(), Some("Move point 4 of road 1"));
    m.key(&mut s, egui::Key::Escape);
    assert!(s.road_edit.point.is_none() && s.road_edit.selected.is_some());
    m.key(&mut s, egui::Key::Escape);
    assert!(s.road_edit.selected.is_none());
    assert!(crate::editor::undo::undo(&mut s));
    assert!(s.session.map.roads.is_empty());
}

#[test]
fn clicks_put_down_a_road_joined_at_both_ends() {
    let (mut s, m) = (state(), Mouse::new());
    let before = s.road_edit.generation;
    arm_road(&mut s);
    for (x, y) in [(100.0, 1.0), (120.0, 60.0), (200.0, 120.0)] {
        m.click(&mut s, at(x, y));
    }
    assert!(s.session.map.roads.is_empty(), "nothing is made yet");
    m.key(&mut s, egui::Key::Enter);
    assert_eq!(s.road_edit.selected, Some(RoadKey::Added("road-1".into())));
    assert!(s.road_edit.armed.is_none());
    let RoadEdit::Road { points, start, end, .. } = &s.session.map.roads[0].edit else { panic!() };
    assert_eq!((points.len(), start, end), (3, &Some(RoadKey::Original(1)), &Some(RoadKey::Original(2))));
    assert!(s.session.road_view().problems.is_empty(), "{:?}", s.session.road_view().problems);
    assert!(s.road_edit.generation > before, "the window's road networks are read again");
    // Split at its middle point, delete the later part, take it all back.
    m.click(&mut s, at(120.0, 60.0));
    assert_eq!(s.road_edit.point, Some(PointKey::Index(1)));
    assert!(act(&mut s, Op::SplitRoad { road: RoadKey::Added("road-1".into()), point: PointKey::Index(1), id: None }));
    assert_eq!(s.road_edit.selected, Some(RoadKey::Added("road-2".into())));
    m.key(&mut s, egui::Key::Delete);
    assert!(s.road_edit.selected.is_none());
    let found = s
        .session
        .road_view()
        .problems
        .iter()
        .find(|p| p.code == "road_dead_end")
        .cloned()
        .expect("the rest is a dead end");
    show_problem(&mut s, &found.text);
    assert_eq!(s.road_edit.selected, Some(RoadKey::Added("road-1".into())));
    for _ in 0..3 {
        assert!(crate::editor::undo::undo(&mut s));
    }
    assert!(s.session.map.roads.is_empty() && s.road_edit.selected.is_none());
}

#[test]
fn escape_takes_back_the_last_point_then_the_tool() {
    let (mut s, m) = (state(), Mouse::new());
    arm_road(&mut s);
    m.click(&mut s, at(100.0, 60.0));
    m.key(&mut s, egui::Key::Escape);
    assert_eq!(s.road_edit.armed, Some(Tool::Road { points: vec![] }));
    m.key(&mut s, egui::Key::Escape);
    assert!(s.road_edit.armed.is_none() && s.session.map.roads.is_empty());
}

#[test]
fn join_and_add_point_by_clicks() {
    let (mut s, m) = (state(), Mouse::new());
    select(&mut s, RoadKey::Original(1), None);
    s.road_edit.armed = Some(Tool::Join);
    m.click(&mut s, at(200.0, 4.0));
    assert!(
        matches!(&s.session.map.roads[..], [RoadChange { edit: RoadEdit::Join { .. }, .. }]),
        "{:?} {}",
        s.session.map.roads,
        s.status
    );
    assert_eq!(s.road_edit.selected, Some(RoadKey::Original(1)));
    s.road_edit.armed = Some(Tool::Point);
    m.click(&mut s, at(110.0, 8.0));
    assert!(s.road_edit.armed.is_none());
    assert!(
        s.session.map.roads.iter().any(|c| matches!(&c.edit, RoadEdit::Insert { road: 1, after: 5, .. })),
        "{:?}",
        s.session.map.roads
    );
}

#[test]
fn the_layer_off_takes_no_click() {
    let (mut s, m) = (state(), Mouse::new());
    s.road_edit.on = false;
    m.click(&mut s, at(70.0, 0.0));
    assert!(s.road_edit.selected.is_none());
}

/// The panel's + gives the road another lane, as one step.
#[test]
fn a_lane_is_added_in_the_panel() {
    let mut s = state();
    select(&mut s, RoadKey::Original(1), None);
    let ctx = egui::Context::default();
    let frame = |s: &mut EditorState, events| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(320.0, 700.0))),
            events,
            ..Default::default()
        };
        crate::editor::run_headless(&ctx, input, |ui| {
            panel(s, ui);
        });
    };
    frame(&mut s, vec![]);
    frame(&mut s, vec![]);
    let b = s.road_edit.widgets.iter().find(|w| w.0 == "With the points +").expect("the + button").1.center();
    for e in [egui::Event::PointerMoved(b), Mouse::button(b, true), Mouse::button(b, false)] {
        frame(&mut s, vec![e]);
    }
    assert_eq!(s.session.undo.undo_label(), Some("Lanes of road 1"));
    assert_eq!(s.session.road_view().road(&RoadKey::Original(1)).unwrap().lanes.forward.len(), 2);
    assert!(!s.road_edit.dragging());
}

/// The quick checks list the roads' problems.
#[test]
fn the_checks_have_the_roads_in_them() {
    let mut s = state();
    assert!(
        crate::editor::validate::quick(&s, &[], &Default::default())
            .iter()
            .all(|c| c.code.is_none_or(|k| !k.starts_with("road"))),
        "none without an edit"
    );
    act(
        &mut s,
        Op::PutRoad {
            id: Some("island".into()),
            points: Some([20.0, 80.0].map(|x| RoadPoint { position: [x, 90.0, 0.0], width: [7.0; 2] }).to_vec()),
            lanes: None,
            start: None,
            end: None,
        },
    );
    let c = crate::editor::validate::quick(&s, &[], &Default::default());
    assert!(c.iter().any(|c| c.code == Some("road_unreached")), "{c:?}");
}

/// Studio's drawer lies over the view's right part on a narrow window: roads under it are neither drawn nor clicked.
#[test]
fn a_panel_over_the_view_keeps_the_roads_out() {
    use crate::editor::app::{on_panel, set_covered, uncovered};
    let m = Mouse::new();
    let mut s = state();
    assert_eq!(uncovered(&m.0, RECT), RECT);
    let panel = Rect::from_min_max(Pos2::new(RECT.right() - 120.0, RECT.top()), RECT.max);
    set_covered(&m.0, Some(panel));
    assert_eq!(uncovered(&m.0, RECT), Rect::from_min_max(RECT.min, Pos2::new(panel.left(), RECT.bottom())));
    m.frame(&mut s, vec![egui::Event::PointerMoved(panel.center())]);
    assert!(on_panel(&m.0, RECT));
    m.frame(&mut s, vec![egui::Event::PointerMoved(Pos2::new(panel.left() - 5.0, panel.center().y))]);
    assert!(!on_panel(&m.0, RECT));
    // Wide again: the whole view is the overlays'.
    set_covered(&m.0, None);
    assert_eq!(uncovered(&m.0, RECT), RECT);
}
