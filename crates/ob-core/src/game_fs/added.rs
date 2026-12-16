//! Added car units (docs/modding/add-on-cars.md): the files of a car type that a mod pack adds, read where the
//! original reads a car's files, `CARS/<NAME>/…`, in the original's encoding.
//!
//! The car load finds every per-car file by name (`CARS/<NAME>/GEOMETRY.BIN`, `TEXTURES.BIN`, `VINYLS.BIN`,
//! `PARTS_ANIMATIONS.BIN`), so a unit answered here is parsed by the same readers as an original one. This layer
//! answers only for the names it was given, and never for a base path: a name the game folder (or the mounted base
//! set) already has under `CARS/`, or that names a base car type, is refused at [`mount_added`]. Nothing of an
//! original car or file is ever served from a pack.
//!
//! Nothing mounted (the default, and every run without an add-on car): every read is the one it replaces.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use super::layer::{Lookup, Mapped, Presence};

/// The longest car type name the original's record holds (0x20 bytes with its terminator).
pub const NAME_MAX: usize = 31;

/// The files a unit must have for the car load to open it: the geometry, and the texture pack (zero length allowed,
/// as the original's traffic cars have it).
pub const REQUIRED: [&str; 2] = ["GEOMETRY.BIN", "TEXTURES.BIN"];

/// One added car unit: its folder in a pack, the pack's id, and the car type name it is read under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddedUnit {
    /// The car type name, upper case (`CARS/<name>/`).
    pub name: String,
    /// The pack that adds it (log lines).
    pub pack: String,
    /// The folder holding its files.
    pub dir: PathBuf,
}

struct Unit {
    pack: String,
    /// Upper-case file name → the file.
    files: BTreeMap<String, PathBuf>,
    maps: Mutex<HashMap<String, Mapped>>,
    digests: Mutex<HashMap<String, [u8; 32]>>,
}

struct Added {
    /// The game folder as given and, when it differs, as resolved.
    roots: Vec<PathBuf>,
    units: BTreeMap<String, Unit>,
}

static ADDED: RwLock<Option<Added>> = RwLock::new(None);
static READS: AtomicU64 = AtomicU64::new(0);

/// Why a unit is not mounted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub name: String,
    pub pack: String,
    pub why: String,
}

/// Whether `name` can name an added car: 1 to [`NAME_MAX`] of `A–Z`, `0–9`, `_` (the record's name field, and the
/// folder name in the original's own spelling).
pub fn valid_name(name: &str) -> bool {
    (1..=NAME_MAX).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// The files directly in `dir`, by upper-case name (sub-folders are not part of a unit).
fn files_of(dir: &Path) -> std::io::Result<BTreeMap<String, PathBuf>> {
    let mut out = BTreeMap::new();
    for e in crate::dir_order::read_dir(dir)?.flatten() {
        if e.file_type().is_ok_and(|t| t.is_file())
            && let Some(n) = e.file_name().to_str()
        {
            // Two spellings of one name: the first in name order.
            out.entry(n.to_ascii_uppercase()).or_insert_with(|| e.path());
        }
    }
    Ok(out)
}

/// Mounts `units` (the strongest pack's first: a name already taken by an earlier unit is refused) over the game
/// folder `root`. `base_names` are the base set's car type names (a unit may not take one). Returns the units left
/// out and why; an empty `units` takes every added unit down. What an earlier call mounted is replaced.
pub fn mount_added(root: &Path, units: Vec<AddedUnit>, base_names: &[String]) -> Vec<Refusal> {
    unmount_added();
    let mut refused = Vec::new();
    let mut kept: BTreeMap<String, Unit> = BTreeMap::new();
    for u in units {
        let refuse = |why: String| Refusal { name: u.name.clone(), pack: u.pack.clone(), why };
        if !valid_name(&u.name) {
            refused.push(refuse(format!("{:?} is not a car type name (A-Z, 0-9 and _, at most {NAME_MAX})", u.name)));
            continue;
        }
        if base_names.iter().any(|b| b.eq_ignore_ascii_case(&u.name)) {
            refused.push(refuse("an original car type has this name; an added car takes a new one".into()));
            continue;
        }
        if super::exists(root, &format!("CARS/{}", u.name)) {
            refused.push(refuse(format!(
                "the game already has CARS/{}; original files are never replaced by a pack",
                u.name
            )));
            continue;
        }
        if let Some(k) = kept.get(&u.name) {
            refused.push(refuse(format!("{} adds a car of this name too and is stronger", k.pack)));
            continue;
        }
        let files = match files_of(&u.dir) {
            Ok(f) => f,
            Err(e) => {
                refused.push(refuse(format!("{}: {e}", u.dir.display())));
                continue;
            }
        };
        if let Some(m) = REQUIRED.iter().find(|f| !files.contains_key(**f)) {
            refused.push(refuse(format!("no {m} in {}", u.dir.display())));
            continue;
        }
        kept.insert(u.name, Unit { pack: u.pack, files, maps: Mutex::default(), digests: Mutex::default() });
    }
    for r in &refused {
        log::warn!("added car {} of mod pack {} is not used: {}", r.name, r.pack, r.why);
    }
    if kept.is_empty() {
        return refused;
    }
    log::info!("added cars: {}", kept.iter().map(|(n, u)| format!("{n} ({})", u.pack)).collect::<Vec<_>>().join(", "));
    let mut roots = vec![root.to_path_buf()];
    if let Ok(c) = std::fs::canonicalize(root)
        && c != root
    {
        roots.push(c);
    }
    *ADDED.write().unwrap_or_else(PoisonError::into_inner) = Some(Added { roots, units: kept });
    refused
}

/// Takes every added unit down.
pub fn unmount_added() {
    *ADDED.write().unwrap_or_else(PoisonError::into_inner) = None;
}

/// The names of the mounted added units, in name order.
pub fn added_names() -> Vec<String> {
    ADDED
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map_or_else(Vec::new, |a| a.units.keys().cloned().collect())
}

/// Files read from added units since the start.
pub fn added_reads() -> u64 {
    READS.load(Ordering::Relaxed)
}

/// What a key under `CARS/` names in an added unit.
enum Hit<'a> {
    /// The unit's folder itself.
    Dir(&'a Unit),
    /// A file name in the unit's folder (held or not).
    File(&'a Unit, String),
}

/// The added unit a key (upper case, `/` separated, relative to the game folder) falls in.
fn hit<'a>(a: &'a Added, key: &str) -> Option<Hit<'a>> {
    let mut it = key.split('/');
    if it.next()? != "CARS" {
        return None;
    }
    let unit = a.units.get(it.next()?)?;
    match (it.next(), it.next()) {
        (None, _) => Some(Hit::Dir(unit)),
        (Some(f), None) => Some(Hit::File(unit, f.to_string())),
        // Deeper names: a unit has no sub-folders.
        (Some(_), Some(_)) => Some(Hit::File(unit, String::new())),
    }
}

fn key_of(a: &Added, path: &Path) -> Option<String> {
    let rel = a.roots.iter().find_map(|r| path.strip_prefix(r).ok())?;
    let parts = super::components(rel.to_str()?).ok()?;
    (!parts.is_empty()).then(|| parts.join("/").to_ascii_uppercase())
}

fn key_rel(a: &Added, root: &Path, rel: &str) -> Option<String> {
    let base = a.roots.iter().find_map(|r| root.strip_prefix(r).ok())?;
    let joined = if base.as_os_str().is_empty() { rel.to_string() } else { format!("{}/{rel}", base.to_str()?) };
    let parts = super::components(&joined).ok()?;
    (!parts.is_empty()).then(|| parts.join("/").to_ascii_uppercase())
}

impl Unit {
    fn mapped(&self, name: &str) -> Option<Mapped> {
        let path = self.files.get(name)?;
        let mut maps = self.maps.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(m) = maps.get(name) {
            return Some(m.clone());
        }
        let m = map(path).map_err(|e| log::warn!("added car file {}: {e}", path.display())).ok()?;
        maps.insert(name.to_string(), m.clone());
        Some(m)
    }

    fn digest(&self, name: &str) -> Option<[u8; 32]> {
        use sha2::Digest;
        if let Some(d) = self.digests.lock().unwrap_or_else(PoisonError::into_inner).get(name) {
            return Some(*d);
        }
        let b = self.mapped(name)?;
        let d: [u8; 32] = sha2::Sha256::digest(&*b).into();
        self.digests.lock().unwrap_or_else(PoisonError::into_inner).insert(name.to_string(), d);
        Some(d)
    }
}

/// The file at `path` mapped whole (a zero-length file as an empty slice).
fn map(path: &Path) -> std::io::Result<Mapped> {
    let file = std::fs::File::open(path)?;
    let len = file.metadata()?.len() as usize;
    let m = if len == 0 {
        memmap2::MmapMut::map_anon(1)?.make_read_only()?
    } else {
        // SAFETY: a read-only private mapping of a pack file the game only reads (as `open_file` maps game files).
        unsafe { memmap2::MmapOptions::new().map(&file)? }
    };
    Mapped::new(Arc::new(m), 0..len).ok_or_else(|| std::io::Error::other("mapping shorter than the file"))
}

fn answer(h: Hit<'_>) -> Lookup {
    match h {
        Hit::Dir(_) => Lookup::Absent,
        Hit::File(u, f) => match u.mapped(&f) {
            Some(b) => {
                READS.fetch_add(1, Ordering::Relaxed);
                Lookup::Held(b)
            }
            None => Lookup::Absent,
        },
    }
}

/// What the added units answer for the game file at `path`: None when the path is not in an added unit (ask the
/// next layer).
pub(super) fn lookup(path: &Path) -> Option<Lookup> {
    let g = ADDED.read().unwrap_or_else(PoisonError::into_inner);
    let a = g.as_ref()?;
    hit(a, &key_of(a, path)?).map(answer)
}

/// [`lookup`] for `rel` under `root`.
pub(super) fn lookup_rel(root: &Path, rel: &str) -> Option<Lookup> {
    let g = ADDED.read().unwrap_or_else(PoisonError::into_inner);
    let a = g.as_ref()?;
    hit(a, &key_rel(a, root, rel)?).map(answer)
}

/// [`lookup`] without counting a read (the read-ahead's question).
pub(super) fn peek(path: &Path) -> Option<Lookup> {
    let g = ADDED.read().unwrap_or_else(PoisonError::into_inner);
    let a = g.as_ref()?;
    Some(match hit(a, &key_of(a, path)?)? {
        Hit::Dir(_) => Lookup::Absent,
        Hit::File(u, f) => u.mapped(&f).map_or(Lookup::Absent, Lookup::Held),
    })
}

/// The size and content digest of an added unit's file at `path` (the asset cache's key: the pack file's bytes, not
/// the game folder's stat, which has no such file).
pub(super) fn identity(path: &Path) -> Option<Option<(u64, [u8; 32])>> {
    let g = ADDED.read().unwrap_or_else(PoisonError::into_inner);
    let a = g.as_ref()?;
    Some(match hit(a, &key_of(a, path)?)? {
        Hit::Dir(_) => None,
        Hit::File(u, f) => u.mapped(&f).zip(u.digest(&f)).map(|(b, d)| (b.len() as u64, d)),
    })
}

/// Whether `rel` under `root` is an added unit's folder or file.
pub(super) fn presence(root: &Path, rel: &str) -> Option<Presence> {
    let g = ADDED.read().unwrap_or_else(PoisonError::into_inner);
    let a = g.as_ref()?;
    Some(match hit(a, &key_rel(a, root, rel)?)? {
        Hit::Dir(_) => Presence::Dir,
        Hit::File(u, f) if u.files.contains_key(&f) => Presence::File,
        Hit::File(..) => Presence::Absent,
    })
}

/// The listing of an added unit's folder (upper-case names, all files).
pub(super) fn list_rel(root: &Path, rel: &str) -> Option<Vec<(String, bool)>> {
    let g = ADDED.read().unwrap_or_else(PoisonError::into_inner);
    let a = g.as_ref()?;
    match hit(a, &key_rel(a, root, rel)?)? {
        Hit::Dir(u) => Some(u.files.keys().map(|n| (n.clone(), false)).collect()),
        Hit::File(..) => None,
    }
}

#[cfg(test)]
mod tests;
