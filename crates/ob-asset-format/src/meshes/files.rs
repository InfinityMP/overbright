//! The solid lists of a game file as the game loads them: each list from its glTF file when the mounted base set holds it
//! (docs/modding/asset-format/meshes.md §8), else from the original's chunk; and what the cars' loader asks of a
//! geometry file beside its solids (the markers and the body's translation, which the glTF files do not give the engine
//! yet: they are read from the file's bytes, which a set gives back exactly).

use super::{OpenList, open_lists, open_numbered};
use ob_formats::formats::bundle::{self, Chunk, id};
use ob_formats::formats::reader::read_u32;
use ob_formats::formats::solid as engine;
use ob_formats::formats::solid_data::Solid;
use std::collections::BTreeMap;
use std::path::Path;

/// The solid lists of one file that is no car file, in the walk's order: the stream sections, the garage platforms,
/// `GLOBAL/InGameCommon.bun`, the scene bundles.
pub struct FileLists<'a> {
    open: Option<BTreeMap<usize, OpenList>>,
    lists: std::iter::Enumerate<std::vec::IntoIter<Chunk<'a>>>,
}

impl<'a> FileLists<'a> {
    /// The lists of the game file at `path`, whose bytes are `data`.
    pub fn of(path: &Path, data: &'a [u8]) -> FileLists<'a> {
        FileLists { open: open_numbered(path), lists: lists_of(data).into_iter().enumerate() }
    }
}

impl Iterator for FileLists<'_> {
    type Item = Result<Vec<Solid>, String>;

    fn next(&mut self) -> Option<Self::Item> {
        let (n, list) = self.lists.next()?;
        Some(match self.open.as_ref().and_then(|o| o.get(&n)) {
            Some(l) => l.solids(None).map_err(|e| format!("open list {n}: {e}")),
            None => engine::parse_solid_list(list).map_err(|e| format!("{e:#}")),
        })
    }
}

fn lists_of(data: &[u8]) -> Vec<Chunk<'_>> {
    let mut lists = Vec::new();
    bundle::walk(bundle::chunks(data, 0), &mut |c| {
        if c.id == id::SOLID_LIST {
            lists.push(c);
        }
    });
    lists
}

/// A car file's solid lists: at its top level.
fn car_lists(geometry: &[u8]) -> impl Iterator<Item = Chunk<'_>> {
    bundle::chunks(geometry, 0).filter(|c| c.id == id::SOLID_LIST)
}

/// Every solid of a car's geometry file from its original bytes (what [`open_car_solids`] gives for a graduated car).
pub fn car_solids(geometry: &[u8]) -> Result<Vec<Solid>, String> {
    let mut out = Vec::new();
    for l in car_lists(geometry) {
        out.extend(engine::parse_solid_list(l).map_err(|e| format!("{e:#}"))?);
    }
    Ok(out)
}

/// Every solid of the car file at `path` from its glTF files; `None` when the mounted set does not hold them (or one
/// does not read): the game then reads the original ([`car_solids`]).
pub fn open_car_solids(path: &Path) -> Option<Vec<Solid>> {
    let mut out = Vec::new();
    for l in open_lists(path)? {
        out.extend(l.solids(None).ok()?);
    }
    Some(out)
}

/// A marker: its name's hash and its column-major car-space matrix.
pub type Marker = (u32, [f32; 16]);

/// The position markers of the solid `hash` of a car's geometry file (0x488FA0 searches them by name hash).
pub fn markers(geometry: &[u8], hash: u32) -> Vec<Marker> {
    car_lists(geometry).flat_map(|l| engine::solid_markers(l, hash)).collect()
}

/// The translation of the solid `hash` of a car's geometry file (its header's +0x70, 0x6389A0).
pub fn translation(geometry: &[u8], hash: u32) -> Option<glam::Vec3> {
    car_lists(geometry).find_map(|l| engine::solid_translation(l, hash))
}

/// The solids of a shared part file's original bytes by hash, parsed only when asked for: the files hold 79 MB of
/// models of which a car takes a few.
pub struct PartFile<'a>(Vec<Vec<(u32, Chunk<'a>)>>);

impl<'a> PartFile<'a> {
    /// The index of the file's bytes: each list's solids that have a header.
    pub fn of(data: &'a [u8]) -> PartFile<'a> {
        let solids = |l: Chunk<'a>| -> Vec<(u32, Chunk<'a>)> {
            l.children()
                .filter(|c| c.id == id::SOLID)
                .filter_map(|c| {
                    c.child(id::SOLID_HEADER)
                        .filter(|h| h.aligned(16).len() >= 0x14)
                        .map(|h| (read_u32(h.aligned(16), 0x10), c))
                })
                .collect()
        };
        PartFile(lists_of(data).into_iter().map(solids).collect())
    }

    /// How many lists the file has.
    pub fn lists(&self) -> usize {
        self.0.len()
    }

    /// The hashes of each list's solids.
    pub fn hashes(&self) -> Vec<Vec<u32>> {
        self.0.iter().map(|l| l.iter().map(|e| e.0).collect()).collect()
    }

    /// The solids of list `n` whose hash `want` accepts, in the file's order.
    pub fn pick(&self, n: usize, want: &dyn Fn(u32) -> bool) -> Result<Vec<Solid>, String> {
        let pick = self.0[n].iter().filter(|e| want(e.0)).map(|e| e.1).collect();
        engine::parse_in_order(pick).map_err(|e| format!("{e:#}"))
    }
}
