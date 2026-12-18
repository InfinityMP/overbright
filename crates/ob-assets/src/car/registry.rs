//! The one registry of added cars (docs/modding/add-on-cars.md): every car a mod pack, an importer or a converter
//! adds next to the original 46, with its car type record, its type slot, its own parts and its preset rides, and
//! the list of names two sources both add (the clash list).
//!
//! What it keeps native, by construction:
//! * **Type slots are appended.** The original's 46 types keep indices 0–45. Index 46 (0x2E) is never given: the
//!   original's owned-part walk uses it for "no car" (0x503B2B), so added cars start at [`FIRST_ADDED_SLOT`] (47).
//! * **Records are copies.** An added car's record is the record of the car it is a copy of (as the game file holds
//!   it, no pack's overlay), with the new name (+0x00, +0x20), its file paths (+0x40, +0x60), its name hash (+0xD0)
//!   and its type slot (+0x840); the packs' record overlays for the new name then apply as for any car. An importer
//!   may give a whole record instead.
//! * **Parts go in a new group, after the last.** A car's own parts are the parts of its group `bin_hash(NAME)`
//!   (0x6101F0). An added car's group is appended after the last group and its parts after the last part, so no
//!   walk of an original car's slot changes and no part an existing save owns moves (the owned-part bit is the
//!   part's position in its slot's walk, 0x503B10).
//! * **Presets are appended** after the original's preset rides; a preset is found by its name's hash, so no
//!   original preset changes.
//!
//! Nothing here touches a native table or a native save: the 46 base types are what [`super::parse_car_types`],
//! [`super::car_type_records`] and the native save's writers read. Added types reach the game only through the
//! lists the game joins at display ([`super::added_car_types`]).
//!
//! # Writing into the registry
//!
//! The write API is small on purpose; packs, importers (#91) and converters (#95) all use it:
//! * [`Registry::new`]: the base set (the game's car type records, part database and preset records);
//! * [`Registry::add`]: one added car ([`NewCar`]): its type slot, or why it is left out. A name another source
//!   already added is a clash: the first source's car stays, the clash list names both.
//!
//! Everything else is read-only.

use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::part_data::{Part, PartDb};

use super::{CAR_TYPE_SIZE, NATIVE_CAR_TYPES};

/// The first type slot of an added car: after the 46 originals and the "no car" index 46 (0x2E).
pub const FIRST_ADDED_SLOT: usize = NATIVE_CAR_TYPES + 1;
/// The size of a preset ride record (GLOBALB 0x30220).
pub const PRESET_SIZE: usize = 0x338;
/// The longest car or preset name: the record's name field is 0x20 bytes, the last the terminator.
pub const NAME_MAX: usize = 31;

/// The range a 0–60 or 0–100 factor may have. The original's are 0.81 to 1.38; the range is ours: wide enough for
/// any car, and a time stays a time (never 0, which the dyno shows as "n/a").
pub const FACTOR_RANGE: std::ops::RangeInclusive<f32> = 0.1..=10.0;

/// An added car's own values for the program's tables keyed by car type (docs/modding/add-on-cars.md, "Engine sound
/// and 0–60 factors"). A value left out is the one of the car it is a copy of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tables {
    /// The original car whose engine sound it has (the switch 0x459240: the row of 0x7F2230 with the engine, shift
    /// and turbo records, and the skid class).
    pub engine: Option<String>,
    /// The 0–60 mph factor (0x7FC120): the dyno's time is the standing start's times this.
    pub zero_60_factor: Option<f32>,
    /// The 0–100 mph factor (0x7FC1D8).
    pub zero_100_factor: Option<f32>,
}

impl Tables {
    /// The values of one `[[added]]` entry of `cars/added.toml`; why they do not read.
    pub fn read(entry: &toml::Value) -> Result<Tables, String> {
        let engine = match entry.get("engine") {
            None => None,
            Some(v) => match v.as_str().map(str::trim) {
                Some(e) if !e.is_empty() => Some(e.to_string()),
                _ => return Err("`engine` is not a car's name".into()),
            },
        };
        let factor = |key: &str| match entry.get(key) {
            None => Ok(None),
            Some(v) => {
                let n = v.as_float().or_else(|| v.as_integer().map(|i| i as f64));
                check_factor(n.unwrap_or(f64::NAN) as f32).map(Some).map_err(|e| format!("`{key}` {e}"))
            }
        };
        Ok(Tables { engine, zero_60_factor: factor("zero_60_factor")?, zero_100_factor: factor("zero_100_factor")? })
    }

    /// The lines of the entry these values are; nothing for a value left out.
    pub fn write(&self) -> String {
        let mut out = String::new();
        if let Some(e) = &self.engine {
            out.push_str(&format!("engine = {e:?}\n"));
        }
        for (key, v) in [("zero_60_factor", self.zero_60_factor), ("zero_100_factor", self.zero_100_factor)] {
            if let Some(v) = v {
                out.push_str(&format!("{key} = {v:?}\n"));
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        *self == Tables::default()
    }
}

/// `v` as a 0–60 or 0–100 factor, or why it cannot be one.
pub fn check_factor(v: f32) -> Result<f32, String> {
    if FACTOR_RANGE.contains(&v) {
        Ok(v)
    } else {
        Err(format!("is a number from {} to {}", FACTOR_RANGE.start(), FACTOR_RANGE.end()))
    }
}

/// One added car as a source gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct NewCar {
    /// The car type name (`A`–`Z`, `0`–`9`, `_`, at most [`NAME_MAX`]).
    pub name: String,
    /// The car it is a copy of: a base car, or a car added before it. Its record (when `record` is None), its own
    /// parts and its slot overrides are copied.
    pub copy_of: String,
    /// The source that adds it: a pack's id, or an importer's name (clash list, log lines, Studio).
    pub source: String,
    /// A whole car type record (0x890 bytes) in place of the copy's; its name, paths, hash and slot fields are
    /// set by the registry all the same.
    pub record: Option<Vec<u8>>,
    /// Preset rides of the new car: each a copy of a preset ride (`copy_of`, any car's) under a new name, with the
    /// new car as its car.
    pub presets: Vec<NewPreset>,
    /// The career event whose win unlocks the car in the car lot (its name, as the career's event table spells it);
    /// None: offered from the start. Read by the career's lists, not by the registry.
    pub unlock: Option<String>,
    /// Its own engine sound and 0–60 factors.
    pub tables: Tables,
}

/// One preset ride an added car brings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPreset {
    pub name: String,
    pub copy_of: String,
}

/// An added car in the registry.
#[derive(Clone, Debug, PartialEq)]
pub struct AddedType {
    pub name: String,
    /// Its type index ([`FIRST_ADDED_SLOT`] on).
    pub slot: usize,
    pub copy_of: String,
    pub source: String,
    /// Its car type record before the packs' overlays.
    pub record: Vec<u8>,
    /// The base car its `copy_of` chain starts from: the program tables keyed by type index are read at it, for what
    /// `tables` does not give.
    pub base: String,
    /// The number of its own parts (its group's).
    pub parts: usize,
    /// The names of its preset rides.
    pub presets: Vec<String>,
    /// The career event whose win unlocks it in the car lot (None: offered from the start).
    pub unlock: Option<String>,
    /// Its own engine sound and 0–60 factors, those of an added car it is a copy of included; the engine as the game
    /// spells it, and only one the game has ([`Registry::engine_cars`]).
    pub tables: Tables,
    /// An `engine` the declaration names that the game does not have: the car keeps its base's sound.
    pub unknown_engine: Option<String>,
}

/// A name two or more sources add: the car of the first is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    pub name: String,
    /// The source whose car is used.
    pub kept: String,
    /// The sources whose car of this name is left out, in the order they came.
    pub left_out: Vec<String>,
}

/// A car left out, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub name: String,
    pub source: String,
    pub why: String,
}

/// An added car's group in the part database.
#[derive(Clone, Debug)]
struct Group {
    hash: u32,
    parts: Vec<Part>,
    overrides: Vec<(u32, u32, [u32; 2])>,
}

/// The registry: the base set it was made over, and what was added.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    base: Vec<(String, Vec<u8>)>,
    base_groups: Vec<u32>,
    base_overrides: Vec<(u32, u32, [u32; 2])>,
    base_presets: Vec<Vec<u8>>,
    /// Each base car's own parts (its group's, its exclusions applied), by its name hash.
    own_parts: std::collections::HashMap<u32, Vec<Part>>,
    added: Vec<AddedType>,
    groups: Vec<Group>,
    presets: Vec<Vec<u8>>,
    clashes: Vec<Clash>,
    refused: Vec<Refused>,
}

/// Whether `name` can name an added car or preset: 1 to [`NAME_MAX`] of `A`–`Z`, `0`–`9` and `_`.
pub fn valid_name(name: &str) -> bool {
    (1..=NAME_MAX).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// `text` into the 0x20-byte field at `at`, NUL-filled (cut to 31 bytes).
fn put_name(r: &mut [u8], at: usize, text: &str) {
    let f = &mut r[at..at + 0x20];
    f.fill(0);
    let n = text.len().min(0x1F);
    f[..n].copy_from_slice(&text.as_bytes()[..n]);
}

fn cstr(r: &[u8], at: usize) -> String {
    ob_asset_format::records::name_of(&r[at..])
}

impl Registry {
    /// A registry over the base set: the game's car type records as its file holds them (name, record; the 46 in
    /// type order), its part database (no added group) and its preset ride records.
    pub fn new(base: Vec<(String, Vec<u8>)>, db: &PartDb, presets: Vec<Vec<u8>>) -> Registry {
        let own = base.iter().map(|(n, _)| bin_hash(n)).map(|h| (h, db.own_parts(h))).collect();
        Registry {
            base,
            base_groups: db.groups.clone(),
            base_overrides: db.group_overrides.clone(),
            base_presets: presets,
            own_parts: own,
            ..Registry::default()
        }
    }

    /// Adds one car: its type slot, or why it is left out (also kept in [`Self::refused`] or [`Self::clashes`]).
    pub fn add(&mut self, car: NewCar) -> Result<usize, String> {
        let r = self.try_add(&car);
        if let Err(why) = &r {
            if !self.clashes.iter().any(|c| c.name == car.name && c.left_out.last() == Some(&car.source)) {
                self.refused.push(Refused { name: car.name.clone(), source: car.source.clone(), why: why.clone() });
            }
            log::warn!("added car {} of {} is not used: {why}", car.name, car.source);
        }
        r
    }

    fn try_add(&mut self, car: &NewCar) -> Result<usize, String> {
        let name = car.name.as_str();
        if !valid_name(name) {
            return Err(format!("{name:?} is not a car type name (A-Z, 0-9 and _, at most {NAME_MAX})"));
        }
        if self.base.iter().any(|(b, _)| b.eq_ignore_ascii_case(name)) {
            return Err(format!("{name} is a car the game has; an added car takes a new name"));
        }
        if let Some(a) = self.added.iter().find(|a| a.name == name) {
            if a.source == car.source {
                return Err(format!("{} adds {name} twice", car.source));
            }
            let kept = a.source.clone();
            match self.clashes.iter_mut().find(|c| c.name == name) {
                Some(c) => c.left_out.push(car.source.clone()),
                None => self.clashes.push(Clash {
                    name: name.into(),
                    kept: kept.clone(),
                    left_out: vec![car.source.clone()],
                }),
            }
            return Err(format!("{kept} adds a car of this name too and comes first"));
        }
        let hash = bin_hash(name);
        if self.base_groups.contains(&hash) || self.groups.iter().any(|g| g.hash == hash) {
            return Err(format!("the name's hash {hash:08X} is a part group the game has"));
        }
        if self.base_groups.len() + self.groups.len() > u8::MAX as usize {
            return Err("no free part group (the database holds at most 256)".into());
        }
        // The source: a base car's record and own parts, or an added car's.
        let (source_record, source_parts, source_hash, base, mut tables) =
            if let Some((n, r)) = self.base.iter().find(|(n, _)| *n == car.copy_of) {
                let h = bin_hash(n);
                (r.clone(), self.own_parts.get(&h).cloned().unwrap_or_default(), h, n.clone(), Tables::default())
            } else if let Some(a) = self.added.iter().find(|a| a.name == car.copy_of) {
                let h = bin_hash(&a.name);
                let parts = self.groups.iter().find(|g| g.hash == h).map(|g| g.parts.clone()).unwrap_or_default();
                (a.record.clone(), parts, h, a.base.clone(), a.tables.clone())
            } else {
                return Err(format!("there is no car {} to copy", car.copy_of));
            };
        let mut unknown_engine = None;
        if let Some(e) = &car.tables.engine {
            match self.engine_cars().into_iter().find(|b| b.eq_ignore_ascii_case(e)) {
                Some(b) => tables.engine = Some(b),
                None => {
                    log::warn!("added car {name} of {}: no car {e} with an engine sound; it keeps {base}'s", car.source);
                    unknown_engine = Some(e.clone());
                }
            }
        }
        tables.zero_60_factor = car.tables.zero_60_factor.or(tables.zero_60_factor);
        tables.zero_100_factor = car.tables.zero_100_factor.or(tables.zero_100_factor);
        let mut record = match &car.record {
            Some(r) if r.len() != CAR_TYPE_SIZE => {
                return Err(format!("the record is {} bytes, a car type record is {CAR_TYPE_SIZE}", r.len()));
            }
            Some(r) => r.clone(),
            None => source_record,
        };
        // Presets: each a copy of a preset of any car (base or added) by its name.
        let mut presets = Vec::new();
        for p in &car.presets {
            if !valid_name(&p.name) {
                return Err(format!("{:?} is not a preset name", p.name));
            }
            let taken = |r: &Vec<u8>| cstr(r, 0x28) == p.name;
            if self.base_presets.iter().any(taken) || self.presets.iter().any(taken) || presets.iter().any(taken) {
                return Err(format!("a preset ride {} is already there", p.name));
            }
            let Some(src) = self.base_presets.iter().chain(&self.presets).find(|r| cstr(r, 0x28) == p.copy_of) else {
                return Err(format!("there is no preset ride {} to copy", p.copy_of));
            };
            let mut r = src.clone();
            put_name(&mut r, 0x08, name);
            put_name(&mut r, 0x28, &p.name);
            presets.push(r);
        }
        let slot = FIRST_ADDED_SLOT + self.added.len();
        put_name(&mut record, 0x00, name);
        put_name(&mut record, 0x20, name);
        // The paths the original's car loader requests (0x63AF46); the field holds 31 bytes, so a long name's path
        // is cut. The clone finds a car's files by its name, not by this field.
        put_name(&mut record, 0x40, &format!("CARS\\{name}\\GEOMETRY.BIN"));
        put_name(&mut record, 0x60, &format!("CARS\\{name}\\GEOMETRY.LZC"));
        record[0xD0..0xD4].copy_from_slice(&hash.to_le_bytes());
        record[0x840..0x844].copy_from_slice(&(slot as u32).to_le_bytes());
        // The source's per-car slot overrides, for the new car (a group naming the source's own stands for the new
        // car's).
        let overrides: Vec<(u32, u32, [u32; 2])> = self
            .base_overrides
            .iter()
            .chain(self.groups.iter().flat_map(|g| &g.overrides))
            .filter(|(c, _, _)| *c == source_hash)
            .map(|&(_, s, g)| (hash, s, g.map(|x| if x == source_hash { hash } else { x })))
            .collect();
        self.groups.push(Group { hash, parts: source_parts.clone(), overrides });
        self.added.push(AddedType {
            name: name.into(),
            slot,
            copy_of: car.copy_of.clone(),
            source: car.source.clone(),
            record,
            base,
            parts: source_parts.len(),
            presets: car.presets.iter().map(|p| p.name.clone()).collect(),
            unlock: car.unlock.clone(),
            tables,
            unknown_engine,
        });
        self.presets.extend(presets);
        Ok(slot)
    }

    /// No car added (and nothing refused).
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.refused.is_empty() && self.clashes.is_empty()
    }

    /// The base car names, in type-index order.
    pub fn base_names(&self) -> Vec<String> {
        self.base.iter().map(|(n, _)| n.clone()).collect()
    }

    /// The base cars an added car can take its engine sound from, in type-index order: the racers. The original's
    /// switch 0x459240 has a case for each of them; the traffic types (record +0x844 = 2) fall to its default.
    pub fn engine_cars(&self) -> Vec<String> {
        let racer = |r: &[u8]| r.get(0x844..0x848).is_none_or(|k| k != 2u32.to_le_bytes());
        self.base.iter().filter(|(_, r)| racer(r)).map(|(n, _)| n.clone()).collect()
    }

    /// The added cars, in slot order.
    pub fn added(&self) -> &[AddedType] {
        &self.added
    }

    /// The added car `name`.
    pub fn get(&self, name: &str) -> Option<&AddedType> {
        self.added.iter().find(|a| a.name.eq_ignore_ascii_case(name))
    }

    /// Names more than one source adds.
    pub fn clashes(&self) -> &[Clash] {
        &self.clashes
    }

    /// Cars left out for any other reason.
    pub fn refused(&self) -> &[Refused] {
        &self.refused
    }

    /// The added cars' preset ride records (before the packs' overlays), in the order added.
    pub fn preset_records(&self) -> &[Vec<u8>] {
        &self.presets
    }

    /// Appends the added cars' groups to `db` (the base set's database), in slot order. Base groups, parts and
    /// overrides keep their indices.
    pub fn extend_part_db(&self, db: &mut PartDb) {
        for g in &self.groups {
            if db.append_group(g.hash, &g.parts, &g.overrides).is_none() {
                log::warn!("added cars: part group {:08X} not added (taken, or no free group)", g.hash);
            }
        }
    }
}

#[cfg(test)]
#[path = "registry/tests.rs"]
mod tests;
