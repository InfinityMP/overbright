//! The model loop: a model edited in the modder's own 3D program, watched, each save one step of the mod's history.
//!
//! - The modder exports a model from the Browser ([`super::gltf::write_reference`]) and opens the `.gltf` in their
//!   program. [`ModelWatch`] looks at the file and its `.bin`; a pair that stayed the same over one look and holds
//!   other content than the last one taken in is a save, as the Looks watcher decides it for a paint program's
//!   work file (docs/modding/studio-looks.md).
//! - A save is mapped onto the original model's parts as the Browser's Bring back does
//!   ([`super::import::map_with_objects`]); what the file has besides the parts, the primitives whose material is
//!   not a part, are the author's own new objects: they are listed as `origin = "own"` and kept in their own glTF,
//!   which may be shared with the mod, while the model made from the game's files stays local-only.
//! - The result is the mod's model list ([`FILE`], `models.toml`): per model the files it is (kept by content in
//!   [`STORE_DIR`], never changed once written) and what it holds. A save is one step of the history through the
//!   same transaction a paint is (or the inbox when another program has the mod open), so undo takes back one
//!   save. The files in `.editor/models/` and `models/` follow the list ([`follow`]).
//!
//! Nothing here writes into the game's folder, and nothing is shared that came from the game's files.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use ob_formats::formats::solid::Solid;
use ob_formats::formats::texture::Texture;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::gltf;
use super::import::{self, Foreign, Mapped};
use crate::history::{History, Outcome, inbox};
use crate::looks::work::Imported;

/// The mod's model list, a document of the mod (one item for the history's merge).
pub const FILE: &str = "models.toml";
/// The kept files by content, in the mod's editor folder.
pub const STORE_DIR: &str = "model-store";
/// The list's format version.
pub const FORMAT: u32 = 1;
/// How often the watcher looks at the files.
pub const POLL: Duration = Duration::from_millis(50);
/// The author the window's watcher puts on its steps.
pub const AUTHOR: &str = "overbright-studio (Models)";
/// A file written within this long ago may be a second save inside the clock's grain: told apart by content.
const RACY: Duration = Duration::from_secs(3);

/// One kept file: its name in the models folder and its content's hash in [`STORE_DIR`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub name: String,
    pub blob: String,
}

/// A part of a model, or an object of the author's own, with its triangles.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub name: String,
    pub triangles: usize,
}

/// A model the mod keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub model: String,
    /// The game's hash of the model, `0x…`.
    pub hash: String,
    pub region: String,
    /// The model made from the game's files: `.editor/models/`, never shared.
    pub files: Vec<Kept>,
    pub vertices: usize,
    pub triangles: usize,
    pub parts: Vec<Piece>,
    /// New objects the file has beside the parts: the author's own, in `models/` (shared) without the game's pictures.
    #[serde(default)]
    pub objects: Vec<Piece>,
    #[serde(default)]
    pub object_files: Vec<Kept>,
}

#[derive(Serialize, Deserialize)]
struct ListFile {
    format: u32,
    #[serde(default)]
    model: Vec<Entry>,
}

/// The mod's model list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Models {
    /// By the model's hash.
    pub entries: BTreeMap<String, Entry>,
}

impl Models {
    pub fn parse(text: &str) -> Result<Models, String> {
        if text.trim().is_empty() {
            return Ok(Models::default());
        }
        let f: ListFile = toml::from_str(text).map_err(|e| format!("{FILE}: {e}"))?;
        if f.format > FORMAT {
            return Err(format!("{FILE}: format {} is newer than this Studio's ({FORMAT})", f.format));
        }
        let mut entries = BTreeMap::new();
        for e in f.model {
            for k in e.files.iter().chain(&e.object_files) {
                check_kept(k).map_err(|m| format!("{FILE}: {}: {m}", e.model))?;
            }
            if entries.insert(e.hash.clone(), e.clone()).is_some() {
                return Err(format!("{FILE}: {} is listed twice", e.model));
            }
        }
        Ok(Models { entries })
    }

    /// The list's text: models in hash order, so the same list is the same text.
    pub fn write(&self) -> String {
        let q = |s: &str| serde_json::to_string(s).unwrap_or_default();
        let kept = |v: &[Kept]| {
            v.iter()
                .map(|k| format!("{{ name = {}, blob = {} }}", q(&k.name), q(&k.blob)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let piece = |v: &[Piece]| {
            v.iter()
                .map(|k| format!("{{ name = {}, triangles = {} }}", q(&k.name), k.triangles))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut out = format!("format = {FORMAT}\n");
        for e in self.entries.values() {
            out.push_str(&format!(
                "\n[[model]]\nmodel = {}\nhash = {}\nregion = {}\nvertices = {}\ntriangles = {}\nfiles = [{}]\nparts = [{}]\nobjects = [{}]\nobject_files = [{}]\n",
                q(&e.model), q(&e.hash), q(&e.region), e.vertices, e.triangles,
                kept(&e.files), piece(&e.parts), piece(&e.objects), kept(&e.object_files)
            ));
        }
        out
    }
}

/// Where a kept file's content is.
pub fn store_path(edir: &Path, blob: &str) -> PathBuf {
    edir.join(STORE_DIR).join(blob)
}

fn blob_of(bytes: &[u8]) -> String {
    format!("{:016x}", xxhash_rust::xxh3::xxh3_64(bytes))
}

fn keep(edir: &Path, name: &str, bytes: &[u8]) -> Result<Kept, String> {
    let blob = blob_of(bytes);
    let p = store_path(edir, &blob);
    if !p.is_file() {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        ob_core::platform::fs::write_atomic(&p, bytes, true).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    Ok(Kept { name: name.to_string(), blob })
}

/// The files of the author's own objects: `<stem>.objects.gltf` + `.bin`, a glTF of the new primitives under the
/// game's Z-up root, marked `origin = "own"`, with no pictures.
pub fn object_files(stem: &str, region: &str, objects: &Foreign) -> Result<Vec<(String, Vec<u8>)>, String> {
    let bin_name = format!("{stem}.objects.bin");
    let mut buf: Vec<u8> = vec![];
    let mut views: Vec<Value> = vec![];
    let mut accessors: Vec<Value> = vec![];
    let mut put = |data: &[u8], target: u32, buf: &mut Vec<u8>| -> usize {
        while buf.len() % 4 != 0 {
            buf.push(0);
        }
        views.push(json!({ "buffer": 0, "byteOffset": buf.len(), "byteLength": data.len(), "target": target }));
        buf.extend_from_slice(data);
        views.len() - 1
    };
    let mut attrs_of: HashMap<usize, Value> = HashMap::new();
    let mut mats: Vec<Value> = vec![];
    let mut prims = vec![];
    let f32s = |it: &mut dyn Iterator<Item = f32>| -> Vec<u8> { it.flat_map(f32::to_le_bytes).collect() };
    for p in &objects.prims {
        let set = objects.sets.get(p.set).ok_or("an object has no vertices")?;
        let attrs = match attrs_of.get(&p.set) {
            Some(a) => a.clone(),
            None => {
                let n = set.positions.len();
                let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
                for v in &set.positions {
                    for k in 0..3 {
                        lo[k] = lo[k].min(v[k]);
                        hi[k] = hi[k].max(v[k]);
                    }
                }
                let bv = put(&f32s(&mut set.positions.iter().flatten().copied()), 34962, &mut buf);
                accessors.push(json!({ "bufferView": bv, "componentType": 5126, "count": n, "type": "VEC3", "min": lo, "max": hi }));
                let mut a = json!({ "POSITION": accessors.len() - 1 });
                if set.normals.len() == n && n > 0 {
                    let bv = put(&f32s(&mut set.normals.iter().flatten().copied()), 34962, &mut buf);
                    accessors.push(json!({ "bufferView": bv, "componentType": 5126, "count": n, "type": "VEC3" }));
                    a["NORMAL"] = json!(accessors.len() - 1);
                }
                if set.uvs.len() == n && n > 0 {
                    let bv = put(&f32s(&mut set.uvs.iter().flatten().copied()), 34962, &mut buf);
                    accessors.push(json!({ "bufferView": bv, "componentType": 5126, "count": n, "type": "VEC2" }));
                    a["TEXCOORD_0"] = json!(accessors.len() - 1);
                }
                attrs_of.insert(p.set, a.clone());
                a
            }
        };
        let idx: Vec<u8> = p.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
        let ibv = put(&idx, 34963, &mut buf);
        accessors.push(json!({ "bufferView": ibv, "componentType": 5125, "count": p.indices.len(), "type": "SCALAR" }));
        let mi = match mats.iter().position(|m| m["name"] == p.material.as_str()) {
            Some(i) => i,
            None => {
                mats.push(json!({ "name": p.material, "doubleSided": true, "pbrMetallicRoughness": { "metallicFactor": 0.0, "roughnessFactor": 1.0 } }));
                mats.len() - 1
            }
        };
        prims.push(json!({ "attributes": attrs, "indices": accessors.len() - 1, "material": mi, "mode": 4 }));
    }
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
    let doc = json!({
        "asset": { "version": "2.0", "generator": "Overbright Studio", "extras": {
            "origin": "own", "share": "shareable", "region": region,
            "note": "New objects made by their author beside the parts of a game model.",
        } },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [
            { "name": "OB_Z_UP", "rotation": [-std::f32::consts::FRAC_1_SQRT_2, 0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2], "children": [1] },
            { "name": format!("{stem} objects"), "mesh": 0 },
        ],
        "meshes": [{ "name": format!("{stem} objects"), "primitives": prims }],
        "buffers": [{ "uri": bin_name, "byteLength": buf.len() }],
        "bufferViews": views,
        "accessors": accessors,
        "materials": mats,
    });
    Ok(vec![
        (bin_name, buf),
        (format!("{stem}.objects.gltf"), serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?.into_bytes()),
    ])
}

/// A kept file's name is a plain file name (no folder, no `..`, no drive) and its blob is 16 hex digits: a list
/// from a mod is not trusted to point outside the models folder or the store.
fn check_kept(k: &Kept) -> Result<(), String> {
    let n = k.name.as_str();
    let plain = !n.is_empty()
        && n != "."
        && n != ".."
        && !n.contains(['/', '\\', ':', '\0'])
        && Path::new(n).components().count() == 1
        && Path::new(n).is_relative();
    if !plain {
        return Err(format!("the file name {n:?} is not a plain file name"));
    }
    if k.blob.len() != 16 || !k.blob.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err(format!("the kept file id {:?} is not 16 hex digits", k.blob));
    }
    Ok(())
}

/// The files of a model's entry and its objects as the folders hold them; each path is checked to stay under its
/// folder.
fn wanted(dir: &Path, m: &Models) -> Result<Vec<(PathBuf, String)>, String> {
    let mut v = vec![];
    for e in m.entries.values() {
        for (files, own) in [(&e.files, false), (&e.object_files, true)] {
            let base = import::models_dir(dir, own);
            for k in files {
                check_kept(k)?;
                let path = base.join(&k.name);
                if !path.starts_with(&base) || path.parent() != Some(base.as_path()) {
                    return Err(format!("{}: outside the models folder", k.name));
                }
                v.push((path, k.blob.clone()));
            }
        }
    }
    Ok(v)
}

/// Write the files of `after` into the mod (only those that differ) and remove those `before` had and `after`
/// has not: what the folders hold is what the list says, so an undone save takes its files with it. The number of
/// files changed.
pub fn materialize(dir: &Path, edir: &Path, before: &Models, after: &Models) -> Result<usize, String> {
    let mut changed = 0;
    let want = wanted(dir, after)?;
    for (path, blob) in &want {
        if std::fs::read(path).is_ok_and(|b| blob_of(&b) == *blob) {
            continue;
        }
        let bytes = std::fs::read(store_path(edir, blob))
            .map_err(|e| format!("{}: the kept file {blob} is missing: {e}", path.display()))?;
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        ob_core::platform::fs::write_atomic(path, &bytes, false).map_err(|e| format!("{}: {e}", path.display()))?;
        changed += 1;
    }
    let keep: HashSet<&PathBuf> = want.iter().map(|w| &w.0).collect();
    for (path, _) in wanted(dir, before).unwrap_or_default() {
        if !keep.contains(&path) && std::fs::remove_file(&path).is_ok() {
            changed += 1;
        }
    }
    Ok(changed)
}

/// After a step changed the list in any way (a save, undo, the inbox): the files follow when the list's text
/// changed from `before` to `after`.
pub fn follow(dir: &Path, edir: &Path, before: Option<&str>, after: Option<&str>) -> Result<usize, String> {
    if before == after {
        return Ok(0);
    }
    let b = Models::parse(before.unwrap_or_default()).unwrap_or_default();
    materialize(dir, edir, &b, &Models::parse(after.unwrap_or_default())?)
}

/// What a save came to, for the words of the status line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Take {
    pub model: String,
    pub result: Imported,
    pub triangles: usize,
    /// The author's own new objects in the save.
    pub objects: Vec<Piece>,
}

type Stamp = (Option<(u64, Option<SystemTime>)>, Option<(u64, Option<SystemTime>)>);

fn stamp1(p: &Path) -> Option<(u64, Option<SystemTime>)> {
    std::fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok()))
}

fn racy(s: Option<(u64, Option<SystemTime>)>, window: Duration) -> bool {
    let Some((_, Some(t))) = s else { return false };
    SystemTime::now().duration_since(t).map_or(true, |d| d < window)
}

/// An edited model's glTF, watched.
pub struct ModelWatch {
    dir: PathBuf,
    edir: PathBuf,
    file: PathBuf,
    orig: Solid,
    textures: HashMap<u32, Texture>,
    region: String,
    bin: PathBuf,
    bin_for: Option<(u64, Option<SystemTime>)>,
    last: Stamp,
    handled: Stamp,
    handled_hash: Option<String>,
    waiting: Option<String>,
    racy_window: Duration,
}

impl ModelWatch {
    /// Watch `file` (a glTF exported from `orig`) for the mod in `dir`. `textures` holds at least the textures
    /// `orig` names. What the file holds now counts as handled: only a later save is taken in.
    pub fn new(
        dir: &Path,
        edir: &Path,
        file: &Path,
        orig: Solid,
        textures: HashMap<u32, Texture>,
        region: &str,
    ) -> ModelWatch {
        let mut w = ModelWatch {
            dir: dir.to_path_buf(),
            edir: edir.to_path_buf(),
            file: file.to_path_buf(),
            orig,
            textures,
            region: region.to_string(),
            bin: file.with_extension("bin"),
            bin_for: None,
            last: (None, None),
            handled: (None, None),
            handled_hash: None,
            waiting: None,
            racy_window: RACY,
        };
        w.last = w.stamp();
        w.handled = w.last;
        w.handled_hash = w.content_hash().ok();
        w
    }

    /// The file watched.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The model watched.
    pub fn model(&self) -> &str {
        &self.orig.name
    }

    #[cfg(test)]
    pub(crate) fn set_racy_window(&mut self, d: Duration) {
        self.racy_window = d;
    }

    fn stamp(&mut self) -> Stamp {
        let g = stamp1(&self.file);
        if g != self.bin_for {
            // The `.bin` the file names (an export names its own; another program may name another).
            self.bin = std::fs::read(&self.file)
                .ok()
                .and_then(|t| serde_json::from_slice::<Value>(&t).ok())
                .and_then(|d| d["buffers"][0]["uri"].as_str().map(str::to_string))
                .filter(|u| {
                    !u.is_empty() && !u.contains("..") && !u.contains('/') && !u.contains('\\') && !u.contains(':')
                })
                .map_or_else(|| self.file.with_extension("bin"), |u| self.file.with_file_name(u));
            self.bin_for = g;
        }
        (g, stamp1(&self.bin))
    }

    fn content_hash(&self) -> Result<String, String> {
        let a = std::fs::read(&self.file).map_err(|e| format!("{}: {e}", self.file.display()))?;
        let b = std::fs::read(&self.bin).map_err(|e| format!("{}: {e}", self.bin.display()))?;
        Ok(format!("{}{}", blob_of(&a), blob_of(&b)))
    }

    /// One look: a save that settled (the pair stayed the same over one look, with other content than the last
    /// one taken in), by its content hash. A pair still being written, or not there, is looked at again.
    pub fn poll(&mut self) -> Option<Result<String, String>> {
        let now = self.stamp();
        if now.0.is_none() || now.1.is_none() || now != self.last {
            self.last = now;
            return None;
        }
        let recent = racy(now.0, self.racy_window) || racy(now.1, self.racy_window);
        if now == self.handled && !recent {
            return None;
        }
        let hash = match self.content_hash() {
            Ok(h) => h,
            Err(e) => return Some(Err(e)),
        };
        if self.handled_hash.as_ref() == Some(&hash) {
            self.handled = now;
            self.waiting = None;
            return None;
        }
        if now == self.handled && self.waiting.as_ref() != Some(&hash) {
            // The same stamp as the save before with other content: two looks to be sure it settled.
            self.waiting = Some(hash);
            return None;
        }
        self.handled = now;
        self.handled_hash = Some(hash.clone());
        self.waiting = None;
        Some(Ok(hash))
    }

    /// The file as it is now, mapped onto the model, with the files it makes.
    fn make(&self) -> Result<(Mapped, Entry, Vec<(String, Vec<u8>)>, Vec<(String, Vec<u8>)>), String> {
        let foreign = super::worker::read(&self.file).map_err(|r| r.to_string())?;
        let mapped = import::map_with_objects(&foreign, &self.orig, &self.textures).map_err(|r| r.to_string())?;
        let files = import::model_files(&mapped.imported, &self.textures, &self.region, false)?;
        let stem = gltf::file_stem(&self.orig.name);
        let objects: Vec<Piece> = {
            let mut v: Vec<Piece> = vec![];
            for p in &mapped.objects.prims {
                match v.iter_mut().find(|x| x.name == p.material) {
                    Some(x) => x.triangles += p.indices.len() / 3,
                    None => v.push(Piece { name: p.material.clone(), triangles: p.indices.len() / 3 }),
                }
            }
            v
        };
        let ofiles = if objects.is_empty() { vec![] } else { object_files(&stem, &self.region, &mapped.objects)? };
        let s = &mapped.imported.solid;
        let entry = Entry {
            model: s.name.clone(),
            hash: format!("0x{:08X}", s.hash),
            region: self.region.clone(),
            files: vec![],
            vertices: s.vertices.len(),
            triangles: s.indices.len() / 3,
            parts: mapped.imported.parts.iter().map(|(n, t)| Piece { name: n.clone(), triangles: *t }).collect(),
            objects,
            object_files: vec![],
        };
        Ok((mapped, entry, files, ofiles))
    }

    /// Take the file in now as one step of the mod's history `h` by `author` (the inbox when another program has
    /// the mod open); the files in the mod follow.
    pub fn import(&mut self, h: &mut History, author: &str) -> Result<Take, String> {
        let (mapped, mut entry, files, ofiles) = self.make()?;
        for (n, b) in &files {
            entry.files.push(keep(&self.edir, n, b)?);
        }
        for (n, b) in &ofiles {
            entry.object_files.push(keep(&self.edir, n, b)?);
        }
        let mut list = Models::parse(h.doc(FILE).unwrap_or_default())?;
        let take = |result| Take {
            model: entry.model.clone(),
            result,
            triangles: entry.triangles,
            objects: entry.objects.clone(),
        };
        if list.entries.get(&entry.hash) == Some(&entry) {
            return Ok(take(Imported::Unchanged));
        }
        let label = if entry.objects.is_empty() {
            format!("Model {}", entry.model)
        } else {
            format!("Model {} (+{} own)", entry.model, entry.objects.len())
        };
        list.entries.insert(entry.hash.clone(), entry.clone());
        let docs = BTreeMap::from([(FILE.to_string(), Some(list.write()))]);
        let before = h.doc(FILE).map(str::to_string);
        let _ = mapped;
        let result = if h.writable() {
            match h.transact(author, &label, None, &docs, None).map_err(|e| e.to_string())? {
                Outcome::Made(seq) => {
                    h.save().map_err(|e| format!("not saved: {e}"))?;
                    follow(&self.dir, &self.edir, before.as_deref(), h.doc(FILE))?;
                    Imported::Step(seq)
                }
                Outcome::Unchanged => Imported::Unchanged,
                o => return Err(format!("not made: {o:?}")),
            }
        } else {
            let req = inbox::Request { id: inbox::new_id(), author: author.into(), label, base: Some(h.seq()), docs };
            inbox::submit(&self.edir, &req).map_err(|e| format!("the request was not sent: {e}"))?;
            Imported::Sent(req.id)
        };
        Ok(take(result))
    }

    /// One look at the file: a save that settled is taken in (`done` after it), and the files follow the list
    /// when a step came another way (undo, the inbox). `text` is the list's text the files were last written
    /// from (None at the first look).
    pub fn tick(
        &mut self,
        h: &mut History,
        author: &str,
        text: &mut Option<String>,
        done: &mut dyn FnMut(Result<Take, String>),
    ) -> Result<(), String> {
        match self.poll() {
            Some(Ok(_)) => {
                let r = self.import(h, author);
                if let Ok(t) = &r
                    && matches!(t.result, Imported::Step(_))
                {
                    *text = h.doc(FILE).map(str::to_string);
                }
                done(r);
            }
            Some(Err(e)) => done(Err(e)),
            None => {}
        }
        h.tick(Instant::now()).map_err(|e| e.to_string())?;
        let now = h.doc(FILE).map(str::to_string);
        if now != *text {
            follow(&self.dir, &self.edir, text.as_deref(), now.as_deref())?;
            *text = now;
        }
        Ok(())
    }

    /// Watch until `until` (or `stop` says so): each save is taken in as it settles; `every`: how often the file
    /// is looked at.
    pub fn watch(
        &mut self,
        h: &mut History,
        author: &str,
        every: Duration,
        until: Option<Instant>,
        stop: &dyn Fn() -> bool,
        done: &mut dyn FnMut(Result<Take, String>),
    ) -> Result<(), String> {
        let mut text = h.doc(FILE).map(str::to_string);
        loop {
            self.tick(h, author, &mut text, done)?;
            if stop() || until.is_some_and(|u| Instant::now() >= u) {
                return Ok(());
            }
            std::thread::sleep(every);
        }
    }
}

/// A take-in's words for the status line.
pub fn words(t: &Take) -> String {
    let own = if t.objects.is_empty() {
        String::new()
    } else {
        format!(
            ", {} new object{} marked as your own ({})",
            t.objects.len(),
            if t.objects.len() == 1 { "" } else { "s" },
            t.objects.iter().map(|o| o.name.as_str()).collect::<Vec<_>>().join(", ")
        )
    };
    let what = match &t.result {
        Imported::Step(seq) => format!("made step {seq}"),
        Imported::Unchanged => "unchanged".to_string(),
        Imported::Sent(_) => "sent to the window".to_string(),
    };
    format!("{}: {what} ({} triangles{own})", t.model, t.triangles)
}

/// What the window's watcher has done so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchState {
    pub running: bool,
    /// Saves taken in (a save that made no step is counted too).
    pub takes: usize,
    /// The last take-in in words ([`words`]).
    pub last: Option<String>,
    /// What went wrong last: a save that does not map, the history; cleared by the next take-in.
    pub error: Option<String>,
}

struct Shared {
    stop: std::sync::atomic::AtomicBool,
    state: std::sync::Mutex<WatchState>,
}

/// A model's glTF watched by a thread of the window (the command line's `browser watch`): each settled save is one
/// step of the mod's history, sent through the inbox to the window that has the mod open.
pub struct Watcher {
    shared: std::sync::Arc<Shared>,
    handle: Option<std::thread::JoinHandle<()>>,
    pub model: String,
    pub file: PathBuf,
}

impl Watcher {
    pub fn start(
        dir: &Path,
        edir: &Path,
        file: &Path,
        orig: Solid,
        textures: HashMap<u32, Texture>,
        region: &str,
    ) -> Watcher {
        use std::sync::atomic::Ordering;
        let shared = std::sync::Arc::new(Shared {
            stop: std::sync::atomic::AtomicBool::new(false),
            state: std::sync::Mutex::new(WatchState { running: true, ..Default::default() }),
        });
        let (model, file_owned) = (orig.name.clone(), file.to_path_buf());
        let mut w = ModelWatch::new(dir, edir, file, orig, textures, region);
        let (dir, edir, sh) = (dir.to_path_buf(), edir.to_path_buf(), shared.clone());
        let handle = std::thread::spawn(move || {
            let set = |f: &dyn Fn(&mut WatchState)| {
                if let Ok(mut s) = sh.state.lock() {
                    f(&mut s);
                }
            };
            let disk: std::sync::Arc<dyn crate::history::disk::Disk> = std::sync::Arc::new(crate::history::disk::Real);
            let mut h = match History::open(&dir, &edir, &crate::mod_docs(&dir), AUTHOR, disk) {
                Ok(h) => h,
                Err(e) => {
                    set(&|s| {
                        s.error = Some(format!("{}: {e}", dir.display()));
                        s.running = false;
                    });
                    return;
                }
            };
            let mut text = h.doc(FILE).map(str::to_string);
            while !sh.stop.load(Ordering::SeqCst) {
                let r = w.tick(&mut h, AUTHOR, &mut text, &mut |r| match r {
                    Ok(t) => set(&|s| {
                        s.takes += 1;
                        s.error = None;
                        s.last = Some(words(&t));
                    }),
                    Err(e) => set(&|s| s.error = Some(e.clone())),
                });
                if let Err(e) = r {
                    set(&|s| s.error = Some(e.clone()));
                }
                std::thread::sleep(POLL);
            }
            set(&|s| s.running = false);
        });
        Watcher { shared, handle: Some(handle), model, file: file_owned }
    }

    pub fn state(&self) -> WatchState {
        self.shared.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn stop(&mut self) {
        self.shared.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests;
