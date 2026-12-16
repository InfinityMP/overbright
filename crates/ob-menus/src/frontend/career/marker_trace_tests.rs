//! The place markers' records as the trace reads them (#183, the markers,
//! docs/modding/asset-format/career.md "Place markers"): every shop, the
//! garage and the car lots have a kind-14 route trigger named
//! `TRIGGER_<name>` (shop +0x3C) and a TrackPosMarkersFreeRoam.bin marker
//! named by the shop's hash (+0x38); every event but the D-Day pair has a
//! kind-13 route trigger (+0x28); every track of the eight regions has its
//! eight-slot start grid and start line in TrackPosMarkersAll.bin. A
//! moved-places overlay must keep these links.

use super::*;
use crate::testkit;

use ob_map::frontend::career::routes::load_markers;

const REGIONS: [&str; 8] = ["L4RA", "L4RB", "L4RC", "L4RD", "L4RF", "L4RG", "L4RH", "L4RR"];

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_shop_garage_and_car_lot_has_its_trigger_and_marker() {
    let root = testkit::game_root();
    let data = CareerData::load(&root).expect("career");
    let shops14 = triggers::RouteTriggers::load_kind(&root, 14);
    let free =
        load_markers(&ob_core::game_fs::path(&root, "TRACKS/ROUTESL4RA/TrackPosMarkersFreeRoam.bin")).expect("markers");
    assert_eq!(data.shops.len(), 24);
    let mut placed = 0;
    for s in &data.shops {
        assert_eq!(s.hash, bin_hash(&s.name), "{}: +0x38 is the name's hash", s.name);
        if s.name == "THE_UNIQUES_SHOP" {
            // Kind 6: no trigger, no marker; the parts open through challenges.
            assert!(shops14.iter().all(|t| t.name != s.trigger), "{}", s.name);
            assert!(free.iter().all(|m| m.name != s.hash), "{}", s.name);
            continue;
        }
        let want = if s.kind == 0 { "TRIGGER_CRIB".to_string() } else { format!("TRIGGER_{}", s.name) };
        assert_eq!(s.trigger, bin_hash(&want), "{}: +0x3C", s.name);
        let n = shops14.iter().filter(|t| t.name == s.trigger).count();
        assert_eq!(n, 1, "{}: one kind-14 route trigger", s.name);
        let m = free.iter().filter(|m| m.name == s.hash).count();
        assert_eq!(m, 1, "{}: one free-roam marker", s.name);
        placed += 1;
    }
    assert_eq!(placed, 23);
    assert_eq!(shops14.len(), 23, "every kind-14 trigger is a shop's");
    // The garage (kind 0) and the three car lots (kind 4).
    let kinds = |k: u8| data.shops.iter().filter(|s| s.kind == k).count();
    assert_eq!((kinds(0), kinds(4)), (1, 3));
    // Only free roam's region holds shop triggers.
    for r in &REGIONS[1..] {
        assert!(triggers::RouteTriggers::load_kind_in(&root, r, 14).is_empty(), "{r}");
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_event_but_dday_has_a_race_start_trigger() {
    let root = testkit::game_root();
    let data = CareerData::load(&root).expect("career");
    let t13 = triggers::RouteTriggers::load_kind(&root, 13);
    let missing: Vec<&str> =
        data.events.iter().filter(|e| !t13.iter().any(|t| t.name == e.marker)).map(|e| e.name.as_str()).collect();
    assert_eq!(missing, ["DDAY_EVENT_A", "DDAY_EVENT_B"]);
    let used: std::collections::HashSet<u32> = data.events.iter().map(|e| e.marker).collect();
    assert_eq!(t13.iter().filter(|t| used.contains(&t.name)).count(), 116, "kind-13 triggers that place events");
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_track_of_the_eight_regions_has_its_start_grid() {
    let root = testkit::game_root();
    let (grid, line) = (bin_hash("ForwardStartingPosition"), bin_hash("ForwardStartLine"));
    for r in REGIONS {
        let dir = format!("TRACKS/ROUTES{r}");
        let all = load_markers(&ob_core::game_fs::path(&root, &format!("{dir}/TrackPosMarkersAll.bin"))).expect(r);
        let mut tracks: Vec<u16> = all.iter().filter(|m| m.name == line).map(|m| m.track).collect();
        tracks.sort_unstable();
        tracks.dedup();
        assert!(!tracks.is_empty(), "{r}");
        for t in tracks {
            let mut slots: Vec<u32> = all.iter().filter(|m| m.name == grid && m.track == t).map(|m| m.slot).collect();
            slots.sort_unstable();
            assert!(slots.starts_with(&[0, 1, 2, 3, 4, 5, 6, 7]), "{r} {t}: slots {slots:?}");
        }
    }
}

/// #183, moved places: every shop emitter (glow, ring, smoke, icon) belongs to the shop whose route trigger is nearest, and
/// that shop is the kind its name says; a moved shop takes exactly its own with it. The stage-0 and stage-0A sets
/// are the garage's and the first car lot's.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_shop_emitter_has_one_owner_of_its_kind() {
    use std::collections::BTreeMap;
    let root = testkit::game_root();
    let data = CareerData::load(&root).expect("career");
    let world = ob_assets::world::World::load(&root, "L4RA").expect("L4RA");
    let originals = triggers::RouteTriggers::original_records(&root);
    let shops: Vec<(u32, glam::Vec2)> = originals.iter().filter(|(k, _)| *k == 14).map(|(_, t)| (t.name, t.position.truncate())).collect();
    // The family's shop kind (0x4ABFE0's prompt kinds: 0 garage, 1 graphics, 2 body, 3 performance, 4 car lot,
    // 5 specialties).
    let family = [("GARAGE", 0u8), ("GRAPHICS", 1), ("BODYSHOP", 2), ("PERFORMANCE", 3), ("CARLOT", 4), ("SPECIALTIES", 5)];
    let switches: Vec<u32> = ["FREE_ROAM", "FREE_ROAM_STAGE0", "FREE_ROAM_STAGE0A"].iter().map(|n| bin_hash(n)).collect();
    let mut owned: BTreeMap<(String, u32), usize> = BTreeMap::new();
    let mut total = 0;
    for p in world.placed_emitters.iter().filter(|p| switches.contains(&p.switch)) {
        let Some(i) = world.emitters.by_hash(p.description) else { continue };
        let name = &world.emitters.descriptions[i].name;
        let Some(&(_, kind)) = family.iter().find(|(f, _)| name.starts_with(&format!("XEE_Event_{f}_"))) else { continue };
        let at = p.transform.w_axis.truncate().truncate();
        let (owner, dist) = shops.iter().map(|(h, q)| (*h, q.distance(at))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        assert!(dist <= ob_assets::frontend::career::places::EMITTER_REACH, "{name} is {dist} m from its shop");
        let shop = data.shops.iter().find(|s| s.trigger == owner).expect("a shop for the trigger");
        assert_eq!(shop.kind, kind, "{name} at {at:?} belongs to {} (kind {})", shop.name, shop.kind);
        *owned.entry((shop.name.clone(), p.switch)).or_default() += 1;
        total += 1;
    }
    // 24 + 16 + 16 + 20 + 12 + 4 on FREE_ROAM, the garage's 4 and the lot's 4 on stage 0, the lot's 4 on stage 0A.
    assert_eq!(total, 92 + 12);
    let garage = bin_hash("FREE_ROAM");
    assert_eq!(owned[&("CRIB_1".to_string(), garage)], 4, "the garage's glow on FREE_ROAM");
    assert_eq!(owned[&("CRIB_1".to_string(), bin_hash("FREE_ROAM_STAGE0"))], 4);
    assert_eq!(owned[&("CC_CAR_LOT_1".to_string(), bin_hash("FREE_ROAM_STAGE0A"))], 4);
}
