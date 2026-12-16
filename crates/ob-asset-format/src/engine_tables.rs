//! Engine table overrides (docs/modding/asset-format/engine-tables.md): a mod pack changes values of the engine's
//! built-in tables (`ob_formats::exe_tables`) with one file per table, `tables/<name>.toml`. The tables a file may
//! name are the number tables of [`NUMBER_TABLES`] (the handling, race tune, drift, AI and collision curves); every
//! other table of the holder is refused by name (`TBL.2`).
//!
//! * [`parse`]: the file's text, checked against the built-in table's shape and type (`TBL.1`-`TBL.4`, `TBL.9`,
//!   `TBL.10`).
//! * [`load`]: the packs' files in load order; [`merged`] applies them to a fresh copy of the built-in tables,
//!   leaving out a file whose guards no longer match (`TBL.5`). No file: None, the built-in tables stay in use.

use std::collections::BTreeSet;
use std::path::PathBuf;

use ob_formats::exe_tables::{self, NUMBER_TABLES, Numbers, NumbersMut, Tables};

use crate::{Refusal, Rule, float, text};

/// The schema id a writer of this version puts in an override file.
pub const SCHEMA: &str = "ob.engine-table/1.0";
/// The folder of a pack that holds the override files.
pub const DIR: &str = "tables";
/// The limit of an override file.
pub const MAX_FILE: usize = 1 << 20;

/// The number type of a table's entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    F32,
    I32,
}

/// A table override files may name: its dimensions and type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub name: &'static str,
    pub dims: &'static [usize],
    pub ty: Ty,
}

impl Shape {
    /// How many entries the table has.
    pub fn len(&self) -> usize {
        self.dims.iter().product()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The flat index of a full path (`at` with one index per dimension).
    pub fn flat(&self, at: &[usize]) -> Option<usize> {
        if at.len() != self.dims.len() || at.iter().zip(self.dims).any(|(i, d)| i >= d) {
            return None;
        }
        Some(at.iter().zip(self.dims).fold(0, |acc, (i, d)| acc * d + i))
    }

    /// The full path of a flat index.
    pub fn path(&self, mut flat: usize) -> Vec<usize> {
        let mut at = vec![0; self.dims.len()];
        for (k, d) in self.dims.iter().enumerate().rev() {
            at[k] = flat % d;
            flat /= d;
        }
        at
    }
}

/// The table `name` if override files may name it.
pub fn shape(name: &str) -> Option<Shape> {
    let (name, dims) = NUMBER_TABLES.iter().find(|t| t.0 == name)?;
    let ty = match exe_tables::builtin().numbers(name)? {
        Numbers::F32(_) => Ty::F32,
        Numbers::I32(_) => Ty::I32,
    };
    Some(Shape { name, dims, ty })
}

/// Every table override files may name, in holder order.
pub fn shapes() -> Vec<Shape> {
    NUMBER_TABLES.iter().filter_map(|t| shape(t.0)).collect()
}

/// The built-in value at a flat index.
pub fn builtin_value(s: &Shape, flat: usize) -> f64 {
    match exe_tables::builtin().numbers(s.name) {
        Some(Numbers::F32(v)) => f64::from(v[flat]),
        Some(Numbers::I32(v)) => f64::from(v[flat]),
        None => f64::NAN,
    }
}

/// One value an override file sets.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The flat index into the table.
    pub flat: usize,
    pub value: f64,
    /// The built-in value the author changed (`TBL.5`).
    pub guard: Option<f64>,
}

/// A checked override file.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub table: String,
    pub entries: Vec<Entry>,
}

impl File {
    pub fn new(table: &str) -> File {
        File { table: table.into(), entries: Vec::new() }
    }

    /// The entry at a flat index.
    pub fn get(&self, flat: usize) -> Option<&Entry> {
        self.entries.iter().find(|e| e.flat == flat)
    }

    /// Sets one value (with its guard), checked; a value equal to the built-in one removes the entry.
    pub fn set(&mut self, flat: usize, value: f64) -> Result<(), Refusal> {
        let s = shape(&self.table).ok_or_else(|| Refusal::new(Rule::Tbl1, format!("no table `{}`", self.table)))?;
        if flat >= s.len() {
            return Err(Refusal::new(Rule::Tbl3, format!("the table has {} entries", s.len())));
        }
        check(s.ty, value)?;
        let guard = builtin_value(&s, flat);
        self.entries.retain(|e| e.flat != flat);
        if !same(s.ty, value, guard) {
            self.entries.push(Entry { flat, value, guard: Some(guard) });
            self.entries.sort_by_key(|e| e.flat);
        }
        Ok(())
    }
}

fn same(ty: Ty, a: f64, b: f64) -> bool {
    match ty {
        Ty::F32 => (a as f32).to_bits() == (b as f32).to_bits(),
        Ty::I32 => a == b,
    }
}

fn check(ty: Ty, v: f64) -> Result<(), Refusal> {
    match ty {
        Ty::F32 if !v.is_finite() || v.abs() > f64::from(f32::MAX) => {
            Err(Refusal::new(Rule::Tbl4, format!("{v} is not a finite 32-bit float")))
        }
        Ty::I32 if v.fract() != 0.0 || v < f64::from(i32::MIN) || v > f64::from(i32::MAX) => {
            Err(Refusal::new(Rule::Tbl4, format!("{v} is not a 32-bit whole number")))
        }
        _ => Ok(()),
    }
}

fn number(ty: Ty, v: &toml::Value) -> Result<f64, Refusal> {
    let v = match (ty, v) {
        (Ty::I32, toml::Value::Integer(i)) => *i as f64,
        (Ty::I32, other) => {
            return Err(Refusal::new(Rule::Tbl3, format!("a whole number was expected, found {}", other.type_str())));
        }
        (Ty::F32, toml::Value::Integer(i)) => *i as f64,
        (Ty::F32, other @ (toml::Value::Float(_) | toml::Value::String(_))) => {
            f64::from(float::read_f32(other, float::Allow::default()).map_err(|e| Refusal::new(Rule::Tbl4, e.message))?)
        }
        (Ty::F32, other) => {
            return Err(Refusal::new(Rule::Tbl3, format!("a number was expected, found {}", other.type_str())));
        }
    };
    check(ty, v)?;
    Ok(v)
}

/// The values of `v` at the path `at` (shorter than the table's dimensions: `v` is the nested array below it).
fn expand(s: &Shape, at: &[usize], v: &toml::Value, out: &mut Vec<(usize, f64)>) -> Result<(), Refusal> {
    if at.len() == s.dims.len() {
        let flat =
            s.flat(at).ok_or_else(|| Refusal::new(Rule::Tbl3, format!("{at:?} is outside the table {:?}", s.dims)))?;
        out.push((flat, number(s.ty, v)?));
        return Ok(());
    }
    let d = s.dims[at.len()];
    let a = v.as_array().ok_or_else(|| Refusal::new(Rule::Tbl3, format!("an array of {d} was expected at {at:?}")))?;
    if a.len() != d {
        return Err(Refusal::new(Rule::Tbl3, format!("an array of {d} was expected at {at:?}, found {}", a.len())));
    }
    for (i, x) in a.iter().enumerate() {
        let mut p = at.to_vec();
        p.push(i);
        expand(s, &p, x, out)?;
    }
    Ok(())
}

fn path(v: &toml::Value) -> Result<Vec<usize>, Refusal> {
    let a = v.as_array().ok_or_else(|| Refusal::new(Rule::Conv6, "`at` must be a list of indices"))?;
    if a.len() > 8 {
        return Err(Refusal::new(Rule::Tbl3, "`at` has more than 8 steps"));
    }
    a.iter()
        .map(|i| match i.as_integer() {
            Some(i) if (0..=i64::from(u32::MAX)).contains(&i) => Ok(i as usize),
            _ => Err(Refusal::new(Rule::Tbl3, "`at` holds positions from 0 (the number tables have no named fields)")),
        })
        .collect()
}

/// Reads and checks the text of `tables/<name>.toml` (`name` is the file's name without `.toml`).
pub fn parse(name: &str, bytes: &[u8]) -> Result<File, Refusal> {
    let text = text::decode(bytes, MAX_FILE, Rule::Conv12)?;
    let doc = text::parse_toml(text)?;
    let schema =
        doc.get("schema").and_then(toml::Value::as_str).ok_or_else(|| Refusal::new(Rule::Conv3, "no `schema`"))?;
    if !schema.starts_with("ob.engine-table/1.") {
        return Err(Refusal::new(Rule::Conv3, format!("`{schema}` is not an engine table schema this reader knows")));
    }
    for k in doc.keys() {
        if !["schema", "table", "op", "value", "set", "made_for"].contains(&k.as_str()) {
            return Err(Refusal::new(Rule::Conv4, format!("unknown key `{k}`")));
        }
    }
    let table = doc.get("table").and_then(toml::Value::as_str).unwrap_or_default();
    if table != name {
        return Err(Refusal::new(Rule::Tbl1, format!("the file is `tables/{name}.toml` but its table is `{table}`")));
    }
    let Some(s) = shape(name) else {
        let known = exe_tables::FIELD_PINS.iter().any(|p| p.0 == name);
        return Err(if known {
            Refusal::new(Rule::Tbl2, format!("`{name}` is not one of the number tables a pack may change"))
        } else {
            Refusal::new(Rule::Tbl1, format!("the engine has no table `{name}`"))
        });
    };
    let op = doc.get("op").map_or(Some("merge"), toml::Value::as_str).unwrap_or("");
    let mut values: Vec<(usize, f64, Option<f64>)> = Vec::new();
    match (op, doc.get("value"), doc.get("set")) {
        ("replace", Some(v), None) => {
            let mut out = Vec::new();
            expand(&s, &[], v, &mut out).map_err(|e| e.in_field("value"))?;
            values.extend(out.into_iter().map(|(f, v)| (f, v, None)));
        }
        ("merge", None, Some(set)) => {
            let sets = set.as_array().ok_or_else(|| Refusal::new(Rule::Conv6, "`set` must be a list of tables"))?;
            let mut seen = BTreeSet::new();
            for (i, e) in sets.iter().enumerate() {
                let at_field = format!("set[{i}]");
                let t = e
                    .as_table()
                    .ok_or_else(|| Refusal::new(Rule::Conv6, "a table was expected").in_field(&at_field))?;
                for k in t.keys() {
                    if !["at", "value", "guard"].contains(&k.as_str()) {
                        return Err(Refusal::new(Rule::Conv4, format!("unknown key `{k}`")).in_field(&at_field));
                    }
                }
                let get = |k: &str| {
                    t.get(k).ok_or_else(|| Refusal::new(Rule::Conv5, format!("`{k}` is missing")).in_field(&at_field))
                };
                let at = path(get("at")?).map_err(|e| e.in_field(&at_field))?;
                let mut vals = Vec::new();
                expand(&s, &at, get("value")?, &mut vals).map_err(|e| e.in_field(&format!("{at_field}.value")))?;
                let mut guards = Vec::new();
                if let Some(g) = t.get("guard") {
                    expand(&s, &at, g, &mut guards).map_err(|e| e.in_field(&format!("{at_field}.guard")))?;
                }
                for (k, (flat, v)) in vals.into_iter().enumerate() {
                    if !seen.insert(flat) {
                        return Err(
                            Refusal::new(Rule::Tbl9, format!("{:?} is set twice", s.path(flat))).in_field(&at_field)
                        );
                    }
                    values.push((flat, v, guards.get(k).map(|g| g.1)));
                }
            }
        }
        _ => {
            return Err(Refusal::new(
                Rule::Tbl10,
                "`op = \"replace\"` takes `value`, `op = \"merge\"` (the default) takes `set`, never both",
            ));
        }
    }
    let mut entries: Vec<Entry> = values.into_iter().map(|(flat, value, guard)| Entry { flat, value, guard }).collect();
    entries.sort_by_key(|e| e.flat);
    Ok(File { table: name.into(), entries })
}

/// The file's text, as Studio writes it: one `[[set]]` per changed value, with its guard.
pub fn render(file: &File) -> String {
    let Some(s) = shape(&file.table) else { return String::new() };
    let mut out = format!("schema = \"{SCHEMA}\"\ntable = {}\n", text::toml_string(&file.table));
    let num = |v: f64| match s.ty {
        Ty::F32 => text::toml_inline(&toml::Value::Float(f64::from(v as f32))),
        Ty::I32 => format!("{}", v as i64),
    };
    for e in &file.entries {
        let at: Vec<String> = s.path(e.flat).iter().map(|i| i.to_string()).collect();
        out += &format!("\n[[set]]\nat = [{}]\nvalue = {}\n", at.join(", "), num(e.value));
        if let Some(g) = e.guard {
            out += &format!("guard = {}\n", num(g));
        }
    }
    out
}

/// Whether every guard of `file` matches the running program's built-in value (`TBL.5`: one stale guard leaves the
/// whole file out).
pub fn check_guards(file: &File) -> Result<(), Refusal> {
    let s = shape(&file.table).ok_or_else(|| Refusal::new(Rule::Tbl1, format!("no table `{}`", file.table)))?;
    for e in &file.entries {
        if let Some(g) = e.guard {
            let now = builtin_value(&s, e.flat);
            if !same(s.ty, g, now) {
                return Err(Refusal::new(
                    Rule::Tbl5,
                    format!("{:?}: made for {g}, this program has {now}", s.path(e.flat)),
                ));
            }
        }
    }
    Ok(())
}

/// Reads `tables/*.toml` of each pack folder (weakest first, each pack's files by name); a refused file is left out
/// and returned with its reason.
pub fn load(roots: &[(String, PathBuf)]) -> (Vec<(String, File)>, Vec<Refusal>) {
    let mut files = Vec::new();
    let mut refused = Vec::new();
    for (id, root) in roots {
        let Ok(dir) = ob_core::dir_order::read_dir(root.join(DIR)) else { continue };
        let mut names: Vec<String> = dir
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter_map(|n| n.strip_suffix(".toml").map(str::to_string))
            .collect();
        names.sort();
        for n in names {
            let rel = format!("{DIR}/{n}.toml");
            let parsed = std::fs::read(root.join(&rel))
                .map_err(|e| Refusal::new(Rule::Conv12, e.to_string()))
                .and_then(|b| parse(&n, &b))
                .and_then(|f| check_guards(&f).map(|()| f));
            match parsed {
                Ok(f) if !f.entries.is_empty() => files.push((id.clone(), f)),
                Ok(_) => {}
                Err(r) => refused.push(r.in_pack(id).at_path(&rel)),
            }
        }
    }
    (files, refused)
}

/// Writes the files' values into `t`, weakest first (the strongest pack's value last).
pub fn apply(t: &mut Tables, files: &[(String, File)]) {
    for (_, f) in files {
        match t.numbers_mut(&f.table) {
            Some(NumbersMut::F32(v)) => f.entries.iter().for_each(|e| v[e.flat] = e.value as f32),
            Some(NumbersMut::I32(v)) => f.entries.iter().for_each(|e| v[e.flat] = e.value as i32),
            None => {}
        }
    }
}

/// The tables the packs' files make: None when no file changes anything (the built-in tables stay in use).
pub fn merged(files: &[(String, File)]) -> Option<Tables> {
    if files.iter().all(|(_, f)| f.entries.is_empty()) {
        return None;
    }
    let mut t = Tables::builtin();
    apply(&mut t, files);
    Some(t)
}

/// The pack whose file decides a value (the strongest that names it), with its value.
pub fn winner<'a>(files: &'a [(String, File)], table: &str, flat: usize) -> Option<(&'a str, f64)> {
    files
        .iter()
        .rev()
        .find_map(|(p, f)| (f.table == table).then(|| f.get(flat).map(|e| (p.as_str(), e.value))).flatten())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(t: &Tables) -> Vec<(&'static str, String)> {
        t.field_texts()
    }

    #[test]
    fn every_number_table_has_its_shape() {
        for (name, dims) in NUMBER_TABLES {
            let s = shape(name).unwrap();
            let n = match exe_tables::builtin().numbers(name).unwrap() {
                Numbers::F32(v) => v.len(),
                Numbers::I32(v) => v.len(),
            };
            assert_eq!(n, dims.iter().product::<usize>(), "{name}");
            assert_eq!(s.flat(&s.path(n - 1)), Some(n - 1));
        }
    }

    #[test]
    fn a_merge_changes_exactly_those_values_and_nothing_else() {
        let g = builtin_value(&shape("drift_tune").unwrap(), 4);
        let text = format!(
            "schema = \"{SCHEMA}\"\ntable = \"drift_tune\"\n\n[[set]]\nat = [0, 4]\nvalue = 0.75\nguard = {g:?}\n"
        );
        let f = parse("drift_tune", text.as_bytes()).unwrap();
        assert_eq!(f.entries, vec![Entry { flat: 4, value: 0.75, guard: Some(g) }]);
        let t = merged(&[("p".into(), f.clone())]).unwrap();
        assert_eq!(t.drift_tune[0][4], 0.75);
        let (a, b) = (bits(&t), bits(exe_tables::builtin()));
        let differ: Vec<&str> = a.iter().zip(&b).filter(|(x, y)| x.1 != y.1).map(|(x, _)| x.0).collect();
        assert_eq!(differ, ["drift_tune"]);
        // The text Studio writes reads back the same.
        assert_eq!(parse("drift_tune", render(&f).as_bytes()).unwrap(), f);
    }

    #[test]
    fn no_file_keeps_the_builtin_tables() {
        assert!(merged(&[]).is_none());
        assert!(merged(&[("p".into(), File::new("ai_lock"))]).is_none());
        let (files, refused) = load(&[("none".into(), PathBuf::from("/nonexistent"))]);
        assert!(files.is_empty() && refused.is_empty());
    }

    #[test]
    fn the_stronger_pack_wins_and_replace_sets_the_whole_table() {
        let row: Vec<String> = (0..10).map(|i| format!("{}.5", i)).collect();
        let replace =
            format!("schema = \"{SCHEMA}\"\ntable = \"ai_lock\"\nop = \"replace\"\nvalue = [{}]\n", row.join(", "));
        let weak = parse("ai_lock", replace.as_bytes()).unwrap();
        assert_eq!(weak.entries.len(), 10);
        let strong = parse(
            "ai_lock",
            format!("schema = \"{SCHEMA}\"\ntable = \"ai_lock\"\n[[set]]\nat = [2]\nvalue = 9\n").as_bytes(),
        )
        .unwrap();
        let files = vec![("weak".to_string(), weak), ("strong".to_string(), strong)];
        let t = merged(&files).unwrap();
        assert_eq!((t.ai_lock[1], t.ai_lock[2]), (1.5, 9.0));
        assert_eq!(winner(&files, "ai_lock", 2), Some(("strong", 9.0)));
    }

    #[test]
    fn the_rules() {
        let f = |name: &str, body: &str| {
            parse(name, format!("schema = \"{SCHEMA}\"\n{body}").as_bytes()).map_err(|r| r.rule)
        };
        assert_eq!(f("ai_lock", "table = \"drift_tune\"\n[[set]]\nat = [0]\nvalue = 1.0"), Err(Rule::Tbl1));
        assert_eq!(f("nope", "table = \"nope\"\n[[set]]\nat = [0]\nvalue = 1.0"), Err(Rule::Tbl1));
        assert_eq!(f("vp6", "table = \"vp6\"\n[[set]]\nat = [0]\nvalue = 1"), Err(Rule::Tbl2));
        assert_eq!(f("ai_lock", "table = \"ai_lock\"\n[[set]]\nat = [10]\nvalue = 1.0"), Err(Rule::Tbl3));
        assert_eq!(f("ai_lock", "table = \"ai_lock\"\n[[set]]\nat = [0]\nvalue = true"), Err(Rule::Tbl3));
        assert_eq!(f("ai_lock", "table = \"ai_lock\"\nop = \"replace\"\nvalue = [1.0]"), Err(Rule::Tbl3));
        assert_eq!(
            f("drift_level_points", "table = \"drift_level_points\"\n[[set]]\nat = [0, 0]\nvalue = 1.5"),
            Err(Rule::Tbl3)
        );
        assert_eq!(f("ai_lock", "table = \"ai_lock\"\n[[set]]\nat = [0]\nvalue = 1e40"), Err(Rule::Tbl4));
        assert_eq!(f("ai_lock", "table = \"ai_lock\"\n[[set]]\nat = [0]\nvalue = nan"), Err(Rule::Tbl4));
        assert_eq!(
            f("ai_lock", "table = \"ai_lock\"\n[[set]]\nat = [1]\nvalue = 1.0\n[[set]]\nat = [1]\nvalue = 2.0"),
            Err(Rule::Tbl9)
        );
        assert_eq!(f("ai_lock", "table = \"ai_lock\"\nop = \"replace\""), Err(Rule::Tbl10));
        assert_eq!(f("ai_lock", "table = \"ai_lock\"\nop = \"merge\"\nvalue = [1.0]"), Err(Rule::Tbl10));
        let stale = parse(
            "ai_lock",
            format!("schema = \"{SCHEMA}\"\ntable = \"ai_lock\"\n[[set]]\nat = [0]\nvalue = 1.0\nguard = 123.0")
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(check_guards(&stale).map_err(|r| r.rule), Err(Rule::Tbl5));
    }

    #[test]
    fn set_writes_a_guard_and_the_builtin_value_removes_the_entry() {
        let mut f = File::new("lateral");
        f.set(7, 2.0).unwrap();
        let g = builtin_value(&shape("lateral").unwrap(), 7);
        assert_eq!(f.entries, vec![Entry { flat: 7, value: 2.0, guard: Some(g) }]);
        f.set(7, g).unwrap();
        assert!(f.entries.is_empty());
        assert_eq!(f.set(99, 1.0).map_err(|r| r.rule), Err(Rule::Tbl3));
    }

    #[test]
    fn the_files_of_the_packs_load_in_order() {
        let s = ob_testkit::Scratch::new("engine-tables-load");
        let pack = |id: &str, body: &str| {
            let root = s.path().join(id);
            std::fs::create_dir_all(root.join(DIR)).unwrap();
            std::fs::write(
                root.join(DIR).join("ai_lock.toml"),
                format!("schema = \"{SCHEMA}\"\ntable = \"ai_lock\"\n{body}"),
            )
            .unwrap();
            (id.to_string(), root)
        };
        let roots = vec![
            pack("a", "[[set]]\nat = [0]\nvalue = 1.0"),
            pack("b", "[[set]]\nat = [0]\nvalue = 2.0\nguard = 77.0"),
        ];
        let (files, refused) = load(&roots);
        assert_eq!(files.len(), 1);
        assert_eq!((refused[0].rule, refused[0].pack.as_deref()), (Rule::Tbl5, Some("b")));
    }
}
