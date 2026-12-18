//! The asset layer: the game's file reads answered from a mounted base set
//! (docs/modding/asset-format/import.md §13 "Reading through the asset
//! layer"), opt-in.
//!
//! Without a mounted layer (the default) every function here is the plain
//! file read it replaces. With one ([`mount`], once at start), a game file —
//! named by a path under the mounted game folder, or by its name relative to
//! it — is served from the layer when the layer holds it (the bytes are a
//! slice of a mapped bundle, never a copy until a caller asks for one), and
//! from the folder otherwise. The layer holds the original's bytes, so the
//! parsers above see the same input either way.
//!
//! Names are matched without ASCII case and with `/` or `\` (as the
//! original's file names, [`super`]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

/// A game file's bytes inside a mapping (a stored bundle entry).
#[derive(Clone)]
pub struct Mapped {
    map: Arc<memmap2::Mmap>,
    range: std::ops::Range<usize>,
}

impl Mapped {
    /// `range` of `map`; None when it lies outside.
    pub fn new(map: Arc<memmap2::Mmap>, range: std::ops::Range<usize>) -> Option<Mapped> {
        (range.start <= range.end && range.end <= map.len()).then_some(Mapped { map, range })
    }
}

impl Mapped {
    /// `range` of these bytes as shared, refcounted bytes that stay in the mapping (no copy); None when it lies outside.
    pub fn bytes_in(&self, range: std::ops::Range<usize>) -> Option<crate::cache::Bytes> {
        let (s, e) = (self.range.start.checked_add(range.start)?, self.range.start.checked_add(range.end)?);
        (range.start <= range.end && e <= self.range.end).then(|| crate::cache::Bytes::mapped(self.map.clone(), s..e))
    }
}

impl std::ops::Deref for Mapped {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.map[self.range.clone()]
    }
}

/// What a mounted layer answers.
pub trait Layer: Send + Sync {
    /// The bytes of the game file `key` (its name relative to the game
    /// folder, upper case, `/` separated: `GLOBAL/GLOBALB.LZC`), when the
    /// layer holds it.
    fn get(&self, key: &str) -> Option<Mapped>;
    /// The size of the game file `key`, when the layer holds it: as the bytes [`Layer::get`] answers, without making
    /// them (a file the layer rebuilds on first use is not rebuilt to be measured).
    fn size(&self, key: &str) -> Option<u64> {
        self.get(key).map(|m| m.len() as u64)
    }
    /// Whether the game file `key`, which [`Layer::get`] does not hold, was
    /// not there when the layer was made (a name in a folder it took whole):
    /// the read is answered "no such file" without asking the folder.
    fn absent(&self, _key: &str) -> bool {
        false
    }
    /// The SHA-256 of the game file `key`'s bytes as the set recorded them (the set's bundles are verified at
    /// mount, so the bytes [`Layer::get`] answers have this digest), when it knows it. The asset cache keys a
    /// source by it ([`identity`]) instead of the game folder's stat.
    fn digest(&self, _key: &str) -> Option<[u8; 32]> {
        None
    }
    /// The entries directly in the game folder `dir` (its name relative to the game folder, upper case, `/`
    /// separated), as (upper-case name, is a folder): None when the layer cannot answer the whole listing (it does
    /// not know the folder, or keeps only part of it), and the folder is asked.
    fn list(&self, _dir: &str) -> Option<Vec<(String, bool)>> {
        None
    }
    /// Whether the set holds the open-format item `item` (a logical path such as `global/career/events.toml` of a
    /// graduated unit): the game then reads the data the item stands for from the file the layer rebuilds.
    fn has_item(&self, _item: &str) -> bool {
        false
    }
    /// The open-format items the set holds for the game file `key` (upper case, as [`Layer::get`] takes it) in the
    /// item folder `folder` of its unit: each item named `<dir of key>/<folder>/<file name of key>.<rest>`, as (`rest`
    /// in upper case, bytes), sorted by name. The folder `textures` is the textures kind's: `<n>.TOML` (the set of
    /// the file's n-th texture pack) and `<n>/<HASH>.DDS` or `.PNG` (its images), for a file whose packs are all
    /// items. Empty when the set holds none, or the file was replaced in the game
    /// folder after the import (the folder's copy wins).
    fn items_of(&self, _key: &str, _folder: &str) -> Vec<(String, Mapped)> {
        Vec::new()
    }
    /// The route data of the game file `key` (`TRACKS/ROUTES<R>/Routes<n>F.BIN`, `Paths<n>.BIN`,
    /// `TrackPosMarkers<n>.BIN`) read from the open items of its graduated unit: the chunks the engine's route parsers
    /// read, made from the items without the original's residual (docs/modding/asset-format/roads-ai.md §6). None
    /// when the set does not hold the file as items, or the file was replaced in the game folder after the import:
    /// the file itself is read then ([`read_route`]).
    fn open_route(&self, _key: &str) -> Option<Mapped> {
        None
    }
    /// Whether [`Layer::open_route`] can answer for `key` (decided without making the data).
    fn opens_route(&self, _key: &str) -> bool {
        false
    }
    /// The stored parts of the bundle that [`Layer::open_route`] reads for the game file `key` (the file's items, its
    /// map and the bytes the kind keeps), as slices of the mapping: what a read-ahead brings into memory for a file
    /// that is never rebuilt as a whole. None when `open_route` would not answer for `key`.
    fn open_route_parts(&self, _key: &str) -> Option<Vec<Mapped>> {
        None
    }
    /// The game file `key` with the bodies of its whole chunks of the ids `skip` left out (their headers stay, the
    /// bodies are zero): for a reader that takes those chunks from the open items instead
    /// ([`Layer::items_of`]). None when the layer cannot give it (the file is not graduated, a chunk of those ids
    /// is not held whole as items, or the file was replaced in the game folder): read the whole file.
    fn sparse(&self, _key: &str, _skip: &[u32]) -> Option<Mapped> {
        None
    }
    /// A short name for log lines (the base set's id).
    /// The file as a run of slices of mapped items, small owned parts and zero fill, when it is made of them and a
    /// reader need not have it rebuilt in one buffer (a large archive of stored streams). None for every other file.
    fn pieces(&self, _key: &str) -> Option<Pieces> {
        None
    }
    fn name(&self) -> &str;
}

/// One part of a [`Pieces`] file.
#[derive(Clone)]
pub enum Piece {
    Mapped(Mapped),
    Owned(Arc<[u8]>),
    /// This many bytes of `fill`.
    Fill(u64, u8),
}

impl Piece {
    fn len(&self) -> u64 {
        match self {
            Piece::Mapped(m) => m.len() as u64,
            Piece::Owned(o) => o.len() as u64,
            Piece::Fill(n, _) => *n,
        }
    }
}

/// A file made of parts, in order, with no gap.
#[derive(Clone, Default)]
pub struct Pieces {
    parts: Vec<Piece>,
    /// Start of each part.
    starts: Vec<u64>,
    len: u64,
}

impl Pieces {
    pub fn new(parts: Vec<Piece>) -> Pieces {
        let (mut starts, mut len) = (Vec::with_capacity(parts.len()), 0u64);
        for p in &parts {
            starts.push(len);
            len += p.len();
        }
        Pieces { parts, starts, len }
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Copies the bytes from `at` into `buf`; the number copied (0 at the end).
    pub fn read_at(&self, at: u64, buf: &mut [u8]) -> usize {
        let (mut at, mut done) = (at, 0usize);
        while done < buf.len() && at < self.len {
            let i = self.starts.partition_point(|&s| s <= at) - 1;
            let (off, want) = ((at - self.starts[i]) as usize, buf.len() - done);
            let n = match &self.parts[i] {
                Piece::Mapped(m) => copy_from(&m[off..], &mut buf[done..]),
                Piece::Owned(o) => copy_from(&o[off..], &mut buf[done..]),
                Piece::Fill(total, b) => {
                    let n = want.min((*total as usize).saturating_sub(off));
                    buf[done..done + n].fill(*b);
                    n
                }
            };
            if n == 0 {
                break;
            }
            done += n;
            at += n as u64;
        }
        done
    }
}

fn copy_from(src: &[u8], dst: &mut [u8]) -> usize {
    let n = src.len().min(dst.len());
    dst[..n].copy_from_slice(&src[..n]);
    n
}

/// A seekable reader over [`Pieces`].
pub struct PiecesReader {
    pieces: Pieces,
    pos: u64,
}

impl PiecesReader {
    pub fn new(pieces: Pieces) -> PiecesReader {
        PiecesReader { pieces, pos: 0 }
    }
}

impl std::io::Read for PiecesReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.pieces.read_at(self.pos, buf);
        self.pos += n as u64;
        Ok(n)
    }
}

impl std::io::Seek for PiecesReader {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        let to = match pos {
            std::io::SeekFrom::Start(n) => Some(n),
            std::io::SeekFrom::End(d) => self.pieces.len.checked_add_signed(d),
            std::io::SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = to.ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "seek before the start"))?;
        Ok(self.pos)
    }
}

/// The layer's parts of the game file at `path`, unless a copy in the game folder replaced it.
fn pieces_of(path: &Path) -> Option<Pieces> {
    if super::added::lookup(path).is_some() {
        return None;
    }
    let g = MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let m = g.as_ref()?;
    let k = key_of_path(m, path)?;
    let p = m.layer.pieces(&k)?;
    FROM_LAYER.fetch_add(1, Ordering::Relaxed);
    LAYER_BYTES.fetch_add(p.len(), Ordering::Relaxed);
    Some(p)
}

struct Mount {
    /// The game folder as given and, when it differs, as resolved.
    roots: Vec<PathBuf>,
    layer: Arc<dyn Layer>,
}

static MOUNT: RwLock<Option<Mount>> = RwLock::new(None);
static FROM_LAYER: AtomicU64 = AtomicU64::new(0);
static LAYER_BYTES: AtomicU64 = AtomicU64::new(0);
static FROM_FOLDER: AtomicU64 = AtomicU64::new(0);
static ABSENT: AtomicU64 = AtomicU64::new(0);
static MISSED: std::sync::Mutex<std::collections::BTreeMap<String, u64>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// The game files asked for that the layer did not answer, with how often.
pub fn misses() -> Vec<(String, u64)> {
    MISSED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().map(|(k, n)| (k.clone(), *n)).collect()
}

/// Mounts `layer` over the game folder `root`: from now on the reads below
/// take `root`'s files from it where it has them.
pub fn mount(root: &Path, layer: Arc<dyn Layer>) {
    let mut roots = vec![root.to_path_buf()];
    if let Ok(c) = std::fs::canonicalize(root)
        && c != root
    {
        roots.push(c);
    }
    log::info!("asset layer: game files from base set {} over {}", layer.name(), root.display());
    *MOUNT.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Mount { roots, layer });
}

/// Held by a test that mounts a layer: the mount is process-wide.
#[cfg(test)]
pub static TEST_MOUNT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Takes the layer down (tests; the game mounts once and keeps it).
pub fn unmount() {
    *MOUNT.write().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// The mounted layer's name, if one is mounted.
pub fn mounted() -> Option<String> {
    MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().map(|m| m.layer.name().to_string())
}

/// Whether the mounted layer holds the open-format item `item` (false with no layer mounted).
pub fn has_item(item: &str) -> bool {
    MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().is_some_and(|m| m.layer.has_item(item))
}

/// The open-format items of the game file at `path` in the item folder `folder` of its unit ([`Layer::items_of`]):
/// empty with no layer, outside the game folder, or for a file of an added car unit (its own files are read).
pub fn items_of(path: &Path, folder: &str) -> Vec<(String, Mapped)> {
    if super::added::peek(path).is_some() {
        return Vec::new();
    }
    let g = MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(m) = g.as_ref() else { return Vec::new() };
    match key_of_path(m, path) {
        Some(k) => m.layer.items_of(&k, folder),
        None => Vec::new(),
    }
}

/// The route data of the game file at `path` from the open items of the mounted base set ([`Layer::open_route`]);
/// None without a layer, outside the game folder, for a file of an added car unit, or when the set holds no items
/// for it. Counts as one file served by the layer.
pub fn open_route(path: &Path) -> Option<Mapped> {
    if super::added::peek(path).is_some() {
        return None;
    }
    let g = MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let m = g.as_ref()?;
    let k = key_of_path(m, path)?;
    m.layer.open_route(&k)
}

/// What a read-ahead of the game file at `path` brings in when the mounted base set holds it as open items
/// ([`Layer::open_route_parts`]): the bundle's parts the open read touches. Reads and counts nothing.
pub fn open_route_parts(path: &Path) -> Option<Vec<Mapped>> {
    if super::added::peek(path).is_some() {
        return None;
    }
    let g = MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let m = g.as_ref()?;
    m.layer.open_route_parts(&key_of_path(m, path)?)
}

/// The route data of the game file at `path` as the asset cache keeps it: the open items' data ([`open_route`]) made
/// once and left in the cache, keyed by the original file's recorded digest (the data is the original's bytes, so the
/// key and the content cannot part). None when the mounted set holds no items for the file.
fn route_cached(path: &Path) -> Option<crate::cache::Bytes> {
    let held = {
        let g = MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        let m = g.as_ref()?;
        key_of_path(m, path).is_some_and(|k| m.layer.opens_route(&k))
    };
    if !held || super::added::peek(path).is_some() {
        return None;
    }
    let b = crate::cache::file_cached(crate::BUILD_ID, path, ROUTE_CACHE, || {
        open_route(path)
            .map(|m| crate::cache::Bytes::from(m.to_vec()))
            .ok_or_else(|| anyhow::anyhow!("{}: the base set has no open items for it", path.display()))
    })
    .ok()?;
    FROM_LAYER.fetch_add(1, Ordering::Relaxed);
    LAYER_BYTES.fetch_add(b.len() as u64, Ordering::Relaxed);
    Some(b)
}

/// The name of the asset cache's entry of [`read_route`] (`cache::file_cached`'s `what`).
pub const ROUTE_CACHE: &str = "open-route";

/// The route file at `path` as the engine's route parsers read it: the open items' data when the mounted base set
/// holds them (made once, then read from the asset cache), else the game file ([`read_file`]). The same bytes the
/// parsers see either way.
///
/// With a filter added ([`add_route_filter`]: a mod that edits the road network is on) the bytes are the filter's.
pub fn read_route(path: &Path) -> std::io::Result<Vec<u8>> {
    let data = read_original_route(path)?;
    Ok(filtered(path, &data).unwrap_or(data))
}

/// The route file at `path` as the original has it, whatever filters there are.
pub fn read_original_route(path: &Path) -> std::io::Result<Vec<u8>> {
    match route_cached(path) {
        Some(b) => Ok(b.to_vec()),
        None => read_file(path),
    }
}

/// What a mod makes of a route file: the path and the bytes read so far in, its bytes out; None leaves them as they are.
type RouteFilter = Box<dyn Fn(&Path, &[u8]) -> Option<Vec<u8>> + Send + Sync>;
static ROUTE_FILTERS: RwLock<Vec<RouteFilter>> = RwLock::new(Vec::new());

/// Adds a filter to every later [`read_route`] and [`open_route_file`], after the ones already there. Without one
/// both give the original's bytes untouched.
pub fn add_route_filter(filter: impl Fn(&Path, &[u8]) -> Option<Vec<u8>> + Send + Sync + 'static) {
    ROUTE_FILTERS.write().unwrap_or_else(std::sync::PoisonError::into_inner).push(Box::new(filter));
}

fn filtered(path: &Path, data: &[u8]) -> Option<Vec<u8>> {
    let filters = ROUTE_FILTERS.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut out: Option<Vec<u8>> = None;
    for f in filters.iter() {
        if let Some(b) = f(path, out.as_deref().unwrap_or(data)) {
            out = Some(b);
        }
    }
    out
}

/// [`read_route`] as [`open_file`] gives a file.
pub fn open_route_file(path: &Path) -> std::io::Result<FileBytes> {
    let file = open_original_route(path)?;
    Ok(filtered(path, &file).map_or(file, FileBytes::Read))
}

fn open_original_route(path: &Path) -> std::io::Result<FileBytes> {
    match route_cached(path) {
        Some(b) => Ok(FileBytes::Read(b.to_vec())),
        None => open_file(path),
    }
}

/// The game file at `path` without the bodies of its whole chunks of the ids `skip` ([`Layer::sparse`]); None
/// without a layer, outside the game folder, or when the layer cannot give it.
pub fn sparse(path: &Path, skip: &[u32]) -> Option<Mapped> {
    if super::added::peek(path).is_some() {
        return None;
    }
    let g = MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let m = g.as_ref()?;
    let k = key_of_path(m, path)?;
    let b = m.layer.sparse(&k, skip)?;
    FROM_LAYER.fetch_add(1, Ordering::Relaxed);
    LAYER_BYTES.fetch_add(b.len() as u64, Ordering::Relaxed);
    Some(b)
}

/// Files and bytes served by the layer, and game files read from the folder
/// while a layer was mounted (the exit log line; the gate's layer mode).
pub fn counts() -> (u64, u64, u64) {
    (FROM_LAYER.load(Ordering::Relaxed), LAYER_BYTES.load(Ordering::Relaxed), FROM_FOLDER.load(Ordering::Relaxed))
}

/// Reads the layer answered "no such file" (names the original asks for
/// that the install does not have).
pub fn absent_count() -> u64 {
    ABSENT.load(Ordering::Relaxed)
}

/// The layer's key of `rel` (refused names have none).
fn key(rel: &str) -> Option<String> {
    let parts = super::components(rel).ok()?;
    (!parts.is_empty()).then(|| parts.join("/").to_ascii_uppercase())
}

/// The key of `path` when it lies under the mounted game folder.
fn key_of_path(m: &Mount, path: &Path) -> Option<String> {
    let rel = m.roots.iter().find_map(|r| path.strip_prefix(r).ok())?;
    key(rel.to_str()?)
}

/// What the layer holds for the game file at `path`, without counting a read (the read-ahead's question: it warms
/// what a load will read, it is not one).
pub fn peek(path: &Path) -> Lookup {
    if let Some(l) = super::added::peek(path) {
        return l;
    }
    let g = MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(m) = g.as_ref() else { return Lookup::Folder };
    let Some(k) = key_of_path(m, path) else { return Lookup::Folder };
    if let Some(b) = m.layer.get(&k) {
        Lookup::Held(b)
    } else if m.layer.absent(&k) {
        Lookup::Absent
    } else {
        Lookup::Folder
    }
}

/// The identity of the game file at `path` as the mounted layer holds it: its size and its recorded content digest
/// (the first 128 bits of the SHA-256, as two words). None without a layer, outside the game folder, or when the
/// layer does not hold the file or does not know its digest. Reads nothing and counts nothing: the layer's own
/// record answers, so a cache over the file is checked without touching the game folder or the bytes. A file of an
/// added car unit ([`super::mount_added`]) is keyed by its own bytes' digest, taken once on first use.
pub fn identity(path: &Path) -> Option<(u64, [u64; 2])> {
    let (len, d) = match super::added::identity(path) {
        Some(added) => added?,
        None => {
            let g = MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
            let m = g.as_ref()?;
            let k = key_of_path(m, path)?;
            (m.layer.size(&k)?, m.layer.digest(&k)?)
        }
    };
    let w = |i: usize| u64::from_le_bytes(d[i..i + 8].try_into().expect("8 bytes"));
    Some((len, [w(0), w(8)]))
}

/// What the layer answers for one game file.
pub enum Lookup {
    /// The layer's bytes.
    Held(Mapped),
    /// The layer knows there is no such file (the original finds none
    /// either): "not found", the folder is not asked.
    Absent,
    /// Not the layer's (no layer, outside the game folder, or a name it
    /// cannot answer): read the folder.
    Folder,
}

impl Lookup {
    /// The bytes, `Err(NotFound)` for [`Lookup::Absent`], or None (read the
    /// folder).
    fn bytes(self, what: &dyn std::fmt::Display) -> Option<std::io::Result<Mapped>> {
        match self {
            Lookup::Held(b) => Some(Ok(b)),
            Lookup::Absent => Some(Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("{what}: no such game file (not in the base set)"),
            ))),
            Lookup::Folder => None,
        }
    }
}

fn served(m: &Mount, k: &str) -> Lookup {
    if let Some(b) = m.layer.get(k) {
        FROM_LAYER.fetch_add(1, Ordering::Relaxed);
        LAYER_BYTES.fetch_add(b.len() as u64, Ordering::Relaxed);
        return Lookup::Held(b);
    }
    if m.layer.absent(k) {
        ABSENT.fetch_add(1, Ordering::Relaxed);
        return Lookup::Absent;
    }
    FROM_FOLDER.fetch_add(1, Ordering::Relaxed);
    *MISSED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(k.to_string()).or_default() += 1;
    Lookup::Folder
}

/// What the layer answers for the game file at `path` (a path under the
/// game folder, as [`super::path`] gives).
pub fn lookup(path: &Path) -> Lookup {
    if let Some(l) = super::added::lookup(path) {
        return l;
    }
    let g = MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(m) = g.as_ref() else { return Lookup::Folder };
    match key_of_path(m, path) {
        Some(k) => served(m, &k),
        None => Lookup::Folder,
    }
}

/// The layer's bytes of the game file at `path`; None without a layer,
/// outside the game folder, or when the layer does not hold it.
pub fn layered(path: &Path) -> Option<Mapped> {
    match lookup(path) {
        Lookup::Held(b) => Some(b),
        _ => None,
    }
}

/// The layer's key of `rel` under `root`.
fn key_rel(m: &Mount, root: &Path, rel: &str) -> Option<String> {
    match key_of_path(m, root) {
        Some(base) => key(&format!("{base}/{rel}")),
        None if m.roots.iter().any(|r| r == root) => key(rel),
        None => None,
    }
}

/// What the layer knows of a name under the game folder.
pub enum Presence {
    File,
    Dir,
    /// The layer knows there is no such file or folder.
    Absent,
    /// No layer, outside the game folder, or the layer cannot tell: ask the folder.
    Unknown,
}

/// Whether the game file or folder `rel` under `root` is there, by the layer's index (reads nothing, counts
/// nothing).
pub(super) fn presence(root: &Path, rel: &str) -> Presence {
    if let Some(p) = super::added::presence(root, rel) {
        return p;
    }
    let g = MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(m) = g.as_ref() else { return Presence::Unknown };
    let Some(k) = key_rel(m, root, rel) else { return Presence::Unknown };
    if m.layer.get(&k).is_some() {
        Presence::File
    } else if m.layer.list(&k).is_some() {
        Presence::Dir
    } else if m.layer.absent(&k) {
        Presence::Absent
    } else {
        Presence::Unknown
    }
}

/// The layer's listing of the folder `rel` under `root` (upper-case names, `true` for a folder); None when the
/// layer does not answer it.
pub(super) fn list_rel(root: &Path, rel: &str) -> Option<Vec<(String, bool)>> {
    if let Some(l) = super::added::list_rel(root, rel) {
        return Some(l);
    }
    let g = MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let m = g.as_ref()?;
    let k = key_rel(m, root, rel)?;
    m.layer.list(&k)
}

/// What the layer answers for the game file `rel` under `root`.
pub(super) fn lookup_rel(root: &Path, rel: &str) -> Lookup {
    if let Some(l) = super::added::lookup_rel(root, rel) {
        return l;
    }
    let g = MOUNT.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(m) = g.as_ref() else { return Lookup::Folder };
    let k = key_rel(m, root, rel);
    match k {
        Some(k) => served(m, &k),
        None => Lookup::Folder,
    }
}

/// [`lookup_rel`] as bytes ([`Lookup::bytes`]).
pub(super) fn layered_rel(root: &Path, rel: &str) -> Option<std::io::Result<Mapped>> {
    lookup_rel(root, rel).bytes(&rel)
}

/// `std::fs::read` of a game file at `path`: from the layer when mounted and
/// it holds the file, else from disk.
pub fn read_file(path: &Path) -> std::io::Result<Vec<u8>> {
    match lookup(path).bytes(&path.display()) {
        Some(b) => b.map(|b| b.to_vec()),
        None => std::fs::read(path),
    }
}

/// A game file's bytes without a copy: the layer's slice, else the file
/// mapped (read when it cannot be mapped).
pub enum FileBytes {
    Layer(Mapped),
    Mapped(memmap2::Mmap),
    Read(Vec<u8>),
}

impl std::ops::Deref for FileBytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            FileBytes::Layer(m) => m,
            FileBytes::Mapped(m) => m,
            FileBytes::Read(v) => v,
        }
    }
}

/// The game file at `path`, mapped ([`FileBytes`]).
pub fn open_file(path: &Path) -> std::io::Result<FileBytes> {
    if let Some(b) = lookup(path).bytes(&path.display()) {
        return b.map(FileBytes::Layer);
    }
    let file = std::fs::File::open(path)?;
    // SAFETY: a read-only private mapping of a file the game only reads; on
    // any failure the file is read instead.
    match unsafe { memmap2::MmapOptions::new().map(&file) } {
        Ok(m) => Ok(FileBytes::Mapped(m)),
        Err(_) => std::fs::read(path).map(FileBytes::Read),
    }
}

/// A seekable reader over the game file at `path` (streamed audio, movies):
/// the layer's bytes, else the file itself.
pub enum FileReader {
    Layer(std::io::Cursor<Mapped>),
    Pieces(PiecesReader),
    File(std::fs::File),
}

impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl std::io::Read for FileReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            FileReader::Layer(c) => c.read(buf),
            FileReader::Pieces(p) => p.read(buf),
            FileReader::File(f) => f.read(buf),
        }
    }
}

impl std::io::Seek for FileReader {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        match self {
            FileReader::Layer(c) => c.seek(pos),
            FileReader::Pieces(p) => p.seek(pos),
            FileReader::File(f) => f.seek(pos),
        }
    }
}

/// `File::open` of a game file at `path`, through the layer.
pub fn open_reader(path: &Path) -> std::io::Result<FileReader> {
    if let Some(p) = pieces_of(path) {
        return Ok(FileReader::Pieces(PiecesReader::new(p)));
    }
    match lookup(path).bytes(&path.display()) {
        Some(b) => b.map(|b| FileReader::Layer(std::io::Cursor::new(b))),
        None => std::fs::File::open(path).map(FileReader::File),
    }
}
