//! What differs between two world state files, field by field ([`StateFile::differences`]): the field paths
//! ([`StateFile::dump`]'s nesting, array items as `[n]`) with each side's value. Two files of the same run at the
//! same tick differ nowhere.
use super::state_file::StateFile;
use anyhow::{Context, Result};
use serde_json::Value;

/// One field that differs.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldDifference {
    /// The field's path, as `world.race.me.state.position[0]`.
    pub path: String,
    /// Its value in the first file and in the second, as the dump prints it (`missing` when only the other has it).
    pub a: String,
    pub b: String,
}

/// The fields of `b` that differ from `a`, in nesting order (an object's fields by name). A value of another kind or
/// a list of another length is one difference at its own path; `written_by` (the writing build) is not state.
pub fn fields(a: &Value, b: &Value) -> Vec<FieldDifference> {
    let mut out = Vec::new();
    walk(a, b, &mut String::new(), &mut out);
    out
}

fn show(v: &Value) -> String {
    match v {
        Value::Null => "none".into(),
        Value::String(s) => s.clone(),
        Value::Array(x) => format!("a list of {}", x.len()),
        Value::Object(_) => "a group".into(),
        v => v.to_string(),
    }
}

fn walk(a: &Value, b: &Value, path: &mut String, out: &mut Vec<FieldDifference>) {
    let at = path.len();
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))).collect();
            keys.sort();
            for k in keys {
                if path.is_empty() && k == "written_by" {
                    continue;
                }
                if !path.is_empty() {
                    path.push('.');
                }
                path.push_str(k);
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) => walk(p, q, path, out),
                    (p, q) => out.push(FieldDifference {
                        path: path.clone(),
                        a: p.map_or("missing".into(), show),
                        b: q.map_or("missing".into(), show),
                    }),
                }
                path.truncate(at);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                path.push_str(&format!("[{i}]"));
                walk(p, q, path, out);
                path.truncate(at);
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            out.push(FieldDifference { path: format!("{path}.length"), a: x.len().to_string(), b: y.len().to_string() })
        }
        (p, q) if p == q => {}
        (p, q) => out.push(FieldDifference { path: path.clone(), a: show(p), b: show(q) }),
    }
}

impl StateFile {
    /// Every field as a JSON value (what [`StateFile::dump`] prints; a float that is not finite is `null`).
    pub fn to_json(&self) -> Result<Value> {
        let text = serde_json::to_string(self).context("reading the world state's fields")?;
        serde_json::from_str(&text).context("reading the world state's fields")
    }

    /// The fields where `other` differs from this file, in nesting order; none when the two hold the same state.
    pub fn differences(&self, other: &StateFile) -> Result<Vec<FieldDifference>> {
        Ok(fields(&self.to_json()?, &other.to_json()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn equal_values_differ_nowhere_and_the_writer_is_not_state() {
        let a = json!({ "written_by": "0.11.0", "world": { "x": [1.0, 2.5], "n": null } });
        let b = json!({ "written_by": "0.12.0", "world": { "x": [1.0, 2.5], "n": null } });
        assert!(fields(&a, &b).is_empty());
    }

    #[test]
    fn one_planted_field_is_named_by_its_path() {
        let a = json!({ "world": { "race": { "me": { "pos": [1.0, 2.0, 3.0], "lap": 1 } }, "rng": 7 } });
        let mut b = a.clone();
        b["world"]["race"]["me"]["pos"][1] = json!(2.25);
        assert_eq!(
            fields(&a, &b),
            vec![FieldDifference { path: "world.race.me.pos[1]".into(), a: "2.0".into(), b: "2.25".into() }]
        );
    }

    #[test]
    fn lists_of_another_length_and_missing_fields_are_one_difference_each() {
        let a = json!({ "w": { "cars": [1, 2], "gone": 5 } });
        let b = json!({ "w": { "cars": [1, 2, 3], "new": "x" } });
        let d = fields(&a, &b);
        let at = |p: &str| d.iter().find(|x| x.path == p).unwrap_or_else(|| panic!("{p} in {d:?}")).clone();
        assert_eq!((at("w.cars.length").a.as_str(), at("w.cars.length").b.as_str()), ("2", "3"));
        assert_eq!(at("w.gone").b, "missing");
        assert_eq!(at("w.new").a, "missing");
        assert_eq!(d.len(), 3);
    }
}
