//! The session and its ops: each op's JSON round trip, the undo step
//! names, refusals that change nothing, replay from JSON.

use glam::{Mat3, Vec2, Vec3};

use super::*;
use ob_assets::world::Placement;
use ob_formats::formats::route_edit::{Lanes, PointKey, RoadKey, RoadPoint};
use ob_map::tools::map::format::{CollisionEdit, PropRef, RaceKind};
use ob_map::tools::map::ops::{Change, CollisionKey};

const REGION: &str = "L4RA";

fn solid(name: &str) -> ob_formats::formats::solid::Solid {
    ob_formats::formats::solid::Solid {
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
    }
}

/// A flat floor at z = 0 with two cones standing on it and a barrier
/// 2 m above it (the same world as the edit tests' in the library).
fn world() -> World {
    let mut w = World::flat(200.0);
    w.solids = vec![solid("XC_CONE_01"), solid("XC_BARRIER_03")];
    let place = |solid, at: Vec3| Placement {
        solid,
        low_solid: None,
        mid_solid: None,
        transform: glam::Mat4::from_translation(at),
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

fn session() -> MapSession {
    MapSession::new(REGION, "my-map", MapMod::default(), world())
}

fn cone(s: &MapSession, i: usize) -> PropKey {
    s.key_of(i).unwrap()
}

/// The variant's tag; exhaustive, so a new op must get a sample below.
fn tag(op: &Op) -> &'static str {
    match op {
        Op::Place { .. } => "place",
        Op::Delete { .. } => "delete",
        Op::Reset { .. } => "reset",
        Op::Add { .. } => "add",
        Op::Duplicate { .. } => "duplicate",
        Op::DropToGround { .. } => "drop_to_ground",
        Op::StreamWith { .. } => "stream_with",
        Op::SwapTexture { .. } => "swap_texture",
        Op::TintProp { .. } => "tint_prop",
        Op::RevertLook { .. } => "revert_look",
        Op::PutLamp { .. } => "put_lamp",
        Op::RemoveLamp { .. } => "remove_lamp",
        Op::PutRoad { .. } => "put_road",
        Op::EditRoadPoint { .. } => "edit_road_point",
        Op::InsertRoadPoint { .. } => "insert_road_point",
        Op::DeleteRoadPoint { .. } => "delete_road_point",
        Op::SetRoadLanes { .. } => "set_road_lanes",
        Op::SplitRoad { .. } => "split_road",
        Op::JoinRoads { .. } => "join_roads",
        Op::SeparateRoads { .. } => "separate_roads",
        Op::DeleteRoad { .. } => "delete_road",
        Op::ResetRoad { .. } => "reset_road",
        Op::RemoveCollision { .. } => "remove_collision",
        Op::DrawWall { .. } => "draw_wall",
        Op::DrawGround { .. } => "draw_ground",
        Op::BuildMeshCollision { .. } => "build_mesh_collision",
        Op::NewRace { .. } => "new_race",
        Op::DeleteRace { .. } => "delete_race",
        Op::RenameRace { .. } => "rename_race",
        Op::SetRaceId { .. } => "set_race_id",
        Op::SetTrack { .. } => "set_track",
        Op::SetKind { .. } => "set_kind",
        Op::SetLaps { .. } => "set_laps",
        Op::SetDirection { .. } => "set_direction",
        Op::AddPoint { .. } => "add_point",
        Op::MovePoint { .. } => "move_point",
        Op::DeletePoint { .. } => "delete_point",
        Op::MoveCheckpoint { .. } => "move_checkpoint",
        Op::PutRace { .. } => "put_race",
        Op::Details { .. } => "details",
        Op::PutMod { .. } => "put_mod",
        Op::Group { .. } => "group",
    }
}
const VARIANTS: usize = 42;

fn odd_rotation() -> Mat3 {
    Mat3::from_euler(glam::EulerRot::ZYX, 0.3, -0.1, 1.0e-7)
}

/// One sample of every op, with awkward floats and every optional field
/// both given and left out.
fn every_op() -> Vec<Op> {
    let original = PropKey::Original(PropRef {
        region: REGION.into(),
        section: 618,
        solid: "XC_CONE_01".into(),
        at: Vec3::new(10.1, -0.000_123_4, 1.0e-30),
        nth: 2,
    });
    let first = PropKey::Original(PropRef {
        nth: 0,
        ..match &original {
            PropKey::Original(r) => r.clone(),
            _ => unreachable!(),
        }
    });
    let added = PropKey::Added("kiosk-7".into());
    let mut race = CustomRace::new("loop", 4001, RaceKind::Circuit);
    race.checkpoints = vec![Vec2::new(0.1, 0.2), Vec2::new(-3.0e5_f32.recip(), 7.0)];
    race.grid = vec![Spot { position: Vec3::new(1.0, 2.0, 3.0), heading: 91.5 }];
    race.start = Some(Spot { position: Vec3::ONE, heading: -179.99 });
    let map = MapMod {
        name: "Docks".into(),
        author: "me".into(),
        description: "x".into(),
        props: vec![
            PropEdit::Delete {
                target: match &original {
                    PropKey::Original(r) => r.clone(),
                    _ => unreachable!(),
                },
            },
            PropEdit::Add { section: None,
                id: "a1".into(),
                region: REGION.into(),
                solid: "XC_CONE_01".into(),
                position: Vec3::new(1.5, 2.5, 3.5),
                rotation: odd_rotation(),
            },
        ],
        races: vec![race.clone()],
        collision: vec![],
        looks: vec![], lamps: vec![], roads: vec![],
    };
    let pt = |part, index| RacePoint { part, index };
    vec![
        Op::Place { key: original.clone(), position: Vec3::new(0.1, 0.2, 0.3), rotation: odd_rotation() },
        Op::Delete { key: added.clone() },
        Op::Reset { key: first.clone() },
        Op::Add { solid: "XC_CONE_01".into(), position: Vec3::X, rotation: Mat3::IDENTITY, id: None, ground: false },
        Op::Add {
            solid: "XC_CONE_01".into(),
            position: Vec3::Y,
            rotation: odd_rotation(),
            id: Some("b".into()),
            ground: true,
        },
        Op::Duplicate { key: first.clone(), position: Vec3::new(f32::MIN_POSITIVE, -0.0, 99_999.99) },
        Op::DropToGround { key: added.clone() },
        Op::StreamWith { key: added.clone(), section: Some(1407) },
        Op::SwapTexture { key: first.clone(), from: "CONE_01".into(), to: "CONE_02".into() },
        Op::TintProp { key: added.clone(), tint: Some([0.1, 0.25, 2.0]) },
        Op::TintProp { key: added.clone(), tint: None },
        Op::RevertLook { key: first.clone() },
        Op::PutLamp { id: "corner".into(), position: Some([1.5, -2.25, 6.0]), colour: Some([255, 190, 110]), radius: Some(30.0), inner: Some(10.0), intensity: Some(1.5) },
        Op::PutLamp { id: "corner".into(), position: None, colour: None, radius: None, inner: None, intensity: None },
        Op::PutRoad {
            id: Some("by-pass".into()),
            points: Some(vec![RoadPoint { position: [0.1, -2.5, 1.0e-7], width: [7.0, 6.5] }; 2]),
            lanes: Some(Lanes::two_way()),
            start: Some(RoadKey::Original(469)),
            end: Some(RoadKey::Added("east".into())),
        },
        Op::PutRoad { id: None, points: None, lanes: None, start: None, end: None },
        Op::EditRoadPoint { road: RoadKey::Original(469), point: PointKey::Index(3), position: Some([1.0, 2.0, 3.0]), width: None },
        Op::EditRoadPoint { road: RoadKey::Original(469), point: PointKey::Added("point-1".into()), position: None, width: Some([4.0, 5.0]) },
        Op::InsertRoadPoint { road: RoadKey::Original(469), after: PointKey::Index(3), position: None },
        Op::DeleteRoadPoint { road: RoadKey::Added("east".into()), point: PointKey::Index(0) },
        Op::SetRoadLanes { road: RoadKey::Original(469), lanes: Lanes::default() },
        Op::SplitRoad { road: RoadKey::Original(469), point: PointKey::Index(8), id: None },
        Op::JoinRoads { a: RoadKey::Original(469), b: RoadKey::Added("east".into()), at: [1.5, -2.0] },
        Op::SeparateRoads { join: Some("join-1".into()), road: None, end: None },
        Op::SeparateRoads { join: None, road: Some(RoadKey::Added("east".into())), end: Some(ob_map::tools::map::ops::RoadEnd::End) },
        Op::DeleteRoad { road: RoadKey::Original(469) },
        Op::ResetRoad { road: RoadKey::Original(469), point: Some(PointKey::Index(3)) },
        Op::RemoveLamp { id: "corner".into() },
        Op::RemoveCollision { target: CollisionKey::Original(vec![Vec3::new(0.125, -3.5, 2.0e-3); 3]) },
        Op::RemoveCollision { target: CollisionKey::Drawn("wall-1".into()) },
        Op::DrawWall { from: Vec3::ZERO, to: Vec3::new(10.1, 0.3, -0.2), height: 2.5, surface: 16, id: None },
        Op::DrawGround { outline: vec![Vec3::ZERO, Vec3::X, Vec3::Y], surface: 0, id: Some("g".into()) },
        Op::BuildMeshCollision { key: first.clone(), surface: Some(20), levels: Some(true), flip: None },
        Op::BuildMeshCollision { key: first.clone(), surface: None, levels: None, flip: None },
        Op::NewRace { track: 4001, kind: RaceKind::StreetX, id: None },
        Op::NewRace { track: 7, kind: RaceKind::Drift, id: Some("drift".into()) },
        Op::DeleteRace { race: "loop".into() },
        Op::RenameRace { race: "loop".into(), name: "Löop \"1\", fast\n".into() },
        Op::SetRaceId { race: "loop".into(), id: "loop-2".into() },
        Op::SetTrack { race: "loop".into(), track: 65535 },
        Op::SetKind { race: "loop".into(), kind: RaceKind::Sprint },
        Op::SetLaps { race: "loop".into(), laps: 3 },
        Op::SetDirection { race: "loop".into(), backward: true },
        Op::AddPoint {
            race: "loop".into(),
            part: RacePart::Checkpoint,
            index: Some(1),
            position: Vec3::new(5.0, 6.0, 0.0),
            heading: 0.0,
        },
        Op::AddPoint {
            race: "loop".into(),
            part: RacePart::Finish,
            index: None,
            position: Vec3::new(5.0, 6.0, 7.0),
            heading: 33.3,
        },
        Op::MovePoint { race: "loop".into(), point: pt(RacePart::Grid, 0), position: Vec3::Z, heading: Some(1.0) },
        Op::MovePoint { race: "loop".into(), point: pt(RacePart::Start, 0), position: Vec3::Z, heading: None },
        Op::DeletePoint { race: "loop".into(), point: pt(RacePart::Checkpoint, 1) },
        Op::AddPoint {
            race: "loop".into(),
            part: RacePart::AiLine,
            index: Some(0),
            position: Vec3::new(5.5, 6.5, 0.0),
            heading: 0.0,
        },
        Op::MovePoint { race: "loop".into(), point: pt(RacePart::AiLine, 2), position: Vec3::Z, heading: None },
        Op::DeletePoint { race: "loop".into(), point: pt(RacePart::AiLine, 1) },
        Op::MoveCheckpoint { race: "loop".into(), index: 0, later: true },
        Op::PutRace { race: "loop".into(), to: race },
        Op::Details { name: "N".into(), author: String::new(), description: "two\nlines".into() },
        Op::PutMod { map },
        Op::Group {
            label: "Delete 2 props".into(),
            ops: vec![
                Op::Delete { key: first },
                Op::Group { label: "inner".into(), ops: vec![Op::Delete { key: added }] },
            ],
        },
    ]
}

#[test]
fn every_op_round_trips_through_json() {
    let ops = every_op();
    let tags: std::collections::BTreeSet<_> = ops.iter().map(tag).collect();
    assert_eq!(tags.len(), VARIANTS, "a sample of every op");
    for op in &ops {
        let json = op.to_json();
        assert!(!json.contains('\n'), "one line: {json}");
        assert!(json.starts_with(&format!("{{\"op\":\"{}\"", tag(op))), "tagged by its name: {json}");
        let back = Op::from_json(&json).unwrap_or_else(|e| panic!("{json}: {e}"));
        assert_eq!(&back, op, "{json}");
        assert_eq!(back.to_json(), json, "written again: the same text");
    }
    // As an ops.jsonl, with a comment and blank lines.
    let text = format!("# ops\n\n{}\n", ops.iter().map(Op::to_json).collect::<Vec<_>>().join("\n"));
    assert_eq!(Op::read_lines(&text).unwrap(), ops);
    let bad = format!("{}\n{{\"op\":\"fly\"}}\n", ops[0].to_json());
    assert_eq!(Op::read_lines(&bad).unwrap_err().0, 2, "the bad line is named");
}

#[test]
fn json_shapes_are_plain() {
    let op = Op::Place {
        key: PropKey::Original(PropRef {
            region: "L4RA".into(),
            section: 618,
            solid: "XC".into(),
            at: Vec3::new(1.0, 2.0, 3.0),
            nth: 0,
        }),
        position: Vec3::new(1.5, 2.0, 3.0),
        rotation: Mat3::from_cols(Vec3::new(0.0, -1.0, 0.0), Vec3::X, Vec3::Z),
    };
    // nth 0 is left out; a rotation is its rows (the local axes).
    assert_eq!(
        op.to_json(),
        r#"{"op":"place","key":{"original":{"region":"L4RA","section":618,"solid":"XC","at":[1.0,2.0,3.0]}},"position":[1.5,2.0,3.0],"rotation":[[0.0,1.0,0.0],[-1.0,0.0,0.0],[0.0,0.0,1.0]]}"#
    );
    let added = Op::Delete { key: PropKey::Added("a3".into()) };
    assert_eq!(added.to_json(), r#"{"op":"delete","key":{"added":"a3"}}"#);
    let pt = r#"{"op":"delete_point","race":"r","point":{"part":"start"}}"#;
    assert_eq!(
        Op::from_json(pt).unwrap(),
        Op::DeletePoint { race: "r".into(), point: RacePoint { part: RacePart::Start, index: 0 } }
    );
    assert!(Op::from_json(r#"{"op":"delete","key":{"added":"a3"},"extra":1}"#).is_err(), "unknown fields refused");
    assert!(Op::from_json(r#"{"op":"set_laps","race":"r","laps":-1}"#).is_err());
    let change = Change {
        label: "Add X".into(),
        changed: true,
        added: vec![PropKey::Added("a1".into())],
        notes: Vec::new(),
        race: None,
        point: None,
        road: None,
    };
    let json = serde_json::to_string(&change).unwrap();
    assert_eq!(json, r#"{"label":"Add X","changed":true,"added":[{"added":"a1"}]}"#);
    assert_eq!(serde_json::from_str::<Change>(&json).unwrap(), change);
}

#[test]
fn floats_round_trip_exactly() {
    // A spread of bit patterns over the finite floats.
    let mut x: u32 = 0x1234_5678;
    for _ in 0..20_000 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let f = f32::from_bits(x);
        if !f.is_finite() {
            continue;
        }
        let op = Op::Place {
            key: PropKey::Added("a1".into()),
            position: Vec3::new(f, -f, f * 0.5),
            rotation: Mat3::from_diagonal(Vec3::splat(f)),
        };
        assert_eq!(Op::from_json(&op.to_json()).unwrap(), op, "{f:e}");
    }
}

#[test]
fn a_mod_round_trips_through_json() {
    let Op::PutMod { map } = every_op().into_iter().find(|o| tag(o) == "put_mod").unwrap() else { unreachable!() };
    let json = serde_json::to_string(&map).unwrap();
    assert_eq!(serde_json::from_str::<MapMod>(&json).unwrap(), map);
    assert!(json.contains(r#""kind":"circuit""#), "{json}");
}

#[test]
fn prop_ops_are_one_undo_step_each_with_the_editors_names() {
    let mut s = session();
    let n = s.world.placements.len();
    let barrier = cone(&s, 2);
    let c = s.run(Op::DropToGround { key: barrier.clone() }).unwrap();
    assert_eq!(c.label, "Drop to ground XC_BARRIER_03");
    assert!(c.changed);
    assert!(s.world.placements[2].transform.w_axis.z.abs() < 1e-4);
    // The moved original keeps its key.
    assert_eq!(s.key_of(2), Some(barrier.clone()));
    assert_eq!(s.placement_of(&barrier), Some(2));

    let c = s.run(Op::Duplicate { key: cone(&s, 0), position: Vec3::new(10.0, 5.0, 0.0) }).unwrap();
    assert_eq!(c.label, "Duplicate XC_CONE_01");
    assert_eq!(c.added, vec![PropKey::Added("a1".into())]);
    let copy = s.placement_of(&c.added[0]).unwrap();
    assert!(copy >= n);
    assert!(s.adds_changed);

    let c = s
        .run(Op::Add {
            solid: "XC_BARRIER_03".into(),
            position: Vec3::new(0.0, 0.0, 5.0),
            rotation: Mat3::IDENTITY,
            id: Some("gate".into()),
            ground: true,
        })
        .unwrap();
    assert_eq!(c.label, "Add XC_BARRIER_03");
    assert_eq!(c.added, vec![PropKey::Added("gate".into())]);
    let gate = s.placement_of(&c.added[0]).unwrap();
    assert!(s.world.placements[gate].transform.w_axis.z.abs() < 1e-4, "stood on the ground");
    assert_eq!(s.key_of(gate), Some(PropKey::Added("gate".into())));

    let c = s
        .run(Op::Place {
            key: PropKey::Added("gate".into()),
            position: Vec3::new(1.0, 1.0, 0.0),
            rotation: Mat3::IDENTITY,
        })
        .unwrap();
    assert_eq!(c.label, "Move XC_BARRIER_03", "an add goes by its solid's name");
    let c = s.run(Op::Delete { key: cone(&s, 1) }).unwrap();
    assert_eq!(c.label, "Delete XC_CONE_01");
    let c = s.run(Op::Reset { key: barrier.clone() }).unwrap();
    assert_eq!(c.label, "Reset XC_BARRIER_03");
    assert_eq!(s.world.placements[2].transform.w_axis.z, 2.0);

    // Undo walks back through the same names.
    let names: Vec<String> = std::iter::from_fn(|| s.undo()).collect();
    assert_eq!(
        names,
        [
            "Reset XC_BARRIER_03",
            "Delete XC_CONE_01",
            "Move XC_BARRIER_03",
            "Add XC_BARRIER_03",
            "Duplicate XC_CONE_01",
            "Drop to ground XC_BARRIER_03"
        ]
    );
    assert_eq!(s.map, MapMod::default());
    assert_eq!(s.world.placements.len(), n);
    assert_eq!(s.redo().as_deref(), Some("Drop to ground XC_BARRIER_03"));
}

#[test]
fn a_refused_op_changes_nothing_and_a_group_is_all_or_nothing() {
    let mut s = session();
    let before_world: Vec<_> = s.world.placements.iter().map(|p| (p.transform, p.flags)).collect();
    assert_eq!(s.run(Op::Delete { key: PropKey::Added("nope".into()) }), Err(Refused::NoPlacement));
    assert_eq!(s.run(Op::Reset { key: cone(&s, 0) }), Err(Refused::NotEdited));
    assert_eq!(s.run(Op::SetLaps { race: "x".into(), laps: 2 }), Err(Refused::NoRace));
    let off = Op::Place { key: cone(&s, 0), position: Vec3::new(f32::NAN, 0.0, 0.0), rotation: Mat3::IDENTITY };
    assert_eq!(s.run(off), Err(Refused::BadValue));
    let group = Op::Group {
        label: "Delete 2 props".into(),
        ops: vec![
            Op::Delete { key: cone(&s, 0) },
            Op::Add {
                solid: "XC_CONE_01".into(),
                position: Vec3::ZERO,
                rotation: Mat3::IDENTITY,
                id: None,
                ground: false,
            },
            Op::Delete { key: PropKey::Added("missing".into()) },
        ],
    };
    assert_eq!(s.run(group), Err(Refused::NoPlacement));
    assert_eq!(s.map, MapMod::default());
    assert!(s.undo.undo_label().is_none(), "no step");
    let after: Vec<_> = s.world.placements.iter().map(|p| (p.transform, p.flags)).collect();
    assert_eq!(after, before_world, "the world as it was");

    // A group that goes through: one step under its name.
    let two = Op::Group {
        label: "Delete 2 props".into(),
        ops: vec![Op::Delete { key: cone(&s, 0) }, Op::Delete { key: cone(&s, 1) }],
    };
    assert_eq!(s.run(two).unwrap().label, "Delete 2 props");
    assert_eq!(s.map.props.len(), 2);
    assert_eq!(s.undo().as_deref(), Some("Delete 2 props"));
    assert!(s.map.props.is_empty());

    // No difference: no step.
    let c = s.run(Op::Details { name: String::new(), author: String::new(), description: String::new() }).unwrap();
    assert!(!c.changed);
    assert!(s.undo.undo_label().is_none());
}

#[test]
fn race_ops_carry_the_editors_names() {
    let mut s = session();
    let c = s.run(Op::NewRace { track: 4001, kind: RaceKind::Sprint, id: None }).unwrap();
    assert_eq!((c.label.as_str(), c.race.as_deref()), ("New race on track 4001", Some("race-1")));
    assert_eq!(s.map.races[0].name, "Race 1");
    let r = || "race-1".to_string();
    let pt = |part, index| RacePoint { part, index };
    let at = |x: f32| Vec3::new(x, 0.0, 0.0);
    let steps: Vec<(Op, &str)> = vec![
        (
            Op::AddPoint { race: r(), part: RacePart::Start, index: None, position: at(0.0), heading: 0.0 },
            "Place start line",
        ),
        (
            Op::AddPoint { race: r(), part: RacePart::Checkpoint, index: None, position: at(100.0), heading: 0.0 },
            "Add checkpoint 1",
        ),
        (
            Op::AddPoint { race: r(), part: RacePart::Checkpoint, index: None, position: at(300.0), heading: 0.0 },
            "Add checkpoint 2",
        ),
        (
            Op::AddPoint { race: r(), part: RacePart::Checkpoint, index: Some(1), position: at(200.0), heading: 0.0 },
            "Insert checkpoint 2",
        ),
        (
            Op::AddPoint { race: r(), part: RacePart::Finish, index: None, position: at(400.0), heading: 0.0 },
            "Place finish line",
        ),
        (Op::DeletePoint { race: r(), point: pt(RacePart::Grid, 7) }, "Delete grid slot 8"),
        (
            Op::AddPoint { race: r(), part: RacePart::Grid, index: None, position: at(-20.0), heading: 0.0 },
            "Add grid slot 8",
        ),
        (
            Op::MovePoint { race: r(), point: pt(RacePart::Checkpoint, 2), position: at(310.0), heading: None },
            "Move checkpoint 3",
        ),
        (
            Op::MovePoint { race: r(), point: pt(RacePart::Grid, 0), position: at(-5.0), heading: None },
            "Move grid slot 1",
        ),
        (
            Op::MovePoint { race: r(), point: pt(RacePart::Start, 0), position: at(1.0), heading: Some(10.0) },
            "Move start line",
        ),
        (
            Op::MovePoint { race: r(), point: pt(RacePart::Finish, 0), position: at(401.0), heading: None },
            "Move finish line",
        ),
        (Op::MoveCheckpoint { race: r(), index: 0, later: true }, "Move checkpoint 1 down"),
        (Op::MoveCheckpoint { race: r(), index: 1, later: false }, "Move checkpoint 2 up"),
        (Op::DeletePoint { race: r(), point: pt(RacePart::Grid, 7) }, "Delete grid slot 8"),
        (Op::DeletePoint { race: r(), point: pt(RacePart::Checkpoint, 1) }, "Delete checkpoint 2"),
        (Op::DeletePoint { race: r(), point: pt(RacePart::Finish, 0) }, "Delete finish line"),
        (Op::SetKind { race: r(), kind: RaceKind::Circuit }, "Mode Circuit"),
        (Op::SetLaps { race: r(), laps: 4 }, "Laps 4"),
        (Op::SetDirection { race: r(), backward: true }, "Direction Backward"),
        (Op::SetTrack { race: r(), track: 4002 }, "Base track 4002"),
        (Op::RenameRace { race: r(), name: "Docks".into() }, "Rename race"),
        (Op::Details { name: "M".into(), author: "a".into(), description: String::new() }, "Mod details"),
    ];
    for (op, label) in steps {
        let json = op.to_json();
        let c = s.run(op).unwrap_or_else(|e| panic!("{json}: {e}"));
        assert_eq!(c.label, label, "{json}");
        assert!(c.changed, "{json}");
    }
    let race = &s.map.races[0];
    assert_eq!(race.checkpoints, vec![Vec2::new(100.0, 0.0), Vec2::new(310.0, 0.0)]);
    assert_eq!(race.grid.len(), 7, "the default grid taken over, one deleted, one added, one deleted");
    assert_eq!(race.start, Some(Spot { position: at(1.0), heading: 10.0 }));
    assert_eq!((race.kind, race.laps, race.backward, race.track), (RaceKind::Circuit, 4, true, 4002));
    assert_eq!(s.run(Op::SetRaceId { race: r(), id: "docks".into() }).unwrap().label, "Change race id");
    let mut fixed = s.map.races[0].clone();
    fixed.laps = 2;
    let c = s
        .run(Op::Group { label: "Set laps to 2".into(), ops: vec![Op::PutRace { race: "docks".into(), to: fixed }] })
        .unwrap();
    assert_eq!((c.label.as_str(), c.race.as_deref()), ("Set laps to 2", Some("docks")));
    assert_eq!(s.run(Op::SetKind { race: "docks".into(), kind: RaceKind::Sprint }).unwrap().label, "Mode Sprint");
    assert_eq!(s.map.races[0].laps, 1, "a sprint runs once");
    assert_eq!(s.run(Op::NewRace { track: 1, kind: RaceKind::Drift, id: Some("docks".into()) }), Err(Refused::IdTaken));
    assert_eq!(s.run(Op::SetLaps { race: "docks".into(), laps: 0 }), Err(Refused::BadValue));
    let full =
        Op::AddPoint { race: "docks".into(), part: RacePart::Grid, index: None, position: at(0.0), heading: 0.0 };
    s.run(full.clone()).unwrap();
    assert_eq!(s.run(full), Err(Refused::Full));
    assert_eq!(s.run(Op::DeleteRace { race: "docks".into() }).unwrap().label, "Delete race Docks");
    assert!(s.map.races.is_empty());
}

#[test]
fn ops_replayed_from_json_give_the_same_mod_and_world() {
    let mut s = session();
    let mut log = Vec::new();
    let mut run = |s: &mut MapSession, op: Op| {
        log.push(op.to_json());
        s.run(op).unwrap()
    };
    let (k0, k1, k2) = (cone(&s, 0), cone(&s, 1), cone(&s, 2));
    run(&mut s, Op::Place { key: k0, position: Vec3::new(11.0, 1.0, 0.0), rotation: odd_rotation() });
    let c = run(&mut s, Op::Duplicate { key: k1, position: Vec3::new(20.0, 9.0, 0.0) });
    run(&mut s, Op::Place { key: c.added[0].clone(), position: Vec3::new(21.0, 9.0, 0.5), rotation: Mat3::IDENTITY });
    run(&mut s, Op::Delete { key: k2 });
    run(&mut s, Op::NewRace { track: 4001, kind: RaceKind::Circuit, id: None });
    run(
        &mut s,
        Op::AddPoint {
            race: "race-1".into(),
            part: RacePart::Checkpoint,
            index: None,
            position: Vec3::X,
            heading: 0.0,
        },
    );

    let mut again = session();
    for line in Op::read_lines(&log.join("\n")).unwrap() {
        again.run(line).unwrap();
    }
    assert_eq!(again.map, s.map);
    let places = |s: &MapSession| s.world.placements.iter().map(|p| (p.transform, p.flags)).collect::<Vec<_>>();
    assert_eq!(places(&again), places(&s));
    // And the mod as a file gives that world too.
    let mut fresh = MapSession::new(REGION, "my-map", MapMod::parse(&s.map.write()).unwrap(), world());
    assert_eq!(places(&fresh), places(&s));
    // A whole mod put in place is one step.
    assert_eq!(fresh.run(Op::PutMod { map: MapMod::default() }).unwrap().label, "Replace mod");
    assert_eq!(fresh.world.placements.len(), world().placements.len());
    assert_eq!(fresh.undo().as_deref(), Some("Replace mod"));
    assert_eq!(places(&fresh), places(&s));
}

/// A start, finish or grid slot is written at the road's height (one under the road comes up onto it); a point
/// with no floor under it keeps its height (the checks flag it).
#[test]
fn race_points_get_their_height_from_the_road() {
    let mut s = session();
    s.run(Op::NewRace { track: 4001, kind: RaceKind::Sprint, id: Some("r".into()) }).unwrap();
    let r = || "r".to_string();
    let add = |part, position| Op::AddPoint { race: r(), part, index: None, position, heading: 0.0 };
    s.run(add(RacePart::Start, Vec3::new(5.0, 6.0, -30.0))).unwrap();
    assert_eq!(s.map.races[0].start.unwrap().position, Vec3::new(5.0, 6.0, 0.0));
    let to = Vec3::new(7.0, 6.0, 0.6);
    s.run(Op::MovePoint {
        race: r(),
        point: RacePoint { part: RacePart::Start, index: 0 },
        position: to,
        heading: None,
    })
    .unwrap();
    assert_eq!(s.map.races[0].start.unwrap().position, Vec3::new(7.0, 6.0, 0.0));
    s.run(add(RacePart::Finish, Vec3::new(1000.0, 0.0, -3.0))).unwrap();
    assert_eq!(s.map.races[0].finish.unwrap().position.z, -3.0, "off the map: as given");
    let mut to = s.map.races[0].clone();
    to.grid = vec![Spot { position: Vec3::new(1.0, 1.0, -9.0), heading: 0.0 }];
    s.run(Op::PutRace { race: r(), to }).unwrap();
    assert_eq!(s.map.races[0].grid[0].position.z, 0.0);
}

// ---- texture swaps and tints -------------------------------------------------------------------------------------------

/// The test world with textures: the cone draws with WALL_A and EDGE_A (a cut-out), the region also has WALL_B (plain),
/// EDGE_B (a cut-out) and GLOW_B (blended); the cone's model has three coloured vertices.
fn look_world() -> World {
    use ob_formats::formats::solid::{Material, Vertex};
    use ob_formats::formats::texture::{Blend, PixelFormat, Scroll, Texture};
    let hash = ob_formats::formats::hash::bin_hash;
    let mut w = world();
    w.solids[0].textures = vec![hash("WALL_A"), hash("EDGE_A")];
    w.solids[0].vertices =
        (0..3).map(|k| Vertex { position: [k as f32, 0.0, 0.0], color: [100, 200, 50, 255], uv: [0.5 * k as f32, 0.25] }).collect();
    w.solids[0].indices = vec![0, 1, 2];
    w.solids[0].materials = vec![Material { texture_slot: 0, light_material: 0xFF, first_index: 0, index_count: 3, flags: 0 }];
    for (name, alpha_test, blend) in [
        ("WALL_A", false, Blend::None),
        ("WALL_B", false, Blend::None),
        ("EDGE_A", true, Blend::None),
        ("EDGE_B", true, Blend::None),
        ("GLOW_B", false, Blend::Additive),
    ] {
        w.textures.insert(
            hash(name),
            Texture {
                name: name.into(),
                hash: hash(name),
                width: 4,
                height: 4,
                format: PixelFormat::Rgba8,
                mip_count: 1,
                data: vec![200u8; 64].into(),
                palette: vec![],
                alpha_test,
                blend,
                rendering_order: 0,
                late_buckets: false,
                scroll: Scroll::default(),
            },
        );
    }
    w
}

/// What a frame would draw for each placement: its models' textures and colours, and its place.
fn drawn(w: &World) -> Vec<(String, Vec<u32>, Vec<[u8; 4]>, [u32; 16])> {
    w.placements
        .iter()
        .map(|p| {
            let s = &w.solids[p.solid];
            (s.name.clone(), s.textures.clone(), s.vertices.iter().map(|v| v.color).collect(), p.transform.to_cols_array().map(f32::to_bits))
        })
        .collect()
}

#[test]
fn a_swap_and_a_tint_are_one_undo_step_each_round_trip_and_match_a_fresh_load() {
    let mut s = MapSession::new(REGION, "my-map", MapMod::default(), look_world());
    let plain = s.map.write();
    let first = cone(&s, 0);
    let c = s.run(Op::SwapTexture { key: first.clone(), from: "WALL_A".into(), to: "WALL_B".into() }).unwrap();
    assert!(c.changed && s.undo_label() == Some("Swap texture XC_CONE_01"), "{c:?}");
    assert!(s.adds_changed, "a viewer builds its renderer again for another model");
    let c = s.run(Op::TintProp { key: first.clone(), tint: Some([1.0, 0.5, 0.25]) }).unwrap();
    assert!(c.changed && s.undo_label() == Some("Tint XC_CONE_01"), "{c:?}");
    // A second texture of the same prop is another swap on the same look (the same prop, one look).
    s.run(Op::SwapTexture { key: first.clone(), from: "EDGE_A".into(), to: "EDGE_B".into() }).unwrap();
    assert_eq!(s.map.looks.len(), 1);
    // Stored as data: names and numbers, and it reads back as it was written, byte for byte.
    let text = s.map.write();
    assert!(text.contains("swap = WALL_A WALL_B\nswap = EDGE_A EDGE_B\ntint = 1 0.5 0.25\n"), "{text}");
    let back = MapMod::parse(&text).unwrap();
    assert_eq!(back, s.map);
    assert_eq!(back.write(), text);
    // The running world is the world a fresh load of the saved mod makes.
    let fresh = MapSession::new(REGION, "my-map", back, look_world());
    assert_eq!(drawn(&s.world), drawn(&fresh.world));
    let d = drawn(&s.world);
    assert_eq!(d[0].1, vec![ob_formats::formats::hash::bin_hash("WALL_B"), ob_formats::formats::hash::bin_hash("EDGE_B")]);
    assert_eq!(d[0].2[0], [25, 100, 50, 255], "B x 0.25, G x 0.5, R x 1 as the colour bytes");
    assert_eq!(d[1].1, drawn(&look_world())[1].1, "the other cone is as it was");
    // Revert: one step, and the mod file is what it was before the first swap.
    let c = s.run(Op::RevertLook { key: first.clone() }).unwrap();
    assert!(c.changed && s.undo_label() == Some("Revert look XC_CONE_01"));
    assert_eq!(s.map.write(), plain, "a mod without looks is byte-identical to the one before");
    assert_eq!(drawn(&s.world), drawn(&look_world()));
    assert_eq!(s.run(Op::RevertLook { key: first.clone() }), Err(Refused::NoLook));
    // Undo and redo walk the looks.
    for _ in 0..4 {
        assert!(s.undo().is_some());
    }
    assert_eq!(s.map.write(), plain);
    assert_eq!(drawn(&s.world), drawn(&look_world()));
    for _ in 0..4 {
        assert!(s.redo().is_some());
    }
    assert_eq!(s.map.write(), plain);
}

#[test]
fn a_swap_that_would_change_the_edges_is_refused_and_a_copy_keeps_the_look() {
    let mut s = MapSession::new(REGION, "my-map", MapMod::default(), look_world());
    let first = cone(&s, 0);
    let before = s.map.clone();
    assert_eq!(s.run(Op::SwapTexture { key: first.clone(), from: "EDGE_A".into(), to: "GLOW_B".into() }), Err(Refused::BadValue));
    assert!(s.refused_why.as_deref().is_some_and(|w| w.contains("edges")), "{:?}", s.refused_why);
    assert_eq!(s.run(Op::SwapTexture { key: first.clone(), from: "NO_SUCH".into(), to: "WALL_B".into() }), Err(Refused::BadValue));
    assert_eq!(s.run(Op::SwapTexture { key: first.clone(), from: "WALL_A".into(), to: "NO_SUCH".into() }), Err(Refused::BadValue));
    assert_eq!(s.run(Op::TintProp { key: first.clone(), tint: Some([3.0, 1.0, 1.0]) }), Err(Refused::BadValue));
    assert_eq!(s.map, before);
    assert!(s.undo.undo_label().is_none(), "no step");
    // A tint of 1 is no tint; swapping a texture to itself takes the swap back.
    assert!(!s.run(Op::TintProp { key: first.clone(), tint: Some([1.0; 3]) }).unwrap().changed);
    s.run(Op::SwapTexture { key: first.clone(), from: "WALL_A".into(), to: "WALL_B".into() }).unwrap();
    assert!(s.run(Op::SwapTexture { key: first.clone(), from: "WALL_A".into(), to: "WALL_A".into() }).unwrap().changed);
    assert!(s.map.looks.is_empty());
    // A duplicate looks like what it was copied from; taking the copy out takes its look.
    s.run(Op::TintProp { key: first.clone(), tint: Some([0.5, 0.5, 0.5]) }).unwrap();
    let c = s.run(Op::Duplicate { key: first.clone(), position: Vec3::new(10.0, 5.0, 0.0) }).unwrap();
    assert_eq!(s.map.looks.len(), 2, "the copy has the look too");
    s.run(Op::Delete { key: c.added[0].clone() }).unwrap();
    assert_eq!(s.map.looks.len(), 1, "an added prop taken out takes its look");
    let d = drawn(&s.world);
    assert_eq!(d[0].2[0], [50, 100, 25, 255], "B, G, R halved");
}

// ---- collision from a mesh (#93) ----

/// The test world with a ground of one collision pack (a 128 m floor), a closed box model and a one-quad wall
/// model.
fn mesh_world() -> World {
    use ob_assets::collision::BarrierSwitches;
    use ob_assets::ground::TrackGround;
    use ob_formats::formats::collision::{CollisionFace, CollisionGrid};
    use ob_formats::formats::solid::Vertex;
    let mut w = world();
    let (box_v, box_i) = {
        let v = [
            [0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0, 4.0, 0.0],
            [0.0, 0.0, 3.0], [4.0, 0.0, 3.0], [4.0, 4.0, 3.0], [0.0, 4.0, 3.0],
        ];
        let t: Vec<u16> = [
            [0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4],
            [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7],
        ]
        .concat();
        (v, t)
    };
    let mut boxed = solid("XC_BOX_01");
    boxed.vertices = box_v.iter().map(|p| Vertex { position: *p, color: [255; 4], uv: [0.0; 2] }).collect();
    boxed.indices = box_i;
    let mut sheet = solid("XC_SHEET_01");
    sheet.vertices = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 0.0, 3.0], [0.0, 0.0, 3.0]]
        .iter()
        .map(|p| Vertex { position: *p, color: [255; 4], uv: [0.0; 2] })
        .collect();
    sheet.indices = vec![0, 1, 2, 0, 2, 3];
    w.solids.push(boxed);
    w.solids.push(sheet);
    // One floor, 128 m square at 0 m, in a 4 x 4 grid of 32 m cells.
    let c = [Vec3::new(-64.0, -64.0, 0.0), Vec3::new(64.0, -64.0, 0.0), Vec3::new(64.0, 64.0, 0.0), Vec3::new(-64.0, 64.0, 0.0)];
    let floor = CollisionFace {
        vertices: c,
        corners: 4,
        surface: 16,
        flags: 0x10,
        group: 0,
        bounds: (1 << 4) | (2 << 6),
        x: [-512, 512, 512, -512],
        y: [-512, -512, 512, 512],
    };
    let grid = CollisionGrid { section: 101, width: 4, height: 4, origin: [-64.0, -64.0], cells: vec![(0, 1); 16], refs: vec![(0, 0xFFFF)] };
    w.ground = TrackGround::new(vec![(grid, vec![floor])], 50, std::sync::Arc::new(BarrierSwitches::new(1)));
    w
}

fn add_at(s: &mut MapSession, solid: &str, id: &str, at: Vec3) -> PropKey {
    let c = s
        .run(Op::Add { solid: solid.into(), position: at, rotation: Mat3::IDENTITY, id: Some(id.into()), ground: false })
        .unwrap();
    c.added[0].clone()
}

fn mesh_edit(s: &MapSession) -> Option<CollisionEdit> {
    s.map.collision.iter().find(|e| matches!(e, CollisionEdit::Mesh { .. })).cloned()
}

fn build(key: &PropKey) -> Op {
    Op::BuildMeshCollision { key: key.clone(), surface: None, levels: None, flip: None }
}

#[test]
fn a_mesh_build_is_one_undo_step_idempotent_and_follows_a_move_on_rebuild() {
    let mut s = MapSession::new(REGION, "my-map", MapMod::default(), mesh_world());
    let base = s.world.ground.faces().count();
    let key = add_at(&mut s, "XC_BOX_01", "box1", Vec3::new(10.0, 10.0, 0.0));
    assert_eq!(s.world.ground.faces().count(), base, "an added model without collision adds none");
    let steps = s.undo_label().map(str::to_string);
    let c = s.run(build(&key)).unwrap();
    assert!(c.changed);
    assert_eq!(c.label, "Build collision XC_BOX_01");
    assert!(c.notes.is_empty(), "{:?}", c.notes);
    // 8 walls and 2 floors reach the world's collision at once (the layer reads them from there).
    assert_eq!(s.world.ground.faces().count(), base + 10);
    let Some(CollisionEdit::Mesh { object, faces, .. }) = mesh_edit(&s) else { panic!("no record") };
    assert_eq!((object.as_str(), faces.len()), ("box1", 10));
    let first = s.map.write();
    let first_faces: Vec<_> = s.world.ground.faces().map(ob_formats::formats::collision::face_record).collect();

    // A second build changes nothing: no step, the same file, the same collision bytes.
    let c = s.run(build(&key)).unwrap();
    assert!(!c.changed);
    assert_eq!(s.map.write(), first);
    let again: Vec<_> = s.world.ground.faces().map(ob_formats::formats::collision::face_record).collect();
    assert_eq!(again, first_faces);

    // Moved: the faces stay where they were until it is rebuilt, which takes the old ones out.
    s.run(Op::Place { key: key.clone(), position: Vec3::new(30.0, 30.0, 0.0), rotation: Mat3::IDENTITY }).unwrap();
    let st = |s: &MapSession| crate::mesh_collision::status(&s.map, &s.world, "box1", s.placement_of(&key).unwrap());
    assert!(matches!(st(&s), crate::mesh_collision::Status::Moved { faces: 10 }));
    s.run(build(&key)).unwrap();
    assert!(matches!(st(&s), crate::mesh_collision::Status::Current { faces: 10 }));
    assert_eq!(s.world.ground.faces().count(), base + 10, "the old faces are gone, not doubled");
    assert_ne!(s.map.write(), first);
    // Back and rebuilt: the first bytes again.
    s.run(Op::Place { key: key.clone(), position: Vec3::new(10.0, 10.0, 0.0), rotation: Mat3::IDENTITY }).unwrap();
    s.run(build(&key)).unwrap();
    assert_eq!(s.map.write(), first);

    // Undo takes the build back as one step, the world with it.
    for _ in 0..4 {
        s.undo();
    }
    assert!(mesh_edit(&s).is_some(), "the first build is still there after undoing moves and a rebuild");
    s.undo();
    assert!(mesh_edit(&s).is_none());
    assert_eq!(s.world.ground.faces().count(), base);
    assert_ne!(steps, None);
    // Redo brings it back.
    s.redo();
    assert_eq!(s.world.ground.faces().count(), base + 10);
}

#[test]
fn a_mesh_build_warns_about_thin_and_open_meshes_and_refuses_originals() {
    let mut s = MapSession::new(REGION, "my-map", MapMod::default(), mesh_world());
    let sheet = add_at(&mut s, "XC_SHEET_01", "sheet1", Vec3::new(10.0, 10.0, 0.0));
    let c = s.run(build(&sheet)).unwrap();
    assert!(c.notes.iter().any(|n| n.contains("open")), "{:?}", c.notes);
    assert!(c.notes.iter().any(|n| n.contains("thin")), "{:?}", c.notes);
    let closed = add_at(&mut s, "XC_BOX_01", "box1", Vec3::new(20.0, 20.0, 0.0));
    assert!(s.run(build(&closed)).unwrap().notes.is_empty());
    // An original prop has its own collision with it.
    let original = cone(&s, 0);
    assert_eq!(s.run(build(&original)), Err(Refused::NotAdded));
    // A model with no triangles gives none.
    let cone_added = add_at(&mut s, "XC_CONE_01", "cone1", Vec3::new(5.0, 5.0, 0.0));
    assert_eq!(s.run(build(&cone_added)), Err(Refused::NoMesh));
    // Deleting the prop takes its collision with it, in the same step.
    let n = s.map.collision.len();
    s.run(Op::Delete { key: closed }).unwrap();
    assert_eq!(s.map.collision.len(), n - 1);
}

#[test]
fn a_mesh_record_round_trips_through_the_map_file() {
    let mut s = MapSession::new(REGION, "my-map", MapMod::default(), mesh_world());
    let key = add_at(&mut s, "XC_BOX_01", "box1", Vec3::new(10.0, 10.0, 0.0));
    s.run(Op::BuildMeshCollision { key, surface: Some(20), levels: Some(true), flip: None }).unwrap();
    let text = s.map.write();
    assert!(text.contains("[collision.mesh]") && text.contains("surface = 20") && text.contains("levels = yes"));
    assert_eq!(MapMod::parse(&text).unwrap(), s.map);
}

// ---- placed lamps ------------------------------------------------------------------------------------------------------

#[test]
fn a_placed_lamp_is_one_undo_step_lights_the_added_prop_and_a_mod_without_one_is_byte_identical() {
    let mut s = MapSession::new(REGION, "my-map", MapMod::default(), look_world());
    let plain = s.map.write();
    let c = s.run(Op::Add { solid: "XC_CONE_01".into(), position: Vec3::new(40.0, 0.0, 0.0), rotation: Mat3::IDENTITY, id: Some("c".into()), ground: false }).unwrap();
    let cone = c.added[0].clone();
    let dark = drawn(&s.world);
    let at = |s: &MapSession| {
        let i = s.placement_of(&cone).unwrap();
        s.world.solids[s.world.placements[i].solid].vertices.iter().map(|v| v.color).collect::<Vec<_>>()
    };
    let unlit = at(&s);
    // A new lamp needs its place; the rest has the warm street lamp's values.
    assert_eq!(s.run(Op::PutLamp { id: "l1".into(), position: None, colour: None, radius: None, inner: None, intensity: None }), Err(Refused::BadValue));
    let c = s.run(Op::PutLamp { id: "l1".into(), position: Some([40.0, 2.0, 1.0]), colour: None, radius: None, inner: None, intensity: None }).unwrap();
    assert!(c.changed && s.undo_label() == Some("Place lamp l1"), "{c:?}");
    assert!(s.adds_changed, "a viewer builds its renderer again for the prop's new colours");
    assert_eq!(s.map.lamps.len(), 1);
    assert!(s.map.write().contains("[lamp]\nid = l1\nregion = L4RA\nposition = 40 2 1\ncolour = 255 190 110\nradius = 30\ninner = 10\nintensity = 0.5\n"));
    let lit = at(&s);
    assert!(lit.iter().zip(&unlit).all(|(a, b)| a[2] > b[2] && a[1] > b[1] && a[0] >= b[0]), "{lit:?} against {unlit:?}");
    // The running world is the world a fresh load of the saved mod makes.
    let fresh = MapSession::new(REGION, "my-map", MapMod::parse(&s.map.write()).unwrap(), look_world());
    assert_eq!(drawn(&s.world), drawn(&fresh.world));
    // Colour and strength change the lamp (one step each); a longer reach keeps the proportions.
    let c = s.run(Op::PutLamp { id: "l1".into(), position: None, colour: Some([0, 0, 255]), radius: Some(60.0), inner: None, intensity: Some(2.0) }).unwrap();
    assert!(c.changed && s.undo_label() == Some("Change lamp l1"));
    assert_eq!((s.map.lamps[0].colour, s.map.lamps[0].radius, s.map.lamps[0].inner, s.map.lamps[0].intensity), ([0, 0, 255], 60.0, 20.0, 2.0));
    assert_ne!(at(&s), lit);
    assert_eq!(s.run(Op::PutLamp { id: "l1".into(), position: None, colour: None, radius: Some(0.1), inner: None, intensity: None }), Err(Refused::BadValue));
    assert_eq!(s.run(Op::PutLamp { id: "L 1".into(), position: Some([0.0; 3]), colour: None, radius: None, inner: None, intensity: None }), Err(Refused::BadValue));
    // Removing it, or undoing everything, gives the dark world and the old file back.
    s.run(Op::RemoveLamp { id: "l1".into() }).unwrap();
    assert_eq!(s.run(Op::RemoveLamp { id: "l1".into() }), Err(Refused::NoLamp));
    assert!(s.map.lamps.is_empty() && !s.map.write().contains("lamp"));
    assert_eq!(drawn(&s.world), dark);
    for _ in 0..3 {
        assert!(s.undo().is_some());
    }
    assert_eq!(at(&s), unlit);
    assert!(s.redo().is_some() && s.redo().is_some());
    assert_ne!(at(&s), unlit, "the lamp comes back with redo");
    while s.undo().is_some() {}
    assert_eq!(s.map.write(), plain);
}

#[test]
fn the_ai_line_is_edited_one_undo_step_per_edit_and_saved_in_the_mod_file() {
    let mut s = session();
    s.run(Op::NewRace { track: 4001, kind: RaceKind::Circuit, id: None }).unwrap();
    let r = || "race-1".to_string();
    let at = |x: f32, y: f32| Vec3::new(x, y, 0.0);
    let add = |index, x, y| Op::AddPoint { race: r(), part: RacePart::AiLine, index, position: at(x, y), heading: 0.0 };
    let mut labels = Vec::new();
    for op in [add(None, 0.0, 0.0), add(None, 100.0, 0.0), add(None, 100.0, 100.0), add(Some(1), 50.0, -10.0)] {
        let c = s.run(op).unwrap();
        assert!(c.changed);
        labels.push(c.label);
    }
    assert_eq!(labels, ["Add AI line point 1", "Add AI line point 2", "Add AI line point 3", "Insert AI line point 2"]);
    assert_eq!(s.map.races[0].ai_line.len(), 4);
    let point = RacePoint { part: RacePart::AiLine, index: 2 };
    let c = s.run(Op::MovePoint { race: r(), point, position: at(110.0, 5.0), heading: Some(90.0) }).unwrap();
    assert_eq!(c.label, "Move AI line point 3");
    assert_eq!(s.map.races[0].ai_line[2], Vec2::new(110.0, 5.0));
    assert_eq!(s.run(Op::DeletePoint { race: r(), point: RacePoint { part: RacePart::AiLine, index: 0 } }).unwrap().label, "Delete AI line point 1");
    assert_eq!(s.map.races[0].ai_line.len(), 3);
    // A point that is not there, or too far out, changes nothing.
    assert_eq!(s.run(Op::DeletePoint { race: r(), point: RacePoint { part: RacePart::AiLine, index: 9 } }), Err(Refused::NoPoint));
    assert_eq!(s.run(add(None, 1e9, 0.0)), Err(Refused::BadValue));
    // The file holds the line and reads back the same; every edit is one undo step, and undo brings it back.
    let text = s.map.write();
    assert_eq!(ob_map::tools::map::format::MapMod::parse(&text).unwrap(), s.map);
    assert_eq!(text.matches("\nai = ").count(), 3);
    for expected in [3, 4, 4, 3, 2, 1] {
        assert_eq!(s.map.races[0].ai_line.len(), expected);
        s.undo().unwrap();
    }
    assert!(s.map.races[0].ai_line.is_empty());
    assert!(!s.map.write().contains("ai ="), "no line: the file is as it was");
    // Redo puts the whole line back.
    for _ in 0..6 {
        s.redo().unwrap();
    }
    assert_eq!(s.map.races[0].ai_line.len(), 3);
}
