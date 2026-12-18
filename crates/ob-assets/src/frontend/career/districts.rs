//! Edited districts (docs/modding/asset-format/career.md §12.6, record overlay kind `district`): a pack gives a
//! neighbourhood of free roam another outline or another of the game's names, and everything the game does with a
//! district follows, because it all starts from the zone the car is in (0x5EB050): the name shown on screen on
//! driving in (0x4A9E70), Rachel's line for the neighbourhood and the choice of it (0x525660).
//!
//! A district is a route trigger of kind 0x11 of the region's Paths file. With no `records/district.toml` in a
//! mounted pack nothing in this module runs and every byte is the original's. The order of the records stays the
//! file's: where two outlines overlap the first one is the zone, as 0x5D9C00 finds it.
//!
//! The overlay names a district by the game's name for it (`AIRPORT`), [`UNNAMED`] for the one whose record names
//! nothing, or its hash (`ZONE_1234ABCD`) when the region's file has a name the game's table lacks; a second record
//! with the same name is `AIRPORT#2`. The names are the original records', so a renamed district keeps its own.

use std::path::Path;

use glam::Vec2;
use ob_asset_format::districts::{MAX_CORNERS, NAME_AT, NAMES, SIZE, corner_key};
use ob_asset_format::records as rec;
use ob_formats::formats::hash::bin_hash;

use super::triggers::{RouteTriggers, Trigger};

/// The overlay's name for the district whose record names nothing (+0x30 is 0).
pub const UNNAMED: &str = "UNNAMED";

/// The place of a record's name hash among [`NAMES`] (0: none of the game's names).
fn word_of(hash: u32) -> usize {
    NAMES.iter().skip(1).position(|n| bin_hash(n) == hash).map_or(0, |i| i + 1)
}

/// The names the overlay knows the districts `zones` (the original records, in the file's order) by.
pub fn names(zones: &[Trigger]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(zones.len());
    for t in zones {
        let base = match (word_of(t.name), t.name) {
            (0, 0) => UNNAMED.to_string(),
            (0, h) => format!("ZONE_{h:08X}"),
            (w, _) => NAMES[w].to_string(),
        };
        let same = out.iter().filter(|n| n.split('#').next() == Some(&base)).count();
        out.push(if same == 0 { base } else { format!("{base}#{}", same + 1) });
    }
    out
}

/// The corners the game tests a trigger by: its polygon, or its ground box's four corners when it has none.
pub fn outline(t: &Trigger) -> Vec<Vec2> {
    if t.points > 0 {
        return t.polygon[..usize::from(t.points)].to_vec();
    }
    vec![t.min, Vec2::new(t.max.x, t.min.y), t.max, Vec2::new(t.min.x, t.max.y)]
}

fn value(record: &[u8], key: &str) -> f64 {
    rec::read(rec::field(rec::DISTRICT, key).expect("a district field"), record)
}

/// The built `district` record of an original trigger: what the overlay's fields change and its guards are written
/// against.
pub fn original_record(t: &Trigger, name: &str) -> Vec<u8> {
    let mut record = vec![0u8; SIZE];
    let mut put = |key: &str, v: f64| {
        rec::write(rec::field(rec::DISTRICT, key).expect("a district field"), &mut record, v);
    };
    let corners = outline(t);
    put("name", word_of(t.name) as f64);
    put("points", corners.len() as f64);
    for (k, p) in corners.iter().take(MAX_CORNERS).enumerate() {
        put(&corner_key(k, 'x'), f64::from(p.x));
        put(&corner_key(k, 'y'), f64::from(p.y));
    }
    let n = name.len().min(SIZE - NAME_AT - 1);
    record[NAME_AT..NAME_AT + n].copy_from_slice(&name.as_bytes()[..n]);
    record
}

/// The corners a built record holds.
pub fn corners_of(record: &[u8]) -> Vec<Vec2> {
    let n = (value(record, "points") as usize).min(MAX_CORNERS);
    let at = |k, axis| value(record, &corner_key(k, axis)) as f32;
    (0..n).map(|k| Vec2::new(at(k, 'x'), at(k, 'y'))).collect()
}

/// `t` with what differs between its built record `before` and the edited `after`: the name, and the polygon with
/// the ground box that holds it.
pub fn edited(t: &Trigger, before: &[u8], after: &[u8]) -> Trigger {
    let mut out = *t;
    let word = value(after, "name");
    if word != value(before, "name") {
        out.name = if word == 0.0 { 0 } else { bin_hash(NAMES[word as usize]) };
    }
    let corners = corners_of(after);
    if corners != corners_of(before) && !corners.is_empty() {
        out.points = corners.len() as u8;
        out.polygon = Default::default();
        out.polygon[..corners.len()].copy_from_slice(&corners);
        out.min = corners.iter().copied().fold(corners[0], Vec2::min);
        out.max = corners.iter().copied().fold(corners[0], Vec2::max);
    }
    out
}

/// The districts of the region as the game's own file holds them, with the overlay's names (no pack applied).
pub fn originals(root: &Path) -> Vec<(String, Trigger)> {
    let zones = RouteTriggers::original_zones(root);
    names(&zones).into_iter().zip(zones).collect()
}

/// Applies the mounted packs' `district` overlays to the kind-0x11 records. An entry whose district this install
/// lacks, or whose guard differs, is left out with a log line.
pub fn apply(zones: &mut [Trigger]) {
    if !crate::car::has_overlays(rec::DISTRICT) {
        return;
    }
    let names = names(zones);
    for n in crate::car::overlay_record_names(rec::DISTRICT).iter().filter(|n| !names.contains(n)) {
        log::warn!("record overlay: district {n}: this install has no such district");
    }
    for (t, name) in zones.iter_mut().zip(&names) {
        let before = original_record(t, name);
        let mut after = before.clone();
        crate::car::apply_overlays_of(rec::DISTRICT, &mut after);
        if after != before {
            *t = edited(t, &before, &after);
        }
    }
}

#[cfg(test)]
#[path = "districts_tests.rs"]
mod tests;
