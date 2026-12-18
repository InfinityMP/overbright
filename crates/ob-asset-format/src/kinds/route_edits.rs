//! `ob.route-edits` (docs/modding/asset-format/roads-ai.md §3.8): a mod pack's edits of one region's road network,
//! `world/<REGION>/routes/edits.toml`. An entry says what it changes in its `edit` field; the fields that go with each
//! word are one table here ([`KINDS`]), which gives the file check ([`check`]), the JSON Schema ([`schema`]) and the
//! refusals. [`read`] and [`write`] turn the file into the edits the game's engine applies
//! (`ob_formats::formats::route_edit`) and back; the values' own rules (a road's width, the distance of its points)
//! are the engine's, checked once there.

use ob_formats::formats::route_edit as re;
use re::{Lanes, RoadEdit, RoadKey};

use crate::fields::{self, Field, Only, Req, Ty};
use crate::json::Json;
use crate::{Refusal, Rule};

use super::{EXT, MAX_COORD, digits, field, object, pat, schema_head, schema_id, text};

/// The schema id a writer puts in the file.
pub const SCHEMA: &str = "ob.route-edits/1.0";
/// The newest minor version this reader knows.
pub const MINOR: u32 = 0;

/// The path in a pack of a region's edits.
pub fn path(region: &str) -> String {
    format!("world/{region}/routes/edits.toml")
}

fn is_schema(s: &str) -> bool {
    schema_id(s, "ob.route-edits/")
}

const COORD: Ty = Ty::Local("coord", &Ty::F32In { min: -MAX_COORD, max: MAX_COORD, bits: false });
const XY: Ty = Ty::Local("xy", &Ty::Array { item: &COORD, min: 2, max: Some(2), unique: false });
const XYZ: Ty = Ty::Local("xyz", &Ty::Array { item: &COORD, min: 3, max: Some(3), unique: false });
const WIDTH: Ty = Ty::Local(
    "width",
    &Ty::Array {
        item: &Ty::F32In { min: re::MIN_WIDTH as i64, max: re::MAX_WIDTH as i64, bits: false },
        min: 2,
        max: Some(2),
        unique: false,
    },
);
const ID: Ty = Ty::Local("id", &text(pat("^(?=.*[a-z_-])[a-z0-9_-]{1,40}$", re::valid_id, Rule::Conv8)));
/// An original road by its record id, or one of the file's own by its `id`.
const ROAD: Ty = Ty::Local("road", &Ty::Either(&Ty::Int { min: 1, max: re::MAX_ROADS as i64 - 1 }, &ID));
const INDEX: Ty = Ty::Def("u16", &Ty::Int { min: 0, max: 65535 });
const LANES: Ty = Ty::Array {
    item: &Ty::F32In { min: -(re::MAX_WIDTH as i64), max: re::MAX_WIDTH as i64, bits: false },
    min: 0,
    max: Some(4),
    unique: false,
};

/// A point of an added road.
pub const POINT: &[Field] = &[
    field("position", XYZ, Req::Yes, Only::Any, true, "Position"),
    field("width", WIDTH, Req::Yes, Only::Any, true, "Width"),
];

/// The words of `edit`.
pub const EDITS: &[&str] = &["road", "point", "insert", "split", "lanes", "remove", "join"];

const WHEN: Req = Req::When("by `edit`");

/// One `[[edit]]` entry: every field any kind of edit has ([`KINDS`] says which go together).
pub const EDIT: &[Field] = &[
    field("edit", Ty::Enum(EDITS), Req::Yes, Only::Any, false, ""),
    field("id", ID, WHEN, Only::Any, false, "Id"),
    field("road", ROAD, WHEN, Only::Any, false, "Road"),
    field("point", INDEX, WHEN, Only::Any, false, "Point"),
    field("after", INDEX, WHEN, Only::Any, false, "After point"),
    field("at", XY, WHEN, Only::Any, false, ""),
    field("position", XYZ, WHEN, Only::Any, true, "Position"),
    field("width", WIDTH, WHEN, Only::Any, true, "Width"),
    field("disabled", Ty::Bool, Req::No, Only::Any, true, "Taken out"),
    field(
        "points",
        Ty::Array { item: &Ty::Local("point", &Ty::Table(POINT)), min: 2, max: Some(re::MAX_POINTS), unique: false },
        WHEN,
        Only::Any,
        true,
        "Points",
    ),
    field("start", ROAD, Req::No, Only::Any, true, "Starts on"),
    field("end", ROAD, Req::No, Only::Any, true, "Ends on"),
    field("a", ROAD, WHEN, Only::Any, false, "Road"),
    field("b", ROAD, WHEN, Only::Any, false, "Other road"),
    field("forward", LANES, Req::No, Only::Any, true, "Lanes forward"),
    field("backward", LANES, Req::No, Only::Any, true, "Lanes backward"),
    field(
        "speed",
        Ty::F32In { min: re::MIN_SPEED as i64, max: re::MAX_SPEED as i64, bits: false },
        Req::No,
        Only::Any,
        true,
        "Traffic speed",
    ),
    field("racers", Ty::Bool, Req::No, Only::Any, true, "Opponents may turn in"),
    field("extras", Ty::Extras, Req::No, Only::Any, false, ""),
];

/// The fields of each kind of edit besides `edit` and `extras`: those it needs, then those it may have.
pub const KINDS: &[(&str, &[&str], &[&str])] = &[
    ("road", &["id", "points"], &["start", "end", "forward", "backward", "speed", "racers"]),
    ("point", &["road", "point", "at"], &["position", "width", "disabled"]),
    ("insert", &["id", "road", "after", "at", "position", "width"], &[]),
    ("split", &["id", "road", "point", "at"], &[]),
    ("lanes", &["road", "at"], &["forward", "backward", "speed", "racers"]),
    ("remove", &["road", "at"], &[]),
    ("join", &["id", "a", "b", "at"], &[]),
];

/// The file `world/<REGION>/routes/edits.toml`.
pub const FILE: &[Field] = &[
    field("schema", text(pat(r"^ob\.route-edits/1\.[0-9]+$", is_schema, Rule::Conv6)), Req::Yes, Only::Any, false, ""),
    field(
        "edit",
        Ty::Array { item: &Ty::Local("entry", &Ty::Table(EDIT)), min: 0, max: Some(re::MAX_EDITS), unique: false },
        Req::Yes,
        Only::Any,
        false,
        "",
    ),
    field("extras", Ty::Extras, Req::No, Only::Any, false, ""),
    field("ext", EXT, Req::No, Only::Any, false, ""),
];

/// Checks the file: its fields, those of each entry's kind, then the edits' own values and whether they fit together
/// (a refusal names `edit[i]`).
pub fn check(doc: &toml::Table) -> Result<(), Refusal> {
    read(doc).map(|_| ())
}

/// The edits of the file, in its order.
pub fn read(doc: &toml::Table) -> Result<Vec<RoadEdit>, Refusal> {
    // A reader refuses a higher minor than it knows (conventions §3.3) before it trips over that version's new keys.
    let minor = doc
        .get("schema")
        .and_then(|s| s.as_str())
        .filter(|s| is_schema(s))
        .and_then(|s| s.rsplit('.').next())
        .filter(|m| digits(m, 1..=usize::MAX));
    if minor.is_some_and(|m| m.parse::<u32>().map_or(true, |m| m > MINOR)) {
        return Err(
            Refusal::new(Rule::Conv6, "made by a newer Overbright; update Overbright to read it").in_field("schema")
        );
    }
    fields::check_table(doc, FILE, None)?;
    let mut out = Vec::new();
    for (i, e) in doc["edit"].as_array().into_iter().flatten().enumerate() {
        let t = e.as_table().ok_or_else(|| Refusal::new(Rule::Conv6, "a table expected"))?;
        out.push(entry(t).map_err(|r| r.in_field(&format!("edit[{i}]")))?);
    }
    re::check_list(&out).map_err(|(i, m)| Refusal::new(Rule::Conv6, m).in_field(&format!("edit[{i}]")))?;
    Ok(out)
}

fn entry(t: &toml::Table) -> Result<RoadEdit, Refusal> {
    let word = t.get("edit").and_then(|v| v.as_str()).unwrap_or_default();
    let Some((_, need, may)) = KINDS.iter().find(|k| k.0 == word) else {
        return Err(Refusal::new(Rule::Conv6, "not a kind of road edit").in_field("edit"));
    };
    if let Some(k) =
        t.keys().find(|k| *k != "edit" && *k != "extras" && !need.contains(&k.as_str()) && !may.contains(&k.as_str()))
    {
        return Err(Refusal::new(Rule::Conv4, format!("not a field of edit = {word:?}")).in_field(k));
    }
    if let Some(k) = need.iter().find(|k| !t.contains_key(**k)) {
        return Err(Refusal::new(Rule::Conv5, format!("missing in edit = {word:?}")).in_field(k));
    }
    let missing = |k: &str| Refusal::new(Rule::Conv6, "not right").in_field(k);
    let f = |v: &toml::Value| v.as_float().map(|x| x as f32).or_else(|| v.as_integer().map(|x| x as f32));
    let nums = |t: &toml::Table, k: &str| -> Vec<f32> {
        t.get(k).and_then(|v| v.as_array()).into_iter().flatten().filter_map(f).collect()
    };
    fn fixed<const N: usize>(v: Vec<f32>) -> Option<[f32; N]> {
        v.try_into().ok()
    }
    let id = || t.get("id").and_then(|v| v.as_str()).map(str::to_string).ok_or_else(|| missing("id"));
    let number = |k: &str| t.get(k).and_then(|v| v.as_integer()).and_then(|n| u16::try_from(n).ok());
    let road = |k: &str| -> Option<RoadKey> {
        match t.get(k)? {
            toml::Value::Integer(n) => u16::try_from(*n).ok().map(RoadKey::Original),
            v => v.as_str().map(|s| RoadKey::Added(s.to_string())),
        }
    };
    let original =
        || number("road").ok_or_else(|| Refusal::new(Rule::Conv6, "an original road's number").in_field("road"));
    let at = || fixed::<2>(nums(t, "at")).ok_or_else(|| missing("at"));
    let position = fixed::<3>(nums(t, "position"));
    let width = fixed::<2>(nums(t, "width"));
    let lanes = Lanes {
        forward: nums(t, "forward"),
        backward: nums(t, "backward"),
        speed: t.get("speed").and_then(f),
        racers: t.get("racers").and_then(|v| v.as_bool()),
    };
    Ok(match word {
        "road" => RoadEdit::Road {
            id: id()?,
            points: t["points"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    let p = p.as_table()?;
                    Some(re::RoadPoint { position: fixed(nums(p, "position"))?, width: fixed(nums(p, "width"))? })
                })
                .collect(),
            lanes,
            start: road("start"),
            end: road("end"),
        },
        "point" => RoadEdit::Point {
            road: original()?,
            point: number("point").ok_or_else(|| missing("point"))?,
            at: at()?,
            position,
            width,
            remove: t.get("disabled").and_then(|v| v.as_bool()) == Some(true),
        },
        "insert" => RoadEdit::Insert {
            id: id()?,
            road: original()?,
            after: number("after").ok_or_else(|| missing("after"))?,
            at: at()?,
            position: position.ok_or_else(|| missing("position"))?,
            width: width.ok_or_else(|| missing("width"))?,
        },
        "split" => RoadEdit::Split {
            id: id()?,
            road: original()?,
            point: number("point").ok_or_else(|| missing("point"))?,
            at: at()?,
        },
        "lanes" => RoadEdit::Lanes { road: road("road").ok_or_else(|| missing("road"))?, at: at()?, lanes },
        "remove" => RoadEdit::Remove { road: road("road").ok_or_else(|| missing("road"))?, at: at()? },
        _ => RoadEdit::Join {
            id: id()?,
            a: road("a").ok_or_else(|| missing("a"))?,
            b: road("b").ok_or_else(|| missing("b"))?,
            at: at()?,
        },
    })
}

/// The file of `edits` (which pass [`re::check_list`]).
pub fn write(edits: &[RoadEdit]) -> String {
    use std::fmt::Write;
    // The shortest form that reads back as the same binary32.
    let list = |v: &[f32]| format!("[{}]", v.iter().map(|x| format!("{x:?}")).collect::<Vec<_>>().join(", "));
    let road = |k: &RoadKey| match k {
        RoadKey::Original(n) => n.to_string(),
        RoadKey::Added(id) => format!("{id:?}"),
    };
    let mut s = format!("schema = {SCHEMA:?}\n");
    if edits.is_empty() {
        s += "edit = []\n";
    }
    for e in edits {
        let mut line = |k: &str, v: String| {
            let _ = writeln!(s, "{k} = {v}");
        };
        let lanes_of = |l: &Lanes| -> Vec<(&'static str, String)> {
            let mut v = Vec::new();
            for (k, side) in [("forward", &l.forward), ("backward", &l.backward)] {
                if !side.is_empty() {
                    v.push((k, list(side)));
                }
            }
            v.extend(l.speed.map(|x| ("speed", format!("{x:?}"))));
            v.extend(l.racers.map(|x| ("racers", x.to_string())));
            v
        };
        line("\n[[edit]]\nedit", format!("{:?}", word_of(e)));
        match e {
            RoadEdit::Road { id, points, lanes, start, end } => {
                line("id", format!("{id:?}"));
                let pts: String = points
                    .iter()
                    .map(|p| format!("  {{ position = {}, width = {} }},\n", list(&p.position), list(&p.width)))
                    .collect();
                line("points", format!("[\n{pts}]"));
                for (k, r) in [("start", start), ("end", end)] {
                    if let Some(r) = r {
                        line(k, road(r));
                    }
                }
                lanes_of(lanes).into_iter().for_each(|(k, v)| line(k, v));
            }
            RoadEdit::Point { road, point, at, position, width, remove } => {
                line("road", road.to_string());
                line("point", point.to_string());
                line("at", list(at));
                if let Some(p) = position {
                    line("position", list(p));
                }
                if let Some(w) = width {
                    line("width", list(w));
                }
                if *remove {
                    line("disabled", "true".into());
                }
            }
            RoadEdit::Insert { id, road, after, at, position, width } => {
                line("id", format!("{id:?}"));
                line("road", road.to_string());
                line("after", after.to_string());
                line("at", list(at));
                line("position", list(position));
                line("width", list(width));
            }
            RoadEdit::Split { id, road, point, at } => {
                line("id", format!("{id:?}"));
                line("road", road.to_string());
                line("point", point.to_string());
                line("at", list(at));
            }
            RoadEdit::Lanes { road: r, at, lanes } => {
                line("road", road(r));
                line("at", list(at));
                lanes_of(lanes).into_iter().for_each(|(k, v)| line(k, v));
            }
            RoadEdit::Remove { road: r, at } => {
                line("road", road(r));
                line("at", list(at));
            }
            RoadEdit::Join { id, a, b, at } => {
                line("id", format!("{id:?}"));
                line("a", road(a));
                line("b", road(b));
                line("at", list(at));
            }
        }
    }
    s
}

/// The word of an edit's kind.
pub fn word_of(e: &RoadEdit) -> &'static str {
    match e {
        RoadEdit::Road { .. } => "road",
        RoadEdit::Point { .. } => "point",
        RoadEdit::Insert { .. } => "insert",
        RoadEdit::Split { .. } => "split",
        RoadEdit::Lanes { .. } => "lanes",
        RoadEdit::Remove { .. } => "remove",
        RoadEdit::Join { .. } => "join",
    }
}

/// The JSON Schema `schemas/route-edits.schema.json`.
pub fn schema() -> Json {
    let head = schema_head(
        "route-edits.schema.json",
        "world/<REGION>/routes/edits.toml (ob.route-edits)",
        "roads-ai.md 3.8: a mod pack's edits of one region's roads and lanes, layered over the base set's network. Mod \
         packs only. `at` is the place the original has the named point at; an edit whose point is not there is left out.",
    );
    let rules = KINDS.iter().map(|(word, need, may)| {
        let others = EDIT
            .iter()
            .map(|f| f.key)
            .filter(|k| *k != "edit" && *k != "extras" && !need.contains(k) && !may.contains(k));
        let no = others.map(|k| Json::obj([("required", Json::strs([k]))])).collect();
        Json::obj([
            ("if", Json::obj([("properties", Json::obj([("edit", Json::obj([("const", Json::str(*word))]))]))])),
            (
                "then",
                Json::obj([
                    ("required", Json::strs(need.iter().copied())),
                    ("not", Json::obj([("anyOf", Json::Array(no))])),
                ]),
            ),
        ])
    });
    let all = Json::Array(rules.collect());
    let defs = fields::local_defs(FILE).into_iter().map(|(name, mut j)| {
        if name == "entry" {
            j.push("allOf", all.clone());
        }
        (name, j)
    });
    let defs = Json::obj(defs.collect::<Vec<_>>());
    object(head, fields::table_schema(FILE), vec![("$defs", defs)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> String {
        let p =
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/modding/asset-format/examples/roads-ai/route-edits.toml");
        std::fs::read_to_string(p).unwrap()
    }

    fn refusal(text: &str) -> Refusal {
        check(&text.parse().unwrap()).unwrap_err()
    }

    #[test]
    fn the_example_has_every_edit_and_reads_back_as_written() {
        let doc: toml::Table = example().parse().unwrap();
        let edits = read(&doc).unwrap();
        for w in EDITS {
            assert!(edits.iter().any(|e| word_of(e) == *w), "no {w} in the example");
        }
        let text = write(&edits);
        assert_eq!(read(&text.parse().unwrap()).unwrap(), edits, "{text}");
        assert_eq!(read(&write(&[]).parse().unwrap()).unwrap(), []);
    }

    #[test]
    fn a_newer_or_wrong_file_is_refused_with_the_field() {
        let head = "schema = \"ob.route-edits/1.0\"\n[[edit]]\n";
        let newer = refusal("schema = \"ob.route-edits/1.1\"\nbridges = 1\nedit = []\n");
        assert!(newer.rule == Rule::Conv6 && newer.to_string().contains("newer Overbright"), "{newer}");
        for (entry, rule, at) in [
            ("edit = \"bridge\"", Rule::Conv6, "edit[0].edit"),
            ("edit = \"remove\"\nroad = 12", Rule::Conv5, "edit[0].at"),
            ("edit = \"remove\"\nroad = 12\nat = [0.0, 0.0]\nspeed = 4.0", Rule::Conv4, "edit[0].speed"),
            ("edit = \"remove\"\nroad = \"UP\"\nat = [0.0, 0.0]", Rule::Conv6, "edit[0].road"),
            ("edit = \"point\"\nroad = 12\npoint = 1\nat = [0.0, 0.0]", Rule::Conv6, "edit[0]"),
            ("edit = \"lanes\"\nroad = \"nowhere\"\nat = [0.0, 0.0]", Rule::Conv6, "edit[0]"),
            (
                "edit = \"point\"\nroad = 12\npoint = 1\nat = [0.0, 0.0]\nwidth = [0.2, 4.0]",
                Rule::Conv6,
                "edit[0].width[0]",
            ),
        ] {
            let r = refusal(&format!("{head}{entry}\n"));
            assert_eq!((r.rule, r.field.as_deref()), (rule, Some(at)), "{entry}: {r}");
        }
    }
}
