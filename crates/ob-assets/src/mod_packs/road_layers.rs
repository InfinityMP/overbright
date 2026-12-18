//! A map mod's road edits as layer entries (layering.md §3, roads-ai.md §4): an original road is one item,
//! `<region>/<road>`, and each edit of it values of that item, so two mods that move one point of it clash on that
//! point and two that move different points do not. What a mod makes (a road, an inserted point, a join, the later
//! part of a split road) is its own, `<region>/<pack>:<id>`.

use ob_asset_format::layering::{Entry, Layer, Op};
use ob_formats::formats::route_edit::{Lanes, RoadEdit, RoadKey};
use ob_map::tools::map::format::MapMod;
use ob_map::tools::map::roads::{self, RoadChange};

use super::layers::round;

/// The kind's short name.
pub const ROAD: &str = "road";

fn list(v: &[f32]) -> toml::Value {
    toml::Value::Array(v.iter().map(|x| toml::Value::Float(round(*x, 0.001))).collect())
}

/// One edit as values of an item.
struct Part {
    key: String,
    /// The mod makes the item.
    added: bool,
    /// The item is taken out.
    disabled: bool,
    fields: Vec<(String, toml::Value)>,
    /// The original values at hand (a moved point's place).
    original: Vec<(String, toml::Value)>,
}

fn part(c: &RoadChange, pack: &str) -> Part {
    let region = c.region.to_ascii_uppercase();
    let key = |r: &RoadKey| match r {
        RoadKey::Original(n) => format!("{region}/{n}"),
        RoadKey::Added(id) => format!("{region}/{pack}:{id}"),
    };
    let name = |r: &RoadKey| toml::Value::String(r.to_string());
    let lanes = |l: &Lanes| {
        let mut v =
            vec![("lanes_forward".to_string(), list(&l.forward)), ("lanes_backward".to_string(), list(&l.backward))];
        v.extend(l.speed.map(|s| ("speed".to_string(), toml::Value::Float(round(s, 0.001)))));
        v.extend(l.racers.map(|r| ("racers".to_string(), toml::Value::Boolean(r))));
        v
    };
    let original = |road: u16| key(&RoadKey::Original(road));
    let own = |id: &str| key(&RoadKey::Added(id.to_string()));
    let s = |k: &str| k.to_string();
    let mut p = Part { key: String::new(), added: false, disabled: false, fields: Vec::new(), original: Vec::new() };
    match &c.edit {
        RoadEdit::Road { id, points, lanes: l, start, end } => {
            (p.key, p.added) = (own(id), true);
            p.fields.push((s("points"), toml::Value::Array(points.iter().map(|q| list(&q.position)).collect())));
            p.fields.push((s("widths"), toml::Value::Array(points.iter().map(|q| list(&q.width)).collect())));
            p.fields.extend(lanes(l));
            p.fields.extend(
                [("start", start), ("end", end)].into_iter().filter_map(|(k, r)| Some((s(k), name(r.as_ref()?)))),
            );
        }
        RoadEdit::Point { road, point, at, position, width, remove } => {
            p.key = original(*road);
            let n = format!("point_{point}");
            if *remove {
                p.fields.push((n.clone(), toml::Value::String("taken out".into())));
            }
            if let Some(q) = position {
                p.fields.push((n.clone(), list(q)));
            }
            if let Some(w) = width {
                p.fields.push((format!("width_{point}"), list(w)));
            }
            p.original.push((n, list(at)));
        }
        RoadEdit::Insert { id, road, after, position, width, .. } => {
            (p.key, p.added) = (own(id), true);
            p.fields = vec![
                (s("road"), toml::Value::String(road.to_string())),
                (s("after"), toml::Value::Integer(i64::from(*after))),
                (s("position"), list(position)),
                (s("width"), list(width)),
            ];
        }
        RoadEdit::Split { road, point, .. } => {
            p.key = original(*road);
            p.fields.push((format!("split_{point}"), toml::Value::Boolean(true)));
        }
        RoadEdit::Lanes { road, lanes: l, .. } => {
            p.key = key(road);
            p.fields = lanes(l);
        }
        RoadEdit::Remove { road, .. } => {
            p.key = key(road);
            p.disabled = true;
        }
        RoadEdit::Join { id, a, b, at } => {
            (p.key, p.added) = (own(id), true);
            p.fields = vec![(s("joins"), toml::Value::String(format!("{a} and {b}"))), (s("at"), list(at))];
        }
    }
    p
}

/// The mod's road edits as a layer, and what is known of the original roads they name.
pub fn road_layer(map: &MapMod, pack: &str) -> (Vec<(String, toml::Table)>, Layer) {
    let mut base: Vec<(String, toml::Table)> = Vec::new();
    let mut entries: Vec<Entry> = Vec::new();
    // The later part of a split road is the mod's own: its first edit adds it.
    for c in &map.roads {
        let p = part(c, pack);
        let own = p.added || p.key.contains(':');
        if !own {
            let known = match base.iter_mut().find(|b| b.0 == p.key) {
                Some(b) => b,
                None => {
                    base.push((p.key.clone(), toml::Table::new()));
                    base.last_mut().expect("just pushed")
                }
            };
            known.1.extend(p.original);
        }
        let e = match entries.iter_mut().find(|e| e.key == p.key) {
            Some(e) => e,
            None => {
                let op = if own { Op::Add } else { Op::Merge };
                entries.push(Entry { key: p.key, op: Some(op), disabled: None, fields: toml::Table::new() });
                entries.last_mut().expect("just pushed")
            }
        };
        e.fields.extend(p.fields);
        if p.disabled {
            e.disabled = Some(true);
        }
    }
    (base, Layer { pack: pack.into(), dependencies: Vec::new(), entries })
}

/// `map` with the value at `field` of road item `key` given back to the original, or the whole item (`field` None).
/// What named a road that is gone lets go of it. None: the mod has no such value.
pub fn reset_road(map: &MapMod, pack: &str, key: &str, field: Option<&str>) -> Option<MapMod> {
    let mut m = map.clone();
    m.roads.retain_mut(|c| {
        let p = part(c, pack);
        if p.key != key {
            return true;
        }
        let Some(f) = field.filter(|_| !p.added) else { return false };
        if let RoadEdit::Point { position, width, remove, .. } = &mut c.edit {
            if f.starts_with("width_") && p.fields.iter().any(|x| x.0 == f) {
                *width = None;
            } else if p.fields.iter().any(|x| x.0 == f) {
                (*position, *remove) = (None, false);
            }
            return position.is_some() || width.is_some() || *remove;
        }
        !(p.disabled && f == "disabled" || p.fields.iter().any(|x| x.0 == f))
    });
    if m.roads == map.roads {
        return None;
    }
    roads::let_go(&mut m.roads);
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_formats::formats::route_edit::RoadPoint;

    fn mods() -> [MapMod; 2] {
        let at = [0.0, 0.0];
        let road = |x: f32| RoadEdit::Road {
            id: "by-pass".into(),
            points: [0.0, 50.0].iter().map(|y| RoadPoint { position: [x, *y, 0.0], width: [7.0; 2] }).collect(),
            lanes: Lanes::two_way(),
            start: Some(RoadKey::Added("east".into())),
            end: None,
        };
        let moved = |point: u16, x: f32, width| RoadEdit::Point {
            road: 469,
            point,
            at,
            position: Some([x, 0.0, 0.0]),
            width,
            remove: false,
        };
        let m = |l: Vec<RoadEdit>| MapMod {
            roads: l.into_iter().map(|edit| RoadChange { region: "L4RA".into(), edit }).collect(),
            ..Default::default()
        };
        let split = |id: &str| RoadEdit::Split { id: id.into(), road: 469, point: 8, at };
        [
            m(vec![
                split("east"),
                moved(3, 1.0, Some([4.0; 2])),
                road(1.0),
                RoadEdit::Lanes { road: RoadKey::Added("east".into()), at, lanes: Lanes::two_way() },
            ]),
            m(vec![split("east"), moved(3, 2.0, None), moved(4, 2.0, None), road(2.0)]),
        ]
    }

    #[test]
    fn two_mods_clash_on_the_one_point_both_move() {
        let [a, b] = mods();
        let clashes = super::super::clashes(&[("a".into(), a), ("b".into(), b)]);
        assert_eq!(clashes.len(), 1, "{clashes:?}");
        assert_eq!((clashes[0].key.as_str(), clashes[0].field.as_deref()), ("L4RA/469", Some("point_3")));
        assert_eq!((clashes[0].weaker.as_str(), clashes[0].stronger.as_str()), ("a", "b"));
    }

    #[test]
    fn a_value_or_a_whole_road_is_given_back() {
        let [a, _] = mods();
        let width = reset_road(&a, "a", "L4RA/469", Some("width_3")).unwrap();
        assert!(matches!(width.roads[1].edit, RoadEdit::Point { position: Some(_), width: None, .. }));
        let point = reset_road(&width, "a", "L4RA/469", Some("point_3")).unwrap();
        assert_eq!(point.roads.len(), 3);
        assert!(reset_road(&point, "a", "L4RA/469", Some("point_3")).is_none());
        // The split goes: the part's lanes with it, and the road that started on the part starts nowhere.
        let whole = reset_road(&a, "a", "L4RA/469", None).unwrap();
        assert!(
            matches!(&whole.roads[..], [RoadChange { edit: RoadEdit::Road { start: None, .. }, .. }]),
            "{:?}",
            whole.roads
        );
        assert!(MapMod::parse(&whole.write()).is_ok());
        assert!(
            reset_road(&whole, "a", "L4RA/a:by-pass", Some("points")).unwrap().roads.is_empty(),
            "an added road goes whole"
        );
    }
}
