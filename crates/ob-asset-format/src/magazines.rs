//! The magazine setups of `FRONTEND/MAGAZINES_FRONTEND.BIN` (chunk `0x30230`: the cover photo shoot's cameras,
//! environment maps and setups) and `FRONTEND/MAGAZINES_SHOWCASE.BIN` (chunk `0x30231`: the showcase's cameras, lights
//! and setups) as open files (docs/modding/asset-format/career.md §3.4): kind `magazines`, unit `frontend`.
//!
//! One text item a file: `frontend/magazines/magazines.toml` and `frontend/magazines/showcase.toml` (schema
//! `ob.magazines/1.0`). Every named field of every slot is written; the counts of the chunk's header are the list
//! lengths; the unused slots are implied (zero, and in the showcase file's cameras the default camera). A file the
//! writer does not reproduce byte for byte (a byte no field covers, an unused slot that is not the implied one, a text
//! that is not clean) is not decoded: it stays kept bytes.
//!
//! The fields the Data grid edits are the record kinds of [`catalog`] (`magazine-camera`, `magazine-setup`,
//! `magazine-envmap`, `showcase-camera`, `showcase-light`, `showcase-setup`): a numbered slot each, as the original's
//! record, with the packs' overlays applied where the game reads the chunk (`ob_assets::magazines`).

use crate::digest::{Alg, Digest};
use crate::float::{self, Allow};
use crate::graduate::multi::{Chunks, Scope, Session, Taken};
use crate::graduate::{InputFile, Item, ItemSet, Kind, Model, UnitInput};
use crate::records::{Field, Ty};
use crate::residual::{ChunkInfo, Claim, Node, Proof};
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::magazine_data::ENVMAP_FACES;
use ob_formats::formats::magazines as engine;
use ob_formats::formats::texture_data::Texture;
use std::collections::BTreeMap;
use std::path::Path;

pub const SCHEMA: &str = "ob.magazines/1.0";
pub const FRONT_CHUNK: u32 = engine::CHUNK;
pub const SHOW_CHUNK: u32 = engine::SHOWCASE_CHUNK;
pub const FRONT_ITEM: &str = "frontend/magazines/magazines.toml";
pub const SHOW_ITEM: &str = "frontend/magazines/showcase.toml";

const FRONT_LEN: usize = 0x1E0C;
const SHOW_LEN: usize = 0x138C;
const CAMERA: usize = 0x38;
const ENVMAP: usize = 0x18;
const SETUP: usize = 0x68;
const S_CAMERA: usize = 0x2C;
const S_LIGHT: usize = 0xC;
const S_SETUP: usize = 0x38;
/// The slot counts and where each list starts.
const CAMERAS_AT: usize = 0x0C;
const ENVMAPS_AT: usize = 0xE0C;
const SETUPS_AT: usize = 0x110C;
const S_LIGHTS_AT: usize = 0xB0C;
const S_SETUPS_AT: usize = 0xC8C;
/// The showcase file's unused camera slot: hash 0, a zero word, nine floats.
const DEFAULT_CAMERA: [f32; 9] = [0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 45.0, 0.0, 0.0];

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(b, at))
}

fn put(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn putf(b: &mut [u8], at: usize, v: f32) {
    put(b, at, v.to_bits());
}

fn hash(h: u32) -> String {
    format!("\"0x{h:08X}\"")
}

fn flt(b: &[u8], at: usize) -> String {
    float::write_f32(f32_at(b, at))
}

fn floats(b: &[u8], at: usize, n: usize) -> String {
    format!("[{}]", (0..n).map(|i| flt(b, at + i * 4)).collect::<Vec<_>>().join(", "))
}

/// A list of `n` hashes at `at` with its trailing zero slots dropped.
fn list(b: &[u8], at: usize, n: usize) -> String {
    let mut v: Vec<u32> = (0..n).map(|i| u32_at(b, at + i * 4)).collect();
    while v.last() == Some(&0) {
        v.pop();
    }
    format!("[{}]", v.iter().map(|&h| hash(h)).collect::<Vec<_>>().join(", "))
}

fn counts(b: &[u8], at: usize, n: usize) -> String {
    format!("[{}]", (0..n).map(|i| u32_at(b, at + i * 4).to_string()).collect::<Vec<_>>().join(", "))
}

// ---- reading the text -------------------------------------------------------------------------------------------

struct Tab<'a> {
    t: &'a toml::Table,
    what: String,
}

impl<'a> Tab<'a> {
    fn new(t: &'a toml::Table, what: impl Into<String>, keys: &[&str]) -> Result<Tab<'a>, String> {
        let what = what.into();
        if let Some(k) = t.keys().find(|k| !keys.contains(&k.as_str())) {
            return Err(format!("CRR.13 {what}: no field {k}"));
        }
        Ok(Tab { t, what })
    }

    fn err(&self, k: &str, msg: &str) -> String {
        format!("CRR.13 {} {k}: {msg}", self.what)
    }

    fn hash(&self, k: &str) -> Result<u32, String> {
        match self.t.get(k) {
            None => Ok(0),
            Some(toml::Value::Integer(i)) => u32::try_from(*i).map_err(|_| self.err(k, "a 32-bit number is needed")),
            Some(toml::Value::String(s)) => s
                .strip_prefix("0x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| Some(ob_formats::formats::hash::bin_hash(s)))
                .ok_or_else(|| self.err(k, "a name or 0xHASH is needed")),
            Some(_) => Err(self.err(k, "a name or 0xHASH is needed")),
        }
    }

    fn int(&self, k: &str, max: u32) -> Result<u32, String> {
        match self.t.get(k) {
            None => Ok(0),
            Some(toml::Value::Integer(i)) if (0..=i64::from(max)).contains(i) => Ok(*i as u32),
            Some(_) => Err(self.err(k, &format!("an integer from 0 to {max} is needed"))),
        }
    }

    fn float(&self, k: &str) -> Result<f32, String> {
        match self.t.get(k) {
            None => Ok(0.0),
            Some(v) => float::read_f32(v, Allow { nan: true, infinite: true }).map_err(|r| self.err(k, &r.message)),
        }
    }

    fn floats<const N: usize>(&self, k: &str) -> Result<[f32; N], String> {
        let Some(v) = self.t.get(k) else { return Ok([0.0; N]) };
        let a = v.as_array().filter(|a| a.len() == N).ok_or_else(|| self.err(k, &format!("{N} numbers are needed")))?;
        let mut out = [0.0; N];
        for (o, x) in out.iter_mut().zip(a) {
            *o = float::read_f32(x, Allow { nan: true, infinite: true }).map_err(|r| self.err(k, &r.message))?;
        }
        Ok(out)
    }

    fn counts<const N: usize>(&self, k: &str) -> Result<[u32; N], String> {
        let Some(v) = self.t.get(k) else { return Ok([0; N]) };
        let a =
            v.as_array().filter(|a| a.len() == N).ok_or_else(|| self.err(k, &format!("{N} integers are needed")))?;
        let mut out = [0; N];
        for (o, x) in out.iter_mut().zip(a) {
            *o = match x {
                toml::Value::Integer(i) => u32::try_from(*i).map_err(|_| self.err(k, "a 32-bit number is needed"))?,
                _ => return Err(self.err(k, "integers are needed")),
            };
        }
        Ok(out)
    }

    /// A list of at most `n` hashes, the missing slots zero.
    fn list(&self, k: &str, n: usize) -> Result<Vec<u32>, String> {
        let Some(v) = self.t.get(k) else { return Ok(vec![0; n]) };
        let a = v.as_array().ok_or_else(|| self.err(k, "a list is needed"))?;
        if a.len() > n {
            return Err(format!("CRR.10 {} {k}: at most {n} entries", self.what));
        }
        let mut out = vec![0; n];
        for (o, x) in out.iter_mut().zip(a) {
            let one = toml::Table::from_iter([("v".to_string(), x.clone())]);
            *o = Tab { t: &one, what: self.what.clone() }.hash("v")?;
        }
        Ok(out)
    }

    fn table(&self, k: &str) -> Result<Option<&'a toml::Table>, String> {
        match self.t.get(k) {
            None => Ok(None),
            Some(toml::Value::Table(t)) => Ok(Some(t)),
            Some(_) => Err(self.err(k, "a table is needed")),
        }
    }

    fn slots(&self, k: &str, max: usize) -> Result<Vec<&'a toml::Table>, String> {
        let Some(v) = self.t.get(k) else { return Ok(Vec::new()) };
        let a = v.as_array().ok_or_else(|| self.err(k, "a list of tables is needed"))?;
        if a.len() > max {
            return Err(format!("CRR.10 {} {k}: at most {max} entries", self.what));
        }
        a.iter().map(|x| x.as_table().ok_or_else(|| self.err(k, "tables are needed"))).collect()
    }
}

fn parse_text(text: &str) -> Result<toml::Table, String> {
    let doc: toml::Table = text.parse().map_err(|e: toml::de::Error| format!("CRR.13 magazines: {e}"))?;
    match doc.get("schema").and_then(toml::Value::as_str) {
        Some(s) if s.starts_with("ob.magazines/1.") => Ok(doc),
        _ => Err("CRR.13 magazines: schema must be ob.magazines/1.x".into()),
    }
}

// ---- MAGAZINES_FRONTEND.BIN -------------------------------------------------------------------------------------

/// The slots of `MAGAZINES_FRONTEND.BIN`'s chunk, as stored.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Front {
    pub cameras: Vec<[u8; CAMERA]>,
    pub envmaps: Vec<[u8; ENVMAP]>,
    pub setups: Vec<[u8; SETUP]>,
}

fn slots<const N: usize>(body: &[u8], at: usize, n: usize, total: usize) -> Option<Vec<[u8; N]>> {
    let all: Vec<[u8; N]> = (0..total).map(|i| body[at + i * N..at + (i + 1) * N].try_into().unwrap()).collect();
    all[n..].iter().all(|s| s.iter().all(|&b| b == 0)).then(|| all[..n].to_vec())
}

impl Front {
    /// The chunk's body (without its header) as a document; None when the writer would not give the body back.
    pub fn parse(body: &[u8]) -> Option<Front> {
        if body.len() != FRONT_LEN {
            return None;
        }
        let (c, e, s) = (u32_at(body, 0) as usize, u32_at(body, 4) as usize, u32_at(body, 8) as usize);
        if c > 64 || e > 32 || s > 32 {
            return None;
        }
        let f = Front {
            cameras: slots(body, CAMERAS_AT, c, 64)?,
            envmaps: slots(body, ENVMAPS_AT, e, 32)?,
            setups: slots(body, SETUPS_AT, s, 32)?,
        };
        let ok = f.cameras.iter().all(|c| c[5..8] == [0; 3])
            && f.setups.iter().all(|s| s[4..8] == [0; 4])
            && f.envmaps.iter().all(|e| envmap_name(e).is_some());
        (ok && f.encode() == body).then_some(f)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut b = vec![0u8; FRONT_LEN];
        put(&mut b, 0, self.cameras.len() as u32);
        put(&mut b, 4, self.envmaps.len() as u32);
        put(&mut b, 8, self.setups.len() as u32);
        for (i, c) in self.cameras.iter().enumerate() {
            b[CAMERAS_AT + i * CAMERA..][..CAMERA].copy_from_slice(c);
        }
        for (i, c) in self.envmaps.iter().enumerate() {
            b[ENVMAPS_AT + i * ENVMAP..][..ENVMAP].copy_from_slice(c);
        }
        for (i, c) in self.setups.iter().enumerate() {
            b[SETUPS_AT + i * SETUP..][..SETUP].copy_from_slice(c);
        }
        b
    }

    pub fn text(&self) -> String {
        let mut t = format!("schema = \"{SCHEMA}\"\n");
        for c in &self.cameras {
            t += &format!(
                "\n[[camera]]\nname = {}\nflags = {}\ncar = {}\nlens = {}\ntarget = {}\neye = {}\nextra = {}\nroll_deg = {}\n",
                hash(u32_at(c, 0)),
                c[4],
                floats(c, 8, 2),
                flt(c, 0x10),
                floats(c, 0x14, 3),
                floats(c, 0x20, 3),
                floats(c, 0x2C, 2),
                flt(c, 0x34)
            );
        }
        for e in &self.envmaps {
            t += &format!(
                "\n[[envmap]]\nname = {}\nlight = {}\nfile = \"{}\"\n",
                hash(u32_at(e, 0)),
                hash(u32_at(e, 4)),
                envmap_name(e).unwrap_or_default()
            );
        }
        for s in &self.setups {
            t += &format!(
                "\n[[setup]]\nname = {}\ncounts = {}\nbackgrounds = {}\nmastheads = {}\nmodels = {}\nextra_layers = {}\ncameras = {}\nenvmaps = {}\n",
                hash(u32_at(s, 0)),
                counts(s, 8, 6),
                list(s, 0x20, 3),
                list(s, 0x2C, 2),
                list(s, 0x34, 5),
                list(s, 0x48, 3),
                list(s, 0x54, 3),
                list(s, 0x60, 2)
            );
        }
        t
    }

    pub fn from_text(text: &str) -> Result<Front, String> {
        let doc = parse_text(text)?;
        let top = Tab::new(&doc, "magazines", &["schema", "camera", "envmap", "setup"])?;
        let mut f = Front::default();
        for (i, t) in top.slots("camera", 64)?.into_iter().enumerate() {
            let what = format!("camera {i}");
            let t = Tab::new(t, &what, &["name", "flags", "car", "lens", "target", "eye", "extra", "roll_deg"])?;
            let mut c = [0u8; CAMERA];
            put(&mut c, 0, t.hash("name")?);
            c[4] = t.int("flags", 255)? as u8;
            for (k, v) in t.floats::<2>("car")?.into_iter().enumerate() {
                putf(&mut c, 8 + k * 4, v);
            }
            putf(&mut c, 0x10, t.float("lens")?);
            for (k, v) in t.floats::<3>("target")?.into_iter().enumerate() {
                putf(&mut c, 0x14 + k * 4, v);
            }
            for (k, v) in t.floats::<3>("eye")?.into_iter().enumerate() {
                putf(&mut c, 0x20 + k * 4, v);
            }
            for (k, v) in t.floats::<2>("extra")?.into_iter().enumerate() {
                putf(&mut c, 0x2C + k * 4, v);
            }
            putf(&mut c, 0x34, t.float("roll_deg")?);
            f.cameras.push(c);
        }
        for (i, t) in top.slots("envmap", 32)?.into_iter().enumerate() {
            let what = format!("envmap {i}");
            let t = Tab::new(t, &what, &["name", "light", "file"])?;
            let mut e = [0u8; ENVMAP];
            put(&mut e, 0, t.hash("name")?);
            put(&mut e, 4, t.hash("light")?);
            let file = t.t.get("file").and_then(toml::Value::as_str).unwrap_or("");
            if file.len() > 15 || !file.bytes().all(|b| (0x20..0x7F).contains(&b)) {
                return Err(t.err("file", "at most 15 printable ASCII characters"));
            }
            e[8..8 + file.len()].copy_from_slice(file.as_bytes());
            f.envmaps.push(e);
        }
        for (i, t) in top.slots("setup", 32)?.into_iter().enumerate() {
            let what = format!("setup {i}");
            let t = Tab::new(
                t,
                &what,
                &["name", "counts", "backgrounds", "mastheads", "models", "extra_layers", "cameras", "envmaps"],
            )?;
            let mut s = [0u8; SETUP];
            put(&mut s, 0, t.hash("name")?);
            for (k, v) in t.counts::<6>("counts")?.into_iter().enumerate() {
                put(&mut s, 8 + k * 4, v);
            }
            for (key, at, n) in [
                ("backgrounds", 0x20, 3),
                ("mastheads", 0x2C, 2),
                ("models", 0x34, 5),
                ("extra_layers", 0x48, 3),
                ("cameras", 0x54, 3),
                ("envmaps", 0x60, 2),
            ] {
                for (k, v) in t.list(key, n)?.into_iter().enumerate() {
                    put(&mut s, at + k * 4, v);
                }
            }
            f.setups.push(s);
        }
        Ok(f)
    }
}

/// The file name of an environment map slot: printable ASCII up to the first NUL, zeros after it.
fn envmap_name(e: &[u8; ENVMAP]) -> Option<String> {
    let name = &e[8..];
    let n = name.iter().position(|&b| b == 0)?;
    (name[..n].iter().all(|b| (0x20..0x7F).contains(b)) && name[n..].iter().all(|&b| b == 0))
        .then(|| String::from_utf8_lossy(&name[..n]).into_owned())
}

// ---- MAGAZINES_SHOWCASE.BIN -------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Show {
    pub cameras: Vec<[u8; S_CAMERA]>,
    pub lights: Vec<[u8; S_LIGHT]>,
    pub setups: Vec<[u8; S_SETUP]>,
}

fn default_camera() -> [u8; S_CAMERA] {
    let mut c = [0u8; S_CAMERA];
    for (k, v) in DEFAULT_CAMERA.into_iter().enumerate() {
        putf(&mut c, 8 + k * 4, v);
    }
    c
}

impl Show {
    pub fn parse(body: &[u8]) -> Option<Show> {
        if body.len() != SHOW_LEN {
            return None;
        }
        let (c, l, s) = (u32_at(body, 0) as usize, u32_at(body, 4) as usize, u32_at(body, 8) as usize);
        if c > 64 || l > 32 || s > 32 {
            return None;
        }
        let all: Vec<[u8; S_CAMERA]> =
            (0..64).map(|i| body[CAMERAS_AT + i * S_CAMERA..][..S_CAMERA].try_into().unwrap()).collect();
        if !all[c..].iter().all(|x| *x == default_camera()) {
            return None;
        }
        let f = Show {
            cameras: all[..c].to_vec(),
            lights: slots(body, S_LIGHTS_AT, l, 32)?,
            setups: slots(body, S_SETUPS_AT, s, 32)?,
        };
        let ok = f.cameras.iter().all(|c| c[4..8] == [0; 4]) && f.setups.iter().all(|s| s[4..8] == [0; 4]);
        (ok && f.encode() == body).then_some(f)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut b = vec![0u8; SHOW_LEN];
        put(&mut b, 0, self.cameras.len() as u32);
        put(&mut b, 4, self.lights.len() as u32);
        put(&mut b, 8, self.setups.len() as u32);
        for i in 0..64 {
            let c = self.cameras.get(i).copied().unwrap_or_else(default_camera);
            b[CAMERAS_AT + i * S_CAMERA..][..S_CAMERA].copy_from_slice(&c);
        }
        for (i, c) in self.lights.iter().enumerate() {
            b[S_LIGHTS_AT + i * S_LIGHT..][..S_LIGHT].copy_from_slice(c);
        }
        for (i, c) in self.setups.iter().enumerate() {
            b[S_SETUPS_AT + i * S_SETUP..][..S_SETUP].copy_from_slice(c);
        }
        b
    }

    pub fn text(&self) -> String {
        let mut t = format!("schema = \"{SCHEMA}\"\n");
        for c in &self.cameras {
            t += &format!("\n[[showcase.camera]]\nname = {}\nparams = {}\n", hash(u32_at(c, 0)), floats(c, 8, 9));
        }
        for l in &self.lights {
            t += &format!(
                "\n[[showcase.light]]\nname = {}\nu_0x04 = {}\nu_0x08 = {}\n",
                hash(u32_at(l, 0)),
                u32_at(l, 4),
                u32_at(l, 8)
            );
        }
        for s in &self.setups {
            t += &format!(
                "\n[[showcase.setup]]\ncover = {}\ncounts = {}\nmastheads = {}\nextra_layers = {}\ncameras = {}\nlights = {}\n",
                hash(u32_at(s, 0)),
                counts(s, 8, 4),
                list(s, 0x18, 2),
                list(s, 0x20, 1),
                list(s, 0x24, 3),
                list(s, 0x30, 2)
            );
        }
        t
    }

    pub fn from_text(text: &str) -> Result<Show, String> {
        let doc = parse_text(text)?;
        let top = Tab::new(&doc, "magazines", &["schema", "showcase"])?;
        let mut f = Show::default();
        let Some(sc) = top.table("showcase")? else { return Ok(f) };
        let sc = Tab::new(sc, "showcase", &["camera", "light", "setup"])?;
        for (i, t) in sc.slots("camera", 64)?.into_iter().enumerate() {
            let what = format!("showcase camera {i}");
            let t = Tab::new(t, &what, &["name", "params"])?;
            let mut c = [0u8; S_CAMERA];
            put(&mut c, 0, t.hash("name")?);
            for (k, v) in t.floats::<9>("params")?.into_iter().enumerate() {
                putf(&mut c, 8 + k * 4, v);
            }
            f.cameras.push(c);
        }
        for (i, t) in sc.slots("light", 32)?.into_iter().enumerate() {
            let what = format!("showcase light {i}");
            let t = Tab::new(t, &what, &["name", "u_0x04", "u_0x08"])?;
            let mut l = [0u8; S_LIGHT];
            put(&mut l, 0, t.hash("name")?);
            put(&mut l, 4, t.int("u_0x04", u32::MAX)?);
            put(&mut l, 8, t.int("u_0x08", u32::MAX)?);
            f.lights.push(l);
        }
        for (i, t) in sc.slots("setup", 32)?.into_iter().enumerate() {
            let what = format!("showcase setup {i}");
            let t = Tab::new(t, &what, &["cover", "counts", "mastheads", "extra_layers", "cameras", "lights"])?;
            let mut s = [0u8; S_SETUP];
            put(&mut s, 0, t.hash("cover")?);
            for (k, v) in t.counts::<4>("counts")?.into_iter().enumerate() {
                put(&mut s, 8 + k * 4, v);
            }
            for (key, at, n) in
                [("mastheads", 0x18, 2), ("extra_layers", 0x20, 1), ("cameras", 0x24, 3), ("lights", 0x30, 2)]
            {
                for (k, v) in t.list(key, n)?.into_iter().enumerate() {
                    put(&mut s, at + k * 4, v);
                }
            }
            f.setups.push(s);
        }
        Ok(f)
    }
}

// ---- the kind ---------------------------------------------------------------------------------------------------

pub struct Magazines;
pub static MAGAZINES: Magazines = Magazines;

/// The text of a claimed chunk and its item, or None when the chunk is not taken.
fn take(id: u32, body: &[u8]) -> Option<(&'static str, String)> {
    match id {
        FRONT_CHUNK => {
            let f = Front::parse(body)?;
            let text = f.text();
            (Front::from_text(&text).ok()? == f).then_some((FRONT_ITEM, text))
        }
        SHOW_CHUNK => {
            let f = Show::parse(body)?;
            let text = f.text();
            (Show::from_text(&text).ok()? == f).then_some((SHOW_ITEM, text))
        }
        _ => None,
    }
}

struct MagSession;

impl Session for MagSession {
    fn claim(&mut self, _file: &InputFile, c: &ChunkInfo) -> Option<Taken> {
        if c.path != format!("0x{:08X}", c.id) {
            return None;
        }
        Some(match take(c.id, c.body) {
            Some((item, text)) => Taken {
                claim: Claim::Decode { count: 1, items: vec![item.to_string()], proof: Proof::Bytes, patches: vec![] },
                items: vec![Item { path: item.to_string(), bytes: text.into_bytes(), stored: false }],
            },
            None => Taken {
                claim: Claim::Keep("a magazine chunk the writer does not reproduce byte for byte"),
                items: Vec::new(),
            },
        })
    }
}

/// The engine's reading of a magazine chunk body, as text: the model of one item.
fn engine_text(id: u32, body: &[u8]) -> String {
    match id {
        FRONT_CHUNK => format!("{:?}", engine::Magazines::parse(body)),
        _ => format!("{:?}", engine::Showcase::parse(body)),
    }
}

struct Parsed(BTreeMap<String, String>);

impl Model for Parsed {
    fn hash(&self) -> Digest {
        let mut s = String::new();
        for (k, v) in &self.0 {
            s += k;
            s += "\n";
            s += v;
            s += "\n";
        }
        Alg::Xxh3_128.of(s.as_bytes())
    }
}

impl Kind for Magazines {
    fn name(&self) -> &'static str {
        "magazines"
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
        Scope::new(&["frontend"])
            .files(&["FRONTEND/MAGAZINES_FRONTEND.BIN", "FRONTEND/MAGAZINES_SHOWCASE.BIN"])
            .chunks(Chunks::Ids(&[FRONT_CHUNK, SHOW_CHUNK]))
    }
    fn session<'a>(&'a self, _input: &UnitInput<'a>) -> Result<Box<dyn Session + 'a>, String> {
        Ok(Box::new(MagSession))
    }
    fn encode(
        &self,
        _unit: &str,
        items: &dyn ItemSet,
        _original: &str,
        node: &Node,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        let path = node.items.first().ok_or("a magazine node names its item")?;
        let text = items.get(path).ok_or_else(|| format!("no item {path}"))?;
        let text = std::str::from_utf8(&text).map_err(|_| "CRR.13 magazines: not UTF-8".to_string())?;
        let (id, body) = body_of(path, text)?;
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        Ok(())
    }
    fn load_original(&self, input: &UnitInput) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for f in &input.files {
            let id = u32_at(&f.bytes, 0);
            if f.bytes.len() < 8 {
                continue;
            }
            if let Some((item, _)) = take(id, &f.bytes[8..]) {
                m.insert(item.to_string(), engine_text(id, &f.bytes[8..]));
            }
        }
        Ok(Box::new(Parsed(m)))
    }
    fn load_open(&self, _unit: &str, items: &dyn ItemSet) -> Result<Box<dyn Model>, String> {
        let mut m = BTreeMap::new();
        for item in [FRONT_ITEM, SHOW_ITEM] {
            if let Some(text) = items.get(item) {
                let text = std::str::from_utf8(&text).map_err(|_| "CRR.13 magazines: not UTF-8".to_string())?;
                let (id, body) = body_of(item, text)?;
                m.insert(item.to_string(), engine_text(id, &body));
            }
        }
        Ok(Box::new(Parsed(m)))
    }
}

/// The chunk id and body an item's text stands for.
pub fn body_of(item: &str, text: &str) -> Result<(u32, Vec<u8>), String> {
    if item == FRONT_ITEM {
        Ok((FRONT_CHUNK, Front::from_text(text)?.encode()))
    } else if item == SHOW_ITEM {
        Ok((SHOW_CHUNK, Show::from_text(text)?.encode()))
    } else {
        Err(format!("{item} is not a magazine item"))
    }
}

// ---- the record kinds of the Data grid --------------------------------------------------------------------------

/// The photo shoot's setups as the engine reads them from the chunk's body (the stored one, or with overlays applied).
pub fn engine_front(body: &[u8]) -> Option<engine::Magazines> {
    engine::Magazines::parse(body)
}

/// The showcase's setups as the engine reads them from the chunk's body.
pub fn engine_show(body: &[u8]) -> Option<engine::Showcase> {
    engine::Showcase::parse(body)
}

/// The six faces of `FRONTEND/ENVMAPS/<name>.BIN` (a texture pack `...\EnvironmentMaps\<name>.tpk`), in
/// [`ENVMAP_FACES`] order; `None` unless all six are there.
pub fn load_envmap(root: &Path, name: &str) -> Option<Vec<Texture>> {
    // The game opens "%s.BIN"; the files are "<name>.bin" (Windows paths ignore case).
    let file = ob_core::game_fs::find_in(root, "FRONTEND/ENVMAPS", &format!("{name}.bin"))?;
    let hashes = ENVMAP_FACES.map(bin_hash);
    let mut faces: [Option<Texture>; 6] = Default::default();
    for t in crate::textures::pick_textures(&file, &hashes) {
        if let Some(i) = hashes.iter().position(|&h| h == t.hash) {
            faces[i].get_or_insert(t);
        }
    }
    faces.into_iter().collect()
}

/// The cover layers' textures, by hash, from the streaming pack FRONTEND/MAGAZINES_STREAMING_HIGH.bin (0x523BD0 streams
/// each non-zero pick by hash with 0x494D30 through the stream object 0x863780, whose pack is table 0x7FA294[+0]: HIGH,
/// then LOW; its only constructor call, 0x565888, passes 0 — the LOW one, index 1, is 0x8364F4's, 0x499E6C).
pub fn load_layers(root: &Path, hashes: &[u32]) -> Vec<Texture> {
    load_layers_from(root, "MAGAZINES_STREAMING_HIGH.bin", hashes)
}

/// [`load_layers`] from one pack of table 0x7FA294: HIGH (index 0) or LOW (index 1, the in-game showcase's: 0x499E60 →
/// 0x510940(1, 1) on the stream object 0x8364F4, whose mastheads only LOW holds). The first texture of each hash, in the
/// file's order.
pub fn load_layers_from(root: &Path, pack: &str, hashes: &[u32]) -> Vec<Texture> {
    let wanted: Vec<u32> = hashes.iter().copied().filter(|&h| h != 0).collect();
    let mut found: Vec<Texture> = Vec::new();
    for t in crate::textures::pick_textures(&ob_core::game_fs::path(root, &format!("FRONTEND/{pack}")), &wanted) {
        if !found.iter().any(|f| f.hash == t.hash) {
            found.push(t);
        }
    }
    found
}

pub const MAGAZINE_CAMERA: &str = "magazine-camera";
pub const MAGAZINE_SETUP: &str = "magazine-setup";
pub const MAGAZINE_ENVMAP: &str = "magazine-envmap";
pub const SHOWCASE_CAMERA: &str = "showcase-camera";
pub const SHOWCASE_LIGHT: &str = "showcase-light";
pub const SHOWCASE_SETUP: &str = "showcase-setup";
/// The record kinds of the magazines, in the Data page's order.
pub const RECORD_KINDS: [&str; 6] =
    [MAGAZINE_CAMERA, MAGAZINE_SETUP, MAGAZINE_ENVMAP, SHOWCASE_CAMERA, SHOWCASE_LIGHT, SHOWCASE_SETUP];

/// Whether `kind` is one of the magazine record kinds.
pub fn is_kind(kind: &str) -> bool {
    RECORD_KINDS.contains(&kind)
}

/// The size of one slot of `kind`.
pub fn record_size(kind: &str) -> usize {
    match kind {
        MAGAZINE_CAMERA => CAMERA,
        MAGAZINE_SETUP => SETUP,
        MAGAZINE_ENVMAP => ENVMAP,
        SHOWCASE_CAMERA => S_CAMERA,
        SHOWCASE_LIGHT => S_LIGHT,
        SHOWCASE_SETUP => S_SETUP,
        _ => 0,
    }
}

/// The chunk id of the file `kind` lives in, and the offset and the slot count of its list in the chunk body.
pub fn place(kind: &str) -> Option<(u32, usize, usize)> {
    Some(match kind {
        MAGAZINE_CAMERA => (FRONT_CHUNK, CAMERAS_AT, 64),
        MAGAZINE_ENVMAP => (FRONT_CHUNK, ENVMAPS_AT, 32),
        MAGAZINE_SETUP => (FRONT_CHUNK, SETUPS_AT, 32),
        SHOWCASE_CAMERA => (SHOW_CHUNK, CAMERAS_AT, 64),
        SHOWCASE_LIGHT => (SHOW_CHUNK, S_LIGHTS_AT, 32),
        SHOWCASE_SETUP => (SHOW_CHUNK, S_SETUPS_AT, 32),
        _ => return None,
    })
}

/// The slot records of `kind` in a chunk body: the used slots only (the header's count).
pub fn original_records(kind: &str, body: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let (id, at, _) = place(kind).ok_or_else(|| format!("{kind} is not a magazine record kind"))?;
    let size = record_size(kind);
    let count_at = match kind {
        MAGAZINE_CAMERA | SHOWCASE_CAMERA => 0,
        MAGAZINE_ENVMAP | SHOWCASE_LIGHT => 4,
        _ => 8,
    };
    let want = if id == FRONT_CHUNK { FRONT_LEN } else { SHOW_LEN };
    if body.len() != want {
        return Err(format!("the {kind} chunk is not {want} bytes"));
    }
    let n = u32_at(body, count_at) as usize;
    (0..n)
        .map(|i| body.get(at + i * size..at + (i + 1) * size).map(<[u8]>::to_vec))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| format!("the {kind} slots run past the chunk"))
}

/// The record of a slot with its name: the name hash is the first word (the camera and setup names the games hash).
pub fn record_name(kind: &str, record: &[u8]) -> String {
    if record.len() >= 4 { format!("{:08X}", u32_at(record, 0)) } else { kind.to_string() }
}

/// The fields of a magazine record kind: the values a mod may change (the names are the keys of the rows).
pub fn catalog(kind: &str) -> Vec<Field> {
    let mut b = Vec::new();
    let mut add = |key: String, label: String, group: &'static str, unit: &'static str, offset: usize, ty: Ty| {
        b.push(Field { key, label, group, unit, offset, ty, min: None, max: None });
    };
    let lists = |add: &mut dyn FnMut(String, String, &'static str, &'static str, usize, Ty),
                 name: &str,
                 at: usize,
                 n: usize| {
        for i in 0..n {
            add(
                format!("{name}.{i}"),
                format!("{} {}", name.replace('_', " "), i + 1),
                "choices",
                "",
                at + i * 4,
                Ty::U32,
            );
        }
    };
    match kind {
        MAGAZINE_CAMERA => {
            add("flags".into(), "Car lights (bits)".into(), "camera", "", 4, Ty::U8);
            add("car.0".into(), "Car value 1".into(), "camera", "", 8, Ty::F32);
            add("car.1".into(), "Car value 2".into(), "camera", "", 0xC, Ty::F32);
            add("lens".into(), "Lens".into(), "camera", "", 0x10, Ty::F32);
            for (i, k) in ["x", "y", "z"].iter().enumerate() {
                add(format!("target.{k}"), format!("Looks at {k}"), "camera", "m", 0x14 + i * 4, Ty::F32);
                add(format!("eye.{k}"), format!("Eye {k}"), "camera", "m", 0x20 + i * 4, Ty::F32);
            }
            add("extra.0".into(), "Extra 1".into(), "camera", "", 0x2C, Ty::F32);
            add("extra.1".into(), "Extra 2".into(), "camera", "", 0x30, Ty::F32);
            add("roll_deg".into(), "Roll".into(), "camera", "deg", 0x34, Ty::F32);
        }
        MAGAZINE_ENVMAP => {
            add("light".into(), "Light material".into(), "envmap", "", 4, Ty::U32);
        }
        MAGAZINE_SETUP => {
            for i in 0..6 {
                add(format!("counts.{i}"), format!("Count {}", i + 1), "counts", "", 8 + i * 4, Ty::U32);
            }
            lists(&mut add, "backgrounds", 0x20, 3);
            lists(&mut add, "mastheads", 0x2C, 2);
            lists(&mut add, "models", 0x34, 5);
            lists(&mut add, "extra_layers", 0x48, 3);
            lists(&mut add, "cameras", 0x54, 3);
            lists(&mut add, "envmaps", 0x60, 2);
        }
        SHOWCASE_CAMERA => {
            for (i, (k, l, u)) in [
                ("yaw", "Yaw angle", "deg"),
                ("pitch", "Pitch angle", "deg"),
                ("distance", "Distance", "m"),
                ("look.x", "Looks at x", "m"),
                ("look.y", "Looks at y", "m"),
                ("look.z", "Looks at z", "m"),
                ("fov", "Field of view", "deg"),
                ("focus.0", "Focus 1", ""),
                ("focus.1", "Focus 2", ""),
            ]
            .into_iter()
            .enumerate()
            {
                add(k.into(), l.into(), "camera", u, 8 + i * 4, Ty::F32);
            }
        }
        SHOWCASE_LIGHT => {
            add("u_0x04".into(), "Word 1".into(), "light", "", 4, Ty::U32);
            add("u_0x08".into(), "Word 2".into(), "light", "", 8, Ty::U32);
        }
        SHOWCASE_SETUP => {
            for i in 0..4 {
                add(format!("counts.{i}"), format!("Count {}", i + 1), "counts", "", 8 + i * 4, Ty::U32);
            }
            lists(&mut add, "mastheads", 0x18, 2);
            lists(&mut add, "extra_layers", 0x20, 1);
            lists(&mut add, "cameras", 0x24, 3);
            lists(&mut add, "lights", 0x30, 2);
        }
        _ => {}
    }
    b
}

#[cfg(test)]
mod tests;
