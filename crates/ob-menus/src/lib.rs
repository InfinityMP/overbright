//! Overbright's menus layer (ARCHITECTURE.md "Layers"): the front end built from the game's FEng packages (screens,
//! widgets, the HUD, the career, the options and their tables) and the performance overlay. On every layer below it
//! (ob-core, ob-formats, ob-map, ob-settings, ob-assets, ob-sim, ob-audio, ob-render).

/// The game's data (`ob_assets::game_assets`); the tests that name the menus are here.
pub(crate) mod game_assets {
    #[cfg(test)]
    use ob_assets::game_assets::*;
    #[cfg(test)]
    mod tests;
}
/// Quality-of-life options (the settings store, `ob_settings::qol`); the tests that need the menus are here.
pub(crate) mod qol {
    #[cfg(test)]
    use ob_settings::qol::*;
    #[cfg(test)]
    mod tests;
    #[cfg(test)]
    mod test_kit;
    #[cfg(test)]
    pub(crate) use test_kit::test_globals;
}
// The render layer's tests that name the menus' option table.
#[cfg(test)]
mod render_tests;

/// This crate's build id (build_support/build_id.rs): the caches its code makes are named and checked by it.
pub const BUILD_ID: ob_core::cache::BuildId = ob_core::cache::BuildId::from_hex(env!("OB_BUILD_ID"));

// The test kit (crates/ob-testkit, docs/developing/testing.md) for this crate's unit tests, bound to this crate.
#[cfg(test)]
mod testkit {
    ob_testkit::bind!();
}

pub mod frontend;
pub mod overlay;
/// The game and the launcher's contract (`game --probe`, `--prepare`, the `error.kind=` line); the library adds `theme`.
pub mod launch;
/// Diagnostics (`ob_core::diag`) and the support file the game and the launcher write.
pub mod diag {
    pub use ob_core::diag::*;
    /// The system clipboard (natively on Linux and the BSDs, Win32 / the system's own tools elsewhere).
    pub mod clipboard;
    pub mod support;
}
// The map and texture editor's glue (`tools`), the overlay drawn over the frame, and what the map editor and Studio read of the career data.
pub mod tools;
