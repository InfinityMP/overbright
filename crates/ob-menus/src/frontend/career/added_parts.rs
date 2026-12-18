//! What a profile keeps of a mod pack's add-on parts (docs/modding/add-on-parts.md).
//!
//! The profile in memory holds an added part like any other: fitted in `installed`, owned in `owned`, so the shops,
//! the fits and the car's drawing need nothing of their own. The native save never names one: [`Profile::to_native`]
//! is given the profile without them, and they go in the sidecar ([`ob_assets::car::addon_parts::Entry`]), read back
//! beside the native save when the profile is loaded.

use ob_assets::car::addon_parts::{self, Declared, Entry};

use super::*;

/// Where a career slot's car is kept in the sidecar.
fn career_at(i: usize) -> String {
    format!("career:{i}")
}

/// Where a My Cars record is kept in the sidecar.
fn mycar_at(id: u32) -> String {
    format!("mycar:{id:08x}")
}

fn added_of(
    d: &Declared,
    installed: &BTreeMap<u8, u32>,
    owned: &BTreeSet<(u8, u32)>,
) -> (BTreeMap<u8, u32>, BTreeSet<(u8, u32)>) {
    (
        installed.iter().filter(|&(_, &h)| d.is_declared(h)).map(|(&s, &h)| (s, h)).collect(),
        owned.iter().filter(|&&(_, h)| d.is_declared(h)).copied().collect(),
    )
}

impl Profile {
    /// Whether any car of the profile has an add-on part fitted or owned.
    pub fn has_added_parts(&self) -> bool {
        let d = addon_parts::declared();
        if d.is_empty() {
            return false;
        }
        let any = |installed: &BTreeMap<u8, u32>, owned: &BTreeSet<(u8, u32)>| {
            installed.values().any(|&h| d.is_declared(h)) || owned.iter().any(|&(_, h)| d.is_declared(h))
        };
        any(&self.installed, &self.owned)
            || self.slots.iter().any(|s| any(&s.installed, &s.owned))
            || self.my_cars.iter().flatten().any(|m| any(&m.installed, &BTreeSet::new()))
    }

    /// The profile without its add-on parts: what the native save is made from. A slot that had one fitted keeps
    /// the part it had in the file.
    pub(super) fn without_added_parts(&self) -> Profile {
        let mut p = self.clone();
        let d = addon_parts::declared();
        let strip = |installed: &mut BTreeMap<u8, u32>, owned: &mut BTreeSet<(u8, u32)>| {
            installed.retain(|_, h| !d.is_declared(*h));
            owned.retain(|&(_, h)| !d.is_declared(h));
        };
        strip(&mut p.installed, &mut p.owned);
        for s in &mut p.slots {
            strip(&mut s.installed, &mut s.owned);
        }
        for m in p.my_cars.iter_mut().flatten() {
            strip(&mut m.installed, &mut BTreeSet::new());
        }
        p
    }

    /// The sidecar entries of the profile as it is: per car that has an add-on part fitted or owned.
    pub fn added_entries(&self) -> Vec<Entry> {
        let mut out = Vec::new();
        let d = addon_parts::declared();
        if d.is_empty() {
            return out;
        }
        for i in 0..self.slots.len().min(CAR_SLOTS) {
            let Some(s) = self.stashed_slot(i) else { continue };
            let Some(car) = &s.car else { continue };
            let (installed, owned) = added_of(&d, &s.installed, &s.owned);
            out.push(Entry { at: career_at(i), car: car.clone(), installed, owned });
        }
        for m in self.my_cars.iter().flatten().filter(|m| !m.car.is_empty()) {
            let (installed, owned) = added_of(&d, &m.installed, &BTreeSet::new());
            out.push(Entry { at: mycar_at(m.id), car: m.car.clone(), installed, owned });
        }
        out.retain(|e| !e.installed.is_empty() || !e.owned.is_empty());
        out
    }

    /// Where each car of the profile is kept now (where, car): its career slots and My Cars records, and the slots
    /// the sidecar keeps for an added car (`added`; while its pack is off the slot holds its stand-in).
    fn places(&self, added: &[ob_assets::mod_packs::sidecar::Car]) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for i in 0..self.slots.len().min(CAR_SLOTS) {
            if let Some(car) = self.stashed_slot(i).and_then(|s| s.car.clone()) {
                out.push((career_at(i), car));
            }
        }
        out.extend(self.my_cars.iter().flatten().filter(|m| !m.car.is_empty()).map(|m| (mycar_at(m.id), m.car.clone())));
        out.extend(added.iter().map(|c| (career_at(c.slot), c.name.clone())));
        out
    }

    /// The sidecar text of this profile on a save: what it has of add-on parts now, and what its sidecar held of
    /// parts whose pack is not mounted (`old`: the text kept with the profile) for the cars still in their places
    /// (`added`: the added cars' slots the sidecar keeps). Empty when there is none.
    pub fn added_side_text(&self, old: &str, added: &[ob_assets::mod_packs::sidecar::Car]) -> String {
        let now = if self.scratch { Vec::new() } else { self.added_entries() };
        addon_parts::entries_text(&addon_parts::merged(
            &addon_parts::parse_entries(old),
            now,
            &addon_parts::declared(),
            &self.places(added),
        ))
    }

    /// Puts the sidecar's add-on parts (`text`, as [`Profile::added_side_text`] wrote it) on the cars they were
    /// kept for, when those cars are still in their places. A part whose pack is not mounted is not applied.
    pub fn apply_added_parts(&mut self, text: &str) {
        let d = addon_parts::declared();
        for e in addon_parts::parse_entries(text) {
            let installed: Vec<(u8, u32)> =
                e.installed.iter().filter(|&(_, &h)| d.is_declared(h)).map(|(&s, &h)| (s, h)).collect();
            let owned: Vec<(u8, u32)> = e.owned.iter().filter(|&&(_, h)| d.is_declared(h)).copied().collect();
            if let Some(i) = e.at.strip_prefix("career:").and_then(|i| i.parse::<usize>().ok()) {
                if let Some(s) = self.slots.get_mut(i).filter(|s| s.car.as_deref() == Some(e.car.as_str())) {
                    s.installed.extend(installed.iter().copied());
                    s.owned.extend(owned.iter().copied());
                }
                if i == self.slot && self.car == e.car {
                    self.installed.extend(installed);
                    self.owned.extend(owned);
                }
            } else if let Some(id) = e.at.strip_prefix("mycar:").and_then(|i| u32::from_str_radix(i, 16).ok())
                && let Some(m) = self.my_cars.iter_mut().flatten().find(|m| m.id == id && m.car == e.car)
            {
                m.installed.extend(installed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pack's add-on part is bought and fitted in the profile, the native save never names it (its bytes are the
    /// save without it), and the sidecar carries it back: after a save and a load the car has it fitted and owned;
    /// with the pack off the profile loads as the native save says and the sidecar keeps the part for the pack's
    /// return.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn an_added_part_is_kept_beside_the_native_save() {
        use ob_formats::formats::part_data::PartDb;
        let _serial = ob_assets::mod_packs::test_lock();
        let home = std::env::temp_dir().join(format!("ob-addon-parts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        ob_core::platform::dirs::set_thread_data_home(home.clone());
        let cache = home.join("cache");
        let _c = ob_core::cache::override_dir(cache);
        ob_assets::mod_packs::set_base(None);
        let root = crate::testkit::game_root();
        let globalb = ob_core::game_fs::read(&root, "GLOBAL/GLOBALB.BUN").unwrap();
        let base_db = PartDb::load(&globalb).unwrap();
        let src = *base_db.slot_parts("PEUGOT", 9).iter().find(|p| p.level >= 1).unwrap();
        let dir = ob_assets::mod_packs::mods_dir().join("obparts");
        std::fs::create_dir_all(dir.join("cars")).unwrap();
        std::fs::write(
            dir.join("pack.toml"),
            "format = 2\nkind = \"mod\"\nid = \"obparts\"\nname = \"Test parts\"\nversion = \"1.0.0\"\nauthors = [\"Test\"]\n\
             licence = \"CC0-1.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"cars\"]\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(addon_parts::FILE),
            format!(
                "[[part]]\ncar = \"PEUGOT\"\nslot = 9\nname = \"OB TEST SPOILER\"\ncopy_of = \"0x{:08X}\"\n",
                src.hash
            ),
        )
        .unwrap();
        let order = ob_assets::mod_packs::mods_dir().join("order.txt");
        std::fs::write(&order, "# Overbright mods v1\nobparts\n").unwrap();
        ob_assets::mod_packs::mount(&[]);
        let added = addon_parts::part_hash("obparts", "OB TEST SPOILER");
        assert!(addon_parts::is_added(added));

        let data = CareerData::load(&root).unwrap();
        let ctx = NativeContext::new(&root, &data);
        let base = fresh_save("TESTER");
        let mut p = Profile::from_native(&base, &ctx);
        p.take_stock_car(0, "PEUGOT");
        let mut db = PartDb::load(&globalb).unwrap();
        addon_parts::extend_part_db(&mut db);
        // Listed in the shop's walk, bought and fitted.
        assert!(db.slot_parts("PEUGOT", 9).iter().any(|x| x.hash == added));
        p.own_part(9, added);
        p.fit_visual(&db, 9, added);
        assert_eq!(p.installed.get(&9), Some(&added));
        assert!(p.owned.contains(&(9, added)));
        // The native save is what it is without the part.
        let mut plain = p.clone();
        plain.installed.remove(&9);
        plain.owned.remove(&(9, added));
        let native = p.to_native(&base, &ctx);
        assert_eq!(native.payload, plain.to_native(&base, &ctx).payload, "the native save never names the added part");
        assert!(!native.payload.windows(4).any(|w| w == added.to_le_bytes()));
        // The sidecar entries bring it back on the same car in the same place.
        let side = p.added_side_text("", &[]);
        assert!(side.contains("career:0") && side.contains(&added.to_string()), "{side}");
        let mut q = Profile::from_native(&native, &ctx);
        assert!(!q.owned.contains(&(9, added)));
        q.apply_added_parts(&side);
        assert_eq!(q.installed.get(&9), Some(&added));
        assert!(q.owned.contains(&(9, added)));
        // Another car in the slot does not get it.
        let mut r = Profile::from_native(&native, &ctx);
        r.apply_added_parts(&side.replace("PEUGOT", "FOCUS"));
        assert!(r.installed.get(&9).is_none());
        // Pack off: not applied, kept in the sidecar for its return.
        std::fs::write(&order, "# Overbright mods v1\n-obparts\n").unwrap();
        ob_assets::mod_packs::mount(&[]);
        let mut off = Profile::from_native(&native, &ctx);
        off.apply_added_parts(&side);
        assert!(off.installed.get(&9).is_none());
        assert_eq!(off.added_side_text(&side, &[]), side, "kept while the pack is off");
        // Sold while the pack is off (another car in the slot): a save drops the kept parts, so the same car bought
        // there again does not get them back.
        let mut sold = off.clone();
        sold.take_stock_car(0, "FOCUS");
        let after = sold.added_side_text(&side, &[]);
        assert_eq!(after, "", "the parts went with the car");
        sold.take_stock_car(0, "PEUGOT");
        assert_eq!(sold.added_side_text(&after, &[]), "");
        std::fs::write(&order, "# Overbright mods v1\nobparts\n").unwrap();
        ob_assets::mod_packs::mount(&[]);
        let mut again = sold.clone();
        again.apply_added_parts(&after);
        assert!(again.installed.get(&9).is_none() && !again.owned.contains(&(9, added)), "no free part");
        let _ = std::fs::remove_dir_all(&home);
    }

    /// A pack's vinyl is listed for the car it has art for only, bought and fitted on a layer, kept beside the native
    /// save (which never names it), restored after a reload, kept while the pack is off, and painted with the pack's
    /// picture through the original's layers; the other cars' vinyl walks are the original's.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn an_added_vinyl_is_bought_fitted_kept_and_painted() {
        use ob_formats::formats::hash::bin_hash;
        use ob_formats::formats::part_data::PartDb;
        let _serial = ob_assets::mod_packs::test_lock();
        let home = std::env::temp_dir().join(format!("ob-addon-vinyls-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        ob_core::platform::dirs::set_thread_data_home(home.clone());
        let _c = ob_core::cache::override_dir(home.join("cache"));
        ob_assets::mod_packs::set_base(None);
        let root = crate::testkit::game_root();
        let globalb = ob_core::game_fs::read(&root, "GLOBAL/GLOBALB.BUN").unwrap();
        let base_db = PartDb::load(&globalb).unwrap();
        let dir = ob_assets::mod_packs::mods_dir().join("obvinyls");
        let art = dir.join("vinyls/images/FLAMES_PRO");
        std::fs::create_dir_all(&art).unwrap();
        std::fs::write(
            dir.join("pack.toml"),
            "format = 2\nkind = \"mod\"\nid = \"obvinyls\"\nname = \"Test vinyls\"\nversion = \"1.0.0\"\nauthors = [\"Test\"]\n\
             licence = \"CC0-1.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"cars\"]\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(ob_assets::car::addon_vinyls::FILE),
            "[[vinyl]]\nid = \"flames_pro\"\ngroup = \"Flames\"\nlabel = \"Pro Flames\"\nremap = true\n",
        )
        .unwrap();
        image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 0, 0, 255])).save(art.join("PEUGOT.png")).unwrap();
        let order = ob_assets::mod_packs::mods_dir().join("order.txt");
        std::fs::write(&order, "# Overbright mods v1\nobvinyls\n").unwrap();
        ob_assets::mod_packs::mount(&[]);
        let added = bin_hash("OB_FLAMES_PRO");
        assert!(addon_parts::is_added(added));

        let mut db = PartDb::load(&globalb).unwrap();
        let walks: Vec<_> = ["PEUGOT", "FOCUS", "COROLLA"]
            .iter()
            .flat_map(|c| (0x40..=0x43).map(move |s| (*c, s)))
            .map(|(c, s)| db.slot_parts(c, s).iter().map(|p| p.hash).collect::<Vec<_>>())
            .collect();
        let applied = addon_parts::extend_part_db(&mut db);
        assert_eq!(applied.vinyls.vinyls.len(), 1, "{:?}", applied.vinyls.refused);
        // Only the car with art gets it, last; every other walk, and the original's order, is unchanged.
        for (n, (c, s)) in ["PEUGOT", "FOCUS", "COROLLA"].iter().flat_map(|c| (0x40..=0x43).map(move |s| (*c, s))).enumerate() {
            let now: Vec<u32> = db.slot_parts(c, s).iter().map(|p| p.hash).collect();
            if c == "PEUGOT" {
                assert_eq!(&now[..now.len() - 1], &walks[n][..], "{c} {s:#x}");
                assert_eq!(now.last(), Some(&added));
            } else {
                assert_eq!(now, walks[n], "{c} {s:#x}");
            }
        }

        let data = CareerData::load(&root).unwrap();
        let ctx = NativeContext::new(&root, &data);
        let base = fresh_save("TESTER");
        let mut p = Profile::from_native(&base, &ctx);
        p.take_stock_car(0, "PEUGOT");
        p.own_part(0x41, added);
        p.fit_visual(&db, 0x41, added);
        assert_eq!(p.installed.get(&0x41), Some(&added));
        assert!(p.has_added_parts());
        let mut plain = p.clone();
        plain.installed.remove(&0x41);
        plain.owned.remove(&(0x41, added));
        let native = p.to_native(&base, &ctx);
        assert_eq!(native.payload, plain.to_native(&base, &ctx).payload, "the native save never names the vinyl");
        assert!(!native.payload.windows(4).any(|w| w == added.to_le_bytes()));
        let side = p.added_side_text("", &[]);
        assert!(side.contains(&added.to_string()) && side.contains("career:0"), "{side}");
        let mut q = Profile::from_native(&native, &ctx);
        q.apply_added_parts(&side);
        assert_eq!(q.installed.get(&0x41), Some(&added));
        assert!(q.owned.contains(&(0x41, added)));
        // Painted: the layer takes the pack's picture (scaled to the skin) with the original's recolour.
        let layers = ob_assets::car::vinyl_layers(&root.join("CARS/PEUGOT"), "PEUGOT", &db, &q.installed);
        assert_eq!(layers.len(), 1);
        assert_eq!((layers[0].image.width, layers[0].mask.width), (512, 512));
        assert!(layers[0].remap.is_some());
        // Pack off: not applied, kept for its return; the layer is empty.
        std::fs::write(&order, "# Overbright mods v1\n-obvinyls\n").unwrap();
        ob_assets::mod_packs::mount(&[]);
        let mut off = Profile::from_native(&native, &ctx);
        off.apply_added_parts(&side);
        assert!(off.installed.get(&0x41).is_none());
        assert_eq!(off.added_side_text(&side, &[]), side, "kept while the pack is off");
        let off_db = PartDb::load(&globalb).unwrap();
        assert!(ob_assets::car::vinyl_layers(&root.join("CARS/PEUGOT"), "PEUGOT", &off_db, &q.installed).is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }
}
