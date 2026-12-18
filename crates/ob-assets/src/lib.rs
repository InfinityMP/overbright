//! Overbright's asset layer (ARCHITECTURE.md "Layers"): what the game reads from the player's files and the packs
//! and mods laid over them: the world and the cars (with the records a car installs: handling, performance,
//! tuning, part animation, the narrow phase's body points, nitrous, race tunes), the game's data and the front
//! end's parsers, the texture packs and mods, the map tools' world side, the particle and effect tables. On
//! ob-core, ob-formats, ob-map and ob-settings.

/// This crate's build id (build_support/build_id.rs): the asset caches its code makes are named and checked by it.
pub const BUILD_ID: ob_core::cache::BuildId = ob_core::cache::BuildId::from_hex(env!("OB_BUILD_ID"));

// The test kit (crates/ob-testkit, docs/developing/testing.md) for this crate's unit tests, bound to this crate.
#[cfg(test)]
mod testkit {
    ob_testkit::bind!();
}

pub mod qol {
    pub use ob_settings::qol::*;
    pub mod setup;

    /// Test isolation for this crate's unit tests (the settings store is process-wide and libtest runs the tests
    /// side by side; the library's own `qol::test_globals` also resets the renderer's photo mode): one test that
    /// puts values in force or asserts the defaults at a time, the native defaults back when it ends (also on a
    /// panic).
    #[cfg(test)]
    pub(crate) fn test_globals() -> TestGlobals {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        TestGlobals(LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    #[cfg(test)]
    pub(crate) struct TestGlobals(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

    #[cfg(test)]
    impl Drop for TestGlobals {
        fn drop(&mut self) {
            Enhancements::default().apply();
        }
    }
}
pub mod asset_layer;
/// The camera tracks of the original's bundles, from the open items of a mounted base set or the original's bytes.
pub mod cameras {
    /// The groups of chunk `id` in game file `file` below `root` ([`ob_asset_format::cameras::groups`]).
    pub fn groups(root: &std::path::Path, file: &str, id: u32) -> Vec<ob_formats::formats::camera_data::CameraGroup> {
        ob_asset_format::cameras::groups(root, file, id)
    }
}
pub mod magazines;
pub mod open_lists;
pub mod world;
pub mod car;
pub mod part_anim;
pub mod narrow;
pub mod nitrous;
pub mod performance;
pub mod race;
pub mod tuning;
pub mod handling;
pub mod character;
pub mod collision;
pub mod ground;
pub mod mod_packs;
pub mod movie;
pub mod particles;
pub mod game_assets;
pub mod model_fixes;
pub mod car_smooth;
pub mod neon_quality;
pub mod glow;
pub mod fog;
pub mod shadow;
pub mod horizon_fog;
pub mod motion_blur;
pub mod hd_ui_pack;
pub mod texture_mods;
pub mod tpf_import;
pub mod texwizard_import;
pub mod hud_mod;
pub mod engine_sounds;
pub mod engine_tables;
pub mod hud_layout;
pub mod words_table;
pub mod upscale;
pub mod upscale_pack;
pub mod obpack;
// What the launcher sees of Studio (the write locks and the recent mod); the library re-exports it at `launcher::studio_seen`.
pub mod studio_seen;
pub mod tools {
    pub mod map;
}
pub mod render {
    pub mod enh {
        pub mod geometry {
            pub mod shadow_refine;
        }
        pub mod assets {
            pub mod car_model;
            pub mod neon_quality;
            pub mod hd_ui;
            pub mod pack_select;
            pub mod texture_pack;
            pub mod surface;
        }
    }
    pub mod native {
        pub mod fx;
    }
}
pub mod surface_maps;
pub mod frontend {
    pub mod assets;
    pub mod feng {
        pub mod anim;
        pub mod font;
        pub mod model;
        pub mod parse;
        pub mod state;
        pub mod strings;
    }
    pub mod career {
        // The tracks and their routes are the map data's (crates/ob-map), at their old paths.
        pub use ob_map::frontend::career::*;
        pub mod districts;
        pub mod events;
        pub mod places;
        pub mod triggers;
    }
}
