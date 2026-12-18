//! The registry as a mod's editor sees it (Studio's Cars workspace, docs/modding/studio.md): the game's cars, the
//! cars of the mod being edited and of the other packs switched on, all through the one [`Registry`], with what
//! keeps a name from being used and what is wrong with each added car.
//!
//! The mod being edited comes first (its cars keep their names; another pack adding one of them is a clash that
//! pack loses, as it would if the mod were the strongest pack). The other packs follow, strongest first.

use std::path::{Path, PathBuf};

use ob_formats::formats::parts::PartDb;

use super::added::{FILE, preset_records_original, read_declarations};
use super::registry::{NewCar, Registry, Tables, valid_name};

/// The source name of the mod being edited.
pub const MINE: &str = "this mod";

/// Why a name cannot be used for a new car.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// A car the game has.
    Base,
    /// A car another pack adds (its id).
    Pack(String),
    /// A car this mod adds.
    Mine,
}

/// How bad a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warning,
    Error,
}

/// One added car in the view.
#[derive(Clone, Debug, PartialEq)]
pub struct Car {
    pub name: String,
    pub copy_of: String,
    /// The pack that adds it; None for the mod being edited.
    pub pack: Option<String>,
    /// The career event whose win offers it in the car lot.
    pub unlock: Option<String>,
    /// Its own engine sound and 0–60 factors.
    pub tables: Tables,
}

/// The view: the registry made over the game's data from the mod's declarations and the other packs'.
pub struct View {
    reg: Registry,
    /// Every declaration in the order added (a clash's loser included), with its source.
    declared: Vec<NewCar>,
    /// Each source's folder (the mod's, when it has one; the packs').
    dirs: Vec<(String, PathBuf)>,
    /// The career's event names, when the caller has them: an unlock naming another is an error.
    events: Vec<String>,
}

impl View {
    /// The view over the game's GLOBALB (`globalb`), the mod being edited (`mine`: its `cars/added.toml` text as its
    /// history holds it, and its folder for the car units) and the other packs switched on (`others`, weakest
    /// first as [`crate::mod_packs::roots`] gives them; the edited mod's own entry, if it is one of them, is left
    /// out by the caller).
    pub fn new(
        globalb: &[u8],
        mine: (Option<&str>, Option<&Path>),
        others: &[(String, PathBuf)],
    ) -> Result<View, String> {
        let base = super::car_type_records_original(globalb).map_err(|e| format!("{e:#}"))?;
        let db = PartDb::load(globalb).map_err(|e| format!("{e:#}"))?;
        let mut reg = Registry::new(base, &db, preset_records_original(globalb));
        let mut declared = Vec::new();
        let mut dirs = Vec::new();
        if let Some(d) = mine.1 {
            dirs.push((MINE.to_string(), d.to_path_buf()));
        }
        let mut sources: Vec<(String, Result<Vec<NewCar>, String>)> = vec![];
        if let Some(t) = mine.0 {
            sources.push((MINE.into(), read_declarations(t, MINE)));
        }
        for (id, root) in others.iter().rev() {
            if let Ok(t) = std::fs::read_to_string(root.join(FILE)) {
                sources.push((id.clone(), read_declarations(&t, id)));
                dirs.push((id.clone(), root.clone()));
            }
        }
        for (id, cars) in sources {
            match cars {
                Ok(cars) => {
                    for c in cars {
                        declared.push(c.clone());
                        let _ = reg.add(c);
                    }
                }
                Err(e) if id == MINE => return Err(format!("{FILE} does not read: {e}")),
                Err(e) => log::warn!("mod pack {id}: {FILE} does not read: {e}"),
            }
        }
        Ok(View { reg, declared, dirs, events: Vec::new() })
    }

    /// The career's event names, so that checks can judge an added car's `unlock`.
    pub fn with_events(mut self, events: Vec<String>) -> View {
        self.events = events;
        self
    }

    /// The registry behind the view.
    pub fn registry(&self) -> &Registry {
        &self.reg
    }

    /// The game's own cars, in type-index order.
    pub fn base_cars(&self) -> Vec<String> {
        self.reg.base_names()
    }

    /// Every added car in force: the mod's, then the other packs', in slot order.
    pub fn added_cars(&self) -> Vec<Car> {
        self.reg
            .added()
            .iter()
            .map(|a| Car {
                name: a.name.clone(),
                copy_of: a.copy_of.clone(),
                pack: (a.source != MINE).then(|| a.source.clone()),
                unlock: a.unlock.clone(),
                tables: a.tables.clone(),
            })
            .collect()
    }

    /// The game's cars an added car can take its engine sound from ([`Registry::engine_cars`]).
    pub fn engine_cars(&self) -> Vec<String> {
        self.reg.engine_cars()
    }

    /// Why `name` cannot be used for a new car of the mod, if it cannot.
    pub fn clash(&self, name: &str) -> Option<Taken> {
        if self.reg.base_names().iter().any(|b| b.eq_ignore_ascii_case(name)) {
            return Some(Taken::Base);
        }
        let a = self.reg.get(name)?;
        Some(if a.source == MINE { Taken::Mine } else { Taken::Pack(a.source.clone()) })
    }

    /// The folder of `source`'s car unit `name`, when it has one (`cars/<NAME>/GEOMETRY.BIN`).
    fn unit(&self, source: &str, name: &str) -> Option<PathBuf> {
        let (_, dir) = self.dirs.iter().find(|(s, _)| s == source)?;
        let d = dir.join("cars").join(name);
        d.join("GEOMETRY.BIN").is_file().then_some(d)
    }

    /// What is wrong with the added car `name` (one the mod declares, or another pack's in force).
    pub fn checks(&self, name: &str) -> Vec<(Level, String)> {
        let mut out = vec![];
        let mine = self.declared.iter().any(|d| d.name == name && d.source == MINE);
        if !mine && self.reg.get(name).is_none() {
            return out;
        }
        let source =
            if mine { MINE.to_string() } else { self.reg.get(name).map(|a| a.source.clone()).unwrap_or_default() };
        if !valid_name(name) {
            out.push((
                Level::Error,
                "the name is not a car type name: capital letters, digits and _, at most 31".into(),
            ));
        }
        for r in self.reg.refused().iter().filter(|r| r.name == name && r.source == source) {
            out.push((Level::Error, r.why.clone()));
        }
        for c in self.reg.clashes().iter().filter(|c| c.name == name) {
            if c.kept == source {
                for o in &c.left_out {
                    out.push((Level::Warning, format!("{o} adds a car with the same name; this one is used")));
                }
            } else if c.left_out.contains(&source) {
                out.push((Level::Error, format!("{} adds a car with the same name and comes first", c.kept)));
            }
        }
        if let Some(a) = self.reg.get(name).filter(|a| a.source == source) {
            if self.unit(&source, name).is_none() {
                out.push((
                    Level::Warning,
                    format!("no car unit (cars/{name}/GEOMETRY.BIN): the game does not offer the car until it has one"),
                ));
            }
            out.push((Level::Info, format!("type {}, {} parts of its own copied from {}", a.slot, a.parts, a.copy_of)));
            match a.unlock.as_deref() {
                None => out.push((Level::Info, "offered in the car lot from the start".into())),
                Some(e) if !self.events.is_empty() && !self.events.iter().any(|x| x.eq_ignore_ascii_case(e)) => {
                    out.push((Level::Error, format!("the career has no event {e}: the car would stay locked")));
                }
                Some(e) => out.push((Level::Info, format!("offered in the car lot once the event {e} is won"))),
            }
            if let Some(e) = &a.unknown_engine {
                let heard = a.tables.engine.as_ref().unwrap_or(&a.base);
                out.push((Level::Error, format!("the game has no car {e} with an engine sound: the car sounds as {heard}")));
            } else if let Some(e) = &a.tables.engine {
                out.push((Level::Info, format!("engine sound of {e}")));
            }
            for (v, what) in [(a.tables.zero_60_factor, "0-60"), (a.tables.zero_100_factor, "0-100")] {
                out.extend(v.map(|v| (Level::Info, format!("{what} mph factor of its own: {v}"))));
            }
        }
        out
    }

    /// The car whose model and values stand for `name` on the Bench: the base car its copy chain starts from.
    /// None when `name` is not an added car in force.
    pub fn preview_source(&self, name: &str) -> Option<String> {
        self.reg.get(name).map(|a| a.base.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Over the game's data: the mod's car and a pack's of the same name (the mod's kept, the pack's in the clash
    /// list), names taken by a base car, by the mod and by the pack, checks and the preview source.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn the_view_answers_from_the_one_registry() {
        let root = ob_core::game_root();
        let g = super::super::shared_file(&ob_core::game_fs::path(&root, "GLOBAL/GLOBALB.BUN")).unwrap();
        let dir = std::env::temp_dir().join(format!("ob-registry-view-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pack = dir.join("pack");
        std::fs::create_dir_all(pack.join("cars")).unwrap();
        std::fs::write(
            pack.join(FILE),
            "[[added]]\nname = \"OBTEST\"\ncopy_of = \"FOCUS\"\n\n[[added]]\nname = \"OBPACK\"\ncopy_of = \"FOCUS\"\n",
        )
        .unwrap();
        super::super::sample_unit::write(&pack.join("cars/OBPACK"), "OBPACK").unwrap();
        let mine = "[[added]]\nname = \"OBTEST\"\ncopy_of = \"PEUGOT\"\n\n[[added]]\nname = \"OBCOPY\"\ncopy_of = \"OBTEST\"\n";
        let v = View::new(&g, (Some(mine), Some(&dir.join("mine"))), &[("other-pack".into(), pack.clone())]).unwrap();
        assert_eq!(v.base_cars().len(), crate::car::NATIVE_CAR_TYPES);
        let names: Vec<(String, Option<String>)> = v.added_cars().into_iter().map(|c| (c.name, c.pack)).collect();
        assert_eq!(
            names,
            [("OBTEST".into(), None), ("OBCOPY".into(), None), ("OBPACK".into(), Some("other-pack".to_string()))]
        );
        assert_eq!(v.clash("PEUGOT"), Some(Taken::Base));
        assert_eq!(v.clash("OBTEST"), Some(Taken::Mine));
        assert_eq!(v.clash("OBPACK"), Some(Taken::Pack("other-pack".into())));
        assert_eq!(v.clash("OBFREE"), None);
        // The two-pack clash: shown on the mod's car (kept) as a warning.
        let c = v.checks("OBTEST");
        assert!(
            c.iter().any(|(l, t)| *l == Level::Warning && t.contains("other-pack adds a car with the same name")),
            "{c:?}"
        );
        assert!(c.iter().any(|(l, t)| *l == Level::Warning && t.contains("no car unit")), "{c:?}");
        assert!(c.iter().any(|(l, t)| *l == Level::Info && t.contains("type 47")), "{c:?}");
        // The pack's car has its unit: only the info line.
        assert_eq!(v.checks("OBPACK").iter().filter(|(l, _)| *l != Level::Info).count(), 0);
        assert_eq!(v.preview_source("OBCOPY").as_deref(), Some("PEUGOT"));
        assert_eq!(v.preview_source("PEUGOT"), None);
        assert_eq!(v.registry().clashes().len(), 1);
        // A copy of a car the game does not have: an error on that car.
        let bad = View::new(&g, (Some("[[added]]\nname = \"OBBAD\"\ncopy_of = \"NOSUCH\"\n"), None), &[]).unwrap();
        assert!(bad.checks("OBBAD").iter().any(|(l, t)| *l == Level::Error && t.contains("no car NOSUCH")));
        assert!(View::new(&g, (Some("[[added]]\nname = 3\n"), None), &[]).is_err());
        // Its own engine and factors: the racers can be chosen; a traffic car or an unknown name is an error.
        assert_eq!(v.engine_cars().len(), 31, "the racers, the types the original's engine switch has a case for");
        assert!(v.engine_cars().iter().all(|c| c != "TAXI"));
        let own = |engine: &str| {
            let t = format!("[[added]]\nname = \"OBOWN\"\ncopy_of = \"PEUGOT\"\nengine = \"{engine}\"\nzero_60_factor = 0.9\n");
            View::new(&g, (Some(&t), None), &[]).unwrap().checks("OBOWN")
        };
        let c = own("RX7");
        assert!(c.iter().any(|(_, t)| t == "engine sound of RX7") && c.iter().any(|(_, t)| t.contains("0.9")), "{c:?}");
        for bad in ["TAXI", "NOPE"] {
            let c = own(bad);
            assert!(c.iter().any(|(l, t)| *l == Level::Error && t.contains(bad) && t.contains("sounds as PEUGOT")), "{c:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
