//! The residual: the file map and the rebuild invariant (docs/modding/asset-format/residual.md).
//!
//! A [`FileMap`] says, for one original file, what every byte of its decoded container content is: produced again by
//! a kind's encoder from decoded items (`decoded`), kept as it was (`kept`), one repeated byte (`fill`), a range of
//! another file (`copy`), or a parent whose header is rebuilt from its children (`container`). [`rebuild`] walks the
//! nodes and returns the content; the caller compares it with `content_size` and `content_digest` (`RES.3`).
//!
//! - [`FileMap::parse`] / [`FileMap::render`]: `ob.residual-map/1.0`, rendered the same way every time.
//! - [`FileMap::validate`]: `RES.1`, `RES.2`, `RES.6` (a map alone) and, with the kept bytes, the descriptors' ranges.
//! - [`rebuild`]: the walk of residual.md §4, with the kind's encoder and the other files' content behind [`Source`].
//! - [`ChunkScaffold`]: the nodes of a chunk-container file (`.BUN`/`.BIN`) made from the file itself, so a kind only
//!   says which chunks it decodes and how; everything it does not claim is kept, byte for byte.

use crate::digest::{Alg, Digest};
use crate::{Refusal, Rule};
use std::collections::HashSet;

pub const MAP_SCHEMA: &str = "ob.residual-map/1.0";

/// Bytes of a chunk header: `u32 id`, `u32 size` (docs/formats/world.md "Chunk container").
pub const CHUNK_HEADER: u64 = 8;

/// Kept bytes are concatenated and aligned to this many bytes (residual.md §2).
pub const KEPT_ALIGN: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Plain,
    Chunks,
    Jdlz,
    Huff,
    JdlzChunks,
    Viv,
    Text,
}

impl Container {
    pub const fn name(self) -> &'static str {
        match self {
            Container::Plain => "plain",
            Container::Chunks => "chunks",
            Container::Jdlz => "jdlz",
            Container::Huff => "huff",
            Container::JdlzChunks => "jdlz_chunks",
            Container::Viv => "viv",
            Container::Text => "text",
        }
    }

    fn parse(s: &str) -> Option<Container> {
        [
            Container::Plain,
            Container::Chunks,
            Container::Jdlz,
            Container::Huff,
            Container::JdlzChunks,
            Container::Viv,
            Container::Text,
        ]
        .into_iter()
        .find(|c| c.name() == s)
    }

    /// Whether the content is the original's bytes themselves (no JDLZ or HUFF unwrapping, no archive split):
    /// a rebuilt file is then the original file, and the original's SHA-256 can be checked against it.
    pub const fn content_is_original(self) -> bool {
        matches!(self, Container::Plain | Container::Chunks | Container::Text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    Decoded,
    Kept,
    Fill,
    External,
    Container,
    Copy,
}

impl Fate {
    pub const fn name(self) -> &'static str {
        match self {
            Fate::Decoded => "decoded",
            Fate::Kept => "kept",
            Fate::Fill => "fill",
            Fate::External => "external",
            Fate::Container => "container",
            Fate::Copy => "copy",
        }
    }

    fn parse(s: &str) -> Option<Fate> {
        [Fate::Decoded, Fate::Kept, Fate::Fill, Fate::External, Fate::Container, Fate::Copy]
            .into_iter()
            .find(|f| f.name() == s)
    }
}

/// How a `decoded` node is proven (residual.md §3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proof {
    /// The encoder gives the node's bytes back exactly; nothing is kept.
    Bytes,
    /// The encoder gives them back except at a few positions, kept as patches.
    Patched,
    /// No encoder: the values were proven equal, the bytes are kept as a shadow copy.
    Values,
}

impl Proof {
    pub const fn name(self) -> &'static str {
        match self {
            Proof::Bytes => "bytes",
            Proof::Patched => "patched",
            Proof::Values => "values",
        }
    }

    fn parse(s: &str) -> Option<Proof> {
        [Proof::Bytes, Proof::Patched, Proof::Values].into_iter().find(|p| p.name() == s)
    }
}

/// The layout of an array descriptor's elements (conventions.md §4.4; residual.md §3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// One byte per element: kept bytes and shadow copies.
    RawU8,
    /// 8 bytes: `u32 offset` in the node, `u8 value`, three zero bytes.
    BytePatch,
}

impl Layout {
    pub const fn name(self) -> &'static str {
        match self {
            Layout::RawU8 => "raw_u8",
            Layout::BytePatch => "byte_patch",
        }
    }

    pub const fn elem_size(self) -> u64 {
        match self {
            Layout::RawU8 => 1,
            Layout::BytePatch => 8,
        }
    }

    fn parse(s: &str) -> Option<Layout> {
        [Layout::RawU8, Layout::BytePatch].into_iter().find(|l| l.name() == s)
    }
}

/// An array descriptor into a kept file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptRef {
    pub file: String,
    /// Byte offset in the kept file.
    pub offset: u64,
    /// Number of elements.
    pub count: u64,
    pub layout: Layout,
}

impl KeptRef {
    pub fn byte_len(&self) -> u64 {
        self.count * self.layout.elem_size()
    }

    pub(crate) fn slice<'a>(&self, kept: &'a [u8]) -> Option<&'a [u8]> {
        let end = self.offset.checked_add(self.byte_len())?;
        kept.get(usize::try_from(self.offset).ok()?..usize::try_from(end).ok()?)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyRef {
    pub original: String,
    pub offset: u64,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct External {
    pub path: String,
    pub size: u64,
    pub sha256: Digest,
}

/// The compressed bytes of a compressed node (residual.md §3.1 "Compressed nodes").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrap {
    /// `jdlz` or `huff`.
    pub kind: String,
    pub size: u64,
    pub digest: Digest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub path: String,
    pub offset: u64,
    pub size: u64,
    pub fate: Fate,
    /// A run node covers this many sibling chunks (default 1).
    pub count: u32,
    /// Bytes of the node's own chunk header, written from the id in the last component of `path` and the node's
    /// size: 8 for a container chunk, 0 for any other container. Only a `container` node has one.
    pub header: u64,
    pub items: Vec<String>,
    pub proof: Option<Proof>,
    pub kept: Option<KeptRef>,
    pub patch: Option<KeptRef>,
    pub fill: u8,
    /// A `fill` node that is a whole chunk of id 0: its 8-byte header is written, then the fill.
    pub chunk: bool,
    pub copy: Option<CopyRef>,
    pub external: Option<External>,
    pub wrap: Option<Wrap>,
    pub reason: Option<String>,
}

impl Node {
    pub fn new(path: impl Into<String>, offset: u64, size: u64, fate: Fate) -> Node {
        Node {
            path: path.into(),
            offset,
            size,
            fate,
            count: 1,
            header: 0,
            items: Vec::new(),
            proof: None,
            kept: None,
            patch: None,
            fill: 0,
            chunk: false,
            copy: None,
            external: None,
            wrap: None,
            reason: None,
        }
    }

    pub fn end(&self) -> u64 {
        self.offset + self.size
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMap {
    /// The file's path in the game folder, original spelling.
    pub original: String,
    pub original_size: u64,
    /// SHA-256 of the original file.
    pub original_digest: Digest,
    pub container: Container,
    pub content_size: u64,
    /// XXH3-128 of the decoded container content.
    pub content_digest: Digest,
    pub nodes: Vec<Node>,
}

fn res(rule: Rule, msg: impl Into<String>) -> Refusal {
    Refusal::new(rule, msg)
}

fn q(s: &str) -> String {
    // A TOML basic string: the characters the format's names and reasons can hold, escaped.
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04X}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

impl FileMap {
    /// The map as TOML text, always the same for the same map.
    pub fn render(&self) -> String {
        let mut t = format!(
            "schema = \"{MAP_SCHEMA}\"\noriginal = {}\noriginal_size = {}\noriginal_digest = \"{}\"\ncontainer = \"{}\"\n\
             content_size = {}\ncontent_digest = \"{}\"\n",
            q(&self.original),
            self.original_size,
            self.original_digest,
            self.container.name(),
            self.content_size,
            self.content_digest
        );
        for n in &self.nodes {
            t += &format!(
                "\n[[node]]\npath = {}\noffset = {}\nsize = {}\nfate = \"{}\"\n",
                q(&n.path),
                n.offset,
                n.size,
                n.fate.name()
            );
            if n.count != 1 {
                t += &format!("count = {}\n", n.count);
            }
            if n.header != 0 {
                t += &format!("header = {}\n", n.header);
            }
            if let Some(w) = &n.wrap {
                t += &format!("wrap = \"{}\"\nwrap_size = {}\nwrap_digest = \"{}\"\n", w.kind, w.size, w.digest);
            }
            if !n.items.is_empty() {
                t += &format!("items = [{}]\n", n.items.iter().map(|i| q(i)).collect::<Vec<_>>().join(", "));
            }
            if let Some(p) = n.proof {
                t += &format!("proof = \"{}\"\n", p.name());
            }
            let desc = |k: &KeptRef| {
                format!(
                    "{{ file = {}, offset = {}, count = {}, layout = \"{}\" }}",
                    q(&k.file),
                    k.offset,
                    k.count,
                    k.layout.name()
                )
            };
            if let Some(k) = &n.kept {
                t += &format!("kept = {}\n", desc(k));
            }
            if let Some(k) = &n.patch {
                t += &format!("patch = {}\n", desc(k));
            }
            if n.fate == Fate::Fill {
                t += &format!("fill = {}\n", n.fill);
                if n.chunk {
                    t += "chunk = true\n";
                }
            }
            if let Some(c) = &n.copy {
                t += &format!("copy = {{ original = {}, offset = {}, size = {} }}\n", q(&c.original), c.offset, c.size);
            }
            if let Some(e) = &n.external {
                t += &format!("external = {{ path = {}, size = {}, sha256 = \"{}\" }}\n", q(&e.path), e.size, e.sha256);
            }
            if let Some(r) = &n.reason {
                t += &format!("reason = {}\n", q(r));
            }
        }
        t
    }

    /// Reads a map; every refusal is `RES.1` or `RES.2` with the field named.
    pub fn parse(text: &str) -> Result<FileMap, Refusal> {
        if let Some(m) = fast::parse(text) {
            return Ok(m);
        }
        let doc: toml::Table = text.parse().map_err(|e| res(Rule::Res1, format!("not TOML: {e}")))?;
        let bad = |field: &str, what: &str| res(Rule::Res1, what.to_string()).in_field(field);
        if doc.get("schema").and_then(|v| v.as_str()) != Some(MAP_SCHEMA) {
            return Err(bad("schema", "not an ob.residual-map/1.0 file"));
        }
        let s = |k: &str| doc.get(k).and_then(|v| v.as_str()).ok_or_else(|| bad(k, "missing or not a string"));
        let u = |t: &toml::Table, k: &str| {
            t.get(k)
                .and_then(|v| v.as_integer())
                .and_then(|i| u64::try_from(i).ok())
                .ok_or_else(|| bad(k, "missing or not a number"))
        };
        let dg = |k: &str| -> Result<Digest, Refusal> { Digest::parse(s(k)?).map_err(|_| bad(k, "not a digest")) };
        let container =
            Container::parse(s("container")?).ok_or_else(|| bad("container", "not a container of residual.md §3"))?;
        let mut nodes = Vec::new();
        for (i, n) in doc.get("node").and_then(|v| v.as_array()).map(|a| a.as_slice()).unwrap_or(&[]).iter().enumerate()
        {
            let t = n.as_table().ok_or_else(|| bad(&format!("node[{i}]"), "not a table"))?;
            let f = |k: &str| format!("node[{i}].{k}");
            let nstr = |k: &str| t.get(k).and_then(|v| v.as_str());
            let fate = nstr("fate").and_then(Fate::parse).ok_or_else(|| bad(&f("fate"), "missing or unknown"))?;
            let mut node = Node::new(
                nstr("path").ok_or_else(|| bad(&f("path"), "missing"))?,
                u(t, "offset").map_err(|_| bad(&f("offset"), "missing or not a number"))?,
                u(t, "size").map_err(|_| bad(&f("size"), "missing or not a number"))?,
                fate,
            );
            if let Some(c) = t.get("count") {
                node.count = c
                    .as_integer()
                    .and_then(|c| u32::try_from(c).ok())
                    .filter(|&c| c >= 1)
                    .ok_or_else(|| bad(&f("count"), "not a positive number"))?;
            }
            if let Some(h) = t.get("header") {
                node.header = h
                    .as_integer()
                    .and_then(|c| u64::try_from(c).ok())
                    .ok_or_else(|| bad(&f("header"), "not a number"))?;
            }
            if let Some(items) = t.get("items").and_then(|v| v.as_array()) {
                node.items = items.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
            }
            if let Some(p) = nstr("proof") {
                node.proof = Some(Proof::parse(p).ok_or_else(|| bad(&f("proof"), "not bytes, patched or values"))?);
            }
            let desc = |k: &str| -> Result<Option<KeptRef>, Refusal> {
                let Some(d) = t.get(k) else { return Ok(None) };
                let d = d.as_table().ok_or_else(|| res(Rule::Res2, "not a descriptor").in_field(&f(k)))?;
                let num = |x: &str| {
                    d.get(x)
                        .and_then(|v| v.as_integer())
                        .and_then(|i| u64::try_from(i).ok())
                        .ok_or_else(|| res(Rule::Res2, format!("`{x}` missing or not a number")).in_field(&f(k)))
                };
                Ok(Some(KeptRef {
                    file: d
                        .get("file")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| res(Rule::Res2, "`file` missing").in_field(&f(k)))?
                        .to_string(),
                    offset: num("offset")?,
                    count: num("count")?,
                    layout: d
                        .get("layout")
                        .and_then(|v| v.as_str())
                        .and_then(Layout::parse)
                        .ok_or_else(|| res(Rule::Res2, "`layout` missing or unknown").in_field(&f(k)))?,
                }))
            };
            node.kept = desc("kept")?;
            node.patch = desc("patch")?;
            if let Some(v) = t.get("fill") {
                node.fill =
                    v.as_integer().and_then(|c| u8::try_from(c).ok()).ok_or_else(|| bad(&f("fill"), "not a byte"))?;
            }
            node.chunk = t.get("chunk").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(c) = t.get("copy") {
                let c = c.as_table().ok_or_else(|| bad(&f("copy"), "not a table"))?;
                let num = |x: &str| {
                    c.get(x)
                        .and_then(|v| v.as_integer())
                        .and_then(|i| u64::try_from(i).ok())
                        .ok_or_else(|| bad(&f("copy"), x))
                };
                node.copy = Some(CopyRef {
                    original: c
                        .get("original")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| bad(&f("copy"), "original"))?
                        .to_string(),
                    offset: num("offset")?,
                    size: num("size")?,
                });
            }
            if let Some(e) = t.get("external") {
                let e = e.as_table().ok_or_else(|| bad(&f("external"), "not a table"))?;
                node.external = Some(External {
                    path: e
                        .get("path")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| bad(&f("external"), "path"))?
                        .to_string(),
                    size: e
                        .get("size")
                        .and_then(|v| v.as_integer())
                        .and_then(|i| u64::try_from(i).ok())
                        .ok_or_else(|| bad(&f("external"), "size"))?,
                    sha256: e
                        .get("sha256")
                        .and_then(|v| v.as_str())
                        .and_then(|d| Digest::parse(d).ok())
                        .ok_or_else(|| bad(&f("external"), "sha256"))?,
                });
            }
            if let Some(w) = nstr("wrap") {
                node.wrap = Some(Wrap {
                    kind: w.to_string(),
                    size: u(t, "wrap_size").map_err(|_| bad(&f("wrap_size"), "missing"))?,
                    digest: nstr("wrap_digest")
                        .and_then(|d| Digest::parse(d).ok())
                        .ok_or_else(|| bad(&f("wrap_digest"), "missing or not a digest"))?,
                });
            }
            node.reason = nstr("reason").map(str::to_string);
            nodes.push(node);
        }
        Ok(FileMap {
            original: s("original")?.to_string(),
            original_size: u(&doc, "original_size")?,
            original_digest: dg("original_digest")?,
            container,
            content_size: u(&doc, "content_size")?,
            content_digest: dg("content_digest")?,
            nodes,
        })
    }

    /// The map's own rules: the nodes cover `[0, content_size)` exactly once in order (`RES.1`; a container's
    /// header counts as covered by the container, its children cover the rest of its range), every `values` node has
    /// kept bytes and every descriptor has its fields (`RES.2`), patches are ordered, inside the node and few
    /// (`RES.6`), no `external` node (`RES.7`: a base set is owned).
    pub fn validate(&self) -> Result<(), Refusal> {
        fn at(i: usize, n: &Node) -> impl Fn(Refusal) -> Refusal {
            let (path, field) = (n.path.clone(), format!("node[{i}]"));
            move |r: Refusal| r.at_path(&path).in_field(&field)
        }
        let mut cursor = 0u64;
        // The ends of the containers being walked, innermost last.
        let mut open: Vec<u64> = Vec::new();
        for (i, n) in self.nodes.iter().enumerate() {
            while open.last().is_some_and(|&e| cursor == e) {
                open.pop();
            }
            let wrap_err = at(i, n);
            if n.offset != cursor {
                return Err(wrap_err(res(
                    Rule::Res1,
                    format!(
                        "starts at {} where the previous node ended at {cursor}: the nodes leave a gap or overlap",
                        n.offset
                    ),
                )));
            }
            let end = n.offset.checked_add(n.size).filter(|&e| e <= self.content_size);
            let Some(end) = end else {
                return Err(wrap_err(res(Rule::Res1, format!("runs past content_size {}", self.content_size))));
            };
            if let Some(&parent_end) = open.last()
                && end > parent_end
            {
                return Err(wrap_err(res(Rule::Res1, format!("runs past its container's end {parent_end}"))));
            }
            match n.fate {
                Fate::Container => {
                    if n.header > n.size {
                        return Err(wrap_err(res(Rule::Res1, "a header longer than the container")));
                    }
                    cursor += n.header;
                    if end > cursor {
                        open.push(end);
                    }
                }
                _ => {
                    if n.header != 0 {
                        return Err(wrap_err(res(Rule::Res1, "only a container has a header")));
                    }
                    cursor = end;
                }
            }
            match n.fate {
                Fate::Decoded => match n.proof {
                    None => return Err(wrap_err(res(Rule::Res2, "a decoded node without proof"))),
                    Some(Proof::Values) if n.kept.is_none() => {
                        return Err(wrap_err(res(Rule::Res2, "a `values` node without kept bytes")));
                    }
                    Some(Proof::Patched) if n.patch.is_none() => {
                        return Err(wrap_err(res(Rule::Res6, "a `patched` node without a patch")));
                    }
                    _ => {}
                },
                Fate::Kept if n.kept.is_none() => {
                    return Err(wrap_err(res(Rule::Res2, "a `kept` node without kept bytes")));
                }
                Fate::Copy if n.copy.is_none() => {
                    return Err(wrap_err(res(Rule::Res5, "a `copy` node without a source")));
                }
                Fate::External => return Err(wrap_err(res(Rule::Res7, "an external node in an owned base set"))),
                _ => {}
            }
            if let Some(k) = &n.kept {
                if k.layout != Layout::RawU8 {
                    return Err(wrap_err(res(Rule::Res2, "kept bytes must be raw_u8")));
                }
                if n.fate == Fate::Kept && k.count != n.size {
                    return Err(wrap_err(res(Rule::Res2, format!("keeps {} bytes of a node of {}", k.count, n.size))));
                }
                if n.fate == Fate::Decoded && n.proof == Some(Proof::Values) && k.count != n.size {
                    return Err(wrap_err(res(
                        Rule::Res2,
                        format!("shadows {} bytes of a node of {}", k.count, n.size),
                    )));
                }
            }
            if let Some(p) = &n.patch {
                if p.layout != Layout::BytePatch {
                    return Err(wrap_err(res(Rule::Res6, "patches must be byte_patch")));
                }
                if p.count * 16 > n.size {
                    return Err(wrap_err(res(
                        Rule::Res6,
                        format!(
                            "{} patches in a node of {} bytes (more than 1/16): make it a `values` node",
                            p.count, n.size
                        ),
                    )));
                }
            }
            if let Some(c) = &n.copy
                && c.size != n.size
            {
                return Err(wrap_err(res(Rule::Res5, "a copy of another size than the node")));
            }
        }
        while open.last().is_some_and(|&e| cursor == e) {
            open.pop();
        }
        if cursor != self.content_size || !open.is_empty() {
            return Err(res(Rule::Res1, format!("the nodes end at {cursor}, content_size is {}", self.content_size))
                .at_path(&self.original));
        }
        Ok(())
    }

    /// The map's descriptors against the kept bytes of the file (`RES.2`, `RES.6`): every range lies inside, and a
    /// node's patches are strictly increasing and inside it.
    pub fn check_kept(&self, kept: &[u8]) -> Result<(), Refusal> {
        for (i, n) in self.nodes.iter().enumerate() {
            let at = |r: Refusal| r.at_path(&n.path).in_field(&format!("node[{i}]"));
            if let Some(k) = &n.kept
                && k.slice(kept).is_none()
            {
                return Err(at(res(Rule::Res2, "its kept range lies outside the kept file")));
            }
            if let Some(p) = &n.patch {
                let b =
                    p.slice(kept).ok_or_else(|| at(res(Rule::Res6, "its patch range lies outside the kept file")))?;
                let mut prev: Option<u32> = None;
                for rec in b.chunks_exact(8) {
                    let off = u32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]);
                    if u64::from(off) >= n.size || prev.is_some_and(|p| off <= p) {
                        return Err(at(res(Rule::Res6, "patches out of order or outside the node")));
                    }
                    prev = Some(off);
                }
            }
        }
        Ok(())
    }

    /// The residual node counts of `import.toml`'s `proof` table.
    pub fn counts(&self) -> ProofCounts {
        let mut c = ProofCounts::default();
        for n in &self.nodes {
            match (n.fate, n.proof) {
                (Fate::Decoded, Some(Proof::Bytes)) => c.bytes += 1,
                (Fate::Decoded, Some(Proof::Patched)) => c.patched += 1,
                (Fate::Decoded, _) => c.values += 1,
                (Fate::Kept, _) => c.kept += 1,
                (Fate::Copy, _) => c.copy += 1,
                (Fate::Fill, _) => c.fill += 1,
                (Fate::External, _) => c.external += 1,
                (Fate::Container, _) => {}
            }
        }
        c
    }

    /// Bytes this map keeps whole (`kept` nodes) and as shadow copies (`values` nodes).
    pub fn kept_bytes(&self) -> (u64, u64) {
        let (mut kept, mut shadow) = (0, 0);
        for n in &self.nodes {
            match (n.fate, n.proof) {
                (Fate::Kept, _) => kept += n.size,
                (Fate::Decoded, Some(Proof::Values)) => shadow += n.size,
                _ => {}
            }
        }
        (kept, shadow)
    }
}

/// Residual nodes by outcome: `import.toml`'s `proof = { … }`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProofCounts {
    pub bytes: u64,
    pub patched: u64,
    pub values: u64,
    pub kept: u64,
    pub copy: u64,
    pub fill: u64,
    pub external: u64,
}

impl ProofCounts {
    pub fn add(&mut self, o: ProofCounts) {
        self.bytes += o.bytes;
        self.patched += o.patched;
        self.values += o.values;
        self.kept += o.kept;
        self.copy += o.copy;
        self.fill += o.fill;
        self.external += o.external;
    }

    pub fn render(&self) -> String {
        format!(
            "{{ bytes = {}, patched = {}, values = {}, kept = {}, copy = {}, fill = {}, external = {} }}",
            self.bytes, self.patched, self.values, self.kept, self.copy, self.fill, self.external
        )
    }
}

/// What a rebuild reads besides the map.
pub trait Source {
    /// The kept file named by a descriptor.
    fn kept(&self, file: &str) -> Option<&[u8]>;
    /// Runs the kind's encoder over the decoded items of `node` (`decoded` with proof `bytes` or `patched`),
    /// appending exactly `node.size` bytes (before patches).
    fn encode(&self, node: &Node, out: &mut Vec<u8>) -> Result<(), String>;
    /// `size` bytes at `offset` of another original file's rebuilt content (a `copy` node).
    fn copy_of(&self, original: &str, offset: u64, size: u64) -> Result<Vec<u8>, Refusal>;
}

/// Rebuilds the decoded container content of a file (residual.md §4). The result has `content_size` bytes and
/// `content_digest` or the base set is damaged: [`check_content`] compares them.
pub fn rebuild(map: &FileMap, src: &dyn Source) -> Result<Vec<u8>, Refusal> {
    map.validate()?;
    let mut out: Vec<u8> = Vec::with_capacity(usize::try_from(map.content_size).unwrap_or(0));
    for (i, n) in map.nodes.iter().enumerate() {
        let at = |r: Refusal| r.at_path(&map.original).in_field(&format!("node[{i}] {}", n.path));
        let start = out.len();
        debug_assert_eq!(start as u64, n.offset);
        match n.fate {
            Fate::Container => {
                if n.wrap.is_some() {
                    return Err(at(res(Rule::Res3, "a compressed node is not rebuilt by this version")));
                }
                if n.header != 0 {
                    let id = last_id(&n.path).ok_or_else(|| at(res(Rule::Res3, "no chunk id in the node's path")))?;
                    out.extend_from_slice(&id.to_le_bytes());
                    out.extend_from_slice(&((n.size - CHUNK_HEADER) as u32).to_le_bytes());
                    out.resize(start + n.header as usize, 0);
                }
            }
            Fate::Decoded => match n.proof {
                Some(Proof::Values) => {
                    let k = n.kept.as_ref().expect("validated");
                    let kept =
                        src.kept(&k.file).ok_or_else(|| at(res(Rule::Res2, format!("no kept file {}", k.file))))?;
                    out.extend_from_slice(
                        k.slice(kept)
                            .ok_or_else(|| at(res(Rule::Res2, "its kept range lies outside the kept file")))?,
                    );
                }
                _ => {
                    src.encode(n, &mut out).map_err(|m| at(res(Rule::Res3, format!("the encoder failed: {m}"))))?;
                    if let Some(p) = &n.patch {
                        let kept =
                            src.kept(&p.file).ok_or_else(|| at(res(Rule::Res6, format!("no kept file {}", p.file))))?;
                        let b = p
                            .slice(kept)
                            .ok_or_else(|| at(res(Rule::Res6, "its patch range lies outside the kept file")))?;
                        for rec in b.chunks_exact(8) {
                            let off = u32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]) as usize;
                            if start + off >= out.len() {
                                return Err(at(res(Rule::Res6, "a patch outside the encoder's output")));
                            }
                            out[start + off] = rec[4];
                        }
                    }
                }
            },
            Fate::Kept => {
                let k = n.kept.as_ref().expect("validated");
                let kept = src.kept(&k.file).ok_or_else(|| at(res(Rule::Res2, format!("no kept file {}", k.file))))?;
                out.extend_from_slice(
                    k.slice(kept).ok_or_else(|| at(res(Rule::Res2, "its kept range lies outside the kept file")))?,
                );
            }
            Fate::Fill => {
                if n.chunk {
                    out.extend_from_slice(&0u32.to_le_bytes());
                    out.extend_from_slice(&((n.size - CHUNK_HEADER) as u32).to_le_bytes());
                }
                out.resize(start + n.size as usize, n.fill);
            }
            Fate::Copy => {
                let c = n.copy.as_ref().expect("validated");
                out.extend_from_slice(&src.copy_of(&c.original, c.offset, c.size).map_err(at)?);
            }
            Fate::External => return Err(at(res(Rule::Res7, "an external node in an owned base set"))),
        }
        let want = if n.fate == Fate::Container { n.header } else { n.size };
        if (out.len() - start) as u64 != want {
            return Err(at(res(Rule::Res3, format!("rebuilt {} bytes where the map has {want}", out.len() - start))));
        }
    }
    Ok(out)
}

/// The id in the last component of a chunk path: `0x80034A10/0x00034A11#3` → `0x00034A11`.
pub(crate) fn last_id(path: &str) -> Option<u32> {
    let last = path.rsplit('/').next()?;
    let hex = last.split('#').next()?.strip_prefix("0x")?;
    u32::from_str_radix(hex, 16).ok()
}

/// `RES.3`: the rebuilt content has the map's size and digest.
pub fn check_content(map: &FileMap, content: &[u8]) -> Result<(), Refusal> {
    if content.len() as u64 != map.content_size {
        return Err(res(Rule::Res3, format!("rebuilt {} bytes, the map says {}", content.len(), map.content_size))
            .at_path(&map.original));
    }
    let got = map.content_digest.alg().of(content);
    if got != map.content_digest {
        return Err(res(Rule::Res3, format!("rebuilt content has digest {got}, the map says {}", map.content_digest))
            .at_path(&map.original));
    }
    if map.container.content_is_original() {
        let sha = Alg::Sha256.of(content);
        if sha != map.original_digest {
            return Err(res(
                Rule::Res3,
                format!("the rebuilt file has sha256 {sha}, the original's is {}", map.original_digest),
            )
            .at_path(&map.original));
        }
    }
    Ok(())
}

/// [`check_content`] without the original's SHA-256 pass: the size and the map's own content digest (a fast one for a
/// plain file). For the reader of a mounted set, whose bundles were verified at the mount and whose unit was proved
/// against the original's SHA-256 when it was graduated; the full check stays in [`check_content`] (graduate, verify).
pub fn check_content_mounted(map: &FileMap, content: &[u8]) -> Result<(), Refusal> {
    if content.len() as u64 != map.content_size {
        return Err(res(Rule::Res3, format!("rebuilt {} bytes, the map says {}", content.len(), map.content_size))
            .at_path(&map.original));
    }
    let got = map.content_digest.alg().of(content);
    if got != map.content_digest {
        return Err(res(Rule::Res3, format!("rebuilt content has digest {got}, the map says {}", map.content_digest))
            .at_path(&map.original));
    }
    Ok(())
}

/// A copy chain over several files' maps (`RES.5`): refuses a cycle and a source range outside its file.
pub fn check_copies(maps: &[&FileMap]) -> Result<(), Refusal> {
    for m in maps {
        for n in m.nodes.iter().filter(|n| n.fate == Fate::Copy) {
            let mut seen: HashSet<&str> = HashSet::new();
            let mut cur = *m;
            let mut node = n;
            loop {
                let c = node.copy.as_ref().expect("validated");
                if !seen.insert(cur.original.as_str()) {
                    return Err(res(Rule::Res5, "copy nodes refer to each other in a cycle").at_path(&m.original));
                }
                let Some(src) = maps.iter().find(|x| x.original.eq_ignore_ascii_case(&c.original)) else {
                    return Err(res(Rule::Res5, format!("copies from {}, which is not in the import", c.original))
                        .at_path(&m.original));
                };
                if c.offset.checked_add(c.size).is_none_or(|e| e > src.content_size) {
                    return Err(res(Rule::Res5, format!("copies past the end of {}", c.original)).at_path(&m.original));
                }
                // Follow a chain: the source range lies in a copy node of the source, as a whole.
                match src.nodes.iter().find(|s| s.fate == Fate::Copy && s.offset <= c.offset && c.offset < s.end()) {
                    Some(next) => {
                        cur = src;
                        node = next;
                    }
                    None => break,
                }
            }
        }
    }
    Ok(())
}

// ---- chunk scaffolding ---------------------------------------------------------------------------------------

/// A chunk the scaffold walks: what a kind's decision sees.
pub struct ChunkInfo<'a> {
    /// `0x80034A10/0x00034A11`, with `#n` after the nth repeat of an id among its siblings.
    pub path: &'a str,
    pub id: u32,
    pub is_container: bool,
    /// Offset of the chunk's header in the file.
    pub offset: u64,
    /// The chunk's size with its header.
    pub size: u64,
    /// The body (without the header).
    pub body: &'a [u8],
    /// How many chunks follow this one in its parent, itself included.
    pub following: usize,
}

/// What a kind makes of a chunk.
pub enum Claim {
    /// Its own default: go into a container, keep a leaf.
    Default,
    /// Keep the whole chunk byte for byte (`reason`: why no reader claims it).
    Keep(&'static str),
    /// The node is decoded: `count` sibling chunks starting here (padding between them included) form one run node.
    Decode { count: u32, items: Vec<String>, proof: Proof, patches: Vec<(u32, u8)> },
}

/// The nodes of a chunk-container file and the bytes they keep, made by [`ChunkScaffold::build`].
pub struct ChunkScaffold {
    pub nodes: Vec<Node>,
    /// The kept file: `kept` and shadow bytes and patches, each run 16-aligned.
    pub kept: Vec<u8>,
}

impl ChunkScaffold {
    /// Walks `content` as a chunk container and asks `decide` about every chunk. A container chunk the kind does not
    /// claim becomes a `container` node with its children; a padding chunk (id 0) of one repeated byte becomes a
    /// `fill` node; everything else not claimed is kept whole. Bytes after the last whole chunk are kept as `tail`.
    /// `kept_file` names the kept file in the descriptors.
    pub fn build(
        content: &[u8],
        kept_file: &str,
        decide: &mut dyn FnMut(&ChunkInfo) -> Claim,
    ) -> Result<ChunkScaffold, Refusal> {
        let mut s = ChunkScaffold { nodes: Vec::new(), kept: Vec::new() };
        s.walk(content, 0, content.len() as u64, "", kept_file, decide)?;
        Ok(s)
    }

    fn keep(&mut self, bytes: &[u8], file: &str) -> KeptRef {
        let pad = self.kept.len().next_multiple_of(KEPT_ALIGN) - self.kept.len();
        self.kept.resize(self.kept.len() + pad, 0);
        let offset = self.kept.len() as u64;
        self.kept.extend_from_slice(bytes);
        KeptRef { file: file.to_string(), offset, count: bytes.len() as u64, layout: Layout::RawU8 }
    }

    fn walk(
        &mut self,
        data: &[u8],
        base: u64,
        end: u64,
        parent: &str,
        file: &str,
        decide: &mut dyn FnMut(&ChunkInfo) -> Claim,
    ) -> Result<(), Refusal> {
        // The chunks of this level: (offset, id, total size).
        let mut chunks: Vec<(u64, u32, u64)> = Vec::new();
        let mut at = base;
        while at + CHUNK_HEADER <= end {
            let h = &data[at as usize..];
            let id = u32::from_le_bytes([h[0], h[1], h[2], h[3]]);
            let size = u64::from(u32::from_le_bytes([h[4], h[5], h[6], h[7]]));
            if at + CHUNK_HEADER + size > end {
                break;
            }
            chunks.push((at, id, CHUNK_HEADER + size));
            at += CHUNK_HEADER + size;
        }
        let mut seen: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        let mut k = 0;
        while k < chunks.len() {
            let (off, id, size) = chunks[k];
            let rep = seen.entry(id).or_insert(0);
            let name = if *rep == 0 { format!("0x{id:08X}") } else { format!("0x{id:08X}#{rep}") };
            *rep += 1;
            let path = if parent.is_empty() { name } else { format!("{parent}/{name}") };
            let body = &data[(off + CHUNK_HEADER) as usize..(off + size) as usize];
            let info = ChunkInfo {
                path: &path,
                id,
                is_container: id & 0x8000_0000 != 0,
                offset: off,
                size,
                body,
                following: chunks.len() - k,
            };
            match decide(&info) {
                Claim::Decode { count, items, proof, patches } => {
                    let count = (count as usize).clamp(1, chunks.len() - k);
                    let last = chunks[k + count - 1];
                    let total = last.0 + last.2 - off;
                    let mut n = Node::new(&path, off, total, Fate::Decoded);
                    n.count = count as u32;
                    n.items = items;
                    n.proof = Some(proof);
                    let bytes = &data[off as usize..(off + total) as usize];
                    match proof {
                        Proof::Bytes => {}
                        Proof::Values => n.kept = Some(self.keep(bytes, file)),
                        Proof::Patched => {
                            let mut b = Vec::with_capacity(patches.len() * 8);
                            for (o, v) in &patches {
                                b.extend_from_slice(&o.to_le_bytes());
                                b.extend_from_slice(&[*v, 0, 0, 0]);
                            }
                            let mut r = self.keep(&b, file);
                            r.count = patches.len() as u64;
                            r.layout = Layout::BytePatch;
                            n.patch = Some(r);
                        }
                    }
                    self.nodes.push(n);
                    // Siblings the run swallowed do not repeat their ids' names: keep the counters in step.
                    for c in &chunks[k + 1..k + count] {
                        *seen.entry(c.1).or_insert(0) += 1;
                    }
                    k += count;
                    continue;
                }
                Claim::Keep(reason) => {
                    let mut n = Node::new(&path, off, size, Fate::Kept);
                    n.kept = Some(self.keep(&data[off as usize..(off + size) as usize], file));
                    n.reason = Some(reason.to_string());
                    self.nodes.push(n);
                }
                Claim::Default if info.is_container => {
                    let mut n = Node::new(&path, off, size, Fate::Container);
                    n.header = CHUNK_HEADER;
                    self.nodes.push(n);
                    self.walk(data, off + CHUNK_HEADER, off + size, &path, file, decide)?;
                }
                Claim::Default if id == 0 && body.iter().all(|&b| b == body[0]) => {
                    let mut n = Node::new(&path, off, size, Fate::Fill);
                    n.fill = body.first().copied().unwrap_or(0);
                    n.chunk = true;
                    self.nodes.push(n);
                }
                Claim::Default => {
                    let mut n = Node::new(&path, off, size, Fate::Kept);
                    n.kept = Some(self.keep(&data[off as usize..(off + size) as usize], file));
                    n.reason = Some("no reader claims it".to_string());
                    self.nodes.push(n);
                }
            }
            k += 1;
        }
        let covered = chunks.last().map_or(base, |c| c.0 + c.2);
        if covered < end {
            let mut n = Node::new(
                format!("{parent}/tail").trim_start_matches('/').to_string(),
                covered,
                end - covered,
                Fate::Kept,
            );
            n.kept = Some(self.keep(&data[covered as usize..end as usize], file));
            n.reason = Some("bytes after the last whole chunk".to_string());
            self.nodes.push(n);
        }
        Ok(())
    }
}

mod fast;

#[cfg(test)]
mod tests;
