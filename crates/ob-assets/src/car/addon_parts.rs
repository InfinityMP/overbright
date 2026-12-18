//! Add-on parts (docs/modding/add-on-parts.md): parts a mod pack adds for any car of the part database, an original
//! car or an added one, and what a profile keeps of them.
//!
//! A pack declares its parts in `cars/parts.toml`:
//!
//! ```toml
//! [[part]]
//! car = "PEUGOT"                 # a car of the part database (original or added), or "*" for every car
//! slot = 12                      # the slot the part fills (0..0xAA): 12 (0x0C) the spoiler, 9 the hood
//! name = "OB TEST SPOILER"       # what the shop shows
//! copy_of = "0x1A2B3C4D"         # a part of the database it starts from: its hash, or its name (hashed)
//! level = 2                      # optional, 1..=3: the upgrade level (price, unlock and points follow the slot's
//!                                # cost category at that level); the source's by default
//! solids = ["OBTEST_WING_A"]     # optional: its solids by name, one per LOD (A first); the source's by default
//! ```
//!
//! # What keeps native saves native
//!
//! * **A part sits last in its walk.** The parts of one pack for one car are one new group, appended after the last
//!   group ([`PartDb::append_group`]); a slot's walk meets that group after its own two ([`PartDb::add_walk`]). The
//!   owned-part bit of an original part is its position in the walk (0x503B10), so no bit of a native save moves.
//! * **The game's save never names one.** The native writer is given the profile without its add-on parts (the slot
//!   keeps the part it had before) and the part database of the native context holds none; the parts a profile
//!   has fitted and owns of a pack go in the sidecar ([`Entry`], `mod_packs::sidecar`).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::part_data::{Part, PartDb, SLOT_TYPES};

/// Where a pack declares its parts.
pub const FILE: &str = "cars/parts.toml";
/// The part slots (the original's records hold 0xAA).
const SLOTS: usize = 0xAA;
/// The longest part name: the shops' lists are laid out for the original's names.
pub const NAME_MAX: usize = 40;

/// One part as a pack declares it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPart {
    /// The pack's id.
    pub source: String,
    /// A car name, or `*`.
    pub car: String,
    pub slot: u8,
    pub name: String,
    /// The hash of the part it starts from.
    pub copy_of: u32,
    pub level: Option<u8>,
    pub solids: Option<Vec<String>>,
}

impl NewPart {
    /// The part's hash: of its pack and name, so it is the same in every session and for every car it is added for.
    pub fn hash(&self) -> u32 {
        part_hash(&self.source, &self.name)
    }

    /// The hash of the group that holds this pack's parts for this car.
    pub fn group(&self) -> u32 {
        bin_hash(&format!("ADDON_{}_{}", self.source, self.car))
    }

    /// The car's name hash as the walk keys it (0: every car).
    pub fn car_hash(&self) -> u32 {
        if self.car == "*" { 0 } else { bin_hash(&self.car) }
    }
}

/// The hash of the part `name` of the pack `source`.
pub fn part_hash(source: &str, name: &str) -> u32 {
    bin_hash(&format!("{source}/{name}"))
}

fn hash_text(t: &str) -> u32 {
    let hex = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X"));
    match hex.map(|h| u32::from_str_radix(h, 16)) {
        Some(Ok(h)) => h,
        _ => bin_hash(t),
    }
}

/// The declarations of one `cars/parts.toml` (`source`: the pack's id). A file that does not read is the reason.
pub fn read_declarations(text: &str, source: &str) -> Result<Vec<NewPart>, String> {
    let t: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
    let Some(list) = t.get("part") else { return Ok(Vec::new()) };
    let list = list.as_array().ok_or("`part` is not a list")?;
    let s = |e: &toml::Value, k: &str| e.get(k).and_then(toml::Value::as_str).map(str::to_string);
    let mut out = Vec::new();
    for (i, e) in list.iter().enumerate() {
        let name = s(e, "name").ok_or(format!("part {}: no `name`", i + 1))?;
        let car = s(e, "car").ok_or(format!("part {name}: no `car`"))?;
        let slot = e.get("slot").and_then(toml::Value::as_integer).ok_or(format!("part {name}: no `slot`"))?;
        let slot = u8::try_from(slot)
            .ok()
            .filter(|&s| (s as usize) < SLOTS)
            .ok_or(format!("part {name}: slot {slot} is not 0..{SLOTS}"))?;
        let copy_of = hash_text(&s(e, "copy_of").ok_or(format!("part {name}: no `copy_of`"))?);
        let level = match e.get("level") {
            None => None,
            Some(l) => Some(
                l.as_integer()
                    .and_then(|l| u8::try_from(l).ok())
                    .ok_or(format!("part {name}: `level` is not a number"))?,
            ),
        };
        let solids = match e.get("solids") {
            None => None,
            Some(l) => Some(
                l.as_array()
                    .ok_or(format!("part {name}: `solids` is not a list"))?
                    .iter()
                    .map(|v| v.as_str().map(str::to_string).ok_or(format!("part {name}: a solid name is not text")))
                    .collect::<Result<Vec<_>, _>>()?,
            ),
        };
        out.push(NewPart { source: source.to_string(), car, slot, name, copy_of, level, solids });
    }
    Ok(out)
}

/// One part that is in force.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddedPart {
    pub source: String,
    pub car: String,
    pub slot: u8,
    pub hash: u32,
    pub name: String,
    pub level: u8,
    /// The part it starts from.
    pub copy_of: u32,
    /// The solids it draws, as hashes (group 0, LOD A first).
    pub solids: Vec<u32>,
}

/// A declaration left out, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub source: String,
    pub name: String,
    pub why: String,
}

/// What [`apply`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub parts: Vec<AddedPart>,
    pub refused: Vec<Refused>,
    /// The packs' vinyls ([`super::addon_vinyls`]).
    pub vinyls: super::addon_vinyls::Applied,
}

/// Adds the declared parts to `db` (the game's database, with the added cars' groups): `decls` strongest pack
/// first, so of two parts of one hash the stronger pack's stays. Nothing is added for a declaration that is
/// refused; the rest still is.
pub fn apply(db: &mut PartDb, decls: &[NewPart]) -> Applied {
    let mut out = Applied::default();
    // Per group: its parts, its walks and its report lines; the groups in the order first declared (so is a walk).
    let mut groups: Vec<(u32, (Vec<Part>, Vec<(u32, u8, u32)>, Vec<AddedPart>))> = Vec::new();
    let mut seen: HashSet<u32> = HashSet::new();
    for d in decls {
        match prepare(db, d, &seen) {
            Ok((part, added)) => {
                seen.insert(part.hash);
                let at = match groups.iter().position(|g| g.0 == d.group()) {
                    Some(at) => at,
                    None => {
                        groups.push((d.group(), Default::default()));
                        groups.len() - 1
                    }
                };
                let g = &mut groups[at].1;
                g.0.push(part);
                g.1.push((d.car_hash(), d.slot, d.group()));
                g.2.push(added);
            }
            Err(why) => {
                log::warn!("add-on part {} of {} is not used: {why}", d.name, d.source);
                out.refused.push(Refused { source: d.source.clone(), name: d.name.clone(), why });
            }
        }
    }
    for (hash, (parts, walks, added)) in groups {
        if db.append_group(hash, &parts, &[]).is_none() {
            for a in added {
                out.refused.push(Refused {
                    source: a.source,
                    name: a.name,
                    why: "no free part group (the database holds at most 256)".into(),
                });
            }
            continue;
        }
        for (c, s, g) in walks {
            db.add_walk(c, s, g);
        }
        out.parts.extend(added);
    }
    // In the order declared.
    out.parts.sort_by_key(|a| decls.iter().position(|d| d.source == a.source && d.name == a.name && d.car == a.car));
    out
}

/// One declaration into a part (its group is set when the group is appended) and the report line.
fn prepare(db: &mut PartDb, d: &NewPart, seen: &HashSet<u32>) -> Result<(Part, AddedPart), String> {
    if d.name.is_empty() || d.name.len() > NAME_MAX || !d.name.is_ascii() {
        return Err(format!("the name must be 1 to {NAME_MAX} plain characters"));
    }
    if d.source.contains('/') {
        return Err("the pack id holds a slash".into());
    }
    if d.car != "*" && !db.groups.contains(&bin_hash(&d.car)) {
        return Err(format!("there is no car {} in the part database", d.car));
    }
    let Some(&kind) = SLOT_TYPES.get(d.slot as usize) else { return Err(format!("slot {} does not exist", d.slot)) };
    let hash = d.hash();
    if seen.contains(&hash) {
        return Err("a part of this name and pack is declared twice".into());
    }
    if db.parts.iter().any(|p| p.hash == hash) {
        return Err(format!("the hash {hash:08X} is a part the game has"));
    }
    let Some(src) = db.parts.iter().find(|p| p.hash == d.copy_of && p.slot == kind).copied() else {
        return Err(format!("there is no part {:08X} for slot {} to copy", d.copy_of, d.slot));
    };
    // The shops never list a hood of kind 5 (0x5449D0): taken, but the player will not find it there.
    if d.slot == 9 && src.kind == 5 {
        log::warn!(
            "add-on part {} of {}: its source {:08X} is a hood of kind 5, which the shops never list",
            d.name,
            d.source,
            d.copy_of
        );
    }
    let level = d.level.unwrap_or(src.level);
    if !(1..=3).contains(&level) {
        return Err(format!("level {level}: an added part is level 1 to 3 (0 is the stock part, 4 a unique one)"));
    }
    let hashed = |names: &[u32]| {
        let mut g = [0xFFFF_FFFFu32; 4];
        for (i, &n) in names.iter().take(4).enumerate() {
            g[i] = n;
        }
        g
    };
    let (model, solids) = if let Some(names) = &d.solids {
        let hs: Vec<u32> = names.iter().take(4).map(|n| bin_hash(n)).collect();
        if hs.is_empty() {
            return Err("`solids` is empty".into());
        }
        let m = db.add_model(0xFFFF, [hashed(&hs), [0xFFFF_FFFF; 4]]).ok_or("no free model record")?;
        (m, hs)
    } else if src.model != 0xFFFF {
        // The source's solids as hashes: a hashed model does not depend on the part's group.
        let sol = db.solids(&src, &d.car);
        let mut it = sol.iter();
        let (a, b) = (it.next().cloned().unwrap_or_default(), it.next().cloned().unwrap_or_default());
        if a.is_empty() {
            (src.model, Vec::new())
        } else {
            let m = db.add_model(0xFFFF, [hashed(&a), hashed(&b)]).ok_or("no free model record")?;
            (m, a)
        }
    } else {
        (0xFFFF, Vec::new())
    };
    let name = db.add_string(&d.name).ok_or("the string pool is full")?;
    let part =
        Part { hash, slot: kind, kind: src.kind, level, group: 0, flag: 0, name, attributes: src.attributes, model };
    let added = AddedPart {
        source: d.source.clone(),
        car: d.car.clone(),
        slot: d.slot,
        hash,
        name: d.name.clone(),
        level,
        copy_of: d.copy_of,
        solids,
    };
    Ok((part, added))
}

/// What is wrong with a mod's declarations before the game is read (Studio's Cars workspace): per declaration, in
/// order, a problem or None. `cars` are the names a part may be for (the game's and the mod's own).
pub fn check(parts: &[NewPart], cars: &[String]) -> Vec<Option<String>> {
    let mut seen = HashSet::new();
    parts
        .iter()
        .map(|d| {
            if d.name.is_empty() || d.name.len() > NAME_MAX || !d.name.is_ascii() {
                Some(format!("the name must be 1 to {NAME_MAX} plain characters"))
            } else if d.car != "*" && !cars.iter().any(|c| *c == d.car) {
                Some(format!("there is no car {}", d.car))
            } else if d.level.is_some_and(|l| !(1..=3).contains(&l)) {
                Some("the level is 1 to 3".into())
            } else if d.solids.as_ref().is_some_and(Vec::is_empty) {
                Some("`solids` is empty".into())
            } else if !seen.insert(d.hash()) {
                Some("a part of this name is declared twice".into())
            } else {
                None
            }
        })
        .collect()
}

/// The declarations of the mounted packs, strongest pack first, and the files that did not read.
pub struct Declared {
    pub parts: Vec<NewPart>,
    /// The packs' vinyls (`vinyls/vinyls.toml`).
    pub vinyls: Vec<super::addon_vinyls::NewVinyl>,
    pub unread: Vec<(String, String)>,
    hashes: HashSet<u32>,
}

impl Declared {
    /// Whether no mounted pack declares a part or a vinyl: then nothing here runs.
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty() && self.vinyls.is_empty()
    }

    /// Whether `hash` is a part some pack declares (in force or not): what a native save must never name.
    pub fn is_declared(&self, hash: u32) -> bool {
        self.hashes.contains(&hash)
    }
}

/// The declarations of `roots` (weakest first, as [`crate::mod_packs::roots`] gives them).
pub fn declared_in(roots: &[(String, PathBuf)]) -> Declared {
    let mut parts = Vec::new();
    let mut vinyls = Vec::new();
    let mut unread = Vec::new();
    for (id, root) in roots.iter().rev() {
        if let Ok(text) = std::fs::read_to_string(root.join(FILE)) {
            match read_declarations(&text, id) {
                Ok(mut p) => parts.append(&mut p),
                Err(e) => {
                    log::warn!("mod pack {id}: {FILE} does not read: {e}");
                    unread.push((id.clone(), e));
                }
            }
        }
        if let Ok(text) = std::fs::read_to_string(root.join(super::addon_vinyls::FILE)) {
            match super::addon_vinyls::read_declarations(&text, id, root) {
                Ok(mut v) => vinyls.append(&mut v),
                Err(e) => {
                    log::warn!("mod pack {id}: {} does not read: {e}", super::addon_vinyls::FILE);
                    unread.push((id.clone(), e));
                }
            }
        }
    }
    let hashes = parts.iter().map(NewPart::hash).chain(vinyls.iter().map(|v| v.hash())).collect();
    Declared { parts, vinyls, unread, hashes }
}

/// The declarations of the mounted packs, read again when a pack or its file changes. Empty with no pack
/// declaring a part (and then nothing is read but the files' absence).
pub fn declared() -> Arc<Declared> {
    type Key = (Vec<(String, PathBuf)>, Vec<Option<String>>);
    let vinyl_file = super::addon_vinyls::FILE;
    static CACHE: Mutex<Option<(Key, Arc<Declared>)>> = Mutex::new(None);
    let roots = crate::mod_packs::roots();
    let texts: Vec<Option<String>> = roots
        .iter()
        .flat_map(|(_, r)| [std::fs::read_to_string(r.join(FILE)).ok(), std::fs::read_to_string(r.join(vinyl_file)).ok()])
        .collect();
    let key = (roots, texts);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, d)) = c.as_ref()
        && *k == key
    {
        return d.clone();
    }
    let d = Arc::new(if key.1.iter().any(Option::is_some) { declared_in(&key.0) } else { declared_in(&[]) });
    *c = Some((key, d.clone()));
    d
}

/// Whether `hash` is a part a mounted pack declares.
pub fn is_added(hash: u32) -> bool {
    declared().is_declared(hash)
}

/// Adds the mounted packs' parts to `db` (the game's, after the added cars' groups). With no pack declaring a
/// part nothing changes. The report is what is in force and what was left out.
pub fn extend_part_db(db: &mut PartDb) -> Applied {
    let d = declared();
    if d.is_empty() {
        return Applied::default();
    }
    let mut applied = apply(db, &d.parts);
    applied.vinyls = super::addon_vinyls::apply(db, &d.vinyls);
    applied
}

/// The parts a profile keeps in the sidecar for one car: fitted and owned (slot, hash).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// `career:<slot>` or `mycar:<id>`: where the car is kept.
    pub at: String,
    /// The car's name when saved: parts of another car in the place are not applied.
    pub car: String,
    pub installed: BTreeMap<u8, u32>,
    pub owned: BTreeSet<(u8, u32)>,
}

/// The entries a sidecar's text holds (`[[added_part]]` tables).
pub fn parse_entries(text: &str) -> Vec<Entry> {
    let Ok(t) = text.parse::<toml::Table>() else { return Vec::new() };
    let pairs = |v: Option<&toml::Value>| -> Vec<(u8, u32)> {
        v.and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| {
                let p = p.as_array()?;
                Some((u8::try_from(p.first()?.as_integer()?).ok()?, u32::try_from(p.get(1)?.as_integer()?).ok()?))
            })
            .collect()
    };
    t.get("added_part")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            Some(Entry {
                at: e.get("at")?.as_str()?.to_string(),
                car: e.get("car")?.as_str()?.to_string(),
                installed: pairs(e.get("installed")).into_iter().collect(),
                owned: pairs(e.get("owned")).into_iter().collect(),
            })
        })
        .collect()
}

/// The sidecar text of `entries` (empty for none).
pub fn entries_text(entries: &[Entry]) -> String {
    let q = |s: &str| serde_json::to_string(s).unwrap_or_default();
    let list =
        |v: &mut dyn Iterator<Item = (u8, u32)>| v.map(|(s, h)| format!("[{s}, {h}]")).collect::<Vec<_>>().join(", ");
    let mut t = String::new();
    for e in entries.iter().filter(|e| !e.installed.is_empty() || !e.owned.is_empty()) {
        t += &format!(
            "\n[[added_part]]\nat = {}\ncar = {}\ninstalled = [{}]\nowned = [{}]\n",
            q(&e.at),
            q(&e.car),
            list(&mut e.installed.iter().map(|(&s, &h)| (s, h))),
            list(&mut e.owned.iter().copied()),
        );
    }
    t
}

/// What a profile's sidecar entries become on a save: the entries of the profile as it is now (`now`), and of the
/// entries the sidecar held (`old`) the parts that are not a mounted pack's now (a pack switched off keeps its
/// parts in the sidecar), for the cars still in their place. `places` are the profile's cars as they are now
/// (where, car): an old entry whose car is no longer in its place (sold, or another car there) is dropped, so a car
/// of the same type bought there later starts without the parts.
pub fn merged(old: &[Entry], now: Vec<Entry>, declared: &Declared, places: &[(String, String)]) -> Vec<Entry> {
    let mut out = now;
    for o in old {
        if !places.iter().any(|(at, car)| *at == o.at && *car == o.car) {
            continue;
        }
        let keep_installed: BTreeMap<u8, u32> =
            o.installed.iter().filter(|&(_, &h)| !declared.is_declared(h)).map(|(&s, &h)| (s, h)).collect();
        let keep_owned: BTreeSet<(u8, u32)> =
            o.owned.iter().filter(|&&(_, h)| !declared.is_declared(h)).copied().collect();
        if keep_installed.is_empty() && keep_owned.is_empty() {
            continue;
        }
        match out.iter_mut().find(|e| e.at == o.at && e.car == o.car) {
            Some(e) => {
                for (s, h) in keep_installed {
                    e.installed.entry(s).or_insert(h);
                }
                e.owned.extend(keep_owned);
            }
            None => {
                out.push(Entry { at: o.at.clone(), car: o.car.clone(), installed: keep_installed, owned: keep_owned })
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "addon_parts/tests.rs"]
mod tests;
