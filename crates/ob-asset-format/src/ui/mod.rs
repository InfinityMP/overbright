//! The front end's files (docs/modding/asset-format/ui.md): the menu packages (FEng, chunks `0x30203` and `0x30210`)
//! and the fonts (`0x30201`) of the menu files as text.
//!
//! Every menu file gets a folder of its own, `ui/<file>/`, with `index.toml` (what the file holds: its packages and
//! fonts in the file's order and how many texture packs), `packages/<NAME>.toml` and `fonts/<name>.toml`. The same
//! package in two files is written for each, so a file the player replaced in the game folder after the import is read
//! from there without touching the others. A file is written with all its packages and fonts or not at all: when one of
//! them holds something the model does not, the file stays whole in the residual and the game reads the original.
//!
//! - A plain package and a font are written back exactly (proof `bytes`). A compressed package is unpacked; no
//!   compressor for the game's streams exists, so its chunk stays beside the text (proof `values`).
//! - A menu file that is packed as a whole (`FrontB.lzc`, `GlobalB.lzc`, `InGameCommon.lzc`) is kept as it is, and its
//!   content is written the same way. Where the content is that of the plain file beside it (`GLOBALB.BUN`,
//!   `InGameCommon.bun`) the index says so (`same_as`) and nothing is written twice.
//! - `FrontB.lzc`'s texture packs are items too ([`TEXTURES_FRONTB`]): the textures kind reads plain files only.
//!
//! [`load_files`] is the game's loader: the open items where the mounted base set holds a file as such, the original
//! file otherwise. [`merge`] puts a mod pack's files over what it gives.

pub mod font;
pub mod merge;
pub mod package;
pub(crate) mod tree;

use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::roads_text::{BytesModel, last_id, put_u32};
use crate::text::toml_string;
use crate::textures::{self, set::TEXTURE_PACK};
use crate::{Refusal, Rule};
use font::FontDoc;
use ob_core::game_fs::Mapped;
use ob_formats::formats::bundle::{Chunk, chunks, walk};
use ob_formats::formats::fe_font_data::Font;
use ob_formats::formats::feng_data::Package;
use ob_formats::formats::texture::{Texture, parse_texture_pack, parse_texture_pack_where};
use ob_formats::formats::{fe_font, feng, jdlz};
use package::Pkg;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

pub const FOLDER: &str = "ui";
const INDEX_SCHEMA: &str = "ob.ui-file/1.0";
const FONT: u32 = 0x0003_0201;
const PACKAGE: u32 = 0x0003_0203;
const PACKED_PACKAGE: u32 = 0x0003_0210;
const IDS: [u32; 3] = [FONT, PACKAGE, PACKED_PACKAGE];
const GLOBALB: &str = "GLOBAL/GLOBALB.BUN";
const GLOBALB_PACKED: &str = "GLOBAL/GlobalB.lzc";
const FRONTB: &str = "FRONTEND/FrontB.lzc";

/// The folder of a menu file's items: the file id of its path, with `_lzc` for a file packed as a whole.
pub fn dir_of(path: &str) -> String {
    let packed = if is_packed_name(path) { "_lzc" } else { "" };
    format!("{FOLDER}/{}{packed}", textures::file_id(path))
}

fn is_packed_name(path: &str) -> bool {
    path.len() > 4 && path.as_bytes()[path.len() - 4..].eq_ignore_ascii_case(b".lzc")
}

/// A menu file's content: the file itself, or what it unpacks to.
fn content(bytes: &[u8]) -> Option<Cow<'_, [u8]>> {
    if bytes.starts_with(jdlz::MAGIC) { jdlz::decompress(bytes).ok().map(Cow::Owned) } else { Some(Cow::Borrowed(bytes)) }
}

// ---- the index of a file ----------------------------------------------------------------------------------------

/// What `ui/<file>/index.toml` says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    /// The game file.
    pub file: String,
    /// The file beside it with the same content; the lists are then empty.
    pub same_as: Option<String>,
    /// How many texture packs the file holds (their items are the textures kinds').
    pub texture_packs: usize,
    /// Names, in the file's order.
    pub packages: Vec<String>,
    pub fonts: Vec<String>,
}

impl Index {
    fn write(&self) -> String {
        let mut o = format!("schema = \"{INDEX_SCHEMA}\"\nfile = {}\n", toml_string(&self.file));
        if let Some(s) = &self.same_as {
            o.push_str(&format!("same_as = {}\n", toml_string(s)));
            return o;
        }
        o.push_str(&format!("texture_packs = {}\n", self.texture_packs));
        for (k, v) in [("packages", &self.packages), ("fonts", &self.fonts)] {
            o.push_str(&format!("{k} = ["));
            for n in v {
                o.push_str(&format!("\n  {},", toml_string(n)));
            }
            o.push_str(if v.is_empty() { "]\n" } else { "\n]\n" });
        }
        o
    }

    pub fn parse(src: &str) -> Result<Index, Refusal> {
        let doc = tree::parse(src)?;
        let mut r = tree::Rd::new(&doc.root, &doc.nums);
        package::check_schema(&mut r, "ui-file", 0)?;
        let x = Index {
            file: r.str("file")?.ok_or_else(|| tree::missing("file"))?.to_string(),
            same_as: r.str("same_as")?.map(str::to_string),
            texture_packs: r.int("texture_packs", 0, 1 << 16)?.unwrap_or(0) as usize,
            packages: r.strings("packages")?.unwrap_or_default(),
            fonts: r.strings("fonts")?.unwrap_or_default(),
        };
        r.finish()?;
        for (k, v, ok) in [("packages", &x.packages, package::is_stem as fn(&str) -> bool), ("fonts", &x.fonts, font::is_name)] {
            if let Some(n) = v.iter().find(|n| !ok(n)) {
                return Err(Refusal::new(Rule::Ui1, format!("{n:?} is not a name")).in_field(k));
            }
        }
        Ok(x)
    }
}

// ---- import -----------------------------------------------------------------------------------------------------

/// One package or font of a file: its item, its text and the bytes the text stands for.
struct Part {
    item: String,
    text: String,
    bytes: Vec<u8>,
}

/// One file's items.
struct FileUi {
    index: Index,
    parts: Vec<Part>,
}

fn read_part(c: &Chunk, dir: &str, index: &mut Index) -> Option<Part> {
    let part = if c.id == FONT {
        let f = FontDoc::from_bytes(c.body)?;
        index.fonts.push(f.name.clone());
        Part { item: format!("{dir}/fonts/{}.toml", f.name), text: f.write(), bytes: c.body.to_vec() }
    } else {
        let bytes = feng::package_bytes(c)?;
        let p = Pkg::from_bytes(&bytes)?;
        let stem = package::stem(&p.package.name)?;
        index.packages.push(stem.to_string());
        Part { item: format!("{dir}/packages/{stem}.toml"), text: p.write(), bytes }
    };
    (encoded(&part.item, &part.text).ok()? == part.bytes).then_some(part)
}

/// The items of the file `path`; `beside`: the unit's other files. None when the file is not written (a package or font
/// the model does not hold, UI.14, or two of one name, UI.13).
fn read_file(path: &str, bytes: &[u8], beside: &[InputFile]) -> Option<FileUi> {
    use rayon::prelude::*;
    let data = content(bytes)?;
    let dir = dir_of(path);
    let mut index = Index { file: path.to_string(), ..Default::default() };
    if is_packed_name(path) {
        let plain = path[..path.len() - 4].to_string() + ".bun";
        let twin = beside.iter().find(|f| f.path.eq_ignore_ascii_case(&plain));
        if let Some(f) = twin.filter(|f| f.bytes[..] == data[..]) {
            index.same_as = Some(f.path.to_string());
            return Some(FileUi { index, parts: Vec::new() });
        }
    }
    let mut found = Vec::new();
    walk(chunks(&data, 0), &mut |c| {
        if IDS.contains(&c.id) {
            found.push(c);
        } else if c.id == TEXTURE_PACK {
            index.texture_packs += 1;
        }
    });
    let read: Vec<Option<(Part, Index)>> = found
        .par_iter()
        .map(|c| {
            let mut own = Index::default();
            read_part(c, &dir, &mut own).map(|p| (p, own))
        })
        .collect();
    let mut parts: Vec<Part> = Vec::with_capacity(read.len());
    for r in read {
        let (part, own) = r?;
        if parts.iter().any(|p| p.item.eq_ignore_ascii_case(&part.item)) {
            return None;
        }
        index.packages.extend(own.packages);
        index.fonts.extend(own.fonts);
        parts.push(part);
    }
    Some(FileUi { index, parts })
}

/// The bytes the text of an item stands for: the FEng file, the font chunk's body.
fn encoded(item: &str, text: &str) -> Result<Vec<u8>, String> {
    if item.contains("/fonts/") {
        FontDoc::parse(text).map_err(|r| format!("{item}: {r}"))?.encode()
    } else {
        Pkg::parse(text).map_err(|r| format!("{item}: {r}"))?.encode()
    }
}

struct UiSession {
    files: HashMap<String, FileUi>,
    /// The file being walked and the chunk of it that comes next.
    at: (String, usize),
}

impl Session for UiSession {
    fn wants(&self, file: &InputFile) -> bool {
        self.files.get(file.path).is_some_and(|f| !f.parts.is_empty()) && !file.bytes.starts_with(jdlz::MAGIC)
    }

    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        if self.at.0 != file.path {
            self.at = (file.path.to_string(), 0);
        }
        let n = self.at.1;
        self.at.1 += 1;
        let Some(part) = self.files.get(file.path).and_then(|f| f.parts.get(n)) else {
            let why = "a file with a menu package or a font the text form does not hold is kept whole";
            return Some(Taken { claim: Claim::Keep(why), items: Vec::new() });
        };
        let proof = if c.id == PACKED_PACKAGE { Proof::Values } else { Proof::Bytes };
        // The items themselves come with the file's index at the end.
        Some(Taken {
            claim: Claim::Decode { count: 1, items: vec![part.item.clone()], proof, patches: vec![] },
            items: Vec::new(),
        })
    }

    fn finish(&mut self) -> Vec<Item> {
        let mut files: Vec<FileUi> = self.files.drain().map(|(_, f)| f).collect();
        files.sort_by(|a, b| a.index.file.cmp(&b.index.file));
        let mut out = Vec::new();
        for f in files {
            out.push(Item {
                path: format!("{}/index.toml", dir_of(&f.index.file)),
                bytes: f.index.write().into_bytes(),
                stored: true,
            });
            out.extend(f.parts.into_iter().map(|p| Item { path: p.item, bytes: p.text.into_bytes(), stored: true }));
        }
        out
    }
}

/// The menu files of a unit (`ui`), and, as a plug-in of the cars kind, the packages of its file `GLOBALB.BUN`
/// (`ui-globalb`).
pub struct Ui {
    name: &'static str,
    globalb: bool,
}

pub static UI: Ui = Ui { name: "ui", globalb: false };
pub static UI_GLOBALB: Ui = Ui { name: "ui-globalb", globalb: true };

impl Ui {
    fn files(&self, input: &UnitInput) -> HashMap<String, FileUi> {
        input
            .files
            .iter()
            .filter_map(|f| read_file(f.path, &f.bytes, &input.files).map(|u| (f.path.to_string(), u)))
            .collect()
    }

    fn owns(&self, item: &str) -> bool {
        item.starts_with("ui/") && item.starts_with("ui/global_globalb") == self.globalb
    }
}

impl Kind for Ui {
    fn name(&self) -> &'static str {
        self.name
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        8
    }

    fn version(&self) -> u32 {
        1
    }

    fn scope(&self) -> Scope {
        if self.globalb {
            return Scope::new(&["global"]).files(&[GLOBALB, GLOBALB_PACKED]).chunks(Chunks::Ids(&IDS)).within("cars");
        }
        Scope::new(&["frontend", "global", "text-*"])
            .files(&[
                FRONTB,
                "GLOBAL/GLOBALA.BUN",
                "GLOBAL/InGame*.bun",
                "GLOBAL/InGameCommon.lzc",
                "GLOBAL/HUD_CustomTextures_ALL.bin",
                "LANGUAGES/*.bin",
            ])
            .chunks(Chunks::Ids(&IDS))
    }

    fn session<'a>(&'a self, input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(UiSession { files: self.files(input), at: (String::new(), 0) }))
    }

    fn encode(&self, _unit: &str, items: &dyn ItemSet, _original: &str, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        let path = node.items.first().ok_or("a menu node names its item")?;
        let text = items.get(path).ok_or_else(|| format!("no item {path}"))?;
        let body = encoded(path, std::str::from_utf8(&text).map_err(|_| format!("{path} is not text"))?)?;
        put_u32(out, last_id(&node.path).ok_or("a node without a chunk id")?);
        put_u32(out, body.len() as u32);
        out.extend_from_slice(&body);
        Ok(())
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in self.files(input).into_values() {
            m.insert(format!("{}/index.toml", dir_of(&f.index.file)), f.index.write().into_bytes());
            m.extend(f.parts.into_iter().map(|p| (p.item, p.bytes)));
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        use rayon::prelude::*;
        let own: Vec<String> = items.paths().into_iter().filter(|p| self.owns(p)).collect();
        own.into_par_iter()
            .map(|p| {
                let text = items.get(&p).ok_or_else(|| format!("no item {p}"))?;
                let text = std::str::from_utf8(&text).map_err(|_| format!("{p} is not text"))?;
                let bytes = if p.ends_with("/index.toml") {
                    Index::parse(text).map_err(|r| format!("{p}: {r}"))?.write().into_bytes()
                } else {
                    encoded(&p, text)?
                };
                Ok((p, bytes))
            })
            .collect::<Result<BTreeMap<_, _>, String>>()
            .map(|m| Box::new(BytesModel(m)) as Box<dyn Model>)
    }
}

/// The texture packs inside `FRONTEND/FrontB.lzc`, a file packed as a whole: items like the textures kind's, for the
/// file's content. The file itself is kept.
pub struct TexturesFrontB;

pub static TEXTURES_FRONTB: TexturesFrontB = TexturesFrontB;

struct FrontBSession(Vec<Item>);

impl Session for FrontBSession {
    fn wants(&self, _file: &InputFile) -> bool {
        false
    }
    fn claim(&mut self, _file: &InputFile, _c: &ChunkInfo) -> Option<Taken> {
        None
    }
    fn finish(&mut self) -> Vec<Item> {
        std::mem::take(&mut self.0)
    }
}

impl Kind for TexturesFrontB {
    fn name(&self) -> &'static str {
        "textures-frontb"
    }
    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        8
    }

    fn version(&self) -> u32 {
        // 2: images of block-compressed packs are KTX 2.0 with Zstandard levels (textures/ktx2.rs).
        2
    }

    fn scope(&self) -> Scope {
        Scope::new(&["frontend"]).files(&[FRONTB]).chunks(Chunks::Ids(&[TEXTURE_PACK]))
    }

    fn session<'a>(&'a self, input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        let items = input.files.iter().filter_map(|f| textures::items_of_content(f.path, &content(&f.bytes)?)).flatten();
        Ok(Box::new(FrontBSession(items.collect())))
    }

    fn encode(&self, _unit: &str, _items: &dyn ItemSet, original: &str, _node: &Node, _out: &mut Vec<u8>) -> Result<(), String> {
        Err(format!("{original} is kept whole"))
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let files: Option<Vec<(&str, Cow<[u8]>)>> = input.files.iter().map(|f| Some((f.path, content(&f.bytes)?))).collect();
        let files = files.ok_or("a packed file does not unpack")?;
        Ok(Box::new(textures::content_model(&files)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        textures::open_model(items, textures::is_frontb_item)
    }
}

// ---- the game's loader ------------------------------------------------------------------------------------------

/// What one menu file gives the front end.
#[derive(Default)]
pub struct MenuFile {
    pub packages: Vec<Package>,
    /// The texture packs in the file's order.
    pub textures: Vec<Vec<Texture>>,
    pub fonts: Vec<Font>,
}

/// The open items of a menu file.
struct Open {
    index: Index,
    items: HashMap<String, Mapped>,
    /// The file whose textures they are (the plain one of a packed copy).
    textures: PathBuf,
}

/// The open items of the menu file at `path`; None when the mounted base set does not hold it as items.
fn open(path: &Path) -> Option<Open> {
    let get = |p: &Path| -> Option<(Index, HashMap<String, Mapped>)> {
        let items: HashMap<String, Mapped> = ob_core::game_fs::items_of(p, FOLDER).into_iter().collect();
        let text = std::str::from_utf8(items.get("INDEX.TOML")?).ok()?;
        match Index::parse(text) {
            Ok(x) => Some((x, items)),
            Err(r) => {
                log::warn!("{}: the open menu items are not used ({r}); the original file is read", p.display());
                None
            }
        }
    };
    let (index, items) = get(path)?;
    let Some(twin) = &index.same_as else { return Some(Open { index, items, textures: path.to_path_buf() }) };
    let plain = path.with_file_name(twin.rsplit('/').next()?);
    let (index, items) = get(&plain).filter(|(x, _)| x.same_as.is_none())?;
    Some(Open { index, items, textures: plain })
}

/// The file at `path` as it is stored.
fn read_content(path: &Path) -> Result<Vec<u8>, String> {
    let data = ob_core::game_fs::read_file(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    if data.starts_with(jdlz::MAGIC) { jdlz::decompress(&data).map_err(|e| format!("{}: {e}", path.display())) } else { Ok(data) }
}

/// The original file's packages, fonts and textures, as the engine's readers give them; a part that does not read is
/// logged and left out.
fn original(path: &Path, textures_only: bool) -> Result<MenuFile, String> {
    let data = read_content(path)?;
    let mut f = MenuFile::default();
    walk(chunks(&data, 0), &mut |c| {
        if c.id == TEXTURE_PACK {
            match parse_texture_pack(c) {
                Ok(ts) => f.textures.push(ts),
                Err(e) => log::warn!("{}: texture pack: {e}", path.display()),
            }
        } else if textures_only {
        } else if let Some(bytes) = feng::package_bytes(&c) {
            match feng::parse(&bytes) {
                Ok(p) => f.packages.push(p),
                Err(e) => log::warn!("{}: package: {e}", path.display()),
            }
        } else if c.id == FONT {
            match fe_font::parse(c.body) {
                Ok(v) => f.fonts.push(v),
                Err(e) => log::warn!("{}: font: {e}", path.display()),
            }
        }
    });
    Ok(f)
}

fn text_of<'a>(o: &'a Open, folder: &str, name: &str) -> Result<&'a str, String> {
    let key = format!("{folder}/{name}.TOML").to_ascii_uppercase();
    let m = o.items.get(&key).ok_or_else(|| format!("no item {key}"))?;
    std::str::from_utf8(m).map_err(|_| format!("{key} is not text"))
}

/// The menu files `files` (game paths) of the game folder `root`, each from its open items where the base set holds
/// them and from the original file otherwise. A package an earlier file of the list gives is left out of a later one:
/// the first of a name is the one the game uses. The result is the same either way.
pub fn load_files(root: &Path, files: &[String]) -> Vec<Result<MenuFile, String>> {
    use rayon::prelude::*;
    enum Step {
        Open(Box<Open>, MenuFile),
        Done(Result<MenuFile, String>),
    }
    let mut steps: Vec<Step> = files
        .par_iter()
        .map(|file| {
            let path = ob_core::game_fs::path(root, file);
            let Some(o) = open(&path) else { return Step::Done(original(&path, false)) };
            let mut f = MenuFile::default();
            if o.index.texture_packs > 0 {
                match textures::open_packs(&o.textures, None).filter(|p| p.len() == o.index.texture_packs) {
                    Some(p) => f.textures = p,
                    // Its textures are no items (a pack the textures kind keeps): those alone from the file.
                    None => match original(&path, true) {
                        Ok(own) => f.textures = own.textures,
                        Err(e) => return Step::Done(Err(e)),
                    },
                }
            }
            for n in &o.index.fonts {
                match text_of(&o, "fonts", n).and_then(|t| FontDoc::parse(t).map_err(|r| r.to_string())?.engine()) {
                    Ok(v) => f.fonts.push(v),
                    Err(e) => return Step::Done(not_open(&path, &e)),
                }
            }
            Step::Open(Box::new(o), f)
        })
        .collect();
    // The packages, every one once, in one pass over all the files: the big ones spread over the threads.
    let mut taken: std::collections::HashSet<String> = Default::default();
    let mut want: Vec<(usize, String)> = Vec::new();
    for (i, s) in steps.iter().enumerate() {
        match s {
            Step::Open(o, _) => {
                want.extend(o.index.packages.iter().filter(|n| taken.insert(n.to_string())).map(|n| (i, n.clone())));
            }
            Step::Done(Ok(f)) => taken.extend(f.packages.iter().map(|p| p.name.trim_end_matches(".fng").to_string())),
            Step::Done(Err(_)) => {}
        }
    }
    let read: Vec<(usize, Result<Package, String>)> = want
        .par_iter()
        .with_max_len(1)
        .map(|(i, n)| {
            let Step::Open(o, _) = &steps[*i] else { unreachable!("only open files are in the list") };
            let p = text_of(o, "packages", n).and_then(|t| Pkg::parse(t).map_err(|r| format!("{n}: {r}")));
            (*i, p.map(|p| p.package))
        })
        .collect();
    for (i, p) in read {
        let Step::Open(_, f) = &mut steps[i] else { continue };
        match p {
            Ok(p) => f.packages.push(p),
            Err(e) => steps[i] = Step::Done(not_open(&ob_core::game_fs::path(root, &files[i]), &e)),
        }
    }
    steps
        .into_iter()
        .map(|s| match s {
            Step::Open(_, f) => Ok(f),
            Step::Done(r) => r,
        })
        .collect()
}

fn not_open(path: &Path, why: &str) -> Result<MenuFile, String> {
    log::warn!("{}: the open menu items are not used ({why}); the original file is read", path.display());
    original(path, false)
}

/// The textures `keep` takes of the menu file at `path` (`FrontB.lzc`), in the file's order: from the open items where
/// the base set holds them, else from the file.
pub fn textures_where(path: &Path, keep: &(dyn Fn(u32) -> bool + Sync)) -> Result<Vec<Texture>, String> {
    if let Some(o) = open(path)
        && (o.index.texture_packs == 0 || !ob_core::game_fs::items_of(&o.textures, "textures").is_empty())
    {
        if o.index.texture_packs == 0 {
            return Ok(Vec::new());
        }
        if let Some(t) = textures::open_textures(&o.textures, Some(keep)) {
            return Ok(t);
        }
    }
    let data = read_content(path)?;
    let mut out = Vec::new();
    walk(chunks(&data, 0), &mut |c| {
        if c.id == TEXTURE_PACK
            && let Ok(t) = parse_texture_pack_where(c, &|h| keep(h))
        {
            out.extend(t.into_iter().filter(|t| keep(t.hash)));
        }
    });
    Ok(out)
}

/// What [`texts`] lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Packages,
    Fonts,
}

/// The menu packages or the fonts of the menu files `files` as (name, text), each name once, to start a mod's file from.
/// `only`: the one name wanted.
pub fn texts(root: &Path, files: &[String], what: What, only: Option<&str>) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    let wanted = |n: &str, out: &[(String, String)]| {
        only.is_none_or(|o| o.eq_ignore_ascii_case(n)) && !out.iter().any(|(m, _)| m.eq_ignore_ascii_case(n))
    };
    for file in files {
        let path = ob_core::game_fs::path(root, file);
        if let Some(o) = open(&path) {
            let (folder, names) = match what {
                What::Packages => ("packages", &o.index.packages),
                What::Fonts => ("fonts", &o.index.fonts),
            };
            for n in names {
                if wanted(n, &out) {
                    out.push((n.clone(), text_of(&o, folder, n)?.to_string()));
                }
            }
            continue;
        }
        let data = read_content(&path)?;
        walk(chunks(&data, 0), &mut |c| {
            let part = match what {
                What::Fonts if c.id == FONT => FontDoc::from_bytes(c.body).map(|f| (f.name.clone(), f.write())),
                What::Packages => feng::package_bytes(&c)
                    .and_then(|b| Pkg::from_bytes(&b))
                    .and_then(|p| Some((package::stem(&p.package.name)?.to_string(), p.write()))),
                _ => None,
            };
            out.extend(part.filter(|(n, _)| wanted(n, &out)));
        });
    }
    Ok(out)
}

/// The body of the game's own font chunk for the text of a whole font (the form of a pack's `.bin` fonts).
pub fn font_chunk(text: &str) -> Result<Vec<u8>, String> {
    FontDoc::parse(text).map_err(|r| r.to_string())?.encode()
}

/// The file of a mod that names only the object `id` of the package `text`, with all its fields as they are: what is
/// not to change is taken out of it. None when the package has no such object.
pub fn one_object(text: &str, id: u32) -> Result<Option<String>, String> {
    Ok(Pkg::parse(text).map_err(|r| r.to_string())?.write_one(id))
}

/// Whether the text of a mod's font or package file (`path` in its folder) can be read at all.
pub fn readable(path: &str, text: &str) -> Result<(), String> {
    tree::parse(text).map(|_| ()).map_err(|r| format!("{path}: {r}"))
}

/// The font of the font chunk's body `b` (the binary font files of mod packs).
pub fn font_of_chunk(b: &[u8]) -> Result<Font, String> {
    fe_font::parse(b).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;
