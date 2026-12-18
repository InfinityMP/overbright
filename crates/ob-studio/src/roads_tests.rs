//! The road operations on a town of two crossing streets (road 1 along x, road 2 along y, meeting at (200, 0)).

use super::*;
use crate::session::MapSession;
use ob_assets::world::World;
use ob_formats::formats::route_edit::NEW_WIDTH;

#[path = "../../ob-formats/src/formats/route_edit/town.rs"]
mod town;

fn session() -> MapSession {
    let mut s = MapSession::new("L4RA", "roads", MapMod::default(), World::flat(400.0));
    s.set_roads(town::town());
    s
}

fn at(x: f32, y: f32) -> RoadPoint {
    RoadPoint { position: [x, y, 0.0], width: [NEW_WIDTH; 2] }
}

fn own(id: &str) -> RoadKey {
    RoadKey::Added(id.into())
}

/// A road from street 1 round to street 2.
fn by_pass() -> Op {
    Op::PutRoad {
        id: Some("by-pass".into()),
        points: Some(vec![at(100.0, 0.0), at(110.0, 50.0), at(150.0, 90.0), at(200.0, 100.0)]),
        lanes: None,
        start: Some(RoadKey::Original(1)),
        end: Some(RoadKey::Original(2)),
    }
}

fn codes(s: &MapSession) -> Vec<&'static str> {
    s.road_view().problems.iter().map(|p| p.code).collect()
}

#[test]
fn an_added_road_is_one_step_is_reached_and_goes_again() {
    let mut s = session();
    assert_eq!(s.road_view().roads.len(), 2);
    let c = s.run(by_pass()).unwrap();
    assert_eq!(c.road, Some(own("by-pass")));
    let v = s.road_view();
    let r = v.road(&own("by-pass")).unwrap();
    assert!(r.edited && r.reached && v.problems.is_empty(), "{:?}", v.problems);
    assert_eq!(v.nearest(Vec2::new(150.0, 88.0), 10.0).unwrap().0.key, own("by-pass"));
    assert!(checks(&v, Some(&|_| Some(0.0))).iter().all(|c| c.ok));
    assert_eq!(checks(&v, Some(&|_| Some(-9.0)))[0].code, Some("road_off_ground"));
    s.undo();
    assert!(s.map.roads.is_empty() && s.road_view().roads.len() == 2);
    s.redo();
    s.run(Op::DeleteRoad { road: own("by-pass") }).unwrap();
    assert!(s.map.roads.is_empty());
}

#[test]
fn a_moved_point_back_in_its_place_is_no_edit() {
    let mut s = session();
    let road = RoadKey::Original(1);
    let mv = |x, y| Op::EditRoadPoint {
        road: RoadKey::Original(1),
        point: PointKey::Index(3),
        position: Some([x, y, 0.0]),
        width: None,
    };
    s.run(mv(60.0, 12.0)).unwrap();
    assert_eq!(
        s.road_view().road(&road).unwrap().point(&PointKey::Index(3)).unwrap().position,
        Vec3::new(60.0, 12.0, 0.0)
    );
    s.run(mv(60.0, 0.0)).unwrap();
    assert!(s.map.roads.is_empty());
    s.run(Op::InsertRoadPoint { road: road.clone(), after: PointKey::Index(5), position: None }).unwrap();
    s.run(Op::DeleteRoadPoint { road: road.clone(), point: PointKey::Index(8) }).unwrap();
    assert_eq!(s.map.roads.len(), 2);
    s.run(Op::ResetRoad { road, point: None }).unwrap();
    assert!(s.map.roads.is_empty());
}

#[test]
fn lanes_the_original_has_are_no_edit() {
    let mut s = session();
    let road = RoadKey::Original(1);
    let was = s.road_view().road(&road).unwrap().lanes.clone();
    let wide = Lanes { forward: vec![2.0, 5.5], backward: vec![-3.0], speed: Some(25.0), racers: None };
    s.run(Op::SetRoadLanes { road: road.clone(), lanes: wide }).unwrap();
    assert_eq!(s.road_view().road(&road).unwrap().lanes.forward.len(), 2);
    s.run(Op::SetRoadLanes { road, lanes: was }).unwrap();
    assert!(s.map.roads.is_empty());
}

#[test]
fn split_join_and_take_apart() {
    let mut s = session();
    s.run(by_pass()).unwrap();
    let c = s.run(Op::SplitRoad { road: own("by-pass"), point: PointKey::Index(2), id: Some("east".into()) }).unwrap();
    assert_eq!(c.road, Some(own("east")));
    let v = s.road_view();
    assert_eq!(
        (v.road(&own("by-pass")).unwrap().points.iter().filter(|p| p.key.is_some()).count(), v.problems.len()),
        (3, 0),
        "{:?}",
        v.problems
    );
    assert!(v.road(&own("east")).unwrap().reached);
    // An original road: what joined its later part joins the new road.
    s.run(Op::SplitRoad { road: RoadKey::Original(1), point: PointKey::Index(3), id: Some("west".into()) }).unwrap();
    assert!(
        s.map.roads.iter().any(
            |c| matches!(&c.edit, RoadEdit::Road { id, start: Some(k), .. } if id == "by-pass" && *k == own("west"))
        )
    );
    assert!(codes(&s).is_empty(), "{:?}", s.road_view().problems);
    s.run(Op::SeparateRoads { join: None, road: Some(own("by-pass")), end: Some(RoadEnd::Start) }).unwrap();
    assert!(codes(&s).contains(&"road_dead_end"), "{:?}", codes(&s));
    s.run(Op::JoinRoads { a: own("by-pass"), b: own("west"), at: [100.0, 0.0] }).unwrap();
    assert!(codes(&s).is_empty(), "{:?}", s.road_view().problems);
}

#[test]
fn what_does_not_fit_is_refused_and_changes_nothing() {
    let mut s = session();
    let far = Op::PutRoad {
        id: None,
        points: Some(vec![at(100.0, 90.0), at(150.0, 90.0)]),
        lanes: None,
        start: Some(RoadKey::Original(1)),
        end: None,
    };
    assert!(matches!(s.run(far), Err(Refused::RoadsApart)));
    assert!(matches!(
        s.run(Op::JoinRoads { a: RoadKey::Original(1), b: RoadKey::Original(2), at: [20.0, 0.0] }),
        Err(Refused::RoadsApart)
    ));
    assert!(matches!(s.run(Op::DeleteRoad { road: RoadKey::Original(7) }), Err(Refused::NoRoad)));
    assert!(matches!(
        s.run(Op::SplitRoad { road: RoadKey::Original(1), point: PointKey::Index(0), id: None }),
        Err(Refused::RoadEnd)
    ));
    assert!(s.map.roads.is_empty() && !s.dirty);
}

#[test]
fn a_road_nothing_leads_to_is_said() {
    let mut s = session();
    s.run(Op::PutRoad {
        id: Some("island".into()),
        points: Some(vec![at(20.0, 90.0), at(80.0, 90.0)]),
        lanes: None,
        start: None,
        end: None,
    })
    .unwrap();
    let c = codes(&s);
    assert!(c.contains(&"road_unreached") && c.contains(&"road_dead_end"), "{c:?}");
    s.run(Op::DeleteRoad { road: RoadKey::Original(2) }).unwrap();
    assert_eq!(s.road_view().gone.len(), 1);
}
