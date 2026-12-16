use std::path::{Path, PathBuf};

// Moved to the bottom layer (ob-core's `platform::fs`) so the map data crate writes its files the same way.
use ob_core::platform::fs::write_atomic;

/// Where a profile's backups go: `<data home>/NFS Underground 2
/// Backups/<NAME>/`, beside the profiles' folder and not in it — the
/// original lists every entry of its profile folder as a profile
/// (FindFirstFileA "\*", 0x6FC01E), so nothing of the clone's goes
/// there.
pub fn backup_root() -> PathBuf {
    ob_core::platform::dirs::data_home().join(format!("{} Backups", ob_core::platform::dirs::PROFILES_FOLDER))
}

/// Copy the profile file `path` (if there is one) into `dir` as
/// `<file name>.<YYYYMMDD-HHMMSS>[-n]` and keep the newest `keep` there.
/// Returns the copy's path. The copy is the file's bytes unchanged, so
/// it loads in the original once renamed back to `<NAME>`.
pub fn backup(path: &Path, dir: &Path, keep: usize) -> std::io::Result<Option<PathBuf>> {
    backup_with(path, dir, keep, None)
}

/// The folder in a profile's backups folder that holds the copies of its mod pack record (the save sidecar).
pub const SIDECARS: &str = "mods";

/// Where the copy of the profile's mod pack record taken with the backup `backup` is: `<dir>/mods/<backup's
/// name>` (a folder of the backups folder, so the backups' list and pruning, which take files only, never see it).
pub fn sidecar_of(backup: &Path) -> PathBuf {
    let name = backup.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    backup.parent().map_or_else(|| PathBuf::from(SIDECARS), |d| d.join(SIDECARS)).join(name)
}

/// [`backup`], with the profile's mod pack record `sidecar` (when there is one) copied as it is beside the copy
/// ([`sidecar_of`]); the record goes when its backup is pruned.
pub fn backup_with(path: &Path, dir: &Path, keep: usize, sidecar: Option<&Path>) -> std::io::Result<Option<PathBuf>> {
    if keep == 0 || !path.is_file() {
        return Ok(None);
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("profile").to_string();
    std::fs::create_dir_all(dir)?;
    let stamp = timestamp(std::time::SystemTime::now());
    // A second backup within the same second gets the next number.
    let same: Vec<u32> =
        list(dir, &name).iter().filter_map(|p| key(p, &name)).filter(|k| k.0 == stamp).map(|k| k.1 + 1).collect();
    let to = match same.iter().max() {
        None => dir.join(format!("{name}.{stamp}")),
        Some(&n) => dir.join(format!("{name}.{stamp}-{n}")),
    };
    let bytes = std::fs::read(path)?;
    write_atomic(&to, &bytes, false)?;
    if let Some(side) = sidecar.filter(|s| s.is_file()) {
        let into = sidecar_of(&to);
        if let Some(d) = into.parent() {
            std::fs::create_dir_all(d)?;
        }
        write_atomic(&into, &std::fs::read(side)?, false)?;
    }
    prune(dir, &name, keep)?;
    Ok(Some(to))
}

/// The backups of `name` in `dir`, oldest first (the stamps sort by
/// time).
pub fn list(dir: &Path, name: &str) -> Vec<PathBuf> {
    let prefix = format!("{name}.");
    let mut v: Vec<PathBuf> = ob_core::dir_order::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with(&prefix) && !n.ends_with(".tmp"))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|p| key(p, name).unwrap_or_default());
    v
}

/// A backup's (stamp, number): "<stamp>" is 0, "<stamp>-n" n, so they
/// sort by time ("-10" after "-9").
fn key(path: &Path, name: &str) -> Option<(String, u32)> {
    let n = path.file_name()?.to_str()?;
    let tail = n.strip_prefix(name)?.strip_prefix('.')?;
    Some(match tail.split_once('-').and_then(|(d, rest)| rest.split_once('-').map(|(t, k)| (d, t, k))) {
        Some((d, t, k)) => (format!("{d}-{t}"), k.parse().unwrap_or(0)),
        None => (tail.to_string(), 0),
    })
}

fn prune(dir: &Path, name: &str, keep: usize) -> std::io::Result<()> {
    let all = list(dir, name);
    for old in &all[..all.len().saturating_sub(keep)] {
        std::fs::remove_file(old)?;
        match std::fs::remove_file(sidecar_of(old)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// `YYYYMMDD-HHMMSS` in UTC (with the log file, `log_file::timestamp`).
use ob_core::log_file::timestamp;
