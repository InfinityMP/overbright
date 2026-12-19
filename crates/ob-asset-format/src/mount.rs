//! Mounting a finished base set as the game's asset layer (import.md §13 "Reading through the asset layer";
//! layout.md §5 "Verification on mount").
//!
//! [`BaseSet::open`] reads `import.toml`, refuses a set made by a newer importer (`VER.4`) or one whose checks did
//! not pass, maps every listed bundle (missing or of another size: `LAY.3`), verifies each bundle's digest against
//! the record unless its size, modification time and inode match the stamp of an earlier verification (kept in the
//! cache folder when one is given), and indexes every stage-0 kept file (a stored, aligned entry of the recorded
//! size). The set then answers [`ob_core::game_fs::Layer::get`] with slices of the maps: the original's bytes, so the
//! game's parsers run on them unchanged.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::anim::banks::{ANIM_BANKS, ANIM_GLOBALB, ANIM_PARTS};
use crate::bundle::{self, Bundle};
use crate::digest::Digest;
use crate::import::{self, kept_path, unit_of};
use crate::{Refusal, Rule};

mod world_open;

/// How the set holds a game file: kept (stage 0: a slice of the bundle) or rebuilt on first use from a graduated
/// unit's maps, residual and items (the original's bytes, byte for byte).
enum Held {
    Kept(ob_core::game_fs::Mapped),
    Rebuilt(std::sync::Arc<Rebuilt>),
}

impl Held {
    fn len(&self) -> usize {
        match self {
            Held::Kept(m) => m.len(),
            Held::Rebuilt(r) => r.size as usize,
        }
    }

    fn get(&self) -> Option<ob_core::game_fs::Mapped> {
        match self {
            Held::Kept(m) => Some(m.clone()),
            Held::Rebuilt(r) => r.get(),
        }
    }
}

/// A file of a graduated unit, rebuilt when the game first asks for it and kept in an anonymous read-only map.
/// A file whose original is not rebuilt (compressed in the original, or a kind whose loader reads the items) is
/// answered as not held: the kind's own loader reads the open files.
struct Rebuilt {
    bundle: std::sync::Arc<Bundle>,
    kind: &'static dyn crate::graduate::Kind,
    unit: String,
    original: String,
    size: u64,
    cell: std::sync::OnceLock<Option<ob_core::game_fs::Mapped>>,
    /// The file as an open-file reader gets it ([`Rebuilt::get_open`]).
    open_cell: std::sync::OnceLock<Option<ob_core::game_fs::Mapped>>,
    /// The file as parts, when it is made of stored items ([`crate::graduate::piece_specs`]): an archive of streams is
    /// read in place, not rebuilt in one buffer.
    pieces_cell: std::sync::OnceLock<Option<ob_core::game_fs::Pieces>>,
}

/// Whether the game file `key` (upper case) is a route file: `Routes*.BIN`, `Paths*.BIN` or `TrackPosMarkers*.BIN` of
/// a `TRACKS/ROUTES<REGION>/` folder, the files of the roads, route-paths and track-markers kinds.
fn is_route_key(key: &str) -> bool {
    let parts: Vec<&str> = key.split('/').collect();
    let [top, dir, file] = parts[..] else { return false };
    top == "TRACKS"
        && dir.len() > 6
        && dir.starts_with("ROUTES")
        && file.ends_with(".BIN")
        && (file.starts_with("ROUTES") || file.starts_with("PATHS") || file.starts_with("TRACKPOSMARKERS"))
}

impl Rebuilt {
    /// The stored entries the open read of this route file touches: its items under `world/<R>/routes/` (`ai/<name>.*`,
    /// `roads/<trk>.*`, `markers/<name>.*`, the region's `paths.toml`) and its residual map and kept bytes.
    fn parts(&self) -> Option<Vec<ob_core::game_fs::Mapped>> {
        if !self.kind.serves_original_file(&self.original) {
            return None;
        }
        let map = self.bundle.shared_map()?;
        let parts: Vec<&str> = self.original.split('/').collect();
        let [_, dir, file] = parts[..] else { return None };
        let region = dir.get(6..)?;
        let stem = file.strip_suffix(".bin").or_else(|| file.strip_suffix(".BIN"))?;
        let name = ["Routes", "Paths", "TrackPosMarkers"]
            .iter()
            .find_map(|p| stem.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| &stem[p.len()..]))?;
        let prefix = format!("world/{region}/routes/");
        let own = |e: &crate::bundle::Entry| {
            let rest = e.path.strip_prefix(&prefix)?;
            let (sub, base) = rest.rsplit_once('/').unwrap_or(("", rest));
            let first = base.split('.').next()?;
            Some((sub.is_empty() && base == "paths.toml") || (first.eq_ignore_ascii_case(name) && !sub.is_empty()))
        };
        let (kept, mapf) = (crate::import::kept_path(&self.original), crate::import::map_path(&self.original));
        let entries = self.bundle.entries();
        let from = entries.partition_point(|e| e.path.as_str() < prefix.as_str());
        let mut out = Vec::new();
        let chosen = entries[from..]
            .iter()
            .take_while(|e| e.path.starts_with(&prefix))
            .filter(|e| own(e) == Some(true))
            .chain([&kept, &mapf].into_iter().filter_map(|p| self.bundle.get(p)));
        for e in chosen.filter(|e| e.mapped()) {
            let start = e.data_offset as usize;
            out.extend(ob_core::game_fs::Mapped::new(map.clone(), start..start + e.size as usize));
        }
        Some(out)
    }

    /// The route file from its open items: the same bytes as [`Rebuilt::get`] without the digest passes over them
    /// (the bundle was verified at mount). The file the original's rebuild already made is shared, not made twice.
    fn get_open(&self) -> Option<ob_core::game_fs::Mapped> {
        if let Some(m) = self.cell.get() {
            return m.clone();
        }
        self.open_cell
            .get_or_init(|| {
                if !self.kind.serves_original_file(&self.original) {
                    return None;
                }
                let bytes = crate::graduate::rebuild_open(self.kind, &self.unit, &self.bundle, &self.original).ok()?;
                let mut m = memmap2::MmapMut::map_anon(bytes.len().max(1)).ok()?;
                m[..bytes.len()].copy_from_slice(&bytes);
                let m = std::sync::Arc::new(m.make_read_only().ok()?);
                ob_core::game_fs::Mapped::new(m, 0..bytes.len())
            })
            .clone()
    }

    /// The archive `original` as slices of the bundle's stored items, kept bytes and fills (no rebuild).
    fn pieces(&self) -> Option<ob_core::game_fs::Pieces> {
        if !self.original.to_ascii_lowercase().ends_with(".viv") || !self.kind.serves_original_file(&self.original) {
            return None;
        }
        self.pieces_cell
            .get_or_init(|| {
                use crate::graduate::PieceSpec;
                use ob_core::game_fs::{Mapped, Piece, Pieces};
                let specs = crate::graduate::piece_specs(self.kind, &self.bundle, &self.original).ok()?;
                let map = self.bundle.shared_map()?;
                let mut parts = Vec::with_capacity(specs.len());
                for s in specs {
                    parts.push(match s {
                        PieceSpec::Bytes(b) => Piece::Owned(b.into()),
                        PieceSpec::Fill(n, b) => Piece::Fill(n, b),
                        PieceSpec::Item(path) => {
                            let e = self.bundle.get(&path).filter(|e| e.mapped())?;
                            let start = e.data_offset as usize;
                            Piece::Mapped(Mapped::new(map.clone(), start..start + e.size as usize)?)
                        }
                    });
                }
                let p = Pieces::new(parts);
                // The map's size is the file's; a modded item of another size is the open file's truth, so only a
                // size the record knows is not checked here.
                Some(p)
            })
            .clone()
    }

    fn get(&self) -> Option<ob_core::game_fs::Mapped> {
        self.cell
            .get_or_init(|| {
                if !self.kind.serves_original_file(&self.original) {
                    return None;
                }
                let t = std::time::Instant::now();
                let bytes = crate::graduate::rebuild_mounted(self.kind, &self.unit, &self.bundle, &self.original).ok()?;
                log::debug!("asset layer: rebuilt {} in {:.1} ms", self.original, t.elapsed().as_secs_f64() * 1e3);
                let mut m = memmap2::MmapMut::map_anon(bytes.len().max(1)).ok()?;
                m[..bytes.len()].copy_from_slice(&bytes);
                let m = std::sync::Arc::new(m.make_read_only().ok()?);
                ob_core::game_fs::Mapped::new(m, 0..bytes.len())
            })
            .clone()
    }
}

/// The mesh items of one graduated unit: its bundle's `meshes/` entries as slices of the mapped bundle, keyed by
/// upper-case logical path. Made on the first lookup of the unit, so a mount does not walk the entries of every car.
struct MeshUnit {
    bundle: std::sync::Arc<Bundle>,
    /// The car folder of a unit the meshes kind graduated (`CARS/<dir>/MESHES/<file>...`).
    cars_dir: Option<String>,
    /// The (upper-case file name, folder) of the files of a unit a solid-list kind graduated.
    list_names: Option<Vec<(String, String)>>,
    cell: std::sync::OnceLock<std::collections::BTreeMap<String, ob_core::game_fs::Mapped>>,
}

impl MeshUnit {
    fn items(&self) -> &std::collections::BTreeMap<String, ob_core::game_fs::Mapped> {
        self.cell.get_or_init(|| {
            let mut out = std::collections::BTreeMap::new();
            let Some(map) = self.bundle.shared_map() else { return out };
            if let Some(dir) = &self.cars_dir {
                for e in self.bundle.entries().iter().filter(|e| e.mapped() && e.path.starts_with("meshes/")) {
                    let start = e.data_offset as usize;
                    if let Some(m) = ob_core::game_fs::Mapped::new(map.clone(), start..start + e.size as usize) {
                        out.insert(format!("CARS/{dir}/{}", e.path).to_ascii_uppercase(), m);
                    }
                }
            }
            if let Some(names) = &self.list_names {
                for e in self.bundle.entries().iter().filter(|e| e.mapped() && e.path.starts_with("meshes/")) {
                    let rest = e.path["meshes/".len()..].to_ascii_uppercase();
                    let Some((_, dir)) = names.iter().find(|(n, _)| rest.starts_with(&format!("{n}."))) else {
                        continue;
                    };
                    let start = e.data_offset as usize;
                    if let Some(m) = ob_core::game_fs::Mapped::new(map.clone(), start..start + e.size as usize) {
                        out.insert(format!("{dir}/MESHES/{rest}").to_ascii_uppercase(), m);
                    }
                }
            }
            out
        })
    }
}

/// The open collision items of one track file and what decides whether they are the whole of it.
struct CollisionFile {
    bundle: std::sync::Arc<Bundle>,
    original: String,
    /// The chunk ids the kind graduated in this file (`collision::PACK`, or `GROUPS` and `VOLUMES`).
    ids: &'static [u32],
    /// Whether the file's map shows no chunk of those ids left whole in the residual (made on first use).
    whole: std::sync::OnceLock<bool>,
}

impl CollisionFile {
    /// The file's map holds a chunk of each of `ids` only as a decoded node (a chunk the kind did not take is a kept or
    /// container node, so the items would not be the whole of the file's collision).
    fn whole(&self) -> bool {
        *self.whole.get_or_init(|| {
            let Some(e) = self.bundle.get(&import::map_path(&self.original)) else { return false };
            let Ok(text) = self.bundle.read(e) else { return false };
            let Ok(map) = crate::residual::FileMap::parse(&String::from_utf8_lossy(&text)) else { return false };
            only_decoded(&map, self.ids)
        })
    }

    /// The items under `world/<region>/collision/` of the bundle as slices of its map, named by the rest of the path.
    fn items(&self, region: &str, keep: impl Fn(&str) -> bool) -> Vec<(String, ob_core::game_fs::Mapped)> {
        let Some(map) = self.bundle.shared_map() else { return Vec::new() };
        let prefix = format!("world/{region}/collision/");
        let entries = self.bundle.entries();
        let from = entries.partition_point(|e| e.path.as_str() < prefix.as_str());
        let mut out = Vec::new();
        for e in entries[from..].iter().take_while(|e| e.path.starts_with(&prefix)) {
            let rest = &e.path[prefix.len()..];
            if !keep(rest) {
                continue;
            }
            let start = e.data_offset as usize;
            let Some(m) = e.mapped().then(|| ob_core::game_fs::Mapped::new(map.clone(), start..start + e.size as usize)).flatten()
            else {
                return Vec::new();
            };
            out.push((rest.to_string(), m));
        }
        out
    }
}

/// Whether the file's map holds every chunk of one of `ids` (at the top level) as a decoded node: a chunk the kind
/// did not take is a kept or container node (the whole chunk, or its children kept), so the items would not be all of it.
fn only_decoded(map: &crate::residual::FileMap, ids: &[u32]) -> bool {
    map.nodes.iter().all(|n| {
        let first = n.path.split('/').next().unwrap_or("");
        let id = first.strip_prefix("0x").and_then(|h| u32::from_str_radix(h.split('#').next().unwrap_or(""), 16).ok());
        !id.is_some_and(|id| ids.contains(&id)) || (n.fate == crate::residual::Fate::Decoded && !n.path.contains('/'))
    })
}

impl Rebuilt {
    /// The file without the bodies of the whole chunks of the ids `skip` (not kept: each call rebuilds).
    fn sparse(&self, skip: &[u32]) -> Option<ob_core::game_fs::Mapped> {
        if !self.kind.serves_original_file(&self.original) {
            return None;
        }
        let bytes = crate::graduate::rebuild_sparse(self.kind, &self.unit, &self.bundle, &self.original, skip).ok()?;
        let mut m = memmap2::MmapMut::map_anon(bytes.len().max(1)).ok()?;
        m[..bytes.len()].copy_from_slice(&bytes);
        let m = std::sync::Arc::new(m.make_read_only().ok()?);
        ob_core::game_fs::Mapped::new(m, 0..bytes.len())
    }
}

/// A kind whose items hold a region file's chunks and are read next to the file by its path.
struct ChunkItems {
    kind: &'static dyn crate::graduate::Kind,
    /// The folder the engine's reader asks for ([`ob_core::game_fs::items_of`]).
    folder: &'static str,
    /// The items of a game file: (the name the layer gives it, the item's path).
    items_of_file: fn(&str) -> Vec<(&'static str, String)>,
}

static CHUNK_ITEMS: [ChunkItems; 5] = [
    ChunkItems {
        kind: &crate::lighting::LIGHTING,
        folder: crate::lighting::FOLDER,
        items_of_file: crate::lighting::items_of_file,
    },
    ChunkItems {
        kind: &crate::smackables::SMACKABLES,
        folder: crate::smackables::FOLDER,
        items_of_file: |p| crate::smackables::SMACKABLES.items_of_file(p),
    },
    ChunkItems {
        kind: &crate::world_anims::WORLD_ANIMS,
        folder: crate::world_anims::FOLDER,
        items_of_file: |p| crate::world_anims::WORLD_ANIMS.items_of_file(p),
    },
    ChunkItems {
        kind: &crate::visibility::VISIBILITY,
        folder: crate::visibility::FOLDER,
        items_of_file: |p| crate::visibility::VISIBILITY.items_of_file(p),
    },
    ChunkItems {
        kind: &crate::world_effects::WORLD_EFFECTS,
        folder: crate::world_effects::FOLDER,
        items_of_file: |p| crate::world_effects::WORLD_EFFECTS.items_of_file(p),
    },
];

/// The text and scene items, served the same way.
static TEXT_ITEMS: [ChunkItems; 4] = [
    ChunkItems {
        kind: &crate::string_tables::STRING_TABLES,
        folder: crate::string_tables::FOLDER,
        items_of_file: crate::string_tables::items_of_file,
    },
    ChunkItems {
        kind: &crate::text_files::TEXT_FILES,
        folder: crate::text_files::FOLDER,
        items_of_file: crate::text_files::items_of_file,
    },
    ChunkItems {
        kind: &crate::anim::scene::SCENES,
        folder: crate::anim::SCENE_FOLDER,
        items_of_file: crate::anim::scene::items_of_file,
    },
    ChunkItems {
        kind: &crate::anim::table::SCENE_TABLE,
        folder: crate::anim::SCENE_FOLDER,
        items_of_file: crate::anim::table::items_of_file,
    },
];

/// A mounted base set: every game file by its upper-case game path.
pub struct BaseSet {
    id: String,
    /// A set of some of the game's files (a developer's proof set): a file it does not hold is read from the folder,
    /// not answered as absent.
    partial: bool,
    files: HashMap<String, Held>,
    /// The recorded SHA-256 of every kept file (the asset cache's source keys).
    digests: HashMap<String, [u8; 32]>,
    /// What the import's scan skipped inside the content folders (upper case): not known absent.
    skipped: Vec<String>,
    /// The folders' entries (upper-case folder key, "" the root, to its (name, is a folder) pairs), made on the first listing.
    dirs: std::sync::OnceLock<HashMap<String, Vec<(String, bool)>>>,
    /// The items of the graduated units (their logical paths, never the residual's).
    items: std::collections::HashSet<String>,
    /// The mesh items of the graduated car units by their upper-case logical path
    /// (`CARS/<NAME>/MESHES/<FILE>.<list>.GLTF`, `.BIN`, `.TAB`): slices of the mapped bundles.
    /// Made per unit on its first use (a mount only records which units hold them).
    mesh_units: Vec<MeshUnit>,
    /// The index in `mesh_units` of a unit (lower-case name).
    mesh_unit_ix: HashMap<String, usize>,
    /// The track files of the units the collision kind graduated (upper-case key): their open items
    /// (`<n>.toml`, `<n>.bin`, `shared.toml`, as slices of the mapped bundle), served only when the kind took every
    /// chunk of its ids in the file.
    collision_files: HashMap<String, CollisionFile>,
    /// The game files whose texture packs are items (upper-case key): the bundle that holds them and the folder
    /// `textures/<file>/` of their items (the textures kinds).
    texture_files: HashMap<String, (std::sync::Arc<Bundle>, String)>,
    /// The game files whose camera chunk is an item (upper-case key): the item, stored in the bundle (the camera-tracks
    /// kind).
    camera_files: HashMap<String, ob_core::game_fs::Mapped>,
    /// The game files whose chunks are items of a [`CHUNK_ITEMS`] kind, by (folder, upper-case key): the items by the
    /// name the layer gives them.
    chunk_items: HashMap<(&'static str, String), Vec<(String, ob_core::game_fs::Mapped)>>,
    /// The menu files whose packages and fonts are items (upper-case key): the bundle and the folder `ui/<file>/` of
    /// their items (the ui kinds).
    ui_files: HashMap<String, (std::sync::Arc<Bundle>, String)>,
    /// The game files whose animation objects are items: the bundle, and what their items' paths begin with.
    anim_files: HashMap<String, (std::sync::Arc<Bundle>, String)>,
    /// The track file and the stream file (upper-case keys) of each graduated region the world kind took.
    world_files: HashMap<String, std::sync::Arc<world_open::WorldOpen>>,
    /// Bytes hashed at this mount (0 when every bundle's stamp matched).
    pub hashed: u64,
    /// Game files added to a content folder after the import, or changed there ([`BaseSet::follow_folder`]): read
    /// from the folder.
    added: std::collections::HashSet<String>,
    /// The folders that hold such files: listed from the folder.
    added_dirs: std::collections::HashSet<String>,
}

/// What [`BaseSet::follow_folder`] found in the game folder.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct FolderChanges {
    /// Files the set holds whose folder copy now has other bytes (upper-case keys, sorted).
    pub changed: Vec<String>,
    /// Content files the set does not hold (added after the import).
    pub added: Vec<String>,
}

/// The stamp file of the game folder's files under a set: one `<key>\t<size>\t<mtime ns>\t<same|diff>` line per
/// file whose bytes were compared with the set's.
fn source_stamp_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("base-sources-{id}.txt"))
}

/// The stamp file of a set: one `<bundle> <size> <mtime ns> <inode> <digest>` line per verified bundle.
fn stamp_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("base-verified-{id}.txt"))
}

/// Forgets the verification stamps of set `id` in `stamps` (the cache folder): the next mount hashes every bundle
/// again. For a full check that found a part damaged although its size, time and inode are unchanged (bit rot, a copy
/// that kept the times): its stamp would still be trusted and the damaged set mounted.
pub fn forget_verified(stamps: &Path, id: &str) {
    let _ = std::fs::remove_file(stamp_path(stamps, id));
}

fn file_stamp(m: &std::fs::Metadata) -> (u64, u64, u64) {
    let mtime =
        m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
    #[cfg(unix)]
    let ino = std::os::unix::fs::MetadataExt::ino(m);
    #[cfg(not(unix))]
    let ino = 0;
    (m.len(), mtime, ino)
}

/// The kept copy of `path` when the file's map is one `kept` node over the whole file: the bundle's stored, aligned
/// entry (a file a graduated unit's kind does not decode).
fn whole_kept(b: &std::sync::Arc<Bundle>, path: &str, size: u64) -> Option<ob_core::game_fs::Mapped> {
    let e = b.get(&kept_path(path)).filter(|e| e.mapped() && e.size == size)?;
    let text = b.read(b.get(&import::map_path(path))?).ok()?;
    let map = crate::residual::FileMap::parse(&String::from_utf8_lossy(&text)).ok()?;
    let n = map.nodes.first().filter(|_| map.nodes.len() == 1)?;
    let k = n.kept.as_ref()?;
    if n.fate != crate::residual::Fate::Kept || n.offset != 0 || n.size != size || k.offset != 0 || k.count != size {
        return None;
    }
    let start = e.data_offset as usize;
    ob_core::game_fs::Mapped::new(b.shared_map()?, start..start + size as usize)
}

/// The game folder's content files with their sizes and modification stamps: what [`BaseSet::follow_folder`] compares.
pub struct FolderScan {
    files: Vec<(import::SourceFile, u64)>,
}

/// Lists the game folder `root` for [`BaseSet::follow_scanned`]; None when it cannot be scanned. Independent of the
/// set, so a mount runs it while the set's bundles are opened.
pub fn scan_folder(root: &Path) -> Option<FolderScan> {
    let scan = import::scan_files(root).ok()?;
    let files = scan
        .files
        .into_iter()
        .map(|f| {
            let mtime = std::fs::metadata(root.join(&f.path)).map(|md| file_stamp(&md).1).unwrap_or(0);
            (f, mtime)
        })
        .collect();
    Some(FolderScan { files })
}

impl BaseSet {
    /// The mesh items of the unit that holds the game file `key` (upper case), made on the first call for that unit.
    fn mesh_of(&self, key: &str) -> Option<&std::collections::BTreeMap<String, ob_core::game_fs::Mapped>> {
        let unit = match self.files.get(key) {
            Some(Held::Rebuilt(r)) => r.unit.to_ascii_lowercase(),
            _ => unit_of(key).to_ascii_lowercase(),
        };
        self.mesh_unit_ix.get(&unit).map(|&i| self.mesh_units[i].items())
    }

    /// Whether the set holds solid-list items of the game file `key` (upper case).
    fn has_mesh_items(&self, key: &str) -> bool {
        let Some((dir, name)) = key.rsplit_once('/') else { return false };
        let prefix = format!("{dir}/MESHES/{name}.");
        self.mesh_of(key)
            .is_some_and(|m| m.range(prefix.clone()..).next().is_some_and(|(k, _)| k.starts_with(&prefix)))
    }

    /// Opens and verifies the finished base set in `set` (`<base>/<id>/`). `stamps`: the folder for the
    /// verification stamps (the cache folder); None verifies every bundle's digest at every mount.
    pub fn open(set: &Path, stamps: Option<&Path>) -> Result<BaseSet, Refusal> {
        BaseSet::open_with(set, stamps, &crate::graduate::builtin())
    }

    /// [`BaseSet::open`] with the kinds that read graduated units: a unit graduated by a kind not in `kinds` is
    /// refused (`VER.4`); a set being graduated is refused (`LAY.3`).
    pub fn open_with(
        set: &Path,
        stamps: Option<&Path>,
        kinds: &[&'static dyn crate::graduate::Kind],
    ) -> Result<BaseSet, Refusal> {
        if crate::graduate::in_progress(set) {
            return Err(Refusal::new(
                Rule::Lay3,
                format!("a graduation of {} is under way or was interrupted", set.display()),
            ));
        }
        let (rec, doc) = import::read_record_doc(set)?;
        let p = set.join("import.toml");
        let epoch = doc.get("importer").and_then(|t| t.get("epoch")).and_then(|v| v.as_integer()).unwrap_or(-1);
        if epoch < 0 {
            return Err(Refusal::new(Rule::Lay3, format!("{}: no importer.epoch", p.display())).in_pack(&rec.id));
        }
        if epoch as u64 > import::EPOCH as u64 {
            return Err(Refusal::new(
                Rule::Ver4,
                format!("import epoch {epoch} is newer than this Overbright's ({})", import::EPOCH),
            )
            .in_pack(&rec.id));
        }
        let checks = doc.get("checks").and_then(|v| v.as_table());
        for c in ["read_back", "rebuild", "profile"] {
            if checks.and_then(|t| t.get(c)).and_then(|v| v.as_str()) != Some("pass") {
                return Err(
                    Refusal::new(Rule::Lay3, format!("{}: checks.{c} did not pass", p.display())).in_pack(&rec.id)
                );
            }
        }
        let kept: HashMap<String, (u64, u64, u64, String)> = stamps
            .and_then(|d| std::fs::read_to_string(stamp_path(d, &rec.id)).ok())
            .map(|t| {
                t.lines()
                    .filter_map(|l| {
                        let f: Vec<&str> = l.split(' ').collect();
                        let [n, s, m, i, d] = f[..] else { return None };
                        Some((n.to_string(), (s.parse().ok()?, m.parse().ok()?, i.parse().ok()?, d.to_string())))
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Open every bundle; hash those whose stamp does not match, in parallel.
        let names: Vec<(&String, &(u64, Digest))> = rec.bundles.iter().collect();
        type Opened = Result<(Bundle, (u64, u64, u64), bool), Refusal>;
        let check = |name: &str, size: u64, digest: &Digest| -> Opened {
            let lay3 = |m: String| Refusal::new(Rule::Lay3, m).in_pack(&rec.id);
            let path = set.join("bundles").join(format!("{name}.obz"));
            let meta = std::fs::metadata(&path).map_err(|e| lay3(format!("{}: {e}", path.display())))?;
            let stamp = file_stamp(&meta);
            if stamp.0 != size {
                return Err(lay3(format!("{} is {} bytes; the record says {size}", path.display(), stamp.0)));
            }
            let trusted = kept.get(name).is_some_and(|k| (k.0, k.1, k.2) == stamp && k.3 == digest.to_string());
            // A stamped bundle was verified in full: its directory is read without the checks it has passed.
            let b = if trusted {
                Bundle::open_shared_trusted(&path, bundle::Kind::Bundle)
            } else {
                Bundle::open_shared(&path, bundle::Kind::Bundle)
            }
            .map_err(|r| r.in_pack(&rec.id))?;
            if !trusted {
                let got = b.digest();
                if got != *digest {
                    return Err(lay3(format!("{} has digest {got}; the record says {digest}", path.display())));
                }
            }
            Ok((b, stamp, !trusted))
        };
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
        let mut opened: Vec<Option<Opened>> = (0..names.len()).map(|_| None).collect();
        std::thread::scope(|s| {
            let handles: Vec<_> = (0..threads)
                .map(|t| {
                    let (names, check) = (&names, &check);
                    s.spawn(move || {
                        (t..names.len())
                            .step_by(threads)
                            .map(|i| (i, check(names[i].0, names[i].1.0, &names[i].1.1)))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            for h in handles {
                for (i, r) in h.join().expect("a bundle check panicked") {
                    opened[i] = Some(r);
                }
            }
        });
        let mut bundles: HashMap<String, std::sync::Arc<Bundle>> = HashMap::new();
        let mut stamp_lines = String::new();
        let mut hashed = 0;
        for (r, (name, (_, digest))) in opened.into_iter().zip(names.iter().copied()) {
            let (b, st, was_hashed) = r.expect("every bundle checked")?;
            if was_hashed {
                hashed += st.0;
            }
            stamp_lines += &format!("{name} {} {} {} {digest}\n", st.0, st.1, st.2);
            bundles.insert(name.clone(), std::sync::Arc::new(b));
        }
        // Index every kept file.
        let mut files = HashMap::new();
        let mut digests = HashMap::new();
        let mut items = std::collections::HashSet::new();
        let mut mesh_units: Vec<MeshUnit> = Vec::new();
        let mut mesh_unit_ix: HashMap<String, usize> = HashMap::new();
        let mut collision_files = HashMap::new();
        let mut world_files = HashMap::new();
        // The scan's files by unit, grouped once (not one pass over every file per unit).
        let mut by_unit: HashMap<String, Vec<&import::SourceFile>> = HashMap::new();
        for f in &rec.scan.files {
            by_unit.entry(unit_of(&f.path)).or_default().push(f);
        }
        for (unit, ur) in rec.units.iter().filter(|(_, u)| u.decoded) {
            if let Some(b) = bundles.get(unit) {
                let cars_dir = ur
                    .has_kind(crate::graduate::Kind::name(&crate::meshes::MESHES))
                    .then(|| unit.strip_prefix("cars-").map(str::to_string))
                    .flatten();
                // The solid lists of the other files: by the folder of the original file that holds them.
                let list_names = crate::meshes::LIST_KINDS.iter().any(|k| ur.has_kind(k)).then(|| {
                    by_unit
                        .get(unit)
                        .into_iter()
                        .flatten()
                        .filter_map(|f| {
                            let p = f.path.replace('\\', "/");
                            let (dir, name) = p.rsplit_once('/')?;
                            Some((name.to_ascii_uppercase(), dir.to_string()))
                        })
                        .collect::<Vec<_>>()
                });
                if (cars_dir.is_some() || list_names.is_some()) && b.shared_map().is_some() {
                    mesh_unit_ix.insert(unit.to_ascii_lowercase(), mesh_units.len());
                    mesh_units.push(MeshUnit { bundle: b.clone(), cars_dir, list_names, cell: Default::default() });
                }
                if ur.has_kind(crate::graduate::Kind::name(&crate::collision::COLLISION))
                    && let Some(region) = unit.strip_prefix("world-")
                {
                    for (file, ids) in [
                        (format!("TRACKS/STREAM{region}.BUN"), &[crate::collision::PACK][..]),
                        (format!("TRACKS/{region}.BUN"), &[crate::collision::GROUPS, crate::collision::VOLUMES][..]),
                    ] {
                        collision_files.insert(
                            file.to_ascii_uppercase(),
                            CollisionFile { bundle: b.clone(), original: file, ids, whole: std::sync::OnceLock::new() },
                        );
                    }
                }
                if ur.has_kind(crate::graduate::Kind::name(&crate::world::WORLD))
                    && let Some(region) = unit.strip_prefix("world-")
                {
                    let stream = format!("TRACKS/STREAM{region}.BUN");
                    let w = std::sync::Arc::new(world_open::WorldOpen::new(b.clone(), region, stream.clone()));
                    world_files.insert(format!("TRACKS/{region}.BUN"), w.clone());
                    world_files.insert(stream, w);
                }
                items.extend(
                    b.entries().iter().map(|e| e.path.as_str()).filter(|p| p.starts_with("global/career/")).map(str::to_string),
                );
            }
        }
        // The files of the units a textures kind graduated, by the folder their items are in. Two files with one
        // folder (the compressed copy of a file next to it) are not told apart: neither is served from items.
        let mut texture_files: HashMap<(String, String), Option<(String, std::sync::Arc<Bundle>)>> = HashMap::new();
        // The files a kind keeps whole (each needs its map read and parsed): found on all cores before the walk.
        let mut whole: HashMap<&str, ob_core::game_fs::Mapped> = {
            let cands: Vec<(&import::SourceFile, &std::sync::Arc<Bundle>)> = by_unit
                .iter()
                .filter(|(u, _)| rec.units.get(*u).is_some_and(|ur| ur.decoded))
                .filter_map(|(u, fs)| bundles.get(u).map(|b| fs.iter().map(move |f| (*f, b))))
                .flatten()
                .filter(|(f, b)| b.get(&kept_path(&f.path)).is_some_and(|e| e.mapped() && e.size == f.size))
                .collect();
            let n = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
            let per = cands.len().div_ceil(n).max(1);
            std::thread::scope(|s| {
                let hs: Vec<_> = cands
                    .chunks(per)
                    .map(|c| {
                        s.spawn(move || {
                            c.iter()
                                .filter_map(|(f, b)| Some((f.path.as_str(), whole_kept(b, &f.path, f.size)?)))
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                hs.into_iter().flat_map(|h| h.join().expect("a whole-kept check panicked")).collect()
            })
        };
        let mut camera_files = HashMap::new();
        let mut ui_files = HashMap::new();
        let mut anim_files = HashMap::new();
        let mut chunk_items: HashMap<(&str, String), Vec<(String, ob_core::game_fs::Mapped)>> = HashMap::new();
        for f in &rec.scan.files {
            let unit = unit_of(&f.path);
            let lay3 = |m: String| Refusal::new(Rule::Lay3, m).in_pack(&rec.id);
            let b = bundles.get(&unit).ok_or_else(|| lay3(format!("no bundle {unit}.obz for {}", f.path)))?;
            let key = f.path.replace('\\', "/").to_ascii_uppercase();
            if let Some(d) = f.sha256 {
                digests.insert(key.clone(), d);
            }
            if let Some(ur) = rec.units.get(&unit).filter(|u| u.decoded) {
                if (ur.has_kind(crate::graduate::Kind::name(&crate::textures::TEXTURES))
                    || ur.has_kind(crate::graduate::Kind::name(&crate::textures::TEXTURES_GLOBALB)))
                    && !key.ends_with(".LZC")
                {
                    let id = crate::textures::file_id(&f.path);
                    texture_files
                        .entry((unit.clone(), id))
                        .and_modify(|v| *v = None)
                        .or_insert_with(|| Some((key.clone(), b.clone())));
                }
                // `FrontB.lzc` is packed as a whole; the packs of its content are items of a kind of their own.
                if ur.has_kind(crate::graduate::Kind::name(&crate::ui::TEXTURES_FRONTB)) && key == "FRONTEND/FRONTB.LZC" {
                    let id = crate::textures::file_id(&f.path);
                    texture_files.entry((unit.clone(), id)).or_insert_with(|| Some((key.clone(), b.clone())));
                }
                if [&crate::ui::UI, &crate::ui::UI_GLOBALB].iter().any(|k| ur.has_kind(crate::graduate::Kind::name(*k))) {
                    let dir = crate::ui::dir_of(&f.path);
                    if b.get(&format!("{dir}/index.toml")).is_some() {
                        ui_files.insert(key.clone(), (b.clone(), format!("{dir}/")));
                    }
                }
                if [&ANIM_BANKS, &ANIM_PARTS, &ANIM_GLOBALB].iter().any(|k| ur.has_kind(crate::graduate::Kind::name(*k)))
                    && let Some(prefix) = crate::anim::banks::prefix_of(&f.path)
                    && b.get(&format!("{prefix}banks.toml")).is_some()
                {
                    anim_files.insert(key.clone(), (b.clone(), prefix));
                }
                if ur.has_kind(crate::graduate::Kind::name(&crate::cameras::CAMERA_TRACKS))
                    && crate::cameras::is_camera_file(&f.path)
                    && let Some(item) = crate::cameras::item_path(&unit, &f.path)
                    && let Some(e) = b.get(&item).filter(|e| e.mapped())
                    && let Some(map) = b.shared_map()
                {
                    let start = e.data_offset as usize;
                    if let Some(m) = ob_core::game_fs::Mapped::new(map, start..start + e.size as usize) {
                        camera_files.insert(key.clone(), m);
                    }
                }
                for c in CHUNK_ITEMS.iter().chain(&TEXT_ITEMS).filter(|c| ur.has_kind(c.kind.name())) {
                    let Some(map) = b.shared_map() else { continue };
                    for (rest, item) in (c.items_of_file)(&f.path) {
                        if let Some(e) = b.get(&item).filter(|e| e.mapped()) {
                            let start = e.data_offset as usize;
                            if let Some(m) = ob_core::game_fs::Mapped::new(map.clone(), start..start + e.size as usize) {
                                chunk_items.entry((c.folder, key.clone())).or_default().push((rest.to_string(), m));
                            }
                        }
                    }
                }
                // A sound bank or engine recording is its stored item: the same bytes, mapped, not rebuilt.
                if ur.has_kind(crate::graduate::Kind::name(&crate::audio::AUDIO))
                    && let Some(item) = crate::audio::image_item(&unit, &f.path)
                    && let Some(e) = b.get(&item).filter(|e| e.mapped() && e.size == f.size)
                    && let Some(map) = b.shared_map()
                {
                    let start = e.data_offset as usize;
                    if let Some(m) = ob_core::game_fs::Mapped::new(map, start..start + e.size as usize) {
                        files.insert(key, Held::Kept(m));
                        continue;
                    }
                }
                // A file the kind keeps whole is the bundle's own stored copy: mapped, not rebuilt into memory.
                if let Some(m) = whole.remove(f.path.as_str()) {
                    files.insert(key, Held::Kept(m));
                    continue;
                }
                let kind = crate::graduate::multi::compose_recorded(kinds, ur, &unit)
                    .map_err(|_| {
                        Refusal::new(
                            Rule::Ver4,
                            format!("graduated by {:?}, which this Overbright does not have", ur.kind),
                        )
                        .in_pack(&rec.id)
                    })?;
                files.insert(
                    key,
                    Held::Rebuilt(std::sync::Arc::new(Rebuilt {
                        bundle: b.clone(),
                        kind,
                        unit: unit.clone(),
                        original: f.path.clone(),
                        size: f.size,
                        cell: std::sync::OnceLock::new(),
                        open_cell: std::sync::OnceLock::new(),
                        pieces_cell: std::sync::OnceLock::new(),
                    })),
                );
                continue;
            }
            let e =
                b.get(&kept_path(&f.path)).ok_or_else(|| lay3(format!("{unit}.obz has no kept copy of {}", f.path)))?;
            if !e.mapped() || e.size != f.size {
                return Err(lay3(format!(
                    "{unit}.obz: the kept copy of {} is not a stored aligned copy of {} bytes",
                    f.path, f.size
                )));
            }
            let map = b.shared_map().expect("opened shared");
            let start = e.data_offset as usize;
            let m = ob_core::game_fs::Mapped::new(map, start..start + e.size as usize)
                .ok_or_else(|| lay3(format!("{unit}.obz: {} lies outside the bundle", f.path)))?;
            files.insert(key, Held::Kept(m));
        }
        if let Some(d) = stamps
            && hashed > 0
        {
            // A failed write only means the next mount hashes again.
            let _ = std::fs::create_dir_all(d);
            let tmp = d.join(format!(".base-verified-{}.{}", rec.id, ob_core::unique_tag()));
            if std::fs::write(&tmp, &stamp_lines).is_ok() && std::fs::rename(&tmp, stamp_path(d, &rec.id)).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
        let texture_files = texture_files
            .into_iter()
            .filter_map(|((_, id), v)| v.map(|(key, b)| (key, (b, format!("textures/{id}/")))))
            .collect();
        let skipped = rec.scan.skipped.iter().map(|(p, _)| p.replace('\\', "/").to_ascii_uppercase()).collect();
        Ok(BaseSet {
            id: rec.id,
            files,
            digests,
            skipped,
            dirs: std::sync::OnceLock::new(),
            items,
            mesh_units,
            mesh_unit_ix,
            collision_files,
            texture_files,
            camera_files,
            chunk_items,
            ui_files,
            anim_files,
            world_files,
            hashed,
            partial: false,
            added: Default::default(),
            added_dirs: Default::default(),
        })
    }

    /// Reads the files the set does not hold from the game folder (a developer's proof set of some kinds).
    pub fn set_partial(&mut self) {
        self.partial = true;
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// The set's files whose copy in the game folder `root` now has another size (replaced after the import, as a
    /// mod that swaps a file does), sorted. The set keeps serving its own bytes; the caller says so. Same-size
    /// changes are not seen (only sizes are compared: one `stat` per file).
    pub fn changed_in(&self, root: &Path) -> Vec<String> {
        let mut v: Vec<String> = self
            .files
            .iter()
            .filter(|(key, m)| {
                ob_core::game_fs::find(root, key)
                    .and_then(|p| std::fs::metadata(p).ok())
                    .is_some_and(|md| md.is_file() && md.len() != m.len() as u64)
            })
            .map(|(key, _)| key.clone())
            .collect();
        v.sort();
        v
    }

    /// Makes the game folder `root` win over the set where they differ, as the original reads the folder: a set
    /// file whose folder copy now has another size, or the same size with other bytes, and a content file the
    /// import did not see (a mod installed into the game folder after the import) are read from the folder from now
    /// on. One `stat` per file; a same-size file is hashed only when its size or modification time differs from
    /// the last mount's stamp (`base-sources-<id>.txt` in `stamps`, the cache folder). Without a stamp (the first
    /// mount, or no cache folder) a same-size file is taken as the set's. Returns what it found.
    pub fn follow_folder(&mut self, root: &Path, stamps: Option<&Path>) -> FolderChanges {
        self.follow_scanned(root, stamps, scan_folder(root))
    }

    /// [`BaseSet::follow_folder`] over a scan made earlier ([`scan_folder`]; a mount makes it while the set opens).
    pub fn follow_scanned(&mut self, root: &Path, stamps: Option<&Path>, scan: Option<FolderScan>) -> FolderChanges {
        let Some(scan) = scan else { return FolderChanges::default() };
        let old_stamp = stamps.and_then(|d| std::fs::read_to_string(source_stamp_path(d, &self.id)).ok());
        let kept: HashMap<String, (u64, u64, bool)> = old_stamp
            .as_deref()
            .map(|t| {
                t.lines()
                    .filter_map(|l| {
                        let f: Vec<&str> = l.split('\t').collect();
                        let [k, s, m, same] = f[..] else { return None };
                        Some((k.to_string(), (s.parse().ok()?, m.parse().ok()?, same == "same")))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut out = FolderChanges::default();
        let mut lines = String::new();
        for (f, mtime) in &scan.files {
            let key = f.path.replace('\\', "/").to_ascii_uppercase();
            let Some(m) = self.files.get(&key) else {
                out.added.push(key);
                continue;
            };
            if f.size != m.len() as u64 {
                out.changed.push(key);
                continue;
            }
            let path = root.join(&f.path);
            let mtime = *mtime;
            let same = match kept.get(&key) {
                Some(&(s, t, same)) if s == f.size && t == mtime => same,
                // Touched since the last mount: compare the bytes.
                Some(_) => match (import::hash_file(&path), self.digests.get(&key)) {
                    (Ok((_, d)), Some(want)) => d == *want,
                    // Unreadable (a sealed copy's skeleton): the set's.
                    (Err(_), _) => true,
                    (Ok(_), None) => false,
                },
                None => true,
            };
            lines += &format!("{key}\t{}\t{mtime}\t{}\n", f.size, if same { "same" } else { "diff" });
            if !same {
                out.changed.push(key);
            }
        }
        // The stamp is rewritten only when it changed (a mount with nothing new writes nothing).
        if let Some(d) = stamps.filter(|_| old_stamp.as_deref() != Some(lines.as_str())) {
            let _ = std::fs::create_dir_all(d);
            let tmp = d.join(format!(".base-sources-{}.{}", self.id, ob_core::unique_tag()));
            if std::fs::write(&tmp, &lines).is_ok() && std::fs::rename(&tmp, source_stamp_path(d, &self.id)).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
        out.changed.sort();
        out.added.sort();
        for k in &out.changed {
            self.files.remove(k);
            self.digests.remove(k);
        }
        // Both are read from the folder: not "absent", and their folders listed from the folder.
        for k in out.added.iter().chain(&out.changed) {
            let mut dir = k.as_str();
            while let Some((up, _)) = dir.rsplit_once('/') {
                self.added_dirs.insert(up.to_string());
                dir = up;
            }
            self.added.insert(k.clone());
        }
        out
    }

    /// How many game files the set holds.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

impl BaseSet {
    /// The collision items of the track file `key`: a stream file's packs (`<n>.toml`, `<n>.bin`) or a track
    /// file's `shared.toml`; empty when the file was replaced in the game folder after the import, is not graduated,
    /// or the kind left a chunk of its ids whole in the residual (the loader never mixes items with original bytes).
    fn collision_items_of(&self, key: &str) -> Vec<(String, ob_core::game_fs::Mapped)> {
        if self.added.contains(key) || !self.files.contains_key(key) {
            return Vec::new();
        }
        let Some(c) = self.collision_files.get(key) else { return Vec::new() };
        let stem = key.rsplit('/').next().unwrap_or("").trim_end_matches(".BUN");
        let (stream, region) = match stem.strip_prefix("STREAM") {
            Some(r) => (true, r),
            None => (false, stem),
        };
        if !c.whole() {
            return Vec::new();
        }
        c.items(region, |rest| if stream { rest != "shared.toml" } else { rest == "shared.toml" })
    }

    /// A file changed in the game folder after the import (tests).
    #[cfg(test)]
    pub(crate) fn mark_added_for_test(&mut self, key: &str) {
        self.added.insert(key.to_string());
    }

    /// The texture items of the game file `key`: `<n>.TOML` and `<n>/<HASH>.DDS|PNG`, slices of the bundle (empty
    /// when the file was replaced in the game folder, is not graduated, or an item is not stored in place).
    fn texture_items_of(&self, key: &str) -> Vec<(String, ob_core::game_fs::Mapped)> {
        self.folder_items_of(key, &self.texture_files)
    }

    /// The items of the game file `key` under its folder in `of`, by the rest of their path in upper case; empty as
    /// [`BaseSet::texture_items_of`] says.
    fn folder_items_of(
        &self,
        key: &str,
        of: &HashMap<String, (std::sync::Arc<Bundle>, String)>,
    ) -> Vec<(String, ob_core::game_fs::Mapped)> {
        if self.added.contains(key) || !self.files.contains_key(key) {
            return Vec::new();
        }
        let Some((b, prefix)) = of.get(key) else { return Vec::new() };
        let Some(map) = b.shared_map() else { return Vec::new() };
        let entries = b.entries();
        let from = entries.partition_point(|e| e.path.as_str() < prefix.as_str());
        let mut out = Vec::new();
        for e in entries[from..].iter().take_while(|e| e.path.starts_with(prefix.as_str())) {
            let start = e.data_offset as usize;
            let Some(m) = e.mapped().then(|| ob_core::game_fs::Mapped::new(map.clone(), start..start + e.size as usize)).flatten()
            else {
                return Vec::new();
            };
            out.push((e.path[prefix.len()..].to_ascii_uppercase(), m));
        }
        out
    }
}

impl ob_core::game_fs::Layer for BaseSet {
    fn get(&self, key: &str) -> Option<ob_core::game_fs::Mapped> {
        self.files.get(key).and_then(Held::get)
    }
    fn size(&self, key: &str) -> Option<u64> {
        match self.files.get(key)? {
            Held::Rebuilt(r) if !r.kind.serves_original_file(&r.original) => None,
            h => Some(h.len() as u64),
        }
    }
    fn digest(&self, key: &str) -> Option<[u8; 32]> {
        self.digests.get(key).copied()
    }
    fn open_route(&self, key: &str) -> Option<ob_core::game_fs::Mapped> {
        // A copy in the game folder that replaced the file wins.
        if !is_route_key(key) || self.added.contains(key) {
            return None;
        }
        match self.files.get(key)? {
            Held::Rebuilt(r) => r.get_open(),
            Held::Kept(_) => None,
        }
    }
    fn opens_route(&self, key: &str) -> bool {
        is_route_key(key)
            && !self.added.contains(key)
            && matches!(self.files.get(key), Some(Held::Rebuilt(r)) if r.kind.serves_original_file(&r.original))
    }
    fn open_route_parts(&self, key: &str) -> Option<Vec<ob_core::game_fs::Mapped>> {
        if !is_route_key(key) || self.added.contains(key) {
            return None;
        }
        let Held::Rebuilt(r) = self.files.get(key)? else { return None };
        r.parts()
    }
    fn pieces(&self, key: &str) -> Option<ob_core::game_fs::Pieces> {
        match self.files.get(key)? {
            Held::Rebuilt(r) => r.pieces(),
            Held::Kept(_) => None,
        }
    }
    fn has_item(&self, item: &str) -> bool {
        // The career is read from GLOBALB.BUN: a copy in the game folder that replaced the set's wins.
        (self.items.contains(item) && self.files.contains_key("GLOBAL/GLOBALB.BUN"))
            || (item.starts_with("cars/")
                && item.split('/').nth(1).is_some_and(|d| {
                    self.mesh_unit_ix
                        .get(&format!("cars-{}", d.to_ascii_lowercase()))
                        .is_some_and(|&i| self.mesh_units[i].items().contains_key(&item.to_ascii_uppercase()))
                }))
    }
    fn items_of(&self, key: &str, folder: &str) -> Vec<(String, ob_core::game_fs::Mapped)> {
        let Some((dir, name)) = key.rsplit_once('/') else { return Vec::new() };
        if folder.eq_ignore_ascii_case("collision") {
            return self.collision_items_of(key);
        }
        if folder.eq_ignore_ascii_case("textures") {
            return self.texture_items_of(key);
        }
        if folder.eq_ignore_ascii_case(crate::ui::FOLDER) {
            return self.folder_items_of(key, &self.ui_files);
        }
        if folder.eq_ignore_ascii_case(crate::anim::FOLDER) {
            return self.folder_items_of(key, &self.anim_files);
        }
        if folder.eq_ignore_ascii_case(crate::cameras::FOLDER) {
            // The camera chunk's text, when the kind took the chunk (a chunk it left whole has no item) and the file
            // was not replaced in the game folder.
            let held = self.files.contains_key(key) && !self.added.contains(key);
            return match self.camera_files.get(key) {
                Some(m) if held => vec![(crate::cameras::REST.to_string(), m.clone())],
                _ => Vec::new(),
            };
        }
        if let Some(c) = CHUNK_ITEMS.iter().chain(&TEXT_ITEMS).find(|c| folder.eq_ignore_ascii_case(c.folder)) {
            // The items of the file's chunks, unless the file was replaced in the game folder.
            let held = self.files.contains_key(key) && !self.added.contains(key);
            let items = self.chunk_items.get(&(c.folder, key.to_string())).filter(|_| held);
            return items.cloned().unwrap_or_default();
        }
        if folder.eq_ignore_ascii_case("world") {
            // The region's table and scenery files, served with the track file when the kind took every scenery
            // chunk of the stream file (the loader never mixes items with the original's bytes).
            let Some(w) = self.world_files.get(key).filter(|w| key != format!("TRACKS/STREAM{}.BUN", w.region).as_str())
            else {
                return Vec::new();
            };
            let stream = format!("TRACKS/STREAM{}.BUN", w.region);
            let held = |k: &str| self.files.contains_key(k) && !self.added.contains(k);
            return if held(key) && held(&stream) && w.whole() { w.items() } else { Vec::new() };
        }
        // A copy in the game folder that replaced the file wins.
        if self.mesh_units.is_empty() || !self.files.contains_key(key) || self.added.contains(key) {
            return Vec::new();
        }
        let Some(mesh_items) = self.mesh_of(key) else { return Vec::new() };
        let prefix = format!("{dir}/{}/{name}.", folder.to_ascii_uppercase());
        mesh_items
            .range(prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&prefix))
            .map(|(k, m)| (k[prefix.len()..].to_string(), m.clone()))
            .collect()
    }
    fn sparse(&self, key: &str, skip: &[u32]) -> Option<ob_core::game_fs::Mapped> {
        const SOLID: u32 = 0x8013_4010;
        if skip.is_empty() || self.added.contains(key) || skip.iter().any(|id| !world_open::SCENERY_CHUNKS.contains(id) && *id != SOLID)
        {
            return None;
        }
        // The scenery chunks, only when the items hold all of the file's scenery.
        if skip.iter().any(|id| world_open::SCENERY_CHUNKS.contains(id)) {
            let w = self.world_files.get(key).filter(|w| key == format!("TRACKS/STREAM{}.BUN", w.region))?;
            let track = format!("TRACKS/{}.BUN", w.region);
            if self.added.contains(&track) || !w.whole() {
                return None;
            }
        }
        // The solid runs, only when the set holds the file's lists as items (the others stay as they are).
        if skip.contains(&SOLID) && !self.has_mesh_items(key) {
            return None;
        }
        match self.files.get(key)? {
            Held::Rebuilt(r) => r.sparse(skip),
            Held::Kept(_) => None,
        }
    }
    fn name(&self) -> &str {
        &self.id
    }
    /// The entries of a folder the set holds files in, unless the import skipped something inside it.
    fn list(&self, dir: &str) -> Option<Vec<(String, bool)>> {
        let dirs = self.dirs.get_or_init(|| {
            let mut sets: HashMap<String, std::collections::BTreeMap<String, bool>> = HashMap::new();
            for key in self.files.keys() {
                let parts: Vec<&str> = key.split('/').collect();
                for i in 0..parts.len() {
                    let folder = parts[..i].join("/");
                    sets.entry(folder).or_default().insert(parts[i].to_string(), i + 1 < parts.len());
                }
            }
            sets.into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect()
        });
        if dir.is_empty()
            || self.added_dirs.contains(dir)
            || self.skipped.iter().any(|s| s == dir || s.strip_prefix(dir).is_some_and(|r| r.starts_with('/')))
        {
            return None;
        }
        dirs.get(dir).cloned()
    }
    /// A name in one of the content folders the import scanned whole (import.md §2), that the scan did not
    /// skip, and that the set does not hold: the install had no such file (the original asks for some, such as
    /// `NIS/SCENE_ENDINGNIS04_EVTTRK.TXT`, and goes on without them).
    fn absent(&self, key: &str) -> bool {
        if self.partial {
            return false;
        }
        let top = key.split('/').next().unwrap_or_default();
        key.contains('/')
            && !self.added.contains(key)
            && import::CONTENT_FOLDERS.iter().any(|c| c.eq_ignore_ascii_case(top))
            && !self.files.contains_key(key)
            && !self.files.keys().any(|f| f.strip_prefix(key).is_some_and(|r| r.starts_with('/')))
            && !self
                .skipped
                .iter()
                .any(|s| key == s || key.strip_prefix(s.as_str()).is_some_and(|r| r.starts_with('/')))
    }
}

/// The base set a flag value names: a folder holding `import.toml`; `active` (the set `<base>/active.txt` names,
/// else the only set in `<base>`); or a set id under `<base>`.
pub fn resolve(spec: &str, base: &Path) -> Result<PathBuf, Refusal> {
    let p = Path::new(spec);
    if p.join("import.toml").is_file() {
        return Ok(p.to_path_buf());
    }
    let id = if spec == "active" {
        match std::fs::read(base.join("active.txt")) {
            Ok(b) => crate::order::parse_active(&b)?.ok_or_else(|| {
                Refusal::new(Rule::Lay5, format!("{} names no base set", base.join("active.txt").display()))
            })?,
            Err(_) => {
                let sets: Vec<String> = ob_core::dir_order::read_dir(base)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|e| e.path().join("import.toml").is_file())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect();
                let mut sets = sets;
                sets.sort();
                match &sets[..] {
                    [one] => one.clone(),
                    [] => return Err(Refusal::new(Rule::Lay5, format!("no base set in {}", base.display()))),
                    _ => {
                        return Err(Refusal::new(
                            Rule::Lay5,
                            format!("several base sets in {} and no active.txt", base.display()),
                        ));
                    }
                }
            }
        }
    } else {
        spec.to_string()
    };
    if !crate::names::is_pack_id(&id) {
        return Err(Refusal::new(Rule::Lay5, format!("{spec:?} is neither a base set folder nor a set id")));
    }
    let set = base.join(&id);
    if !set.join("import.toml").is_file() {
        return Err(Refusal::new(Rule::Lay5, format!("no finished base set {}", set.display())));
    }
    Ok(set)
}

#[cfg(test)]
pub(crate) mod tests;
