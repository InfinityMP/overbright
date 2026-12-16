//! Solid lists from the mounted base set's open files (docs/modding/asset-format/meshes.md §8): the world's stream
//! sections, the garage platforms, `GLOBAL/InGameCommon.bun` and the scene bundles read a list as its glTF file when
//! the set holds it, and as the original's chunk otherwise.

use anyhow::{Context, Result};
use ob_asset_format::meshes::{OpenList, open_numbered};
use ob_formats::formats::bundle::Chunk;
use ob_formats::formats::solid::{Solid, parse_solid_list};
use std::collections::BTreeMap;
use std::path::Path;

/// The lists of one file, handed out in the walk's order: each call to [`Lists::next`] is for the next list chunk of
/// the file, as the importer counted them.
pub struct Lists {
    open: Option<BTreeMap<usize, OpenList>>,
    n: usize,
}

impl Lists {
    /// The lists of the game file at `path` (no open lists when no set is mounted or it holds none of the file).
    pub fn of(path: &Path) -> Lists {
        Lists { open: open_numbered(path), n: 0 }
    }

    /// The solids of the next list chunk `list`.
    pub fn next(&mut self, list: Chunk<'_>) -> Result<Vec<Solid>> {
        let n = self.n;
        self.n += 1;
        match self.open.as_ref().and_then(|o| o.get(&n)) {
            Some(l) => l.solids(None).map_err(anyhow::Error::msg).with_context(|| format!("open list {n}")),
            None => parse_solid_list(list),
        }
    }
}
