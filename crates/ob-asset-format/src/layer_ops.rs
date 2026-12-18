//! The operations of a mod pack's entry over the layers below it (docs/modding/asset-format/layering.md §4), for the
//! kinds whose packs change single entries of the engine's own model: `op` is `merge` (the default: the fields present
//! replace the lower layer's), `add` or `replace`, and `disabled` hides an entry without moving the others.

use crate::roads_text::Tab;
use crate::{Refusal, Rule};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Op {
    Merge,
    Add,
    Replace,
}

pub(crate) fn op(t: &mut Tab) -> Result<Op, Refusal> {
    match t.str("op")? {
        None | Some("merge") => Ok(Op::Merge),
        Some("add") => Ok(Op::Add),
        Some("replace") => Ok(Op::Replace),
        Some(o) => Err(Refusal::new(Rule::Conv6, format!("{o:?} is not merge, add or replace")).in_field("op")),
    }
}

/// Whether the key an entry names must exist (MRG.1) or must not (MRG.2).
pub(crate) fn expect(op: Op, found: bool, what: impl std::fmt::Display) -> Result<(), Refusal> {
    match (op, found) {
        (Op::Add, true) => Err(Refusal::new(Rule::Mrg2, format!("{what} exists already (leave out `op` to change it)"))),
        (Op::Merge | Op::Replace, false) => Err(Refusal::new(Rule::Mrg1, format!("{what} does not exist"))),
        _ => Ok(()),
    }
}

/// `disabled`, when the entry says it.
pub(crate) fn disabled(t: &mut Tab) -> Result<Option<bool>, Refusal> {
    let Some(v) = t.value("disabled") else { return Ok(None) };
    v.as_bool()
        .map(Some)
        .ok_or_else(|| Refusal::new(Rule::Conv6, "true or false was expected").in_field("disabled"))
}

/// An entry of a list the layers work on: a disabled one keeps its place and its key.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry<T> {
    pub value: T,
    pub on: bool,
    /// The entry is a pack's addition: no `index` names it.
    pub added: bool,
}

/// The entries of `all`, as the files below the packs give them.
pub fn entries<T: Clone>(all: &[T]) -> Vec<Entry<T>> {
    all.iter().map(|v| Entry { value: v.clone(), on: true, added: false }).collect()
}

/// What the game uses of `all`.
pub fn used<T: Clone>(all: &[Entry<T>]) -> Vec<T> {
    all.iter().filter(|e| e.on).map(|e| e.value.clone()).collect()
}
