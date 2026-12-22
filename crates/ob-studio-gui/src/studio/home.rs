//! What Studio knows about the player's mods without opening one for writing (Home's rows, the status bar): read
//! through the mod's history (`ob_studio::history`), as its writer has it, unsaved steps included, without taking
//! its lock.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result};

use ob_studio::history;
use ob_studio::history::History;
use ob_map::tools::map::format::{MapMod, PropEdit};
use ob_map::tools::map::store;
use super::words;

/// How the mod's work stands on the disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saved {
    /// Everything is in the mod's files.
    Saved,
    /// Unsaved steps found on opening: in the journal, not in the files, until restored or discarded.
    Behind,
    /// The last steps are in the journal (kept through a crash) and go to the files at the next quiet point,
    /// in a moment.
    Saving,
    /// The mod's files do not read.
    Error(String),
}

/// One mod as Home lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModSummary {
    /// Its folder name (its id in addresses).
    pub folder: String,
    pub dir: PathBuf,
    /// Its name as the mod gives it (the folder name when it has none).
    pub name: String,
    pub moved: usize,
    pub added: usize,
    pub hidden: usize,
    pub races: usize,
    /// What it changes beyond props and races: (one, many, how many), only the kinds it has.
    pub more: Vec<(&'static str, &'static str, usize)>,
    /// It is on in the player's game (`enabled.txt`).
    pub in_game: bool,
    pub saved: Saved,
    /// Another program has it open for writing (that program's name): Studio shows it read-only.
    pub read_only_by: Option<String>,
    /// The step Ctrl+Z takes back and the one Ctrl+Y makes again.
    pub ends: super::changes::Ends,
    /// The map file does not read and has a safe repair (Home's and the Mod page's Repair button).
    pub repairable: bool,
}

impl ModSummary {
    /// The number of changes, of every kind.
    pub fn changes(&self) -> usize {
        self.moved + self.added + self.hidden + self.races + self.more.iter().map(|m| m.2).sum::<usize>()
    }

    /// Its files do not read: what it changes is not known.
    pub fn unreadable(&self) -> Option<&str> {
        if let Saved::Error(why) = &self.saved { Some(why) } else { None }
    }

    /// The row under its name: "2 races · 9 prop edits · on in your game".
    pub fn line(&self) -> String {
        let state = if self.in_game { "on in your game" } else { "off" };
        if self.unreadable().is_some() {
            return format!("{} · {state}", words::does_not_read());
        }
        let props = self.moved + self.added + self.hidden;
        let mut parts = vec![];
        if self.races > 0 {
            parts.push(plural(self.races, "race", "races"));
        }
        if props > 0 {
            parts.push(plural(props, "prop edit", "prop edits"));
        }
        parts.extend(self.more.iter().map(|&(one, many, n)| plural(n, one, many)));
        if parts.is_empty() {
            parts.push("nothing changed yet".into());
        }
        parts.push(state.into());
        parts.join(" · ")
    }

    /// Home's "Changes" row.
    pub fn changes_text(&self) -> String {
        if self.unreadable().is_some() {
            return words::t(words::CHANGES_NOT_KNOWN).into();
        }
        if self.changes() == 0 {
            return words::t(words::NONE_YET_THE_ORIGINAL_EVERYWHERE).into();
        }
        let mut parts = vec![];
        for (n, one, many) in [
            (self.moved, "moved", "moved"),
            (self.added, "added", "added"),
            (self.hidden, "hidden", "hidden"),
            (self.races, "race", "races"),
        ] {
            if n > 0 {
                parts.push(format!("{n} {}", if n == 1 { one } else { many }));
            }
        }
        parts.extend(self.more.iter().map(|&(one, many, n)| plural(n, one, many)));
        parts.join(" · ")
    }
}

/// "1 race", "3 races".
pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What a mod changes beyond its props and races, counted as its pages list it: map edits of the other kinds, painted
/// textures, added cars, edited records, texts; any other document of its history counts as one.
fn more_changes(m: &MapMod, h: &History, docs: &[String]) -> Vec<(&'static str, &'static str, usize)> {
    let mut texts = 0;
    let (mut textures, mut cars, mut records, mut others) = (0, 0, 0, 0);
    for d in docs {
        let Some(text) = h.doc(d).filter(|t| !t.trim().is_empty()) else { continue };
        if d == store::FILE {
        } else if d == ob_studio::looks::FILE {
            textures = ob_studio::looks::Looks::parse(text).map_or(0, |l| l.entries.len());
        } else if d == ob_studio::cars::FILE {
            cars = ob_studio::cars::read(Some(text)).map_or(0, |a| a.cars.len());
        } else if let Some(i) = ob_studio::records::FILES.iter().position(|f| f == d) {
            let Ok(f) = ob_studio::records::read(ob_studio::records::KINDS[i], text) else { continue };
            records += f.entries.iter().map(|e| e.record.as_str()).collect::<std::collections::BTreeSet<_>>().len();
        } else if ob_studio::strings::language_of_file(d).is_some() {
            texts += ob_studio::strings::read(text).map_or(0, |t| t.entries.len());
        } else {
            others += 1;
        }
    }
    let all = [
        ("road edit", "road edits", m.roads.len()),
        ("lamp", "lamps", m.lamps.len()),
        ("collision edit", "collision edits", m.collision.len()),
        ("prop look", "prop looks", m.looks.len()),
        ("texture", "textures", textures),
        ("car", "cars", cars),
        ("data edit", "data edits", records),
        ("text", "texts", texts),
        ("other file", "other files", others),
    ];
    all.into_iter().filter(|a| a.2 > 0).collect()
}

/// Read one mod's summary (`maps`: the mods' folder).
pub fn summary(maps: &Path, folder: &str) -> Result<ModSummary> {
    let dir = maps.join(folder);
    let edir = store::editor_dir(maps, folder);
    let docs = ob_studio::mod_docs(&dir);
    let h = History::open_read(&dir, &edir, &docs, Arc::new(history::disk::Real))
        .with_context(|| format!("reading the history of {folder}"))?;
    let in_game = store::enabled(maps).iter().any(|f| f == folder);
    let read_only_by = h.read_only_by().flatten().map(|o| o.program.clone());
    let ends = super::changes::Ends::of(&h);
    let saved_state = if h.pending().is_some() { Saved::Behind } else { Saved::Saved };
    let text = h.doc(store::FILE).unwrap_or_default();
    let mut s = ModSummary {
        folder: folder.into(),
        dir,
        name: folder.into(),
        moved: 0,
        added: 0,
        hidden: 0,
        races: 0,
        more: vec![],
        in_game,
        saved: saved_state,
        read_only_by,
        ends,
        repairable: false,
    };
    match MapMod::parse(text) {
        Ok(m) => {
            if !m.name.trim().is_empty() {
                s.name = m.name.trim().to_string();
            }
            for p in &m.props {
                match p {
                    PropEdit::Move { .. } => s.moved += 1,
                    PropEdit::Delete { .. } => s.hidden += 1,
                    _ => s.added += 1,
                }
            }
            s.races = m.races.len();
            s.more = more_changes(&m, &h, &docs);
        }
        Err(e) => {
            let mut why = format!("{} does not read: {e}", store::FILE);
            if !ob_studio::cli::repairs(text).is_empty() {
                for f in ob_studio::writer_bugs::check(text, h.saved_by().as_ref()) {
                    why.push_str(&format!(". {}", f.sentence()));
                }
                s.repairable = true;
            }
            s.saved = Saved::Error(why)
        }
    }
    Ok(s)
}

/// Every mod in `maps`, sorted by folder; one that does not read at all is left out (and logged).
/// The mod `--mod` names: a mod's folder name in the mods folder `maps`, or the path of a mod's folder (the one
/// holding `map.obmap`) anywhere. The mods folder to show (a path's own parent folder when it is not `maps`) and the
/// mod's folder name in it; neither is an error that says what was looked for.
pub fn find_mod(maps: &Path, arg: &str) -> Result<(PathBuf, String), String> {
    if ob_map::tools::map::format::valid_id(arg) && maps.join(arg).join(store::FILE).is_file() {
        return Ok((maps.to_path_buf(), arg.to_string()));
    }
    let given = Path::new(arg);
    if given.join(store::FILE).is_file() {
        let dir = std::fs::canonicalize(given).unwrap_or_else(|_| given.to_path_buf());
        let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
        let Some(parent) = dir.parent().filter(|_| ob_map::tools::map::format::valid_id(&name)) else {
            return Err(format!(
                "{}: a mod's folder name may use only a-z, 0-9, - and _ (rename the folder)",
                given.display()
            ));
        };
        let same = std::fs::canonicalize(maps).is_ok_and(|m| m == parent);
        return Ok((if same { maps.to_path_buf() } else { parent.to_path_buf() }, name));
    }
    if given.is_dir() {
        return Err(format!("{} is a folder but not a mod: it has no {}", given.display(), store::FILE));
    }
    Err(format!(
        "no mod {arg}: it is not a mod's folder, and your mods folder {} has no mod of that name",
        maps.display()
    ))
}

pub fn all(maps: &Path) -> Vec<ModSummary> {
    store::list(maps)
        .into_iter()
        .filter_map(|f| match summary(maps, &f) {
            Ok(s) => Some(s),
            Err(e) => {
                log::warn!("studio: {f}: {e:#}");
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ob-studio-home-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// `--mod` takes a mod's folder name or its folder's path; anything else is said, not opened as nothing.
    #[test]
    fn a_mod_is_found_by_name_or_by_path() {
        let maps = temp("find");
        let other = maps.parent().unwrap().join(format!("ob-studio-home-find-other-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&other);
        for d in [maps.join("docks"), other.join("bayview")] {
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(store::FILE), "overbright-map 1\nname = X\n").unwrap();
        }
        std::fs::create_dir_all(other.join("Not A Mod")).unwrap();
        std::fs::write(other.join("Not A Mod").join(store::FILE), "overbright-map 1\n").unwrap();
        std::fs::create_dir_all(other.join("empty")).unwrap();
        let s = |p: &Path| p.to_string_lossy().into_owned();
        assert_eq!(find_mod(&maps, "docks"), Ok((maps.clone(), "docks".into())));
        assert_eq!(find_mod(&maps, &s(&maps.join("docks"))), Ok((maps.clone(), "docks".into())));
        let elsewhere = std::fs::canonicalize(&other).unwrap();
        assert_eq!(find_mod(&maps, &s(&other.join("bayview"))), Ok((elsewhere, "bayview".into())));
        let e = find_mod(&maps, "harbour").unwrap_err();
        assert!(e.contains("no mod harbour") && e.contains(&s(&maps)), "{e}");
        let e = find_mod(&maps, &s(&other.join("empty"))).unwrap_err();
        assert!(e.contains("not a mod: it has no map.obmap"), "{e}");
        let e = find_mod(&maps, &s(&other.join("Not A Mod"))).unwrap_err();
        assert!(e.contains("a-z, 0-9"), "{e}");
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn a_new_mod_reads_as_nothing_changed() {
        let maps = temp("new");
        std::fs::create_dir_all(maps.join("harbour-edits")).unwrap();
        std::fs::write(maps.join("harbour-edits").join(store::FILE), "overbright-map 1\nname = Harbour edits\n")
            .unwrap();
        let s = summary(&maps, "harbour-edits").unwrap();
        assert_eq!(s.name, "Harbour edits");
        assert_eq!(s.changes(), 0);
        assert_eq!(s.saved, Saved::Saved);
        assert!(!s.in_game);
        assert_eq!(s.line(), "nothing changed yet · off");
        assert_eq!(s.changes_text(), "None yet · the original everywhere");
        store::set_enabled(&maps, "harbour-edits", true).unwrap();
        assert!(summary(&maps, "harbour-edits").unwrap().in_game);
        assert_eq!(all(&maps).len(), 1);
        let _ = std::fs::remove_dir_all(&maps);
    }

    #[test]
    fn a_broken_file_is_an_error_row_not_a_crash() {
        let maps = temp("broken");
        std::fs::create_dir_all(maps.join("bad")).unwrap();
        std::fs::write(maps.join("bad").join(store::FILE), "not a map mod").unwrap();
        let s = summary(&maps, "bad").unwrap();
        assert!(matches!(s.saved, Saved::Error(_)), "{s:?}");
        let _ = std::fs::remove_dir_all(&maps);
    }
}
