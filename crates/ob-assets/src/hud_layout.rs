//! The HUD layout a mod pack can change (docs/modding/hud-layout.md, docs/modding/asset-format/ui.md §3.4 and §9).
//!
//! Every HUD object's place, size and visibility is FEng package data. A mod pack may carry
//! `frontend/ui/hud-layout.toml` (`ob.hud-layout/1.0`): per object, keyed `<PACKAGE>/0x<ID>`, an offset in canvas
//! pixels, a size factor and a hide flag, which the layout applies on top of the package's own values. The packs are
//! read weakest first and a stronger pack's entry for an object replaces a weaker pack's whole entry. With no pack, or
//! no such file, the table is empty and the HUD is drawn from the package alone, as the original does.
//!
//! A file that cannot be read or parsed is skipped as a whole, an entry that is wrong is skipped alone; each is logged
//! once with its pack and the reason.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// The schema string of the file.
pub const SCHEMA: &str = "ob.hud-layout/1.0";
/// Where a pack keeps it.
pub const FILE: &str = "frontend/ui/hud-layout.toml";
/// Largest file read.
pub const MAX_BYTES: u64 = 1 << 20;
/// Offsets reach at most this many canvas pixels either way.
pub const MAX_OFFSET: f32 = 4096.0;
/// The size factor's range.
pub const SCALE_RANGE: (f32, f32) = (0.05, 20.0);

/// One object's change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adjust {
    /// Canvas pixels added to the object's position.
    pub dx: f32,
    pub dy: f32,
    /// Multiplies the object's size (and with it its children's).
    pub scale: f32,
    /// The object is not drawn, nor its children.
    pub hidden: bool,
    /// Where on a screen wider than 4:3 the element sticks: (x, y), each -1 (left / top), 0 or 1 (right / bottom).
    /// Only a top-level object's anchor counts, for the whole element; None leaves the native rule.
    pub anchor: Option<(i8, i8)>,
}

impl Default for Adjust {
    fn default() -> Self {
        Adjust { dx: 0.0, dy: 0.0, scale: 1.0, hidden: false, anchor: None }
    }
}

impl Adjust {
    /// Whether it changes nothing.
    pub fn is_identity(&self) -> bool {
        *self == Adjust::default()
    }
}

/// The changes, per package name (as stored, without `.fng`) and object id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudLayout {
    pub objects: BTreeMap<String, BTreeMap<u32, Adjust>>,
}

impl HudLayout {
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    pub fn of(&self, package: &str) -> Option<&BTreeMap<u32, Adjust>> {
        self.objects.get(package)
    }

    /// `other` over `self`: its entry for an object replaces this one's whole.
    pub fn over(&mut self, other: HudLayout) {
        for (p, m) in other.objects {
            self.objects.entry(p).or_default().extend(m);
        }
    }
}

impl HudLayout {
    /// The layout as a `hud-layout.toml`: every entry, with the fields that differ from the native value (an entry that
    /// changes nothing is its bare header). Reads back as the same layout ([`parse`]).
    pub fn write(&self) -> String {
        let mut out = format!("schema = \"{SCHEMA}\"\n");
        for (package, entries) in &self.objects {
            for (id, a) in entries {
                out.push_str(&format!("\n[object.\"{package}/0x{id:08X}\"]\n"));
                if a.dx != 0.0 {
                    out.push_str(&format!("dx = {}\n", num(a.dx)));
                }
                if a.dy != 0.0 {
                    out.push_str(&format!("dy = {}\n", num(a.dy)));
                }
                if a.scale != 1.0 {
                    out.push_str(&format!("scale = {}\n", num(a.scale)));
                }
                if a.hidden {
                    out.push_str("hidden = true\n");
                }
                if let Some(w) = a.anchor.map(anchor_word) {
                    out.push_str(&format!("anchor = \"{w}\"\n"));
                }
            }
        }
        out
    }
}

fn num(v: f32) -> String {
    let t = format!("{v}");
    if t.contains('.') || t.contains('e') || t.contains("inf") || t.contains("NaN") { t } else { format!("{t}.0") }
}

/// The word for an anchor ([`parse_anchor`] reads it back): `centre`, one side, or a pair such as `top-left`.
pub fn anchor_word(a: (i8, i8)) -> &'static str {
    match a {
        (-1, -1) => "top-left",
        (0, -1) => "top",
        (1, -1) => "top-right",
        (-1, 0) => "left",
        (1, 0) => "right",
        (-1, 1) => "bottom-left",
        (0, 1) => "bottom",
        (1, 1) => "bottom-right",
        _ => "centre",
    }
}

/// The nine anchors in the order a view steps through them, native (no anchor) not among them.
pub const ANCHORS: [(i8, i8); 9] =
    [(-1, -1), (0, -1), (1, -1), (-1, 0), (0, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];

/// `PACKAGE/0xID` as a package name and an id.
pub fn parse_key(key: &str) -> Result<(String, u32), String> {
    let (pkg, id) = key.rsplit_once('/').ok_or("the key is not <PACKAGE>/0x<ID>")?;
    let ok_name = !pkg.is_empty() && pkg.len() <= 59 && pkg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !ok_name {
        return Err("the package name is not [A-Za-z0-9_]{1,59}".into());
    }
    let hex = id.strip_prefix("0x").or_else(|| id.strip_prefix("0X")).ok_or("the id does not start with 0x")?;
    let n = u32::from_str_radix(hex, 16).map_err(|_| "the id is not a hexadecimal number up to 8 digits")?;
    Ok((pkg.to_string(), n))
}

fn number(t: &toml::Table, name: &str, default: f32) -> Result<f32, String> {
    match t.get(name) {
        None => Ok(default),
        Some(toml::Value::Float(f)) => Ok(*f as f32),
        Some(toml::Value::Integer(i)) => Ok(*i as f32),
        Some(_) => Err(format!("{name} is not a number")),
    }
}

/// An anchor word: `left`, `right`, `top`, `bottom`, `centre` (or `center`, `middle`), or a pair joined by `-` such as
/// `top-left` or `bottom-centre`. An axis not named stays at the middle.
pub fn parse_anchor(word: &str) -> Result<(i8, i8), String> {
    let bad = || format!("anchor {word:?} is not left, right, top, bottom, centre or a pair such as top-left");
    let (mut x, mut y) = (None, None);
    let mut set = |slot: &mut Option<i8>, v: i8| if slot.replace(v).is_some() { Err(()) } else { Ok(()) };
    for part in word.split('-') {
        let r = match part {
            "left" => set(&mut x, -1),
            "right" => set(&mut x, 1),
            "top" => set(&mut y, -1),
            "bottom" => set(&mut y, 1),
            "centre" | "center" | "middle" => Ok(()),
            _ => Err(()),
        };
        r.map_err(|_| bad())?;
    }
    Ok((x.unwrap_or(0), y.unwrap_or(0)))
}

fn entry(t: &toml::Table) -> Result<Adjust, String> {
    for k in t.keys() {
        if !["dx", "dy", "scale", "hidden", "anchor"].contains(&k.as_str()) {
            return Err(format!("unknown field {k}"));
        }
    }
    let a = Adjust {
        dx: number(t, "dx", 0.0)?,
        dy: number(t, "dy", 0.0)?,
        scale: number(t, "scale", 1.0)?,
        hidden: match t.get("hidden") {
            None => false,
            Some(toml::Value::Boolean(b)) => *b,
            Some(_) => return Err("hidden is not true or false".into()),
        },
        anchor: match t.get("anchor") {
            None => None,
            Some(toml::Value::String(w)) => Some(parse_anchor(w)?),
            Some(_) => return Err("anchor is not a word".into()),
        },
    };
    if !a.dx.is_finite() || !a.dy.is_finite() || a.dx.abs() > MAX_OFFSET || a.dy.abs() > MAX_OFFSET {
        return Err(format!("dx and dy must be within ±{MAX_OFFSET} pixels"));
    }
    if !(SCALE_RANGE.0..=SCALE_RANGE.1).contains(&a.scale) {
        return Err(format!("scale must be within {} to {}", SCALE_RANGE.0, SCALE_RANGE.1));
    }
    Ok(a)
}

/// Parses one file's text. Every wrong entry is returned in the second part (key, reason); the right ones are kept.
/// A text that is not a layout at all is an error.
pub fn parse(text: &str) -> Result<(HudLayout, Vec<(String, String)>), String> {
    let doc: toml::Table = text.parse().map_err(|e: toml::de::Error| format!("not valid TOML: {}", e.message()))?;
    match doc.get("schema").and_then(toml::Value::as_str) {
        Some(SCHEMA) => {}
        Some(other) => return Err(format!("schema {other} is not {SCHEMA}")),
        None => return Err(format!("schema = \"{SCHEMA}\" is missing")),
    }
    let mut out = HudLayout::default();
    let mut bad = Vec::new();
    match doc.get("object") {
        None => {}
        Some(toml::Value::Table(objects)) => {
            for (key, v) in objects {
                let r = parse_key(key).and_then(|k| match v {
                    toml::Value::Table(t) => entry(t).map(|a| (k, a)),
                    _ => Err("the entry is not a table".into()),
                });
                match r {
                    Ok(((pkg, id), a)) => {
                        out.objects.entry(pkg).or_default().insert(id, a);
                    }
                    Err(why) => bad.push((key.clone(), why)),
                }
            }
        }
        Some(_) => return Err("object is not a table".into()),
    }
    Ok((out, bad))
}

/// Reads `<root>/frontend/ui/hud-layout.toml` of pack `pack`: None when the pack has none; a bad file or entry is
/// logged and left out.
pub fn read_pack(pack: &str, root: &Path) -> Option<HudLayout> {
    let path = root.join(FILE);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() {
        return None;
    }
    if meta.len() > MAX_BYTES {
        log::warn!("mod pack {pack}: {FILE} is not used: larger than {MAX_BYTES} bytes; the HUD keeps its own layout");
        return None;
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            log::warn!("mod pack {pack}: {FILE} is not used: {e}; the HUD keeps its own layout");
            return None;
        }
    };
    match parse(&text) {
        Ok((l, bad)) => {
            for (k, why) in bad {
                log::warn!("mod pack {pack}: {FILE}: entry {k} is not used: {why}");
            }
            Some(l)
        }
        Err(why) => {
            log::warn!("mod pack {pack}: {FILE} is not used: {why}; the HUD keeps its own layout");
            None
        }
    }
}

/// The HUD packages a layout can change (the in-game HUD of each race mode).
pub const HUD_PACKAGES: [&str; 4] = ["HUD_SingleRace", "HUD_Drag", "HUD_Drift", "HUD_Short_Track"];

/// The native HUD as a starting layout file: every object of every HUD package in `packages` with the values that
/// change nothing, and a comment line with what it is (kind, picture, place and size on the 640 × 480 canvas, and
/// whether it is top-level, where `anchor` counts). A modder deletes what they leave alone. Read back, it draws the
/// native HUD exactly.
pub fn native_template<'a>(packages: impl IntoIterator<Item = &'a ob_formats::formats::feng_data::Package>) -> String {
    let mut out = format!(
        "# The native HUD as a starting layout (docs/modding/hud-layout.md): every object with values that change nothing.\n\
         # Keep the objects you change, delete the rest. dx, dy: canvas pixels (640 x 480); scale: factor;\n\
         # hidden: true leaves it out; anchor (top-level objects only): left, right, top, bottom, centre or a pair\n\
         # such as top-left, for screens wider than 4:3.\n\
         schema = \"{SCHEMA}\"\n"
    );
    for package in packages {
        let name = package.name.trim_end_matches(".fng");
        let guids: std::collections::HashSet<u32> = package.objects.iter().map(|o| o.guid).collect();
        out.push_str(&format!("\n# ---- {name} ----\n"));
        for o in &package.objects {
            let top = o.parent.is_none_or(|p| p == o.guid || !guids.contains(&p));
            let (at, size) = (o.attributes.position(), o.attributes.size());
            let picture = package.resources.get(o.resource as usize).map(|r| r.name.as_str()).unwrap_or("");
            out.push_str(&format!(
                "\n# {:?} {picture} at ({}, {}) size ({}, {}){}\n[object.\"{name}/0x{:08X}\"]\ndx = 0\ndy = 0\nscale = 1\nhidden = false\n",
                o.kind,
                at.x,
                at.y,
                size.x,
                size.y,
                if top { ", top-level" } else { "" },
                o.guid
            ));
        }
    }
    out
}

static ON: AtomicBool = AtomicBool::new(false);
static CURRENT: RwLock<Option<Arc<HudLayout>>> = RwLock::new(None);
static REPORTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Sets the layout from the mounted packs (weakest first). Empty: the native layout.
pub fn mount(roots: &[(String, std::path::PathBuf)]) {
    let mut all = HudLayout::default();
    let mut used = Vec::new();
    for (id, root) in roots {
        if let Some(l) = read_pack(id, root) {
            all.over(l);
            used.push(id.as_str());
        }
    }
    if !used.is_empty() {
        log::info!("HUD layout from mod packs (weakest first): {}", used.join(", "));
    }
    set(all);
}

/// Puts `l` in force (the tests do; the game goes through [`mount`]).
pub fn set(l: HudLayout) {
    ON.store(!l.is_empty(), Ordering::Release);
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = (!l.is_empty()).then(|| Arc::new(l));
    REPORTED.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// The layout in force, None for the native one. A plain flag read when there is none.
pub fn current() -> Option<Arc<HudLayout>> {
    if !ON.load(Ordering::Acquire) {
        return None;
    }
    CURRENT.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Logs once per package the entries of `package` whose id is no object of it (`ids`).
pub fn report_unknown(package: &str, entries: &BTreeMap<u32, Adjust>, ids: &[u32]) {
    let unknown: Vec<String> =
        entries.keys().filter(|k| !ids.contains(k)).map(|k| format!("0x{k:08X}")).collect();
    if unknown.is_empty() {
        return;
    }
    let mut seen = REPORTED.lock().unwrap_or_else(|e| e.into_inner());
    if seen.iter().any(|p| p == package) {
        return;
    }
    seen.push(package.to_string());
    log::warn!("HUD layout: {package} has no object {}; those entries are not used", unknown.join(", "));
}

#[cfg(test)]
mod tests;
