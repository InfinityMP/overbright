//! One solid as the original chunk tree holds it (docs/modding/asset-format/meshes.md §3.7, §6.2): read from a
//! SOLID chunk ([`parse_solid`]) and written back to the same bytes ([`encode_solid`]). Nothing here knows glTF.
//!
//! The reader is lenient and the writer is strict: a solid is only taken into open files when the writer's output
//! equals the chunk it was read from (Eq2), so a layout this code does not model is kept as it is, never guessed.

use std::borrow::Cow;

pub const SOLID: u32 = 0x8013_4010;
pub const SOLID_HEADER: u32 = 0x0013_4011;
pub const SOLID_TEXTURES: u32 = 0x0013_4012;
pub const SOLID_LIGHT_MATERIALS: u32 = 0x0013_4013;
pub const SOLID_MARKERS: u32 = 0x0013_401A;
pub const SOLID_MESH: u32 = 0x8013_4100;
pub const MESH_HEADER: u32 = 0x0013_4900;
pub const MESH_VERTICES: u32 = 0x0013_4B01;
pub const MESH_RANGES: u32 = 0x0013_4B02;
pub const MESH_INDICES: u32 = 0x0013_4B03;
/// The chunks of a car solid that no reader reads (meshes.md §3.3 `extra_chunks`).
pub const EXTRA_CHUNKS: [u32; 3] = [0x0013_4017, 0x0013_4018, 0x0013_4019];

/// Bytes of the solid header before the name (0x00..0xA4) and the name field after it.
pub const HEADER_WORDS: usize = 0xA4 / 4;
pub const HEADER_LEN: usize = 0xC0;
pub const NAME_FIELD: usize = 28;
pub const MESH_HEADER_WORDS: usize = 0x44 / 4;
pub const RANGE_LEN: usize = 0x3C;
pub const MARKER_LEN: usize = 0x50;

/// The vertex layouts (meshes.md §3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    World24,
    Lit36,
    Skinned60,
}

impl Layout {
    pub const fn stride(self) -> usize {
        match self {
            Layout::World24 => 24,
            Layout::Lit36 => 36,
            Layout::Skinned60 => 60,
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            Layout::World24 => "world24",
            Layout::Lit36 => "lit36",
            Layout::Skinned60 => "skinned60",
        }
    }
    pub fn parse(s: &str) -> Option<Layout> {
        [Layout::World24, Layout::Lit36, Layout::Skinned60].into_iter().find(|l| l.name() == s)
    }
    /// The engine's rule (`crates/ob-formats/src/formats/solid.rs`, `src/character.rs`): mesh flag 0x01 is skinned;
    /// flag 0x80 or 0x100 and at least 36 bytes a vertex is lit; else world.
    pub fn of(flags: u32, stride: usize) -> Option<Layout> {
        let l = if flags & 1 != 0 {
            Layout::Skinned60
        } else if flags & 0x180 != 0 && stride >= 36 {
            Layout::Lit36
        } else {
            Layout::World24
        };
        (l.stride() == stride).then_some(l)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub hash: u32,
    pub kind: u32,
    pub u_0x08: u32,
    pub u_0x0c: u32,
    /// Record +0x10..+0x50, the sixteen floats as stored.
    pub matrix: [u32; 16],
}

#[derive(Clone, Debug)]
pub struct Mesh<'a> {
    /// The 0x44-byte mesh header's words; the range count (4) and the vertex count (13) are derived on writing.
    pub words: [u32; MESH_HEADER_WORDS],
    pub layout: Layout,
    pub vertices: Cow<'a, [u8]>,
    /// The draw ranges as stored (0x3C bytes each).
    pub ranges: Vec<[u8; RANGE_LEN]>,
    /// `max(first_index + index_count)` indices, little endian.
    pub indices: Cow<'a, [u8]>,
}

impl Mesh<'_> {
    /// A solid with no geometry (79 in the world's stream files).
    pub fn is_placeholder(&self) -> bool {
        self.vertices.is_empty() && self.indices.is_empty() && self.ranges.is_empty()
    }
    pub fn flags(&self) -> u32 {
        self.words[3]
    }
    pub fn vertex_count(&self) -> usize {
        self.vertices.len() / self.layout.stride()
    }
}

#[derive(Clone, Debug)]
pub struct Solid<'a> {
    /// The header's words 0x00..0xA4 (hash at word 4).
    pub header: [u32; HEADER_WORDS],
    /// The name as the engine uses it (completed when the 27 stored characters were a cut).
    pub name: String,
    pub name_truncated: bool,
    pub textures: Vec<u32>,
    pub light_materials: Option<Vec<u32>>,
    pub markers: Option<Vec<Marker>>,
    pub mesh: Mesh<'a>,
    pub extras: Vec<(u32, Cow<'a, [u8]>)>,
}

impl Solid<'_> {
    pub fn hash(&self) -> u32 {
        self.header[4]
    }
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// The children of a container body: `(id, body offset in `buf`, body length)`; they must tile it exactly.
fn children(buf: &[u8], from: usize, to: usize) -> Option<Vec<(u32, usize, usize)>> {
    let mut v = Vec::new();
    let mut at = from;
    while at < to {
        let id = u32_at(buf, at)?;
        let n = u32_at(buf, at + 4)? as usize;
        let end = (at + 8).checked_add(n)?;
        if end > to {
            return None;
        }
        v.push((id, at + 8, n));
        at = end;
    }
    Some(v)
}

fn fill_ok(b: &[u8], fill: u8) -> bool {
    b.iter().all(|&x| x == fill)
}

/// The body of `(abs + off, len)` after its fill up to the next multiple of `align` of the absolute offset.
fn aligned_body(buf: &[u8], abs: usize, off: usize, len: usize, align: usize) -> Option<&[u8]> {
    let skip = (abs + off).next_multiple_of(align) - (abs + off);
    let body = buf.get(off..off + len)?;
    let (fill, rest) = body.split_at_checked(skip)?;
    fill_ok(fill, 0x11).then_some(rest)
}

/// Reads a SOLID chunk. `buf` holds the whole chunk (header included) and `abs` is its file offset (alignment is
/// of the file). `complete` completes a cut name from its hash.
pub fn parse_solid<'a>(buf: &'a [u8], abs: usize, complete: &dyn Fn(&str, u32) -> Option<String>) -> Option<Solid<'a>> {
    if u32_at(buf, 0)? != SOLID || u32_at(buf, 4)? as usize + 8 != buf.len() {
        return None;
    }
    let kids = children(buf, 8, buf.len())?;
    let (mut header, mut textures, mut lights, mut markers, mut mesh) = (None, None, None, None, None);
    let mut extras = Vec::new();
    for &(id, off, len) in &kids {
        let slot = match id {
            SOLID_HEADER => &mut header,
            SOLID_TEXTURES => &mut textures,
            SOLID_LIGHT_MATERIALS => &mut lights,
            SOLID_MARKERS => &mut markers,
            SOLID_MESH => &mut mesh,
            i if EXTRA_CHUNKS.contains(&i) => {
                extras.push((id, Cow::Borrowed(buf.get(off..off + len)?)));
                continue;
            }
            _ => return None,
        };
        if slot.replace((off, len)).is_some() {
            return None;
        }
    }
    let (ho, hl) = header?;
    let h = aligned_body(buf, abs, ho, hl, 16)?;
    if h.len() != HEADER_LEN {
        return None;
    }
    let mut hdr = [0u32; HEADER_WORDS];
    for (i, w) in hdr.iter_mut().enumerate() {
        *w = u32_at(h, i * 4)?;
    }
    let field = &h[0xA4..];
    let nul = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    let stored = std::str::from_utf8(&field[..nul]).ok()?.to_string();
    let hash = hdr[4];
    let (name, name_truncated) = if stored.len() >= 27 {
        match complete(&stored, hash) {
            Some(full) => (full, false),
            None => (stored, true),
        }
    } else {
        (stored, false)
    };
    let table = |(off, len): (usize, usize)| -> Option<Vec<u32>> {
        let b = buf.get(off..off + len)?;
        if len % 8 != 0 {
            return None;
        }
        let mut v = Vec::with_capacity(len / 8);
        for r in b.chunks_exact(8) {
            if u32_at(r, 4)? != 0 {
                return None;
            }
            v.push(u32_at(r, 0)?);
        }
        Some(v)
    };
    let (to, tl) = textures?;
    let textures = table((to, tl))?;
    let light_materials = match lights {
        Some(l) => Some(table(l)?),
        None => None,
    };
    let markers = match markers {
        Some((o, l)) => {
            let b = aligned_body(buf, abs, o, l, 16)?;
            if b.len() % MARKER_LEN != 0 {
                return None;
            }
            let mut v = Vec::with_capacity(b.len() / MARKER_LEN);
            for r in b.chunks_exact(MARKER_LEN) {
                let mut matrix = [0u32; 16];
                for (i, w) in matrix.iter_mut().enumerate() {
                    *w = u32_at(r, 0x10 + i * 4)?;
                }
                v.push(Marker {
                    hash: u32_at(r, 0)?,
                    kind: u32_at(r, 4)?,
                    u_0x08: u32_at(r, 8)?,
                    u_0x0c: u32_at(r, 12)?,
                    matrix,
                });
            }
            Some(v)
        }
        None => None,
    };
    let (mo, ml) = mesh?;
    let mesh = parse_mesh(buf, abs, mo, ml)?;
    Some(Solid { header: hdr, name, name_truncated, textures, light_materials, markers, mesh, extras })
}

fn parse_mesh<'a>(buf: &'a [u8], abs: usize, off: usize, len: usize) -> Option<Mesh<'a>> {
    let kids = children(buf, off, off + len)?;
    let ids: Vec<u32> = kids.iter().map(|k| k.0).collect();
    if ids != [MESH_HEADER, MESH_VERTICES, MESH_RANGES, MESH_INDICES] {
        return None;
    }
    let h = aligned_body(buf, abs, kids[0].1, kids[0].2, 16)?;
    if h.len() != MESH_HEADER_WORDS * 4 {
        return None;
    }
    let mut words = [0u32; MESH_HEADER_WORDS];
    for (i, w) in words.iter_mut().enumerate() {
        *w = u32_at(h, i * 4)?;
    }
    let vcount = words[13] as usize;
    let verts = aligned_body(buf, abs, kids[1].1, kids[1].2, 128)?;
    if vcount == 0 {
        // A placeholder (meshes.md §3.4): no vertices, no draw ranges, no indices; the chunks hold only their fill.
        let rb = aligned_body(buf, abs, kids[2].1, kids[2].2, 16)?;
        let ib = aligned_body(buf, abs, kids[3].1, kids[3].2, 16)?;
        return (verts.is_empty() && rb.is_empty() && ib.is_empty() && words[4] == 0).then_some(Mesh {
            words,
            layout: Layout::World24,
            vertices: Cow::Borrowed(verts),
            ranges: Vec::new(),
            indices: Cow::Borrowed(ib),
        });
    }
    if verts.len() % vcount != 0 {
        return None;
    }
    let layout = Layout::of(words[3], verts.len() / vcount)?;
    let rb = aligned_body(buf, abs, kids[2].1, kids[2].2, 16)?;
    if rb.len() != words[4] as usize * RANGE_LEN {
        return None;
    }
    let ranges: Vec<[u8; RANGE_LEN]> = rb.chunks_exact(RANGE_LEN).map(|r| r.try_into().unwrap()).collect();
    let n = ranges
        .iter()
        .map(|r| u64::from(u32_at(r, 0x34).unwrap_or(0)) + u64::from(u32_at(r, 0x0C).unwrap_or(0)))
        .max()
        .unwrap_or(0) as usize;
    let ib = aligned_body(buf, abs, kids[3].1, kids[3].2, 16)?;
    let indices = ib.get(..n * 2)?;
    if n == 0 {
        return None;
    }
    Some(Mesh { words, layout, vertices: Cow::Borrowed(verts), ranges, indices: Cow::Borrowed(indices) })
}

// ---- writing -----------------------------------------------------------------------------------------------------

struct W<'a> {
    out: &'a mut Vec<u8>,
    /// File offset of `out[0]`.
    base: usize,
}

impl W<'_> {
    fn abs(&self) -> usize {
        self.base + self.out.len()
    }
    fn begin(&mut self, id: u32) -> usize {
        self.out.extend_from_slice(&id.to_le_bytes());
        self.out.extend_from_slice(&[0; 4]);
        self.out.len()
    }
    fn end(&mut self, body: usize) {
        let n = (self.out.len() - body) as u32;
        self.out[body - 4..body].copy_from_slice(&n.to_le_bytes());
    }
    fn fill(&mut self, align: usize) {
        let to = self.abs().next_multiple_of(align);
        let n = to - self.abs();
        self.out.resize(self.out.len() + n, 0x11);
    }
    fn words(&mut self, w: &[u32]) {
        for x in w {
            self.out.extend_from_slice(&x.to_le_bytes());
        }
    }
    fn table(&mut self, id: u32, hashes: &[u32]) {
        let b = self.begin(id);
        for h in hashes {
            self.words(&[*h, 0]);
        }
        self.end(b);
    }
}

/// The name field: the first 27 bytes of the name, then zeros.
pub fn name_field(name: &str) -> [u8; NAME_FIELD] {
    let mut f = [0u8; NAME_FIELD];
    let n = name.len().min(NAME_FIELD - 1);
    f[..n].copy_from_slice(&name.as_bytes()[..n]);
    f
}

/// Appends the SOLID chunk of `s` to `out`, whose first byte is at file offset `base`.
pub fn encode_solid(s: &Solid, base: usize, out: &mut Vec<u8>) {
    let mut w = W { out, base };
    let solid = w.begin(SOLID);
    let b = w.begin(SOLID_HEADER);
    w.fill(16);
    w.words(&s.header);
    w.out.extend_from_slice(&name_field(&s.name));
    w.end(b);
    w.table(SOLID_TEXTURES, &s.textures);
    if let Some(l) = &s.light_materials {
        w.table(SOLID_LIGHT_MATERIALS, l);
    }
    if let Some(m) = &s.markers {
        let b = w.begin(SOLID_MARKERS);
        w.fill(16);
        for r in m {
            w.words(&[r.hash, r.kind, r.u_0x08, r.u_0x0c]);
            w.words(&r.matrix);
        }
        w.end(b);
    }
    let mesh = w.begin(SOLID_MESH);
    let m = &s.mesh;
    let b = w.begin(MESH_HEADER);
    w.fill(16);
    let mut words = m.words;
    words[4] = m.ranges.len() as u32;
    words[13] = m.vertex_count() as u32;
    w.words(&words);
    w.end(b);
    let b = w.begin(MESH_VERTICES);
    w.fill(128);
    w.out.extend_from_slice(&m.vertices);
    w.end(b);
    let b = w.begin(MESH_RANGES);
    w.fill(16);
    for r in &m.ranges {
        w.out.extend_from_slice(r);
    }
    w.end(b);
    let b = w.begin(MESH_INDICES);
    w.fill(16);
    w.out.extend_from_slice(&m.indices);
    if (m.indices.len() / 2) % 2 == 1 {
        w.out.extend_from_slice(&[0, 0]);
    }
    w.end(b);
    w.end(mesh);
    for (id, body) in &s.extras {
        let b = w.begin(*id);
        w.out.extend_from_slice(body);
        w.end(b);
    }
    w.end(solid);
}

/// The padding chunk (id 0, zero body) that puts the next chunk at a multiple of `align`: the shortest of 8 bytes
/// or more (meshes.md §6.2 rule 5). Nothing when already aligned.
pub fn pad_chunk(abs: usize, align: usize, out: &mut Vec<u8>) {
    let mut n = abs.next_multiple_of(align) - abs;
    if n == 0 {
        return;
    }
    if n < 8 {
        n += align;
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((n - 8) as u32).to_le_bytes());
    out.resize(out.len() + n - 8, 0);
}
