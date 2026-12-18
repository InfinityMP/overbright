//! The EAGL objects and the part animations' rest matrices: kinds `anim-banks` (track files and scenes), `anim-parts`
//! (a plug-in of the car units' meshes kind) and `anim-globalb` (a plug-in of the cars kind); animation.md §3.1–3.4.
//!
//! An object's item is the chunk's body after its alignment fill, byte for byte, so the game's decoder reads the same
//! bytes. A file is taken whole or not at all: one odd chunk keeps all of its objects in the original's form.

use super::{BANK, SKELETON};
use crate::digest::Alg;
use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::region_items::{self as ri, Raw, chunks_of, hex32};
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use crate::roads_text::{self as rt, BytesModel, Tab, line};
use crate::text::{self, Supported, toml_string};
use crate::{Refusal, Rule};
use glam::Mat4;
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::zam::PIVOTS;
use ob_formats::formats::{eagl, zam};
use std::collections::{BTreeMap, HashMap};

/// What the layer names the pivots' item.
pub(crate) const PIVOTS_REST: &str = "PIVOTS.TOML";
const INDEX: &str = "banks.toml";
const PIVOTS_ITEM: &str = "pivots.toml";
const PIVOT_COUNT: usize = 21;
const PIVOTS_LEN: usize = 0x10 + PIVOT_COUNT * 0x40;

/// The pivots' names, in order (`zam::NAMES` pairs them with the animations).
pub const PIVOT_LABELS: [&str; PIVOT_COUNT] = [
    "HOOD_REG",
    "HOOD_FRONT",
    "LEFT_HOOD_SPLIT",
    "RIGHT_HOOD_SPLIT",
    "FRONT_HOOD_SPLIT",
    "BACK_HOOD_SPLIT",
    "LEFT_DOOR_REG",
    "LEFT_DOOR_SCISSOR",
    "LEFT_DOOR_SUICIDE",
    "RIGHT_DOOR_REG",
    "RIGHT_DOOR_SCISSOR",
    "RIGHT_DOOR_SUICIDE",
    "TRUNK_REG",
    "LEFT_DOOR_WIDE1",
    "LEFT_DOOR_WIDE2",
    "LEFT_DOOR_WIDE3",
    "LEFT_DOOR_WIDE4",
    "RIGHT_DOOR_WIDE1",
    "RIGHT_DOOR_WIDE2",
    "RIGHT_DOOR_WIDE3",
    "RIGHT_DOOR_WIDE4",
];

/// The car of a part-animation file (`240SX` for `CARS/240SX/PARTS_ANIMATIONS.BIN`).
fn car_of(path: &str) -> Option<&str> {
    let (dir, file) = path.rsplit_once('/')?;
    let (cars, car) = dir.split_once('/')?;
    (cars.eq_ignore_ascii_case("CARS") && file.eq_ignore_ascii_case("PARTS_ANIMATIONS.BIN")).then_some(car)
}

/// What the items of a game file's objects begin with (`world/L4RA/anim/L4RA.BUN.`).
pub(crate) fn prefix_of(path: &str) -> Option<String> {
    let (dir, file) = path.rsplit_once('/')?;
    let upper = file.to_ascii_uppercase();
    if dir.eq_ignore_ascii_case("TRACKS") {
        let unit = crate::import::unit_of(path);
        let region = unit.strip_prefix("world-").filter(|_| upper.ends_with(".BUN") && !upper.starts_with("STREAM"))?;
        Some(format!("world/{region}/anim/{file}."))
    } else if let Some(name) = super::scene::bundle_scene(path) {
        Some(format!("scenes/{name}/anim/bundle."))
    } else if let Some(car) = car_of(path) {
        Some(format!("cars/{car}/anim/{file}."))
    } else {
        path.eq_ignore_ascii_case("GLOBAL/GLOBALB.BUN").then(|| format!("global/anim/{file}."))
    }
}

// ---- the index --------------------------------------------------------------------------------------------------

/// One object's entry in the index: what the decoders make of it. None for an object that is not what its chunk says.
fn object_text(id: u32, file: &str, elf: &[u8], parts: bool) -> Option<String> {
    let mut o = String::new();
    let digest = Alg::Xxh3_128.of(elf);
    let head = |kind: &str| {
        format!("\n[[object]]\nkind = \"{kind}\"\nencoding = \"eagl\"\nfile = {}\ndigest = \"{digest}\"\n", toml_string(file))
    };
    if id == SKELETON {
        let (name, s) = (eagl::skeleton_name(elf).ok()?, eagl::parse_skeleton(elf).ok()?);
        o.push_str(&head("skeleton"));
        line(&mut o, format_args!("name = {}\nbones = {}", toml_string(&name), s.bones.len()));
        return super::keys::valid_name(&name).then_some(o);
    }
    let names = eagl::bank_names(elf).ok()?;
    if eagl::skeleton_name(elf).is_ok() || names.iter().any(|n| !super::keys::valid_name(n)) {
        return None;
    }
    o.push_str(&head("bank"));
    let channel = |o: &mut String, name: &str| o.push_str(&format!("\n[[object.channel]]\nname = {}\n", toml_string(name)));
    if parts {
        for (name, k) in zam::parse_bank(elf).ok()? {
            channel(&mut o, &name);
            // A channel without keys (a part that does not move) has no width.
            if k.width > 0 {
                line(&mut o, format_args!("width = {}", k.width));
            }
            if k.frames > 0 {
                line(&mut o, format_args!("frames = {}", k.frames));
            }
        }
        return Some(o);
    }
    match eagl::parse_bank(elf) {
        Ok(channels) => {
            for (name, c) in channels {
                channel(&mut o, &name);
                line(&mut o, format_args!("kinds = {:?}\nslots = {:?}", c.kinds, c.slots));
                if (1..=65535).contains(&c.frame_count) {
                    line(&mut o, format_args!("frames = {}", c.frame_count));
                }
            }
        }
        Err(_) => {
            o.push_str("decodes = false\n");
            names.iter().for_each(|n| channel(&mut o, n));
        }
    }
    Some(o)
}

/// The names an index gives, by object: (the object's file, its channels' or the skeleton's names).
pub fn index_names(src: &str) -> Result<Vec<(String, Vec<String>)>, Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[Supported { kind: "anim-banks", major: 1, minor: 0 }])?;
    let mut out = Vec::new();
    for o in Tab::new(&doc, "index").tables("object", 4096)? {
        let name = |t: &toml::Table, k: &str| t.get(k).and_then(|v| v.as_str()).map(str::to_string);
        let names = match name(o, "name") {
            Some(n) => vec![n],
            None => Tab::new(o, "object").tables("channel", 4096)?.iter().filter_map(|c| name(c, "name")).collect(),
        };
        out.push((name(o, "file").ok_or_else(|| ri::missing("object", "file"))?, names));
    }
    Ok(out)
}

fn names_of(elf: &[u8]) -> Result<Vec<String>, String> {
    eagl::skeleton_name(elf).map(|n| vec![n]).or_else(|_| eagl::bank_names(elf))
}

// ---- the pivots -------------------------------------------------------------------------------------------------

/// The rest matrices of one car's part animations.
#[derive(Clone, Debug, PartialEq)]
pub struct Pivots {
    car_hash: u32,
    /// +0x00, +0x08, +0x0C of the head.
    head: [u32; 3],
    matrices: [[f32; 16]; PIVOT_COUNT],
}

const PIVOT_HEAD: [u32; 3] = [0xC, 0, 0];
const W: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// A row-vector 4×4 matrix as the files write it: rows of axes, the translation, the w column.
pub(crate) fn split_matrix(m: &[f32; 16]) -> ([f32; 9], [f32; 3], [f32; 4]) {
    ([m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]], [m[12], m[13], m[14]], [m[3], m[7], m[11], m[15]])
}

pub(crate) fn join_matrix(a: &[f32; 9], t: &[f32; 3], w: &[f32; 4]) -> [f32; 16] {
    [a[0], a[1], a[2], w[0], a[3], a[4], a[5], w[1], a[6], a[7], a[8], w[2], t[0], t[1], t[2], w[3]]
}

pub(crate) fn same_bits(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

impl Pivots {
    fn read(b: &[u8]) -> Option<Pivots> {
        (b.len() == PIVOTS_LEN).then(|| Pivots {
            car_hash: rt::u32_at(b, 4),
            head: [rt::u32_at(b, 0), rt::u32_at(b, 8), rt::u32_at(b, 12)],
            matrices: std::array::from_fn(|i| ri::floats_at(b, 0x10 + 0x40 * i)),
        })
    }

    fn encode(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(PIVOTS_LEN);
        [self.head[0], self.car_hash, self.head[1], self.head[2]].iter().for_each(|&x| rt::put_u32(&mut o, x));
        self.matrices.iter().for_each(|m| ri::put_floats(&mut o, m));
        o
    }

    pub(crate) fn engine(&self) -> Vec<Mat4> {
        self.matrices.iter().map(Mat4::from_cols_array).collect()
    }

    fn write(&self) -> String {
        let mut o = format!("schema = \"ob.part-pivots/1.0\"\ncar_hash = {}\n", hex32(self.car_hash));
        for (k, (v, d)) in ["u_0x00", "u_0x08", "u_0x0c"].iter().zip(self.head.iter().zip(PIVOT_HEAD)) {
            if *v != d {
                line(&mut o, format_args!("{k} = 0x{v:08X}"));
            }
        }
        for (m, label) in self.matrices.iter().zip(PIVOT_LABELS) {
            let (axes, translation, w) = split_matrix(m);
            line(&mut o, format_args!("\n[[pivot]]\nlabel = \"{label}\"\naxes = {}", rt::vec(&axes)));
            line(&mut o, format_args!("translation = {}", rt::vec(&translation)));
            if !same_bits(&w, &W) {
                line(&mut o, format_args!("u_w = {}", rt::vec(&w)));
            }
        }
        o
    }
}

/// Reads a whole pivots file (`ob.part-pivots/1.0`).
pub fn parse_pivots(doc: &toml::Table) -> Result<Pivots, Refusal> {
    text::check_schema(doc, &[Supported { kind: "part-pivots", major: 1, minor: 0 }])?;
    let mut t = Tab::new(doc, "pivots file");
    t.str("schema")?;
    let car_hash = ri::hash_field(&mut t, "pivots file", "car_hash")?;
    let mut head = PIVOT_HEAD;
    for (k, h) in ["u_0x00", "u_0x08", "u_0x0c"].into_iter().zip(&mut head) {
        *h = ri::u32_field(&mut t, k, Some(*h))?;
    }
    let rows = t.tables("pivot", 4096)?;
    if rows.len() != PIVOT_COUNT {
        return Err(Refusal::new(Rule::Ani10, format!("{} pivots", rows.len())).in_field("pivot"));
    }
    let mut matrices = [[0.0; 16]; PIVOT_COUNT];
    for (m, p) in matrices.iter_mut().zip(rows) {
        let mut p = Tab::new(p, "pivot");
        p.str("label")?;
        *m = join_matrix(&p.floats("axes", None)?, &p.floats("translation", None)?, &p.floats("u_w", Some(W))?);
        p.finish()?;
    }
    t.finish()?;
    Ok(Pivots { car_hash, head, matrices })
}

pub const PIVOT_LISTS: &[super::merge::List] = &[super::merge::List::of("pivot")];

/// The pivots file of the part-animation file at `path`: the open item, else the original's in the same form.
pub fn pivots_text(path: &std::path::Path) -> Option<String> {
    if let Some((_, m)) = ob_core::game_fs::items_of(path, super::FOLDER).iter().find(|i| i.0 == PIVOTS_REST) {
        return std::str::from_utf8(m).ok().map(str::to_string);
    }
    let file = ob_core::game_fs::read_file(path).ok()?;
    let c = chunks_of(&file, &[PIVOTS]).pop()?;
    Pivots::read(c.aligned()?).map(|p| p.write())
}

/// The rest matrices of a checked pivots file.
pub fn pivot_matrices(doc: &toml::Table) -> Result<Vec<Mat4>, Refusal> {
    parse_pivots(doc).map(|p| p.engine())
}

// ---- the kinds --------------------------------------------------------------------------------------------------

/// What one file's chunks become: the items, and each chunk's place with the item that holds it.
struct Plan {
    items: Vec<(String, Vec<u8>)>,
    at: Vec<(u32, u64, String)>,
}

fn plan(path: &str, file: &[u8], ids: &[u32]) -> Option<Plan> {
    let prefix = prefix_of(path)?;
    let chunks = chunks_of(file, ids);
    if chunks.is_empty() {
        return None;
    }
    let source = path.rsplit('/').next().unwrap_or(path);
    let stem = prefix.rsplit('/').next().unwrap_or_default();
    let mut index = format!("schema = \"ob.anim-banks/1.0\"\nsource = {}\n", toml_string(source));
    let mut p = Plan { items: Vec::new(), at: Vec::new() };
    let mut n = 0;
    for c in &chunks {
        let (item, bytes) = if c.id == PIVOTS {
            (PIVOTS_ITEM.to_string(), pivots_item(c, car_of(path)?)?)
        } else {
            let elf = c.aligned()?;
            index.push_str(&object_text(c.id, &format!("{stem}{n}.eagl"), elf, ids.contains(&PIVOTS))?);
            n += 1;
            (format!("{}.eagl", n - 1), elf.to_vec())
        };
        let item = format!("{prefix}{item}");
        if p.items.iter().any(|i| i.0 == item) {
            return None;
        }
        p.at.push((c.id, c.at, item.clone()));
        p.items.push((item, bytes));
    }
    if n == 0 {
        return None;
    }
    p.items.push((format!("{prefix}{INDEX}"), index.into_bytes()));
    Some(p)
}

fn pivots_item(c: &Raw, car: &str) -> Option<Vec<u8>> {
    let b = c.aligned()?;
    let p = Pivots::read(b)?;
    let text = p.write();
    let back = text::parse_toml(&text).and_then(|d| parse_pivots(&d)).ok()?;
    (p.car_hash == bin_hash(&car.to_ascii_uppercase()) && back.encode() == b).then(|| text.into_bytes())
}

pub struct BankKind {
    name: &'static str,
    scope: Scope,
    ids: &'static [u32],
}

const OBJECTS: &[u32] = &[BANK, SKELETON];
const PARTS: &[u32] = &[BANK, PIVOTS];

pub static ANIM_BANKS: BankKind = BankKind {
    name: "anim-banks",
    scope: Scope::new(&["world-*", "scenes"]).files(&["TRACKS/*.BUN", "NIS/*"]).chunks(Chunks::Ids(OBJECTS)),
    ids: OBJECTS,
};

pub static ANIM_PARTS: BankKind = BankKind {
    name: "anim-parts",
    scope: Scope::new(&["cars-*"])
        .units_except(&["cars-common"])
        .files(&["CARS/*/PARTS_ANIMATIONS.BIN"])
        .chunks(Chunks::Ids(PARTS))
        .within("meshes"),
    ids: PARTS,
};

pub static ANIM_GLOBALB: BankKind = BankKind {
    name: "anim-globalb",
    scope: Scope::new(&["global"]).files(&["GLOBAL/GLOBALB.BUN"]).chunks(Chunks::Ids(OBJECTS)).within("cars"),
    ids: OBJECTS,
};

struct Sess {
    ids: &'static [u32],
    plans: HashMap<String, Option<Plan>>,
}

impl Session for Sess {
    fn wants(&self, file: &InputFile) -> bool {
        prefix_of(file.path).is_some()
    }

    fn claim(&mut self, file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        if c.path.contains('/') {
            return None;
        }
        if !self.plans.contains_key(file.path) {
            self.plans.insert(file.path.to_string(), plan(file.path, &file.bytes, self.ids));
        }
        let p = self.plans.get_mut(file.path)?.as_mut()?;
        let item = p.at.iter().find(|a| (a.0, a.1) == (c.id, c.offset))?.2.clone();
        // Every item of the file comes with its first chunk.
        let items = p.items.drain(..).map(|(path, bytes)| Item { path, bytes, stored: true }).collect();
        Some(Taken { claim: Claim::Decode { count: 1, items: vec![item], proof: Proof::Bytes, patches: vec![] }, items })
    }
}

/// The items of these kinds in a unit: (path, is an object).
fn objects(items: &dyn ItemSet) -> Vec<String> {
    items.paths().into_iter().filter(|p| p.contains("/anim/")).collect()
}

impl Kind for BankKind {
    fn name(&self) -> &'static str {
        self.name
    }

    fn estimate(&self, _unit: &str, file: &crate::graduate::estimate::EstFile) -> crate::graduate::estimate::Growth {
        crate::graduate::estimate::measured(file, &[], crate::graduate::estimate::PLAIN)
    }

    fn since_epoch(&self) -> u32 {
        10
    }

    fn version(&self) -> u32 {
        1
    }

    fn scope(&self) -> Scope {
        self.scope
    }

    fn session<'a>(&'a self, _input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(Sess { ids: self.ids, plans: HashMap::new() }))
    }

    fn encode(&self, _unit: &str, items: &dyn ItemSet, _original: &str, node: &Node, out: &mut Vec<u8>) -> Result<(), String> {
        let id = rt::last_id(&node.path).ok_or("a node without a chunk id")?;
        let path = node.items.first().ok_or("a decoded node without items")?;
        let b = items.get(path).ok_or_else(|| format!("no item {path}"))?;
        if id != PIVOTS {
            ri::put_aligned(id, node.offset, &b, out);
            return Ok(());
        }
        let p = utf8(path, &b).and_then(|s| {
            text::parse_toml(s).and_then(|d| parse_pivots(&d)).map_err(|r| format!("{path}: {r}"))
        })?;
        ri::put_aligned(id, node.offset, &p.encode(), out);
        Ok(())
    }

    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in input.files.iter().filter(|f| self.scope.matches_file(f.path)) {
            for (path, bytes) in plan(f.path, &f.bytes, self.ids).map(|p| p.items).unwrap_or_default() {
                if path.ends_with(".eagl") {
                    m.insert(path, bytes);
                } else if path.ends_with(PIVOTS_ITEM) {
                    // The engine's own reader of the original's chunk.
                    let c = chunks_of(&f.bytes, &[PIVOTS]).pop().ok_or("no pivots chunk")?;
                    let p = zam::parse_pivots(c.chunk().aligned(16)).map_err(|e| format!("{e:#}"))?;
                    m.insert(path, format!("{p:?}").into_bytes());
                }
            }
        }
        Ok(Box::new(BytesModel(m)))
    }

    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for path in objects(items) {
            let b = items.get(&path).ok_or("item vanished")?;
            if path.ends_with(".eagl") {
                m.insert(path, b.to_vec());
            } else if path.ends_with(PIVOTS_ITEM) {
                let doc = text::parse_toml(utf8(&path, &b)?).map_err(|r| r.to_string())?;
                let p = parse_pivots(&doc).map_err(|r| format!("{path}: {r}"))?;
                m.insert(path, format!("{:?}", p.engine()).into_bytes());
            } else if path.ends_with(INDEX) {
                let dir = path.rsplit_once('/').map_or("", |p| p.0);
                for (file, names) in index_names(utf8(&path, &b)?).map_err(|r| format!("{path}: {r}"))? {
                    let o = items.get(&format!("{dir}/{file}")).ok_or_else(|| format!("{path}: no {file}"))?;
                    if names_of(&o)? != names {
                        return Err(format!("{path}: {} the index of {file} differs from it", Rule::Ani2.id()));
                    }
                }
            }
        }
        Ok(Box::new(BytesModel(m)))
    }
}

pub(crate) fn utf8<'a>(path: &str, b: &'a [u8]) -> Result<&'a str, String> {
    std::str::from_utf8(b).map_err(|_| format!("{path}: not UTF-8 text"))
}
