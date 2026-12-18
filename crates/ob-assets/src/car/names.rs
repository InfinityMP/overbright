//! The names the game shows for its car types: the make and the model from the language table, as the car lot
//! puts them together (`ob_menus` `CarChoice::new`: the string of `bin_hash(<type name>)`, "Peugeot", and of
//! `bin_hash("CAR_NAME_<type name>")`, "206"; one of them alone when both are the same).
//!
//! The car type's own record is no name to show: its type name is the internal one ("PEUGOT", spelt so in the
//! game files) and its manufacturer field another spelling ("PEUGEOT"), so joining the two gave "PEUGEOT PEUGOT".

use std::collections::HashMap;
use std::path::Path;

use ob_formats::formats::hash::bin_hash;

use crate::frontend::feng::strings::Strings;

/// The name the game shows for a car type: "Peugeot 206", from the language table `strings`; the internal type name
/// when the table has neither the make nor the model.
pub fn shown_name(strings: Option<&Strings>, type_name: &str) -> String {
    let get = |k: &str| strings.and_then(|s| s.get(bin_hash(k))).map(str::trim).filter(|s| !s.is_empty());
    match (get(type_name), get(&format!("CAR_NAME_{type_name}"))) {
        (Some(make), Some(model)) if make.eq_ignore_ascii_case(model) => model.to_string(),
        (Some(make), Some(model)) => format!("{make} {model}"),
        (None, Some(model)) => model.to_string(),
        (Some(make), None) => make.to_string(),
        (None, None) => type_name.to_string(),
    }
}

/// Every car type of the game at `root` by the bin hash of its type name (what a save's car record holds), with
/// the name the game shows for it, in `language` (its text file `LANGUAGES/<language>.bin`, else English's).
pub fn shown_names(root: &Path, language: &str) -> Option<HashMap<u32, String>> {
    let globalb = ob_core::game_fs::read(root, "GLOBAL/GLOBALB.BUN").ok()?;
    let types = super::parse_car_types(&globalb).ok()?;
    let read = |l: &str| Strings::load(root, &format!("LANGUAGES/{l}.bin")).ok();
    let strings = read(language).or_else(|| read("English"));
    Some(types.into_iter().map(|t| (bin_hash(&t.name), shown_name(strings.as_ref(), &t.name))).collect())
}
