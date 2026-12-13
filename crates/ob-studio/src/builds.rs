//! Car builds (docs/modding/car-builds.md): a car with its fitted parts, paint, vinyls and performance upgrades as one
//! small versioned file, `builds/<id>.toml` in a mod's folder. It is part of a shared copy of the mod (the Mod
//! page's export carries every file of the folder), and it loads on any install: Studio's Saves page puts it in a
//! save copy's slot through the save editor's draft ([`plan`]), and the Cars workspace lists it with what it needs.
//!
//! * **What a build holds**: the car's type name (and its bin hash, to catch a rename), the part fitted in each part
//!   slot the car record fills (paint 0x3F, the vinyl layers 0x40..0x43 and the vinyl colours 0x4D..0x5C are part
//!   slots of the record), and the record's upgrade state (the ten category levels, the performance-unique flags and
//!   the fitted performance parts: [`UPGRADE_DWORDS`] dwords). Parts are the part's own hash, which is the same on
//!   every install of the game.
//! * **A car a pack adds** (`cars/added.toml`, #599): the build names the car and the pack that adds it (`pack`), and
//!   holds the parts of the car the added one starts from (`base`; an added car's parts are a copy of its source
//!   car's). A build that needs a pack that is not installed says which ([`status`]).
//! * **Applying**: the original's save format never names an added car (a save that does loads and then crashes), so
//!   a build of an added car goes into a career slot the way buying it does (docs/modding/add-on-cars.md): the save
//!   copy's slot holds the **stand-in**, the original car the added car's copy chain starts from, and the copy's save
//!   sidecar keeps the added car, its parts and its levels ([`Draft::added`]; written by the apply). My Cars and
//!   ranked slots take no added car ([`Refusal::AddedCar`]). A build of a game car goes into a slot that holds that
//!   car; a career slot that holds another car first takes the car (the car lot's trade-in, one draft), and the
//!   build is applied again for its parts ([`Plan::second_step`]).
//! * Nothing here touches a profile or the game: a plan only fills a [`Draft`]; the window or `saves apply`
//!   writes it into a save copy with its backup.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail, ensure};
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::native_save as ns;
use ob_formats::formats::native_save::NativeSave;

use crate::cars::CarRegistry;
use crate::saves::edit::{AddedSlot, Change, Draft, Field, UPGRADE_DWORDS, Value};
use crate::saves::parts::Catalogue;
use crate::saves::view::Place;

/// Where a mod keeps its car builds.
pub const DIR: &str = "builds";
/// The file's `format` word.
pub const FORMAT: &str = "overbright-car-build";
/// The file format's version this build reads and writes.
pub const VERSION: i64 = 1;
/// The longest build name.
pub const NAME_MAX: usize = 48;

/// A car build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarBuild {
    /// What the player calls it.
    pub name: String,
    /// The car's type name (`PEUGOT`, or an added car's name).
    pub car: String,
    /// The pack that adds the car (None: a car the game has).
    pub pack: Option<String>,
    /// For an added car: the game car the parts are those of.
    pub base: Option<String>,
    /// The part in each part slot that holds one (slot, the part's hash).
    pub parts: Vec<(u8, u32)>,
    /// The upgrade state's dwords (empty: the build leaves the upgrade state alone).
    pub upgrade: Vec<u32>,
}

/// Why a build is not what it should be, or cannot be put in a save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The car is one a pack adds, and the place is not a career slot: only a career slot keeps one (the save sidecar).
    AddedCar { car: String, place: String },
    /// The car is one a pack adds, and no game car stands in for it (its copy chain does not reach one).
    NoStandIn(String),
    /// The slot holds another car and cannot take this one.
    OtherCar { place: String, holds: String, wants: String },
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::AddedCar { car, place } => write!(
                f,
                "{car} is a car a pack adds; only a career slot keeps one (the save's sidecar), not {place}"
            ),
            Refusal::NoStandIn(c) => write!(
                f,
                "{c} is a car a pack adds, and it does not start from a car the game has, so no original car can stand in for it in the save"
            ),
            Refusal::OtherCar { place, holds, wants } => write!(
                f,
                "{place} holds {holds}, not {wants}; only a career slot takes another car (the car lot's trade-in)"
            ),
        }
    }
}

impl std::error::Error for Refusal {}

/// Where the build stands on an install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// The car is here (the game's, or added by an installed pack).
    Ready,
    /// The build needs a pack that is not installed.
    MissingPack { pack: String, car: String },
    /// A car the game does not have and the file names no pack for.
    UnknownCar(String),
}

impl Status {
    pub fn is_ready(&self) -> bool {
        matches!(self, Status::Ready)
    }

    /// The line the window and the command line give.
    pub fn text(&self) -> String {
        match self {
            Status::Ready => "ready".into(),
            Status::MissingPack { pack, car } => {
                format!("needs the pack `{pack}` (it adds {car}), which is not installed")
            }
            Status::UnknownCar(c) => format!("the game has no car {c}, and the build names no pack that adds it"),
        }
    }
}

/// The name as a file name: lower case letters, digits, `-` and `_`.
pub fn id_of(name: &str) -> String {
    let id: String = name
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let id = id.trim_matches('-').to_string();
    if id.is_empty() { "build".into() } else { id }
}

/// What is wrong with a build's name, if anything.
pub fn name_problem(name: &str) -> Option<String> {
    let n = name.trim();
    if n.is_empty() {
        Some("a build needs a name".into())
    } else if n.chars().count() > NAME_MAX {
        Some(format!("the name is longer than {NAME_MAX} letters"))
    } else if n.chars().any(char::is_control) {
        Some("the name has a control character".into())
    } else {
        None
    }
}

impl CarBuild {
    /// The document.
    pub fn write(&self) -> String {
        let q = |s: &str| format!("{s:?}");
        let mut t = format!(
            "# An Overbright car build (docs/modding/car-builds.md).\nformat = {}\nversion = {VERSION}\n",
            q(FORMAT)
        );
        t += &format!(
            "name = {}\ncar = {}\ntype_hash = \"{:#010X}\"\n",
            q(&self.name),
            q(&self.car),
            bin_hash(&self.car)
        );
        if let Some(p) = &self.pack {
            t += &format!("pack = {}\n", q(p));
        }
        if let Some(b) = &self.base {
            t += &format!("base = {}\n", q(b));
        }
        if !self.upgrade.is_empty() {
            let v: Vec<String> = self.upgrade.iter().map(u32::to_string).collect();
            t += &format!("upgrade = [{}]\n", v.join(", "));
        }
        t += "\n[parts]\n# part slot = the part's hash\n";
        for (k, h) in &self.parts {
            t += &format!("\"{k:#04X}\" = \"{h:#010X}\"\n");
        }
        t
    }

    /// A document read: the reason when it is not a build this version understands.
    pub fn read(text: &str) -> Result<CarBuild, String> {
        let t: toml::Table = text.parse().map_err(|e: toml::de::Error| format!("not readable: {}", e.message()))?;
        let s = |k: &str| t.get(k).and_then(toml::Value::as_str).map(str::to_string);
        if s("format").as_deref() != Some(FORMAT) {
            return Err("not a car build (its `format` is not overbright-car-build)".into());
        }
        match t.get("version").and_then(toml::Value::as_integer) {
            Some(VERSION) => {}
            Some(v) if v > VERSION => {
                return Err(format!("made by a newer Overbright (build format {v}; this one reads {VERSION})"));
            }
            _ => return Err("no readable `version`".into()),
        }
        let name = s("name").ok_or("no `name`")?;
        let car = s("car").ok_or("no `car`")?;
        if let Some(h) = s("type_hash") {
            let want =
                h.strip_prefix("0x").or_else(|| h.strip_prefix("0X")).and_then(|x| u32::from_str_radix(x, 16).ok());
            if want != Some(bin_hash(&car)) {
                return Err(format!("`type_hash` is not the hash of {car}"));
            }
        }
        let mut parts = vec![];
        if let Some(p) = t.get("parts") {
            for (k, v) in p.as_table().ok_or("`parts` is not a table")? {
                let hex = |x: &str| {
                    x.strip_prefix("0x").or_else(|| x.strip_prefix("0X")).and_then(|h| u32::from_str_radix(h, 16).ok())
                };
                let slot = hex(k)
                    .filter(|&n| (n as usize) < ns::PART_SLOTS)
                    .ok_or(format!("`{k}` is not a part slot (0x00 to {:#04X})", ns::PART_SLOTS - 1))?;
                let hash = v.as_str().and_then(hex).ok_or(format!("part slot {k}: the part is not a hash (0x…)"))?;
                parts.push((slot as u8, hash));
            }
        }
        parts.sort();
        let mut upgrade = vec![];
        if let Some(u) = t.get("upgrade") {
            for v in u.as_array().ok_or("`upgrade` is not a list")? {
                let n = v
                    .as_integer()
                    .filter(|n| (0..=i64::from(u32::MAX)).contains(n))
                    .ok_or("`upgrade` holds a number out of range")?;
                upgrade.push(n as u32);
            }
            ensure_len(upgrade.len())?;
        }
        Ok(CarBuild { name, car, pack: s("pack"), base: s("base"), parts, upgrade })
    }

    /// The upgrade state's ten category levels, if the build carries it.
    pub fn levels(&self) -> Option<&[u32]> {
        self.upgrade.get(..10)
    }
}

fn ensure_len(n: usize) -> Result<(), String> {
    if n == UPGRADE_DWORDS { Ok(()) } else { Err(format!("`upgrade` holds {n} numbers, not {UPGRADE_DWORDS}")) }
}

/// The part slots and upgrade state of a car record (`rec`: [`ns::RECORD_LEN`] bytes from the record's start).
fn from_record(rec: &[u8]) -> (Vec<(u8, u32)>, Vec<u32>) {
    let dword = |at: usize| u32::from_le_bytes(rec[at..at + 4].try_into().unwrap());
    let parts = (0..ns::PART_SLOTS)
        .filter_map(|k| Some((k as u8, dword(ns::REC_PARTS + 4 * k))).filter(|p| p.1 != 0))
        .collect();
    let upgrade = (0..UPGRADE_DWORDS).map(|i| dword(ns::REC_UPGRADE + 4 * i)).collect();
    (parts, upgrade)
}

/// The build of the car in `place` of a save.
pub fn capture(save: &NativeSave, place: Place, cat: &Catalogue, name: &str) -> Result<CarBuild> {
    if let Some(p) = name_problem(name) {
        bail!(p);
    }
    let at = place.record(save);
    let hash = save.u32(at + ns::REC_CAR);
    ensure!(hash != 0, "{} holds no car", place.key());
    let Some(car) = cat.car(hash) else {
        bail!("{} holds a car type the game's part tables do not know ({hash:#010X})", place.key())
    };
    let (parts, upgrade) = from_record(&save.payload[at..at + ns::RECORD_LEN]);
    Ok(CarBuild { name: name.trim().to_string(), car: car.to_string(), pack: None, base: None, parts, upgrade })
}

/// The first build of a car: the stock car the game's builder makes for it (an added car: the one it starts from,
/// through its copy chain, with the pack that adds it named).
pub fn stock(cat: &Catalogue, reg: &dyn CarRegistry, car: &str, name: &str) -> Result<CarBuild> {
    if let Some(p) = name_problem(name) {
        bail!(p);
    }
    let added = reg.added_cars().into_iter().find(|a| a.name == car);
    // The copy chain, through every added car in force (this mod's and the installed packs'), to a game car.
    let all = reg.added_cars();
    let mut root = car.to_string();
    for _ in 0..=all.len() {
        match all.iter().find(|a| a.name == root) {
            Some(a) => root = a.copy_of.clone(),
            None => break,
        }
    }
    if !reg.base_cars().iter().any(|b| b == &root) {
        bail!("{car} does not start from a car the game has");
    }
    let Some(new) = cat.built(bin_hash(&root)) else {
        bail!("the game's car builder has no stock {root} (the car lot does not offer it)")
    };
    let (parts, upgrade) = from_record(&new.record);
    Ok(CarBuild {
        name: name.trim().to_string(),
        car: car.to_string(),
        pack: added.as_ref().map(|a| a.pack.clone().unwrap_or_else(|| "this mod".into())),
        base: added.as_ref().map(|_| root),
        parts,
        upgrade,
    })
}

/// Whether the build can be used on an install with this registry (the game's cars and the added cars of the
/// installed packs).
pub fn status(b: &CarBuild, reg: &dyn CarRegistry) -> Status {
    if reg.base_cars().iter().any(|c| c == &b.car) || reg.added_cars().iter().any(|a| a.name == b.car) {
        return Status::Ready;
    }
    match &b.pack {
        Some(p) => Status::MissingPack { pack: p.clone(), car: b.car.clone() },
        None => Status::UnknownCar(b.car.clone()),
    }
}

/// What putting a build in a slot does.
#[derive(Debug)]
pub struct Plan {
    pub draft: Draft,
    /// What the build holds that the slot's car does not take (the part, the reason).
    pub skipped: Vec<String>,
    /// The slot first takes the build's car; apply that draft, then plan the build again for its parts.
    pub second_step: bool,
}

/// The game car that stands in for `car` in a save: `car` itself when the game has it, else the end of its copy chain
/// through the registry's added cars (the build's `base` when the registry does not know the car).
fn stand_in(reg: &dyn CarRegistry, b: &CarBuild) -> Option<String> {
    let bases = reg.base_cars();
    if bases.contains(&b.car) {
        return Some(b.car.clone());
    }
    let all = reg.added_cars();
    let mut root = b.car.clone();
    for _ in 0..=all.len() {
        match all.iter().find(|a| a.name == root) {
            Some(a) => root = a.copy_of.clone(),
            None => break,
        }
    }
    if bases.contains(&root) { Some(root) } else { b.base.clone().filter(|x| bases.contains(x)) }
}

/// The draft that puts `b` into `place` of `base`. `reg` says which cars are the game's and which a pack adds. A
/// build of an added car is put in as the stand-in car with an [`AddedSlot`] in the draft (career slots only).
pub fn plan(base: &NativeSave, place: Place, b: &CarBuild, cat: &Catalogue, reg: &dyn CarRegistry) -> Result<Plan> {
    let native = stand_in(reg, b).ok_or_else(|| Refusal::NoStandIn(b.car.clone()))?;
    let is_added = native != b.car;
    if is_added && !matches!(place, Place::Career(_)) {
        return Err(Refusal::AddedCar { car: b.car.clone(), place: place.key() }.into());
    }
    let hash = bin_hash(&native);
    let holds = base.u32(place.record(base) + ns::REC_CAR);
    let mut draft = Draft::default();
    if holds != hash {
        let Place::Career(n) = place else {
            let now = cat.car(holds).unwrap_or("no car").to_string();
            return Err(Refusal::OtherCar { place: place.key(), holds: now, wants: native }.into());
        };
        draft.set_checked(base, Change { field: Field::Car(n), value: Value::U(hash) }, Some(cat))?;
        return Ok(Plan { draft, skipped: vec![], second_step: true });
    }
    let mut skipped = vec![];
    for &(slot, part) in &b.parts {
        let field = Field::Part(place, slot);
        if field.read(base) == Value::U(part) {
            continue;
        }
        let name = || {
            format!(
                "{} {}",
                crate::saves::parts::slot_name(slot),
                cat.find(hash, slot, part).map_or_else(|| format!("{part:#010X}"), |e| e.name)
            )
        };
        if !cat.accepts(hash, slot, part) {
            skipped.push(format!("{}: {} is not a part {} takes there", b.car, name(), b.car));
            continue;
        }
        draft.set_checked(base, Change { field, value: Value::U(part) }, Some(cat))?;
        // A career car owns what it is fitted with (the shop shows it as bought).
        if let (Place::Career(n), Some((at, mask))) = (place, cat.owned_bit(hash, slot, part)) {
            draft.set_checked(
                base,
                Change { field: Field::Owned(n, at as u16, mask), value: Value::B(true) },
                Some(cat),
            )?;
        }
    }
    for (k, &v) in b.upgrade.iter().enumerate() {
        draft.set_checked(base, Change { field: Field::Upgrade(place, k as u8), value: Value::U(v) }, Some(cat))?;
    }
    if let (true, Place::Career(n)) = (is_added, place) {
        let stock = cat.built(hash).map(|c| from_record(&c.record).0).unwrap_or_default();
        draft.added.push(AddedSlot { slot: n, car: b.car.clone(), native, stock });
    }
    Ok(Plan { draft, skipped, second_step: false })
}

// ---- the mod's folder ---------------------------------------------------------------------------------------------

/// One file of `builds/`: its id and the build, or why it does not read.
pub type Listed = (String, Result<CarBuild, String>);

/// The builds of the mod in `dir`, by id.
pub fn list(dir: &Path) -> Vec<Listed> {
    let mut out: Vec<Listed> = std::fs::read_dir(dir.join(DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let id = name.strip_suffix(".toml")?.to_string();
            let text = std::fs::read_to_string(e.path());
            Some((id, text.map_err(|e| e.to_string()).and_then(|t| CarBuild::read(&t))))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// The file of build `id` in the mod `dir`.
pub fn file(dir: &Path, id: &str) -> PathBuf {
    dir.join(DIR).join(format!("{id}.toml"))
}

/// Keep `b` in the mod `dir` (`builds/<id>.toml`; a build of the same name is replaced). The id.
pub fn save(dir: &Path, b: &CarBuild) -> Result<String> {
    if let Some(p) = name_problem(&b.name) {
        bail!(p);
    }
    let id = id_of(&b.name);
    std::fs::create_dir_all(dir.join(DIR))?;
    std::fs::write(file(dir, &id), b.write())?;
    Ok(id)
}

/// Take build `id` out of the mod `dir`.
pub fn remove(dir: &Path, id: &str) -> Result<()> {
    std::fs::remove_file(file(dir, id))?;
    Ok(())
}

/// The cars the installed packs add: each pack root's `cars/added.toml` (`roots`: pack id and folder).
pub fn installed_cars(roots: &[(String, PathBuf)]) -> Vec<crate::cars::AddedCar> {
    let mut out = vec![];
    for (id, root) in roots {
        let text = std::fs::read_to_string(root.join(crate::cars::FILE)).ok();
        if let Ok(a) = crate::cars::read(text.as_deref()) {
            out.extend(a.cars.into_iter().map(|mut c| {
                c.pack = Some(id.clone());
                c
            }));
        }
    }
    out
}

/// The "Ready to share" lines for the builds in `dir` (the Mod page's check): each must read; one whose car a pack
/// adds names the pack, so a copy sent to another player says what that player needs. None with no builds.
pub fn share_points(dir: &Path) -> Vec<crate::share::Point> {
    use crate::session::Level;
    let all = list(dir);
    let mut v = vec![];
    for (id, b) in &all {
        match b {
            Err(e) => {
                v.push(crate::share::Point { level: Level::Error, ok: false, text: format!("Car build {id}: {e}") })
            }
            Ok(b) if b.pack.as_deref() == Some("this mod") => {
                // The mod being shared adds the car itself: nothing else is needed.
            }
            Ok(b) if b.pack.is_some() => v.push(crate::share::Point {
                level: Level::Warning,
                ok: false,
                text: format!(
                    "Car build {}: needs the pack `{}` (it adds {}) on the other computer",
                    b.name,
                    b.pack.as_deref().unwrap_or_default(),
                    b.car
                ),
            }),
            Ok(_) => {}
        }
    }
    if v.is_empty() && !all.is_empty() {
        v.push(crate::share::Point {
            level: Level::Error,
            ok: true,
            text: format!(
                "{} read",
                if all.len() == 1 { "1 car build".to_string() } else { format!("{} car builds", all.len()) }
            ),
        });
    }
    v
}

#[cfg(test)]
mod tests;
