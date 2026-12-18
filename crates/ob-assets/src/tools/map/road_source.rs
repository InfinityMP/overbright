//! The road edits of the map mods in use, as the one network the game reads
//! (docs/modding/map-editor.md "Roads and lanes"): made from [`super::active`]
//! when the mods are others than at the last look, and put behind the
//! game's route files by [`use_mods`].

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

use ob_map::tools::map::roads::{self, RoadChange, RoadNetwork};

use super::{Mods, active};

struct Made {
    mods: Mods,
    /// The road edits the network was made from, by mod.
    edits: Vec<(String, Vec<RoadChange>)>,
    net: Option<Arc<RoadNetwork>>,
}

/// By the maps folder the mods were read from, as [`super::ACTIVE`].
static MADE: RwLock<Option<HashMap<PathBuf, Made>>> = RwLock::new(None);

/// From now on the route files the game reads have the road edits of the
/// mods in use in them. With no mod, or none that edits a road, they are
/// the original's bytes.
pub fn use_mods() {
    roads::install(network);
}

/// The network of the mods in use; None when none edits a road.
fn network() -> Option<Arc<RoadNetwork>> {
    let mods = active();
    let dir = super::store::maps_dir();
    if let Some(m) = MADE.read().unwrap_or_else(PoisonError::into_inner).as_ref().and_then(|m| m.get(&dir))
        && Arc::ptr_eq(&m.mods, &mods)
    {
        return m.net.clone();
    }
    let edits: Vec<(String, Vec<RoadChange>)> =
        mods.iter().filter(|m| !m.1.roads.is_empty()).map(|m| (m.0.clone(), m.1.roads.clone())).collect();
    let mut made = MADE.write().unwrap_or_else(PoisonError::into_inner);
    let made = made.get_or_insert_with(HashMap::new);
    match made.get_mut(&dir) {
        // The mods were read again with the same roads: the network made from them stays.
        Some(m) if m.edits == edits => {
            m.mods = mods;
            m.net.clone()
        }
        old => {
            let list: Vec<(&str, &[RoadChange])> = edits.iter().map(|(n, l)| (n.as_str(), &l[..])).collect();
            let net = RoadNetwork::new(&list).map(Arc::new);
            if old.is_some() || net.is_some() {
                roads::changed();
            }
            made.insert(dir, Made { mods, edits, net: net.clone() });
            net
        }
    }
}
