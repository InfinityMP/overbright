use crate::*;

/// What only the drawing reads of a drive: the particle effects, the flare
/// pools, and the fog, tint and motion-blur view state. It is owned beside
/// the [`Drive`] (`SimSession::view`, `Some` exactly when the drive is) and
/// the simulation step never touches it.
pub struct DriveView {
    pub fog: FogState,
    /// The screen tint maps, smoothed at the camera (0x5D7800).
    pub tint: ScreenTintState,
    /// The horizon fog's visibility, smoothed at the camera (0x5DB910).
    pub horizon_fog: ob_assets::horizon_fog::HorizonFog,
    /// Motion blur's level (0x870900) and the camera's velocity (+0x1E0).
    pub motion: ob_assets::motion_blur::MotionBlur,
    /// The street lamps' probed mirror heights for the road reflection's
    /// flares (each flare record's +0x1C).
    pub(crate) flare_mirrors: ob_assets::glow::MirrorHeights,
    /// The flare pools (0x82CC30) as view 1's scenery cull filled them
    /// this frame, and the world clock they were last emptied at.
    pub(crate) flare_pools: ob_assets::glow::Pools,
    pub flare_pools_clock: f32,
    /// The native visuals' tick output (S_n) and the tint's and
    /// the flare blink's tick state (`render::visuals`).
    pub vis: crate::render::visuals::DriveVisuals,
    /// `fill_flare_pools`' list of the frame's light placements (kept for
    /// its allocation).
    pub(crate) flare_lights: Vec<usize>,
    /// The particle effects.
    pub effects: Effects,
    /// The tyre skid marks (`ob_sim::skidmarks`), laid on the world's
    /// update; the world's own, made with it (0x5FF62A) and gone with it.
    pub skids: ob_sim::skidmarks::Skids,
    /// The main view's aspect the last frame drew with (the skid marks'
    /// list touches on the update test against the main view's frustum).
    pub skid_aspect: f32,
}

impl Default for DriveView {
    fn default() -> Self {
        DriveView {
            fog: FogState::default(),
            tint: ScreenTintState::default(),
            horizon_fog: Default::default(),
            motion: Default::default(),
            flare_mirrors: Default::default(),
            flare_pools: Default::default(),
            flare_pools_clock: 0.0,
            vis: Default::default(),
            flare_lights: Vec::new(),
            effects: Effects::default(),
            skids: Default::default(),
            skid_aspect: 4.0 / 3.0,
        }
    }
}
