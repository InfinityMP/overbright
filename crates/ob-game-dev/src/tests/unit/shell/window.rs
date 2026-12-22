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

/// The window's end waits for its last frame: a frame still being encoded on
/// a render thread (holding, in a window, the swap chain's image) is through
/// before the window's parts are dropped.
#[test]
fn the_window_ends_after_its_last_frame() {
    use ob_render::render::{Finishing, FrameEnd, Gpu};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let gpu = pollster::block_on(Gpu::new(None, Gpu::new_instance())).unwrap();
    let format = wgpu::TextureFormat::Bgra8Unorm;
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width: 64,
        height: 64,
        present_mode: wgpu::PresentMode::AutoVsync,
        desired_maximum_frame_latency: 2,
        alpha_mode: wgpu::CompositeAlphaMode::Auto,
        view_formats: vec![],
        color_space: Default::default(),
    };
    let depth = ob_render::render::create_depth(&gpu, 64, 64);
    let ui = ob_render::render::ui::UiRenderer::new(&gpu, format);
    let mut w = ob_game::shell::window::WindowState::new(None, None, None, config, gpu, depth, ui);
    let encoded = Arc::new(AtomicBool::new(false));
    let (flag, device) = (encoded.clone(), w.gpu.device.clone());
    let slow = Finishing::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        flag.store(true, Ordering::SeqCst);
        device.create_command_encoder(&Default::default()).finish()
    });
    w.frame_end = Some(FrameEnd::start_ui(w.gpu.queue.clone(), None, None, Some(slow), Vec::new(), None));
    drop(w);
    assert!(encoded.load(Ordering::SeqCst), "the window was dropped with its last frame still under way");
}
