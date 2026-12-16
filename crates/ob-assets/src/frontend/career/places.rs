//! Moved places (docs/modding/asset-format/career.md §12, record overlay kind `place`): a pack gives a shop, the
//! garage, a car lot or a race start another position, and everything the game builds a place from moves with it.
//!
//! A place is a route trigger (kinds 13 to 15 of the region's Paths file) plus, for a shop, a free-roam marker (the
//! car's scene origin) and placed emitters (the glow, ring, smoke and icon). The minimap, the World Map, the prompt
//! and the GPS read the trigger, so moving the trigger moves those; the marker and the emitters are moved here by the
//! same amount. With no `records/place.toml` in a mounted pack nothing in this module runs and every byte is the
//! original's.
//!
//! The overlay names a place by its shop's name (`CRIB_1`, `CC_CAR_LOT_1`, `BODYSHOP_1`) or by the name of the race
//! start's trigger (`EV_12`, `EVENT_LOCATOR_01`); the trigger is the kind 13 to 15 record named
//! `bin_hash("TRIGGER_" + name)` (the garage's `CRIB_1` is `TRIGGER_CRIB`, shop +0x3C, **verified** in the data) or
//! `bin_hash(name)`; the marker is the free-roam marker named `bin_hash(name)` (the shop's +0x38).

use std::path::Path;

use glam::{Vec2, Vec3};
use ob_asset_format::records as rec;
use ob_formats::formats::hash::bin_hash;
use ob_map::frontend::career::routes::{Marker, load_markers};

use super::triggers::{RouteTriggers, Trigger};

/// The start of the description names of the shops' placed emitters (STREAML4RA 0x35020, **verified** in the data:
/// `XEE_Event_<KIND>_IconA_n`, `_RingA_`, `_SmokeA_`, `_SmokeB_`).
pub const SHOP_EMITTERS: [&str; 6] = [
    "XEE_Event_BODYSHOP_",
    "XEE_Event_GRAPHICS_",
    "XEE_Event_SPECIALTIES_",
    "XEE_Event_PERFORMANCE_",
    "XEE_Event_CARLOT_",
    "XEE_Event_GARAGE_",
];
/// The effect switches those emitters wait on (0x7A0754, 0x7A0768, 0x7A077C).
pub const SHOP_SWITCHES: [&str; 3] = ["FREE_ROAM", "FREE_ROAM_STAGE0", "FREE_ROAM_STAGE0A"];
/// How far from its shop's trigger a shop emitter stands at most (**verified**: the farthest is 40 m).
pub const EMITTER_REACH: f32 = 40.0;
/// The garage's name and its trigger's: the one shop whose trigger is not `TRIGGER_<name>`.
const GARAGE: (&str, &str) = ("CRIB_1", "TRIGGER_CRIB");

/// One moved place.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceMove {
    pub name: String,
    /// The route trigger's name hash (+0x30).
    pub trigger: u32,
    /// The free-roam marker's name hash, 0 when the place has none (a race start).
    pub marker: u32,
    /// A shop's (kind 14) trigger: its emitters move too.
    pub shop: bool,
    /// Where the trigger's point stood.
    pub from: Vec3,
    /// How far the place moves: the trigger's box and polygon, the marker and the emitters shift by this.
    pub delta: Vec3,
    /// The marker's new heading (the game's 16-bit angle), when the pack gave one.
    pub heading: Option<u16>,
    /// How far the GPS point moves (the place's move and the pack's change of its offset).
    pub gps: Vec3,
}

/// The moves of the mounted packs' `place` overlays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    pub moves: Vec<PlaceMove>,
    /// Every shop trigger as the game's file has it (hash, x, y): who owns an emitter.
    shops: Vec<(u32, Vec2)>,
}

fn angle_of(radians: f32) -> u16 {
    (radians / std::f32::consts::TAU * 65536.0).round() as i64 as u16
}

fn radians_of(angle: u16) -> f32 {
    f32::from(angle) * std::f32::consts::TAU / 65536.0
}

fn trigger_hashes(name: &str) -> [u32; 2] {
    let own = if name == GARAGE.0 { GARAGE.1.to_string() } else { format!("TRIGGER_{name}") };
    [bin_hash(&own), bin_hash(name)]
}

fn free_roam_markers(root: &Path) -> Vec<Marker> {
    load_markers(&ob_core::game_fs::path(root, "TRACKS/ROUTESL4RA/TrackPosMarkersFreeRoam.bin")).unwrap_or_default()
}

/// The built `place` record of an unmoved place (the record the overlay's fields change, and the values its guards
/// are written against): the trigger's position, the marker's heading (0 for a race start) and the GPS point as an
/// offset from the position.
pub fn original_record(t: &Trigger, marker: Option<&Marker>, name: &str) -> Vec<u8> {
    let mut record = vec![0u8; rec::PLACE_SIZE];
    let put = |record: &mut [u8], key: &str, v: f32| {
        rec::write(rec::field(rec::PLACE, key).expect("a place field"), record, f64::from(v))
    };
    let gps_off = t.gps - t.position;
    for (k, v) in ["x", "y", "z"].iter().zip(t.position.to_array()) {
        put(&mut record, k, v);
    }
    let heading = marker.map_or(0.0, |m| radians_of(angle_of(m.heading)).to_degrees());
    put(&mut record, "heading", heading);
    for (k, v) in ["x", "y", "z"].iter().zip(gps_off.to_array()) {
        put(&mut record, &format!("gps.{k}"), v);
    }
    let n = name.as_bytes();
    record[rec::PLACE_NAME_AT..rec::PLACE_NAME_AT + n.len().min(31)].copy_from_slice(&n[..n.len().min(31)]);
    record
}

/// One place as the install has it, unmoved.
#[derive(Clone, Debug)]
pub struct OriginalPlace {
    /// The name the overlay goes by.
    pub name: String,
    /// The route trigger's kind (13 race start, 14 shop).
    pub kind: u8,
    pub trigger: Trigger,
    /// Whether a free-roam marker (the car's scene origin, which has a heading) belongs to it.
    pub marker: bool,
    /// The built record ([`original_record`]): what Studio writes its guards against.
    pub record: Vec<u8>,
}

/// The unmoved places of this install by the overlay's names (a name no trigger answers to is left out).
pub fn original_places(root: &Path, names: &[String]) -> Vec<OriginalPlace> {
    let originals = RouteTriggers::original_records(root);
    let markers = free_roam_markers(root);
    names
        .iter()
        .filter_map(|name| {
            let [a, b] = trigger_hashes(name);
            let (kind, t) =
                originals.iter().find(|(_, t)| t.name == a).or_else(|| originals.iter().find(|(_, t)| t.name == b))?;
            let marker = markers.iter().find(|m| m.name == bin_hash(name));
            Some(OriginalPlace {
                name: name.clone(),
                kind: *kind as u8,
                trigger: *t,
                marker: marker.is_some(),
                record: original_record(t, marker, name),
            })
        })
        .collect()
}

/// The name a race start's route trigger goes by in the overlay (`EV_12`, `EVENT_LOCATOR_01`), found from its hash
/// (the events hold only the hash, +0x28): the game's names are these two series (**verified** on 115 of the 116 event starts: the intro's STAGE_0_CIRCUIT_0 has a trigger in neither series).
pub fn start_name(hash: u32) -> Option<String> {
    (0..1000u32)
        .flat_map(|n| [format!("EV_{n:02}"), format!("EVENT_LOCATOR_{n:02}")])
        .find(|name| bin_hash(name) == hash)
}

/// The overlay `file` with the place `name` moved so its icon (the centre of the trigger's ground box, `icon`)
/// stands at `to`: x and y change by the difference, the other fields are left as they are. `original` is the
/// place's built record ([`original_record`]); a move back to where it stood removes its entries, so the overlay
/// says nothing then.
pub fn move_icon(
    file: &rec::File,
    name: &str,
    original: &[u8],
    icon: Vec2,
    to: Vec2,
) -> Result<rec::File, String> {
    let at = |k: &str| rec::read(rec::field(rec::PLACE, k).expect("a place field"), original);
    let mut out = file.clone();
    for (k, v) in [("x", at("x") + f64::from(to.x - icon.x)), ("y", at("y") + f64::from(to.y - icon.y))] {
        out.set(name, k, v, Some(at(k))).map_err(|r| r.message)?;
    }
    Ok(out)
}

impl Places {
    /// Whether any mounted pack names a place.
    pub fn any() -> bool {
        crate::car::has_overlays(rec::PLACE)
    }

    /// The mounted packs' moves, built against the game's own triggers and markers. Empty (and nothing read) when no
    /// pack has a `place` overlay. An entry whose place this install lacks, or whose guard differs, is left out with
    /// a log line.
    pub fn load(root: &Path) -> Places {
        if !Self::any() {
            return Places::default();
        }
        let originals = RouteTriggers::original_records(root);
        let markers = free_roam_markers(root);
        Self::resolve(&originals, &markers, &crate::car::overlay_record_names(rec::PLACE))
    }

    /// The moves of the named places against `originals` (kind, trigger) and `markers`.
    pub fn resolve(originals: &[(u32, Trigger)], markers: &[Marker], names: &[String]) -> Places {
        let shops = originals.iter().filter(|(k, _)| *k == 14).map(|(_, t)| (t.name, t.position.truncate())).collect();
        let mut out = Places { moves: Vec::new(), shops };
        for name in names {
            let [a, b] = trigger_hashes(name);
            let Some((kind, t)) =
                originals.iter().find(|(_, t)| t.name == a).or_else(|| originals.iter().find(|(_, t)| t.name == b))
            else {
                log::warn!("record overlay: place {name}: this install has no such place");
                continue;
            };
            let marker = markers.iter().find(|m| m.name == bin_hash(name));
            let mut record = original_record(t, marker, name);
            let before = record.clone();
            crate::car::apply_overlays_of(rec::PLACE, &mut record);
            if record == before {
                continue;
            }
            let get = |record: &[u8], key: &str| {
                rec::read(rec::field(rec::PLACE, key).expect("a place field"), record) as f32
            };
            let pos = |r: &[u8]| Vec3::new(get(r, "x"), get(r, "y"), get(r, "z"));
            let off = |r: &[u8]| Vec3::new(get(r, "gps.x"), get(r, "gps.y"), get(r, "gps.z"));
            let delta = pos(&record) - pos(&before);
            let new_heading = get(&record, "heading");
            let heading_set = marker.is_some() && new_heading.to_bits() != get(&before, "heading").to_bits();
            if marker.is_none() && new_heading.to_bits() != get(&before, "heading").to_bits() {
                log::warn!("record overlay: place {name}: a race start has no marker, `heading` is ignored");
            }
            out.moves.push(PlaceMove {
                name: name.clone(),
                trigger: t.name,
                marker: marker.map_or(0, |m| m.name),
                shop: *kind == 14,
                from: t.position,
                delta,
                heading: heading_set.then(|| angle_of(new_heading.to_radians())),
                gps: delta + (off(&record) - off(&before)),
            });
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.moves.is_empty()
    }

    /// Moves the route triggers (kinds 13 to 15) the packs moved: position, ground box, polygon and GPS point.
    pub fn apply_triggers(&self, records: &mut [Trigger]) {
        for m in &self.moves {
            for t in records.iter_mut().filter(|t| t.name == m.trigger) {
                let d = m.delta.truncate();
                t.position += m.delta;
                t.min += d;
                t.max += d;
                for p in &mut t.polygon[..usize::from(t.points)] {
                    *p += d;
                }
                t.gps = (t.gps + m.gps).round();
            }
        }
    }

    /// Moves the free-roam markers the packs moved, and turns them when a pack gave a heading.
    pub fn apply_markers(&self, markers: &mut [Marker]) {
        for m in self.moves.iter().filter(|m| m.marker != 0) {
            for k in markers.iter_mut().filter(|k| k.name == m.marker) {
                k.position += m.delta;
                if let Some(a) = m.heading {
                    k.heading = radians_of(a);
                }
            }
        }
    }

    /// How far a placed emitter moves: the shift of the shop that owns it. An emitter is a shop's when its
    /// description's name starts with one of [`SHOP_EMITTERS`], its switch one of [`SHOP_SWITCHES`], and that shop's trigger is the
    /// nearest of all shop triggers within [`EMITTER_REACH`] of it.
    pub fn emitter_delta(&self, description: &str, switch: u32, at: Vec2) -> Option<Vec3> {
        if self.moves.is_empty()
            || !SHOP_EMITTERS.iter().any(|n| description.starts_with(n))
            || !SHOP_SWITCHES.iter().any(|n| bin_hash(n) == switch)
        {
            return None;
        }
        let (owner, dist) = self.shops.iter().map(|(h, p)| (*h, p.distance(at))).min_by(|a, b| a.1.total_cmp(&b.1))?;
        if dist > EMITTER_REACH {
            return None;
        }
        self.moves.iter().find(|m| m.shop && m.trigger == owner).map(|m| m.delta)
    }
}

/// The free-roam markers (`TrackPosMarkersFreeRoam.bin` of L4RA) with the packs' moved places applied: what the shop
/// drive-in and drive-out scenes place the car by.
pub fn load_free_roam_markers(root: &Path) -> anyhow::Result<Vec<Marker>> {
    let mut markers = load_markers(&ob_core::game_fs::path(root, "TRACKS/ROUTESL4RA/TrackPosMarkersFreeRoam.bin"))?;
    Places::load(root).apply_markers(&mut markers);
    Ok(markers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mod_packs;

    struct Pack(std::path::PathBuf);

    impl Pack {
        /// A test mod whose `records/place.toml` holds `entries` (`record field value [guard]`).
        fn with(tag: &str, entries: &[(&str, &str, &str, Option<&str>)]) -> Pack {
            let dir = std::env::temp_dir().join(format!("ob-places-{tag}-{}", std::process::id()));
            std::fs::create_dir_all(dir.join("records")).unwrap();
            let mut text = String::from("schema = \"ob.record-overlay/1.0\"\nkind = \"place\"\n");
            for (r, f, v, g) in entries {
                text += &format!("[[set]]\nrecord = \"{r}\"\nfield = \"{f}\"\nvalue = {v}\n");
                if let Some(g) = g {
                    text += &format!("guard = {g}\n");
                }
            }
            std::fs::write(dir.join("records/place.toml"), text).unwrap();
            mod_packs::set_test_mod(Some(("moved".into(), dir.clone())));
            crate::car::reload_overlays();
            Pack(dir)
        }
    }

    impl Drop for Pack {
        fn drop(&mut self) {
            mod_packs::set_test_mod(None);
            crate::car::reload_overlays();
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dump(t: &Trigger) -> String {
        format!("{t:?}")
    }

    /// Every placed emitter of free roam as the game starts it: its description's name, switch and place.
    pub(crate) fn shop_emitters(root: &Path) -> Vec<(String, u32, Vec2)> {
        let world = crate::world::World::load(root, "L4RA").unwrap();
        world
            .placed_emitters
            .iter()
            .map(|p| {
                let name = world.emitters.by_hash(p.description).map(|i| world.emitters.descriptions[i].name.clone());
                (name.unwrap_or_default(), p.switch, p.transform.w_axis.truncate().truncate())
            })
            .collect()
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn with_no_pack_nothing_moves() {
        let _l = mod_packs::test_lock();
        let root = crate::testkit::game_root();
        assert!(Places::load(&root).is_empty());
        let orig = RouteTriggers::original_records(&root);
        let loaded = RouteTriggers::load(&root);
        let all: Vec<String> = loaded.iter().map(dump).collect();
        assert_eq!(all, orig.iter().map(|(_, t)| dump(t)).collect::<Vec<_>>(), "every route trigger is the file's");
        assert!(loaded.places().is_empty());
        let raw = ob_map::frontend::career::routes::load_markers(&ob_core::game_fs::path(
            &root,
            "TRACKS/ROUTESL4RA/TrackPosMarkersFreeRoam.bin",
        ))
        .unwrap();
        let placed = load_free_roam_markers(&root).unwrap();
        assert_eq!(format!("{raw:?}"), format!("{placed:?}"), "every marker is the file's");
        for (d, s, at) in shop_emitters(&root) {
            assert_eq!(loaded.places().emitter_delta(&d, s, at), None);
        }
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_moved_garage_moves_its_trigger_marker_gps_and_emitters() {
        let _l = mod_packs::test_lock();
        let root = crate::testkit::game_root();
        let orig = RouteTriggers::original_records(&root);
        let crib = bin_hash("TRIGGER_CRIB");
        let was = orig.iter().find(|(_, t)| t.name == crib).expect("the garage's trigger").1;
        let marker_was = ob_map::frontend::career::routes::load_markers(&ob_core::game_fs::path(
            &root,
            "TRACKS/ROUTESL4RA/TrackPosMarkersFreeRoam.bin",
        ))
        .unwrap()
        .into_iter()
        .find(|m| m.name == bin_hash("CRIB_1"))
        .expect("the garage's marker");
        let (nx, ny, nz) = (was.position.x + 200.0, was.position.y - 120.5, was.position.z + 2.0);
        let _p = Pack::with(
            "garage",
            &[
                ("CRIB_1", "x", &nx.to_string(), Some(&was.position.x.to_string())),
                ("CRIB_1", "y", &ny.to_string(), None),
                ("CRIB_1", "z", &nz.to_string(), None),
                ("CRIB_1", "heading", "90.0", None),
                ("NO_SUCH_PLACE", "x", "1.0", None),
            ],
        );
        let d = Vec3::new(nx - was.position.x, ny - was.position.y, nz - was.position.z);
        let moved = RouteTriggers::load(&root);
        let t = moved.find(crib).expect("moved garage");
        assert_eq!(t.position, was.position + d);
        assert_eq!((t.min, t.max), (was.min + d.truncate(), was.max + d.truncate()));
        assert_eq!(t.points, was.points);
        for k in 0..usize::from(t.points) {
            assert_eq!(t.polygon[k], was.polygon[k] + d.truncate());
        }
        assert_eq!(t.gps, (was.gps + d).round(), "the GPS point keeps its offset from the place");
        // The prompt (the trigger's box), the minimap icon (its centre) and the GPS all read this trigger.
        let centre = (t.min + t.max) * 0.5;
        assert!(t.contains(centre) == was.contains((was.min + was.max) * 0.5));
        assert!(!was.contains(centre), "the old place no longer holds the new box's centre");
        // Everything else stays.
        let others: Vec<String> = moved.iter().filter(|t| t.name != crib).map(dump).collect();
        assert_eq!(others, orig.iter().filter(|(_, t)| t.name != crib).map(|(_, t)| dump(t)).collect::<Vec<_>>());
        // The marker the car is placed by.
        let markers = load_free_roam_markers(&root).unwrap();
        let m = markers.iter().find(|m| m.name == bin_hash("CRIB_1")).unwrap();
        assert_eq!(m.position, marker_was.position + d);
        assert!((m.heading - std::f32::consts::FRAC_PI_2).abs() < 1e-3, "{}", m.heading);
        assert_eq!(markers.len(), 8 + 1 + 23, "no marker added or lost: grid, start line, shops");
        // The garage's emitters (4 on FREE_ROAM, 4 on FREE_ROAM_STAGE0) move, no other shop's does.
        let places = moved.places();
        assert_eq!(places.moves.len(), 1, "the unknown place is left out");
        let mut garage_moved = 0;
        for (desc, switch, at) in shop_emitters(&root) {
            match places.emitter_delta(&desc, switch, at) {
                Some(by) => {
                    assert!(desc.starts_with("XEE_Event_GARAGE_"), "only the garage's emitters follow, not {desc}");
                    assert_eq!(by, d);
                    garage_moved += 1;
                }
                None => assert!(
                    !desc.starts_with("XEE_Event_GARAGE_"),
                    "a garage emitter was left behind: {desc} at {at:?}"
                ),
            }
        }
        assert_eq!(garage_moved, 8, "four on FREE_ROAM, four on FREE_ROAM_STAGE0");
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_stale_guard_and_an_unknown_place_leave_everything_alone() {
        let _l = mod_packs::test_lock();
        let root = crate::testkit::game_root();
        let orig = RouteTriggers::original_records(&root);
        let _p = Pack::with("stale", &[("CRIB_1", "x", "5.0", Some("-1.0")), ("NO_SUCH_PLACE", "y", "2.0", None)]);
        assert!(Places::load(&root).is_empty());
        let moved = RouteTriggers::load(&root);
        assert_eq!(moved.iter().map(dump).collect::<Vec<_>>(), orig.iter().map(|(_, t)| dump(t)).collect::<Vec<_>>());
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn a_race_start_moves_by_its_trigger_and_a_car_lot_by_its_shop() {
        let _l = mod_packs::test_lock();
        let root = crate::testkit::game_root();
        let orig = RouteTriggers::original_records(&root);
        let ev = orig.iter().find(|(k, t)| *k == 13 && t.name == bin_hash("EV_01")).expect("EV_01").1;
        let lot = orig.iter().find(|(k, t)| *k == 14 && t.name == bin_hash("TRIGGER_CC_CAR_LOT_1")).expect("the lot").1;
        let _p = Pack::with(
            "start",
            &[
                ("EV_01", "x", &(ev.position.x + 10.0).to_string(), None),
                ("EV_01", "gps.x", "7.0", None),
                ("EV_01", "heading", "10.0", None),
                ("CC_CAR_LOT_1", "y", &(lot.position.y + 30.0).to_string(), None),
            ],
        );
        let moved = RouteTriggers::load(&root);
        let e = moved.find(bin_hash("EV_01")).unwrap();
        assert_eq!(e.position, ev.position + Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(e.gps.x, (ev.gps.x + 10.0 + (7.0 - (ev.gps.x - ev.position.x))).round());
        assert_eq!(e.gps.y, ev.gps.y);
        let l = moved.find(bin_hash("TRIGGER_CC_CAR_LOT_1")).unwrap();
        assert_eq!(l.position, lot.position + Vec3::new(0.0, 30.0, 0.0));
        let by_name = |n: &str| moved.places().moves.iter().find(|m| m.name == n).cloned().unwrap();
        assert_eq!(
            (by_name("EV_01").marker, by_name("EV_01").heading),
            (0, None),
            "a race start has no marker to turn"
        );
        assert!(by_name("CC_CAR_LOT_1").shop);
    }
}
