//! The districts of free roam as records (docs/modding/asset-format/career.md §12.6, record overlay kind `district`,
//! `records/district.toml`): which of the game's neighbourhood names a district carries and the corners of its
//! outline. A district is a route trigger of kind 0x11, not one record of a table, so (like a place) the record is
//! built when the game starts and the overlay's fields change it. Only what the game reads is a field: its ground
//! box follows from the corners, and nothing reads the record's height, direction or GPS point.
//!
//! The corners of one outline belong together: "corner 4" of an outline with another number of corners is another
//! corner. So while no pack changes the number, two packs may move different corners of one district and both
//! apply; when one changes it, the strongest pack that touches the outline gives the whole outline and the weaker
//! ones' corners are left out with a message (`REC.8`, [`left_out`]). The name is a value of its own.

use crate::records::{Entry, Field, File, Ty, field, read};
use crate::{Refusal, Rule};

/// The kind of the districts.
pub const DISTRICT: &str = "district";
/// The names a district can carry: none, or one of the thirteen of the game's table (0x800C38, in its order).
/// Another name has no text, so the game would announce nothing.
pub const NAMES: [&str; 14] = [
    "none",
    "JACKSON_HEIGHTS",
    "PIGEON_PARK",
    "BEACON_HILL_EAST",
    "BEACON_HILL_WEST",
    "HOTELS",
    "FINANCE",
    "FORT_UNION",
    "EL_NORTE",
    "SOUTH_MARKET",
    "STADIUM",
    "AIRPORT",
    "COAL_HARBOUR_EAST",
    "COAL_HARBOUR_WEST",
];
/// The fewest corners that enclose an area, and the most a route trigger's polygon is read with.
pub const MIN_CORNERS: usize = 3;
pub const MAX_CORNERS: usize = 16;
/// Where a district's name stands in its built record, and the record's size.
pub const NAME_AT: usize = 0x84;
pub const SIZE: usize = 0xA4;
/// How far from the world's origin a corner may stand, in metres.
const SPAN: f64 = 100_000.0;

/// The key of corner `k`'s `x` or `y`.
pub fn corner_key(k: usize, axis: char) -> String {
    format!("p.{k}.{axis}")
}

/// Whether `key` is part of the outline (the number of corners, or a corner).
pub fn is_outline(key: &str) -> bool {
    key == "points" || key.starts_with("p.")
}

pub(crate) fn fields() -> Vec<Field> {
    let f = |key: String, label: String, unit: &'static str, offset: usize, ty: Ty, min: f64, max: f64| Field {
        key,
        label,
        group: "district",
        unit,
        offset,
        ty,
        min: Some(min),
        max: Some(max),
    };
    let last = NAMES.len() as f64 - 1.0;
    let mut out = vec![
        f("name".into(), "Name".into(), "", 0, Ty::Word(&NAMES), 0.0, last),
        f("points".into(), "Corners".into(), "", 1, Ty::U8, MIN_CORNERS as f64, MAX_CORNERS as f64),
    ];
    for k in 0..MAX_CORNERS {
        for (i, axis) in ['x', 'y'].into_iter().enumerate() {
            let label = format!("Corner {} {axis}", k + 1);
            out.push(f(corner_key(k, axis), label, "m", 4 + k * 8 + i * 4, Ty::F32, -SPAN, SPAN));
        }
    }
    out
}

/// The outline entries of `layers` (the packs' files, weakest first) that do not apply to the district `name`, as
/// (layer, field, why). `original` is its built record.
///
/// With no change of the number of corners: none (each corner applies on its own). Otherwise one pack gives the
/// outline: the strongest that has a part of it. A pack that changes the number gives its outline whole or not at
/// all, so when one of its guards does not match this install the next weaker pack is asked.
pub(crate) fn left_out(layers: &[(String, File)], name: &str, original: &[u8]) -> Vec<(usize, String, Refusal)> {
    let outline = |f: &File| -> Vec<Entry> {
        let of = |e: &&Entry| e.record == name && is_outline(&e.field);
        f.entries.iter().filter(of).cloned().collect()
    };
    let parts: Vec<(usize, Vec<Entry>)> =
        layers.iter().enumerate().map(|(i, (_, f))| (i, outline(f))).filter(|(_, e)| !e.is_empty()).collect();
    let reshapes = |e: &[Entry]| e.iter().any(|e| e.field == "points");
    if !parts.iter().any(|(_, e)| reshapes(e)) {
        return Vec::new();
    }
    let stale = |e: &Entry| {
        let Some(f) = field(DISTRICT, &e.field) else { return false };
        e.guard.is_some_and(|g| !crate::records::same(f, g, read(f, original)))
    };
    let mut out = Vec::new();
    let mut winner: Option<&str> = None;
    for (i, entries) in parts.iter().rev() {
        let why = match winner {
            Some(w) => format!("the pack `{w}` gives the whole outline of {name}, so this pack's corners are left out"),
            None if reshapes(entries) && entries.iter().any(stale) => {
                format!("the outline of {name} was made for other corners than this install has")
            }
            None => {
                winner = Some(&layers[*i].0);
                continue;
            }
        };
        for e in entries {
            out.push((*i, e.field.clone(), Refusal::new(Rule::Rec8, why.clone()).in_field(&e.field)));
        }
    }
    out
}

/// The pack of `layers` that gives the whole outline of the district `name` when one changes its number of corners.
pub(crate) fn outline_pack<'a>(layers: &'a [(String, File)], name: &str) -> Option<&'a str> {
    let mine = |f: &'a File| f.entries.iter().filter(move |e| e.record == name && is_outline(&e.field));
    if !layers.iter().any(|(_, f)| mine(f).any(|e| e.field == "points")) {
        return None;
    }
    layers.iter().rev().find(|(_, f)| mine(f).next().is_some()).map(|(p, _)| p.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::{SCHEMA, Stack, catalog, parse, record_name, record_size, render, write};

    /// A square of 10 m at the origin named AIRPORT, its record named `name`.
    fn square(name: &str) -> Vec<u8> {
        let mut r = vec![0u8; SIZE];
        let mut put = |k: &str, v: f64| write(field(DISTRICT, k).unwrap(), &mut r, v);
        put("name", 11.0);
        put("points", 4.0);
        for (k, (x, y)) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)].into_iter().enumerate() {
            put(&corner_key(k, 'x'), x);
            put(&corner_key(k, 'y'), y);
        }
        r[NAME_AT..NAME_AT + name.len()].copy_from_slice(name.as_bytes());
        r
    }

    fn get(r: &[u8], key: &str) -> f64 {
        read(field(DISTRICT, key).unwrap(), r)
    }

    fn file(sets: &[(&str, &str, Option<&str>)]) -> File {
        let mut t = format!("schema = \"{SCHEMA}\"\nkind = \"district\"\n");
        for (k, v, g) in sets {
            t += &format!("[[set]]\nrecord = \"AIRPORT\"\nfield = \"{k}\"\nvalue = {v}\n");
            if let Some(g) = g {
                t += &format!("guard = {g}\n");
            }
        }
        parse(DISTRICT, t.as_bytes()).unwrap()
    }

    #[test]
    fn a_district_file_holds_words_and_corners_and_round_trips() {
        let c = catalog(DISTRICT);
        assert_eq!(c.len(), 2 + 2 * MAX_CORNERS);
        assert!(c.iter().all(|f| f.offset + f.ty.size() <= NAME_AT));
        assert_eq!(record_size(DISTRICT), SIZE);
        assert_eq!(record_name(DISTRICT, &square("AIRPORT")), "AIRPORT");
        let f = file(&[("name", "\"HOTELS\"", Some("\"AIRPORT\"")), ("p.1.x", "12.5", Some("10.0"))]);
        let text = render(&f);
        assert!(text.contains("value = \"HOTELS\"\nguard = \"AIRPORT\""), "{text}");
        assert_eq!(parse(DISTRICT, text.as_bytes()).unwrap(), f);
        let mut s = Stack::new();
        s.push("p", f);
        let base = square("AIRPORT");
        let mut r = base.clone();
        assert!(s.apply(DISTRICT, &mut r).is_empty());
        assert_eq!((get(&r, "name"), get(&r, "p.1.x"), get(&r, "p.1.y")), (5.0, 12.5, 0.0));
        // Another district is not touched.
        let mut other = square("HOTELS");
        s.apply(DISTRICT, &mut other);
        assert_eq!(other, square("HOTELS"));
    }

    #[test]
    fn wrong_values_and_unknown_versions_are_refused() {
        let rule = |schema: &str, field: &str, v: &str| {
            let t = format!(
                "schema = \"{schema}\"\nkind = \"district\"\n[[set]]\nrecord = \"X\"\nfield = \"{field}\"\nvalue = {v}\n"
            );
            parse(DISTRICT, t.as_bytes()).unwrap_err().rule
        };
        assert_eq!(rule(SCHEMA, "name", "\"GOTHAM\""), Rule::Rec3);
        assert_eq!(rule(SCHEMA, "name", "3"), Rule::Rec3);
        assert_eq!(rule(SCHEMA, "points", "2"), Rule::Rec3);
        assert_eq!(rule(SCHEMA, "points", "17"), Rule::Rec3);
        assert_eq!(rule(SCHEMA, "p.16.x", "1.0"), Rule::Rec2);
        assert_eq!(rule(SCHEMA, "p.0.x", "200000.0"), Rule::Rec3);
        assert_eq!(rule(SCHEMA, "z", "1.0"), Rule::Rec2);
        assert_eq!(rule("ob.record-overlay/2.0", "points", "4"), Rule::Conv3);
    }

    #[test]
    fn corners_merge_one_by_one_until_a_pack_changes_their_number() {
        let base = square("AIRPORT");
        let moves = file(&[("p.0.x", "-5.0", Some("0.0")), ("name", "\"HOTELS\"", None)]);
        let mut s = Stack::new();
        s.push("weak", moves.clone());
        s.push("strong", file(&[("p.2.y", "15.0", Some("10.0"))]));
        let mut r = base.clone();
        assert!(s.apply(DISTRICT, &mut r).is_empty());
        assert_eq!((get(&r, "p.0.x"), get(&r, "p.2.y")), (-5.0, 15.0), "both apply");
        assert_eq!(s.winner("AIRPORT", "p.0.x"), Some(("weak", -5.0)));
        // A stronger pack with another number of corners gives the whole outline; the weaker one's name stays.
        let five = file(&[("points", "5", Some("4")), ("p.4.x", "-2.0", Some("0.0")), ("p.4.y", "5.0", Some("0.0"))]);
        let mut s = Stack::new();
        s.push("weak", moves.clone());
        s.push("strong", five.clone());
        let mut r = base.clone();
        let skipped = s.apply(DISTRICT, &mut r);
        assert_eq!(
            skipped.iter().map(|s| (s.pack.as_str(), s.refusal.rule)).collect::<Vec<_>>(),
            [("weak", Rule::Rec8)]
        );
        assert!(skipped[0].refusal.message.contains("strong"), "{}", skipped[0].refusal);
        assert_eq!((get(&r, "points"), get(&r, "p.0.x"), get(&r, "p.4.x"), get(&r, "name")), (5.0, 0.0, -2.0, 5.0));
        assert_eq!((s.winner("AIRPORT", "p.0.x"), s.winner("AIRPORT", "points")), (None, Some(("strong", 5.0))));
        // The other way round the mover's corners were made for the game's four, so the reshaped outline is left out.
        let mut s = Stack::new();
        s.push("weak", five);
        s.push("strong", moves);
        let mut r = base.clone();
        assert_eq!(s.apply(DISTRICT, &mut r).len(), 3);
        assert_eq!((get(&r, "points"), get(&r, "p.0.x")), (4.0, -5.0));
    }

    #[test]
    fn a_new_outline_applies_whole_or_not_at_all() {
        let base = square("AIRPORT");
        let mut s = Stack::new();
        s.push("weak", file(&[("p.0.x", "-5.0", Some("0.0"))]));
        s.push("stale", file(&[("points", "3", Some("4")), ("p.1.x", "8.0", Some("9.0"))]));
        let mut r = base.clone();
        let skipped = s.apply(DISTRICT, &mut r);
        assert!(skipped.iter().all(|s| s.pack == "stale" && s.refusal.rule == Rule::Rec8) && skipped.len() == 2);
        assert_eq!((get(&r, "points"), get(&r, "p.1.x"), get(&r, "p.0.x")), (4.0, 10.0, -5.0));
    }
}
