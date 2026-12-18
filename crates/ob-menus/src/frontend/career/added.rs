//! Career cars added by mod packs (docs/modding/add-on-cars.md): an added car is bought, driven and kept in a career
//! slot like an original car, but the profile file (the original's own format) never names it.
//!
//! The original knows exactly 46 car types, and a save that names another loads and then crashes on first use
//! (Career → Resume Career faults at 0x50388F: Career_LoadRide 0x503880 reads the record the name lookup 0x610140
//! did not find; traced, and observed under Wine). So while a slot holds an added car:
//!
//! - the profile file's slot holds a **stand-in**: the original car the added car's copy chain starts from, written
//!   as a new stock car (the record a car lot purchase writes);
//! - the save sidecar (`mod_packs::sidecar`, Overbright's own file beside the profiles' folder) records the added
//!   car, its parts and upgrades, and a digest of the stand-in slot's bytes as written;
//! - a load puts the added car back in its slot when its pack is on and the slot's bytes are still the ones written.
//!   With the pack off the slot holds the stand-in; a slot changed since (by the original game, or by a session
//!   without the pack) keeps what it holds now, and the record is dropped at the next save.

use super::*;
use ob_assets::mod_packs::sidecar::{Car, slot_check};
use ob_formats::formats::native_save::{NativeSave, SLOT_LEN};

impl NativeContext {
    /// Whether the profile file may name the car type `car`: one of the original's.
    pub fn knows_car(&self, car: &str) -> bool {
        self.cars.get(&bin_hash(car)).is_some_and(|n| n == car)
    }
}

/// The original car the profile file's slot holds while it holds the added car `car`: the car its copy chain starts
/// from (a copy of the 206 stands in as the 206). None when no mounted pack declares `car`.
pub fn stand_in(car: &str, ctx: &NativeContext) -> Option<String> {
    let reg = ob_assets::car::added::registry();
    let base = reg.get(car)?.base.clone();
    ctx.knows_car(&base).then_some(base)
}

/// The digest of career slot `i`'s bytes in `s`.
fn slot_digest(s: &NativeSave, i: usize) -> u64 {
    let o = s.slot(i);
    slot_check(&s.payload[o..o + SLOT_LEN])
}

impl Profile {
    /// Whether any car of the profile is one the profile file may not name.
    fn names_other_cars(&self, ctx: &NativeContext) -> bool {
        let other = |c: &str| !c.is_empty() && !ctx.knows_car(c);
        (0..self.slots.len()).any(|i| self.stashed_car(i).is_some_and(|c| other(&c)))
            || self.my_cars.iter().flatten().any(|m| other(&m.car))
            || self.menu_car.as_ref().is_some_and(|(c, _)| other(c))
    }

    /// The profile as the profile file holds it: every career slot with an added car holds its stand-in as a new
    /// stock car ([`stand_in`]); a slot whose stand-in is not known keeps the file's slot as it is. A My Cars record
    /// or the main menu's car naming an added car keeps the file's (neither can be made with one: Customize is not
    /// offered for it). The profile itself, without a copy, when it names only original cars.
    pub fn native_view(&self, ctx: &NativeContext) -> std::borrow::Cow<'_, Profile> {
        if !self.names_other_cars(ctx) {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut p = self.clone();
        p.stash();
        for s in &mut p.slots {
            let Some(car) = s.car.clone().filter(|c| !ctx.knows_car(c)) else { continue };
            *s = match stand_in(&car, ctx) {
                Some(native) => CarSlot {
                    unlocked: s.unlocked,
                    car: Some(native),
                    spent: s.spent,
                    fresh: true,
                    ..CarSlot::default()
                },
                None => CarSlot { unlocked: s.unlocked, opaque: true, ..CarSlot::default() },
            };
        }
        p.load_slot(p.slot);
        for m in p.my_cars.iter_mut().flatten() {
            if !m.car.is_empty() && !ctx.knows_car(&m.car) {
                m.car.clear();
            }
        }
        if p.menu_car.as_ref().is_some_and(|(c, _)| !ctx.knows_car(c)) {
            p.menu_car = None;
            p.menu_car_id = None;
        }
        std::borrow::Cow::Owned(p)
    }

    /// The sidecar's records of the slots holding an added car, after `written` (the payload this profile was just
    /// written as): one for each slot with an added car now, and each of `kept` (the records the profile was loaded
    /// with) whose car is not in force and whose slot is still the bytes it recorded.
    pub fn added_slots(&self, written: &NativeSave, ctx: &NativeContext, kept: &[Car]) -> Vec<Car> {
        let mut out = Vec::new();
        for i in 0..self.slots.len().min(5) {
            let Some(cs) = self.stashed_slot(i) else { continue };
            let Some(car) = cs.car.as_ref().filter(|c| !ctx.knows_car(c)) else { continue };
            let Some(native) = stand_in(car, ctx) else { continue };
            out.push(Car {
                slot: i,
                name: car.clone(),
                native,
                check: slot_digest(written, i),
                check_before: None,
                installed: cs.installed.iter().map(|(&k, &h)| (k, h)).collect(),
                owned: cs.owned.iter().copied().collect(),
                perf: cs.perf.iter().copied().collect(),
                perf_owned: cs.perf_owned.iter().copied().collect(),
                perf_uniques: cs.perf_uniques.iter().copied().collect(),
                brands: cs.brands.clone(),
                spent: cs.spent,
                levels: cs.record_levels.map(|l| l.map(f32::to_bits)),
                tuning: cs.tuning.iter().map(|t| t.0.to_vec()).collect(),
            });
        }
        for c in kept {
            if c.slot < self.slots.len().min(5)
                && !out.iter().any(|o| o.slot == c.slot)
                && c.matches(slot_digest(written, c.slot))
            {
                // Recorded against the slot as written now.
                out.push(Car { check: slot_digest(written, c.slot), check_before: None, ..c.clone() });
            }
        }
        out.sort_by_key(|c| c.slot);
        out
    }

    /// Put the added cars of `cars` (the sidecar's records) back in their slots of this profile, read from `save`:
    /// each one whose car is in force (its pack on, declared and with its unit) and whose slot holds the bytes it
    /// recorded ([`Car::matches`]: as written, or as before a save whose profile write failed). Every other slot
    /// keeps what the profile file holds.
    pub fn apply_added(&mut self, cars: &[Car], save: &NativeSave) {
        for c in cars {
            if c.slot >= self.slots.len().min(5)
                || !ob_assets::car::added::is_added(&c.name)
                || !c.matches(slot_digest(save, c.slot))
            {
                continue;
            }
            self.stash();
            let mut tuning: [ob_assets::tuning::Settings; TUNING_MODES] = Default::default();
            for (t, b) in tuning.iter_mut().zip(&c.tuning) {
                if b.len() == t.0.len() {
                    t.0.copy_from_slice(b);
                }
            }
            let s = &mut self.slots[c.slot];
            *s = CarSlot {
                unlocked: s.unlocked,
                car: Some(c.name.clone()),
                installed: c.installed.iter().copied().collect(),
                owned: c.owned.iter().copied().collect(),
                perf: c.perf.iter().copied().collect(),
                perf_owned: c.perf_owned.iter().copied().collect(),
                perf_uniques: c.perf_uniques.iter().copied().collect(),
                brands: c.brands.clone(),
                tuning,
                spent: c.spent,
                record_levels: c.levels.map(|l| l.map(f32::from_bits)),
                opaque: false,
                fresh: false,
            };
            self.load_slot(self.slot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_asset_format::modpack;

    /// The test car's pack (`sample_unit`, placeholder geometry of our own), a copy of the 206, switched on or off.
    fn pack(on: bool) {
        let mods = ob_assets::mod_packs::mods_dir();
        let dir = mods.join("obtest-career");
        if !dir.is_dir() {
            std::fs::create_dir_all(dir.join("cars")).unwrap();
            std::fs::write(
                dir.join("pack.toml"),
                "format = 2\nkind = \"mod\"\nid = \"obtest-career\"\nname = \"Test car\"\nversion = \"1.0.0\"\nauthors = [\"Test\"]\n\
                 licence = \"CC0-1.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"cars\"]\n",
            )
            .unwrap();
            ob_assets::car::sample_unit::write(&dir.join("cars/OBTEST"), "OBTEST").unwrap();
            std::fs::write(
                dir.join(ob_assets::car::added::FILE),
                "[[added]]\nname = \"OBTEST\"\ncopy_of = \"PEUGOT\"\n",
            )
            .unwrap();
        }
        modpack::set_enabled(&mods, "obtest-career", on).unwrap();
        ob_assets::mod_packs::mount(&[]);
        assert_eq!(ob_assets::car::added::is_added("OBTEST"), on);
    }

    /// The profile as a load from disk makes it.
    fn load(name: &str) -> Profile {
        crate::frontend::profiles::clear_current();
        crate::frontend::profiles::load(name).unwrap();
        Profile::load().unwrap()
    }

    fn file(name: &str) -> Vec<u8> {
        crate::frontend::profiles::read(name).unwrap().to_bytes()
    }

    fn has(hay: &[u8], needle: &[u8]) -> bool {
        hay.windows(needle.len()).any(|w| w == needle)
    }

    /// An added car bought in the car lot is driven and kept across a save and a load; the profile file never names
    /// it (its slot holds the 206 it is a copy of, as a new stock car, the record a lot purchase of the 206 writes);
    /// with its pack off the save loads with the 206 in that slot, and with the pack on again the car is back. A slot
    /// changed while the pack was off keeps its change, and the record of the added car goes.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn an_added_car_is_kept_beside_the_profile_and_never_in_it() {
        let _packs = ob_assets::mod_packs::test_lock();
        let home = crate::frontend::profiles::sandbox::enter(
            &std::env::temp_dir().join(format!("ob-added-career-{}", std::process::id())),
        );
        let root = crate::testkit::game_root();
        let data = CareerData::load(&root).unwrap();
        NativeContext::init(&root, &data);
        let ctx = NativeContext::get().unwrap();
        let g = ob_core::game_fs::read(&root, "GLOBAL/GLOBALB.BUN").unwrap();
        let mut types = ob_assets::car::parse_car_types(&g).unwrap();
        pack(true);
        types.extend(ob_assets::car::added::added_car_types());

        let mut p = Profile::new("ADDCAR");
        p.skip_intro(&data, &root, "FOCUS", &mut ob_core::game_rng::GameRng::seeded(1));
        // The lot offers it after the original's cars.
        let lot = p.lot_cars(&data, &types);
        assert_eq!(types[*lot.last().unwrap()].name, "OBTEST");
        // Bought (the lot's trade-in), with a part and an upgrade of its own.
        let slot = p.slot;
        p.take_stock_car(slot, "OBTEST");
        p.perf.insert(3);
        p.installed.insert(0x1D, 0x1234_5678);
        p.spent = 777;
        let mine = (p.car.clone(), p.installed.clone(), p.perf.clone(), p.spent);
        p.save().unwrap();
        let bytes = file("ADDCAR");
        let ob = bin_hash("OBTEST").to_le_bytes();
        assert!(!has(&bytes, &ob) && !has(&bytes, b"OBTEST"), "the profile file names the added car");
        // The same file as a profile that bought the 206 there (the stand-in, a new stock car).
        let mut q = p.clone();
        q.take_stock_car(slot, "PEUGOT");
        q.spent = 777;
        let base = crate::frontend::career::fresh_save("ADDCAR");
        let native = q.to_native(&base, ctx);
        let o = native.slot(slot);
        let written = ob_formats::formats::native_save::NativeSave::parse(&bytes).unwrap();
        assert_eq!(written.payload[o..o + SLOT_LEN], native.payload[o..o + SLOT_LEN], "the stand-in slot");
        let sidecar = ob_assets::mod_packs::sidecar::read_cars("ADDCAR");
        assert_eq!(sidecar.len(), 1);
        assert_eq!((sidecar[0].slot, sidecar[0].name.as_str(), sidecar[0].native.as_str()), (slot, "OBTEST", "PEUGOT"));

        // Loaded again: the added car with its parts.
        let l = load("ADDCAR");
        assert_eq!((l.car.clone(), l.installed.clone(), l.perf.clone(), l.spent), mine);
        // A commit and Profile::load (Resume) keep it too.
        l.commit().unwrap();
        assert_eq!(Profile::load().unwrap().car, "OBTEST");

        // The pack off: the save loads, with the 206 in that slot; a save now keeps the record.
        pack(false);
        let l = load("ADDCAR");
        assert_eq!((l.slot, l.car.as_str()), (slot, "PEUGOT"));
        assert!(!l.installed.contains_key(&0x1D) && l.perf.is_empty(), "a stock 206");
        l.save().unwrap();
        assert_eq!(file("ADDCAR"), bytes, "the profile is as it was");
        assert_eq!(ob_assets::mod_packs::sidecar::read_cars("ADDCAR"), sidecar, "nothing deleted");
        // On again: the added car is back.
        pack(true);
        assert_eq!(load("ADDCAR").car, "OBTEST");

        // Off, and the 206 changed: on again, the slot keeps the 206 and the record goes at the next save.
        pack(false);
        let mut l = load("ADDCAR");
        l.perf.insert(5);
        l.save().unwrap();
        assert!(ob_assets::mod_packs::sidecar::read_cars("ADDCAR").is_empty());
        pack(true);
        let l = load("ADDCAR");
        assert_eq!(l.car, "PEUGOT");
        assert!(l.perf.contains(&5));

        pack(false);
        let _ = std::fs::remove_file(ob_assets::mod_packs::mods_dir().join(modpack::ORDER_FILE));
        ob_assets::mod_packs::mount(&[]);
        let _ = home;
    }

    /// An added car whose declaration names a career event (`unlock`): the car lot and Quick Race hold it back until
    /// the profile has won that event, an event the career lacks keeps it locked, and with no `unlock` (or no pack)
    /// the lists are what they were. The original's cars never change.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn an_added_car_with_an_unlock_waits_for_its_event() {
        let _packs = ob_assets::mod_packs::test_lock();
        let _home = crate::frontend::profiles::sandbox::enter(
            &std::env::temp_dir().join(format!("ob-added-unlock-{}", std::process::id())),
        );
        let root = crate::testkit::game_root();
        let data = CareerData::load(&root).unwrap();
        let g = ob_core::game_fs::read(&root, "GLOBAL/GLOBALB.BUN").unwrap();
        let base = ob_assets::car::parse_car_types(&g).unwrap();
        let event = data.events.iter().find(|e| !e.name.is_empty() && e.category == crate::frontend::career::Category::Normal).unwrap();
        let declare = |extra: &str| {
            pack(true);
            let file = ob_assets::mod_packs::mods_dir().join("obtest-career").join(ob_assets::car::added::FILE);
            std::fs::write(&file, format!("[[added]]\nname = \"OBTEST\"\ncopy_of = \"PEUGOT\"\n{extra}")).unwrap();
            ob_assets::mod_packs::mount(&[]);
            let mut types = base.clone();
            types.extend(ob_assets::car::added::added_car_types());
            types
        };
        let offered = |p: &Profile, types: &[ob_assets::car::CarType]| {
            let has = |v: Vec<usize>| v.iter().any(|&i| types[i].name == "OBTEST");
            (has(p.lot_cars(&data, types)), has(p.quick_race_cars(&data, types)))
        };
        let mut p = Profile::new("UNLOCK");

        // No unlock: offered from the start, in both lists.
        let types = declare("");
        assert_eq!(offered(&p, &types), (true, true));
        let native_lot = p.lot_cars(&data, &base);

        // An unlock: held back until its event is won (the name is matched without regard to case).
        let types = declare(&format!("unlock = {:?}\n", event.name.to_lowercase()));
        assert_eq!(offered(&p, &types), (false, false));
        assert_eq!(p.lot_cars(&data, &types), native_lot, "the original's lot is unchanged");
        p.completed.insert(event.index);
        assert_eq!(offered(&p, &types), (true, true));

        // An event the career does not have: locked for good (and Studio's checks say so).
        let types = declare("unlock = \"NO_SUCH_EVENT\"\n");
        assert_eq!(offered(&p, &types), (false, false));

        // The pack off: the lists are the original's.
        pack(false);
        let _ = std::fs::remove_file(ob_assets::mod_packs::mods_dir().join(modpack::ORDER_FILE));
        ob_assets::mod_packs::mount(&[]);
        assert_eq!(p.lot_cars(&data, &base), native_lot);
    }

    /// The sidecar's car records read back as written.
    #[test]
    fn the_sidecar_car_records_read_back() {
        use ob_assets::mod_packs::sidecar::{parse, parse_cars, to_text_with};
        let c = Car {
            slot: 2,
            name: "OBTEST".into(),
            native: "PEUGOT".into(),
            check: u64::MAX - 5,
            check_before: Some(7),
            installed: vec![(0x1D, 0xFFFF_FFFF), (3, 7)],
            owned: vec![(7, 1)],
            perf: vec![1, 0x43],
            perf_owned: vec![],
            perf_uniques: vec![9],
            brands: vec![0xDEAD_BEEF],
            spent: 12,
            levels: Some([0.5f32.to_bits(); 10]),
            tuning: vec![vec![100; 41]; 5],
        };
        let none = Car { levels: None, slot: 4, check_before: None, ..c.clone() };
        let text = to_text_with(&[], &[c.clone(), none.clone()]);
        assert_eq!(parse_cars(&text), [c, none]);
        assert!(parse(&text).is_empty(), "no pack");
        assert!(parse_cars("[[car]]\nslot = 1\n").is_empty(), "an entry that does not read is left out");
    }
}
