//! `shell::window`'s unit tests (were `crates/ob-game/src/shell/window.rs`'s `mod configure_surface_tests`; docs/developing/game-crate-split.md, step 4).
/// The error wgpu-core 30 gives (ConfigureSurfaceError::GpuWaitTimeout,
/// as the default handler printed it at the crash) is retried; others
/// stay fatal.
#[test]
fn only_the_busy_error_is_retried() {
    assert!(ob_game::shell::window::surface_busy(
        "Validation Error\n\nCaused by:\n  In Surface::configure\n    Failed to wait for GPU to come idle before reconfiguring the Surface\n"
    ));
    assert!(!ob_game::shell::window::surface_busy(
        "Validation Error\n\nCaused by:\n  In Surface::configure\n    `SurfaceOutput` must be dropped before a new `Surface` is made"
    ));
}
