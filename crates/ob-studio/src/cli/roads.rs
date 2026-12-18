//! `roads show`, and the arguments of `roads put` and `roads lanes` made into edits (docs/modding/map-editor.md
//! "Roads and lanes").

use std::collections::BTreeMap;

use glam::Vec2;
use serde_json::{Value, json};

use super::{Done, Env, Mod, NO_GAME, OK, REGION, USAGE, args, fail, game_root, level_word, open_read};
use crate::roads::{Road, Roads};
use ob_formats::formats::route_edit::{Lanes, NEW_WIDTH, RoadEdit, RoadKey, RoadPoint};
use ob_map::tools::map::format::MapMod;

/// The edit of `roads put` (an added road, its points with or without half widths) and of `roads lanes`.
pub(super) fn request(name: &str, a: &BTreeMap<String, Value>, map: &MapMod) -> Result<Value, String> {
    let lanes = |mut l: Lanes| -> Result<Lanes, String> {
        let list = |k: &str| -> Result<Option<Vec<f32>>, String> {
            a.get(k)
                .map(|v| serde_json::from_value(v.clone()).map_err(|_| format!("--{k}: a list of numbers")))
                .transpose()
        };
        l.forward = list("forward")?.unwrap_or(l.forward);
        l.backward = list("backward")?.unwrap_or(l.backward);
        l.speed = a.get("speed").and_then(Value::as_f64).map(|v| v as f32).or(l.speed);
        l.racers = a.get("racers").and_then(Value::as_bool).or(l.racers);
        Ok(l)
    };
    if name == "roads.lanes" {
        return Ok(json!({ "op": "set_road_lanes", "road": a["road"], "lanes": lanes(Lanes::default())? }));
    }
    let mut o = json!({ "op": "put_road" });
    for k in ["id", "start", "end"] {
        if let Some(v) = a.get(k) {
            o[k] = v.clone();
        }
    }
    if let Some(v) = a.get("points") {
        let half = a.get("width").and_then(Value::as_f64).map_or(NEW_WIDTH, |v| v as f32);
        let bad = || "--points: a JSON list of [x, y, z] or [x, y, z, left, right]".to_string();
        let points = v.as_array().ok_or_else(bad)?.iter().map(|p| {
            if p.is_object() {
                return serde_json::from_value::<RoadPoint>(p.clone()).map_err(|_| bad());
            }
            match serde_json::from_value::<Vec<f32>>(p.clone()).map_err(|_| bad())?[..] {
                [x, y, z] => Ok(RoadPoint { position: [x, y, z], width: [half; 2] }),
                [x, y, z, l, r] => Ok(RoadPoint { position: [x, y, z], width: [l, r] }),
                _ => Err(bad()),
            }
        });
        o["points"] = json!(points.collect::<Result<Vec<_>, _>>()?);
    }
    if ["forward", "backward", "speed", "racers"].iter().any(|k| a.contains_key(*k)) {
        // The road's own lanes with what is given changed; a new road starts with one each way.
        let have = map.roads.iter().find_map(|c| match &c.edit {
            RoadEdit::Road { id, lanes, .. } if a.get("id").and_then(Value::as_str) == Some(id) => Some(lanes.clone()),
            _ => None,
        });
        o["lanes"] = json!(lanes(have.unwrap_or_else(Lanes::two_way))?);
    }
    Ok(o)
}

fn lane_text(l: &Lanes) -> String {
    let one = |v: &[f32]| {
        if v.is_empty() { "none".to_string() } else { v.iter().map(|x| format!("{x}")).collect::<Vec<_>>().join(", ") }
    };
    let speed = l.speed.map(|s| format!(", {s} m/s")).unwrap_or_default();
    format!("lanes forward {}; backward {}{speed}", one(&l.forward), one(&l.backward))
}

fn road_json(r: &Road, points: bool) -> Value {
    let mut o = json!({ "road": r.key, "length": r.length().round(), "lanes": r.lanes, "edited": r.edited, "reached": r.reached });
    if points {
        o["points"] = r
            .points
            .iter()
            .map(|p| json!({ "point": p.key, "position": p.position.to_array(), "width": p.width }))
            .collect();
    }
    o
}

pub(super) fn show(line: &args::Line, env: &Env, m: &Mod) -> Done {
    let (_, map) = match open_read(m) {
        Ok(x) => x,
        Err(d) => return d,
    };
    let root = match game_root(line, env) {
        Ok(r) => r,
        Err(d) => return d,
    };
    let region = line.flag("region").unwrap_or(REGION);
    let roads = Roads::new((env.assets)(&root).roads_file(region));
    if !roads.known() {
        return fail(NO_GAME, format!("the roads of {region} do not read from {}", root.display()));
    }
    let v = roads.view(&map, region);
    if let Some(k) = line.args.get("road").and_then(Value::as_str) {
        let key: RoadKey = match k.parse() {
            Ok(k) => k,
            Err(e) => return fail(USAGE, format!("--road: {e}")),
        };
        let Some(r) = v.road(&key) else { return fail(USAGE, format!("--road: no road `{k}` in {region}")) };
        let mut text = vec![format!("{k}: {:.0} m, {}", r.length(), lane_text(&r.lanes))];
        for p in &r.points {
            let name = p.key.as_ref().map_or_else(|| "-".to_string(), ToString::to_string);
            let at = p.position;
            text.push(format!(
                "  {name:<8} {:.2}, {:.2}, {:.2}  width {:.1} + {:.1}",
                at.x, at.y, at.z, p.width[0], p.width[1]
            ));
        }
        return Done { code: OK, doc: json!({ "region": region, "road": road_json(r, true) }), text };
    }
    let near =
        line.args.get("near").and_then(|v| serde_json::from_value::<[f32; 2]>(v.clone()).ok()).map(Vec2::from_array);
    let reach = line.args.get("reach").and_then(Value::as_f64).map_or(60.0, |r| r as f32);
    let mut list: Vec<(&Road, Option<f32>)> = v
        .roads
        .iter()
        .filter_map(|r| match near {
            Some(p) => {
                ob_formats::formats::route_edit::nearest(&r.line(), p).filter(|n| n.2 <= reach).map(|n| (r, Some(n.2)))
            }
            None => r.edited.then_some((r, None)),
        })
        .collect();
    list.sort_by(|a, b| a.1.unwrap_or(0.0).total_cmp(&b.1.unwrap_or(0.0)));
    let mut text: Vec<String> = list
        .iter()
        .map(|(r, d)| {
            let far = d.map(|d| format!("{d:.0} m away, ")).unwrap_or_default();
            format!(
                "{:<12} {far}{:.0} m long, {}{}",
                r.key.to_string(),
                r.length(),
                lane_text(&r.lanes),
                if r.edited { " (edited)" } else { "" }
            )
        })
        .collect();
    text.extend(v.gone.iter().map(|g| format!("{:<12} taken out", g.0)));
    if text.is_empty() {
        text.push(if near.is_some() {
            format!("No road within {reach:.0} m")
        } else {
            format!("The mod changes none of the {} roads of {region}", v.roads.len())
        });
    }
    text.extend(v.problems.iter().map(|p| format!("{:<7} {}", level_word(p.level), p.text)));
    let problems: Vec<Value> = v.problems.iter().map(|p| json!({ "level": level_word(p.level), "road": p.road, "at": p.at.to_array(), "text": p.text, "code": p.code })).collect();
    let doc = json!({
        "region": region,
        "roads": list.iter().map(|(r, _)| road_json(r, false)).collect::<Vec<_>>(),
        "removed": v.gone.iter().map(|g| g.0).collect::<Vec<_>>(),
        "problems": problems,
    });
    Done { code: OK, doc, text }
}
