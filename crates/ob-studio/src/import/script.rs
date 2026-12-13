//! The script importer: an endscript (`.end`, the text script of the community's Binary and Binarius editors; the
//! language is documented in full by their Endscript project, docs/modding/community-formats.md) brought into the
//! open mod as data changes: the `update_collection`, `increase_collection` and `decrease_collection` lines that set a
//! value of a car type record the game already has become entries of the mod's `records/car.toml` overlay
//! (docs/modding/asset-format/records.md). Nothing else is taken: a line that adds or removes a record, edits
//! strings, textures, files, careers or parts, sits inside a choice or a check (`checkbox`, `combobox`, `if`), or sets
//! a field whose place in the record has not been checked is listed as not taken, with the reason.
//!
//! Which field a script's name is: Binarius' property names are those of the Darius library (MIT), whose car type
//! class reads the record at fixed offsets; [`field_of`] lists the names whose offset and size equal a field of
//! [`ob_asset_format::records`]'s car catalog. A name outside that list is refused, not guessed.
//!
//! The path can be the `.end` or `.endscript` file. Saves and the game folder are never touched.

use std::path::{Path, PathBuf};

use ob_asset_format::records as rec;

use super::{Failed, Importer, Verdict};
use crate::data::CellEdit;
use crate::records;
use crate::session::Level;

/// The script commands of the Endscript documentation (for telling a command from an option line).
const COMMANDS: &[&str] = &[
    "version",
    "append",
    "watermark",
    "stop_errors",
    "infobox",
    "checkbox",
    "combobox",
    "if",
    "end",
    "add_collection",
    "copy_collection",
    "remove_collection",
    "update_collection",
    "increase_collection",
    "decrease_collection",
    "static",
    "move_collection_up",
    "move_collection_down",
    "move_collection_first",
    "move_collection_last",
    "import",
    "import_all",
    "missing_performance_configs",
    "add_incareer",
    "copy_incareer",
    "remove_incareer",
    "update_incareer",
    "add_inparts",
    "copy_inparts",
    "remove_inparts",
    "update_inparts",
    "move_inparts",
    "reverse_inparts",
    "sort_inparts",
    "replace_inparts",
    "clear_inparts",
    "add_attribute_inparts",
    "remove_attribute_inparts",
    "update_attribute_inparts",
    "move_attribute_inparts",
    "reverse_attribute_inparts",
    "sort_attribute_inparts",
    "add_custom_attribute_inparts",
    "update_custom_attribute_inparts",
    "add_string",
    "update_string",
    "add_or_update_string",
    "remove_string",
    "add_texture",
    "copy_texture",
    "remove_texture",
    "replace_texture",
    "update_texture",
    "add_or_replace_texture",
    "bind_textures",
    "new",
    "delete",
    "discard",
    "unpack_stream",
    "pack_stream",
    "create_file",
    "create_folder",
    "erase_file",
    "erase_folder",
    "move_file",
    "move_folder",
    "add_ini",
    "update_ini",
    "add_or_update_ini",
];
/// Commands that change nothing in the data (shown to a person, or a note for the editor).
const HARMLESS: [&str; 4] = ["version", "watermark", "stop_errors", "infobox"];

/// The car field a script names: `(node, sub-part, property)` as the lines write them (any case), the catalog key
/// of the field at the same place of the record. Offsets are those of the Darius car type class (`CarTypeInfo`,
/// `EngineInfo`, `RigidBodyInfo`, `TireInfo`); only equal offset and size are listed.
pub fn field_of(node: &str, sub: &str, prop: &str) -> Option<String> {
    let (n, s, p) = (node.to_ascii_lowercase(), sub.to_ascii_lowercase(), prop.to_ascii_lowercase());
    let numbered = |prefix: &str, count: usize| -> Option<usize> {
        let k: usize = p.strip_prefix(prefix)?.parse().ok()?;
        (1..=count).contains(&k).then_some(k - 1)
    };
    match (n.as_str(), s.as_str()) {
        ("", "") => match p.as_str() {
            "centerofgravityx" => Some("com.x".into()),
            "centerofgravityy" => Some("com.y".into()),
            "centerofgravityz" => Some("com.z".into()),
            "issuv" => Some("suv".into()),
            "isskinnable" => Some("skin.composited".into()),
            _ => numbered("maxinstances", 5).map(|k| format!("traffic.cap.{k}")),
        },
        ("engine", "engine") => match p.as_str() {
            "idlerpm" => Some("engine.idle_rpm".into()),
            "redlinerpm" => Some("engine.redline_rpm".into()),
            "maxrpm" => Some("engine.max_rpm".into()),
            "momentofinertia" => Some("engine.inertia".into()),
            _ => numbered("torquecurve", 9)
                .map(|k| format!("engine.torque.{k}"))
                .or_else(|| numbered("turbotorquecurve", 9).map(|k| format!("engine.curve_334.{k}")))
                .or_else(|| numbered("enginebraking", 3).map(|k| format!("engine.braking.{k}"))),
        },
        ("body", "body") => match p.as_str() {
            "mass" => Some("mass".into()),
            "xdim" => Some("size.length".into()),
            "ydim" => Some("size.width".into()),
            "zdim" => Some("size.height".into()),
            "inertiatensor0x" => Some("inertia.roll".into()),
            "inertiatensor1y" => Some("inertia.pitch".into()),
            "inertiatensor2z" => Some("inertia.yaw".into()),
            _ => None,
        },
        ("tire", "tire_front" | "tire_rear") => {
            let side = if s == "tire_front" { "front" } else { "rear" };
            let key = match p.as_str() {
                "maxslipangle" => "slip_angle_scale",
                "maxload" => "load_scale",
                "forcescale" => "lateral_scale",
                "staticfrictioncoefficient" => "grip",
                "dynamicfrictioncoefficient" => "sliding",
                _ => return None,
            };
            Some(format!("tyre.{side}.{key}"))
        }
        _ => None,
    }
}

/// One script line cut into words (blanks separate; double quotes group; `\"` is a quote inside a group and `\\"`
/// ends a group with a backslash).
fn words(line: &str) -> Vec<String> {
    let c: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if c[i].is_whitespace() {
            i += 1;
        } else if c[i] == '"' {
            i += 1;
            let mut w = String::new();
            while i < c.len() && c[i] != '"' {
                if c[i] == '\\' && c.get(i + 1) == Some(&'"') {
                    w.push('"');
                    i += 2;
                } else if c[i] == '\\' && c.get(i + 1) == Some(&'\\') && c.get(i + 2) == Some(&'"') {
                    w.push('\\');
                    i += 2;
                } else {
                    w.push(c[i]);
                    i += 1;
                }
            }
            i += 1;
            out.push(w);
        } else {
            let s = i;
            while i < c.len() && !c[i].is_whitespace() {
                i += 1;
            }
            out.push(c[s..i].iter().collect());
        }
    }
    out
}

/// Whether a file name is a game file the car types are read from: `GLOBAL\GLOBALB.BUN` and `GLOBAL\GLOBALB.LZC`
/// (observed: the decompressed LZC of the reference install equals the BUN byte for byte).
fn is_globalb(name: &str) -> bool {
    let n = name.replace('\\', "/").to_ascii_lowercase();
    n == "global/globalb.bun" || n == "global/globalb.lzc"
}

struct Refused {
    line: usize,
    text: String,
    why: String,
}

/// A value change the script makes, in order.
struct Change {
    car: String,
    key: String,
    /// The value after the line.
    value: f64,
}

struct Plan {
    notes: Vec<Verdict>,
    changes: Vec<Change>,
    refused: Vec<Refused>,
    errors: Vec<String>,
    /// The overlay as it would be written (None: nothing changes).
    out: Option<rec::File>,
    unchanged: usize,
    warnings: Vec<String>,
}

fn plan(file: &Path, mod_dir: &Path, originals: Option<Vec<Vec<u8>>>) -> Plan {
    let mut p = Plan {
        notes: Vec::new(),
        changes: Vec::new(),
        refused: Vec::new(),
        errors: Vec::new(),
        out: None,
        unchanged: 0,
        warnings: Vec::new(),
    };
    let text = match std::fs::read(file) {
        Ok(b) => String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string(),
        Err(e) => {
            p.errors.push(format!("The script does not read: {e}"));
            return p;
        }
    };
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    if ext == "endxml" || first.eq_ignore_ascii_case("[VERSN3]") {
        p.errors.push("This is a description page for the community's mod launcher, not a list of commands".into());
        return p;
    }
    if first.eq_ignore_ascii_case("[VERSN2]") {
        p.notes.push(Verdict::new(Level::Info, "Endscript, version 2 format"));
    } else if ext == "end" {
        p.errors.push("A .end script starts with the line [VERSN2]".into());
        return p;
    } else {
        p.notes.push(Verdict::new(Level::Warning, "No [VERSN2] line; read as an .endscript file"));
    }
    let Some(originals) = originals.or_else(|| {
        let root = ob_assets::qol::setup::game_root()?;
        records::originals(&root, records::CAR).ok()
    }) else {
        p.errors.push("The game's car records are not available, so a value cannot be checked against them".into());
        return p;
    };
    let mine = match std::fs::read_to_string(mod_dir.join(records::file_of(records::CAR))) {
        Ok(t) => match records::read(records::CAR, &t) {
            Ok(f) => f,
            Err(e) => {
                p.errors.push(format!("The mod's records/car.toml does not read: {e}"));
                return p;
            }
        },
        Err(_) => rec::File::new(records::CAR),
    };
    let record_of =
        |name: &str| originals.iter().find(|r| rec::record_name(records::CAR, r).eq_ignore_ascii_case(name));
    let mut depth = 0usize;
    let mut refused: Vec<Refused> = Vec::new();
    let mut changes: Vec<Change> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let no = i + 1;
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with("//")
            || line.starts_with('#')
            || line.starts_with('{')
            || line.starts_with('}')
        {
            continue;
        }
        if line.starts_with('[') && no == 1 || line.eq_ignore_ascii_case("[VERSN2]") {
            continue;
        }
        let w = words(line);
        let Some(cmd) = w.first().map(|c| c.to_ascii_lowercase()) else { continue };
        let known = COMMANDS.contains(&cmd.as_str());
        let mut refuse =
            |why: &str| refused.push(Refused { line: no, text: line.chars().take(72).collect(), why: why.into() });
        if matches!(cmd.as_str(), "checkbox" | "combobox" | "if") {
            depth += 1;
            refuse(
                "the script asks a question or tests a condition; the importer cannot answer it, so nothing inside is taken",
            );
            continue;
        }
        if cmd == "end" && depth > 0 {
            depth -= 1;
            continue;
        }
        if depth > 0 {
            if known {
                refuse("inside a choice or a check");
            }
            continue;
        }
        if HARMLESS.contains(&cmd.as_str()) {
            continue;
        }
        if !known {
            refuse("not a command of the Endscript documentation");
            continue;
        }
        let args = &w[1..];
        match cmd.as_str() {
            "update_collection" | "increase_collection" | "decrease_collection" => {
                if args.len() < 5 {
                    refuse("too few words for this command");
                    continue;
                }
                if !is_globalb(&args[0]) || !args[1].eq_ignore_ascii_case("CarTypeInfos") {
                    refuse("only the car types of GLOBAL\\GLOBALB (CarTypeInfos) are read");
                    continue;
                }
                let car = args[2].to_ascii_uppercase();
                let Some(r) = record_of(&car) else {
                    refuse("the game has no car of this name; adding cars is not taken here");
                    continue;
                };
                let (path, value) = (&args[3..args.len() - 1], &args[args.len() - 1]);
                let (node, sub, prop) = match path {
                    [prop] => ("", "", prop.as_str()),
                    [node, sub, prop] => (node.as_str(), sub.as_str(), prop.as_str()),
                    _ => {
                        refuse("a field path of this shape is not matched to the car record");
                        continue;
                    }
                };
                let Some(key) = field_of(node, sub, prop) else {
                    refuse(
                        "this field is not matched to a field of the car record (only fields whose place was checked are taken)",
                    );
                    continue;
                };
                let Some(f) = rec::field(records::CAR, &key) else { continue };
                let name = rec::record_name(records::CAR, r);
                if mine.get(&name, &key).is_some() {
                    refuse("the mod's records/car.toml sets this value already; nothing is written over it");
                    continue;
                }
                let before = changes
                    .iter()
                    .rev()
                    .find(|c| c.car == name && c.key == key)
                    .map_or_else(|| rec::read(f, r), |c| c.value);
                let v = if cmd == "update_collection" {
                    rec::parse_text(f, value)
                } else {
                    value
                        .parse::<f64>()
                        .map_err(|_| format!("\"{value}\" is not a number"))
                        .map(|a| if cmd == "increase_collection" { before + a } else { before - a })
                        .and_then(|v| rec::check_value(f, v).map(|_| v).map_err(|e| e.message))
                };
                match v {
                    Ok(v) => changes.push(Change { car: name, key, value: v }),
                    Err(why) => refuse(&why),
                }
            }
            "add_collection" | "copy_collection" | "remove_collection" | "static" | "import" | "import_all" => {
                refuse("adds, removes or bulk-edits records; only single existing values are changed")
            }
            "add_string" | "update_string" | "add_or_update_string" | "remove_string" => {
                refuse("changes the game's text; not part of this importer")
            }
            "append" => refuse("reads another script file; import that file by itself"),
            _ => refuse("not a change of a car type value"),
        }
    }
    p.refused = refused;
    p.changes = changes;
    // The changes into the overlay, checked together.
    let mut edits: Vec<CellEdit> = Vec::new();
    let mut last: Vec<&Change> = Vec::new();
    for c in &p.changes {
        match last.iter_mut().find(|o| o.car == c.car && o.key == c.key) {
            Some(o) => *o = c,
            None => last.push(c),
        }
    }
    for c in &last {
        if let Some(f) = rec::field(records::CAR, &c.key) {
            let key: &'static str =
                rec::catalog(records::CAR).iter().find(|x| x.key == f.key).map(|x| x.key.as_str()).unwrap_or("");
            edits.push(CellEdit {
                key: records::key_of(records::CAR, &c.car),
                field: key,
                text: rec::text_of(f, c.value),
            });
        }
    }
    match records::plan(&mine, &originals, &edits) {
        Ok(f) => {
            p.unchanged = last.len().saturating_sub(f.entries.len().saturating_sub(mine.entries.len()));
            p.warnings = rec::warnings(&f, &originals)
                .into_iter()
                .filter(|w| !mine.entries.iter().any(|e| w.starts_with(&format!("{} {}:", e.record, e.field))))
                .collect();
            if f.entries.len() > mine.entries.len() {
                p.out = Some(f);
            }
        }
        Err(bad) => {
            for b in bad {
                p.errors.push(format!("{} {}: {}", b.row, b.column, b.why));
            }
        }
    }
    p
}

fn grouped(refused: &[Refused]) -> Vec<Verdict> {
    let mut groups: Vec<(&str, Vec<&Refused>)> = Vec::new();
    for r in refused {
        match groups.iter_mut().find(|(w, _)| *w == r.why) {
            Some((_, v)) => v.push(r),
            None => groups.push((&r.why, vec![r])),
        }
    }
    groups
        .into_iter()
        .map(|(why, v)| {
            let first = v[0];
            let more = if v.len() > 1 { format!(" and {} more", v.len() - 1) } else { String::new() };
            Verdict::new(Level::Warning, format!("Not taken: line {} ({}){more}: {why}", first.line, first.text))
        })
        .collect()
}

/// The importer for endscripts. `originals`: the game's car type records when known (None: read from the game
/// folder; a game that cannot be read stops the import).
pub struct Script {
    pub originals: Option<Vec<Vec<u8>>>,
}

impl Script {
    pub fn new() -> Script {
        Script { originals: None }
    }

    pub fn with_originals(originals: Vec<Vec<u8>>) -> Script {
        Script { originals: Some(originals) }
    }
}

impl Default for Script {
    fn default() -> Script {
        Script::new()
    }
}

impl Importer for Script {
    fn name(&self) -> &'static str {
        "Script file"
    }

    fn detect(&self, file: &Path) -> bool {
        file.is_file()
            && file
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| ["end", "endscript", "endxml"].iter().any(|x| e.eq_ignore_ascii_case(x)))
    }

    fn verdicts(&self, file: &Path, mod_dir: &Path) -> Vec<Verdict> {
        let p = plan(file, mod_dir, self.originals.clone());
        let mut v = p.notes;
        v.extend(p.errors.iter().map(|e| Verdict::new(Level::Error, e.clone())));
        if p.errors.is_empty() {
            let n = p.out.as_ref().map_or(0, |f| f.entries.len());
            let cars: Vec<&str> = {
                let mut c: Vec<&str> = Vec::new();
                for ch in &p.changes {
                    if !c.contains(&ch.car.as_str()) {
                        c.push(&ch.car);
                    }
                }
                c
            };
            if p.changes.is_empty() {
                v.push(Verdict::new(Level::Error, "The script changes no value of a car type that can be taken"));
            } else {
                v.push(Verdict::new(
                    Level::Info,
                    format!(
                        "Takes {} value changes of {} cars ({}) into records/car.toml",
                        p.changes.len() - p.unchanged.min(p.changes.len()),
                        cars.len(),
                        cars.iter().take(5).copied().collect::<Vec<_>>().join(", ")
                    ),
                ));
                if p.unchanged > 0 {
                    v.push(Verdict::new(
                        Level::Info,
                        format!("{} values equal the game's own and need no entry", p.unchanged),
                    ));
                }
                let _ = n;
            }
            v.extend(p.warnings.iter().map(|w| Verdict::new(Level::Warning, w.clone())));
        }
        v.extend(grouped(&p.refused));
        v.push(Verdict::new(Level::Info, "Saves and the game folder are not touched; only existing values change"));
        v.sort_by_key(|x| std::cmp::Reverse(x.level));
        v
    }

    fn import(&self, file: &Path, mod_dir: &Path) -> Result<Vec<PathBuf>, Failed> {
        let p = plan(file, mod_dir, self.originals.clone());
        if !p.errors.is_empty() || p.changes.is_empty() {
            return Err(Failed::Disk("the script did not pass its checks".into()));
        }
        let Some(out) = p.out else {
            return Err(Failed::Disk("every value in the script equals the game's own; nothing to write".into()));
        };
        let rel = PathBuf::from(records::file_of(records::CAR));
        let to = mod_dir.join(&rel);
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d).map_err(|e| Failed::Disk(e.to_string()))?;
        }
        ob_core::platform::fs::write_atomic(&to, records::write(&out).as_bytes(), false)
            .map_err(|e| Failed::Disk(e.to_string()))?;
        Ok(vec![rel])
    }
}

#[cfg(test)]
mod tests;
