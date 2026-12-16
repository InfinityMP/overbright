//! A graduated region's scenery as the game reads it from the mounted set (world.md §6): the items of the track
//! file and the stream file without the scenery chunks' bodies.

use std::sync::{Arc, OnceLock};

use crate::bundle::Bundle;
use crate::import;
use crate::residual::{Fate, FileMap};

/// The three chunks of a scenery section the world kind takes (`world::HEADER`, `INFOS`, `INSTANCES`).
pub(super) const SCENERY_CHUNKS: [u32; 3] = [0x0003_4101, 0x0003_4102, 0x0003_4103];
const SCENERY: u32 = 0x8003_4100;

/// One graduated region's unit as the layer holds it.
pub(super) struct WorldOpen {
    pub(super) bundle: Arc<Bundle>,
    pub(super) region: String,
    /// `TRACKS/STREAM<R>.BUN`, as the original's path is spelled in the record.
    pub(super) stream: String,
    /// Whether the stream file's map holds every scenery chunk of the file as the three decoded chunks, so the items
    /// are the whole of its scenery.
    whole: OnceLock<bool>,
}

fn id_of(first: &str) -> Option<u32> {
    u32::from_str_radix(first.strip_prefix("0x")?.split('#').next()?, 16).ok()
}

/// Whether `map` (the stream file's) holds every top-level scenery chunk as a container of which the three chunks the
/// kind reads are decoded nodes of their own: a scenery chunk the kind did not take (kept whole, or with its chunks
/// kept) means the items are not all of the file's scenery.
pub(super) fn scenery_whole(map: &FileMap) -> bool {
    let (mut sections, mut taken) = (0usize, 0usize);
    for n in &map.nodes {
        let mut parts = n.path.split('/');
        let (first, second) = (parts.next(), parts.next());
        if first.and_then(id_of) != Some(SCENERY) {
            continue;
        }
        match second {
            None => {
                if n.fate != Fate::Container {
                    return false;
                }
                sections += 1;
            }
            Some(s) if parts.next().is_none() && id_of(s).is_some_and(|id| SCENERY_CHUNKS.contains(&id)) => {
                if n.fate != Fate::Decoded || n.count != 1 {
                    return false;
                }
                taken += 1;
            }
            Some(_) => {}
        }
    }
    sections > 0 && taken == 3 * sections
}

impl WorldOpen {
    pub(super) fn new(bundle: Arc<Bundle>, region: &str, stream: String) -> WorldOpen {
        WorldOpen { bundle, region: region.to_string(), stream, whole: OnceLock::new() }
    }

    pub(super) fn whole(&self) -> bool {
        *self.whole.get_or_init(|| {
            let Some(e) = self.bundle.get(&import::map_path(&self.stream)) else { return false };
            let Ok(text) = self.bundle.read(e) else { return false };
            let Ok(map) = FileMap::parse(&String::from_utf8_lossy(&text)) else { return false };
            scenery_whole(&map)
        })
    }

    /// The items `region.toml` and `sections/*` of the unit as slices of the bundle's map, named by the rest of the
    /// path after `world/<region>/`. Empty when one is not stored.
    pub(super) fn items(&self) -> Vec<(String, ob_core::game_fs::Mapped)> {
        let Some(map) = self.bundle.shared_map() else { return Vec::new() };
        let prefix = format!("world/{}/", self.region);
        let entries = self.bundle.entries();
        let from = entries.partition_point(|e| e.path.as_str() < prefix.as_str());
        let mut out = Vec::new();
        for e in entries[from..].iter().take_while(|e| e.path.starts_with(&prefix)) {
            let rest = &e.path[prefix.len()..];
            if rest != "region.toml" && !rest.starts_with("sections/") {
                continue;
            }
            let start = e.data_offset as usize;
            let Some(m) = e
                .mapped()
                .then(|| ob_core::game_fs::Mapped::new(map.clone(), start..start + e.size as usize))
                .flatten()
            else {
                return Vec::new();
            };
            out.push((rest.to_string(), m));
        }
        out
    }
}
