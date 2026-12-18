//! The files of a mod folder an export carries as they are (their own formats, checked to read): engine table
//! overrides, UI art (texture images and fonts) and the fonts of a language. Each is a file the game reads from a
//! mounted pack's folder, so each path here is also on the unpack list ([`super::UNPACKED_DIRS`]).

use std::path::Path;

use ob_asset_format::engine_tables as et;

/// The most a carried folder is walked down (a pack's texture folders hold their images one or two levels down).
const DEPTH: usize = 3;

/// The folders of UI texture images the game reads from a pack, as the pack keeps them. `global/textures/images`
/// holds the UI's `ui/` and a converted texture pack's `world`, `car` and `any` too.
const IMAGE_DIRS: &[&str] = &["frontend/textures/images", "global/textures/images"];

fn is_image(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".png") || n.ends_with(".dds")
}

/// Whether the file `name` at `path` is a font the game reads: a font chunk that reads, or an open file (its changes
/// are checked against the game's font when it is applied).
fn is_font(name: &str, path: &Path) -> bool {
    let n = name.to_ascii_lowercase();
    (n.ends_with(".bin") && super::ui_art::read_font(path, None).is_ok()) || (n.ends_with(".toml") && is_toml(path))
}

/// Whether the file at `path` is TOML.
fn is_toml(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|t| ob_asset_format::text::parse_toml(&t).is_ok())
}

/// The files of `dir/rel` (recursively, sorted) that `keep` accepts, as logical paths with their bytes. A file that is
/// not a valid logical path, is a link or is too large to share is left out.
fn walk(dir: &Path, rel: &str, depth: usize, keep: &dyn Fn(&str, &Path) -> bool, out: &mut Vec<(String, Vec<u8>)>) {
    let Ok(rd) = ob_core::dir_order::read_dir(dir.join(rel)) else { return };
    let mut names: Vec<_> = rd.flatten().collect();
    names.sort_by_key(|e| e.file_name());
    for e in names {
        let Some(n) = e.file_name().to_str().map(str::to_string) else { continue };
        let path = format!("{rel}/{n}");
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() && depth > 0 {
            walk(dir, &path, depth - 1, keep, out);
        } else if t.is_file()
            && ob_asset_format::names::logical_path(&path, false).is_ok()
            && keep(&n, &e.path())
            && e.metadata().is_ok_and(|m| m.len() <= ob_map::tools::map::share::MAX_BYTES)
            && let Ok(b) = std::fs::read(e.path())
        {
            out.push((path, b));
        }
    }
}

/// The engine table overrides of the mod (`tables/<name>.toml`) that read.
pub(super) fn table_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut all = Vec::new();
    walk(dir, et::DIR, 0, &|n, _| n.ends_with(".toml"), &mut all);
    all.retain(|(path, bytes)| {
        let stem = path.rsplit('/').next().and_then(|n| n.strip_suffix(".toml")).unwrap_or_default();
        et::parse(stem, bytes).is_ok()
    });
    all
}

/// The UI art of the mod: texture images (`frontend/textures/images/`, `global/textures/images/`), the fonts every
/// language shares (`frontend/ui/fonts/*.bin` and `*.toml`, kept when they read) and the changed menu packages
/// (`frontend/ui/packages/*.toml`).
pub(super) fn ui_art_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for d in IMAGE_DIRS {
        walk(dir, d, DEPTH, &|n, _| is_image(n), &mut out);
    }
    walk(dir, super::ui_art::FONT_DIR, 0, &is_font, &mut out);
    walk(dir, super::ui_art::PACKAGE_DIR, 0, &|n, p| n.to_ascii_lowercase().ends_with(".toml") && is_toml(p), &mut out);
    out
}

/// The fonts of each language the mod holds (`text/<language>/fonts/*.bin` and `*.toml`, kept when they read), for the language
/// folders whose key is a pack folder's.
pub(super) fn language_font_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let Ok(rd) = ob_core::dir_order::read_dir(dir.join("text")) else { return Vec::new() };
    let mut keys: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|k| ob_asset_format::strings::valid_language_key(k))
        .collect();
    keys.sort();
    let mut out = Vec::new();
    for k in keys {
        walk(dir, &format!("text/{k}/fonts"), 0, &is_font, &mut out);
    }
    out
}

/// The animation files of the mod (`world/<REGION>/anim/`, `cars/<CAR>/anim/`, `scenes/<NAME>/` and `global/anim/`,
/// see [`super::anims`]) with the key arrays beside them, and its credits and save texts
/// (`text/<language>/credits/`, `memcard.toml`). A text file that does not read is left out.
pub(super) fn anim_and_text_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let ends = [".banks.toml", ".pivots.toml", ".scene-table.toml"];
    let anim = |n: &str, p: &Path| n.ends_with(".bin") || ends.iter().any(|e| n.ends_with(e)) && is_toml(p);
    let units = |kind: &str| -> Vec<String> {
        let Ok(rd) = ob_core::dir_order::read_dir(dir.join(kind)) else { return Vec::new() };
        let mut v: Vec<String> = rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
        v.sort();
        v
    };
    walk(dir, "global/anim", 0, &anim, &mut out);
    for kind in ["world", "cars", "scenes"] {
        for u in units(kind) {
            walk(dir, &format!("{kind}/{u}/anim"), 0, &anim, &mut out);
            if kind == "scenes" {
                let scene = |n: &str, p: &Path| matches!(n, "scene.toml" | "events.toml") && is_toml(p);
                walk(dir, &format!("{kind}/{u}"), 0, &scene, &mut out);
            }
        }
    }
    for (file, lines) in super::text_files::check_mod(dir) {
        if lines.is_ok()
            && let Ok(b) = std::fs::read(dir.join(&file))
        {
            out.push((file, b));
        }
    }
    out
}

/// The world files of the mod's regions (`world/<REGION>/horizon.toml`, ..., kept when they read), see
/// [`super::world_files`].
pub(super) fn world_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    use super::world_files::{FILES, refused};
    let mut out = Vec::new();
    walk(dir, "world", 1, &|n, _| FILES.contains(&n), &mut out);
    out.retain(|(path, b)| path.matches('/').count() == 2 && refused(path, b).is_none());
    out
}

/// The replacement movies of the mod (`movies/<name>.vp6`, `.ivf`, `.webm`, `.mkv`, kept when they read as a movie that
/// plays, and the sound file beside an IVF), see [`super::movies`].
pub(super) fn movie_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    walk(
        dir,
        super::movies::DIR,
        0,
        &|n, p| {
            let lower = n.to_ascii_lowercase();
            let ext = lower.rsplit_once('.').map_or("", |x| x.1);
            if ext == "vp6" {
                std::fs::read(p).ok().and_then(|b| ob_formats::formats::movie::Movie::parse(b).ok()).is_some_and(|m| !m.frames.is_empty())
            } else if super::movies::is_av1_name(p) {
                super::movies::open_file(p).is_ok()
            } else if crate::media::audio::EXTENSIONS.contains(&ext) {
                // A soundtrack: beside an IVF of the same name, and a sound that plays.
                let stem = &n[..n.len() - ext.len() - 1];
                p.parent().and_then(|d| ob_core::dir_order::find_ci(d, &format!("{stem}.ivf"), ob_core::dir_order::Kind::File)).is_some()
                    && crate::media::audio::probe(p, &crate::media::Limits::SOUND).is_ok()
            } else {
                false
            }
        },
        &mut out,
    );
    out
}

/// The sounds of the mod in open formats (`audio/sounds/<folder>/<bank>/<n>.<ext>`, `audio/speech/<bank>/<entry>_<n>.<ext>`)
/// that play, see [`super::sounds`].
pub(super) fn sound_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for it in super::sounds::list_dir(dir, "") {
        let Ok(rel) = it.path.strip_prefix(dir) else { continue };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if ob_asset_format::names::logical_path(&rel, false).is_ok()
            && crate::media::audio::probe(&it.path, &super::sounds::LIMITS).is_ok()
            && it.path.metadata().is_ok_and(|m| m.len() <= ob_map::tools::map::share::MAX_BYTES)
            && let Ok(b) = std::fs::read(&it.path)
        {
            out.push((rel, b));
        }
    }
    out
}
