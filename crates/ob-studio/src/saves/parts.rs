//! The game's parts as the save editor needs them: which parts a car takes in each part slot, what a car record's
//! slot value means, and which owned-part bit a part sets (docs/formats/saves-options.md, "Known fields").
//!
//! * A car record's slot holds the fitted part's hash (part +0x00): the writer 0x503950 copies the first dword of
//!   the ride's part in each slot, the reader 0x503880 looks the hash up with 0x61B990 among the parts of the slot's
//!   part type in the car's slot groups (any upgrade level, the group's exclusions applied) and fits what it finds;
//!   a value it does not find, or 0, leaves the slot empty (0x631D30 with no part, not the stock one).
//! * A career car's owned-part bits are the ones [`NativeContext::owned_bits`] computes (0x503B10: the part's
//!   place among its slot's parts, the set by slot or cost category). Several parts can share one bit; the game
//!   then owns them together (0x503D50 / 0x503DB0).

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::native_save as ns;
use ob_formats::formats::parts::{Part, PartDb};
use ob_menus::frontend::career::{CareerData, NativeContext};

use super::edit::{Field, Value};
use super::view::Place;

/// One part a car takes in a slot.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub hash: u32,
    /// Its name in the game's part table ("JORGEN", "STOCK", "BASE KIT00").
    pub name: String,
    /// The upgrade level (0 stock).
    pub level: u8,
}

/// Where a part's owned bit sits in a career slot's saved extra block: (byte offset, mask).
pub type Bit = (usize, u8);

/// The game's part tables, read from the player's game files.
pub struct Catalogue {
    ctx: NativeContext,
    /// Each car type's bin hash → the type's name in the part tables (PEUGOT, 240SX).
    types: HashMap<u32, String>,
    /// The car types a career slot can take, in the game's order: (bin hash, name in the part tables).
    swappable: Vec<(u32, String)>,
    /// The cars the game's own builder (0x516B90) makes, by type hash.
    built: HashMap<u32, ob_menus::frontend::career::NewCar>,
}

impl Catalogue {
    /// Read the part tables and the career data from the game at `root`.
    pub fn load(root: &Path) -> Result<Catalogue> {
        let data = CareerData::load(root).context("the career data")?;
        let ctx = NativeContext::new(root, &data);
        anyhow::ensure!(ctx.db.is_some(), "the part tables (GLOBAL/GLOBALB.BUN) did not load");
        let mut cat = Catalogue::from_context(ctx);
        let globalb = ob_core::game_fs::read(root, "GLOBAL/GLOBALB.BUN").context("GLOBAL/GLOBALB.BUN")?;
        let records = ob_assets::car::car_type_records(&globalb).context("the car types")?;
        let types = ob_assets::car::parse_car_types(&globalb).context("the car types")?;
        let excluded = ob_menus::frontend::career::lot_excluded(ob_core::region::get());
        for (i, t) in types.iter().enumerate() {
            if t.stock_car && !excluded.contains(&i) && cat.types.contains_key(&bin_hash(&t.name)) {
                let h = bin_hash(&t.name);
                cat.swappable.push((h, t.name.clone()));
                if let Some((_, r)) = records.iter().find(|(n, _)| *n == t.name) {
                    cat.built.insert(h, ob_menus::frontend::career::new_car(&t.name, r, &cat.ctx));
                }
            }
        }
        Ok(cat)
    }

    /// The car types a career slot can be changed to: the game's stock cars the car lot can offer (the lot's two
    /// regional exclusions left out; which cars the career has unlocked is not asked), as (type hash, type name).
    pub fn swappable(&self) -> &[(u32, String)] {
        &self.swappable
    }

    /// The car record the game's own builder makes for the stock car of `type_hash`, if it is one of
    /// [`Catalogue::swappable`].
    pub fn built(&self, type_hash: u32) -> Option<&ob_menus::frontend::career::NewCar> {
        self.built.get(&type_hash)
    }

    /// A swappable car named by text: its type name (`PEUGOT`) or hash (`0x…`), case ignored.
    pub fn lookup_car(&self, text: &str) -> Option<u32> {
        let t = text.trim();
        if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).and_then(|h| u32::from_str_radix(h, 16).ok()) {
            return self.swappable.iter().find(|c| c.0 == h).map(|c| c.0);
        }
        self.swappable.iter().find(|c| c.1.eq_ignore_ascii_case(t)).map(|c| c.0)
    }

    /// From a mapping context already built (its part tables loaded).
    pub fn from_context(ctx: NativeContext) -> Catalogue {
        let types = ctx.cars.clone();
        Catalogue { ctx, types, swappable: Vec::new(), built: HashMap::new() }
    }

    fn db(&self) -> &PartDb {
        self.ctx.db.as_ref().expect("checked in load")
    }

    /// The type names of every car the part tables know, sorted.
    pub fn type_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.types.values().cloned().collect();
        v.sort();
        v
    }

    /// The part tables' name of a car type (its bin hash), if the game has it.
    pub fn car(&self, type_hash: u32) -> Option<&str> {
        self.types.get(&type_hash).map(String::as_str)
    }

    fn entry(&self, p: &Part) -> Entry {
        let name = self
            .db()
            .string(u32::from(p.name))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("{:#010X}", p.hash));
        Entry { hash: p.hash, name, level: p.level }
    }

    /// Every part `car` takes in `slot`, in the order the game walks them (0x61B990's: the slot's first group, then
    /// its second), each hash once.
    pub fn parts(&self, type_hash: u32, slot: u8) -> Vec<Entry> {
        let Some(car) = self.car(type_hash) else { return vec![] };
        let mut seen = std::collections::HashSet::new();
        self.db()
            .slot_parts(car, usize::from(slot))
            .into_iter()
            .filter(|p| seen.insert(p.hash))
            .map(|p| self.entry(p))
            .collect()
    }

    /// The part a record value names for `car` in `slot`, as the game's reader 0x503880 finds it (0x61B990 with the
    /// hash, any level); `None` when the game would leave the slot empty.
    pub fn find(&self, type_hash: u32, slot: u8, value: u32) -> Option<Entry> {
        if value == 0 {
            return None;
        }
        let car = self.car(type_hash)?;
        self.db().find(car, usize::from(slot), Some(value), None).map(|p| self.entry(p))
    }

    /// The stock part of `car` in `slot` (the first of level 0), if the slot has one.
    pub fn stock(&self, type_hash: u32, slot: u8) -> Option<Entry> {
        let car = self.car(type_hash)?;
        self.db().stock(car, usize::from(slot)).map(|p| self.entry(p))
    }

    /// The slots in which `car` can take more than one part (what an edit can change).
    pub fn slots(&self, type_hash: u32) -> Vec<u8> {
        (0..ns::PART_SLOTS as u8).filter(|&k| self.parts(type_hash, k).len() > 1).collect()
    }

    /// Whether `value` is a value the game's own records hold in `slot` of `car`: a part the reader finds, or 0
    /// in a slot without a stock part (the game's records keep such slots empty).
    pub fn accepts(&self, type_hash: u32, slot: u8, value: u32) -> bool {
        if value == 0 {
            return self.stock(type_hash, slot).is_none();
        }
        self.find(type_hash, slot, value).is_some()
    }

    /// The owned bit of part `hash` in `slot` of a career car of type `car` (none in the slots the game keeps no
    /// bit for: 0x3F, 0x44..0x47, 0x49, and for a part the car does not take).
    pub fn owned_bit(&self, type_hash: u32, slot: u8, hash: u32) -> Option<Bit> {
        let car = self.car(type_hash)?;
        self.ctx.owned_bits(car).iter().find(|b| b.0 == slot && b.1 == hash).map(|b| (b.2, b.3))
    }

    /// The parts of `car` (in any slot) that share `bit`: owning one owns them all in the game.
    pub fn sharing(&self, type_hash: u32, bit: Bit) -> Vec<(u8, u32)> {
        let Some(car) = self.car(type_hash) else { return vec![] };
        self.ctx.owned_bits(car).iter().filter(|b| (b.2, b.3) == bit).map(|b| (b.0, b.1)).collect()
    }

    /// A part named by text in `slot` of `car`: its hash (`0x…`) or its name, case ignored.
    pub fn lookup(&self, type_hash: u32, slot: u8, text: &str) -> Option<Entry> {
        let t = text.trim();
        let parts = self.parts(type_hash, slot);
        if let Some(h) =
            t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).and_then(|h| u32::from_str_radix(h, 16).ok())
        {
            return parts.into_iter().find(|e| e.hash == h);
        }
        parts.into_iter().find(|e| e.name.eq_ignore_ascii_case(t))
    }
}

/// `slot.N.own.SLOT.PART` (an owned part by slot and name or hash) as the owned bit it sets, and a part field's
/// value given as a part name (the command line's and the window's typed fields).
pub fn resolve(field: &str, value: &str, base: &ns::NativeSave, parts: &Catalogue) -> Result<(Field, Value)> {
    let bits: Vec<&str> = field.split('.').collect();
    if let ["slot", n, "own", slot, part] = bits.as_slice() {
        let n: u8 = n
            .parse()
            .ok()
            .filter(|n| (1..=5).contains(n))
            .ok_or_else(|| anyhow::anyhow!("`{field}`: slot is 1 to 5"))?;
        let slot = parse_slot(slot).ok_or_else(|| anyhow::anyhow!("`{field}`: {slot} is not a part slot"))?;
        let car = base.u32(Place::Career(n - 1).record(base) + ns::REC_CAR);
        let e = parts
            .lookup(car, slot, part)
            .ok_or_else(|| anyhow::anyhow!("career {n} takes no part `{part}` in slot {slot:#04X} (`saves parts`)"))?;
        let (at, mask) = parts
            .owned_bit(car, slot, e.hash)
            .ok_or_else(|| anyhow::anyhow!("the game keeps no owned bit for {} in slot {slot:#04X}", e.name))?;
        let f = Field::Owned(n - 1, at as u16, mask);
        return Ok((f, f.parse_value(value)?));
    }
    let f = Field::parse(field)?;
    if let Field::Car(_) = f {
        let h = parts.lookup_car(value).ok_or_else(|| anyhow::anyhow!("`{value}` is not a car a slot can take (`saves cars`)"))?;
        return Ok((f, Value::U(h)));
    }
    if let Field::Part(p, k) = f
        && let Err(e) = f.parse_value(value)
    {
        let car = base.u32(p.record(base) + ns::REC_CAR);
        let found = parts.lookup(car, k, value).ok_or(e)?;
        return Ok((f, Value::U(found.hash)));
    }
    Ok((f, f.parse_value(value)?))
}

pub fn parse_slot(t: &str) -> Option<u8> {
    let v = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16).ok()?,
        None => t.parse().ok()?,
    };
    (v < ns::PART_SLOTS as u32).then_some(v as u8)
}

/// A part slot's name for people: its part type's name from the game's table (0x80333C by the slot's type,
/// 0x802960) in plain words, "Hood", "Front bumper", with the slot's number among the slots of that type when
/// several share it ("Vinyl 2", "Paint 3").
pub fn slot_name(slot: u8) -> String {
    use ob_formats::exe_tables::constants::frontend::{PART_TYPE_NAMES, SLOT_TYPES};
    let Some(&ty) = SLOT_TYPES.get(usize::from(slot)) else { return format!("Slot {slot}") };
    let raw = PART_TYPE_NAMES.get(usize::from(ty)).copied().unwrap_or("PART");
    let mut words = raw.replace('_', " ").to_ascii_lowercase();
    if let Some(c) = words.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    let same: Vec<usize> = (0..SLOT_TYPES.len()).filter(|&k| SLOT_TYPES[k] == ty).collect();
    if same.len() > 1 {
        let n = same.iter().position(|&k| k == usize::from(slot)).unwrap_or(0) + 1;
        words.push_str(&format!(" {n}"));
    }
    words
}
