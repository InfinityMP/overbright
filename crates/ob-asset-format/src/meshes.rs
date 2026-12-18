//! The meshes kind (docs/modding/asset-format/meshes.md): the solid lists of the car files (`CARS/<CAR>/GEOMETRY.BIN`,
//! the shared part groups and the rims) become one glTF file and one buffer per list; the original chunks are
//! written back from them exactly (Eq2), and the loader of the open files gives the model the engine's parser gives
//! (Eq1).
//!
//! Scope of this version: car units only; the list headers stay in the residual (kept), every solid chunk and the
//! padding between solids is decoded. A solid the writer cannot reproduce byte for byte is kept as it is.

pub mod doc;
pub mod gltf;
pub mod files;
pub mod skinned;
mod read;
mod lists;
pub use lists::{MESH_LISTS, MESH_LISTS_GLOBALB, MeshLists};

/// The names of the kinds that hold solid lists of files other than the cars'.
pub const LIST_KINDS: [&str; 2] = ["meshes-lists", "meshes-globalb"];

use crate::digest::{Alg, Digest};
use crate::graduate::{Decoded, DecodedFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{ChunkScaffold, Claim, Container, Node, Proof};
use doc::Solid as Doc;
use ob_core::cache::{Persist, Writer};
use ob_formats::formats::bundle;
use ob_formats::formats::hash::complete_truncated_name;
use ob_formats::formats::solid as engine;
use rayon::prelude::*;
use std::collections::BTreeMap;

/// A solid list's chunk.
pub const LIST: u32 = 0x8013_4000;

pub struct Meshes;

pub static MESHES: Meshes = Meshes;

fn is_geometry(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_uppercase();
    name.starts_with("GEOMETRY") && name.ends_with(".BIN")
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The alignment of solid chunks in a file (meshes.md §6.2 rule 5): 128 in car files, none elsewhere.
fn solid_align(original: &str) -> usize {
    if original.to_ascii_uppercase().starts_with("CARS/") { 128 } else { 1 }
}

fn complete(name: &str, hash: u32) -> Option<String> {
    complete_truncated_name(name, hash, 4)
}

fn item_names(file: &str, list: usize, run: usize) -> (String, String) {
    let stem = if run == 0 {
        format!("meshes/{}.{list}", file_name(file))
    } else {
        format!("meshes/{}.{list}_r{run}", file_name(file))
    };
    (format!("{stem}.gltf"), format!("{stem}.bin"))
}

/// Encodes a run of solids (with the padding between them) as the original file holds it, starting at `start`.
fn encode_run(solids: &[Doc], start: usize, align: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, s) in solids.iter().enumerate() {
        if i > 0 && align > 1 {
            let mut pad = Vec::new();
            doc::pad_chunk(start + out.len(), align, &mut pad);
            out.extend_from_slice(&pad);
        }
        doc::encode_solid(s, start, &mut out);
    }
    out
}

struct Run {
    first_offset: u64,
    count: u32,
    /// The solids of the run, by hash, in file order.
    hashes: Vec<u32>,
    items: Vec<Item>,
}

/// The runs of one list chunk: consecutive solids that the writer reproduces, with only padding chunks between.
fn list_runs(file: &str, list: usize, info_offset: u64, body: &[u8]) -> Vec<Run> {
    let base = info_offset as usize + 8;
    let mut kids = Vec::new();
    let mut at = 0usize;
    while at + 8 <= body.len() {
        let id = u32::from_le_bytes(body[at..at + 4].try_into().unwrap());
        let n = u32::from_le_bytes(body[at + 4..at + 8].try_into().unwrap()) as usize;
        if at + 8 + n > body.len() {
            break;
        }
        kids.push((at, id, 8 + n));
        at += 8 + n;
    }
    let align = solid_align(file);
    // Which solids the writer reproduces.
    let ok: Vec<bool> = kids
        .iter()
        .map(|&(off, id, len)| {
            id == doc::SOLID && {
                let chunk = &body[off..off + len];
                doc::parse_solid(chunk, base + off, &complete).is_some_and(|s| {
                    let mut out = Vec::new();
                    doc::encode_solid(&s, base + off, &mut out);
                    out == chunk
                })
            }
        })
        .collect();
    let mut runs = Vec::new();
    let mut k = 0;
    while k < kids.len() {
        if !ok[k] {
            k += 1;
            continue;
        }
        // Extend over padding chunks to the next good solid.
        let mut last = k;
        let mut j = k + 1;
        while j < kids.len() {
            if kids[j].1 == 0 {
                j += 1;
            } else if ok[j] {
                last = j;
                j += 1;
            } else {
                break;
            }
        }
        let (start, end) = (kids[k].0, kids[last].0 + kids[last].2);
        let docs: Vec<Doc> = (k..=last)
            .filter(|&i| kids[i].1 == doc::SOLID)
            .filter_map(|i| doc::parse_solid(&body[kids[i].0..kids[i].0 + kids[i].2], base + kids[i].0, &complete))
            .collect();
        let want = &body[start..end];
        let (a, b) = item_names(file, list, runs.len());
        let built = (|| {
            let (json, bin) = gltf::write_list(&docs, &b[b.rfind('/')? + 1..]).ok()?;
            // The stored form must give the original bytes back.
            let back = gltf::read_list(json.as_bytes(), &bin).ok()?;
            if encode_run(&back, base + start, align) != want {
                return None;
            }
            let tab = make_tab(json.as_bytes(), &bin, &back, base + start, align);
            let hashes: Vec<u32> = back.iter().map(Doc::hash).collect();
            Some((json, bin, tab, hashes))
        })();
        if let Some((json, bin, tab, hashes)) = built {
            runs.push(Run {
                first_offset: (base + start) as u64,
                count: (k..=last).count() as u32,
                hashes,
                items: vec![
                    Item { path: tab_path(a.trim_end_matches(".gltf")), bytes: tab, stored: true },
                    Item { path: a, bytes: json.into_bytes(), stored: true },
                    Item { path: b, bytes: bin, stored: true },
                ],
            });
        }
        k = last + 1;
    }
    runs
}

// ---- the model -------------------------------------------------------------------------------------------------

/// The engine's solids of every list of the unit, keyed `<file>.<list>`.
pub struct Lists(pub BTreeMap<String, Vec<engine::Solid>>);

impl Model for Lists {
    fn hash(&self) -> Digest {
        let mut w = Writer::default();
        for (k, v) in &self.0 {
            k.put(&mut w);
            v.put(&mut w);
        }
        Alg::Xxh3_128.of(&w.buf)
    }
}

fn f32s(b: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// The engine's `Solid` from a decoded one (what `parse_solid` gives for the same chunk).
pub fn engine_solid(d: &Doc) -> engine::Solid {
    let m = &d.mesh;
    // The engine's parser reads a skinned mesh's 60-byte vertices as a run of 36-byte ones (the character loader
    // reads the real ones, `ob_assets::character`): the model is kept equal to it.
    let stride = if m.layout == doc::Layout::Skinned60 { 36 } else { m.layout.stride() };
    let lit = stride >= 36;
    let (color, uv) = if lit { (24, 28) } else { (12, 16) };
    let n = m.vertex_count();
    let mut vertices = Vec::with_capacity(n);
    let whole = &m.vertices[..(n * stride).min(m.vertices.len())];
    let mut normals = Vec::new();
    for v in whole.chunks_exact(stride) {
        vertices.push(engine::Vertex {
            position: [f32s(v, 0), f32s(v, 4), f32s(v, 8)],
            color: [v[color], v[color + 1], v[color + 2], v[color + 3]],
            uv: [f32s(v, uv), f32s(v, uv + 4)],
        });
        if lit {
            normals.push([f32s(v, 12), f32s(v, 16), f32s(v, 20)]);
        }
    }
    let indices: Vec<u16> = m.indices.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let word = |r: &[u8; doc::RANGE_LEN], at: usize| u32::from_le_bytes(r[at..at + 4].try_into().unwrap());
    let materials = m
        .ranges
        .iter()
        .map(|r| engine::Material {
            texture_slot: r[0x1C],
            light_material: r[0x20],
            first_index: word(r, 0x34),
            index_count: word(r, 0x0C),
            flags: word(r, 0x38),
        })
        .collect();
    let h = &d.header;
    let fl = |i: usize| f32::from_bits(h[i]);
    let origin = glam::Vec3::new(fl(28), fl(29), fl(30));
    let mut markers = Vec::new();
    let mut light_markers = Vec::new();
    for mk in d.markers.iter().flatten() {
        markers.push((mk.hash, std::array::from_fn(|i| f32::from_bits(mk.matrix[i]))));
        let t = glam::Vec3::new(
            f32::from_bits(mk.matrix[12]),
            f32::from_bits(mk.matrix[13]),
            f32::from_bits(mk.matrix[14]),
        );
        light_markers.push((mk.kind, t - origin));
    }
    engine::Solid {
        name: d.name.clone(),
        hash: d.hash(),
        bbox_min: [fl(8), fl(9), fl(10)],
        bbox_max: [fl(12), fl(13), fl(14)],
        textures: d.textures.clone(),
        vertices,
        normals,
        light_materials: d.light_materials.clone().unwrap_or_default(),
        indices,
        materials,
        mesh_flags: m.flags(),
        markers,
        light_markers,
    }
}

// ---- the loader index ------------------------------------------------------------------------------------------

/// What the loader needs of a solid besides its vertex and index arrays, in a flat encoding: derived from the glTF
/// file, never read for anything else, and used only while it names the glTF file's own digest. A glTF file edited
/// by hand (or any file without an index) is read the slow way, with the same result.
struct Row {
    solid: engine::Solid,
    stride: u32,
    vertices: (u64, u64),
    indices: (u64, u64),
}

ob_core::persist!(Row { solid, stride, vertices, indices });

const TAB_MAGIC: &[u8; 8] = b"OBMTAB02";

fn tab_path(stem: &str) -> String {
    format!("{stem}.tab")
}

fn gltf_digest(json: &[u8]) -> u64 {
    xxhash_rust::xxh3::xxh3_64(json)
}

fn offset_in(whole: &[u8], part: &[u8]) -> u64 {
    if part.is_empty() {
        return 0;
    }
    (part.as_ptr() as usize - whole.as_ptr() as usize) as u64
}

/// Where the vertex and index arrays lie in the run's encoded bytes: the run encoded with every array zero and with
/// every array 0xFF differs exactly there. None when the two do not differ in as many separate stretches of the
/// arrays' lengths as there are arrays.
fn array_holes(docs: &[Doc], start: usize, align: usize) -> Option<Vec<(usize, usize)>> {
    let fill = |v: u8| -> Vec<u8> {
        let filled: Vec<Doc> = docs
            .iter()
            .map(|d| {
                let mut c = d.clone();
                c.mesh.vertices = std::borrow::Cow::Owned(vec![v; d.mesh.vertices.len()]);
                c.mesh.indices = std::borrow::Cow::Owned(vec![v; d.mesh.indices.len()]);
                c
            })
            .collect();
        encode_run(&filled, start, align)
    };
    let (zero, full) = (fill(0), fill(0xFF));
    if zero.len() != full.len() {
        return None;
    }
    let mut holes = Vec::new();
    let mut at = 0;
    while at < zero.len() {
        if zero[at] == full[at] {
            at += 1;
            continue;
        }
        let from = at;
        while at < zero.len() && zero[at] != full[at] {
            at += 1;
        }
        holes.push((from, at - from));
    }
    let want: Vec<usize> =
        docs.iter().flat_map(|d| [d.mesh.vertices.len(), d.mesh.indices.len()]).filter(|&n| n > 0).collect();
    (holes.len() == want.len() && holes.iter().map(|h| h.1).eq(want.iter().copied())).then_some(holes)
}

/// What the loader needs of a solid besides its vertex and index arrays, in a flat encoding (format 2), and the run's
/// encoded bytes with the arrays cut out: derived from the glTF file, never read for anything else, and used only
/// while it names the glTF file's own digest (or the set's verified bundle holds both). A glTF file edited by hand (or
/// any file without an index) is read the slow way, with the same result.
///
/// ```text
/// "OBMTAB02"  u64 digest of the glTF file  u32 solids  u64 buffer length
/// u32 hash[solids]  u32 row end[solids]  rows (a `Row` each)
/// u64 start of the run in the original file  u32 arrays  { u64 position, u64 buffer offset, u64 length }[arrays]
/// u64 skeleton length  skeleton (the run's bytes without the arrays)
/// ```
fn make_tab(json: &[u8], bin: &[u8], docs: &[Doc], start: usize, align: usize) -> Vec<u8> {
    let rows: Vec<Vec<u8>> = docs
        .iter()
        .map(|d| {
            let mut solid = engine_solid(d);
            solid.vertices = Vec::new();
            solid.normals = Vec::new();
            solid.indices = Vec::new();
            let mut w = Writer::default();
            Row {
                solid,
                stride: d.mesh.layout.stride() as u32,
                vertices: (offset_in(bin, &d.mesh.vertices), d.mesh.vertices.len() as u64),
                indices: (offset_in(bin, &d.mesh.indices), d.mesh.indices.len() as u64),
            }
            .put(&mut w);
            w.buf
        })
        .collect();
    let mut t = TAB_MAGIC.to_vec();
    t.extend_from_slice(&gltf_digest(json).to_le_bytes());
    t.extend_from_slice(&(docs.len() as u32).to_le_bytes());
    t.extend_from_slice(&(bin.len() as u64).to_le_bytes());
    for d in docs {
        t.extend_from_slice(&d.hash().to_le_bytes());
    }
    let mut end = 0u32;
    for r in &rows {
        end += r.len() as u32;
        t.extend_from_slice(&end.to_le_bytes());
    }
    for r in &rows {
        t.extend_from_slice(r);
    }
    // The arrays in the order the encoder writes them, and the run without them.
    let encoded = encode_run(docs, start, align);
    let holes = array_holes(docs, start, align).filter(|_| !encoded.is_empty());
    let arrays: Vec<&[u8]> =
        docs.iter().flat_map(|d| [&d.mesh.vertices[..], &d.mesh.indices[..]]).filter(|a| !a.is_empty()).collect();
    t.extend_from_slice(&(start as u64).to_le_bytes());
    let holes = holes.unwrap_or_default();
    t.extend_from_slice(&(holes.len() as u32).to_le_bytes());
    let mut skeleton = Vec::new();
    let mut at = 0;
    for (&(pos, len), a) in holes.iter().zip(&arrays) {
        t.extend_from_slice(&(pos as u64).to_le_bytes());
        t.extend_from_slice(&offset_in(bin, a).to_le_bytes());
        t.extend_from_slice(&(len as u64).to_le_bytes());
        skeleton.extend_from_slice(&encoded[at..pos]);
        at = pos + len;
    }
    skeleton.extend_from_slice(&encoded[at..]);
    t.extend_from_slice(&(skeleton.len() as u64).to_le_bytes());
    t.extend_from_slice(&skeleton);
    t
}

/// A loader index, parsed to its sections.
struct TabView<'a> {
    digest: u64,
    solids: usize,
    bin_len: u64,
    hashes: &'a [u8],
    ends: &'a [u8],
    rows: &'a [u8],
    /// The part after the rows: start, arrays, skeleton.
    rebuild: &'a [u8],
}

fn le32(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap())
}

fn le64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

fn tab_view(tab: &[u8]) -> Option<TabView<'_>> {
    let rest = tab.strip_prefix(TAB_MAGIC)?;
    let digest = le64(rest, 0)?;
    let solids = u32::from_le_bytes(rest.get(8..12)?.try_into().ok()?) as usize;
    let bin_len = le64(rest, 12)?;
    let rest = rest.get(20..)?;
    // The count is the file's: every range is checked against what the index holds before it is used.
    let hashes = rest.get(..solids.checked_mul(4)?)?;
    let ends = rest.get(solids * 4..solids.checked_mul(8)?)?;
    let rest = rest.get(solids * 8..)?;
    let rows_len = if solids == 0 { 0 } else { le32(ends, solids - 1) as usize };
    Some(TabView { digest, solids, bin_len, hashes, ends, rows: rest.get(..rows_len)?, rebuild: rest.get(rows_len..)? })
}

/// The buffer size from which a list's solids are decoded on the thread pool.
const PAR_MIN_BUFFER: usize = 24 << 20;

/// The solids of a list through its index; None when the index is absent, stale or damaged. `want` keeps only the
/// solids whose hash it accepts (the others' rows are not decoded, nor their vertex and index arrays touched).
/// `trusted`: the glTF file is the set's own, verified at mount, so its digest is not checked (nothing reads it).
fn solids_by_tab(
    json: &[u8],
    bin: &[u8],
    tab: &[u8],
    want: Option<&(dyn Fn(u32) -> bool + Sync)>,
    trusted: bool,
) -> Option<Vec<engine::Solid>> {
    let t = tab_view(tab)?;
    if t.bin_len != bin.len() as u64 || (!trusted && t.digest != gltf_digest(json)) {
        return None;
    }
    let picked: Vec<usize> = (0..t.solids).filter(|&i| want.is_none_or(|w| w(le32(t.hashes, i)))).collect();
    let one = |i: usize| {
        let from = if i == 0 { 0 } else { le32(t.ends, i - 1) as usize };
        let mut r = ob_core::cache::Reader::new(t.rows.get(from..le32(t.ends, i) as usize)?);
        let Row { mut solid, stride, vertices, indices } = Row::get(&mut r).ok()?;
        // A row ends where its end offset says.
        if !r.done() {
            return None;
        }
        let v = span(bin, vertices)?;
        let ix = span(bin, indices)?;
        fill_vertices(&mut solid, stride as usize, v, ix);
        Some(solid)
    };
    // A car's list is a few milliseconds of work: waking the pool for it costs more than it saves (twice the CPU time
    // of the same decode in one thread, measured), so only a big buffer is split, in chunks of whole solids.
    if bin.len() < PAR_MIN_BUFFER {
        return picked.into_iter().map(one).collect();
    }
    picked.into_par_iter().with_min_len(32).map(one).collect()
}

/// The run's original bytes from its index: the skeleton with the arrays copied from the buffer. None when the
/// index is absent, stale (another glTF file, another start) or damaged.
fn encode_by_tab(json: &[u8], bin: &[u8], tab: &[u8], start: usize, trusted: bool, out: &mut Vec<u8>) -> Option<()> {
    let t = tab_view(tab)?;
    if t.bin_len != bin.len() as u64 || (!trusted && t.digest != gltf_digest(json)) {
        return None;
    }
    let r = t.rebuild;
    if le64(r, 0)? != start as u64 {
        return None;
    }
    let n = u32::from_le_bytes(r.get(8..12)?.try_into().ok()?) as usize;
    let table = r.get(12..n.checked_mul(24)?.checked_add(12)?)?;
    let skel_len = le64(r, 12 + n * 24)? as usize;
    let skeleton = r.get(20 + n * 24..)?;
    if skeleton.len() != skel_len || n == 0 {
        return None;
    }
    let (mut at, base) = (0usize, out.len());
    for h in table.chunks_exact(24) {
        let (pos, off, len) = (le64(h, 0)? as usize, le64(h, 8)? as usize, le64(h, 16)? as usize);
        let lit = pos.checked_sub(out.len() - base)?;
        out.extend_from_slice(skeleton.get(at..at.checked_add(lit)?)?);
        at += lit;
        out.extend_from_slice(bin.get(off..off.checked_add(len)?)?);
    }
    out.extend_from_slice(skeleton.get(at..)?);
    Some(())
}

/// The `(offset, length)` range of `bin` an index row names; None when it does not fit (or overflows).
fn span(bin: &[u8], (at, len): (u64, u64)) -> Option<&[u8]> {
    let at = usize::try_from(at).ok()?;
    bin.get(at..at.checked_add(usize::try_from(len).ok()?)?)
}

fn fill_vertices(s: &mut engine::Solid, stride: usize, v: &[u8], i: &[u8]) {
    if stride == 0 {
        return;
    }
    // A skinned mesh reads as the engine's parser reads it ([`engine_solid`]).
    let (stride, v) = if stride == 60 { (36, &v[..v.len() / 60 * 36]) } else { (stride, v) };
    let (color, uv) = if stride == 36 { (24, 28) } else { (12, 16) };
    s.vertices.reserve_exact(v.len() / stride);
    for c in v.chunks_exact(stride) {
        s.vertices.push(engine::Vertex {
            position: [f32s(c, 0), f32s(c, 4), f32s(c, 8)],
            color: [c[color], c[color + 1], c[color + 2], c[color + 3]],
            uv: [f32s(c, uv), f32s(c, uv + 4)],
        });
    }
    if stride == 36 {
        s.normals.extend(v.chunks_exact(36).map(|c| [f32s(c, 12), f32s(c, 16), f32s(c, 20)]));
    }
    s.indices.extend(i.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])));
}

// ---- the game's reader of the open files -------------------------------------------------------------------------

/// One solid list of a graduated car file as the mounted layer holds it: the glTF file, its buffer and its loader
/// index (absent: the list is read the slow way, with the same result).
pub struct OpenList {
    json: ob_core::game_fs::Mapped,
    bin: ob_core::game_fs::Mapped,
    tab: Option<ob_core::game_fs::Mapped>,
}

/// The solid lists of the game file at `path` (`CARS/<NAME>/GEOMETRY.BIN`, a shared part file or a rim file) in
/// the file's order, when the mounted base set holds them as open files; None otherwise (no set, a car the set has
/// not graduated, an added car, a file replaced in the game folder): the game then reads the original file. The
/// solids of the lists, in order, are the solids the engine's parser gives for the file (Eq1).
pub fn open_lists(path: &std::path::Path) -> Option<Vec<OpenList>> {
    Some(open_keyed(path)?.into_values().collect())
}

/// The lists of a file that is not a car file, by their number in the file (the `<n>` of `meshes/<FILE>.<n>.gltf`:
/// the lists of the file in the walk's order). A list the set does not hold has no entry: the file holds it. None
/// when the set holds no list of the file.
pub fn open_numbered(path: &std::path::Path) -> Option<BTreeMap<usize, OpenList>> {
    let all = open_keyed(path)?;
    // These files' lists are taken whole: one run each.
    if all.keys().any(|&(_, run)| run != 0) {
        return None;
    }
    Some(all.into_iter().map(|((n, _), l)| (n as usize, l)).collect())
}

fn open_keyed(path: &std::path::Path) -> Option<BTreeMap<(u32, u32), OpenList>> {
    let mut stems: BTreeMap<(u32, u32), [Option<ob_core::game_fs::Mapped>; 3]> = BTreeMap::new();
    for (rest, bytes) in ob_core::game_fs::items_of(path, "meshes") {
        let (stem, ext) = rest.rsplit_once('.')?;
        let (n, run) = match stem.split_once("_R") {
            Some((n, r)) => (n.parse().ok()?, r.parse().ok()?),
            None => (stem.parse().ok()?, 0),
        };
        let at = match ext {
            "GLTF" => 0,
            "BIN" => 1,
            "TAB" => 2,
            _ => continue,
        };
        stems.entry((n, run)).or_default()[at] = Some(bytes);
    }
    if stems.is_empty() {
        return None;
    }
    stems.into_iter().map(|(k, [json, bin, tab])| Some((k, OpenList { json: json?, bin: bin?, tab }))).collect()
}

impl OpenList {
    /// The list's solids as stored (the character loader reads the skinned vertices from these).
    pub fn docs(&self) -> Result<Vec<doc::Solid<'_>>, String> {
        gltf::read_list(&self.json, &self.bin)
    }

    /// The list's solids, only those whose hash `want` accepts when it is given.
    pub fn solids(&self, want: Option<&(dyn Fn(u32) -> bool + Sync)>) -> Result<Vec<engine::Solid>, String> {
        if let Some(t) = &self.tab
            && let Some(s) = solids_by_tab(&self.json, &self.bin, t, want, true)
        {
            return Ok(s);
        }
        let docs = gltf::read_list(&self.json, &self.bin)?;
        Ok(docs.par_iter().filter(|d| want.is_none_or(|w| w(d.hash()))).map(engine_solid).collect())
    }
}

/// Writes the chunks of a decoded run from its glTF file, buffer and (when it matches) loader index.
fn encode_node(items: &dyn ItemSet, original: &str, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
    let [g, b] = &node.items[..] else { return Err("a mesh run names a glTF file and its buffer".into()) };
    let json = items.get(g).ok_or_else(|| format!("no item {g}"))?;
    let bin = items.get(b).ok_or_else(|| format!("no item {b}"))?;
    let tab = items.get(&tab_path(g.trim_end_matches(".gltf")));
    if let Some(t) = &tab
        && encode_by_tab(&json, &bin, t, node.offset as usize, items.verified(), out).is_some()
    {
        return Ok(());
    }
    let solids = gltf::read_list(&json, &bin)?;
    out.extend_from_slice(&encode_run(&solids, node.offset as usize, solid_align(original)));
    Ok(())
}

impl Kind for Meshes {
    fn name(&self) -> &'static str {
        "meshes"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[("CARS/WHEELS/GEOMETRY*.BIN", 1_150), ("CARS/*/GEOMETRY*.BIN", 1_500)], crate::graduate::estimate::PLAIN)
    }
    fn since_epoch(&self) -> u32 {
        3
    }
    fn version(&self) -> u32 {
        // 2: the loader index holds the run's bytes without the arrays and a row table (format 2).
        2
    }
    fn scope(&self) -> crate::graduate::multi::Scope {
        crate::graduate::multi::Scope::new(&["cars-*"])
            .units_except(&["cars-common"])
            .files(&["CARS/*"])
            .files_except(&["CARS/*/TEXTURES.BIN", "CARS/*/VINYLS.BIN", "CARS/TEXTURES.BIN"])
    }

    fn decode(&self, input: &UnitInput) -> Result<Decoded, String> {
        self.decode_plugged(input, &crate::graduate::multi::NoPlug)
    }

    fn decode_plugged(&self, input: &UnitInput, plug: &dyn crate::graduate::multi::Plug) -> Result<Decoded, String> {
        let mut d = Decoded::default();
        for f in &input.files {
            let mut list = 0usize;
            let mut runs: BTreeMap<u64, Run> = BTreeMap::new();
            let geometry = is_geometry(f.path);
            let sc = ChunkScaffold::build(&f.bytes, "kept", &mut |c| {
                if let Some(claim) = plug.claim(f, c) {
                    return claim;
                }
                if geometry && c.id == LIST && c.is_container {
                    for r in list_runs(f.path, list, c.offset, c.body) {
                        runs.insert(r.first_offset, r);
                    }
                    list += 1;
                    return Claim::Default;
                }
                if let Some(r) = runs.remove(&c.offset) {
                    let items = vec![r.items[1].path.clone(), r.items[2].path.clone()];
                    d.items.extend(r.items);
                    return Claim::Decode { count: r.count, items, proof: Proof::Bytes, patches: vec![] };
                }
                Claim::Default
            })
            .map_err(|r| r.to_string())?;
            d.files.push(DecodedFile {
                original: f.path.to_string(),
                container: Container::Chunks,
                content_size: f.bytes.len() as u64,
                content_digest: Alg::Xxh3_128.of(&f.bytes),
                nodes: sc.nodes,
                kept: sc.kept,
            });
        }
        Ok(d)
    }

    fn encode(
        &self,
        _unit: &str,
        items: &dyn ItemSet,
        original: &str,
        node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        encode_node(items, original, node, out)
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in input.files.iter().filter(|f| is_geometry(f.path)) {
            let mut n = 0;
            for c in bundle::chunks(&f.bytes, 0).filter(|c| c.id == LIST) {
                let solids = engine::parse_solid_list(c).map_err(|e| format!("{}: {e:#}", f.path))?;
                m.insert(format!("meshes/{}.{n}", file_name(f.path)), solids);
                n += 1;
            }
        }
        Ok(Box::new(Lists(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let stems: Vec<String> = items
            .paths()
            .into_iter()
            .filter(|p| p.ends_with(".gltf"))
            .map(|p| p.trim_end_matches(".gltf").to_string())
            .collect();
        let lists: Vec<Result<(String, Vec<engine::Solid>), String>> = stems
            .into_par_iter()
            .map(|stem| {
                let json = items.get(&format!("{stem}.gltf")).ok_or("item vanished")?;
                let bin = items.get(&format!("{stem}.bin")).ok_or_else(|| format!("no buffer of {stem}"))?;
                let tab = items.get(&tab_path(&stem));
                let solids = match tab.and_then(|t| solids_by_tab(&json, &bin, &t, None, false)) {
                    Some(s) => s,
                    None => gltf::read_list(&json, &bin)?.par_iter().map(engine_solid).collect(),
                };
                Ok((stem, solids))
            })
            .collect();
        let mut m = BTreeMap::new();
        for l in lists {
            let (k, v) = l?;
            m.entry(k).or_insert_with(Vec::new).extend(v);
        }
        Ok(Box::new(Lists(m)))
    }
}

#[cfg(test)]
mod tests;
