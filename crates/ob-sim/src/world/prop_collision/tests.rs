use ob_formats::formats::collision_data::FLAG_TALL;
use ob_assets::world::*;
use glam::{Mat4, Vec3};
use std::collections::{HashMap, HashSet};
use ob_map::tools::map::format::{CollisionEdit, MapMod, PropEdit};

fn l4ra() -> World {
    World::load(&crate::testkit::game_root(), "L4RA").unwrap()
}

/// Survey (prints): each solid's shapes over its originals.
#[test]
#[ignore = "survey; prints"]
fn survey_solid_shapes() {
    let w = l4ra();
    for name in std::env::var("OB_SURVEY").unwrap_or_default().split(',').filter(|s| !s.is_empty()) {
        let Some(s) = w.solid_named(name) else {
            println!("{name}: no solid");
            continue;
        };
        let so = &w.solids[s];
        let all: Vec<usize> = (0..w.placements.len()).filter(|&i| w.placements[i].solid == s).collect();
        let props = all.iter().filter(|&&i| w.smackables.iter().any(|p| p.placement == i)).count();
        let counts: Vec<usize> =
            all.iter().take(40).map(|&i| w.local_faces(s, w.placements[i].transform).len()).collect();
        println!(
            "{name}: box {:?}..{:?} placements {} props {} counts {:?}",
            so.bbox_min,
            so.bbox_max,
            all.len(),
            props,
            counts
        );
        let shape = w.solid_collision(s);
        for f in &shape {
            println!("   flags {:#x} surf {} {:?}", f.flags, f.surface, &f.corners[..if f.quad { 4 } else { 3 }]);
        }
    }
}

/// Every face of every L4RA pack lists in the cells `cells_of` gives it,
/// with its masks: the rule new faces are written by is the one the
/// shipped packs follow (all but a few faces that only touch a cell's edge).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn new_faces_list_in_cells_as_the_shipped_packs_do() {
    let w = l4ra();
    let (mut cells, mut same_set, mut same_mask) = (0usize, 0usize, 0usize);
    for (pi, g) in w.ground.grids().enumerate() {
        let mut want: Vec<HashMap<u16, u16>> = vec![HashMap::new(); g.cells.len()];
        let mut fi = 0;
        while let Some(f) = w.ground.face_at(pi, fi) {
            for (c, m) in cells_of(f, g.origin, g.width, g.height) {
                want[c].insert(fi as u16, m);
            }
            fi += 1;
        }
        for (c, &(first, count)) in g.cells.iter().enumerate() {
            let got: HashMap<u16, u16> = g.refs[first as usize..(first + count) as usize].iter().copied().collect();
            cells += 1;
            let keys = |m: &HashMap<u16, u16>| m.keys().copied().collect::<HashSet<u16>>();
            if keys(&got) == keys(&want[c]) {
                same_set += 1;
                same_mask += (got == want[c]) as usize;
            }
        }
    }
    eprintln!("cells {cells}: same faces {same_set}, same masks {same_mask}");
    assert!(cells > 14_000);
    assert!(cells - same_set <= 5, "{} cells list other faces", cells - same_set);
    assert!(cells - same_mask <= 20, "{} cells have other masks", cells - same_mask);
}

/// A shipped face written again where it stands (`world_face` of itself)
/// is the same face: its stored corners, heights and bounds byte.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_face_written_where_it_stands_is_the_same_face() {
    let w = l4ra();
    let mut n = 0;
    for pi in 0..w.ground.grids().count() {
        let mut fi = 0;
        while let Some(f) = w.ground.face_at(pi, fi) {
            fi += 1;
            if f.flags & FLAG_TALL != 0 {
                continue;
            }
            let local = LocalFace { corners: f.vertices, quad: f.corners == 4, surface: f.surface, flags: f.flags };
            let g = world_face(&local, Mat4::IDENTITY);
            assert_eq!(
                (g.x, g.y, g.bounds, g.flags, g.corners),
                (f.x, f.y, f.bounds, f.flags, f.corners),
                "pack {pi} face {fi}"
            );
            for k in 0..f.corners {
                assert!(
                    (g.vertices[k] - f.vertices[k]).abs().max_element() < 1.0 / 256.0,
                    "pack {pi} face {fi}: {:?} written as {:?}",
                    f.vertices,
                    g.vertices
                );
            }
            n += 1;
        }
    }
    assert!(n > 100_000, "{n} faces");
}

const LIGHT: &str = "XO_STREETLIGHTD_1A_00";
/// An open spot in the plaza east of the Bayview fountains (the mod in the
/// map editor's walk-through puts its lights here), and the way in.
const SPOT: Vec3 = Vec3::new(-327.0, -535.0, 21.269472);
const WAY_IN: Vec3 = Vec3::new(0.0, -1.0, 0.0);

fn with_mod(props: Vec<PropEdit>) -> World {
    let mut w = l4ra();
    let m = MapMod { props, ..Default::default() };
    w.apply_map_mods("L4RA", &[("test".to_string(), m)]);
    w
}

fn add(solid: &str, at: Vec3) -> PropEdit {
    PropEdit::Add { section: None,
        id: "a".into(),
        region: "L4RA".into(),
        solid: solid.into(),
        position: at,
        rotation: glam::Mat3::IDENTITY,
    }
}

/// A car at `speed` m/s, full throttle, at `hz` steps a second, from 40 m
/// before `target` straight at it: how far past `target` its centre gets.
fn drive_at(w: &World, car: &ob_assets::car::Car, target: Vec3, dir: Vec3, speed: f32, hz: f32) -> f32 {
    let start = target - dir * 40.0 + Vec3::Z * 0.6;
    let mut s = crate::drive::CarState::new(start, dir.y.atan2(dir.x));
    s.velocity = dir * speed;
    let controls = crate::drive::Controls { throttle: 1.0, ..Default::default() };
    let mut furthest = f32::MIN;
    for _ in 0..(hz * 1.5) as usize {
        s.step(car, w, controls, 1.0 / hz);
        furthest = furthest.max((s.position - target).dot(dir));
    }
    furthest
}

fn index_of_light_with_collision(w: &World) -> usize {
    let s = w.solid_named(LIGHT).unwrap();
    (0..w.placements.len())
        .find(|&i| w.placements[i].solid == s && !w.collision_of_placement(s, w.placements[i].transform).is_empty())
        .unwrap()
}

/// A street light added in the open plaza stops a car at top speed (it
/// drives through the empty spot) at 30, 60, 120 and 200 steps a second,
/// with the original street light's own six walls.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_added_street_light_stops_a_car_at_top_speed_at_every_rate() {
    let root = crate::testkit::game_root();
    let car = ob_assets::car::Car::load(&root, "240SX").unwrap();
    let plain = l4ra();
    let lit = with_mod(vec![add(LIGHT, SPOT)]);
    assert_eq!(lit.map_overlay.collision.solids_with_collision, 1);
    let added = lit.map_overlay.collision.added;
    assert!(added >= 6 && added % 6 == 0, "{added} faces written (six per pack)");
    for hz in [30.0, 60.0, 120.0, 200.0] {
        let through = drive_at(&plain, &car, SPOT, WAY_IN, 70.0, hz);
        let stopped = drive_at(&lit, &car, SPOT, WAY_IN, 70.0, hz);
        eprintln!("{hz} Hz: without the light {through:.2} m past it, with it {stopped:.2} m");
        assert!(through > 3.0, "{hz} Hz: the spot is open without the light ({through} m)");
        assert!(stopped < 0.0, "{hz} Hz: the car's centre passed the added light ({stopped} m)");
    }
}

/// A moved original street light takes its collision along: nothing is
/// left where it stood, and it blocks at its new place; a deleted one
/// leaves no collision.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_moved_street_light_takes_its_collision_along() {
    let root = crate::testkit::game_root();
    let car = ob_assets::car::Car::load(&root, "240SX").unwrap();
    let plain = l4ra();
    let i = index_of_light_with_collision(&plain);
    let s = plain.placements[i].solid;
    let old = plain.placements[i].transform;
    let own = plain.collision_of_placement(s, old).len();
    let target = plain.placement_ref("L4RA", i).unwrap();
    let rotation = glam::Mat3::from_quat(glam::Quat::from_rotation_z(0.7));
    let moved = with_mod(vec![PropEdit::Move { target: target.clone(), position: SPOT, rotation }]);
    assert!(moved.collision_of_placement(s, old).is_empty(), "nothing left at its old place");
    assert_eq!(moved.map_overlay.collision.cut, own);
    assert_eq!(moved.collision_of_placement(s, moved.placements[i].transform).len() % 6, 0);
    assert!(!moved.collision_of_placement(s, moved.placements[i].transform).is_empty());
    for hz in [30.0, 60.0, 120.0, 200.0] {
        let stopped = drive_at(&moved, &car, SPOT, WAY_IN, 70.0, hz);
        assert!(stopped < 0.0, "{hz} Hz: the car's centre passed the moved light ({stopped} m)");
    }
    let deleted = with_mod(vec![PropEdit::Delete { target }]);
    assert!(deleted.collision_of_placement(s, old).is_empty());
    assert_eq!(deleted.map_overlay.collision.added, 0);
}

/// Without a mod, and with a mod that only adds knock-over props and
/// solids the original gives no collision, the packs are the original's.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn knock_over_props_and_solids_without_collision_leave_the_packs_alone() {
    let plain = l4ra();
    let w = with_mod(vec![
        add("XO_ROADBARRIERB_1A_00", SPOT),
        add("XO_FENCEF_1A_00", SPOT + Vec3::X * 10.0),
        add("XO_PARKBENCHA_1A_00", SPOT + Vec3::X * 20.0),
    ]);
    assert_eq!(w.map_overlay.collision, PropCollision::default());
    let grids = |w: &World| w.ground.grids().map(|g| (g.cells.clone(), g.refs.clone())).collect::<Vec<_>>();
    assert!(grids(&plain) == grids(&w), "the packs changed");
    assert_eq!(w.collision_faces.len(), plain.collision_faces.len());
    assert_eq!(w.smackables.len(), plain.smackables.len() + 2, "the barrier and the fence knock over");
}

/// The static collision, face by face and cell by cell, and the collision
/// triangles (bit for bit).
fn collision_of(w: &World) -> (Vec<String>, Vec<(u32, [[u32; 3]; 3], bool, u8, u8)>) {
    let mut packs = Vec::new();
    for (pi, g) in w.ground.grids().enumerate() {
        packs.push(format!("{:?} {:?} {:?}", g.origin, g.cells, g.refs));
        let mut fi = 0;
        while let Some(f) = w.ground.face_at(pi, fi) {
            packs.push(format!("{pi}/{fi} {:?}", f));
            fi += 1;
        }
    }
    let faces = w
        .collision_faces
        .iter()
        .map(|s| (s.tag, s.corners.map(|v| v.to_array().map(f32::to_bits)), s.wall, s.flags, s.group))
        .collect();
    (packs, faces)
}

/// The editor's live re-apply (`reapply_map_mod`, each edit and undo)
/// gives the world the static collision a load with the mod gives it, face
/// for face; taking the edits back leaves the original's collision, bit for
/// bit.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_editors_live_world_has_the_collision_a_load_gives() {
    let plain = l4ra();
    let original = collision_of(&plain);
    let i = index_of_light_with_collision(&plain);
    let target = plain.placement_ref("L4RA", i).unwrap();
    let rotation = glam::Mat3::from_quat(glam::Quat::from_rotation_z(0.7));
    let wagon = plain.placement_ref("L4RA", flatbed_with_floor(&plain)).unwrap();
    let steps: Vec<Vec<PropEdit>> = vec![
        vec![PropEdit::Move { target: target.clone(), position: SPOT, rotation }],
        vec![PropEdit::Move { target: target.clone(), position: SPOT + Vec3::X * 6.0, rotation }],
        vec![add(LIGHT, SPOT), PropEdit::Move { target: target.clone(), position: SPOT + Vec3::X * 6.0, rotation }],
        vec![add(LIGHT, SPOT), PropEdit::Delete { target: target.clone() }],
        // A solid with a floor of its own: moved, added and deleted.
        vec![PropEdit::Move { target: wagon.clone(), position: SPOT + Vec3::X * 20.0, rotation }],
        vec![add(FLATBED, SPOT + Vec3::X * 40.0), PropEdit::Move { target: wagon.clone(), position: SPOT, rotation }],
        vec![add(FLATBED, SPOT + Vec3::X * 40.0), PropEdit::Delete { target: wagon.clone() }],
        vec![add("XO_ROADBARRIERB_1A_00", SPOT)],
        vec![],
    ];
    let mut live = l4ra();
    for (k, props) in steps.into_iter().enumerate() {
        let m = MapMod { props, ..Default::default() };
        live.reapply_map_mod("L4RA", "test", &m);
        let mut loaded = l4ra();
        loaded.apply_map_mods("L4RA", &[("test".to_string(), m.clone())]);
        assert_eq!(live.map_overlay.collision, loaded.map_overlay.collision, "step {k}: counts");
        assert!(collision_of(&live) == collision_of(&loaded), "step {k}: the live world's collision is not the load's");
        if m.props.iter().all(|e| matches!(e, PropEdit::Add { solid, .. } if solid.starts_with("XO_ROAD"))) {
            assert!(collision_of(&live) == original, "step {k}: the original's collision is not back");
        }
    }
}

/// In the editor's live world a car (the 240SX, full throttle at 70 m/s)
/// is stopped by a street light where the editor moved it, at 30, 60, 120
/// and 200 steps a second, and the light's walls are gone from where it
/// stood; moving it back brings them back there.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_street_light_moved_in_the_editor_blocks_at_once_where_it_now_stands() {
    let root = crate::testkit::game_root();
    let car = ob_assets::car::Car::load(&root, "240SX").unwrap();
    let mut live = l4ra();
    let i = index_of_light_with_collision(&live);
    let s = live.placements[i].solid;
    let old = live.placements[i].transform;
    let own = live.collision_of_placement(s, old).len();
    let target = live.placement_ref("L4RA", i).unwrap();
    for hz in [30.0, 60.0, 120.0, 200.0] {
        let through = drive_at(&live, &car, SPOT, WAY_IN, 70.0, hz);
        assert!(through > 3.0, "{hz} Hz: the spot is open before the move ({through} m)");
    }
    let m = MapMod {
        props: vec![PropEdit::Move { target: target.clone(), position: SPOT, rotation: glam::Mat3::IDENTITY }],
        ..Default::default()
    };
    assert!(live.reapply_map_mod("L4RA", "test", &m));
    assert!(live.collision_of_placement(s, old).is_empty(), "nothing left at its old place");
    assert_eq!(live.map_overlay.collision.cut, own);
    for hz in [30.0, 60.0, 120.0, 200.0] {
        let stopped = drive_at(&live, &car, SPOT, WAY_IN, 70.0, hz);
        eprintln!("{hz} Hz: moved light {stopped:.2} m");
        assert!(stopped < 0.0, "{hz} Hz: the car's centre passed the moved light ({stopped} m)");
    }
    live.reapply_map_mod("L4RA", "test", &MapMod::default());
    assert_eq!(live.collision_of_placement(s, old).len(), own, "its walls are back at its own place");
    for hz in [30.0, 60.0, 120.0, 200.0] {
        let through = drive_at(&live, &car, SPOT, WAY_IN, 70.0, hz);
        assert!(through > 3.0, "{hz} Hz: the spot is open again ({through} m)");
    }
}

/// A wall drawn across the plaza's open spot, 20 m long and 1.5 m tall.
fn drawn_wall() -> CollisionEdit {
    let across = Vec3::new(-WAY_IN.y, WAY_IN.x, 0.0);
    CollisionEdit::Wall {
        id: "wall-1".into(),
        region: "L4RA".into(),
        from: SPOT - across * 10.0,
        to: SPOT + across * 10.0,
        height: 1.5,
        surface: 16,
    }
}

/// A wall drawn in the editor stops a car (the 240SX at 70 m/s, full
/// throttle) at 30, 60, 120 and 200 steps a second, a load of the mod
/// gives the same collision face for face, and taking the wall out again
/// (undo) leaves the original's collision bit for bit, the spot open.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_drawn_wall_stops_a_car_at_every_rate_and_goes_with_its_undo() {
    let root = crate::testkit::game_root();
    let car = ob_assets::car::Car::load(&root, "240SX").unwrap();
    let mut live = l4ra();
    let original = collision_of(&live);
    let m = MapMod { collision: vec![drawn_wall()], ..Default::default() };
    assert!(live.reapply_map_mod("L4RA", "test", &m));
    assert!(live.map_overlay.collision.added >= 4, "{:?}", live.map_overlay.collision);
    let mut loaded = l4ra();
    loaded.apply_map_mods("L4RA", &[("test".to_string(), m.clone())]);
    assert!(collision_of(&live) == collision_of(&loaded), "the live world's collision is not the load's");
    for hz in [30.0, 60.0, 120.0, 200.0] {
        let stopped = drive_at(&live, &car, SPOT, WAY_IN, 70.0, hz);
        eprintln!("{hz} Hz: drawn wall {stopped:.2} m");
        assert!(stopped < 0.0, "{hz} Hz: the car passed the drawn wall ({stopped} m)");
        // From the other side too: the wall is closed.
        let back = drive_at(&live, &car, SPOT, -WAY_IN, 70.0, hz);
        assert!(back < 0.0, "{hz} Hz: the car passed the drawn wall from behind ({back} m)");
    }
    assert!(live.reapply_map_mod("L4RA", "test", &MapMod::default()));
    assert!(collision_of(&live) == original, "the original's collision is not back");
    for hz in [30.0, 60.0, 120.0, 200.0] {
        let through = drive_at(&live, &car, SPOT, WAY_IN, 70.0, hz);
        assert!(through > 3.0, "{hz} Hz: the spot is not open again ({through} m)");
    }
    // Redo: the same faces again.
    live.reapply_map_mod("L4RA", "test", &m);
    assert!(collision_of(&live) == collision_of(&loaded), "redo does not give the same collision");
}

/// Removing an original street light's walls (its faces by their corners,
/// as the collision view's Inspector names them) takes them out of every
/// pack and the collision triangles exactly as deleting the light does
/// (the light's model stays); the live re-apply gives the load's.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn removed_original_walls_leave_what_a_deleted_light_leaves() {
    let plain = l4ra();
    let i = index_of_light_with_collision(&plain);
    let (light, p) = (plain.placements[i].solid, plain.placements[i].transform);
    let faces = plain.collision_of_placement(light, p);
    let mut remove: Vec<CollisionEdit> = Vec::new();
    for (pi, fi) in &faces {
        let f = plain.ground.face_at(*pi, *fi).unwrap();
        let corners = f.vertices[..f.corners].to_vec();
        if !remove.iter().any(|e| matches!(e, CollisionEdit::Remove { corners: c, .. } if *c == corners)) {
            remove.push(CollisionEdit::Remove { region: "L4RA".into(), corners });
        }
    }
    let m = MapMod { collision: remove, ..Default::default() };
    let mut w = l4ra();
    w.apply_map_mods("L4RA", &[("test".to_string(), m.clone())]);
    assert_eq!(w.map_overlay.collision.cut, faces.len());
    assert_eq!(w.map_overlay.collision.unmatched, 0);
    assert!(w.collision_of_placement(light, p).is_empty(), "no wall left at the light");
    assert_eq!(w.placements[i].flags, plain.placements[i].flags, "the light itself stays");
    let target = w.placement_ref("L4RA", i).unwrap();
    let del = with_mod(vec![PropEdit::Delete { target }]);
    assert!(collision_of(&w) == collision_of(&del), "the removal is not the collision a deleted light leaves");
    let mut live = l4ra();
    live.reapply_map_mod("L4RA", "test", &m);
    assert!(collision_of(&live) == collision_of(&w), "the live world's removal is not the load's");
    // A face the region does not have is counted, nothing else changes.
    let none = MapMod {
        collision: vec![CollisionEdit::Remove { region: "L4RA".into(), corners: vec![Vec3::splat(0.125); 3] }],
        ..Default::default()
    };
    let mut n = l4ra();
    n.apply_map_mods("L4RA", &[("test".to_string(), none)]);
    assert_eq!(n.map_overlay.collision.unmatched, 1);
    assert_eq!(n.map_overlay.collision.unmatched_at, vec![Vec3::splat(0.125)], "where the checks point");
    assert!(collision_of(&n) == collision_of(&plain));
}

/// Drawn ground is the floor under a car: a platform drawn 0.5 m over the
/// plaza carries a car standing on it that much higher.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_car_stands_on_drawn_ground() {
    let root = crate::testkit::game_root();
    let car = ob_assets::car::Car::load(&root, "240SX").unwrap();
    let rest = |w: &World| {
        let mut s = crate::drive::CarState::new(SPOT + Vec3::Z * 1.0, 0.0);
        for _ in 0..180 {
            s.step(&car, w, crate::drive::Controls::default(), 1.0 / 60.0);
        }
        s.position.z
    };
    let plain = l4ra();
    let up = 0.5;
    let base = plain.collision().ground_at(SPOT + Vec3::Z).map_or(SPOT.z, |(z, _)| z);
    let outline = [(-6.0, -6.0), (6.0, -6.0), (6.0, 6.0), (-6.0, 6.0)]
        .map(|(x, y)| Vec3::new(SPOT.x + x, SPOT.y + y, base + up))
        .to_vec();
    let m = MapMod {
        collision: vec![CollisionEdit::Ground { id: "ground-1".into(), region: "L4RA".into(), outline, surface: 16 }],
        ..Default::default()
    };
    let mut w = l4ra();
    w.apply_map_mods("L4RA", &[("test".to_string(), m)]);
    let (low, high) = (rest(&plain), rest(&w));
    eprintln!("on the plaza {low:.3}, on the drawn ground {high:.3}");
    assert!((high - low - up).abs() < 0.08, "{low} → {high}");
}

/// The faces a mod's edits write are listed with what wrote them: a drawn wall's are `Drawn`, and each is a face
/// the world's packs hold now (the collision view marks them apart from the original's by their corners).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn written_faces_are_marked_with_their_origin() {
    let mut w = l4ra();
    assert!(w.map_overlay.collision.marks.is_empty());
    let m = MapMod { collision: vec![drawn_wall()], ..Default::default() };
    assert!(w.reapply_map_mod("L4RA", "test", &m));
    let marks = &w.map_overlay.collision.marks;
    assert!(marks.len() >= 4, "{marks:?}");
    assert!(marks.iter().all(|(o, _)| *o == CollisionOrigin::Drawn));
    let held: HashSet<Vec<[i32; 3]>> = w
        .ground
        .listed_faces()
        .map(|f| face_key(&f.vertices[..f.corners.clamp(3, 4)]))
        .collect();
    assert!(marks.iter().all(|(_, k)| held.contains(k)), "a marked face is not in the packs as read back");
    // Taking the edit back leaves none.
    assert!(w.reapply_map_mod("L4RA", "test", &MapMod::default()));
    assert!(w.map_overlay.collision.marks.is_empty());
}

/// Survey (prints): the floors standing inside the boxes of each solid's original placements, and how many of
/// them lie on the solid's own model.
#[test]
#[ignore = "survey; prints"]
fn survey_floors_in_solid_boxes() {
    let w = l4ra();
    let last = w.map_overlay.first_added.unwrap_or(w.placements.len());
    let mut rows = Vec::new();
    for s in 0..w.solids.len() {
        let so = &w.solids[s];
        let originals: Vec<usize> = (0..last)
            .filter(|&i| w.placements[i].solid == s && !w.smackables.iter().any(|p| p.placement == i))
            .collect();
        if originals.is_empty() {
            continue;
        }
        let tris: Vec<[Vec3; 3]> = so
            .indices
            .chunks_exact(3)
            .filter_map(|t| {
                let v = |k: u16| so.vertices.get(k as usize).map(|v| Vec3::from_array(v.position));
                Some([v(t[0])?, v(t[1])?, v(t[2])?])
            })
            .collect();
        let (mut cand, mut on, mut with) = (0usize, 0usize, 0usize);
        let mut flags: HashMap<u8, usize> = HashMap::new();
        for &i in originals.iter().take(64) {
            let t = w.placements[i].transform;
            let fl = w.floors_in_box(s, t);
            if !fl.is_empty() {
                with += 1;
            }
            for f in &fl {
                cand += 1;
                *flags.entry(f.flags).or_default() += 1;
                let n = if f.quad { 4 } else { 3 };
                let d = f.corners[..n].iter().map(|c| tris.iter().map(|tr| dist_to_tri(*c, tr)).fold(f32::MAX, f32::min)).fold(0.0, f32::max);
                if d < 0.15 {
                    on += 1;
                }
            }
        }
        if cand > 0 {
            rows.push((so.name.clone(), originals.len(), with, cand, on, so.bbox_min, so.bbox_max, flags));
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.3));
    let (tc, to) = rows.iter().fold((0, 0), |(a, b), r| (a + r.3, b + r.4));
    println!("solids with floors in a box: {}, floors {tc}, on the model {to}", rows.len());
    for r in &rows {
        println!("{:28} placements {:4} with {:4} floors {:5} on-model {:5} box {:?}..{:?} flags {:?}", r.0, r.1, r.2, r.3, r.4, r.5, r.6, r.7);
    }
}

fn dist_to_tri(p: Vec3, t: &[Vec3; 3]) -> f32 {
    // Closest point on a triangle (Ericson).
    let (a, b, c) = (t[0], t[1], t[2]);
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return p.distance(a);
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return p.distance(b);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return p.distance(a + ab * (d1 / (d1 - d3)));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return p.distance(c);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return p.distance(a + ac * (d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return p.distance(b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = 1.0 / (va + vb + vc);
    p.distance(a + ab * (vb * denom) + ac * (vc * denom))
}

/// Survey (prints): per solid with two or more original placements, the floors in a placement's box that another
/// placement's box also has, at the same place in the solid's space.
#[test]
#[ignore = "survey; prints"]
fn survey_recurring_floors() {
    let w = l4ra();
    let last = w.map_overlay.first_added.unwrap_or(w.placements.len());
    let (mut solids, mut with_rec, mut total) = (0, 0, 0);
    for s in 0..w.solids.len() {
        let originals: Vec<usize> = (0..last)
            .filter(|&i| w.placements[i].solid == s && !w.smackables.iter().any(|p| p.placement == i))
            .take(64)
            .collect();
        if originals.len() < 2 {
            continue;
        }
        let per: Vec<Vec<LocalFace>> = originals.iter().map(|&i| w.floors_in_box(s, w.placements[i].transform)).collect();
        if per.iter().all(|p| p.is_empty()) {
            continue;
        }
        solids += 1;
        let mut rec = Vec::new();
        for (k, fl) in per.iter().enumerate() {
            let n = fl
                .iter()
                .filter(|f| per.iter().enumerate().any(|(j, o)| j != k && o.iter().any(|g| same_floor(f, g))))
                .count();
            rec.push(n);
        }
        let any: usize = rec.iter().sum();
        if any > 0 {
            with_rec += 1;
            total += any;
            let flags: HashSet<u8> = per.iter().flatten().map(|f| f.flags).collect();
            println!(
                "{:32} placements {:3} in-box {:?} recurring {:?} flags {:?} box z {:.2}..{:.2}",
                w.solids[s].name,
                originals.len(),
                per.iter().map(Vec::len).collect::<Vec<_>>(),
                rec,
                flags,
                w.solids[s].bbox_min[2],
                w.solids[s].bbox_max[2]
            );
        }
    }
    println!("solids with floors in a box (2+ placements): {solids}; with recurring floors: {with_rec}; faces {total}");
}

const FLATBED: &str = "XO_TRAINFLATBEDA_1A_BS_00";

/// The floors a solid takes with it are its own (at the same place in the space of half its original
/// placements), never the ground under it: on L4RA the flatbed wagon's deck and the shop patio, and no floor of a
/// solid placed once (the road, the terrain) or of the three whose copies stand alike on the ground in a few
/// places (a park lamp, a fence, a grain wagon).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn only_a_solids_own_floors_go_with_it() {
    let w = l4ra();
    let mut placed: HashMap<usize, usize> = HashMap::new();
    for p in &w.placements {
        *placed.entry(p.solid).or_default() += 1;
    }
    let mut with: Vec<(String, usize)> = placed
        .iter()
        .filter(|&(_, &n)| n >= 2)
        .filter_map(|(&s, _)| {
            let f = w.solid_floor(s);
            (!f.is_empty()).then(|| (w.solids[s].name.clone(), f.len()))
        })
        .collect();
    with.sort();
    eprintln!("solids with floors of their own: {with:?}");
    let names: Vec<&str> = with.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["TRN_SHOPMODPATIOC", FLATBED]);
    for name in ["XO_PARKLAMPA_1A_00", "XW_FENCEA_1B_00", "XO_TRAINGRAINB_1A_BS_00", "PAN_HILLRIDGE"] {
        assert!(w.solid_floor(w.solid_named(name).unwrap()).is_empty(), "{name} takes the ground under it");
    }
    // The surface ids are the original's.
    let s = w.solid_named(FLATBED).unwrap();
    let floor = w.solid_floor(s);
    let i = flatbed_with_floor(&w);
    let t = w.placements[i].transform;
    for f in &floor {
        assert!(w.floors_in_box(s, t).iter().any(|g| same_floor(f, g) && g.surface == f.surface), "{f:?}");
    }
}

/// An original flatbed wagon whose deck is in the packs.
fn flatbed_with_floor(w: &World) -> usize {
    let s = w.solid_named(FLATBED).unwrap();
    let floor = w.solid_floor(s);
    (0..w.placements.len())
        .find(|&i| {
            w.placements[i].solid == s
                && w.floors_in_box(s, w.placements[i].transform).iter().filter(|f| floor.iter().any(|g| same_floor(f, g))).count()
                    == floor.len()
        })
        .unwrap()
}

/// The middle of the flatbed's deck in its space, and the deck's height there.
fn deck(w: &World) -> Vec3 {
    let floor = w.solid_floor(w.solid_named(FLATBED).unwrap());
    let (lo, hi) = floor.iter().flat_map(|f| f.corners).fold((Vec3::MAX, Vec3::MIN), |(l, h), c| (l.min(c), h.max(c)));
    let mid = (lo + hi) * 0.5;
    Vec3::new(mid.x, mid.y, hi.z)
}

/// Where a car (the 240SX) let down 1 m over `at` comes to rest after 3 s at `hz` steps a second: its height.
fn rest_at(w: &World, car: &ob_assets::car::Car, at: Vec3, heading: f32, hz: f32) -> f32 {
    let mut s = crate::drive::CarState::new(at + Vec3::Z * 1.0, heading);
    for _ in 0..(hz * 3.0) as usize {
        s.step(car, w, crate::drive::Controls::default(), 1.0 / hz);
    }
    s.position.z
}

/// A deleted flatbed wagon leaves no deck behind (a car let down there falls to the ground under it), a moved
/// one carries its deck to its new place (a car stands on it there, and falls through where it stood), an added
/// one has a deck at its place; at 30, 60, 120 and 200 steps a second.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_solids_floor_goes_where_it_goes() {
    let root = crate::testkit::game_root();
    let car = ob_assets::car::Car::load(&root, "240SX").unwrap();
    let plain = l4ra();
    let s = plain.solid_named(FLATBED).unwrap();
    let i = flatbed_with_floor(&plain);
    let old = plain.placements[i].transform;
    let d = deck(&plain);
    let on_old = old.transform_point3(d);
    let heading_of = |t: Mat4| {
        let x = t.transform_vector3(Vec3::X);
        x.y.atan2(x.x)
    };
    let target = plain.placement_ref("L4RA", i).unwrap();
    let rotation = glam::Mat3::from_quat(glam::Quat::from_rotation_z(0.7));
    let moved = with_mod(vec![PropEdit::Move { target: target.clone(), position: SPOT, rotation }]);
    let deleted = with_mod(vec![PropEdit::Delete { target }]);
    let added = with_mod(vec![add(FLATBED, SPOT)]);
    let floor = plain.solid_floor(s).len();
    assert!(moved.map_overlay.collision.cut >= floor, "{:?}", moved.map_overlay.collision);
    let at_new = |w: &World| {
        // (A lit added or moved prop points at its own copy of the model: its model is `plain_solid`.)
        let t = w
            .placements
            .iter()
            .enumerate()
            .rev()
            .find(|(i, p)| w.plain_solid(*i) == Some(s) && p.transform.w_axis.truncate().distance(SPOT) < 0.5)
            .unwrap()
            .1
            .transform;
        (t.transform_point3(d), heading_of(t))
    };
    let ground = plain.collision().ground_at(SPOT + Vec3::Z).map_or(SPOT.z, |(z, _)| z);
    for hz in [30.0, 60.0, 120.0, 200.0] {
        let on = rest_at(&plain, &car, on_old, heading_of(old), hz);
        let gone = rest_at(&deleted, &car, on_old, heading_of(old), hz);
        let left = rest_at(&moved, &car, on_old, heading_of(old), hz);
        let (p, h) = at_new(&moved);
        let there = rest_at(&moved, &car, p, h, hz);
        let (p, h) = at_new(&added);
        let new = rest_at(&added, &car, p, h, hz);
        let open = rest_at(&plain, &car, p, h, hz);
        eprintln!(
            "{hz} Hz: deck at {:.2}: on it {on:.2}, deleted {gone:.2}, moved away {left:.2}; moved deck at {:.2}: {there:.2}, added {new:.2}, plaza {open:.2} (ground {ground:.2})",
            on_old.z, p.z
        );
        assert!(on > on_old.z - 0.5, "{hz} Hz: the original deck does not carry the car ({on})");
        assert!(gone < on - 0.8, "{hz} Hz: a deleted wagon's deck still carries the car ({gone})");
        assert!(left < on - 0.8, "{hz} Hz: a moved wagon's deck is left behind ({left})");
        assert!(there > p.z - 0.5 && there > open + 0.8, "{hz} Hz: the moved deck does not carry the car ({there})");
        assert!(new > p.z - 0.5 && new > open + 0.8, "{hz} Hz: the added deck does not carry the car ({new})");
    }
}

/// A prop that takes light (a copy of its model for the neighbours' light or a placed lamp's pool) collides as
/// one that does not: the collision follows the original solid, never the copy. An added flatbed wagon with a lamp
/// beside it has a model copy of its own and carries a car on its deck exactly as the unlit one does.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_lit_added_prop_collides_like_an_unlit_one() {
    let root = crate::testkit::game_root();
    let car = ob_assets::car::Car::load(&root, "240SX").unwrap();
    let plain = l4ra();
    let s = plain.solid_named(FLATBED).unwrap();
    let d = deck(&plain);
    let lamp = ob_map::tools::map::format::PlacedLamp::new("l", "L4RA", SPOT + Vec3::new(2.0, 0.0, 3.0));
    let mut lit = l4ra();
    let m = MapMod { props: vec![add(FLATBED, SPOT)], lamps: vec![lamp], ..Default::default() };
    lit.apply_map_mods("L4RA", &[("test".to_string(), m)]);
    let unlit = with_mod(vec![add(FLATBED, SPOT)]);
    let find = |w: &World| (0..w.placements.len()).rev().find(|&i| w.plain_solid(i) == Some(s) && w.placements[i].transform.w_axis.truncate().distance(SPOT) < 0.5).unwrap();
    let (a, b) = (find(&lit), find(&unlit));
    assert!(lit.has_look(a), "the lamp's pool is on a copy of the model");
    assert_ne!(lit.placements[a].solid, s);
    assert_eq!(lit.placements[a].transform, unlit.placements[b].transform);
    // The same collision faces, and the same rest of a car let down on the deck at every step rate.
    assert_eq!(lit.map_overlay.collision.added, unlit.map_overlay.collision.added);
    assert!(lit.map_overlay.collision.added > 0, "the wagon's deck is in the collision");
    let on = lit.placements[a].transform.transform_point3(d);
    let heading = {
        let x = lit.placements[a].transform.transform_vector3(Vec3::X);
        x.y.atan2(x.x)
    };
    for hz in [30.0, 60.0, 120.0, 200.0] {
        let (l, u) = (rest_at(&lit, &car, on, heading, hz), rest_at(&unlit, &car, on, heading, hz));
        assert!((l - u).abs() < 1e-4 && l > on.z - 0.5, "{hz} Hz: lit {l}, unlit {u}, deck {}", on.z);
    }
}
