//! The car builds a mod carries into its pack file (docs/modding/car-builds.md): `builds/<id>.toml` of every build
//! that reads, with the mod itself named by its pack id.

use std::path::Path;

/// Where a mod keeps its car builds, and in a pack.
pub(super) const BUILDS_DIR: &str = "builds";
/// The `format` word of a car build file.
const BUILD_FORMAT: &str = "overbright-car-build";

/// The mod folder's car builds that read (`builds/<id>.toml`, docs/modding/car-builds.md), by logical path. A build
/// that names the mod itself as the pack that adds its car (`pack = "this mod"`) names the pack `id` in the pack file,
/// so the other computer finds the car. A file that is not a build, or does not read, is left out (Studio's checks
/// name it).
pub(super) fn build_files(dir: &Path, id: &str) -> Vec<(String, Vec<u8>)> {
    let Ok(rd) = ob_core::dir_order::read_dir(dir.join(BUILDS_DIR)) else { return Vec::new() };
    let mut names: Vec<_> = rd.flatten().collect();
    names.sort_by_key(|e| e.file_name());
    let mut out = Vec::new();
    for e in names {
        let Some(n) = e.file_name().to_str().map(str::to_string) else { continue };
        let path = format!("{BUILDS_DIR}/{n}");
        if !n.ends_with(".toml") || ob_asset_format::names::logical_path(&path, false).is_err() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
        let Ok(t) = text.parse::<toml::Table>() else { continue };
        if t.get("format").and_then(toml::Value::as_str) != Some(BUILD_FORMAT) {
            continue;
        }
        let text = if t.get("pack").and_then(toml::Value::as_str) == Some("this mod") {
            text.replacen("pack = \"this mod\"", &format!("pack = {}", super::pack_export::q(id)), 1)
        } else {
            text
        };
        out.push((path, text.into_bytes()));
    }
    out
}
