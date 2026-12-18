//! The solid lists that are not car files (meshes.md §1, §8): the world's stream sections (`TRACKS/STREAM*.BUN`), the
//! garage platforms (`FRONTEND/PLATFORMS/*.BIN`), the scene bundles (`NIS/Scene_*_BundleB.bun`), `GLOBAL/InGameCommon.bun`
//! and, as a plug-in of the cars kind, `GLOBAL/GLOBALB.BUN`.
//!
//! These files are shared with other kinds (scenery, texture packs, career), so the lists are claimed by chunk: a
//! session is asked about every list (`0x80134000`) and solid (`0x80134010`) chunk. A list is taken **whole or not at
//! all**: when the writer reproduces every solid of it and the run comes back byte for byte, the list becomes
//! `meshes/<FILE>.<n>.gltf`, `.bin` and `.tab` (`<n>` counts the lists of the file in the walk's order, the lists
//! that are not taken included); any other list stays kept bytes. A loader therefore finds a list either as an item or,
//! with that number missing, in the file.
//!
//! Not here: `FrontB.lzc` and `InGameCommon.lzc` (whole-file JDLZ, kept; the original game's twin of
//! `InGameCommon.bun` is not read) and `GlobalB.lzc` (the cars kind's: its content is `GLOBALB.BUN`).

use super::*;
use crate::graduate::InputFile;
use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::residual::{ChunkInfo, Claim, Proof};
use ob_formats::formats::bundle::{chunks as chunk_iter, walk};
use std::collections::HashMap;

const SOLID: u32 = doc::SOLID;

/// How many solid chunks a list body holds.
fn solid_count(body: &[u8]) -> usize {
    let mut n = 0;
    let mut at = 0;
    while at + 8 <= body.len() {
        let id = u32::from_le_bytes(body[at..at + 4].try_into().unwrap());
        let len = u32::from_le_bytes(body[at + 4..at + 8].try_into().unwrap()) as usize;
        if id == SOLID {
            n += 1;
        }
        at += 8 + len;
    }
    n
}

/// The run of a list when the writer reproduces the whole list (one run holding every solid), else none.
fn full_run(file: &str, list: usize, offset: u64, body: &[u8]) -> Option<Run> {
    let n = solid_count(body);
    if n == 0 {
        return None;
    }
    let mut runs = list_runs(file, list, offset, body);
    let r = runs.pop().filter(|r| runs.is_empty() && r.hashes.len() == n)?;
    Some(r)
}

struct ListSession {
    file: String,
    list: usize,
    runs: HashMap<u64, Run>,
}

impl Session for ListSession {
    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        if self.file != file.path {
            self.file = file.path.to_string();
            self.list = 0;
            self.runs.clear();
        }
        if c.id == LIST {
            let n = self.list;
            self.list += 1;
            if let Some(r) = full_run(file.path, n, c.offset, c.body) {
                self.runs.insert(r.first_offset, r);
            }
            return None;
        }
        let r = self.runs.remove(&c.offset)?;
        let names = vec![r.items[1].path.clone(), r.items[2].path.clone()];
        Some(Taken {
            claim: Claim::Decode { count: r.count, items: names, proof: Proof::Bytes, patches: vec![] },
            items: r.items,
        })
    }
}

/// The item stem of the lists of the file `name`, as the loader index names it: `meshes/<name>.`.
fn is_globalb_item(path: &str) -> bool {
    path.to_ascii_uppercase().starts_with("MESHES/GLOBALB.BUN.")
}

/// The solid lists of the files that are not car files. One kind has one scope, so the plug-in of the cars kind has
/// a second name ([`MESH_LISTS_GLOBALB`]); both read and write the same items.
pub struct MeshLists {
    name: &'static str,
    globalb: bool,
}

pub static MESH_LISTS: MeshLists = MeshLists { name: "meshes-lists", globalb: false };
pub static MESH_LISTS_GLOBALB: MeshLists = MeshLists { name: "meshes-globalb", globalb: true };

impl MeshLists {
    fn mine(&self, path: &str) -> bool {
        is_globalb_item(path) == self.globalb
    }
}

impl Kind for MeshLists {
    fn name(&self) -> &'static str {
        self.name
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }
    fn since_epoch(&self) -> u32 {
        4
    }
    fn version(&self) -> u32 {
        1
    }
    fn scope(&self) -> Scope {
        let ids = Chunks::Ids(&[LIST, SOLID]);
        if self.globalb {
            Scope::new(&["global"]).files(&["GLOBAL/GLOBALB.BUN"]).chunks(ids).within("cars")
        } else {
            Scope::new(&["world-*", "frontend", "scenes", "global"])
                .files(&[
                    "TRACKS/STREAM*.BUN",
                    "FRONTEND/PLATFORMS/*.BIN",
                    "NIS/Scene_*_BundleB.bun",
                    "GLOBAL/InGameCommon.bun",
                ])
                .chunks(ids)
        }
    }
    fn session<'a>(&'a self, _input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(ListSession { file: String::new(), list: 0, runs: HashMap::new() }))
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
        for f in &input.files {
            let wanted = is_globalb_item(&format!("meshes/{}.", file_name(f.path))) == self.globalb;
            if !wanted || !self.in_scope(f.path) {
                continue;
            }
            let mut n = 0;
            let mut err = None;
            walk(chunk_iter(&f.bytes, 0), &mut |c| {
                if c.id != LIST {
                    return;
                }
                let k = n;
                n += 1;
                if full_run(f.path, k, c.offset as u64 - 8, c.body).is_some() {
                    match engine::parse_solid_list(c) {
                        Ok(s) => {
                            m.insert(format!("meshes/{}.{k}", file_name(f.path)), s);
                        }
                        Err(e) => err = Some(format!("{}: {e:#}", f.path)),
                    }
                }
            });
            if let Some(e) = err {
                return Err(e);
            }
        }
        Ok(Box::new(Lists(m)))
    }
    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        open_model(items, |p| self.mine(p))
    }
}

impl MeshLists {
    /// Whether the kind's scope names this file (the files of a unit it shares with other kinds are all offered).
    fn in_scope(&self, path: &str) -> bool {
        self.scope().matches_file(path)
    }
}

/// The solid lists of the items accepted by `take`, as the loader of the open files reads them.
pub(super) fn open_model(items: &dyn ItemSet, take: impl Fn(&str) -> bool + Sync) -> Result<Box<dyn Model>, String> {
    let stems: Vec<String> = items
        .paths()
        .into_iter()
        .filter(|p| p.starts_with("meshes/") && p.ends_with(".gltf") && take(p))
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

#[cfg(test)]
mod tests;
