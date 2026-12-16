//! The ground of a track is the same whether the game reads the original track files or the collision items of a
//! mounted base set (docs/modding/asset-format/collision.md §6, test 2). Runs against the installed game and a base
//! set graduated from it with the collision kind: ignored (with the reason) unless `NFSU2_ROOT` is set, and a run
//! without `NFSU2_BASE_SET` (the set's folder) says so and stops.

mod common;

use glam::{Vec2, Vec3};
use ob_assets::ground::GroundQuery;
use ob_assets::world::World;
use std::hash::{Hash, Hasher};
use std::path::Path;

fn hash_of(text: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// What the height query and the polygon gather answer over a grid of points every 2 m inside each drivable outline:
/// per outline one hash of every answer, bit for bit. `barriers` switches every barrier group of the track on first.
fn sweep(world: &World, barriers: bool) -> (Vec<u64>, usize) {
    for g in 1..world.barrier_groups.len() {
        world.barriers.set(g, barriers);
    }
    let (mut rows, mut points) = (Vec::new(), 0);
    for b in &world.visibility.boundaries {
        let mut q = GroundQuery::default();
        let mut text = String::new();
        let mut y = b.bbox_min.y;
        while y <= b.bbox_max.y {
            let mut x = b.bbox_min.x;
            while x <= b.bbox_max.x {
                let p = Vec2::new(x, y);
                if b.contains(p) {
                    points += 1;
                    let high = world.ground.query(&world.visibility, &mut q, Vec3::new(x, y, 1000.0));
                    // The answer for a car standing on it (a stacked road gives its other level).
                    let low = high.and_then(|h| world.ground.query(&world.visibility, &mut q, Vec3::new(x, y, h.0 + 0.5)));
                    let near = world.ground.nearby(&world.visibility, &mut q, p - 1.0, p + 1.0, Vec2::new(3.0, 0.0));
                    let bits = |a: Option<(f32, Vec3, u8)>| a.map(|(h, n, s)| (h.to_bits(), n.to_array().map(f32::to_bits), s));
                    text += &format!("{:?}{:?}{:?}", bits(high), bits(low), near);
                }
                x += 2.0;
            }
            y += 2.0;
        }
        rows.push(hash_of(&text));
    }
    (rows, points)
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn ground_is_the_same_from_the_base_set() {
    let root = common::game_root();
    let Some(set) = std::env::var_os("NFSU2_BASE_SET") else {
        eprintln!("NFSU2_BASE_SET is not set: no base set to read the ground from, nothing compared");
        return;
    };
    let from_files = World::parse(Path::new(&root), "L4RA").unwrap();
    let layer = ob_asset_format::mount::BaseSet::open(Path::new(&set), None).unwrap();
    ob_core::game_fs::mount(&root, std::sync::Arc::new(layer));
    let stream = ob_core::game_fs::path(&root, "TRACKS/STREAML4RA.BUN");
    assert!(
        ob_asset_format::collision::open_packs(&stream).is_some(),
        "the set holds L4RA's collision packs as items (graduate it with the collision kind)"
    );
    let from_set = World::parse(Path::new(&root), "L4RA").unwrap();
    ob_core::game_fs::unmount();

    // What the loader keeps besides the ground.
    assert!(from_files.ground.pack_count() >= 255, "{} packs", from_files.ground.pack_count());
    assert_eq!(from_set.ground.pack_count(), from_files.ground.pack_count());
    let all = |w: &World| hash_of(&format!("{:?}", w.ground.faces().collect::<Vec<_>>()));
    assert_eq!(all(&from_set), all(&from_files), "every face of every pack, in order");
    assert_eq!(format!("{:?}", from_set.barrier_groups), format!("{:?}", from_files.barrier_groups), "barrier groups");
    assert_eq!(hash_of(&format!("{:?}", from_set.collision_faces)), hash_of(&format!("{:?}", from_files.collision_faces)));
    assert_eq!(
        hash_of(&format!("{:?}", from_set.smackables)),
        hash_of(&format!("{:?}", from_files.smackables)),
        "the knock-over props with their volumes"
    );

    // The height query and the gather over a 2 m grid, barrier groups off and on.
    for barriers in [false, true] {
        let (a, n) = sweep(&from_files, barriers);
        let (b, m) = sweep(&from_set, barriers);
        assert_eq!(n, m);
        assert!(n > 100_000, "{n} points");
        let differ: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
        assert!(differ.is_empty(), "barrier groups {}: outlines {differ:?} answer differently", if barriers { "on" } else { "off" });
        eprintln!("barrier groups {}: {n} points over {} outlines identical", if barriers { "on" } else { "off" }, a.len());
    }
}
