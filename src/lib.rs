//! The game package of Need for Speed: Underground 2 (2004) reimplemented, running on the original game's data
//! files: the game, the launcher and the tools (src/bin/), over the layer crates (ARCHITECTURE.md "Layers").
//! The library holds what belongs to this package alone (its build id; the game itself is crates/ob-game); the parts
//! of the game are named at the crate they live in (`ob_formats::formats`, `ob_assets::world`,
//! `ob_render::render`, `ob_menus::frontend`, …).

// The test kit (crates/ob-testkit, docs/developing/testing.md), bound to this crate by
// the file the integration tests and the game's tests (crates/ob-game) use too.
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
pub(crate) mod testkit;

// The build id's own test (build_support/build_id.rs).
#[cfg(test)]
#[path = "../build_support/build_id.rs"]
mod build_id;

#[cfg(test)]
mod testkit_tests {
    /// Every lock line parses into a 64-digit hash and a size.
    #[test]
    fn the_fixture_lock_parses() {
        for key in ["burnout-records@1", "handling-peugot@1"] {
            let (sha, size) = super::testkit::pinned(key).unwrap_or_else(|| panic!("{key}"));
            assert!(sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()) && size > 0, "{key}");
        }
        assert!(super::testkit::pinned("burnout-records@2").is_none());
        assert!(super::testkit::fixture_cache().ends_with("overbright-test-fixtures"));
    }
}

/// The library's build id (build_support/build_id.rs): the asset caches its
/// code makes are named and checked by it.
pub const BUILD_ID: ob_core::cache::BuildId = ob_core::cache::BuildId::from_hex(env!("OB_BUILD_ID"));
