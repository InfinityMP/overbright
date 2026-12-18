//! A pack's changes of one animation text (animation.md §4): fields of the file, and the elements of its lists by
//! their place in the original's list.

use crate::roads_text::int_value;
use crate::text;
use crate::{Refusal, Rule};
use std::collections::HashSet;

/// A list whose elements a pack names by `index`.
pub struct List {
    pub key: &'static str,
    pub add: bool,
    pub disable: bool,
    /// The list is a list of lists (`track_list`).
    pub nested: bool,
}

impl List {
    pub const fn of(key: &'static str) -> List {
        List { key, add: false, disable: false, nested: false }
    }
}

fn path(key: &str, i: usize) -> String {
    format!("{key}[{i}]")
}

/// The original's file with packs' changes over it, the weakest pack first.
#[derive(Clone)]
pub struct Merged {
    doc: toml::Table,
    lists: &'static [List],
    /// How long each list of the original is, by its key (or `key[i]`).
    len: Vec<(String, usize)>,
    off: HashSet<(String, usize)>,
    disabled: bool,
}

impl Merged {
    pub fn new(base: &str, lists: &'static [List]) -> Result<Merged, Refusal> {
        let doc = text::parse_toml(base)?;
        let mut len = Vec::new();
        for l in lists {
            let a = doc.get(l.key).and_then(|v| v.as_array());
            if !l.nested {
                len.push((l.key.to_string(), a.map_or(0, Vec::len)));
            } else {
                for (i, x) in a.into_iter().flatten().enumerate() {
                    len.push((path(l.key, i), x.as_array().map_or(0, Vec::len)));
                }
            }
        }
        Ok(Merged { doc, lists, len, off: HashSet::new(), disabled: false })
    }

    /// Puts one pack's file over the state so far. `check` reads the whole result; a file it refuses, or one with an
    /// element that names nothing, changes nothing.
    pub fn add(&mut self, src: &str, check: &dyn Fn(&toml::Table) -> Result<(), Refusal>) -> Result<(), Refusal> {
        let change = text::parse_toml(src)?;
        let of = |t: &toml::Table| {
            text::SchemaId::parse(t.get("schema").and_then(|s| s.as_str()).unwrap_or_default()).map(|s| (s.kind, s.major))
        };
        if of(&change)? != of(&self.doc)? {
            return Err(Refusal::new(Rule::Ver1, "not the schema of this file").in_field("schema"));
        }
        let mut next = self.clone();
        for (k, v) in change {
            match k.as_str() {
                "schema" | "extras" | "ext" => {}
                "op" if v.as_str() == Some("merge") => {}
                "op" => return Err(Refusal::new(Rule::Mrg3, "a pack merges into this file").in_field("op")),
                "disabled" => next.disabled = v.as_bool().unwrap_or(false),
                _ => match self.lists.iter().find(|l| l.key == k) {
                    None => {
                        next.doc.insert(k, v);
                    }
                    Some(l) if l.nested => {
                        let outer = array(&k, v)?;
                        for (i, v) in outer.into_iter().enumerate() {
                            next.list(l, &path(&k, i), Some(i), array(&k, v)?)?;
                        }
                    }
                    Some(l) => next.list(l, &k, None, array(&k, v)?)?,
                },
            }
        }
        check(&next.result())?;
        *self = next;
        Ok(())
    }

    fn list(&mut self, l: &List, name: &str, at: Option<usize>, changes: Vec<toml::Value>) -> Result<(), Refusal> {
        let no = |rule, why: String| Refusal::new(rule, why).in_field(name);
        let len = self.len.iter().find(|x| x.0 == name).map(|x| x.1);
        let len = len.ok_or_else(|| no(Rule::Mrg4, "the original has no such list".into()))?;
        let mut base = self.doc.get_mut(l.key).and_then(|v| v.as_array_mut());
        if let Some(i) = at {
            base = base.and_then(|a| a.get_mut(i)).and_then(|v| v.as_array_mut());
        }
        if base.is_none() {
            self.doc.insert(l.key.to_string(), toml::Value::Array(Vec::new()));
            base = self.doc.get_mut(l.key).and_then(|v| v.as_array_mut());
        }
        let base = base.expect("just made");
        for c in changes {
            let toml::Value::Table(mut c) = c else { return Err(no(Rule::Conv6, "a table was expected".into())) };
            let op = c.remove("op");
            let op = op.as_ref().map(|o| o.as_str().unwrap_or_default());
            let off = c.remove("disabled").is_some_and(|d| d.as_bool() == Some(true));
            match (c.remove("index"), op) {
                (None, Some("add")) if l.add => base.push(toml::Value::Table(c)),
                (None, Some("add")) => return Err(no(Rule::Mrg3, "this list takes no new elements".into())),
                (None, _) => return Err(no(Rule::Mrg4, "an element needs `index`, or `op = \"add\"`".into())),
                (Some(i), None | Some("merge")) => {
                    let i = int_value(&i, 0, len as i64 - 1).map_err(|m| no(Rule::Mrg4, format!("`index`: {m}")))? as usize;
                    if off && !l.disable {
                        return Err(no(Rule::Mrg3, "an element of this list cannot be switched off".into()));
                    }
                    if off {
                        self.off.insert((name.to_string(), i));
                    }
                    let e = base.get_mut(i).and_then(|v| v.as_table_mut());
                    e.ok_or_else(|| no(Rule::Mrg4, "no such element".into()))?.extend(c);
                }
                (Some(_), Some(o)) => return Err(no(Rule::Mrg3, format!("`op = {o:?}` with an `index`"))),
            }
        }
        Ok(())
    }

    /// Whether a pack switched the whole file off.
    pub fn disabled(&self) -> bool {
        self.disabled
    }

    /// The file as the game reads it.
    pub fn result(&self) -> toml::Table {
        let mut d = self.doc.clone();
        for l in self.lists.iter().filter(|l| l.disable) {
            if let Some(a) = d.get_mut(l.key).and_then(|v| v.as_array_mut()) {
                let mut i = 0;
                a.retain(|_| {
                    i += 1;
                    !self.off.contains(&(l.key.to_string(), i - 1))
                });
            }
        }
        d
    }
}

fn array(key: &str, v: toml::Value) -> Result<Vec<toml::Value>, Refusal> {
    match v {
        toml::Value::Array(a) => Ok(a),
        _ => Err(Refusal::new(Rule::Conv6, "a list was expected").in_field(key)),
    }
}
