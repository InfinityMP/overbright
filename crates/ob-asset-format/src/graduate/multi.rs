//! Several kinds in one unit (docs/modding/asset-format/import.md §4.4).
//!
//! A [`Kind`] says which part of the base set it takes with a [`Scope`]: which units, which files of them and, for a
//! kind that shares a file, which chunks. A unit's kinds are every registered kind whose scope names the unit;
//! [`compose`] turns them into one [`Composite`] that is itself a kind: one decode, one residual map per file, one
//! bundle, one rebuild, one Eq1 hash. Everything the graduation code does with "the unit's kind" it does with the
//! composite, so a unit of one kind behaves exactly as it always did (that case is not wrapped at all).
//!
//! **Rules** (checked by [`check_registry`], which `plan`, `graduate` and the tests run on the registered kinds):
//!
//! 1. *Disjoint scopes.* Two kinds overlap when some unit, some file of it and some chunk of that file are in both
//!    scopes. Overlapping kinds are refused (`IMP.3`, "kind registration"), whichever is registered first. A kind
//!    that owns a file whole ([`Chunks::Whole`]) overlaps every other kind in that file.
//! 2. *One exception, a plug-in.* A kind may name a host kind with [`Scope::within`]: its scope must lie inside the
//!    host's (checked), it claims chunks only (never `Whole`), and the chunks of its scope are its alone: the host
//!    never sees them, whether the plug-in claims them or declines. Two plug-ins of one host are disjoint like any
//!    two kinds; a plug-in has no plug-ins.
//! 3. *Claim order.* Kinds are ordered by name. Plug-ins are asked before other kinds; the first kind whose scope
//!    holds the chunk decides it. With rule 1 only a host and its plug-ins can ever hold the same chunk, so the order
//!    changes no result; it fixes the order of items in the bundle and of the parts in the record.
//! 4. *One residual.* Every file of the unit has one map: a file a `Whole` kind owns is that kind's decode, a file
//!    that chunk kinds share is one [`ChunkScaffold`] asking them in claim order, any other file is kept whole.
//! 5. *Versions.* The record lists each kind and its version (`parts = "cars:4,ai-tuning:1"`, only for a unit of
//!    several kinds); a unit is re-derived when any listed version is lower than the registered kind's, or the
//!    registered kinds of the unit are not the recorded ones; it is refused (`VER.4`) when any listed version is
//!    higher or a listed kind is not registered.
//! 6. *Items.* A kind adds items under paths of its own and reads only its own at load. Two kinds adding one path
//!    are refused; one kind may add the same file twice (a table shared by several chunks).

use super::{Alg, Decoded, DecodedFile, Digest, InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{ChunkInfo, ChunkScaffold, Claim, Container, Fate, KeptRef, Layout, Node};
use crate::{Refusal, Rule};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

// ---- scopes -----------------------------------------------------------------------------------------------------

/// Which chunks of the files in scope a kind takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chunks {
    /// The kind decodes its files itself ([`Kind::decode`]); no other kind shares them (except its plug-ins).
    Whole,
    /// A chunk kind ([`Kind::session`]) that is asked about every chunk of its files.
    All,
    /// A chunk kind that is asked about the chunks with these ids only (at any depth of the container).
    Ids(&'static [u32]),
}

impl Chunks {
    fn has(self, id: u32) -> bool {
        match self {
            Chunks::Whole | Chunks::All => true,
            Chunks::Ids(ids) => ids.contains(&id),
        }
    }

    fn overlaps(self, other: Chunks) -> bool {
        match (self, other) {
            (Chunks::Ids(a), Chunks::Ids(b)) => a.iter().any(|i| b.contains(i)),
            _ => true,
        }
    }

    fn holds(self, inner: Chunks) -> bool {
        match (self, inner) {
            (Chunks::Whole | Chunks::All, _) => true,
            (Chunks::Ids(a), Chunks::Ids(b)) => b.iter().all(|i| a.contains(i)),
            (Chunks::Ids(_), _) => false,
        }
    }
}

/// What a kind takes: units and files by pattern (`*` matches any run of characters, `/` included; files match
/// without regard to case), then chunks. Built with the `const` methods so a kind's scope is a constant.
#[derive(Clone, Copy, Debug)]
pub struct Scope {
    pub units: &'static [&'static str],
    pub units_except: &'static [&'static str],
    pub files: &'static [&'static str],
    pub files_except: &'static [&'static str],
    pub chunks: Chunks,
    pub within: Option<&'static str>,
}

impl Scope {
    /// Every file of these units, owned whole.
    pub const fn new(units: &'static [&'static str]) -> Scope {
        Scope { units, units_except: &[], files: &["*"], files_except: &[], chunks: Chunks::Whole, within: None }
    }
    pub const fn units_except(mut self, units: &'static [&'static str]) -> Scope {
        self.units_except = units;
        self
    }
    pub const fn files(mut self, files: &'static [&'static str]) -> Scope {
        self.files = files;
        self
    }
    pub const fn files_except(mut self, files: &'static [&'static str]) -> Scope {
        self.files_except = files;
        self
    }
    pub const fn chunks(mut self, chunks: Chunks) -> Scope {
        self.chunks = chunks;
        self
    }
    /// A plug-in of kind `host` (rule 2).
    pub const fn within(mut self, host: &'static str) -> Scope {
        self.within = Some(host);
        self
    }

    pub fn matches_unit(&self, unit: &str) -> bool {
        any_match(self.units, unit, false) && !any_match(self.units_except, unit, false)
    }

    pub fn matches_file(&self, path: &str) -> bool {
        any_match(self.files, path, true) && !any_match(self.files_except, path, true)
    }

    /// Whether the kind takes every file of its units.
    fn all_files(&self) -> bool {
        self.files == ["*"] && self.files_except.is_empty()
    }
}

fn any_match(pats: &[&str], text: &str, fold: bool) -> bool {
    pats.iter().any(|p| glob(p, text, fold))
}

fn norm(s: &str, fold: bool) -> Vec<u8> {
    s.bytes()
        .map(|b| {
            if b == b'\\' {
                b'/'
            } else if fold {
                b.to_ascii_lowercase()
            } else {
                b
            }
        })
        .collect()
}

/// Whether `pat` matches `text` (`*` any run, everything else literal).
fn glob(pat: &str, text: &str, fold: bool) -> bool {
    fn go(p: &[u8], t: &[u8]) -> bool {
        match p.split_first() {
            None => t.is_empty(),
            Some((b'*', rest)) => (0..=t.len()).any(|n| go(rest, &t[n..])),
            Some((c, rest)) => t.first() == Some(c) && go(rest, &t[1..]),
        }
    }
    go(&norm(pat, fold), &norm(text, fold))
}

/// [`glob`] for a file path, case ignored.
pub fn glob_match(pat: &str, text: &str) -> bool {
    glob(pat, text, true)
}

/// Whether some string matches both patterns.
fn glob_meet(a: &[u8], b: &[u8]) -> bool {
    match (a.first(), b.first()) {
        (None, None) => true,
        (Some(b'*'), _) => glob_meet(&a[1..], b) || (!b.is_empty() && glob_meet(a, &b[1..])),
        (_, Some(b'*')) => glob_meet(a, &b[1..]) || (!a.is_empty() && glob_meet(&a[1..], b)),
        (Some(x), Some(y)) => x == y && glob_meet(&a[1..], &b[1..]),
        _ => false,
    }
}

/// Whether the pattern sets have a string in common that no exception removes. An exception removes a pattern
/// only when it covers the pattern whole: the pattern's text, its stars taken as plain characters, is matched by
/// the exception (so `*` is covered by nothing short of `*`, and `CARS/*/TEXTURES.BIN` by itself or `CARS/*`). A
/// doubt is an overlap.
fn sets_overlap(a: (&[&str], &[&str]), b: (&[&str], &[&str]), fold: bool) -> bool {
    a.0.iter().any(|pa| {
        b.0.iter().any(|pb| {
            glob_meet(&norm(pa, fold), &norm(pb, fold)) && !any_match(a.1, pb, fold) && !any_match(b.1, pa, fold)
        })
    })
}

/// Whether every unit / file of `inner` is in `outer` (the patterns of `inner` taken as text).
fn set_holds(outer: (&[&str], &[&str]), inner: &[&str], fold: bool) -> bool {
    inner.iter().all(|p| any_match(outer.0, p, fold) && !any_match(outer.1, p, fold))
}

fn overlap(a: &Scope, b: &Scope) -> bool {
    sets_overlap((a.units, a.units_except), (b.units, b.units_except), false)
        && sets_overlap((a.files, a.files_except), (b.files, b.files_except), true)
        && a.chunks.overlaps(b.chunks)
}

fn refused(msg: String) -> Refusal {
    Refusal::new(Rule::Imp3, format!("kind registration: {msg}"))
}

/// Rules 1 and 2 on the registered kinds: unique names, scopes that do not overlap but for a plug-in inside its
/// host. Run on `builtin()` by a test, and by `plan` and `graduate` on the kinds they are given.
pub fn check_registry(kinds: &[&'static dyn Kind]) -> Result<(), Refusal> {
    for (i, a) in kinds.iter().enumerate() {
        let n = a.name();
        if n.is_empty() || n.contains(['+', ':', ',', '"', ' ']) {
            return Err(refused(format!("{n:?} is not a name a record can hold")));
        }
        if kinds[..i].iter().any(|k| k.name() == n) {
            return Err(refused(format!("two kinds are named {n}")));
        }
    }
    for a in kinds {
        let sa = a.scope();
        let Some(h) = sa.within else { continue };
        let host = kinds
            .iter()
            .find(|k| k.name() == h)
            .ok_or_else(|| refused(format!("{} is a plug-in of {h}, which is not registered", a.name())))?;
        let sh = host.scope();
        if sh.within.is_some() {
            return Err(refused(format!("{} is a plug-in of {h}, which is itself a plug-in", a.name())));
        }
        if sa.chunks == Chunks::Whole {
            return Err(refused(format!("{} is a plug-in and must claim chunks, not whole files", a.name())));
        }
        if !(set_holds((sh.units, sh.units_except), sa.units, false)
            && set_holds((sh.files, sh.files_except), sa.files, true)
            && sh.chunks.holds(sa.chunks))
        {
            return Err(refused(format!("the scope of {} is not inside that of its host {h}", a.name())));
        }
    }
    for (i, a) in kinds.iter().enumerate() {
        for b in &kinds[i + 1..] {
            let (sa, sb) = (a.scope(), b.scope());
            if sa.within == Some(b.name()) || sb.within == Some(a.name()) {
                continue;
            }
            if overlap(&sa, &sb) {
                return Err(refused(format!(
                    "{} and {} both claim the same chunks of the same files of the same units",
                    a.name(),
                    b.name()
                )));
            }
        }
    }
    Ok(())
}

// ---- sessions ---------------------------------------------------------------------------------------------------

/// What a session takes from a chunk: the claim for the scaffold and the items it adds to the bundle.
pub struct Taken {
    pub claim: Claim,
    pub items: Vec<Item>,
}

/// One kind's decoding of one unit, for a kind that claims chunks ([`Chunks::All`] / [`Chunks::Ids`]). The framework
/// walks the shared files and asks the session about each chunk of its scope, in file order.
pub trait Session {
    /// Whether the kind takes part in `file` (a file no session wants is kept whole, not walked).
    fn wants(&self, _file: &InputFile) -> bool {
        true
    }
    /// The kind's decision about chunk `c` of `file`: `None` leaves it to the scaffold's default (kept or entered).
    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken>;
    /// Items that belong to no chunk (an index over the others), after the last file.
    fn finish(&mut self) -> Vec<Item> {
        Vec::new()
    }
}

/// What a host kind that decodes whole files asks about every chunk it meets, so its plug-ins can take theirs
/// ([`Kind::decode_plugged`]). `Some(claim)` is the plug-in's answer (a claim, or `Claim::Default` for a chunk of
/// its scope it declined): the host returns it as its own. `None`: the chunk is the host's.
pub trait Plug {
    fn claim(&self, file: &InputFile, c: &ChunkInfo) -> Option<Claim>;
}

/// No plug-ins.
pub struct NoPlug;

impl Plug for NoPlug {
    fn claim(&self, _file: &InputFile, _c: &ChunkInfo) -> Option<Claim> {
        None
    }
}

struct Entry<'a> {
    name: &'static str,
    scope: Scope,
    session: Box<dyn Session + 'a>,
    /// What this kind added, by path (rule 6).
    added: HashMap<String, Vec<u8>>,
}

/// The sessions of a unit's chunk kinds, in claim order, and what they added.
struct Dispatch<'a> {
    entries: RefCell<Vec<Entry<'a>>>,
    items: RefCell<Vec<Item>>,
    /// The first fault (a path added by two kinds); the decode fails with it.
    fault: RefCell<Option<String>>,
}

impl Dispatch<'_> {
    /// `host`: only the plug-ins of that kind are asked (a host that decodes whole files); `None`: every session.
    fn ask(&self, host: Option<&str>, file: &InputFile, c: &ChunkInfo) -> Option<Claim> {
        let mut entries = self.entries.borrow_mut();
        for e in entries.iter_mut() {
            if host.is_some() && e.scope.within != host {
                continue;
            }
            if !e.scope.matches_file(file.path) || !e.scope.chunks.has(c.id) {
                continue;
            }
            // The first kind that holds the chunk decides it (rule 3); a plug-in that declines keeps its chunks from
            // the host too.
            let Some(t) = e.session.claim(file, c) else { return Some(Claim::Default) };
            let mut items = self.items.borrow_mut();
            for it in t.items {
                match e.added.get(&it.path) {
                    Some(b) if *b == it.bytes => continue,
                    Some(_) => {
                        self.fault
                            .borrow_mut()
                            .get_or_insert(format!("{} adds {} twice, differently", e.name, it.path));
                        continue;
                    }
                    None => {}
                }
                if items.iter().any(|o| o.path.eq_ignore_ascii_case(&it.path)) {
                    self.fault
                        .borrow_mut()
                        .get_or_insert(format!("{} adds {}, which another kind added", e.name, it.path));
                    continue;
                }
                e.added.insert(it.path.clone(), it.bytes.clone());
                items.push(it);
            }
            return Some(t.claim);
        }
        None
    }
}

struct HostPlug<'a, 'b> {
    d: &'b Dispatch<'a>,
    host: &'static str,
}

impl Plug for HostPlug<'_, '_> {
    fn claim(&self, file: &InputFile, c: &ChunkInfo) -> Option<Claim> {
        self.d.ask(Some(self.host), file, c)
    }
}

// ---- the composite ----------------------------------------------------------------------------------------------

/// The kinds of `unit` among `kinds`, in claim order (by name).
pub fn members(kinds: &[&'static dyn Kind], unit: &str) -> Vec<&'static dyn Kind> {
    let mut m: Vec<&'static dyn Kind> = kinds.iter().copied().filter(|k| k.scope().matches_unit(unit)).collect();
    m.sort_by_key(|k| k.name());
    m
}

/// The kind that stands for the unit's `members` (a composite, or the kind itself when it alone takes every file of
/// its units whole).
pub fn compose(members: Vec<&'static dyn Kind>) -> Option<&'static dyn Kind> {
    match &members[..] {
        [] => None,
        [k] if k.scope().chunks == Chunks::Whole && k.scope().all_files() => Some(*k),
        _ => {
            static CACHE: OnceLock<Mutex<HashMap<Vec<(&'static str, u32, usize)>, &'static Composite>>> =
                OnceLock::new();
            // Kinds are statics: name, version and address identify them (zero-sized statics may share an address,
            // so the address alone does not).
            let key: Vec<(&'static str, u32, usize)> = members
                .iter()
                .map(|k| (k.name(), k.version(), (*k as *const dyn Kind).cast::<()>() as usize))
                .collect();
            let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
            let c: &'static Composite =
                cache.entry(key).or_insert_with(|| Box::leak(Box::new(Composite::new(members))));
            Some(c)
        }
    }
}

/// The kinds a unit's record names, as one kind: `VER.4` when one is not registered.
pub fn compose_recorded(
    kinds: &[&'static dyn Kind],
    ur: &crate::import::UnitRecord,
    unit: &str,
) -> Result<&'static dyn Kind, Refusal> {
    let unknown = || {
        Refusal::new(Rule::Ver4, format!("graduated by {:?}, which this build does not know", ur.kind)).in_pack(unit)
    };
    let mut m = Vec::new();
    for (name, _) in ur.recorded() {
        m.push(*kinds.iter().find(|k| k.name() == name).ok_or_else(unknown)?);
    }
    m.sort_by_key(|k| k.name());
    compose(m).ok_or_else(unknown)
}

pub struct Composite {
    name: &'static str,
    members: Vec<&'static dyn Kind>,
    /// The members in the order they are asked about a chunk: plug-ins, then the others, each by name.
    asked: Vec<&'static dyn Kind>,
}

impl Composite {
    fn new(members: Vec<&'static dyn Kind>) -> Composite {
        let joined = members.iter().map(|k| k.name()).collect::<Vec<_>>().join("+");
        let name: &'static str = Box::leak(joined.into_boxed_str());
        let mut asked = members.clone();
        asked.sort_by_key(|k| (k.scope().within.is_none(), k.name()));
        Composite { name, members, asked }
    }

    /// The input a member sees: the files of its scope, in scan order.
    fn restrict<'x>(&self, k: &dyn Kind, input: &'x UnitInput<'_>) -> UnitInput<'x> {
        let s = k.scope();
        subset(input, |f| s.matches_file(f.path))
    }

    /// The kind that wrote `node` of `original`.
    fn owner(&self, original: &str, node: &Node) -> Option<&'static dyn Kind> {
        let by_chunk = chunk_id(&node.path).and_then(|id| {
            self.asked.iter().copied().find(|k| {
                let s = k.scope();
                s.chunks != Chunks::Whole && s.matches_file(original) && s.chunks.has(id)
            })
        });
        by_chunk
            .or_else(|| self.whole_owner(original))
            // A unit recorded under other scopes than today's: the first kind is the best guess left.
            .or_else(|| self.members.first().copied())
    }

    fn whole_owner(&self, path: &str) -> Option<&'static dyn Kind> {
        self.members.iter().copied().find(|k| k.scope().chunks == Chunks::Whole && k.scope().matches_file(path))
    }
}

fn subset<'x>(input: &'x UnitInput<'_>, keep: impl Fn(&InputFile) -> bool) -> UnitInput<'x> {
    UnitInput {
        unit: input.unit,
        form: input.form,
        files: input
            .files
            .iter()
            .filter(|f| keep(f))
            .map(|f| InputFile {
                path: f.path,
                bytes: std::borrow::Cow::Borrowed(&f.bytes[..]),
                original_size: f.original_size,
                sha256: f.sha256,
            })
            .collect(),
    }
}

/// A file no reader claims: one `kept` node, the whole file.
pub fn kept_whole(f: &InputFile, reason: &str) -> DecodedFile {
    let size = f.bytes.len() as u64;
    let mut nodes = Vec::new();
    if size > 0 {
        let mut n = Node::new("file", 0, size, Fate::Kept);
        n.kept = Some(KeptRef { file: "kept".into(), offset: 0, count: size, layout: Layout::RawU8 });
        n.reason = Some(reason.into());
        nodes.push(n);
    }
    DecodedFile {
        original: f.path.to_string(),
        container: Container::Plain,
        content_size: size,
        content_digest: Alg::Xxh3_128.of(&f.bytes),
        nodes,
        kept: f.bytes.to_vec(),
    }
}

/// The id of the chunk a node's path ends in (`0x80034147/0x0003414A#1`).
fn chunk_id(path: &str) -> Option<u32> {
    let last = path.rsplit('/').next()?;
    let hex = last.strip_prefix("0x")?;
    u32::from_str_radix(hex.split('#').next()?, 16).ok()
}

struct Combined(Vec<(&'static str, Box<dyn Model>)>);

impl Model for Combined {
    /// One member: its hash. Several: the hash of the `name=hash` lines in claim order.
    fn hash(&self) -> Digest {
        if let [(_, m)] = &self.0[..] {
            return m.hash();
        }
        let text: String = self.0.iter().map(|(n, m)| format!("{n}={}\n", m.hash())).collect();
        Alg::Xxh3_128.of(text.as_bytes())
    }
}

impl Kind for Composite {
    fn name(&self) -> &'static str {
        self.name
    }

    fn since_epoch(&self) -> u32 {
        self.members.iter().map(|k| k.since_epoch()).max().unwrap_or(0)
    }

    /// The highest member version (the record's `version`; every member's is in [`Kind::parts`]).
    fn version(&self) -> u32 {
        self.members.iter().map(|k| k.version()).max().unwrap_or(0)
    }

    fn scope(&self) -> Scope {
        Scope::new(&[])
    }

    fn estimate(&self, unit: &str, file: &super::estimate::EstFile) -> super::estimate::Growth {
        let (total, basis, _) = super::estimate::estimate_unit(&self.members, unit, std::slice::from_ref(file));
        super::estimate::Growth { bytes: total - super::estimate::PER_BUNDLE, basis }
    }

    fn parts(&self) -> Vec<(&'static str, u32)> {
        if self.members.len() > 1 { self.members.iter().map(|k| (k.name(), k.version())).collect() } else { Vec::new() }
    }

    fn serves_original(&self) -> bool {
        self.members.iter().all(|k| k.serves_original())
    }

    fn serves_original_file(&self, path: &str) -> bool {
        self.members.iter().filter(|k| k.scope().matches_file(path)).all(|k| k.serves_original_file(path))
    }

    fn cook_jobs(&self, unit: &str) -> Vec<Box<dyn crate::cooked::CookJob>> {
        self.members.iter().flat_map(|k| k.cook_jobs(unit)).collect()
    }

    fn stores_big_maps(&self) -> bool {
        self.members.iter().any(|k| k.stores_big_maps())
    }

    fn decode(&self, input: &UnitInput) -> Result<Decoded, String> {
        // The sessions of the chunk kinds, in the order they are asked.
        let restricted: Vec<(&'static dyn Kind, UnitInput)> = self
            .asked
            .iter()
            .filter(|k| k.scope().chunks != Chunks::Whole)
            .map(|k| (*k, self.restrict(*k, input)))
            .collect();
        let mut entries = Vec::new();
        for (k, ri) in &restricted {
            let session = k.session(ri).map_err(|m| format!("{}: {m}", k.name()))?;
            entries.push(Entry { name: k.name(), scope: k.scope(), session, added: HashMap::new() });
        }
        let dispatch =
            Dispatch { entries: RefCell::new(entries), items: RefCell::new(Vec::new()), fault: RefCell::new(None) };

        let mut out: Vec<Option<DecodedFile>> = (0..input.files.len()).map(|_| None).collect();
        let mut items: Vec<Item> = Vec::new();
        // The kinds that decode whole files, each over its own files.
        for k in self.members.iter().filter(|k| k.scope().chunks == Chunks::Whole) {
            let own: Vec<usize> = (0..input.files.len())
                .filter(|&i| self.whole_owner(input.files[i].path).is_some_and(|o| o.name() == k.name()))
                .collect();
            if own.is_empty() {
                continue;
            }
            let ri = subset(input, |f| self.whole_owner(f.path).is_some_and(|o| o.name() == k.name()));
            let plug = HostPlug { d: &dispatch, host: k.name() };
            let d = k.decode_plugged(&ri, &plug).map_err(|m| format!("{}: {m}", k.name()))?;
            if d.files.len() != own.len() || d.files.iter().zip(&own).any(|(f, &i)| f.original != input.files[i].path) {
                return Err(format!("{} did not decode exactly the files it owns", k.name()));
            }
            for (f, &i) in d.files.into_iter().zip(&own) {
                out[i] = Some(f);
            }
            items.extend(d.items);
        }
        // The files the chunk kinds share, and the ones nobody reads.
        for (i, f) in input.files.iter().enumerate() {
            if out[i].is_some() {
                continue;
            }
            let wanted = dispatch.entries.borrow().iter().any(|e| e.scope.matches_file(f.path) && e.session.wants(f));
            if !wanted {
                out[i] = Some(kept_whole(f, "no reader claims it"));
                continue;
            }
            let sc =
                ChunkScaffold::build(&f.bytes, "kept", &mut |c| dispatch.ask(None, f, c).unwrap_or(Claim::Default))
                    .map_err(|r| r.to_string())?;
            out[i] = Some(DecodedFile {
                original: f.path.to_string(),
                container: Container::Chunks,
                content_size: f.bytes.len() as u64,
                content_digest: Alg::Xxh3_128.of(&f.bytes),
                nodes: sc.nodes,
                kept: sc.kept,
            });
        }
        let mut extra = Vec::new();
        for e in dispatch.entries.borrow_mut().iter_mut() {
            extra.extend(e.session.finish());
        }
        if let Some(m) = dispatch.fault.borrow_mut().take() {
            return Err(m);
        }
        items.extend(dispatch.items.into_inner());
        items.extend(extra);
        Ok(Decoded { files: out.into_iter().flatten().collect(), items })
    }

    fn encode(
        &self,
        unit: &str,
        items: &dyn ItemSet,
        original: &str,
        node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        let k = self.owner(original, node).ok_or("a unit without kinds")?;
        k.encode(unit, items, original, node, out)
    }

    fn stored_item(&self, original: &str, node: &Node) -> Option<String> {
        self.owner(original, node)?.stored_item(original, node)
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = Vec::new();
        for k in &self.members {
            let ri = self.restrict(*k, input);
            m.push((k.name(), k.load_original(&ri).map_err(|e| format!("{}: {e}", k.name()))?));
        }
        Ok(Box::new(Combined(m)))
    }

    fn load_open(&self, unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = Vec::new();
        for k in &self.members {
            m.push((k.name(), k.load_open(unit, items).map_err(|e| format!("{}: {e}", k.name()))?));
        }
        Ok(Box::new(Combined(m)))
    }
}

#[cfg(test)]
mod tests;
