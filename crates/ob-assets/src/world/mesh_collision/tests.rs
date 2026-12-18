use super::*;
use crate::collision::BarrierSwitches;
use crate::ground::{GroundQuery, TrackGround};
use glam::Vec2;
use ob_asset_format::graduate::MemItems;
use ob_formats::formats::collision::{COLLISION_PACK, parse_collision_grid, parse_collision_pack};
use ob_formats::formats::visibility_data::{DrivableBoundary, Visibility};
use std::sync::Arc;

/// A closed box of `w × d × h` metres with its foot at z = 0, outward winding.
fn cuboid(w: f32, d: f32, h: f32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let v = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(w, 0.0, 0.0),
        Vec3::new(w, d, 0.0),
        Vec3::new(0.0, d, 0.0),
        Vec3::new(0.0, 0.0, h),
        Vec3::new(w, 0.0, h),
        Vec3::new(w, d, h),
        Vec3::new(0.0, d, h),
    ];
    let t = vec![
        [0, 2, 1],
        [0, 3, 2], // bottom (faces down)
        [4, 5, 6],
        [4, 6, 7], // top
        [0, 1, 5],
        [0, 5, 4], // y = 0
        [1, 2, 6],
        [1, 6, 5], // x = w
        [2, 3, 7],
        [2, 7, 6], // y = d
        [3, 0, 4],
        [3, 4, 7], // x = 0
    ];
    (v, t)
}

/// A 2 x 2 grid of 32 m cells (section 101) with one ordinary floor, 64 m square at 0 m, in all four cells.
fn road() -> Pack {
    let c =
        [Vec3::new(0.0, 0.0, 0.0), Vec3::new(64.0, 0.0, 0.0), Vec3::new(64.0, 64.0, 0.0), Vec3::new(0.0, 64.0, 0.0)];
    let face = CollisionFace {
        vertices: c,
        corners: 4,
        surface: 16,
        flags: 0x10,
        group: 0,
        bounds: (1 << 4) | (2 << 6),
        x: [0, 512, 512, 0],
        y: [0, 0, 512, 512],
    };
    Pack {
        section: 101,
        width: 2,
        height: 2,
        origin: [0.0, 0.0],
        bounds_min: [0.0, 0.0, 0.0],
        bounds_max: [64.0, 64.0, 0.0],
        faces: face_record(&face).to_vec(),
        refs: unpairs(&[(0, 0xFFFF); 4]),
        cells: unpairs(&[(0, 1), (1, 1), (2, 1), (3, 1)]),
    }
}

fn place(x: f32, y: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, 0.0))
}

fn built(at: Mat4) -> MeshFaces {
    let (v, t) = cuboid(4.0, 4.0, 3.0);
    faces_from_mesh(Mesh { vertices: &v, triangles: &t }, at, &Params::default())
}

/// The pack as the game's loader reads it: the open file's items, then the chunk, then the ground.
fn ground_of(p: &Pack) -> (TrackGround, Visibility) {
    p.check(None).expect("COL checks");
    let items =
        MemItems(ob_asset_format::collision::pack_items("TEST", p).into_iter().map(|i| (i.path, i.bytes)).collect());
    let read = ob_asset_format::collision::read_pack(&items, "world/TEST/collision/101.toml", Some(1))
        .expect("open file reads back");
    assert_eq!(&read, p);
    let mut chunk = COLLISION_PACK.to_le_bytes().to_vec();
    let body = read.encode();
    chunk.extend_from_slice(&(body.len() as u32).to_le_bytes());
    chunk.extend_from_slice(&body);
    let c = || ob_formats::formats::bundle::chunks(&chunk, 0).next().unwrap();
    let (section, faces) = parse_collision_pack(c());
    assert_eq!(section, Some(101));
    let grid = parse_collision_grid(c()).unwrap();
    let ground = TrackGround::new(vec![(grid, faces)], 50, Arc::new(BarrierSwitches::new(1)));
    let outline = vec![Vec2::ZERO, Vec2::new(64.0, 0.0), Vec2::new(64.0, 64.0), Vec2::new(0.0, 64.0)];
    let b = DrivableBoundary { section: 101, bbox_min: Vec2::ZERO, bbox_max: Vec2::splat(64.0), points: outline };
    (ground, Visibility { boundaries: vec![b], lists: Vec::new(), detail_limit: 50 })
}

#[test]
fn a_box_gives_floors_and_walls_and_leaves_the_underside() {
    let m = built(place(10.0, 10.0));
    assert_eq!((m.floors, m.walls, m.skipped), (2, 8, 2));
    assert!(m.faces.iter().all(|(f, _)| f.flags == 0 || f.flags == FLAG_WALL));
    assert!(m.faces.windows(2).all(|w| w[0].1 < w[1].1), "sorted, no repeats");
}

#[test]
fn levels_floors_carry_flag_0x01() {
    let (v, t) = cuboid(4.0, 4.0, 3.0);
    let m = faces_from_mesh(
        Mesh { vertices: &v, triangles: &t },
        place(10.0, 10.0),
        &Params { levels: true, ..Params::default() },
    );
    assert_eq!(m.faces.iter().filter(|(f, _)| f.flags == FLAG_LEVELS).count(), 2);
}

#[test]
fn the_same_mesh_gives_the_same_bytes_whatever_the_triangle_order() {
    let (v, mut t) = cuboid(4.0, 4.0, 3.0);
    let a = faces_from_mesh(Mesh { vertices: &v, triangles: &t }, place(10.0, 10.0), &Params::default());
    t.reverse();
    let b = faces_from_mesh(Mesh { vertices: &v, triangles: &t }, place(10.0, 10.0), &Params::default());
    assert_eq!(a.faces.iter().map(|f| f.1).collect::<Vec<_>>(), b.faces.iter().map(|f| f.1).collect::<Vec<_>>());
}

#[test]
fn a_built_pack_passes_the_checks_and_the_ground_query_sees_it() {
    let mut packs = [road()];
    let r = apply(&mut packs, &[], &built(place(10.0, 10.0))).unwrap();
    assert_eq!((r.added, r.cut, r.outside), (10, 0, 0));
    assert_eq!(r.record.len(), 10);
    let (ground, vis) = ground_of(&packs[0]);
    let mut q = GroundQuery::default();
    // On the box's top the ground is 3 m; beside it, the road.
    let top = ground.query(&vis, &mut q, Vec3::new(12.5, 11.5, 10.0)).expect("floor");
    assert_eq!(top.0, 3.0);
    assert_eq!(top.1, Vec3::Z);
    assert_eq!(top.2, 16);
    let mut q = GroundQuery::default();
    assert_eq!(ground.query(&vis, &mut q, Vec3::new(30.0, 30.0, 10.0)).unwrap().0, 0.0);
    // The gather beside the box meets its walls; far from it, none.
    let walls = |x: f32| {
        let mut q = GroundQuery::default();
        ground
            .nearby(&vis, &mut q, Vec2::new(x, 11.0), Vec2::new(x + 0.2, 13.0), Vec2::ZERO)
            .iter()
            .filter(|p| p.flags & 0x02 != 0)
            .count()
    };
    assert!(walls(9.9) > 0);
    assert_eq!(walls(40.0), 0);
}

#[test]
fn building_twice_changes_nothing() {
    let m = built(place(10.0, 10.0));
    let mut packs = [road()];
    let first = apply(&mut packs, &[], &m).unwrap();
    let bytes = packs[0].encode();
    // With the record, and without it (a lost record): the same bytes, no new faces.
    let again = apply(&mut packs, &first.record, &m).unwrap();
    assert!(again.unchanged);
    assert_eq!(again.record, first.record);
    assert_eq!(packs[0].encode(), bytes);
    let lost = apply(&mut packs, &[], &m).unwrap();
    assert!(lost.unchanged);
    assert_eq!((lost.added, lost.present), (0, 10));
    assert_eq!(packs[0].encode(), bytes);
}

#[test]
fn a_moved_object_takes_its_collision_along_and_back_gives_the_same_bytes() {
    let (a, b) = (built(place(10.0, 10.0)), built(place(40.0, 40.0)));
    let mut packs = [road()];
    let first = apply(&mut packs, &[], &a).unwrap();
    let at_a = packs[0].encode();
    let moved = apply(&mut packs, &first.record, &b).unwrap();
    assert_eq!((moved.cut, moved.added), (10, 10));
    let (ground, vis) = ground_of(&packs[0]);
    let h = |x: f32, y: f32| ground.query(&vis, &mut GroundQuery::default(), Vec3::new(x, y, 10.0)).unwrap().0;
    assert_eq!((h(12.5, 11.5), h(42.5, 41.5)), (0.0, 3.0));
    assert_eq!(packs[0].faces.len() / FACE, 11, "the old faces are gone, not left behind");
    let back = apply(&mut packs, &moved.record, &a).unwrap();
    assert_eq!(back.record, first.record);
    assert_eq!(packs[0].encode(), at_a);
}

#[test]
fn an_original_barrier_is_not_doubled() {
    // A barrier of group 2 along the box's x = 10 side, from the foot to 3 m: the box's wall there is the same face.
    let (v, t) = cuboid(4.0, 4.0, 3.0);
    let plain = faces_from_mesh(Mesh { vertices: &v, triangles: &t }, place(10.0, 10.0), &Params::default());
    let wall = plain.faces.iter().find(|(f, _)| f.is_wall()).unwrap().1;
    let mut barrier = wall;
    barrier[0] = 2;
    let mut p = road();
    p.faces.extend_from_slice(&barrier);
    // The barrier is listed in the cells its corners touch.
    let (cf, _) = plain.faces.iter().find(|(_, r)| *r == wall).unwrap();
    let cells = packs_of(cf, &[(p.origin, p.width, p.height)]);
    let (refs, cells) = {
        let add = [(*cf, cells[0].1.clone())];
        edit_cells(&pairs(&p.cells), &pairs(&p.refs), 1, &Default::default(), &add).unwrap()
    };
    p.refs = unpairs(&refs);
    p.cells = unpairs(&cells);
    p.check(None).unwrap();
    let mut packs = [p];
    let r = apply(&mut packs, &[], &plain).unwrap();
    assert_eq!(r.present, 1);
    assert_eq!(r.added, 9);
    assert!(!r.record.contains(&wall));
    let again = apply(&mut packs, &r.record, &plain).unwrap();
    assert!(again.unchanged);
}

#[test]
fn two_placements_of_one_model_own_their_own_faces() {
    let (a, b) = (built(place(10.0, 10.0)), built(place(40.0, 10.0)));
    let mut packs = [road()];
    let ra = apply(&mut packs, &[], &a).unwrap();
    let rb = apply(&mut packs, &[], &b).unwrap();
    let both = packs[0].encode();
    // Rebuilding either one is a no-op and never touches the other.
    assert!(apply(&mut packs, &ra.record, &a).unwrap().unchanged);
    assert!(apply(&mut packs, &rb.record, &b).unwrap().unchanged);
    assert_eq!(packs[0].encode(), both);
    // Moving the second one leaves the first where it was.
    apply(&mut packs, &rb.record, &built(place(40.0, 40.0))).unwrap();
    let (ground, vis) = ground_of(&packs[0]);
    let h = |x: f32, y: f32| ground.query(&vis, &mut GroundQuery::default(), Vec3::new(x, y, 10.0)).unwrap().0;
    assert_eq!((h(12.5, 11.5), h(42.5, 11.5), h(42.5, 41.5)), (3.0, 0.0, 3.0));
}

#[test]
fn a_face_outside_every_grid_is_counted_and_not_written() {
    let mut packs = [road()];
    let r = apply(&mut packs, &[], &built(place(500.0, 500.0))).unwrap();
    assert_eq!((r.added, r.outside), (0, 10));
    assert_eq!(packs[0], road());
}

#[test]
fn a_mirrored_placement_and_a_clockwise_mesh_still_face_outward() {
    let mirrored = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)) * place(-20.0, 10.0);
    let m = built(mirrored);
    assert_eq!((m.floors, m.walls), (2, 8));
    let (v, t) = cuboid(4.0, 4.0, 3.0);
    let cw: Vec<[u32; 3]> = t.iter().map(|t| [t[0], t[2], t[1]]).collect();
    let m = faces_from_mesh(
        Mesh { vertices: &v, triangles: &cw },
        place(10.0, 10.0),
        &Params { flip_winding: true, ..Params::default() },
    );
    assert_eq!(
        m.faces.iter().map(|f| f.1).collect::<Vec<_>>(),
        built(place(10.0, 10.0)).faces.iter().map(|f| f.1).collect::<Vec<_>>()
    );
}
