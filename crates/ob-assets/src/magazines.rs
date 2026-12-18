//! The magazine setups as the game reads them (docs/modding/asset-format/career.md §3.4): `MAGAZINES_FRONTEND.BIN`
//! and `MAGAZINES_SHOWCASE.BIN` (from the base set's open files when it holds them: the layer rebuilds the files from
//! them), with the packs' record overlays of the magazine kinds applied to each used slot.

use ob_asset_format::magazines as kinds;
use ob_formats::formats::magazine_data::{Magazines, Showcase};
use std::path::Path;

/// The chunk body of `file` with the overlays applied to the used slots of each of `list`'s kinds.
fn body(root: &Path, file: &str, id: u32, list: &[&str]) -> Option<Vec<u8>> {
    let bytes = ob_core::game_fs::read(root, file).ok()?;
    if bytes.len() < 8 || u32::from_le_bytes(bytes[0..4].try_into().ok()?) != id {
        return None;
    }
    let len = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
    let mut body = bytes.get(8..8 + len)?.to_vec();
    for kind in list {
        if !crate::car::has_overlays(kind) {
            continue;
        }
        let (_, at, _) = kinds::place(kind)?;
        let size = kinds::record_size(kind);
        let count_at = match *kind {
            kinds::MAGAZINE_CAMERA | kinds::SHOWCASE_CAMERA => 0,
            kinds::MAGAZINE_ENVMAP | kinds::SHOWCASE_LIGHT => 4,
            _ => 8,
        };
        let n = u32::from_le_bytes(body.get(count_at..count_at + 4)?.try_into().ok()?) as usize;
        for i in 0..n {
            let slot = body.get_mut(at + i * size..at + (i + 1) * size)?;
            crate::car::apply_overlays_of(kind, slot);
        }
    }
    Some(body)
}

/// The photo shoot's cameras, setups and environment maps.
pub fn load(root: &Path) -> Option<Magazines> {
    kinds::engine_front(&body(
        root,
        "FRONTEND/MAGAZINES_FRONTEND.BIN",
        kinds::FRONT_CHUNK,
        &[kinds::MAGAZINE_CAMERA, kinds::MAGAZINE_ENVMAP, kinds::MAGAZINE_SETUP],
    )?)
}

/// The showcase's cameras and setups.
pub fn load_showcase(root: &Path) -> Option<Showcase> {
    kinds::engine_show(&body(
        root,
        "FRONTEND/MAGAZINES_SHOWCASE.BIN",
        kinds::SHOW_CHUNK,
        &[kinds::SHOWCASE_CAMERA, kinds::SHOWCASE_LIGHT, kinds::SHOWCASE_SETUP],
    )?)
}
