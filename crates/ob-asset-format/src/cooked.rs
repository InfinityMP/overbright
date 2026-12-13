//! The cooked form (docs/modding/asset-format/cooked.md): the merged, decoded model of one cook unit in a flat
//! encoding, derived from the source form, rebuildable, never shared.
//!
//! - [`CookedFile`] / [`encode`]: the framing of cooked.md §5 (format 3): the header (kind, target, layout hash, cooker
//!   version, the **trace** of what the cook looked up, the sources external references point into, a description of
//!   each section's layout) and the sections, each at a multiple of 256. Encoding is deterministic, so decoding and
//!   encoding again gives the same bytes (`encode(parse(b)) == b`).
//! - [`LayerView`] / [`Recorder`]: a cook reads the layer stack only through a recording handle; the lookups and the
//!   answers it got are the entry's key (cooked.md §3). An entry is a hit when every recorded lookup still gives the
//!   same answer and the target, layout hash and cooker version match; nothing else is part of the key.
//! - [`Cook`] / [`CookedStore`]: a kind's cook of one unit and the folder the entries live in. A hit parses nothing
//!   beyond the model's flat decode; a miss cooks and writes the entry through a temporary file renamed into place.
//! - [`CookJob`] / [`cook_set`]: the cook step after an import or a graduation (import.md §5 step 7), so the first
//!   start after it never cooks on the load path.
//! - [`ExtRef`]: a 24-byte external reference to a range of a stored bundle entry (cooked.md §5.1).
//!
//! A cooked file is never migrated and never a compatibility promise: a reader that does not fully understand one
//! treats it as a miss (cooked.md §6).

use crate::digest::{Alg, Digest};
use ob_core::cache::{Persist, Reader, Writer};
use std::borrow::Cow;
use std::cell::RefCell;
use std::path::{Path, PathBuf};


pub const MAGIC: &[u8; 8] = b"NFSU2CCH";
/// The framing's format number (format 2 is the engine's own cache, ob-core `cache::format`).
pub const FORMAT: u32 = 3;
/// Sections start at multiples of this (cooked.md §5).
pub const SECTION_ALIGN: usize = 256;
/// Bytes covered by one section hash.
pub const HASH_CHUNK: usize = 4 << 20;
/// Bytes before the header: magic, format, header length, header hash.
pub const FRAME_LEN: usize = 8 + 4 + 8 + 8;

/// The target a unit is cooked for (cooked.md §1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Desktop,
    Web,
    WebNoBc,
}

impl Target {
    pub const fn name(self) -> &'static str {
        match self {
            Target::Desktop => "desktop",
            Target::Web => "web",
            Target::WebNoBc => "web-nobc",
        }
    }
}

/// A stored type's layout (cooked.md §4): its description is hashed into the entry's layout hash, so a change of a
/// stored type makes the old entries misses without a version number to forget. Declare one with [`cooked_type!`].
pub trait Layout {
    /// `Name{field:Type,…}` as written in the source.
    const DESC: &'static str;
}

/// The layout hash of a set of descriptions: XXH3-64 over them, in order, each ended by a NUL.
pub fn layout_hash(descs: &[(&str, &str)]) -> u64 {
    let mut b = Vec::new();
    for (name, text) in descs {
        b.extend_from_slice(name.as_bytes());
        b.push(0);
        b.extend_from_slice(text.as_bytes());
        b.push(0);
    }
    xxhash_rust::xxh3::xxh3_64(&b)
}

/// A struct stored in a model entry: the type, its [`Persist`] (field by field in declaration order) and its
/// [`Layout`] description from one field list, so the three cannot drift apart.
///
/// ```
/// ob_asset_format::cooked_type! {
///     pub struct Car { pub id: u32, pub name: String }
/// }
/// ```
#[macro_export]
macro_rules! cooked_type {
    ($(#[$m:meta])* $v:vis struct $name:ident { $($fv:vis $f:ident : $t:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Debug, PartialEq)]
        $v struct $name { $($fv $f: $t),* }
        impl ::ob_core::cache::Persist for $name {
            fn put(&self, w: &mut ::ob_core::cache::Writer) {
                $( ::ob_core::cache::Persist::put(&self.$f, w); )*
            }
            fn get(r: &mut ::ob_core::cache::Reader) -> ::ob_core::cache::Got<Self> {
                Ok(Self { $( $f: ::ob_core::cache::Persist::get(r)?, )* })
            }
        }
        impl $crate::cooked::Layout for $name {
            const DESC: &'static str = concat!(stringify!($name), "{", $(stringify!($f), ":", stringify!($t), ","),*, "}");
        }
    };
}

// ---- the header ------------------------------------------------------------------------------------------------

/// One pack's contribution to a merged lookup: its id and the digest of the file it gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contrib {
    pub pack: String,
    pub digest: String,
}
ob_core::persist!(Contrib { pack, digest });

/// What the cook looked up and what it got: the ordered contributions (bottom first), or not found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lookup {
    pub path: String,
    pub found: bool,
    pub contrib: Vec<Contrib>,
}
ob_core::persist!(Lookup { path, found, contrib });

/// A directory listing a layer gave: the digest of the names it holds there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub dir: String,
    pub pack: String,
    pub names: String,
}
ob_core::persist!(Listing { dir, pack, names });

/// A source an [`ExtRef`] points into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtBundle {
    /// 0 a stored bundle entry's file, 1 a file of a folder-form pack, 2 an original file of a linked set.
    pub sort: u32,
    pub pack: String,
    pub name: String,
    pub size: u64,
    pub digest: String,
}
ob_core::persist!(ExtBundle { sort, pack, name, size, digest });

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutText {
    pub section: String,
    pub text: String,
}
ob_core::persist!(LayoutText { section, text });

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionEntry {
    pub name: String,
    pub offset: u64,
    pub len: u64,
    /// XXH3-64 per [`HASH_CHUNK`].
    pub hashes: Vec<u64>,
}
ob_core::persist!(SectionEntry { name, offset, len, hashes });

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// `model/<unit>` or `prepared/<unit>`.
    pub kind: String,
    pub target: String,
    /// The build id of a prepared entry; 0 for a model entry.
    pub build: u64,
    /// The layout hash of a model entry; 0 for a prepared one.
    pub layout: u64,
    pub cooker: u32,
    /// For tools only: the stack the entry was cooked with, bottom first (not part of the key).
    pub stack: Vec<String>,
    pub lookups: Vec<Lookup>,
    pub listings: Vec<Listing>,
    pub bundles: Vec<ExtBundle>,
    pub layouts: Vec<LayoutText>,
    pub sections: Vec<SectionEntry>,
}
ob_core::persist!(Header { kind, target, build, layout, cooker, stack, lookups, listings, bundles, layouts, sections });

/// Why a cooked file is not used: always "rebuild from source" (cooked.md §6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Miss {
    /// No file, or not a cooked file, or a format other than [`FORMAT`].
    NotCooked(String),
    /// The header or a section does not match its hash, or a section lies outside the file.
    Corrupt(String),
    /// The entry is another unit's, target's, layout's or cooker's.
    Other(&'static str),
    /// A recorded lookup now gives another answer (the path).
    Stale(String),
}

impl std::fmt::Display for Miss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Miss::NotCooked(m) => write!(f, "not a cooked file: {m}"),
            Miss::Corrupt(m) => write!(f, "damaged: {m}"),
            Miss::Other(m) => write!(f, "{m}"),
            Miss::Stale(p) => write!(f, "{p} changed"),
        }
    }
}

// ---- the framing -----------------------------------------------------------------------------------------------

fn align_up(n: usize) -> usize {
    n.next_multiple_of(SECTION_ALIGN)
}

/// Writes a cooked file: `header` with its `sections` table filled in from `sections` (offsets, lengths, hashes),
/// then the sections. The same input always gives the same bytes.
pub fn encode(mut header: Header, sections: &[(&str, &[u8])]) -> Vec<u8> {
    header.sections = sections
        .iter()
        .map(|(name, data)| SectionEntry {
            name: (*name).to_string(),
            offset: 0,
            len: data.len() as u64,
            hashes: data.chunks(HASH_CHUNK).map(xxhash_rust::xxh3::xxh3_64).collect(),
        })
        .collect();
    // The offsets are fixed-width numbers: their values do not change the header's length.
    let header_len = {
        let mut w = Writer::default();
        header.put(&mut w);
        w.buf.len()
    };
    let mut at = align_up(FRAME_LEN + header_len);
    for (e, (_, data)) in header.sections.iter_mut().zip(sections) {
        e.offset = at as u64;
        at = align_up(at + data.len());
    }
    let mut w = Writer::default();
    header.put(&mut w);
    debug_assert_eq!(w.buf.len(), header_len);
    let mut out = Vec::with_capacity(at);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&FORMAT.to_le_bytes());
    out.extend_from_slice(&(w.buf.len() as u64).to_le_bytes());
    out.extend_from_slice(&xxhash_rust::xxh3::xxh3_64(&w.buf).to_le_bytes());
    out.extend_from_slice(&w.buf);
    for (e, (_, data)) in header.sections.iter().zip(sections) {
        out.resize(e.offset as usize, 0);
        out.extend_from_slice(data);
    }
    out
}

/// A cooked file's bytes with its header read (the sections are slices of `data`, nothing copied).
pub struct CookedFile<'a> {
    pub header: Header,
    data: &'a [u8],
}

impl<'a> CookedFile<'a> {
    /// Reads the framing and the header; checks the header's hash and that every section lies inside the file. The
    /// sections' own hashes are checked by [`CookedFile::verify`].
    pub fn parse(data: &'a [u8]) -> Result<CookedFile<'a>, Miss> {
        let nc = |m: &str| Miss::NotCooked(m.to_string());
        if data.len() < FRAME_LEN || &data[..8] != MAGIC {
            return Err(nc("no NFSU2CCH magic"));
        }
        let format = u32::from_le_bytes(data[8..12].try_into().unwrap());
        if format != FORMAT {
            return Err(nc(&format!("format {format}, this reader knows {FORMAT}")));
        }
        let len = u64::from_le_bytes(data[12..20].try_into().unwrap()) as usize;
        let hash = u64::from_le_bytes(data[20..28].try_into().unwrap());
        let body = data.get(FRAME_LEN..FRAME_LEN.checked_add(len).ok_or_else(|| nc("header length"))?);
        let body = body.ok_or_else(|| Miss::Corrupt("the header runs past the file".into()))?;
        if xxhash_rust::xxh3::xxh3_64(body) != hash {
            return Err(Miss::Corrupt("the header's hash".into()));
        }
        let mut r = Reader::new(body);
        let header = Header::get(&mut r).map_err(|_| Miss::Corrupt("the header does not decode".into()))?;
        if !r.done() {
            return Err(Miss::Corrupt("bytes after the header".into()));
        }
        for e in &header.sections {
            let end = e.offset.checked_add(e.len);
            if e.offset as usize % SECTION_ALIGN != 0 || end.is_none_or(|end| end as usize > data.len()) {
                return Err(Miss::Corrupt(format!("section {} lies outside the file", e.name)));
            }
            if e.hashes.len() != (e.len as usize).div_ceil(HASH_CHUNK) {
                return Err(Miss::Corrupt(format!("section {} has the wrong number of hashes", e.name)));
            }
        }
        Ok(CookedFile { header, data })
    }

    /// The bytes of a section.
    pub fn section(&self, name: &str) -> Option<&'a [u8]> {
        let e = self.header.sections.iter().find(|e| e.name == name)?;
        self.data.get(e.offset as usize..(e.offset + e.len) as usize)
    }

    /// Every section against its hashes.
    pub fn verify(&self) -> Result<(), Miss> {
        for e in &self.header.sections {
            let s = self.section(&e.name).expect("checked by parse");
            for (i, c) in s.chunks(HASH_CHUNK).enumerate() {
                if xxhash_rust::xxh3::xxh3_64(c) != e.hashes[i] {
                    return Err(Miss::Corrupt(format!("section {}, block {i}", e.name)));
                }
            }
        }
        Ok(())
    }

    /// The file again, from the header and the sections as read: equal to the bytes it was read from.
    pub fn reencode(&self) -> Vec<u8> {
        let secs: Vec<(&str, &[u8])> =
            self.header.sections.iter().map(|e| (e.name.as_str(), self.section(&e.name).unwrap())).collect();
        encode(self.header.clone(), &secs)
    }
}

// ---- external references ---------------------------------------------------------------------------------------

/// A payload that is byte-identical to a stored entry of a source bundle is referenced, not copied
/// (cooked.md §5.1): 24 bytes, little-endian.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtRef {
    /// Index into the header's `bundles`.
    pub bundle: u32,
    pub offset: u64,
    pub len: u64,
}

impl ExtRef {
    pub const SIZE: usize = 24;

    pub fn to_bytes(self) -> [u8; 24] {
        let mut b = [0u8; 24];
        b[0..4].copy_from_slice(&self.bundle.to_le_bytes());
        b[8..16].copy_from_slice(&self.offset.to_le_bytes());
        b[16..24].copy_from_slice(&self.len.to_le_bytes());
        b
    }

    /// None when the pad is not zero.
    pub fn from_bytes(b: &[u8; 24]) -> Option<ExtRef> {
        if b[4..8] != [0; 4] {
            return None;
        }
        Some(ExtRef {
            bundle: u32::from_le_bytes(b[0..4].try_into().unwrap()),
            offset: u64::from_le_bytes(b[8..16].try_into().unwrap()),
            len: u64::from_le_bytes(b[16..24].try_into().unwrap()),
        })
    }

    /// The referenced bytes, given the mapped sources in the header's `bundles` order.
    pub fn resolve<'a>(&self, sources: &[&'a [u8]]) -> Option<&'a [u8]> {
        let s = sources.get(self.bundle as usize)?;
        s.get(self.offset as usize..self.offset.checked_add(self.len)? as usize)
    }
}

// ---- looking up through the layer stack --------------------------------------------------------------------------

/// The layer stack a cook reads (layering.md). A base set alone is [`crate::cooked::SetView`]; a mod stack
/// implements it by its merge.
pub trait LayerView {
    /// The layers, bottom first (ids), for tools.
    fn stack(&self) -> Vec<String>;
    /// The files that contribute to the merged `path`, bottom first, each with its digest; None when no layer has it.
    fn lookup(&self, path: &str) -> Option<Vec<(String, Digest)>>;
    /// The merged bytes of `path`.
    fn read(&self, path: &str) -> Option<Cow<'_, [u8]>>;
    /// Per layer that holds a directory: the digest of the names it has there.
    fn list(&self, dir: &str) -> Vec<(String, Digest)>;
    /// The sources an [`ExtRef`] can name: stored bundle entries as (pack, bundle file name, bytes).
    fn sources(&self) -> Vec<(String, String, &[u8])> {
        Vec::new()
    }
}

/// The recording handle a cook gets: every lookup it makes is written into the entry's trace. A cook that reads
/// the stack any other way cannot be written (cooked.md §3).
pub struct Recorder<'a> {
    view: &'a dyn LayerView,
    lookups: RefCell<Vec<Lookup>>,
    listings: RefCell<Vec<Listing>>,
}

impl<'a> Recorder<'a> {
    pub fn new(view: &'a dyn LayerView) -> Recorder<'a> {
        Recorder { view, lookups: RefCell::new(Vec::new()), listings: RefCell::new(Vec::new()) }
    }

    fn note(&self, path: &str) {
        let mut l = self.lookups.borrow_mut();
        if l.iter().any(|x| x.path == path) {
            return;
        }
        let contrib = self.view.lookup(path);
        l.push(Lookup {
            path: path.to_string(),
            found: contrib.is_some(),
            contrib: contrib.into_iter().flatten().map(|(pack, d)| Contrib { pack, digest: d.to_string() }).collect(),
        });
    }

    /// The merged bytes of `path`, recorded.
    pub fn read(&self, path: &str) -> Option<Cow<'a, [u8]>> {
        self.note(path);
        self.view.read(path)
    }

    /// Whether `path` exists, recorded.
    pub fn exists(&self, path: &str) -> bool {
        self.note(path);
        self.lookups.borrow().iter().find(|x| x.path == path).is_some_and(|x| x.found)
    }

    /// The names digests of a directory, recorded.
    pub fn list(&self, dir: &str) -> Vec<(String, Digest)> {
        let v = self.view.list(dir);
        let mut l = self.listings.borrow_mut();
        for (pack, d) in &v {
            if !l.iter().any(|x| x.dir == dir && &x.pack == pack) {
                l.push(Listing { dir: dir.to_string(), pack: pack.clone(), names: d.to_string() });
            }
        }
        v
    }

    fn into_parts(self) -> (Vec<Lookup>, Vec<Listing>) {
        (self.lookups.into_inner(), self.listings.into_inner())
    }
}

/// Whether every recorded lookup and listing of `h` still gives the same answer against `view`.
pub fn trace_holds(h: &Header, view: &dyn LayerView) -> Result<(), Miss> {
    for l in &h.lookups {
        let now = view.lookup(&l.path);
        let same = match &now {
            None => !l.found,
            Some(v) => {
                l.found
                    && v.len() == l.contrib.len()
                    && v.iter().zip(&l.contrib).all(|((p, d), c)| *p == c.pack && d.to_string() == c.digest)
            }
        };
        if !same {
            return Err(Miss::Stale(l.path.clone()));
        }
    }
    let mut dirs: Vec<&str> = h.listings.iter().map(|l| l.dir.as_str()).collect();
    dirs.dedup();
    for dir in dirs {
        let now = view.list(dir);
        let had: Vec<(&str, &str)> =
            h.listings.iter().filter(|l| l.dir == dir).map(|l| (l.pack.as_str(), l.names.as_str())).collect();
        let cur: Vec<(String, String)> = now.iter().map(|(p, d)| (p.clone(), d.to_string())).collect();
        // A layer that came or went in this directory changes the answer; a layer the cook never listed does not
        // count unless it holds the directory now.
        if had.len() != cur.len() || had.iter().zip(&cur).any(|(a, b)| a.0 != b.0 || a.1 != b.1) {
            return Err(Miss::Stale(format!("{dir}/")));
        }
    }
    Ok(())
}

// ---- cooking and the store -------------------------------------------------------------------------------------

/// A kind's cook of one unit.
pub trait Cook {
    type Model: Persist + Layout;
    /// The cook unit's kind (`world`, `car`): the entry is `model/<kind>/<unit>`.
    const KIND: &'static str;
    /// Raised when the cooking logic changes without a type change (cooked.md §4).
    const COOKER: u32;
    /// The unit's model, reading the stack only through `rec`.
    fn cook(&self, unit: &str, rec: &Recorder) -> Result<Self::Model, String>;
    /// Descriptions of every type stored beyond the model itself (nested ones), for the layout hash and the tools.
    fn nested_layouts(&self) -> Vec<(&'static str, &'static str)> {
        Vec::new()
    }
}

fn layouts_of<C: Cook>(c: &C) -> Vec<(&'static str, &'static str)> {
    let mut v = vec![("model", <C::Model as Layout>::DESC)];
    v.extend(c.nested_layouts());
    v
}

/// How a cook ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Hit,
    /// Cooked and written; `why` is what made the old entry unusable (None: there was none).
    Cooked {
        why: Option<String>,
    },
}

/// The folder the entries live in (the asset cache's folder, a `cooked` subfolder of it).
pub struct CookedStore {
    dir: PathBuf,
}

impl CookedStore {
    pub fn new(dir: impl Into<PathBuf>) -> CookedStore {
        CookedStore { dir: dir.into() }
    }

    /// The file of an entry.
    pub fn path(&self, kind: &str, unit: &str, target: Target) -> PathBuf {
        let name: String = format!("{kind}--{unit}")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' })
            .collect();
        self.dir.join(format!("{name}.{}.cooked", target.name()))
    }

    /// The unit's model when a usable entry exists: its framing, target, layout hash, cooker version and trace
    /// all match (sections' hashes too when `verify`).
    pub fn lookup<C: Cook>(
        &self,
        cook: &C,
        unit: &str,
        target: Target,
        view: &dyn LayerView,
        verify: bool,
    ) -> Result<C::Model, Miss> {
        let path = self.path(C::KIND, unit, target);
        let data = std::fs::read(&path).map_err(|e| Miss::NotCooked(format!("{}: {e}", path.display())))?;
        let f = CookedFile::parse(&data)?;
        let h = &f.header;
        if h.kind != format!("model/{}/{unit}", C::KIND) {
            return Err(Miss::Other("another unit"));
        }
        if h.target != target.name() {
            return Err(Miss::Other("another target"));
        }
        if h.cooker != C::COOKER {
            return Err(Miss::Other("another cooker version"));
        }
        let l = layout_hash(&layouts_of(cook));
        if h.layout != l {
            return Err(Miss::Other("another layout"));
        }
        trace_holds(h, view)?;
        if verify {
            f.verify()?;
        }
        let s = f.section("model").ok_or_else(|| Miss::Corrupt("no model section".into()))?;
        let mut r = Reader::new(s);
        let m = C::Model::get(&mut r).map_err(|_| Miss::Corrupt("the model does not decode".into()))?;
        if !r.done() {
            return Err(Miss::Corrupt("bytes after the model".into()));
        }
        Ok(m)
    }

    /// Cooks the unit from the stack (never reads an entry) and writes the entry; returns the model and the bytes.
    pub fn cook<C: Cook>(
        &self,
        cook: &C,
        unit: &str,
        target: Target,
        view: &dyn LayerView,
    ) -> Result<(C::Model, Vec<u8>), String> {
        let rec = Recorder::new(view);
        let model = cook.cook(unit, &rec)?;
        let (lookups, listings) = rec.into_parts();
        let mut w = Writer::default();
        model.put(&mut w);
        let descs = layouts_of(cook);
        let header = Header {
            kind: format!("model/{}/{unit}", C::KIND),
            target: target.name().to_string(),
            build: 0,
            layout: layout_hash(&descs),
            cooker: C::COOKER,
            stack: view.stack(),
            lookups,
            listings,
            bundles: Vec::new(),
            layouts: descs.iter().map(|(s, t)| LayoutText { section: s.to_string(), text: t.to_string() }).collect(),
            sections: Vec::new(),
        };
        let bytes = encode(header, &[("model", &w.buf)]);
        let path = self.path(C::KIND, unit, target);
        ob_core::platform::fs::write_atomic(&path, &bytes, false).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok((model, bytes))
    }

    /// The model: a hit, or cooked and written.
    pub fn get<C: Cook>(
        &self,
        cook: &C,
        unit: &str,
        target: Target,
        view: &dyn LayerView,
    ) -> Result<(C::Model, Outcome), String> {
        match self.lookup(cook, unit, target, view, false) {
            Ok(m) => Ok((m, Outcome::Hit)),
            Err(miss) => {
                let why = match miss {
                    Miss::NotCooked(_) => None,
                    m => Some(m.to_string()),
                };
                let (m, _) = self.cook(cook, unit, target, view)?;
                Ok((m, Outcome::Cooked { why }))
            }
        }
    }
}

/// A cook of one unit with its type erased, so a kind can hand its cooks to the cook step.
pub trait CookJob: Send + Sync {
    /// `kind/unit`.
    fn id(&self) -> String;
    /// Makes sure a usable entry exists; true when it had to cook.
    fn run(&self, store: &CookedStore, view: &dyn LayerView, target: Target) -> Result<bool, String>;
}

/// A [`CookJob`] of one unit of a [`Cook`].
pub struct Job<C: Cook + Send + Sync> {
    pub cook: C,
    pub unit: String,
}

impl<C: Cook + Send + Sync> CookJob for Job<C> {
    fn id(&self) -> String {
        format!("{}/{}", C::KIND, self.unit)
    }
    fn run(&self, store: &CookedStore, view: &dyn LayerView, target: Target) -> Result<bool, String> {
        store.get(&self.cook, &self.unit, target, view).map(|(_, o)| o != Outcome::Hit)
    }
}

// ---- a base set as a layer ---------------------------------------------------------------------------------------

/// The items of a base set's graduated units as one layer: every entry outside `residual/` of every bundle, by its
/// logical path. The digest of an entry is its XXH3-128, read once.
pub struct SetView {
    id: String,
    bundles: Vec<(String, crate::bundle::Bundle)>,
    /// Logical path → index of the bundle holding it.
    index: std::collections::BTreeMap<String, usize>,
    digests: std::sync::Mutex<std::collections::HashMap<String, Digest>>,
}

impl SetView {
    pub fn open(set: &Path) -> Result<SetView, crate::Refusal> {
        let rec = crate::import::read_record(set)?;
        let mut bundles = Vec::new();
        let mut index = std::collections::BTreeMap::new();
        for name in rec.bundles.keys() {
            let b = crate::bundle::Bundle::open(
                &set.join("bundles").join(format!("{name}.obz")),
                crate::bundle::Kind::Bundle,
            )?;
            for e in b.entries() {
                if !e.path.starts_with("residual/") {
                    index.insert(e.path.clone(), bundles.len());
                }
            }
            bundles.push((name.clone(), b));
        }
        Ok(SetView { id: rec.id, bundles, index, digests: Default::default() })
    }
}

impl LayerView for SetView {
    fn stack(&self) -> Vec<String> {
        vec![self.id.clone()]
    }
    fn lookup(&self, path: &str) -> Option<Vec<(String, Digest)>> {
        let i = *self.index.get(path)?;
        let mut cache = self.digests.lock().unwrap();
        let d = match cache.get(path) {
            Some(d) => *d,
            None => {
                let b = &self.bundles[i].1;
                let d = Alg::Xxh3_128.of(&b.read(b.get(path)?).ok()?);
                cache.insert(path.to_string(), d);
                d
            }
        };
        Some(vec![(self.id.clone(), d)])
    }
    fn read(&self, path: &str) -> Option<Cow<'_, [u8]>> {
        let b = &self.bundles[*self.index.get(path)?].1;
        b.read(b.get(path)?).ok()
    }
    fn list(&self, dir: &str) -> Vec<(String, Digest)> {
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        let names: Vec<&str> = self
            .index
            .range(prefix.clone()..)
            .take_while(|(p, _)| p.starts_with(&prefix))
            .map(|(p, _)| p.as_str())
            .collect();
        if names.is_empty() {
            return Vec::new();
        }
        vec![(self.id.clone(), Alg::Xxh3_128.of(names.join("\n").as_bytes()))]
    }
    fn sources(&self) -> Vec<(String, String, &[u8])> {
        self.bundles.iter().map(|(n, b)| (self.id.clone(), format!("{n}.obz"), b.bytes())).collect()
    }
}

/// The cook step (import.md §5 step 7): every cook job of the graduated units of `set` makes sure its entry exists
/// in `store`. Returns the jobs that cooked and those that were hits.
pub fn cook_set(
    set: &Path,
    store: &CookedStore,
    kinds: &[&'static dyn crate::graduate::Kind],
    target: Target,
    progress: crate::import::Progress,
) -> Result<(Vec<String>, Vec<String>), crate::Refusal> {
    let rec = crate::import::read_record(set)?;
    let view = SetView::open(set)?;
    let (mut cooked, mut hits) = (Vec::new(), Vec::new());
    for (unit, ur) in rec.units.iter().filter(|(_, u)| u.decoded) {
        let Some(kind) = kinds.iter().find(|k| Some(k.name()) == ur.kind.as_deref()) else { continue };
        for job in kind.cook_jobs(unit) {
            let id = job.id();
            match job.run(store, &view, target) {
                Ok(true) => {
                    progress(&format!("cook={id} done"));
                    cooked.push(id);
                }
                Ok(false) => hits.push(id),
                Err(m) => {
                    return Err(crate::Refusal::new(crate::Rule::Imp3, format!("cooking {id}: {m}")).in_pack(unit));
                }
            }
        }
    }
    Ok((cooked, hits))
}

#[cfg(test)]
mod tests;
