//! Overbright's render layer (ARCHITECTURE.md "Layers"): the GPU renderer with its native and enhanced passes and
//! WGSL shaders, the rear-view mirror, the GPU timing scopes and the monitor facts. On ob-core, ob-formats,
//! ob-settings, ob-assets and ob-sim.

/// This crate's build id (build_support/build_id.rs): the caches its code makes are named and checked by it.
pub const BUILD_ID: ob_core::cache::BuildId = ob_core::cache::BuildId::from_hex(env!("OB_BUILD_ID"));

// The test kit (crates/ob-testkit, docs/developing/testing.md) for this crate's unit tests, bound to this crate.
#[cfg(test)]
mod testkit {
    ob_testkit::bind!();
}

/// The asset cache (`ob_core::cache`) and `--verify-cache`.
pub mod cache {
    pub use ob_core::cache::*;
    pub mod verify;
    pub use self::verify::*;
}

pub mod prof {
    pub use ob_core::prof::*;
    pub mod gpu;
}

pub mod platform {
    pub use ob_core::platform::*;
    pub mod icon;
    pub mod monitor;
}

pub(crate) mod qol {
    #[cfg(test)]
    use ob_settings::qol::Enhancements;

    /// Test isolation for this crate's unit tests (the settings store is process-wide and libtest runs the tests
    /// side by side): one test that puts values in force or asserts the defaults at a time, the native defaults
    /// and the renderer's photo mode back when it ends (also on a panic).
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
            crate::render::blur_dof::set_photo_mode(false);
        }
    }
}

pub mod rear_view;
pub mod render;
