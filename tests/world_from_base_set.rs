//! A track's world is the same whether the game reads the original track files or the scenery items of a mounted base
//! set (docs/modding/asset-format/world.md §6). Runs against the installed game and a base set graduated from it with
//! the world kind: ignored (with the reason) unless `NFSU2_ROOT` is set, and a run without `NFSU2_BASE_SET` (the
//! set's folder) says so and stops. `NFSU2_REGIONS` (default every region) names the regions to compare.

mod common;

use ob_assets::world::World;
use std::hash::{Hash, Hasher};
use std::path::Path;

fn hash_of(text: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_world_is_the_same_from_the_base_set() {
    let root = common::game_root();
    let Some(set) = std::env::var_os("NFSU2_BASE_SET") else {
        eprintln!("NFSU2_BASE_SET is not set: no base set to read the world from, nothing compared");
        return;
    };
    let regions: Vec<String> =
        std::env::var("NFSU2_REGIONS").map(|v| v.split(',').map(str::to_string).collect()).unwrap_or_else(|_| {
            ["L4RA", "L4RB", "L4RC", "L4RD", "L4RF", "L4RG", "L4RH", "L4RR"].map(str::to_string).to_vec()
        });
    let from_files: Vec<World> = regions.iter().map(|r| World::parse(Path::new(&root), r).unwrap()).collect();
    let layer = ob_asset_format::mount::BaseSet::open(Path::new(&set), None).unwrap();
    ob_core::game_fs::mount(&root, std::sync::Arc::new(layer));
    for (region, files) in regions.iter().zip(&from_files) {
        let track = ob_core::game_fs::path(&root, &format!("TRACKS/{region}.BUN"));
        let stream = ob_core::game_fs::path(&root, &format!("TRACKS/STREAM{region}.BUN"));
        let open = ob_asset_format::world::open_scenery(&track)
            .unwrap_or_else(|| panic!("{region}: the set holds no scenery items (graduate it with the world kind)"))
            .unwrap();
        assert!(!open.is_empty(), "{region}: scenery sections");
        let sparse = ob_core::game_fs::sparse(&stream, &ob_asset_format::world::OPEN_SCENERY_CHUNKS)
            .unwrap_or_else(|| panic!("{region}: no sparse stream file"));
        let whole = ob_core::game_fs::layered(&stream).expect("the layer holds the stream file");
        assert_eq!(sparse.len(), whole.len(), "{region}: the sparse file is as long as the original");
        assert_ne!(&sparse[..], &whole[..], "{region}: the scenery bodies are left out");
        let from_set = World::parse(Path::new(&root), region).unwrap();
        let sig = |w: &World| {
            (
                w.placements.len(),
                w.missing_solids,
                hash_of(&format!("{:?}", w.placements)),
                hash_of(&format!("{:?}", w.smackables)),
                hash_of(&format!("{:?}", w.link_placements)),
                (1..w.placements.len().min(2000))
                    .map(|i| w.original_key(i))
                    .fold(0u64, |a, k| a ^ hash_of(&format!("{k:?}"))),
            )
        };
        assert_eq!(sig(&from_set), sig(files), "{region}");
        eprintln!("{region}: {} placements identical", files.placements.len());
    }
    ob_core::game_fs::unmount();
}
