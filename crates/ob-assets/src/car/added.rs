//! The added cars of the mounted mod packs, through the one [`Registry`] (docs/modding/add-on-cars.md).
//!
//! A pack declares its cars in `cars/added.toml` (the file Studio's Cars workspace writes):
//!
//! ```toml
//! [[added]]
//! name = "OBTEST"          # the new car type
//! copy_of = "PEUGOT"       # the car whose record, parts and slot overrides it starts from
//! unlock = "S2_CIRCUIT_3"  # optional: the career event whose win offers it in the car lot (default: from the start)
//! engine = "RX7"           # optional: the original car whose engine sound it has (default: copy_of's)
//! zero_60_factor = 0.95    # optional: its 0–60 and 0–100 mph factors (default: copy_of's)
//! zero_100_factor = 1.1
//!
//! [[added.preset]]         # optional: preset rides of the new car, each a copy of a preset ride
//! name = "OBTEST_STREET"
//! copy_of = "DDAY_PLAYER_CAR"
//! ```
//!
//! and brings its files as a car unit in `cars/<NAME>/` (read by [`ob_core::game_fs::mount_added`]). Its values are
//! changed like any car's, by the pack's `records/car.toml` overlay under the new name.
//!
//! No pack with a `cars/added.toml`: the registry is empty, nothing of the game's files is read for it, and every
//! list, record and part database is the original's.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use ob_formats::formats::bundle;
use ob_formats::formats::parts::PartDb;

use super::registry::{NewCar, NewPreset, Registry, Tables};
use super::{CAR_TYPE_SIZE, CAR_TYPES, CarType};

/// Where a pack declares its added cars.
pub const FILE: &str = "cars/added.toml";

/// The declarations of one `cars/added.toml` (`source`: the pack's id). A file that does not read is the reason.
pub fn read_declarations(text: &str, source: &str) -> Result<Vec<NewCar>, String> {
    let t: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
    let Some(list) = t.get("added") else { return Ok(Vec::new()) };
    let list = list.as_array().ok_or("`added` is not a list")?;
    let s = |e: &toml::Value, k: &str| e.get(k).and_then(toml::Value::as_str).map(str::to_string);
    let mut out = Vec::new();
    for (i, e) in list.iter().enumerate() {
        let name = s(e, "name").ok_or(format!("added car {}: no `name`", i + 1))?;
        let copy_of = s(e, "copy_of").ok_or(format!("added car {name}: no `copy_of`"))?;
        let mut presets = Vec::new();
        if let Some(p) = e.get("preset") {
            for p in p.as_array().ok_or(format!("added car {name}: `preset` is not a list"))? {
                let pn = s(p, "name").ok_or(format!("added car {name}: a preset without `name`"))?;
                let pc = s(p, "copy_of").ok_or(format!("added car {name}: preset {pn} without `copy_of`"))?;
                presets.push(NewPreset { name: pn, copy_of: pc });
            }
        }
        let unlock = match e.get("unlock") {
            None => None,
            Some(v) => match v.as_str().map(str::trim) {
                Some(u) if !u.is_empty() => Some(u.to_string()),
                _ => return Err(format!("added car {name}: `unlock` is not a career event's name")),
            },
        };
        let tables = Tables::read(e).map_err(|why| format!("added car {name}: {why}"))?;
        out.push(NewCar { name, copy_of, source: source.to_string(), record: None, presets, unlock, tables });
    }
    Ok(out)
}

/// The preset ride records of GLOBALB (chunk 0x30220) as the file holds them.
pub fn preset_records_original(globalb: &[u8]) -> Vec<Vec<u8>> {
    bundle::chunks(globalb, 0)
        .find(|c| c.id == 0x30220)
        .map(|c| c.body.chunks_exact(super::registry::PRESET_SIZE).map(<[u8]>::to_vec).collect())
        .unwrap_or_default()
}

/// The registry of the packs `roots` (weakest first, as [`crate::mod_packs::roots`] gives them) over the game's
/// GLOBALB: the strongest pack's cars come first, so of two packs adding one name the stronger keeps it, as the
/// car unit loader does.
pub fn build(globalb: &[u8], roots: &[(String, PathBuf)]) -> Registry {
    let decls: Vec<(String, Result<Vec<NewCar>, String>)> = roots
        .iter()
        .rev()
        .filter_map(|(id, root)| {
            let text = std::fs::read_to_string(root.join(FILE)).ok()?;
            Some((id.clone(), read_declarations(&text, id)))
        })
        .collect();
    if decls.is_empty() {
        return Registry::default();
    }
    let base = super::car_type_records_original(globalb).unwrap_or_default();
    let db = match PartDb::load(globalb) {
        Ok(db) => db,
        Err(e) => {
            log::warn!("added cars: the part database does not read ({e:#}); no car is added");
            return Registry::default();
        }
    };
    let mut reg = Registry::new(base, &db, preset_records_original(globalb));
    for (id, d) in decls {
        match d {
            Ok(cars) => {
                for c in cars {
                    let _ = reg.add(c);
                }
            }
            Err(e) => log::warn!("mod pack {id}: {FILE} does not read: {e}"),
        }
    }
    reg
}

/// The registry of the mounted packs, made again when they change. Empty with no pack declaring a car.
pub fn registry() -> Arc<Registry> {
    // Keyed by the packs, the game and the declarations' text (a pack's file edited between two mounts of the same
    // packs makes it again). No pack mounted: nothing is read.
    type Key = (Vec<(String, PathBuf)>, PathBuf, Vec<Option<String>>);
    static CACHE: Mutex<Option<(Key, Arc<Registry>)>> = Mutex::new(None);
    let roots = crate::mod_packs::roots();
    let texts: Vec<Option<String>> = roots.iter().map(|(_, r)| std::fs::read_to_string(r.join(FILE)).ok()).collect();
    let key = (roots, ob_core::game_root(), texts);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, reg)) = c.as_ref()
        && *k == key
    {
        return reg.clone();
    }
    let (roots, game, _) = &key;
    let reg = if key.2.iter().any(Option::is_some) {
        match super::shared_file(&ob_core::game_fs::path(game, "GLOBAL/GLOBALB.BUN")) {
            Ok(g) => build(&g, roots),
            Err(e) => {
                log::warn!("added cars: GLOBALB.BUN does not read ({e}); no car is added");
                Registry::default()
            }
        }
    } else {
        Registry::default()
    };
    let reg = Arc::new(reg);
    *c = Some((key, reg.clone()));
    reg
}

/// Whether the car unit of `name` is mounted (its files can be loaded).
pub fn has_unit(name: &str) -> bool {
    ob_core::game_fs::added_names().iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// Whether `name` is an added car in force (declared and with its unit).
pub fn is_added(name: &str) -> bool {
    registry().get(name).is_some() && has_unit(name)
}

/// The added car `name`'s type slot and record as the game reads it (the packs' overlays applied).
pub fn added_record(name: &str) -> Option<(usize, Vec<u8>)> {
    let reg = registry();
    let a = reg.get(name)?;
    let mut r = a.record.clone();
    super::apply_overlays(&mut r);
    Some((a.slot, r))
}

/// The added cars the game can load (declared and with a unit), as [`super::parse_car_types`] reads a car: the
/// lists that offer them join these after the 46 base types. Empty with no added car.
pub fn added_car_types() -> Vec<CarType> {
    let reg = registry();
    reg.added()
        .iter()
        .filter(|a| has_unit(&a.name))
        .filter_map(|a| {
            let (slot, mut r) = added_record(&a.name)?;
            debug_assert_eq!(r.len(), CAR_TYPE_SIZE);
            crate::performance::upgrade(&mut r, &[], &|_| false);
            Some(super::car_type(&r, slot))
        })
        .collect()
}

/// The part database for drawing and dressing cars: the base set's, with the added cars' groups after the last
/// (base groups and parts keep their indices) and the packs' add-on parts after those. The native save's owned bits are computed on the base set's alone
/// ([`PartDb::load`]).
pub fn part_db(globalb: &[u8]) -> Result<PartDb> {
    let mut db = PartDb::load(globalb)?;
    let reg = registry();
    if !reg.added().is_empty() {
        reg.extend_part_db(&mut db);
    }
    // The packs' add-on parts, last in their walks (docs/modding/add-on-parts.md); none with no pack declaring one.
    super::addon_parts::extend_part_db(&mut db);
    Ok(db)
}

/// A base car type's index and record by name, as GLOBALB holds it.
fn base_record(globalb: &[u8], name: &str) -> Option<(usize, Vec<u8>)> {
    let chunk = bundle::chunks(globalb, 0).find(|c| c.id == CAR_TYPES)?;
    chunk
        .payload()
        .chunks_exact(CAR_TYPE_SIZE)
        .enumerate()
        .find(|(_, r)| bundle::read_cstr(r, 0, 0x20) == name)
        .map(|(i, r)| (i, r.to_vec()))
}

/// The record of the car type `name` and its type index, before upgrades: a base type's from GLOBALB, else an added
/// car's from the registry; the packs' overlays applied in both cases.
pub fn find_record(globalb: &[u8], name: &str) -> Option<(usize, Vec<u8>)> {
    if let Some((i, mut r)) = base_record(globalb, name) {
        super::apply_overlays(&mut r);
        return Some((i, r));
    }
    added_record(name).filter(|_| has_unit(name))
}

/// The type index the program's index-keyed tables (cars.md §5) are read at for the car type `type_index`: itself for a
/// base type, the base car its copy chain starts from for an added one. An index the registry does not know is returned
/// as it is. The engine sound and the 0–60 factors can be the car's own: [`sound_index_of`], [`own_factors`].
pub fn table_index(type_index: usize) -> usize {
    if type_index < super::NATIVE_CAR_TYPES {
        return type_index;
    }
    let reg = registry();
    reg.added()
        .iter()
        .find(|a| a.slot == type_index)
        .and_then(|a| reg.base_names().iter().position(|n| *n == a.base))
        .unwrap_or(type_index)
}

/// The type index the engine sound tables (the switch 0x459240 and what it selects) are read at for the car type
/// `type_index`: itself for a base type; for an added one the car its `engine` names, else its base car.
pub fn sound_index_of(type_index: usize) -> usize {
    if type_index < super::NATIVE_CAR_TYPES {
        return type_index;
    }
    let reg = registry();
    reg.added()
        .iter()
        .find(|a| a.slot == type_index)
        .and_then(|a| {
            let car = a.tables.engine.as_ref().unwrap_or(&a.base);
            reg.base_names().iter().position(|n| n == car)
        })
        .unwrap_or(type_index)
}

/// The 0–60 and 0–100 mph factors the added car of type `type_index` has of its own; None for a factor that is its
/// base car's, and for a base type.
pub fn own_factors(type_index: usize) -> [Option<f32>; 2] {
    if type_index < super::NATIVE_CAR_TYPES {
        return [None; 2];
    }
    let reg = registry();
    reg.added()
        .iter()
        .find(|a| a.slot == type_index)
        .map_or([None; 2], |a| [a.tables.zero_60_factor, a.tables.zero_100_factor])
}
