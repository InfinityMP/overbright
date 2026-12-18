//! The Changes rows of the moved places and edited districts (`records/place.toml`, `records/district.toml`): one row
//! per place or district a mod changes, one value per field, with the winner when another mod gives the same value.
//! An outline is one value: its corners belong together (docs/modding/asset-format/career.md §12.6), so it is given
//! back whole. The original's value is the entry's guard (Studio always writes it).

use ob_asset_format::districts::{DISTRICT, is_outline};
use ob_asset_format::records::{self as rec, Entry, File, PLACE};

use super::{Clash, From, Row, Value};
use crate::records::{file_of, key_of, read};

/// The kinds these rows are of.
pub const KINDS: [&str; 2] = [PLACE, DISTRICT];
/// The value a district's corners are shown as.
pub const OUTLINE: &str = "outline";

/// Whether `kind` is one of [`KINDS`].
pub fn is(kind: &str) -> bool {
    KINDS.contains(&kind)
}

/// The overlays of [`KINDS`] as the documents `doc` gives have them (an absent or unreadable one is empty).
pub fn files(doc: impl Fn(&str) -> Option<String>) -> Vec<File> {
    KINDS.iter().map(|k| read(k, &doc(file_of(k)).unwrap_or_default()).unwrap_or_else(|_| File::new(k))).collect()
}

/// The name of the value an entry is part of.
fn value_of(kind: &str, field: &str) -> &'static str {
    if kind == DISTRICT && is_outline(field) {
        return OUTLINE;
    }
    rec::field(kind, field).map_or("", |f| f.key.as_str())
}

/// The records a file names, with their entries grouped by value, in the file's order.
fn grouped(f: &File) -> Vec<(String, Vec<(&'static str, Vec<&Entry>)>)> {
    let mut out: Vec<(String, Vec<(&'static str, Vec<&Entry>)>)> = Vec::new();
    for e in &f.entries {
        let i = out.iter().position(|(r, _)| *r == e.record).unwrap_or_else(|| {
            out.push((e.record.clone(), Vec::new()));
            out.len() - 1
        });
        let (name, values) = (value_of(&f.kind, &e.field), &mut out[i].1);
        match values.iter_mut().find(|(n, _)| *n == name) {
            Some((_, list)) => list.push(e),
            None => values.push((name, vec![e])),
        }
    }
    out
}

/// A value as a row shows it: an outline in words, any other as it is.
fn shown(kind: &str, name: &str, entries: &[&Entry]) -> Option<toml::Value> {
    if name == OUTLINE {
        let mut corners: Vec<usize> = entries
            .iter()
            .filter_map(|e| e.field.strip_prefix("p.")?.split('.').next()?.parse::<usize>().ok())
            .map(|k| k + 1)
            .collect();
        corners.dedup();
        let n = entries.iter().find(|e| e.field == "points").map(|e| e.value as usize);
        let list = corners.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
        return Some(toml::Value::String(match n {
            Some(n) => format!("{n} corners"),
            None if corners.len() == 1 => format!("corner {list} moved"),
            None => format!("corners {list} moved"),
        }));
    }
    let e = entries.first()?;
    rec::field(kind, &e.field).map(|f| rec::toml_of(f, e.value))
}

fn original(kind: &str, name: &str, entries: &[&Entry]) -> Option<toml::Value> {
    if name == OUTLINE {
        return Some(toml::Value::String("the game's".into()));
    }
    let e = entries.first()?;
    rec::field(kind, &e.field).zip(e.guard).map(|(f, g)| rec::toml_of(f, g))
}

/// Whether `b` (a stronger mod's entries) takes a value `a` gives: the same field, or the outline when either
/// changes the number of corners (the strongest outline then applies whole).
fn takes(name: &str, a: &[&Entry], b: &[&Entry]) -> bool {
    let reshapes = |l: &[&Entry]| l.iter().any(|e| e.field == "points");
    if name == OUTLINE && (reshapes(a) || reshapes(b)) {
        return true;
    }
    a.iter().any(|x| b.iter().any(|y| x.field == y.field))
}

fn of<'a>(f: &'a File, record: &str, name: &str) -> Vec<&'a Entry> {
    f.entries.iter().filter(|e| e.record == record && value_of(&f.kind, &e.field) == name).collect()
}

/// The rows of `mine`, with the mods above it (`above`: each one's overlay of the same kind, strongest last).
pub fn rows(mine: &File, above: &[(String, File)]) -> Vec<Row> {
    let Some(kind) = crate::records::kind(&mine.kind) else { return Vec::new() };
    grouped(mine)
        .into_iter()
        .map(|(record, values)| {
            let values = values
                .into_iter()
                .map(|(name, entries)| {
                    let yours = shown(kind, name, &entries);
                    let top = above.iter().rev().find_map(|(p, f)| {
                        let theirs = of(f, &record, name);
                        takes(name, &entries, &theirs).then(|| (p.clone(), shown(kind, name, &theirs)))
                    });
                    let (from, game) = match top {
                        Some((p, v)) => (From::Other(p), v),
                        None => (From::Yours, yours.clone()),
                    };
                    Value { field: name.into(), from, game, yours, original: original(kind, name, &entries) }
                })
                .collect();
            Row { kind, key: key_of(kind, &record), added: false, values }
        })
        .collect()
}

/// The rows a step changed from `before` to `after`: what `after` gives, and the values it no longer gives with the
/// original's in their place.
pub fn compare(before: &File, after: &File) -> Vec<Row> {
    let Some(kind) = crate::records::kind(&after.kind) else { return Vec::new() };
    let mut out: Vec<Row> = rows(after, &[]);
    for r in &mut out {
        let record = r.key.split_once(':').map_or("", |k| k.1).to_string();
        r.values.retain(|v| of(before, &record, &v.field) != of(after, &record, &v.field));
    }
    for (record, values) in grouped(before) {
        for (name, entries) in values {
            if !of(after, &record, name).is_empty() {
                continue;
            }
            let was = original(kind, name, &entries);
            let v = Value { field: name.into(), from: From::Original, game: was.clone(), yours: None, original: was };
            let key = key_of(kind, &record);
            match out.iter_mut().find(|r| r.key == key) {
                Some(r) => r.values.push(v),
                None => out.push(Row { kind, key, added: false, values: vec![v] }),
            }
        }
    }
    out.retain(|r| !r.values.is_empty());
    out
}

/// The values `yours` gives that another mod of `layers` (weakest first, one kind) also gives.
pub fn clashes(layers: &[(String, File)], yours: &str) -> Vec<Clash> {
    let Some((_, mine)) = layers.iter().find(|(p, _)| p == yours) else { return Vec::new() };
    let Some(kind) = crate::records::kind(&mine.kind) else { return Vec::new() };
    let mut out = Vec::new();
    for (record, values) in grouped(mine) {
        for (name, entries) in values {
            let gives: Vec<(&String, Vec<&Entry>)> = layers.iter().map(|(p, f)| (p, of(f, &record, name))).collect();
            let hit =
                |(p, e): &&(&String, Vec<&Entry>)| *p == yours || takes(name, &entries, e) || takes(name, e, &entries);
            let same: Vec<_> = gives.iter().filter(|g| !g.1.is_empty()).filter(hit).collect();
            let Some((top, _)) = same.last().filter(|_| same.len() > 1) else { continue };
            let mut stack = vec![(String::new(), original(kind, name, &entries))];
            stack.extend(
                gives
                    .iter()
                    .map(|g| (g.0.clone(), same.iter().any(|s| s.0 == g.0).then(|| shown(kind, name, &g.1)).flatten())),
            );
            out.push(Clash {
                kind,
                key: key_of(kind, &record),
                field: name.into(),
                stack,
                winner: if *top == yours { From::Yours } else { From::Other(top.to_string()) },
            });
        }
    }
    out
}

/// `file` without the values `picks` names (row key, value; an empty value is the whole row); None when it has none
/// of them.
pub fn reset(file: &File, picks: &[(String, String)]) -> Option<File> {
    let mut out = file.clone();
    out.entries.retain(|e| {
        let key = key_of(&file.kind, &e.record);
        !picks.iter().any(|(k, f)| *k == key && (f.is_empty() || f == value_of(&file.kind, &e.field)))
    });
    (out.entries.len() != file.entries.len()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(kind: &str, sets: &[(&str, &str, f64, f64)]) -> File {
        let mut f = File::new(kind);
        for (r, k, v, g) in sets {
            f.set(r, k, *v, Some(*g)).unwrap();
        }
        f
    }

    #[test]
    fn a_row_per_district_with_its_outline_as_one_value() {
        let mine = file(
            DISTRICT,
            &[("AIRPORT", "p.0.x", 5.0, 0.0), ("AIRPORT", "p.2.y", 7.0, 1.0), ("AIRPORT", "name", 5.0, 11.0)],
        );
        let r = rows(&mine, &[]);
        assert_eq!((r.len(), r[0].kind, r[0].key.as_str()), (1, DISTRICT, "district:AIRPORT"));
        let text = |v: &Option<toml::Value>| v.as_ref().and_then(|v| v.as_str()).unwrap().to_string();
        assert_eq!(text(&r[0].values[0].yours), "corners 1, 3 moved");
        assert_eq!((text(&r[0].values[1].yours), text(&r[0].values[1].original)), ("HOTELS".into(), "AIRPORT".into()));
        // Another corner of a mod above is no clash; another number of corners takes the outline.
        let other = file(DISTRICT, &[("AIRPORT", "p.1.x", 5.0, 0.0)]);
        assert_eq!(rows(&mine, &[("b".into(), other.clone())])[0].values[0].from, From::Yours);
        assert!(clashes(&[("a".into(), mine.clone()), ("b".into(), other)], "a").is_empty());
        let shape = file(DISTRICT, &[("AIRPORT", "points", 5.0, 6.0)]);
        let r = rows(&mine, &[("b".into(), shape.clone())]);
        assert_eq!((r[0].values[0].from.clone(), r[0].values[1].from.clone()), (From::Other("b".into()), From::Yours));
        let c = clashes(&[("a".into(), mine.clone()), ("b".into(), shape)], "a");
        assert_eq!((c.len(), c[0].field.as_str(), c[0].winner.clone()), (1, OUTLINE, From::Other("b".into())));
        assert_eq!(c[0].stack.len(), 3);
        // Reset gives the outline back whole and keeps the name.
        let left = reset(&mine, &[("district:AIRPORT".into(), OUTLINE.into())]).unwrap();
        assert_eq!(left.entries.iter().map(|e| e.field.as_str()).collect::<Vec<_>>(), ["name"]);
        assert!(reset(&mine, &[("district:AIRPORT".into(), String::new())]).unwrap().entries.is_empty());
        assert!(reset(&mine, &[("district:HOTELS".into(), String::new())]).is_none());
    }

    #[test]
    fn a_step_shows_what_it_changed_and_what_it_gave_back() {
        let a = file(PLACE, &[("CRIB_1", "x", 5.0, 1.0), ("CRIB_1", "y", 6.0, 2.0)]);
        let b = file(PLACE, &[("CRIB_1", "x", 5.0, 1.0), ("EV_12", "x", 9.0, 8.0)]);
        let r = compare(&a, &b);
        let brief: Vec<(&str, &str, bool)> = r
            .iter()
            .flat_map(|r| r.values.iter().map(|v| (r.key.as_str(), v.field.as_str(), v.yours.is_some())))
            .collect();
        assert_eq!(brief, [("place:CRIB_1", "y", false), ("place:EV_12", "x", true)]);
        assert!(compare(&a, &a).is_empty());
    }
}
