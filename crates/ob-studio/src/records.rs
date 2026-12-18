//! The game's own records as Data rows (docs/modding/asset-format/records.md): the car type records (car, handling
//! and engine values), the performance packages (the shop's parts) and the preset rides (the cars races start
//! from), one row per record and one column per field of [`ob_asset_format::records::catalog`]. A mod's values are
//! an overlay file per kind in its folder (`records/<kind>.toml`, a document of the mod's history, so every edit is
//! an undo step); the rows say for each value whether it is the original's, yours or another mod's, exactly as the
//! map kinds do ([`crate::changes`]).
//!
//! * [`rows`]: the Changes-view rows of a kind, from the original records and the overlay files.
//! * [`plan`]: cells as typed (paste, fill, CSV, one edit) into the overlay: all of them checked, or every refusal.
//! * [`items`] / [`join`] / [`check`]: an overlay file as the history's items (one per record and field).

use ob_asset_format::records::{self as rec, Entry, File, Stack};

use crate::changes::{From, Row, Value};
use crate::data::{CellEdit, Refusal};

/// The car type records' kind (`records/car.toml`).
pub const CAR: &str = rec::CAR;
/// The performance packages' kind (`records/part.toml`).
pub const PART: &str = rec::PART;
/// The preset rides' kind (`records/preset.toml`).
pub const PRESET: &str = rec::PRESET;
/// The career's record kinds (events, stages, sponsors, milestones, cash pickups, world challenges, style tricks and
/// race tracks: docs/modding/asset-format/career.md).
pub const EVENT: &str = rec::EVENT;
pub const STAGE: &str = rec::STAGE;
pub const SPONSOR: &str = rec::SPONSOR;
pub const MILESTONE: &str = rec::MILESTONE;
pub const PICKUP: &str = rec::PICKUP;
pub const CHALLENGE: &str = rec::CHALLENGE;
pub const TRICK: &str = rec::TRICK;
pub const TRACK: &str = rec::TRACK;
/// The name the Career tab goes by (the board's "Rows in Data"): it opens the first career kind, events.
pub const CAREER: &str = "career";
/// The career's kinds, in the Data page's order.
pub const CAREER_KINDS: [&str; 8] = [EVENT, STAGE, SPONSOR, MILESTONE, PICKUP, CHALLENGE, TRICK, TRACK];
/// The magazine kinds (`FRONTEND/MAGAZINES_*.BIN`: the cover photo shoot and the showcase), one row a slot.
pub const MAGAZINE_CAMERA: &str = rec::MAGAZINE_CAMERA;
pub const MAGAZINE_SETUP: &str = rec::MAGAZINE_SETUP;
pub const MAGAZINE_ENVMAP: &str = rec::MAGAZINE_ENVMAP;
pub const SHOWCASE_CAMERA: &str = rec::SHOWCASE_CAMERA;
pub const SHOWCASE_LIGHT: &str = rec::SHOWCASE_LIGHT;
pub const SHOWCASE_SETUP: &str = rec::SHOWCASE_SETUP;
/// The magazine kinds, in the Data page's order.
pub const MAGAZINE_KINDS: [&str; 6] =
    [MAGAZINE_CAMERA, MAGAZINE_SETUP, MAGAZINE_ENVMAP, SHOWCASE_CAMERA, SHOWCASE_LIGHT, SHOWCASE_SETUP];
/// The moved places ([`crate::places`]) and the edited districts ([`crate::districts`]) of free roam: records the game
/// builds when it starts, one row a place or district.
pub const PLACE: &str = rec::PLACE;
pub const DISTRICT: &str = rec::DISTRICT;
/// The free-roam kinds, in the Data page's order.
pub const WORLD_KINDS: [&str; 2] = [PLACE, DISTRICT];
/// Every record kind, in the Data page's order.
pub const KINDS: [&str; 19] = [
    CAR,
    PART,
    PRESET,
    EVENT,
    STAGE,
    SPONSOR,
    MILESTONE,
    PICKUP,
    CHALLENGE,
    TRICK,
    TRACK,
    MAGAZINE_CAMERA,
    MAGAZINE_SETUP,
    MAGAZINE_ENVMAP,
    SHOWCASE_CAMERA,
    SHOWCASE_LIGHT,
    SHOWCASE_SETUP,
    PLACE,
    DISTRICT,
];
/// The overlay files in a mod's folder (documents of its history), in [`KINDS`] order.
pub const FILES: [&str; 19] = [
    "records/car.toml",
    "records/part.toml",
    "records/preset.toml",
    "records/event.toml",
    "records/stage.toml",
    "records/sponsor.toml",
    "records/milestone.toml",
    "records/cash-pickup.toml",
    "records/challenge.toml",
    "records/trick.toml",
    "records/track.toml",
    "records/magazine-camera.toml",
    "records/magazine-setup.toml",
    "records/magazine-envmap.toml",
    "records/showcase-camera.toml",
    "records/showcase-light.toml",
    "records/showcase-setup.toml",
    crate::places::FILE,
    crate::districts::FILE,
];

/// Whether `kind` is one of free roam's built records (places, districts).
pub fn is_world(kind: &str) -> bool {
    WORLD_KINDS.contains(&kind)
}

/// Whether `kind` is one of the magazines'.
pub fn is_magazine(kind: &str) -> bool {
    MAGAZINE_KINDS.contains(&kind)
}

/// Whether `kind` is one of the career's.
pub fn is_career(kind: &str) -> bool {
    CAREER_KINDS.contains(&kind)
}

/// The overlay file of `kind`.
pub fn file_of(kind: &str) -> &'static str {
    KINDS.iter().position(|k| *k == kind).map_or(FILES[0], |i| FILES[i])
}

/// The kind whose overlay file `doc` is.
pub fn kind_of_file(doc: &str) -> Option<&'static str> {
    FILES.iter().position(|f| *f == doc).map(|i| KINDS[i])
}

/// The record kind `kind` names, as a `'static` name.
pub fn kind(kind: &str) -> Option<&'static str> {
    let kind = if kind == CAREER { EVENT } else { kind };
    KINDS.iter().copied().find(|k| *k == kind)
}

/// The history item of the mod's opt-in to values beyond the game's own range (`File::beyond_limits`).
pub const BEYOND_ITEM: &str = "@beyond_limits";

/// The row key of a record (`car:350Z`, `part:engine-2`).
pub fn key_of(kind: &str, name: &str) -> String {
    format!("{kind}:{name}")
}

fn name_in_key<'a>(kind: &str, key: &'a str) -> &'a str {
    key.strip_prefix(kind).and_then(|k| k.strip_prefix(':')).unwrap_or(key)
}

/// The records of `kind` in the game folder `root`, as the files store them (no overlay).
pub fn originals(root: &std::path::Path, kind: &str) -> Result<Vec<Vec<u8>>, String> {
    let read = |rel: &str| {
        let path = ob_core::game_fs::path(root, rel);
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
    };
    use ob_formats::formats::bundle;
    match kind {
        CAR => ob_assets::car::car_type_records_original(&read("GLOBAL/GLOBALB.BUN")?)
            .map(|v| v.into_iter().map(|(_, r)| r).collect())
            .map_err(|e| format!("{e:#}")),
        PRESET => {
            let g = read("GLOBAL/GLOBALB.BUN")?;
            let c = bundle::chunks(&g, 0).find(|c| c.id == 0x30220).ok_or("no preset rides in GLOBALB")?;
            Ok(c.body.chunks_exact(rec::PRESET_SIZE).map(<[u8]>::to_vec).collect())
        }
        PART => {
            let raw = ob_formats::formats::jdlz::decompress(&read("GLOBAL/GlobalB.lzc")?).map_err(|e| format!("{e:#}"))?;
            let career = bundle::chunks(&raw, 0).find(|c| c.id == 0x8003_4A10).ok_or("no career data in GlobalB.lzc")?;
            let p = career.child(0x34A15).ok_or("no performance packages in the career data")?;
            Ok(p.body.chunks_exact(rec::PART_SIZE).map(<[u8]>::to_vec).collect())
        }
        PLACE => crate::places::originals(root).map_err(|e| format!("{e:#}")),
        DISTRICT => Ok(crate::districts::load(root).into_iter().map(|d| d.original).collect()),
        k if is_career(k) => rec_career(&read("GLOBAL/GLOBALB.BUN")?, k),
        k if is_magazine(k) => {
            let (id, _, _) = ob_asset_format::magazines::place(k).ok_or("not a magazine kind")?;
            let file = if id == ob_asset_format::magazines::FRONT_CHUNK {
                "FRONTEND/MAGAZINES_FRONTEND.BIN"
            } else {
                "FRONTEND/MAGAZINES_SHOWCASE.BIN"
            };
            let bytes = read(file)?;
            let body = bytes.get(8..).ok_or("the magazine file is empty")?;
            ob_asset_format::magazines::original_records(k, body)
        }
        other => Err(format!("`{other}` is not a record kind")),
    }
}

/// The career's records of `kind` (each followed by its name where the record holds none).
fn rec_career(globalb: &[u8], kind: &str) -> Result<Vec<Vec<u8>>, String> {
    ob_asset_format::career::original_records(kind, globalb)
}

/// The car records with the mod's added cars after them: each added car (`added_text` is the mod's
/// `cars/added.toml`; an absent or unreadable list adds none) is a copy of the car it names (a game car, or a car
/// added before it) under its own name, so its values can be read and overlaid like any car's. Other kinds, and
/// a mod with no added car, give `originals` unchanged.
pub fn with_added_cars(kind: &str, originals: &[Vec<u8>], added_text: Option<&str>) -> Vec<Vec<u8>> {
    let mut out = originals.to_vec();
    if kind != CAR {
        return out;
    }
    let Ok(added) = crate::cars::read(added_text) else { return out };
    for c in added.cars {
        if out.iter().any(|r| rec::record_name(kind, r) == c.name) {
            continue;
        }
        let Some(src) = out.iter().find(|r| rec::record_name(kind, r) == c.copy_of) else { continue };
        let mut r = src.clone();
        for at in [0usize, 0x20] {
            if r.len() >= at + 0x20 {
                let f = &mut r[at..at + 0x20];
                f.fill(0);
                let n = c.name.len().min(0x1F);
                f[..n].copy_from_slice(&c.name.as_bytes()[..n]);
            }
        }
        out.push(r);
    }
    out
}

/// A value as a Changes-view value.
fn value(f: &rec::Field, v: f64) -> toml::Value {
    rec::toml_of(f, v)
}

/// The rows of `mine`'s kind: for every record and field the original's value, this mod's (`mine`) and the winner
/// of the packs above this one (`above`, strongest last).
pub fn rows(originals: &[Vec<u8>], mine: &File, above: &Stack) -> Vec<Row> {
    let Some(kind) = kind(&mine.kind) else { return Vec::new() };
    originals
        .iter()
        .map(|r| {
            let name = rec::record_name(kind, r);
            let values = rec::catalog(kind)
                .iter()
                .map(|f| {
                    let original = rec::read(f, r);
                    let yours = mine.get(&name, &f.key).map(|e| e.value);
                    let top = above.winner(&name, &f.key);
                    let (from, game) = match (top, yours) {
                        (Some((p, v)), _) => (From::Other(p.to_string()), v),
                        (None, Some(v)) => (From::Yours, v),
                        (None, None) => (From::Original, original),
                    };
                    Value {
                        field: f.key.clone(),
                        from,
                        game: Some(value(f, game)),
                        yours: yours.map(|v| value(f, v)),
                        original: Some(value(f, original)),
                    }
                })
                .collect();
            Row { kind, key: key_of(kind, &name), added: false, values }
        })
        .collect()
}

/// The rows with the overlay as the mod's file has it (an unreadable file counts as none) and no other mod above.
pub fn rows_from_text(kind: &str, originals: &[Vec<u8>], text: &str) -> Vec<Row> {
    let mine = read(kind, text).unwrap_or_else(|_| File::new(kind));
    rows(originals, &mine, &Stack::new())
}

/// `edits` (cells as typed) applied to `file`, every cell checked against its field's range: the new file, or every
/// refusal. A value equal to the original's removes the entry (the overlay then says nothing about it).
pub fn plan(file: &File, originals: &[Vec<u8>], edits: &[CellEdit]) -> Result<File, Vec<Refusal>> {
    let kind = file.kind.as_str();
    let mut out = file.clone();
    let mut bad = Vec::new();
    for e in edits {
        let name = name_in_key(kind, &e.key);
        let label = rec::field(kind, e.field).map_or(e.field.to_string(), |f| f.label.clone());
        let refuse = |why: String| Refusal { row: e.key.clone(), column: label.clone(), why };
        let Some(r) = originals.iter().find(|r| rec::record_name(kind, r) == name) else {
            bad.push(refuse("this install has no such record".into()));
            continue;
        };
        let Some(f) = rec::field(kind, e.field) else {
            bad.push(refuse(format!("is not a field of the {kind} records")));
            continue;
        };
        match rec::parse_text(f, &e.text) {
            Ok(v) => {
                if let Err(r) = out.set(name, e.field, v, Some(rec::read(f, r))) {
                    bad.push(refuse(r.message));
                }
            }
            Err(why) => bad.push(refuse(why)),
        }
    }
    if bad.is_empty() { Ok(out) } else { Err(bad) }
}

/// The history step's name for `edits`.
pub fn label(kind: &str, edits: &[CellEdit]) -> String {
    match edits {
        [e] => format!("{} {} {}", name_in_key(kind, &e.key), e.field, e.text),
        more => format!("{} {kind} values", more.len()),
    }
}

/// The overlay file read from its text (an empty or absent file is an empty overlay).
pub fn read(kind: &str, text: &str) -> Result<File, String> {
    if text.trim().is_empty() {
        return Ok(File::new(kind));
    }
    rec::parse(kind, text.as_bytes()).map_err(|e| e.to_string())
}

/// The file as the history writes it.
pub fn write(file: &File) -> String {
    if file.entries.is_empty() && !file.beyond_limits { String::new() } else { rec::render(file) }
}

/// The history's items of an overlay file: one per record and field (`car:350Z@mass`), so two writers who changed
/// different fields both keep their change.
pub fn items(kind: &str, text: &str) -> Option<Vec<(String, String)>> {
    let f = read(kind, text).ok()?;
    let mut list: Vec<(String, String)> = f
        .entries
        .iter()
        .map(|e| (format!("{kind}:{}@{}", e.record, e.field), serde_json::json!([e.value, e.guard]).to_string()))
        .collect();
    if f.beyond_limits {
        list.push((format!("{kind}:{BEYOND_ITEM}"), "true".into()));
    }
    Some(list)
}

/// The file made of `items` (as [`items`] gives them).
pub fn join(kind: &str, items: &[(String, String)]) -> Option<String> {
    let mut f = File::new(kind);
    for (k, v) in items {
        if k.strip_prefix(kind).and_then(|k| k.strip_prefix(':')) == Some(BEYOND_ITEM) {
            f.beyond_limits = v == "true";
            continue;
        }
        let (record, field) = k.strip_prefix(kind)?.strip_prefix(':')?.split_once('@')?;
        let (value, guard): (f64, Option<f64>) = serde_json::from_str(v).ok()?;
        f.entries.push(Entry { record: record.into(), field: field.into(), value, guard });
    }
    Some(write(&f))
}

/// Whether `text` reads as the overlay file.
pub fn check(kind: &str, text: &str) -> Result<(), String> {
    read(kind, text).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str, mass: f32) -> Vec<u8> {
        let mut r = vec![0u8; rec::CAR_SIZE];
        r[..name.len()].copy_from_slice(name.as_bytes());
        rec::write(rec::field(rec::CAR, "mass").unwrap(), &mut r, f64::from(mass));
        r
    }

    fn edit(key: &str, field: &'static str, text: &str) -> CellEdit {
        CellEdit { key: key.into(), field, text: text.into() }
    }

    #[test]
    fn rows_say_where_each_value_comes_from() {
        let orig = vec![record("AAA", 1.25), record("BBB", 1.5)];
        let mut mine = File::new(rec::CAR);
        mine.set("AAA", "mass", 1.4, Some(1.25)).unwrap();
        let mut above = Stack::new();
        let mut other = File::new(rec::CAR);
        other.set("BBB", "mass", 2.0, None).unwrap();
        above.push("strong", other);
        let r = rows(&orig, &mine, &above);
        let mass = |i: usize| r[i].values.iter().find(|v| v.field == "mass").unwrap().clone();
        assert_eq!((r[0].key.as_str(), mass(0).from, mass(0).game), ("car:AAA", From::Yours, Some(toml::Value::Float(1.4))));
        assert_eq!((mass(1).from, mass(1).yours), (From::Other("strong".into()), None));
        assert_eq!(mass(0).original, Some(toml::Value::Float(1.25)));
    }

    #[test]
    fn an_added_car_is_a_copy_of_the_car_it_names_and_takes_overlay_edits() {
        let orig = vec![record("AAA", 1.25)];
        let text = "[[added]]\nname = \"COPYA\"\ncopy_of = \"AAA\"\n\n[[added]]\nname = \"COPYB\"\ncopy_of = \"COPYA\"\n\n[[added]]\nname = \"COPYC\"\ncopy_of = \"ZZZ\"\n";
        let all = with_added_cars(CAR, &orig, Some(text));
        let names: Vec<String> = all.iter().map(|r| rec::record_name(CAR, r)).collect();
        assert_eq!(names, ["AAA", "COPYA", "COPYB"], "a car copying a missing car is left out");
        assert_eq!(rec::read(rec::field(CAR, "mass").unwrap(), &all[2]), 1.25);
        assert_eq!(with_added_cars(PART, &orig, Some(text)).len(), 1);
        assert_eq!(with_added_cars(CAR, &orig, None).len(), 1);
        let f = plan(&File::new(CAR), &all, &[edit("car:COPYB", "mass", "1.3")]).unwrap();
        assert_eq!(f.get("COPYB", "mass").map(|e| e.value), Some(1.3f32 as f64));
        assert!(plan(&File::new(CAR), &orig, &[edit("car:COPYB", "mass", "1.3")]).is_err());
    }

    #[test]
    fn edits_are_all_or_none_and_checked() {
        let orig = vec![record("AAA", 1.25)];
        let f = File::new(rec::CAR);
        let ok = plan(&f, &orig, &[edit("car:AAA", "mass", "1.3"), edit("car:AAA", "suv", "yes")]).unwrap();
        assert_eq!(ok.entries.len(), 2);
        assert_eq!(label(CAR, &[edit("car:AAA", "mass", "1.3")]), "AAA mass 1.3");
        let bad = plan(&f, &orig, &[edit("car:AAA", "mass", "1.3"), edit("car:AAA", "brake.balance", "1.5"), edit("car:ZZZ", "mass", "1")]).unwrap_err();
        assert_eq!(bad.len(), 2);
        assert!(bad[0].why.contains("outside"), "{}", bad[0].why);
        // The original's value again leaves no entry.
        let back = plan(&ok, &orig, &[edit("car:AAA", "mass", "1.25")]).unwrap();
        assert!(back.get("AAA", "mass").is_none() && back.get("AAA", "suv").is_some());
    }

    #[test]
    fn the_history_items_round_trip() {
        let mut f = File::new(rec::CAR);
        f.set("AAA", "mass", 1.4, Some(1.25)).unwrap();
        f.set("AAA", "rim.size", 18.0, None).unwrap();
        let text = write(&f);
        let list = items(CAR, &text).unwrap();
        assert_eq!(list.iter().map(|i| i.0.as_str()).collect::<Vec<_>>(), ["car:AAA@mass", "car:AAA@rim.size"]);
        assert_eq!(join(CAR, &list).unwrap(), text);
        assert_eq!(items(CAR, "").unwrap(), vec![]);
        assert!(check(CAR, "not toml [").is_err());
        assert_eq!((kind_of_file("records/part.toml"), file_of(PRESET)), (Some(PART), "records/preset.toml"));
    }

    #[test]
    fn a_package_and_a_preset_are_rows_by_their_own_names() {
        let mut p = vec![0u8; rec::PART_SIZE];
        p[0] = 3;
        p[4] = 2;
        let mut q = vec![0u8; rec::PRESET_SIZE];
        q[0x28..0x2B].copy_from_slice(b"RAC");
        let mut f = File::new(PART);
        f.set("engine-2", "part.0.price", 9000.0, Some(0.0)).unwrap();
        let r = rows(&[p], &f, &Stack::new());
        assert_eq!(r[0].key, "part:engine-2");
        let price = r[0].values.iter().find(|v| v.field == "part.0.price").unwrap();
        assert_eq!((price.from.clone(), price.yours.clone()), (From::Yours, Some(toml::Value::Integer(9000))));
        let r = rows(&[q.clone()], &File::new(PRESET), &Stack::new());
        assert_eq!(r[0].key, "preset:RAC");
        let edited = plan(&File::new(PRESET), &[q], &[edit("preset:RAC", "perf_level", "2")]).unwrap();
        assert_eq!(edited.get("RAC", "perf_level").map(|e| e.value), Some(2.0));
    }

    #[test]
    fn career_records_are_rows_by_their_names_and_edit_in_their_own_units() {
        // An event's name is the pool text after the record's bytes; a stage's is its number.
        let mut e = vec![0u8; rec::EVENT_SIZE];
        e[0x30..0x34].copy_from_slice(&1500u32.to_le_bytes());
        e.extend_from_slice(b"S2_CIRCUIT_3");
        let mut st = vec![0u8; rec::STAGE_SIZE];
        st[0] = 2;
        st[2..4].copy_from_slice(&100i16.to_le_bytes());
        let r = rows(&[e.clone()], &File::new(EVENT), &Stack::new());
        assert_eq!(r[0].key, "event:S2_CIRCUIT_3");
        let purse = r[0].values.iter().find(|v| v.field == "purse").unwrap();
        assert_eq!(purse.original, Some(toml::Value::Integer(1500)));
        let edited = plan(&File::new(EVENT), &[e.clone()], &[edit("event:S2_CIRCUIT_3", "purse", "2500")]).unwrap();
        let mut applied = e.clone();
        Stack::new().apply(EVENT, &mut applied);
        let mut stack = Stack::new();
        stack.push("mine", edited);
        stack.apply(EVENT, &mut applied);
        assert_eq!(u32::from_le_bytes(applied[0x30..0x34].try_into().unwrap()), 2500);
        assert_eq!(&applied[..0x30], &e[..0x30]);
        assert_eq!(&applied[0x34..], &e[0x34..]);
        let r = rows(&[st.clone()], &File::new(STAGE), &Stack::new());
        assert_eq!(r[0].key, "stage:2");
        let bad = plan(&File::new(STAGE), &[st], &[edit("stage:2", "outrun_bank", "99999")]).unwrap_err();
        assert!(bad[0].why.contains("outside"), "{}", bad[0].why);
        assert_eq!(kind_of_file("records/cash-pickup.toml"), Some(PICKUP));
        assert!(KINDS.iter().all(|k| !rec::catalog(k).is_empty()));
    }
}
