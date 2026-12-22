#![deny(clippy::disallowed_methods)] // order audit (docs/developing/determinism.md)
//! Overbright's simulation layer (ARCHITECTURE.md "Layers"): what advances the world each tick: the driving
//! physics, the AI and traffic, contacts and smackable props, the weather, the opponents' grids, the camera and
//! shop scenes, the effect controller and the audio cues' data the simulation posts. On ob-core, ob-formats,
//! ob-map, ob-settings and ob-assets.

/// The world (`ob_assets::world`); the prop collision's tests that run the simulation are here.
pub(crate) mod world {
    #[cfg(test)]
    mod prop_collision {
        mod tests;
    }
}

/// This crate's build id (build_support/build_id.rs): the caches its code makes are named and checked by it.
pub const BUILD_ID: ob_core::cache::BuildId = ob_core::cache::BuildId::from_hex(env!("OB_BUILD_ID"));

// The test kit (crates/ob-testkit, docs/developing/testing.md) for this crate's unit tests, bound to this crate.
#[cfg(test)]
mod testkit {
    ob_testkit::bind!();
}

pub(crate) mod qol {
    #[cfg(test)]
    use ob_settings::qol::Enhancements;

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
pub mod ai;
pub mod ai_looks;
pub mod carfx_pops;
pub mod track_camera;
pub mod chase;
pub mod contact;
pub mod drift;
pub mod style;
pub mod drive;
pub mod event_camera;
pub mod difficulty;
pub mod dyno;
pub mod latency;
pub mod replay_cams;
pub mod racer_reset;
pub mod interpolate;
pub mod garage;
pub mod opponents;
pub mod outrun;
pub mod pad;
pub mod photo;
pub mod smackable;
pub mod standings;
pub mod hydraulics;
pub mod weather;
pub mod sky;
pub mod mark_spot;
pub mod rng_sites;
pub mod shop_scene;
pub mod skidmarks;
pub mod melo;
pub mod screen_flash;
pub mod screen_tint;
pub mod audio {
    pub mod car {
        pub mod pushes;
        pub mod scripted;
    }
    pub mod world {
        pub mod impacts;
    }
}
pub mod render {
    pub mod native {
        pub mod fx {
            pub use ob_assets::render::native::fx::*;
            pub mod effect_controller;
        }
    }
}
