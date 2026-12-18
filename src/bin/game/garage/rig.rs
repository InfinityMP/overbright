use crate::*;

/// A front-end scene's light setup (render info +0x904): the FrontB
/// record of that name (0x48A2D0), else the default 0x7F3E10. Platform
/// scenes (0x4A7180) pass SHOWROOM (0x4AF464) or CRIB01 (0x4AFAD0); the
/// garage behind the other menus picks its own (`Game::frontend_scene`).
pub(crate) fn frontend_rig(caches: &Caches, root: &std::path::Path, scene: &str) -> [ob_render::render::lighting::RigLight; 3] {
    frontend_rig_hash(caches, root, ob_formats::formats::hash::bin_hash(scene))
}

pub(crate) fn frontend_rig_hash(
    caches: &Caches,
    root: &std::path::Path,
    hash: u32,
) -> [ob_render::render::lighting::RigLight; 3] {
    let setups = caches.rig_setups.get_or_init(|| {
        ob_asset_format::packed::read(root, "FRONTEND/FrontB.lzc")
            .ok()
            .map(|data| ob_render::render::lighting::parse_light_setups(&data))
            .unwrap_or_default()
    });
    setups.get(&hash).copied().unwrap_or(*ob_render::render::lighting::DEFAULT_RIG)
}
