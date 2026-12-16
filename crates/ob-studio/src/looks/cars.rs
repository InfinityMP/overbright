//! The car textures Looks paints (`car:0x…`), read from the game's texture files the way the game reads them: from the
//! open items of a graduated base set when it holds them (the pixels stay in the mapped bundle until a picture is
//! made), else from the original's bytes (docs/modding/asset-format/textures.md §12.1).
//!
//! The files are each car's `CARS/<NAME>/TEXTURES.BIN`, the shared `CARS/TEXTURES.BIN` and `CARS/WHEELS/TEXTURES.BIN`
//! and the packs of `GLOBAL/GLOBALB.BUN`: the car renderer's own list. A car texture is named by its hash alone (the
//! mod's pack folder `textures/car/` applies to every car that uses it), so the first file that holds a hash gives it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use super::{Domain, Original, TextureId, Textures};

/// One car texture of the list: what the search shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarTexture {
    pub hash: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

impl CarTexture {
    pub fn id(&self) -> TextureId {
        TextureId::new(Domain::Car, self.hash)
    }
}

/// The game's car textures, read on demand from the game folder `root`.
pub struct CarTextures {
    root: PathBuf,
    index: Arc<OnceLock<Vec<CarTexture>>>,
    started: Mutex<bool>,
    found: Mutex<HashMap<u32, Option<Original>>>,
}

impl CarTextures {
    pub fn new(root: &Path) -> CarTextures {
        CarTextures {
            root: root.to_path_buf(),
            index: Arc::new(OnceLock::new()),
            started: Mutex::new(false),
            found: Mutex::new(HashMap::new()),
        }
    }

    /// The files that hold car textures, in the order the first hit counts.
    pub fn files(&self) -> Vec<PathBuf> {
        let mut own: Vec<PathBuf> = std::fs::read_dir(ob_core::game_fs::path(&self.root, "CARS"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join("TEXTURES.BIN"))
            .filter(|p| p.is_file() && p.parent().and_then(|d| d.file_name()).is_some_and(|n| !n.eq_ignore_ascii_case("WHEELS")))
            .collect();
        own.sort();
        let mut v = own;
        for rel in ["CARS/TEXTURES.BIN", "CARS/WHEELS/TEXTURES.BIN", "GLOBAL/GLOBALB.BUN"] {
            let p = ob_core::game_fs::path(&self.root, rel);
            if p.is_file() {
                v.push(p);
            }
        }
        v
    }

    /// Every texture of the files, as the search lists them (a hash once). Made on first use.
    fn build(root: &Path, files: &[PathBuf]) -> Vec<CarTexture> {
        let _ = root;
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for f in files {
            let Ok(list) = ob_assets::car::texture_file(f) else { continue };
            for t in list {
                if seen.insert(t.hash) {
                    out.push(CarTexture { hash: t.hash, name: t.name.clone(), width: t.width, height: t.height });
                }
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then(a.hash.cmp(&b.hash)));
        out
    }

    /// Start listing the textures on a worker thread (the first search does it; a window calls it when Looks opens).
    pub fn start(&self) {
        let mut s = self.started.lock().unwrap_or_else(|e| e.into_inner());
        if *s {
            return;
        }
        *s = true;
        let (root, files, index) = (self.root.clone(), self.files(), self.index.clone());
        std::thread::spawn(move || {
            let _ = index.set(CarTextures::build(&root, &files));
        });
    }

    /// The list, once the worker has made it (None: still reading).
    pub fn list(&self) -> Option<&[CarTexture]> {
        self.start();
        self.index.get().map(Vec::as_slice)
    }

    /// The list, waiting for it (the command line, tests).
    pub fn list_blocking(&self) -> &[CarTexture] {
        if let Some(l) = self.index.get() {
            return l;
        }
        let files = self.files();
        let _ = self.index.set(CarTextures::build(&self.root, &files));
        self.index.get().map(Vec::as_slice).unwrap_or(&[])
    }

    /// The textures whose name or hash holds every word (`0x…` or plain hex for a hash), at most `max`.
    pub fn find(&self, text: &str, max: usize) -> Option<Vec<CarTexture>> {
        let words: Vec<String> = text.split_whitespace().map(str::to_ascii_lowercase).collect();
        let list = self.list()?;
        Some(
            list.iter()
                .filter(|t| {
                    let name = t.name.to_ascii_lowercase();
                    let hex = format!("{:08x}", t.hash);
                    words.iter().all(|w| {
                        let h = w.strip_prefix("0x").unwrap_or(w);
                        name.contains(w.as_str()) || (!h.is_empty() && h.bytes().all(|c| c.is_ascii_hexdigit()) && hex.contains(h))
                    })
                })
                .take(max)
                .cloned()
                .collect(),
        )
    }

    fn read(&self, hash: u32) -> Option<Original> {
        for f in self.files() {
            // The open items read only the wanted image; the original's parser reads the whole file.
            let want = move |h: u32| h == hash;
            let list = ob_asset_format::textures::open_textures(&f, Some(&want))
                .or_else(|| ob_assets::car::texture_file(&f).ok())
                .unwrap_or_default();
            if let Some(t) = list.into_iter().find(|t| t.hash == hash) {
                return Some(Original {
                    name: t.name.clone(),
                    width: t.width,
                    height: t.height,
                    rgba: t.decode_rgba(),
                    used_by: Vec::new(),
                });
            }
        }
        None
    }
}

impl Textures for CarTextures {
    fn original(&self, id: TextureId) -> Option<Original> {
        if id.domain != Domain::Car {
            return None;
        }
        if let Some(o) = self.found.lock().unwrap_or_else(|e| e.into_inner()).get(&id.hash) {
            return o.clone();
        }
        let o = self.read(id.hash);
        self.found.lock().unwrap_or_else(|e| e.into_inner()).insert(id.hash, o.clone());
        o
    }
}

/// The region's world for world textures, the car files for car textures.
pub struct GameTextures<'a> {
    pub world: &'a ob_assets::world::World,
    pub cars: Option<&'a CarTextures>,
}

impl Textures for GameTextures<'_> {
    fn original(&self, id: TextureId) -> Option<Original> {
        match id.domain {
            Domain::World => self.world.original(id),
            Domain::Car => self.cars?.original(id),
        }
    }
}
