//! A mod's add-on parts as Studio writes them (docs/modding/add-on-parts.md, "In Studio"): `cars/parts.toml`, one
//! `[[part]]` table per part. Studio adds a declaration at the end of the file and takes one out by its name; the rest
//! of the text (other declarations, comments, a hand-made layout) stays as it is. What is written is read back by the
//! loader's own reader ([`read_declarations`]) and judged by its own check ([`check`]), so a declaration the loader
//! would leave out is refused here with the same words.

use ob_assets::car::addon_parts::{NAME_MAX, NewPart, check, read_declarations};

/// Where the mod keeps its parts: a document of the mod's history, so adding or removing one is an undo step.
pub const FILE: &str = ob_assets::car::addon_parts::FILE;

/// A part as the form or the command line gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    /// A car name (the game's or the mod's), or `*`.
    pub car: String,
    pub slot: u8,
    pub name: String,
    /// The part it starts from: its hash (`0x1A2B3C4D`) or its name.
    pub copy_of: String,
    /// 1 to 3; None: the source's.
    pub level: Option<u8>,
}

fn quoted(s: &str) -> String {
    format!("{s:?}")
}

fn block(s: &Spec) -> String {
    let mut out = format!("[[part]]\ncar = {}\nslot = {}\nname = {}\ncopy_of = {}\n", quoted(&s.car), s.slot, quoted(&s.name), quoted(&s.copy_of));
    if let Some(l) = s.level {
        out.push_str(&format!("level = {l}\n"));
    }
    out
}

/// The parts file `text` with `spec` added at its end. `cars` are the names a part may be for (the game's and the
/// mod's own). The reasons, when the file does not read or the part would be left out by the loader.
pub fn add(text: Option<&str>, spec: &Spec, cars: &[String]) -> Result<String, Vec<String>> {
    let spec = Spec { car: spec.car.trim().to_string(), name: spec.name.trim().to_string(), copy_of: spec.copy_of.trim().to_string(), ..spec.clone() };
    if spec.copy_of.is_empty() {
        return Err(vec!["give the part it starts from (its hash or its name)".into()]);
    }
    if [&spec.name, &spec.car, &spec.copy_of].iter().any(|s| s.chars().any(char::is_control)) {
        return Err(vec![format!("the name must be 1 to {NAME_MAX} plain characters")]);
    }
    let old = text.unwrap_or("");
    read_declarations(old, "this mod").map_err(|e| vec![format!("{FILE} does not read: {e}")])?;
    let mut now = old.trim_end().to_string();
    if !now.is_empty() {
        now.push_str("\n\n");
    }
    now.push_str(&block(&spec));
    let decls = read_declarations(&now, "this mod").map_err(|e| vec![e])?;
    let problems = check(&decls, cars);
    match problems.last().cloned().flatten() {
        Some(why) => Err(vec![why]),
        None => Ok(now),
    }
}

/// The lines of each `[[part]]` table of `text`: (first line with the comments right above it, end), and its name.
fn blocks(text: &str) -> Vec<(usize, usize, Option<String>)> {
    let lines: Vec<&str> = text.lines().collect();
    let header = |l: &str| l.trim_start().starts_with('[');
    let heads: Vec<usize> = (0..lines.len()).filter(|&i| header(lines[i])).collect();
    let start_of = |h: usize| {
        let mut s = h;
        while s > 0 && lines[s - 1].trim_start().starts_with('#') {
            s -= 1;
        }
        s
    };
    heads
        .iter()
        .enumerate()
        .filter(|&(_, &h)| lines[h].trim() == "[[part]]")
        .map(|(k, &h)| {
            let end = heads.get(k + 1).map_or(lines.len(), |&n| start_of(n));
            let body = lines[h..end].join("\n");
            let name = read_declarations(&body, "this mod").ok().and_then(|d| d.into_iter().next()).map(|p| p.name);
            (start_of(h), end, name)
        })
        .collect()
}

/// The parts file without the part `name` (the first of that name), and the removed declaration. None: no such part.
/// The text is None when nothing but comments and blank lines is left (the file goes).
pub fn remove(text: &str, name: &str) -> Option<(Option<String>, NewPart)> {
    let (s, e, _) = blocks(text).into_iter().find(|b| b.2.as_deref() == Some(name))?;
    let gone = read_declarations(&text.lines().skip(s).take(e - s).collect::<Vec<_>>().join("\n"), "this mod").ok()?.into_iter().next()?;
    let kept: Vec<&str> = text.lines().take(s).chain(text.lines().skip(e)).collect();
    let mut out = kept.join("\n");
    while out.contains("\n\n\n") {
        out = out.replace("\n\n\n", "\n\n");
    }
    let out = out.trim_end().to_string();
    let live = out.lines().any(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'));
    Some((live.then(|| out + "\n"), gone))
}

#[cfg(test)]
mod tests;
