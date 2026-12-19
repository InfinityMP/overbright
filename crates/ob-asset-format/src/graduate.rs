//! Graduation: a kind of the game's data moves from the original's encoding into open files without changing the
//! game (docs/modding/asset-format/import.md §4.1, versioning.md §4.2, parity.md §2).
//!
//! A [`Kind`] is what a kind page's import section turns into code: it decodes the kept bytes of its import units
//! into items (open files) and residual nodes, encodes them back (Eq2), and loads a unit either way (Eq1 and the
//! load-speed gate). Everything around that is this module's, the same for every kind:
//!
//! - [`plan`] says which units of a base set can graduate (stage 0, a kind that claims them) or must be re-derived
//!   (a decoder that changed).
//! - [`graduate`] decodes a unit **from the kept bytes in the base set, never from the game folder**, proves Eq1
//!   (the model the original's parser gives equals the model the open-file reader gives) and the rebuild invariant
//!   (every file rebuilds to its content digest from the items and the residual), writes the new bundle, reads it
//!   back through the same reader the game uses and proves both again, and only then replaces the unit. A failed
//!   proof leaves the unit as it was, with a refusal and a log line; a unit is never half graduated.
//! - [`verify_unit`] re-checks a graduated unit (digest, CRCs, maps, Eq1, rebuild); [`repair_unit`] re-derives a
//!   damaged one from the game folder through the same deterministic decoder.
//! - [`rebuild_original`] gives back a graduated file's original bytes (for plain and chunk containers), so the
//!   game's parsers keep running on a graduated unit until their kind's loader reads the open files.
//!
//! A crash at any point leaves the set whole: the new bundle and the new `import.toml` are written beside the old
//! ones, a journal names the unit, then two renames; [`recover`] finishes or removes what a stop left.

use crate::bundle::{self, Bundle, Method, Writer};
use crate::digest::{Alg, Digest};
use crate::import::{self, Progress, Record, kept_path, map_path};
use crate::residual::{self, Container, Fate, FileMap, Node, Proof, ProofCounts, Source};
pub mod estimate;
pub mod multi;

use crate::{Refusal, Rule};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What a kind's loader produces: the unit's model as the engine consumes it. Eq1 is `hash()` equal on both sides.
pub trait Model {
    /// XXH3-128 of the model's flat encoding (`ob_core::cache` persist: order-sensitive, floats as bits). See [`eq1`].
    fn hash(&self) -> Digest;
}

/// Eq1 helper: the hash of a model that is [`ob_core::cache::Persist`].
pub fn eq1<T: ob_core::cache::Persist>(model: &T) -> Digest {
    let mut w = ob_core::cache::Writer::default();
    model.put(&mut w);
    Alg::Xxh3_128.of(&w.buf)
}

/// Which form a unit's input files are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// The original's bytes (stage 0: the kept copy).
    Original,
    /// The decoded container content, rebuilt from an earlier graduation (JDLZ and HUFF removed): what a kind's
    /// decoder meets when it re-derives a unit that is already graduated. For plain and chunk containers the
    /// content is the original.
    Content,
}

/// One file of a unit's input.
pub struct InputFile<'a> {
    /// The path below the game folder, original spelling.
    pub path: &'a str,
    pub bytes: Cow<'a, [u8]>,
    /// The original file's size and SHA-256 (not those of `bytes` when the form is [`Form::Content`] of a wrapped
    /// file).
    pub original_size: u64,
    pub sha256: [u8; 32],
}

/// A unit's files, in scan order.
pub struct UnitInput<'a> {
    pub unit: &'a str,
    pub form: Form,
    pub files: Vec<InputFile<'a>>,
}

/// An item: one open file of the graduated unit, at a logical path of the unit's bundle (never under `residual/`).
pub struct Item {
    pub path: String,
    pub bytes: Vec<u8>,
    /// Stored (a payload that is read in place: aligned, mapped) or deflated (text). Payload extensions
    /// (layout.md §4) must be stored.
    pub stored: bool,
}

/// One original file as a kind decoded it: its map and the kept bytes the map's descriptors point into.
pub struct DecodedFile {
    pub original: String,
    pub container: Container,
    /// Size and XXH3-128 of the decoded container content; for a plain or chunk container, of the file itself.
    pub content_size: u64,
    pub content_digest: Digest,
    pub nodes: Vec<Node>,
    /// The kept file (`kept`, `values` shadows and patches), 16-aligned runs; empty when nothing is kept.
    pub kept: Vec<u8>,
}

/// What [`Kind::decode`] returns.
#[derive(Default)]
pub struct Decoded {
    pub files: Vec<DecodedFile>,
    pub items: Vec<Item>,
}

/// Read access to a unit's items: in memory while decoding, from the mapped bundle once written.
pub trait ItemSet: Sync {
    fn get(&self, path: &str) -> Option<Cow<'_, [u8]>>;
    /// Every item path, sorted.
    fn paths(&self) -> Vec<String>;
    /// The item as shared bytes: a slice of the mapped bundle where it is stored in place (no copy), else a copy.
    fn get_bytes(&self, path: &str) -> Option<ob_core::cache::Bytes> {
        self.get(path).map(|c| ob_core::cache::Bytes::from(c.into_owned()))
    }
    /// Whether the items are a finished bundle's (verified at mount, never edited), so a derived index over them
    /// is as current as they are without hashing the items again.
    fn verified(&self) -> bool {
        false
    }
}

/// Items in memory.
pub struct MemItems(pub BTreeMap<String, Vec<u8>>);

impl ItemSet for MemItems {
    fn get(&self, path: &str) -> Option<Cow<'_, [u8]>> {
        self.0.get(path).map(|v| Cow::Borrowed(&v[..]))
    }
    fn paths(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }
}

/// The items of a graduated unit's bundle: every entry outside `residual/`. Stored entries are mapped, not copied.
pub struct BundleItems<'a>(pub &'a Bundle);

impl ItemSet for BundleItems<'_> {
    fn get(&self, path: &str) -> Option<Cow<'_, [u8]>> {
        if path.starts_with("residual/") {
            return None;
        }
        self.0.get(path).and_then(|e| self.0.read(e).ok())
    }
    fn paths(&self) -> Vec<String> {
        self.0.entries().iter().map(|e| e.path.clone()).filter(|p| !p.starts_with("residual/")).collect()
    }
    fn get_bytes(&self, path: &str) -> Option<ob_core::cache::Bytes> {
        if path.starts_with("residual/") {
            return None;
        }
        let e = self.0.get(path)?;
        if e.mapped()
            && let Some(map) = self.0.shared_map()
        {
            let at = e.data_offset as usize;
            return ob_core::cache::Bytes::from_map(map, at..at + e.size as usize);
        }
        self.0.read(e).ok().map(|c| ob_core::cache::Bytes::from(c.into_owned()))
    }
    fn verified(&self) -> bool {
        true
    }
}

/// A kind that can graduate. One implementation per kind page; registered in [`builtin`].
///
/// **What the implementor owes** (import.md §4.3):
/// - `decode` is deterministic: the same input gives the same items and maps, byte for byte, on every machine and
///   thread count (a base set's bundle digest is recorded; [`repair_unit`] re-derives it).
/// - `encode` and `decode` are inverse on the nodes a map calls `bytes` (Eq2); a node whose bytes the encoder cannot
///   reproduce is `patched` (few bytes) or `values` (shadow copy) or `kept`.
/// - `load_original` is the engine's parser on the original's bytes, as it runs today; `load_open` is the loader of
///   the open files. Their models hash equal (Eq1), and `load_open` is no slower (the load-speed gate times both).
pub trait Kind: Sync {
    /// The kind's name as `import.toml` records it (`cars`).
    fn name(&self) -> &'static str;
    /// REQUIRED, with no default: how many bytes of the unit's new bundle the source file `file` (one the kind's
    /// scope takes) makes, items, map and kept bytes together, before anything is written
    /// ([`estimate`], import.md §10). A kind that can work the size out cheaply answers
    /// [`estimate::Basis::Computed`]; the others call [`estimate::measured`] with factors measured on a graduated set.
    /// A kind that shares a file by chunks answers for the file as a whole; the largest answer of the unit's kinds
    /// stands.
    fn estimate(&self, unit: &str, file: &estimate::EstFile) -> estimate::Growth;
    /// The epoch ([`import::EPOCH`]) that introduced this kind or its current decoder.
    fn since_epoch(&self) -> u32;
    /// The unit version this decoder writes. Raised when the decoder or the item layout changes; sets with a lower
    /// version are re-derived ([`plan`]).
    fn version(&self) -> u32;
    /// What the kind takes of the base set: units, files and chunks ([`multi::Scope`]). Several kinds may share a
    /// unit when their scopes do not overlap (`multi` rules; [`multi::check_registry`]).
    fn scope(&self) -> multi::Scope;
    /// Whether import unit `unit` (`cars-PEUGOT`, `global`) is among the kind's units (derived from the scope).
    fn claims(&self, unit: &str) -> bool {
        self.scope().matches_unit(unit)
    }
    /// A kind that claims chunks ([`multi::Chunks::All`] / `Ids`) decodes through a session instead of
    /// [`Kind::decode`]: `input` holds the files of its scope.
    fn session<'a>(&'a self, _input: &UnitInput<'a>) -> Result<Box<dyn multi::Session + 'a>, String> {
        Err("a kind that decodes whole files".into())
    }
    /// [`Kind::decode`] for a host with plug-ins ([`multi::Scope::within`]): the host asks `plug` about every chunk
    /// first and returns its answer when it has one. Without plug-ins, the same as `decode`.
    fn decode_plugged(&self, input: &UnitInput, _plug: &dyn multi::Plug) -> Result<Decoded, String> {
        self.decode(input)
    }
    /// The kinds and versions a unit of several kinds records (empty for a unit of one kind).
    fn parts(&self) -> Vec<(&'static str, u32)> {
        Vec::new()
    }
    /// [`Kind::serves_original`] for one file of the unit.
    fn serves_original_file(&self, _path: &str) -> bool {
        self.serves_original()
    }
    /// Decodes a unit's files into items and residual nodes. A file the kind does not understand is kept whole
    /// (one `kept` node), never refused: an unknown file makes the edition `custom` but does not stop a graduation.
    ///
    /// A kind that claims chunks ([`Kind::session`]) has no use for it: its files are decoded by the unit's
    /// composite ([`multi::compose`]), which calls the sessions.
    fn decode(&self, _input: &UnitInput) -> Result<Decoded, String> {
        Err("this kind claims chunks: decode through the unit's composite (graduate::multi::compose)".into())
    }
    /// Runs the encoder over the decoded items of `node` of file `original`, appending exactly `node.size` bytes
    /// (before patches). Called for `decoded` nodes of proof `bytes` and `patched`.
    fn encode(
        &self,
        unit: &str,
        items: &dyn ItemSet,
        original: &str,
        node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String>;
    /// The item whose stored bytes are, byte for byte, what the encoder writes for `node` (a stored stream or image):
    /// a reader of the mounted set then serves that slice instead of rebuilding the file ([`piece_specs`]). None
    /// when the encoder makes the bytes.
    fn stored_item(&self, _original: &str, _node: &Node) -> Option<String> {
        None
    }
    /// The unit's model by the original's parser on `input`.
    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String>;
    /// The unit's model by the loader of the open files.
    fn load_open(&self, unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String>;
    /// Whether the game's parsers can still be served the original bytes of graduated files (rebuilt from the
    /// maps). False for kinds whose containers are compressed in the original (no compressor exists): the kind's
    /// own loader reads the open files and the layer answers nothing for those names.
    fn serves_original(&self) -> bool {
        true
    }
    /// Whether a unit of this kind stores its big file maps (over 1 MiB of text) instead of deflating them,
    /// so a rebuild that the game's loader asks for does not inflate and check them (a stream file's map is 19 MB of
    /// text). Changing it changes the unit's bundle: raise the kind's version with it.
    fn stores_big_maps(&self) -> bool {
        false
    }
    /// The cooks of a graduated unit (cooked.md; import.md §5 step 7): what a load needs besides the items, made
    /// after a graduation so no load cooks. None for a kind whose loader reads the items as they are.
    fn cook_jobs(&self, _unit: &str) -> Vec<Box<dyn crate::cooked::CookJob>> {
        Vec::new()
    }
}

/// The kinds this build can graduate. A kind's slice adds one line here.
pub fn builtin() -> Vec<&'static dyn Kind> {
    vec![
        &crate::cars::CARS,
        &crate::meshes::MESHES,
        &crate::meshes::MESH_LISTS,
        &crate::meshes::MESH_LISTS_GLOBALB,
        &crate::world::WORLD,
        &crate::roads::ROADS,
        &crate::route_paths::ROUTE_PATHS,
        &crate::track_markers::TRACK_MARKERS,
        &crate::cameras::CAMERA_TRACKS,
        &crate::lighting::LIGHTING,
        &crate::smackables::SMACKABLES,
        &crate::world_anims::WORLD_ANIMS,
        &crate::visibility::VISIBILITY,
        &crate::world_effects::WORLD_EFFECTS,
        &crate::collision::COLLISION,
        &crate::ai_tuning::AI_TUNING,
        &crate::magazines::MAGAZINES,
        &crate::textures::TEXTURES,
        &crate::textures::TEXTURES_GLOBALB,
        &crate::ui::TEXTURES_FRONTB,
        &crate::ui::UI,
        &crate::ui::UI_GLOBALB,
        &crate::audio::AUDIO,
        &crate::streams::AUDIO_STREAMS,
        &crate::movies::MOVIES,
        &crate::movies::MOVIE_TABLE,
        &crate::string_tables::STRING_TABLES,
        &crate::text_files::TEXT_FILES,
        &crate::anim::banks::ANIM_BANKS,
        &crate::anim::banks::ANIM_PARTS,
        &crate::anim::banks::ANIM_GLOBALB,
        &crate::anim::scene::SCENES,
        &crate::anim::table::SCENE_TABLE,
    ]
}

fn lay3(msg: impl Into<String>) -> Refusal {
    Refusal::new(Rule::Lay3, msg)
}

fn imp(rule: Rule, unit: &str, msg: impl Into<String>) -> Refusal {
    Refusal::new(rule, msg).in_pack(unit)
}

// ---- the stores a rebuild reads --------------------------------------------------------------------------------

/// Where maps and kept bytes of a unit's files come from.
trait Store {
    fn map(&self, original: &str) -> Result<FileMap, Refusal>;
    fn kept(&self, original: &str) -> Result<Cow<'_, [u8]>, Refusal>;
}

struct MemStore<'a>(&'a Decoded);

impl Store for MemStore<'_> {
    fn map(&self, original: &str) -> Result<FileMap, Refusal> {
        let f = self
            .0
            .files
            .iter()
            .find(|f| f.original.eq_ignore_ascii_case(original))
            .ok_or_else(|| lay3(format!("no file {original} in the unit")))?;
        Ok(file_map(f, &[0; 32], f.content_size))
    }
    fn kept(&self, original: &str) -> Result<Cow<'_, [u8]>, Refusal> {
        Ok(self
            .0
            .files
            .iter()
            .find(|f| f.original.eq_ignore_ascii_case(original))
            .map(|f| Cow::Borrowed(&f.kept[..]))
            .unwrap_or_default())
    }
}

struct BundleStore<'a>(&'a Bundle);

impl Store for BundleStore<'_> {
    fn map(&self, original: &str) -> Result<FileMap, Refusal> {
        let e = self.0.get(&map_path(original)).ok_or_else(|| lay3(format!("no file map of {original}")))?;
        let _t = ob_core::prof::span("rebuild original: map");
        let text = {
            let _r = ob_core::prof::span("rebuild original: map: read");
            self.0.read(e)?
        };
        let _p = ob_core::prof::span("rebuild original: map: parse");
        FileMap::parse(&String::from_utf8_lossy(&text)).map_err(|r| r.at_path(original))
    }
    fn kept(&self, original: &str) -> Result<Cow<'_, [u8]>, Refusal> {
        match self.0.get(&kept_path(original)) {
            Some(e) => self.0.read(e),
            None => Ok(Cow::Borrowed(&[])),
        }
    }
}

struct Rebuild<'a> {
    kind: &'a dyn Kind,
    unit: &'a str,
    items: &'a dyn ItemSet,
    store: &'a dyn Store,
    file: &'a str,
    kept: Cow<'a, [u8]>,
    depth: u32,
    /// Chunk ids whose whole chunks are written as the header and a zero body (a sparse rebuild: the reader takes
    /// those chunks from the items).
    skip: &'a [u32],
}

impl Source for Rebuild<'_> {
    fn kept(&self, _file: &str) -> Option<&[u8]> {
        Some(&self.kept)
    }
    fn encode(&self, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        if !self.skip.is_empty()
            && node.count == 1
            && node.size >= 8
            && residual::last_id(&node.path).is_some_and(|id| self.skip.contains(&id))
        {
            let id = residual::last_id(&node.path).unwrap_or(0);
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&((node.size - 8) as u32).to_le_bytes());
            out.resize(out.len() + node.size as usize - 8, 0);
            return Ok(());
        }
        // A run of several chunks (the solids of a list with the padding between them): zero, no chunk headers inside;
        // the reader that skips it never walks it (its list chunk's own header and size stay).
        if !self.skip.is_empty()
            && node.count > 1
            && residual::last_id(&node.path).is_some_and(|id| self.skip.contains(&id))
        {
            out.resize(out.len() + node.size as usize, 0);
            return Ok(());
        }
        self.kind.encode(self.unit, self.items, self.file, node, out)
    }
    fn copy_of(&self, original: &str, offset: u64, size: u64) -> Result<Vec<u8>, Refusal> {
        if self.depth > 8 {
            return Err(Refusal::new(Rule::Res5, "copy nodes nest too deeply"));
        }
        let c = rebuild_content(self.kind, self.unit, self.items, self.store, original, self.depth + 1)?;
        c.get(offset as usize..(offset + size) as usize)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| Refusal::new(Rule::Res5, format!("copies past the end of {original}")))
    }
}

fn rebuild_content(
    kind: &dyn Kind,
    unit: &str,
    items: &dyn ItemSet,
    store: &dyn Store,
    original: &str,
    depth: u32,
) -> Result<Vec<u8>, Refusal> {
    let map = store.map(original)?;
    rebuild_with_map(kind, unit, items, store, original, &map, depth, &[])
}

/// [`rebuild_content`] for a map the caller has read.
fn rebuild_with_map(
    kind: &dyn Kind,
    unit: &str,
    items: &dyn ItemSet,
    store: &dyn Store,
    original: &str,
    map: &FileMap,
    depth: u32,
    skip: &[u32],
) -> Result<Vec<u8>, Refusal> {
    let _k = ob_core::prof::span("rebuild original: kept");
    let kept = store.kept(original)?;
    map.check_kept(&kept)?;
    drop(_k);
    let _r = ob_core::prof::span("rebuild original: nodes");
    let src = Rebuild { kind, unit, items, store, file: original, kept, depth, skip };
    residual::rebuild(map, &src)
}

/// The map of a decoded file as written: the original's size and digest filled in.
fn file_map(f: &DecodedFile, sha: &[u8; 32], original_size: u64) -> FileMap {
    FileMap {
        original: f.original.clone(),
        original_size,
        original_digest: Digest::Sha256(*sha),
        container: f.container,
        content_size: f.content_size,
        content_digest: f.content_digest,
        nodes: f.nodes.clone(),
    }
}

// ---- reading a unit --------------------------------------------------------------------------------------------

/// The files of `unit` as the record lists them (in scan order) with their sizes and SHA-256.
fn unit_files<'a>(rec: &'a Record, unit: &str) -> Vec<&'a import::SourceFile> {
    rec.scan.files.iter().filter(|f| import::unit_of(&f.path) == unit).collect()
}

/// A graduated or stage-0 unit's bundle, opened.
pub(crate) fn open_unit(set: &Path, unit: &str) -> Result<Bundle, Refusal> {
    Bundle::open_index(&set.join("bundles").join(format!("{unit}.obz")), bundle::Kind::Bundle)
        .map_err(|r| r.in_pack(unit))
}

/// The original bytes of a graduated file, rebuilt from its map, residual and items. Only plain, chunk and text
/// containers give the original (the compressed ones have no compressor; the kind's loader reads the items).
pub fn rebuild_original(kind: &dyn Kind, unit: &str, bundle: &Bundle, original: &str) -> Result<Vec<u8>, Refusal> {
    let _t = ob_core::prof::span("rebuild original");
    let items = BundleItems(bundle);
    let store = BundleStore(bundle);
    let map = store.map(original)?;
    if !map.container.content_is_original() {
        return Err(lay3(format!("{original} is stored decoded; the original's compressed bytes are not rebuilt"))
            .in_pack(unit));
    }
    let out = rebuild_with_map(kind, unit, &items, &store, original, &map, 0, &[])?;
    let _c = ob_core::prof::span("rebuild original: check");
    residual::check_content(&map, &out).map_err(|r| r.in_pack(unit))?;
    Ok(out)
}

/// [`rebuild_original`] for the reader of a mounted set: the same bytes, checked for size and the map's content digest
/// ([`residual::check_content_mounted`]) without the SHA-256 pass over the original (made when the unit was graduated).
pub fn rebuild_mounted(kind: &dyn Kind, unit: &str, bundle: &Bundle, original: &str) -> Result<Vec<u8>, Refusal> {
    let _t = ob_core::prof::span("rebuild original");
    let items = BundleItems(bundle);
    let store = BundleStore(bundle);
    let map = store.map(original)?;
    if !map.container.content_is_original() {
        return Err(lay3(format!("{original} is stored decoded; the original's compressed bytes are not rebuilt"))
            .in_pack(unit));
    }
    let out = rebuild_with_map(kind, unit, &items, &store, original, &map, 0, &[])?;
    let _c = ob_core::prof::span("rebuild original: check");
    residual::check_content_mounted(&map, &out).map_err(|r| r.in_pack(unit))?;
    Ok(out)
}

/// One part of a file made of stored items ([`piece_specs`]).
pub enum PieceSpec {
    Bytes(Vec<u8>),
    /// The stored bytes of this item.
    Item(String),
    Fill(u64, u8),
}

/// The file `original` as parts, with no rebuild: kept and shadow bytes, fills, and items whose stored bytes are what
/// the encoder writes ([`Kind::stored_item`]). Err for a file with any other node (it is rebuilt instead).
pub fn piece_specs(kind: &dyn Kind, bundle: &Bundle, original: &str) -> Result<Vec<PieceSpec>, Refusal> {
    let store = BundleStore(bundle);
    let map = store.map(original)?;
    if !map.container.content_is_original() {
        return Err(lay3(format!("{original} is stored decoded")));
    }
    let kept = store.kept(original)?;
    map.check_kept(&kept)?;
    let mut out = Vec::new();
    for n in &map.nodes {
        let bad = |m: &str| lay3(format!("{original}: node {} {m}", n.path));
        match n.fate {
            Fate::Fill if !n.chunk => out.push(PieceSpec::Fill(n.size, n.fill)),
            Fate::Kept => {
                let k = n.kept.as_ref().ok_or_else(|| bad("has no kept range"))?;
                out.push(PieceSpec::Bytes(k.slice(&kept).ok_or_else(|| bad("lies outside the kept file"))?.to_vec()));
            }
            Fate::Decoded if n.proof == Some(Proof::Values) => {
                let k = n.kept.as_ref().ok_or_else(|| bad("has no kept range"))?;
                out.push(PieceSpec::Bytes(k.slice(&kept).ok_or_else(|| bad("lies outside the kept file"))?.to_vec()));
            }
            Fate::Decoded if n.patch.is_none() => {
                out.push(PieceSpec::Item(kind.stored_item(original, n).ok_or_else(|| bad("is made by the encoder"))?));
            }
            _ => return Err(bad("is not a stored part")),
        }
    }
    Ok(out)
}

/// [`rebuild_original`] for a reader of a mounted set: the same bytes without the digests of [`residual::check_content`]
/// (the set's bundles were verified when it was mounted, and the proof was made when the unit was graduated; the
/// reader's two SHA-256 passes over the file are left out). Only the file's size is checked.
pub fn rebuild_open(kind: &dyn Kind, unit: &str, bundle: &Bundle, original: &str) -> Result<Vec<u8>, Refusal> {
    let (items, store) = (BundleItems(bundle), BundleStore(bundle));
    let map = store.map(original)?;
    if !map.container.content_is_original() {
        return Err(lay3(format!("{original} is stored decoded; the original's compressed bytes are not rebuilt"))
            .in_pack(unit));
    }
    let out = rebuild_with_map(kind, unit, &items, &store, original, &map, 0, &[])?;
    if out.len() as u64 != map.content_size {
        return Err(Refusal::new(
            Rule::Res3,
            format!("rebuilt {} bytes, the map says {}", out.len(), map.content_size),
        )
        .at_path(&map.original)
        .in_pack(unit));
    }
    Ok(out)
}

/// [`rebuild_original`] without the bodies of the whole chunks of the ids `skip` (header kept, body zero) and
/// without the content check: for a reader that takes those chunks from the items ([`ob_core::game_fs::sparse`]).
/// Copies of other files are not rebuilt this way.
pub fn rebuild_sparse(
    kind: &dyn Kind,
    unit: &str,
    bundle: &Bundle,
    original: &str,
    skip: &[u32],
) -> Result<Vec<u8>, Refusal> {
    let _t = ob_core::prof::span("rebuild sparse");
    let items = BundleItems(bundle);
    let store = BundleStore(bundle);
    let map = store.map(original)?;
    if !map.container.content_is_original() {
        return Err(lay3(format!("{original} is stored decoded; the original's compressed bytes are not rebuilt"))
            .in_pack(unit));
    }
    rebuild_with_map(kind, unit, &items, &store, original, &map, 0, skip)
}

// ---- graduating one unit ---------------------------------------------------------------------------------------

/// What a unit's graduation produced, ready to commit.
pub struct Prepared {
    pub unit: String,
    pub kind: &'static str,
    pub version: u32,
    /// Every kind and version of a unit of several kinds; empty for one.
    pub parts: Vec<(&'static str, u32)>,
    pub new_bundle: PathBuf,
    pub size: u64,
    pub digest: Digest,
    pub model: Digest,
    pub items: usize,
    pub counts: ProofCounts,
    pub kept_bytes: u64,
    pub shadow_bytes: u64,
}

/// The size over which a file map is stored in the bundle instead of deflated.
const BIG_MAP: usize = 1 << 20;

fn check_decoded(kind: &dyn Kind, input: &UnitInput, d: &Decoded) -> Result<(), Refusal> {
    let unit = input.unit;
    let mut seen = std::collections::HashSet::new();
    for it in &d.items {
        crate::names::logical_path(&it.path, false).map_err(|r| r.in_pack(unit))?;
        if it.path.starts_with("residual/") {
            return Err(imp(Rule::Imp3, unit, format!("item {} is under residual/", it.path)));
        }
        if !seen.insert(it.path.to_ascii_lowercase()) {
            return Err(imp(Rule::Imp3, unit, format!("item {} twice", it.path)));
        }
    }
    if d.files.len() != input.files.len() {
        return Err(imp(
            Rule::Imp4,
            unit,
            format!("the kind {} decoded {} files of {}", kind.name(), d.files.len(), input.files.len()),
        ));
    }
    for (f, i) in d.files.iter().zip(&input.files) {
        if f.original != i.path {
            return Err(imp(Rule::Imp4, unit, format!("file {} decoded where {} was expected", f.original, i.path)));
        }
    }
    Ok(())
}

/// Decodes, proves and writes one unit's new bundle beside the old (`<unit>.obz.new`). Nothing is replaced. On a
/// failed proof the new file is removed and the refusal returned (`IMP.3`: Eq1, `IMP.4`: the rebuild).
pub fn prepare(
    kind: &dyn Kind,
    input: &UnitInput,
    set: &Path,
    progress: Progress,
) -> Result<Prepared, Refusal> {
    let unit = input.unit;
    let dec = kind.decode(input).map_err(|m| imp(Rule::Imp3, unit, format!("{} cannot decode: {m}", kind.name())))?;
    check_decoded(kind, input, &dec)?;
    for f in &dec.files {
        let map = file_map(f, &[0; 32], f.content_size);
        map.validate().map_err(|r| r.in_pack(unit))?;
        map.check_kept(&f.kept).map_err(|r| r.in_pack(unit))?;
    }
    let items = MemItems(dec.items.iter().map(|i| (i.path.clone(), i.bytes.clone())).collect());

    // Eq1 on memory: the original's parser on the input against the loader of the items.
    let orig = kind.load_original(input).map_err(|m| imp(Rule::Imp3, unit, format!("the original's parser: {m}")))?;
    let open =
        kind.load_open(unit, &items).map_err(|m| imp(Rule::Imp3, unit, format!("the loader of the items: {m}")))?;
    let (ho, hn) = (orig.hash(), open.hash());
    if ho != hn {
        return Err(imp(
            Rule::Imp3,
            unit,
            format!("the model read from the open files differs from the original's ({hn}, expected {ho})"),
        ));
    }
    drop((orig, open));

    // The rebuild invariant on memory.
    let store = MemStore(&dec);
    for (f, i) in dec.files.iter().zip(&input.files) {
        check_rebuild(kind, unit, &items, &store, f, i, input.form)?;
    }

    // Write the bundle beside the old one.
    let mut maps: Vec<(String, String)> = Vec::new();
    let mut counts = ProofCounts::default();
    let (mut kept_bytes, mut shadow_bytes) = (0, 0);
    for (f, i) in dec.files.iter().zip(&input.files) {
        let map = file_map(f, &i.sha256, i.original_size);
        let (k, s) = map.kept_bytes();
        kept_bytes += k;
        shadow_bytes += s;
        counts.add(map.counts());
        maps.push((map_path(&f.original), map.render()));
    }
    let mut w = Writer::new(bundle::Kind::Bundle);
    for it in &dec.items {
        w.add(&it.path, &it.bytes[..], if it.stored { Method::Stored } else { Method::Deflated })
            .map_err(|r| r.in_pack(unit))?;
    }
    for (p, t) in &maps {
        // A big map (a stream file's: 19 MB of text in L4RA) is stored, so a rebuild neither inflates nor checks it.
        let method = if kind.stores_big_maps() && t.len() > BIG_MAP { Method::Stored } else { Method::Deflated };
        w.add(p, t.as_bytes(), method).map_err(|r| r.in_pack(unit))?;
    }
    for f in &dec.files {
        if !f.kept.is_empty() {
            w.add(&kept_path(&f.original), &f.kept[..], Method::Stored).map_err(|r| r.in_pack(unit))?;
        }
    }
    let dir = set.join("bundles");
    let new_bundle = dir.join(format!("{unit}.obz.new"));
    let (size, digest) = write_bundle(w, &new_bundle, unit)?;

    // Read it back as the game does and prove both again.
    let proved = (|| -> Result<Digest, Refusal> {
        let b = Bundle::open(&new_bundle, bundle::Kind::Bundle).map_err(|r| r.in_pack(unit))?;
        b.verify().map_err(|r| r.in_pack(unit))?;
        b.check_base_set_payloads().map_err(|r| r.in_pack(unit))?;
        let bi = BundleItems(&b);
        let open = kind.load_open(unit, &bi).map_err(|m| imp(Rule::Imp3, unit, format!("read back: {m}")))?;
        let h = open.hash();
        if h != ho {
            return Err(imp(Rule::Imp3, unit, format!("read back, the model is {h}, the original's {ho}")));
        }
        let bs = BundleStore(&b);
        for (f, i) in dec.files.iter().zip(&input.files) {
            check_rebuild(kind, unit, &bi, &bs, f, i, input.form)?;
        }
        Ok(h)
    })();
    let model = match proved {
        Ok(h) => h,
        Err(r) => {
            let _ = std::fs::remove_file(&new_bundle);
            progress(&format!("unit={unit} not graduated: {r}"));
            return Err(r);
        }
    };
    Ok(Prepared {
        unit: unit.to_string(),
        kind: kind.name(),
        version: kind.version(),
        parts: kind.parts(),
        new_bundle,
        size,
        digest,
        model,
        items: dec.items.len(),
        counts,
        kept_bytes,
        shadow_bytes,
    })
}

fn check_rebuild(
    kind: &dyn Kind,
    unit: &str,
    items: &dyn ItemSet,
    store: &dyn Store,
    f: &DecodedFile,
    i: &InputFile,
    _form: Form,
) -> Result<(), Refusal> {
    let map = store.map(&f.original)?;
    let content = rebuild_content(kind, unit, items, store, &f.original, 0).map_err(|r| {
        let mut r = r.in_pack(unit);
        if r.rule == Rule::Res3 {
            r.rule = Rule::Imp4;
        }
        r
    })?;
    residual::check_content(&FileMap { original_digest: Digest::Sha256(i.sha256), ..map.clone() }, &content)
        .map_err(|r| Refusal::new(Rule::Imp4, r.to_string()).in_pack(unit))?;
    Ok(())
}

fn write_bundle(w: Writer<'_>, target: &Path, unit: &str) -> Result<(u64, Digest), Refusal> {
    #[cfg(test)]
    if tests::FULL_AT.lock().unwrap().as_deref() == Some(unit) {
        // A disk that fills up in the middle of the file.
        let _ = std::fs::write(target, [0u8; 4096]);
        let _ = std::fs::remove_file(target);
        return Err(estimate::write_err(target, std::io::Error::from_raw_os_error(28)).in_pack(unit));
    }
    let out = std::fs::File::create(target).map_err(|e| estimate::write_err(target, e))?;
    let mut hw = import::Hashing {
        inner: std::io::BufWriter::with_capacity(1 << 20, out),
        h: xxhash_rust::xxh3::Xxh3::new(),
        n: 0,
    };
    // A failed write (a full disk included) leaves no half file.
    if let Err(r) = w.write_to(&mut hw) {
        drop(hw);
        let _ = std::fs::remove_file(target);
        return Err(r.in_pack(unit));
    }
    let size = hw.n;
    let digest = Digest::Xxh3_128(hw.h.digest128().to_be_bytes());
    let synced = hw
        .inner
        .into_inner()
        .map_err(|e| estimate::write_err(target, e.into_error()))
        .and_then(|out| out.sync_all().map_err(|e| estimate::write_err(target, e)));
    if let Err(r) = synced {
        let _ = std::fs::remove_file(target);
        return Err(r);
    }
    Ok((size, digest))
}

// ---- the record: import.toml edits and the commit --------------------------------------------------------------

const JOURNAL: &str = "graduate.journal";
const LOCK: &str = ".graduating";

struct Lock(PathBuf);

impl Lock {
    fn take(set: &Path) -> Result<Lock, Refusal> {
        let p = set.join(LOCK);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => {
                let _ = writeln!(f, "{}", std::process::id());
                Ok(Lock(p))
            }
            Err(_) => Err(lay3(format!(
                "{} is being graduated by another process (or one was killed: remove {} when none is running)",
                set.display(),
                p.display()
            ))),
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Finishes or removes what a stopped graduation left (the journal names a unit whose renames may be half done).
/// Returns whether anything was found. Called with no other process graduating the set.
pub fn recover(set: &Path) -> Result<bool, Refusal> {
    let bundles = set.join("bundles");
    let journal = set.join(JOURNAL);
    let mut found = false;
    if let Ok(text) = std::fs::read_to_string(&journal) {
        found = true;
        if let Some(unit) = text.lines().find_map(|l| l.strip_prefix("unit=")) {
            let nb = bundles.join(format!("{unit}.obz.new"));
            if nb.exists() {
                std::fs::rename(&nb, bundles.join(format!("{unit}.obz")))
                    .map_err(|e| import::io_err("cannot write", &nb, e))?;
            }
        }
        let nt = set.join("import.toml.new");
        if nt.exists() {
            std::fs::rename(&nt, set.join("import.toml")).map_err(|e| import::io_err("cannot write", &nt, e))?;
        }
        std::fs::remove_file(&journal).map_err(|e| import::io_err("cannot write", &journal, e))?;
    } else {
        // No journal: nothing was committed; what is left is an unfinished preparation.
        for p in ob_core::dir_order::read_dir(&bundles).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.extension().is_some_and(|x| x == "new") {
                found = true;
                let _ = std::fs::remove_file(&p);
            }
        }
        let nt = set.join("import.toml.new");
        if nt.exists() {
            found = true;
            let _ = std::fs::remove_file(&nt);
        }
    }
    Ok(found)
}

/// Whether a graduation is under way or was interrupted (the game does not mount such a set).
pub fn in_progress(set: &Path) -> bool {
    set.join(JOURNAL).exists() || set.join(LOCK).exists()
}

fn read_text(set: &Path) -> Result<String, Refusal> {
    let p = set.join("import.toml");
    std::fs::read_to_string(&p).map_err(|e| lay3(format!("{}: {e}", p.display())))
}

/// The text of the `[[<table>]]` block whose `name = "<name>"`: its byte range in `text` (up to the next header).
fn block_range(text: &str, table: &str, name: &str) -> Option<std::ops::Range<usize>> {
    let head = format!("\n[[{table}]]\nname = \"{name}\"\n");
    let start = text.find(&head)? + 1;
    let end = text[start + 1..].find("\n[").map_or(text.len(), |e| start + 1 + e + 1);
    Some(start..end)
}

/// `key = <value>` on its own line of `block`, replaced (or the block unchanged when the key is missing).
fn set_line(text: &mut String, range: std::ops::Range<usize>, key: &str, value: &str) -> std::ops::Range<usize> {
    let block = &text[range.clone()];
    let pat = format!("\n{key} = ");
    if let Some(at) = block.find(&pat) {
        let from = range.start + at + 1;
        let to = from + text[from..].find('\n').map_or(text.len() - from, |n| n + 1);
        let line = format!("{key} = {value}\n");
        let end = (range.end + line.len()).saturating_sub(to - from);
        text.replace_range(from..to, &line);
        return range.start..end;
    }
    range
}

/// `import.toml` with `p`'s unit recorded as graduated: its `[[unit]]` and `[[bundle]]` blocks, the residual totals
/// and the importer's epoch and version rewritten in place; nothing else in the file changes.
fn with_unit(mut text: String, p: &Prepared, version: &str) -> Result<String, Refusal> {
    let miss = |what: String| lay3(format!("import.toml has no {what}"));
    let r = block_range(&text, "unit", &p.unit).ok_or_else(|| miss(format!("unit {}", p.unit)))?;
    let files = text[r.clone()].lines().find(|l| l.starts_with("files = ")).unwrap_or("files = []").to_string();
    let parts = if p.parts.is_empty() {
        String::new()
    } else {
        let list: Vec<String> = p.parts.iter().map(|(n, v)| format!("{n}:{v}")).collect();
        format!("parts = \"{}\"\n", list.join(","))
    };
    let block = format!(
        "[[unit]]\nname = \"{}\"\nversion = {}\nkind = \"{}\"\n{parts}state = \"decoded\"\n{files}\nitems = {}\nmodel = \"{}\"\n\
         proof = {}\nkept_bytes = {}\nshadow_bytes = {}\n",
        p.unit,
        p.version,
        p.kind,
        p.items,
        p.model,
        p.counts.render(),
        p.kept_bytes,
        p.shadow_bytes
    );
    text.replace_range(r, &block);
    let r = block_range(&text, "bundle", &format!("{}.obz", p.unit))
        .ok_or_else(|| miss(format!("bundle {}.obz", p.unit)))?;
    set_line(&mut text, r, "size", &p.size.to_string());
    // The size line may have changed the block's length: find the block again.
    let r = block_range(&text, "bundle", &format!("{}.obz", p.unit))
        .ok_or_else(|| miss(format!("bundle {}.obz", p.unit)))?;
    set_line(&mut text, r, "digest", &format!("\"{}\"", p.digest));
    // [residual]: kept units keep their files whole; graduated ones record their own totals.
    let doc: toml::Table = text.parse().map_err(|e| lay3(format!("import.toml: {e}")))?;
    let files: Vec<&toml::Value> =
        doc.get("source").and_then(|s| s.get("file")).and_then(|v| v.as_array()).into_iter().flatten().collect();
    let (mut kept, mut shadow) = (0u64, 0u64);
    for u in doc.get("unit").and_then(|v| v.as_array()).into_iter().flatten() {
        let get = |k: &str| u.get(k).and_then(|v| v.as_integer()).unwrap_or(0) as u64;
        if u.get("state").and_then(|v| v.as_str()) == Some("decoded") {
            kept += get("kept_bytes");
            shadow += get("shadow_bytes");
        } else {
            let name = u.get("name").and_then(|v| v.as_str()).unwrap_or_default();
            kept += files
                .iter()
                .filter(|f| f.get("unit").and_then(|v| v.as_str()) == Some(name))
                .map(|f| f.get("size").and_then(|v| v.as_integer()).unwrap_or(0) as u64)
                .sum::<u64>();
        }
    }
    let res = text.find("\n[residual]\n").ok_or_else(|| miss("[residual]".into()))? + 1;
    let range = res..text.len();
    let range = set_line(&mut text, range, "kept_bytes", &kept.to_string());
    set_line(&mut text, range, "shadow_bytes", &shadow.to_string());
    let imp = text.find("\n[importer]\n").ok_or_else(|| miss("[importer]".into()))? + 1;
    let end = text[imp + 1..].find("\n[").map_or(text.len(), |e| imp + 1 + e + 1);
    let range = set_line(&mut text, imp..end, "epoch", &import::EPOCH.to_string());
    set_line(&mut text, range, "overbright", &format!("\"{version}\""));
    Ok(text)
}

fn commit(set: &Path, p: &Prepared, version: &str) -> Result<(), Refusal> {
    let text = with_unit(read_text(set)?, p, version)?;
    let new_toml = set.join("import.toml.new");
    std::fs::write(&new_toml, text).map_err(|e| estimate::write_err(&new_toml, e))?;
    std::fs::File::open(&new_toml)
        .and_then(|f| f.sync_all())
        .map_err(|e| import::io_err("cannot write", &new_toml, e))?;
    let journal = set.join(JOURNAL);
    ob_core::platform::fs::write_atomic(&journal, format!("unit={}\n", p.unit).as_bytes(), true)
        .map_err(|e| import::io_err("cannot write", &journal, e))?;
    recover(set)?;
    Ok(())
}

// ---- the plan and the run --------------------------------------------------------------------------------------

/// What [`plan`] says about a unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// At stage 0 and a kind claims it.
    Graduate { kind: &'static str },
    /// Graduated by an older decoder than the registered kind's.
    Regraduate { kind: &'static str, from: u32, to: u32 },
    /// Graduated, and the kind is current.
    Current { kind: &'static str },
    /// Graduated by a kind this build does not have (the set is newer than this Overbright, or from a build with
    /// other kinds): it cannot be read; `VER.4`.
    Unknown { kind: String },
    /// At stage 0 and no kind claims it: stays as it is.
    Kept,
}

/// What each unit of the set at `set` needs, in unit order.
pub fn plan(set: &Path, kinds: &[&'static dyn Kind]) -> Result<Vec<(String, Step)>, Refusal> {
    multi::check_registry(kinds)?;
    let rec = import::read_record(set)?;
    let mut out = Vec::new();
    for (unit, ur) in &rec.units {
        let ms = multi::members(kinds, unit);
        let kind = multi::compose(ms.clone());
        let step = match (ur.decoded, kind) {
            (false, Some(k)) => Step::Graduate { kind: k.name() },
            (false, None) => Step::Kept,
            (true, Some(k)) => {
                let recorded = ur.recorded();
                // A recorded kind this build lacks, or one recorded newer than registered: the set is newer.
                let newer = recorded.iter().find(|(n, v)| match kinds.iter().find(|k| k.name() == n) {
                    None => true,
                    Some(r) => *v > r.version(),
                });
                let current: Vec<(String, u32)> = ms.iter().map(|k| (k.name().to_string(), k.version())).collect();
                if let Some((n, v)) = newer {
                    Step::Unknown { kind: format!("{n} version {v}") }
                } else if recorded == current {
                    Step::Current { kind: k.name() }
                } else {
                    Step::Regraduate { kind: k.name(), from: ur.version, to: k.version() }
                }
            }
            (true, None) => Step::Unknown { kind: ur.kind.clone().unwrap_or_default() },
        };
        out.push((unit.clone(), step));
    }
    Ok(out)
}

/// Options of [`graduate`].
pub struct GradOptions<'a> {
    pub kinds: Vec<&'static dyn Kind>,
    /// Only these kinds (names); empty = every registered kind.
    pub only_kinds: Vec<String>,
    /// Only these units; empty = every unit the kinds claim.
    pub only_units: Vec<String>,
    pub threads: usize,
    pub free_space: fn(&Path) -> Option<u64>,
    pub version: String,
    pub stop: Option<&'a std::sync::atomic::AtomicBool>,
}

impl Default for GradOptions<'_> {
    fn default() -> Self {
        GradOptions {
            kinds: builtin(),
            only_kinds: Vec::new(),
            only_units: Vec::new(),
            threads: std::thread::available_parallelism().map_or(2, |n| n.get()).min(4),
            free_space: ob_core::platform::fs::free_space,
            version: env!("CARGO_PKG_VERSION").to_string(),
            stop: None,
        }
    }
}

/// What a run did.
#[derive(Debug, Default)]
pub struct Report {
    pub graduated: Vec<String>,
    /// Units whose proof failed: left as they were, with the refusal.
    pub failed: Vec<(String, Refusal)>,
    pub skipped: usize,
}

/// The input of `unit` for a kind: kept bytes of a stage-0 unit, or the rebuilt content of a graduated one.
fn read_input<'a>(
    rec: &'a Record,
    unit: &'a str,
    b: &'a Bundle,
    graduated: Option<&'a dyn Kind>,
    verify: bool,
) -> Result<UnitInput<'a>, Refusal> {
    let mut files = Vec::new();
    for f in unit_files(rec, unit) {
        let sha = f.sha256.unwrap_or_default();
        let bytes: Cow<'a, [u8]> = match graduated {
            None => {
                let e = b
                    .get(&kept_path(&f.path))
                    .ok_or_else(|| lay3(format!("{unit}.obz has no kept copy of {}", f.path)).in_pack(unit))?;
                b.read(e)?
            }
            Some(k) => {
                let items = BundleItems(b);
                let store = BundleStore(b);
                Cow::Owned(rebuild_content(k, unit, &items, &store, &f.path, 0).map_err(|r| r.in_pack(unit))?)
            }
        };
        if verify && graduated.is_none() && Alg::Sha256.of(&bytes) != Digest::Sha256(sha) {
            return Err(
                Refusal::new(Rule::Imp4, format!("the kept copy of {} differs from the record", f.path)).in_pack(unit)
            );
        }
        files.push(InputFile { path: &f.path, bytes, original_size: f.size, sha256: sha });
    }
    Ok(UnitInput { unit, form: if graduated.is_some() { Form::Content } else { Form::Original }, files })
}

/// Graduates the units [`plan`] marks `Graduate` or `Regraduate` (limited by the options). Decoding and proving run
/// on several threads; commits are one at a time. Units whose proof fails stay as they were.
pub fn graduate(set: &Path, opt: &GradOptions, progress: Progress) -> Result<Report, Refusal> {
    let _lock = Lock::take(set)?;
    recover(set)?;
    let rec = import::read_record(set)?;
    let steps = plan(set, &opt.kinds)?;
    let mut todo: Vec<(String, &'static dyn Kind, bool)> = Vec::new();
    let mut report = Report::default();
    for (unit, step) in steps {
        let (name, regrad) = match step {
            Step::Graduate { kind } => (kind, false),
            Step::Regraduate { kind, .. } => (kind, true),
            Step::Unknown { kind } => {
                return Err(Refusal::new(Rule::Ver4, format!("graduated by {kind:?}, which this build does not know"))
                    .in_pack(&unit));
            }
            _ => {
                report.skipped += 1;
                continue;
            }
        };
        if (!opt.only_kinds.is_empty() && !name.split('+').any(|n| opt.only_kinds.iter().any(|k| k == n)))
            || (!opt.only_units.is_empty() && !opt.only_units.contains(&unit))
        {
            report.skipped += 1;
            continue;
        }
        let kind = multi::compose(multi::members(&opt.kinds, &unit)).expect("planned from the list");
        todo.push((unit, kind, regrad));
    }
    // Space (import.md §10): the estimate of the units to do, before anything is written.
    let est_in: Vec<(String, Vec<&'static dyn Kind>)> =
        todo.iter().map(|(u, ..)| (u.clone(), multi::members(&opt.kinds, u))).collect();
    let threads = opt.threads.max(1);
    let est = estimate::estimate_units(&rec, &est_in, threads)?;
    progress(&format!("space_needed={}", est.peak));
    progress(&format!("estimate_growth={} estimate_new={} basis={:?}", est.growth, est.new, est.basis));
    if let Some(free) = (opt.free_space)(set)
        && free < est.peak
    {
        return Err(estimate::no_space("graduating", est.peak, free, set));
    }
    // (new, old) per unit in `todo` order, for the checks while it runs.
    let sizes: Vec<(u64, u64)> = est.units.iter().map(|u| (u.new, u.old)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let state: Mutex<(Vec<String>, Vec<(String, Refusal)>)> = Mutex::new((Vec::new(), Vec::new()));
    let commit_lock = Mutex::new(());
    let fatal: Mutex<Option<Refusal>> = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..opt.threads.max(1) {
            s.spawn(|| {
                loop {
                    if fatal.lock().unwrap().is_some()
                        || opt.stop.is_some_and(|f| f.load(std::sync::atomic::Ordering::Relaxed))
                    {
                        break;
                    }
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((unit, kind, regrad)) = todo.get(i) else { break };
                    let result = (|| -> Result<Option<Prepared>, Refusal> {
                        // Again before each unit: the disk may have filled meanwhile, or the estimate was low.
                        if let Some(free) = (opt.free_space)(set)
                            && free < sizes[i].0 + (1 << 20)
                        {
                            return Err(estimate::no_space(&format!("graduating {unit}"), sizes[i].0 + (1 << 20), free, set));
                        }
                        let b = open_unit(set, unit)?;
                        let input = read_input(&rec, unit, &b, regrad.then_some(*kind), true)?;
                        // Sizes of the originals: the record's.
                        let p = prepare(*kind, &input, set, progress);
                        drop(input);
                        drop(b);
                        p.map(Some)
                    })();
                    match result {
                        Ok(Some(p)) => {
                            let _g = commit_lock.lock().unwrap();
                            // The record is rewritten whole beside the old one: room for it, or this unit stays as it
                            // was (its new bundle is removed) and the run stops.
                            let record = std::fs::metadata(set.join("import.toml")).map_or(0, |m| m.len());
                            let room = (opt.free_space)(set).is_none_or(|f| f >= 2 * record + (1 << 20));
                            if !room {
                                let _ = std::fs::remove_file(&p.new_bundle);
                                let free = (opt.free_space)(set).unwrap_or(0);
                                *fatal.lock().unwrap() =
                                    Some(estimate::no_space("committing the record", 2 * record + (1 << 20), free, set));
                                continue;
                            }
                            match commit(set, &p, &opt.version) {
                                Ok(()) => {
                                    progress(&format!("unit={unit} graduated"));
                                    state.lock().unwrap().0.push(unit.clone());
                                    // The rest must still fit: what is not yet started, with the old copies of the
                                    // units that will be in flight.
                                    let started = next.load(std::sync::atomic::Ordering::Relaxed).min(todo.len());
                                    let mut rest: Vec<(u64, u64)> = sizes[started..].to_vec();
                                    let growth: u64 = rest.iter().map(|&(n, o)| n.saturating_sub(o)).sum();
                                    rest.sort_unstable_by(|a, b| b.1.cmp(&a.1));
                                    let need = growth + rest.iter().take(threads).map(|r| r.1).sum::<u64>() + (1 << 20);
                                    if !rest.is_empty()
                                        && let Some(free) = (opt.free_space)(set)
                                        && free < need
                                    {
                                        let mut r = estimate::no_space("the rest of the graduation", need, free, set);
                                        r.message.push_str(&format!(
                                            "; {} of {} units are done and stay usable, the others are as they were",
                                            state.lock().unwrap().0.len(),
                                            todo.len()
                                        ));
                                        *fatal.lock().unwrap() = Some(r);
                                    }
                                }
                                Err(r) => {
                                    *fatal.lock().unwrap() = Some(r);
                                }
                            }
                        }
                        Ok(None) => {}
                        // A full disk stops the run (the unit is as it was, no half file); a failed proof only the unit.
                        Err(r) if r.rule == Rule::Imp2 => {
                            progress(&format!("unit={unit} stopped: {r}"));
                            let mut r = r;
                            r.message.push_str(&format!(
                                "; {} of {} units are done and stay usable, the others are as they were",
                                state.lock().unwrap().0.len(),
                                todo.len()
                            ));
                            let mut f = fatal.lock().unwrap();
                            if f.is_none() {
                                *f = Some(r);
                            }
                        }
                        Err(r) => {
                            progress(&format!("unit={unit} failed: {r}"));
                            state.lock().unwrap().1.push((unit.clone(), r));
                        }
                    }
                }
            });
        }
    });
    if let Some(r) = fatal.into_inner().unwrap() {
        // Whatever a stopped worker left beside the bundles goes; a journalled commit is finished.
        let _ = recover(set);
        return Err(r);
    }
    let (g, f) = state.into_inner().unwrap();
    report.graduated = g;
    report.graduated.sort();
    report.failed = f;
    report.failed.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(report)
}

// ---- the load-speed gate's run -----------------------------------------------------------------------------------

/// One timed load of a unit, as the load-speed gate runs it (`overbright-import bench-unit`, loadgate.sh scene `unit`).
#[derive(Debug)]
pub struct UnitRun {
    pub set_id: String,
    pub kind: &'static str,
    /// Whether the unit was read from open files (graduated) or by the original's parser on the kept bytes.
    pub open_files: bool,
    /// Opening the unit's bundle.
    pub open: std::time::Duration,
    /// Reading the files into the kind's model: the parser on the kept bytes, or the loader of the items.
    pub load: std::time::Duration,
    /// The model's Eq1 hash (not part of the timed load): the same on both sides of a graduation.
    pub model: Digest,
}

/// Loads `unit` of the set once, warm or cold as the caller made the OS cache, and times the stages. Nothing is
/// verified or hashed inside the timed part: the digest of the bundle, the kept files' SHA-256 and the model's hash
/// are the proof's job (the mount stamps the bundle digests; [`graduate`] proved Eq1).
pub fn bench_unit(set: &Path, unit: &str, kinds: &[&'static dyn Kind]) -> Result<UnitRun, Refusal> {
    let rec = import::read_record(set)?;
    let ur = rec.units.get(unit).ok_or_else(|| lay3(format!("{} has no unit {unit}", set.display())))?;
    let kind = if ur.decoded {
        multi::compose_recorded(kinds, ur, unit)?
    } else {
        multi::compose(multi::members(kinds, unit)).ok_or_else(|| lay3(format!("no kind for unit {unit}")))?
    };
    let t0 = std::time::Instant::now();
    // As the game's mount holds a verified bundle (stamped: no digest, no per-entry checks): shared, so the loaders
    // may hand out slices of the map.
    let b = Bundle::open_shared_trusted(&set.join("bundles").join(format!("{unit}.obz")), bundle::Kind::Bundle)
        .map_err(|r| r.in_pack(unit))?;
    let t1 = std::time::Instant::now();
    let model = if ur.decoded {
        kind.load_open(unit, &BundleItems(&b))
    } else {
        let input = read_input(&rec, unit, &b, None, false)?;
        kind.load_original(&input)
    }
    .map_err(|m| imp(Rule::Imp3, unit, m))?;
    let t2 = std::time::Instant::now();
    let model = std::hint::black_box(model).hash();
    Ok(UnitRun { set_id: rec.id, kind: kind.name(), open_files: ur.decoded, open: t1 - t0, load: t2 - t1, model })
}

// ---- verify and repair ------------------------------------------------------------------------------------------

/// Re-checks a graduated unit: size and digest as recorded, CRCs, the base-set payload rule, every map, every
/// file's rebuild against its content digest, and Eq1 against the recorded model hash.
pub fn verify_unit(set: &Path, rec: &Record, unit: &str, kinds: &[&'static dyn Kind]) -> Result<(), Refusal> {
    let ur = rec.units.get(unit).ok_or_else(|| lay3(format!("no unit {unit}")))?;
    let kind = &multi::compose_recorded(kinds, ur, unit)?;
    let path = set.join("bundles").join(format!("{unit}.obz"));
    let b = Bundle::open(&path, bundle::Kind::Bundle).map_err(|r| r.in_pack(unit))?;
    if let Some(&(size, d)) = rec.bundles.get(unit) {
        let got = (b.bytes().len() as u64, b.digest());
        if got != (size, d) {
            return Err(lay3(format!(
                "{} is {} bytes, {}; the record says {size} bytes, {d}",
                path.display(),
                got.0,
                got.1
            ))
            .in_pack(unit));
        }
    }
    b.verify().map_err(|r| r.in_pack(unit))?;
    b.check_base_set_payloads().map_err(|r| r.in_pack(unit))?;
    let (items, store) = (BundleItems(&b), BundleStore(&b));
    let files = unit_files(rec, unit);
    let mut maps = Vec::new();
    for f in &files {
        let map = store.map(&f.path)?;
        map.validate().map_err(|r| r.in_pack(unit))?;
        if map.original_digest != Digest::Sha256(f.sha256.unwrap_or_default()) || map.original_size != f.size {
            return Err(Refusal::new(
                Rule::Imp4,
                format!("the file map of {} names another file than the record", f.path),
            )
            .in_pack(unit));
        }
        let content = rebuild_content(*kind, unit, &items, &store, &f.path, 0).map_err(|r| r.in_pack(unit))?;
        residual::check_content(&map, &content).map_err(|r| Refusal::new(Rule::Imp4, r.to_string()).in_pack(unit))?;
        maps.push(map);
    }
    residual::check_copies(&maps.iter().collect::<Vec<_>>()).map_err(|r| r.in_pack(unit))?;
    let model = kind.load_open(unit, &items).map_err(|m| imp(Rule::Imp3, unit, m))?.hash();
    if Some(model) != ur.model {
        return Err(imp(
            Rule::Imp3,
            unit,
            format!("the model read from the open files is {model}, the record says {:?}", ur.model),
        ));
    }
    Ok(())
}

/// Re-derives a damaged graduated unit from the game folder: the same files must be there (the record's
/// SHA-256), the stage-0 copy is made in memory, the kind decodes it again, and the bundle that results must be
/// the recorded one, byte for byte (the decoder is deterministic). Otherwise the unit is left as it is.
pub fn repair_unit(
    set: &Path,
    game: &Path,
    rec: &Record,
    unit: &str,
    kinds: &[&'static dyn Kind],
    progress: Progress,
) -> Result<(), Refusal> {
    let ur = rec.units.get(unit).ok_or_else(|| lay3(format!("no unit {unit}")))?;
    let kind = multi::compose_recorded(kinds, ur, unit)?;
    let _lock = Lock::take(set)?;
    recover(set)?;
    let mut owned: Vec<(String, Vec<u8>, [u8; 32])> = Vec::new();
    for f in unit_files(rec, unit) {
        let p = ob_core::game_fs::find(game, &f.path.to_ascii_uppercase())
            .ok_or_else(|| lay3(format!("{} is not in {}", f.path, game.display())).in_pack(unit))?;
        let bytes = std::fs::read(&p).map_err(|e| import::io_err("cannot read", &p, e))?;
        let sha = Alg::Sha256.of(&bytes);
        if Some(sha) != f.sha256.map(Digest::Sha256) {
            return Err(lay3(format!(
                "{} no longer holds the file {} this base set was imported from",
                game.display(),
                f.path
            ))
            .in_pack(unit));
        }
        owned.push((f.path.clone(), bytes, f.sha256.unwrap_or_default()));
    }
    let input = UnitInput {
        unit,
        form: Form::Original,
        files: owned
            .iter()
            .map(|(p, b, s)| InputFile {
                path: p,
                bytes: Cow::Borrowed(&b[..]),
                original_size: b.len() as u64,
                sha256: *s,
            })
            .collect(),
    };
    let p = prepare(kind, &input, set, progress)?;
    let recorded = rec.bundles.get(unit).copied();
    if recorded != Some((p.size, p.digest)) {
        let _ = std::fs::remove_file(&p.new_bundle);
        return Err(lay3(format!(
            "the unit re-derived from the game folder is {} bytes, {}; the record says {recorded:?} (the decoder changed: graduate again)",
            p.size, p.digest
        ))
        .in_pack(unit));
    }
    let target = set.join("bundles").join(format!("{unit}.obz"));
    ob_core::platform::fs::rename_replace(&p.new_bundle, &target)
        .map_err(|e| import::io_err("cannot write", &target, e))?;
    Ok(())
}

#[cfg(test)]
mod tests;
