//! `--verify-cache`.

use std::path::Path;

use super::*;

/// The build id the track and per-file caches are written under (`ob_assets` loads and writes them).
const CACHE_BUILD: BuildId = ob_assets::BUILD_ID;

/// The tracks that have a cache file in `dir` under `build` (sorted; the texture-pack files beside them are not tracks).
fn cached_tracks(dir: &Path, build: BuildId) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name();
                    let (kind, of) = split_name(n.to_str()?)?;
                    let track = kind.strip_prefix("track-").filter(|t| !t.ends_with("-pack"))?;
                    (of == build.0).then(|| track.to_string())
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// `--verify-cache`: every track cache in the cache folder (or the tracks
/// named) against a fresh parse of the game's files. Per track a line; Err
/// when one differs. The caches are those `ob_assets` writes, so the id they
/// are looked up under is `ob_assets::BUILD_ID`, not the calling program's own.
pub fn verify(root: &Path, names: &[String]) -> anyhow::Result<Vec<String>> {
    let build = CACHE_BUILD;
    let names: Vec<String> = if names.is_empty() {
        let dir = dir().ok_or_else(|| anyhow::anyhow!("the cache is off (NFSU2_NO_CACHE)"))?;
        cached_tracks(&dir, build)
    } else {
        names.to_vec()
    };
    let mut out = Vec::new();
    let mut bad = 0;
    for name in names {
        let sources = ob_assets::world::World::sources(&name);
        let srcs: Vec<&str> = sources.iter().map(String::as_str).collect();
        let Some(file) = CacheFile::open(build, root, &TrackCache::kind(&name), &srcs) else {
            out.push(format!("{name}: no valid cache"));
            continue;
        };
        let cached = ob_assets::world::World::from_sections(&file)
            .ok_or_else(|| anyhow::anyhow!("{name}: the cache does not decode"))?;
        let fresh = ob_assets::world::World::parse(root, &name)?;
        let (a, b) = (fresh.to_sections(), cached.to_sections());
        let world_ok = a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.0 == y.0 && x.1 == y.1);
        let gpu = crate::render::prepared::verify(&file, &fresh);
        let bytes: usize = a.iter().map(|s| s.1.len()).sum();
        let gpu_text = match gpu {
            None => "no renderer data".to_string(),
            Some(true) => "renderer data equal".to_string(),
            Some(false) => "renderer data DIFFERS".to_string(),
        };
        if !world_ok || gpu == Some(false) {
            bad += 1;
        }
        out.push(format!(
            "{name}: world {} ({bytes} bytes compared), {gpu_text}",
            if world_ok { "equal" } else { "DIFFERS" }
        ));
    }
    // The per-file caches: each against its parser's result now.
    if let Some(dir) = dir() {
        let mut files: Vec<String> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| {
                        e.file_name()
                            .to_str()
                            .filter(|n| n.starts_with("file-") && split_name(n).is_some_and(|(_, b)| b == build.0))
                            .map(String::from)
                    })
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        let (mut equal, mut stale) = (0, 0);
        for f in files {
            let Some(header) = std::fs::read(dir.join(&f)).ok().and_then(|b| CacheFile::header(&b)) else {
                stale += 1;
                continue;
            };
            let Some(source) = header.sources.first() else { continue };
            let what = header.kind.strip_prefix("file-").and_then(|k| {
                ["solid-index", "solids", "textures"].into_iter().find(|w| k.starts_with(&format!("{w}-")))
            });
            let Some(what) = what else { continue };
            let Some(file) = CacheFile::open(build, Path::new(""), &header.kind, &[&source.rel]) else {
                stale += 1;
                continue;
            };
            match ob_assets::car::reparse_for_cache(what, Path::new(&source.rel)) {
                Some(Ok(fresh)) if file.bytes("data").is_some_and(|d| d[..] == fresh[..]) => equal += 1,
                _ => {
                    bad += 1;
                    out.push(format!("{}: {what} DIFFERS", source.rel));
                }
            }
        }
        out.push(format!("per-file caches: {equal} equal to a fresh parse, {stale} stale or unreadable (not used)"));
    }
    anyhow::ensure!(bad == 0, "{}\n{bad} cache(s) differ from a fresh parse", out.join("\n"));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's own build id differs from `ob_assets`' (it covers more sources): the caches `ob_assets` writes
    /// must be found under the id they were written with.
    #[test]
    fn finds_the_tracks_ob_assets_wrote() {
        let dir = std::env::temp_dir().join(format!("ob-verify-cache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let name = |kind: &str, b: BuildId| dir.join(format!("{kind}.{:016x}.nfc", b.0));
        let other = BuildId(ob_assets::BUILD_ID.0 ^ 1);
        for f in [
            name("track-L4RA", ob_assets::BUILD_ID),
            name("track-L4RA-pack", ob_assets::BUILD_ID),
            name("track-OLD", other),
        ] {
            std::fs::write(f, b"x").unwrap();
        }
        assert_eq!(cached_tracks(&dir, CACHE_BUILD), vec!["L4RA".to_string()]);
        std::fs::remove_dir_all(&dir).ok();
    }
}
