use crate::*;

/// What only the drawing reads of a drive: the particle effects, the flare
/// pools, and the fog, tint and motion-blur view state. It is owned beside
/// the [`Drive`] (`SimSession::view`, `Some` exactly when the drive is) and
/// the simulation step never touches it.
pub(crate) struct DriveView {
    pub(crate) fog: FogState,
    /// The screen tint maps, smoothed at the camera (0x5D7800).
    pub(crate) tint: ScreenTintState,
    /// The horizon fog's visibility, smoothed at the camera (0x5DB910).
    pub(crate) horizon_fog: ob_assets::horizon_fog::HorizonFog,
    /// Motion blur's level (0x870900) and the camera's velocity (+0x1E0).
    pub(crate) motion: ob_assets::motion_blur::MotionBlur,
    /// The street lamps' probed mirror heights for the road reflection's
    /// flares (each flare record's +0x1C).
    pub(crate) flare_mirrors: ob_assets::glow::MirrorHeights,
    /// The flare pools (0x82CC30) as view 1's scenery cull filled them
    /// this frame, and the world clock they were last emptied at.
    pub(crate) flare_pools: ob_assets::glow::Pools,
    pub(crate) flare_pools_clock: f32,
    /// The native visuals' tick output (S_n) and the tint's and
    /// the flare blink's tick state (`render::visuals`).
    pub(crate) vis: crate::render::visuals::DriveVisuals,
    /// `fill_flare_pools`' list of the frame's light placements (kept for
    /// its allocation).
    pub(crate) flare_lights: Vec<usize>,
    /// The particle effects.
    pub(crate) effects: Effects,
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
        }
    }
}
