//! Your tuned car as the others see it (#791): the look of a car as numbers of the game's own tables, and the car a
//! receiver builds from them.
//!
//! What goes out is the car number, the fitted parts by slot (body kit, paint, vinyls and their colours, decals, rims,
//! neon, ...: the game's `installed` map, which the car assembly of `Car::load_tuned` reads) and the fitted performance
//! part numbers (the engine bay, the brakes and the camber show). A receiver builds the car from its own game files
//! with the same `Car::load_tuned` that builds the local car, so a tuned car looks the same on both screens, and
//! nothing but numbers ever crosses the network.
//!
//! What a receiver does not know or may not show falls back to the stock part: a part number the part table has no part
//! for on that car, a slot or a part of an add-on pack (the others' packs are not loaded here, and a pack part is the
//! sender's own mod: [`ob_assets::car::addon_parts::is_added`]), and a slot the table does not have. The sender leaves
//! its own add-on parts out too, so nothing of a pack reaches the network. The rest of the look still applies.

use ob_assets::car::addon_parts;
use ob_formats::formats::part_data::PartDb;
use ob_net_proto::{CarLook, LookPart, limits};
use std::collections::{BTreeMap, BTreeSet};

/// A look as a game builds the car from it: the fitted parts and the fitted performance part numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Fit {
    pub(crate) installed: BTreeMap<u8, u32>,
    pub(crate) perf: BTreeSet<u8>,
}

impl Fit {
    /// The name this fit's car is kept under (the model cache's key): the car type's name and a hash of the fit.
    pub(crate) fn key(&self, car: &str) -> String {
        // FNV-1a over the slots, hashes and performance numbers: a key to tell models apart, not a security hash.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |b: u8| h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        for (&slot, &hash) in &self.installed {
            eat(slot);
            hash.to_le_bytes().into_iter().for_each(&mut eat);
        }
        eat(0xFF);
        self.perf.iter().for_each(|&p| eat(p));
        format!("{car}~{h:016x}")
    }
}

/// The look of the car `car` (its number in this game's car table) fitted with `installed` and `perf`, for the wire.
/// Add-on parts and slots past the table are left out.
pub(crate) fn encode(car: u16, installed: &BTreeMap<u8, u32>, perf: &BTreeSet<u8>) -> CarLook {
    let parts = installed
        .iter()
        .filter(|&(&slot, &hash)| usize::from(slot) < limits::MAX_LOOK_PARTS && hash != 0 && !addon_parts::is_added(hash))
        .map(|(&slot, &hash)| LookPart { slot, hash })
        .collect();
    let mut bits = [0u32; 3];
    for &id in perf.iter().filter(|&&id| id <= limits::MAX_PERF_ID) {
        bits[usize::from(id / 32)] |= 1 << (id % 32);
    }
    CarLook { car, parts, perf: bits }
}

/// The look as the presence feed carries it.
pub(crate) fn to_feed(look: &CarLook) -> ob_presence::Look {
    ob_presence::Look { parts: look.parts.iter().map(|p| (p.slot, p.hash)).collect(), perf: look.perf }
}

/// The fit of the car `car` a received look gives, in this game's data: each part the table has for this car in its
/// slot is kept, anything else is the stock part. The derived slots the game's own rides hold are put in
/// (`with_derived_slots`, as `player_car` does), so the car is assembled as the local one is.
pub(crate) fn fit_of(db: &PartDb, car: &str, look: &ob_presence::Look) -> Fit {
    let installed: BTreeMap<u8, u32> = look
        .parts
        .iter()
        .copied()
        .filter(|&(slot, hash)| {
            usize::from(slot) < limits::MAX_LOOK_PARTS
                && hash != 0
                && !addon_parts::is_added(hash)
                && db.find(car, usize::from(slot), Some(hash), None).is_some()
        })
        .collect();
    let installed = ob_assets::car::with_derived_slots(&installed, db, car);
    let perf = (0..=limits::MAX_PERF_ID).filter(|&id| look.perf[usize::from(id / 32)] >> (id % 32) & 1 != 0).collect();
    Fit { installed, perf }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_round_trips_without_add_on_parts_and_slots_past_the_table() {
        let installed: BTreeMap<u8, u32> = [(0x0C, 0x1111), (0x3F, 0x2222), (0xAA, 7), (0xFF, 8), (0x40, 0)].into();
        let perf: BTreeSet<u8> = [0, 0x23, 0x43, 0x44, 0xFF].into();
        let look = encode(9, &installed, &perf);
        assert_eq!(look.car, 9);
        let slots: Vec<u8> = look.parts.iter().map(|p| p.slot).collect();
        assert_eq!(slots, [0x0C, 0x3F], "slots past the table and empty parts stay home");
        assert_eq!(look.perf, [1, 1 << 3, 1 << 3], "numbers 0, 0x23 and 0x43; 0x44 and 0xFF are past the table");
        use ob_net_proto::Validate;
        assert!(look.validate().is_ok());
        let feed = to_feed(&look);
        assert_eq!(feed.parts, [(0x0C, 0x1111), (0x3F, 0x2222)]);
    }

    #[test]
    fn the_key_tells_fits_apart() {
        let a = Fit { installed: [(1, 2)].into(), perf: BTreeSet::new() };
        let b = Fit { installed: [(1, 3)].into(), perf: BTreeSet::new() };
        let c = Fit { installed: [(1, 2)].into(), perf: [5].into() };
        assert_ne!(a.key("X"), b.key("X"));
        assert_ne!(a.key("X"), c.key("X"));
        assert_ne!(a.key("X"), a.key("Y"));
        assert_eq!(a.key("X"), a.clone().key("X"));
    }
}
