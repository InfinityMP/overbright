//! #702: the world a folder's files make does not depend on the order the file system lists them in
//! (docs/developing/determinism.md). The game folder here is a private copy made of links, where `Tracks` holds
//! the track's real files and `tracks` (the same name in other case) holds decoys: every lookup that finds the
//! track goes through the case-blind listing, so a lookup that took the first name listed instead of the
//! rule's (the exact spelling, else the smallest name) would load a decoy under some order.
#![cfg(unix)]

use ob_core::dir_order::{Order, set_order};
use std::path::{Path, PathBuf};

/// The hash of everything a world saves (its cache sections, named), in the section order.
fn hash_of(w: &super::World) -> String {
    use xxhash_rust::xxh3::Xxh3;
    let mut h = Xxh3::new();
    let mut sections = w.to_sections();
    sections.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, bytes) in &sections {
        h.update(name.as_bytes());
        h.update(&(bytes.len() as u64).to_le_bytes());
        h.update(bytes);
    }
    format!("{:032x} ({} sections)", h.digest128(), sections.len())
}

/// A game folder of links to `real`, its case spelt differently, with decoys beside the real folders.
fn private_copy(real: &Path, tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("ob-world-order-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for dir in ["TRACKS", "GLOBAL"] {
        let src = ob_core::game_fs::find(real, dir).expect("the game folder has it");
        let (good, decoy) =
            (root.join(dir[..1].to_string() + &dir[1..].to_ascii_lowercase()), root.join(dir.to_ascii_lowercase()));
        std::fs::create_dir_all(&good).unwrap();
        std::fs::create_dir_all(&decoy).unwrap();
        for e in std::fs::read_dir(src).unwrap().flatten() {
            let name = e.file_name();
            std::os::unix::fs::symlink(e.path(), good.join(&name)).unwrap();
            // The decoy: the same name in the other case, and not the same bytes.
            let other = name.to_string_lossy().to_ascii_lowercase();
            std::fs::write(decoy.join(other), b"decoy").unwrap();
        }
    }
    root
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_world_does_not_depend_on_the_listing_order() {
    static ORDER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = ORDER.lock().unwrap_or_else(|e| e.into_inner());
    let root = private_copy(&crate::testkit::game_root(), "l4ra");
    let mut hashes = Vec::new();
    for order in [Order::Native, Order::Reverse, Order::Shuffle(1), Order::Shuffle(2), Order::Shuffle(3)] {
        set_order(order);
        let w = super::World::parse(&root, "L4RA");
        set_order(Order::Native);
        hashes.push((order, hash_of(&w.expect("the world loads"))));
    }
    let _ = std::fs::remove_dir_all(&root);
    for h in &hashes {
        assert_eq!(h.1, hashes[0].1, "the world under {:?} is not the one under {:?}", h.0, hashes[0].0);
    }
}
