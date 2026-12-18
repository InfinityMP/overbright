//! Add-on cars in Studio (docs/modding/studio.md, "Cars"): a new car made from a copy of one the game has, named,
//! checked and previewed. What a mod keeps is a list of added cars (`cars/added.toml`, one `[[added]]` entry with
//! the car's `name` and the car it is a copy of, `copy_of`), a document of the mod's history, so making or removing
//! a car is one undo step and the Changes view lists it.
//!
//! What the game does with such an entry is the add-on loader's work (#594): it gives the car a type index after
//! the game's own, its record, its files and its parts. Studio meets it through [`CarRegistry`], the small trait the
//! loader's registry implements. Until it does, [`StubRegistry`] answers from the file alone, with the rules this
//! module can know without the loader; the checks that need the loader say so ([`Check`] of level info).
//!
//! The registry trait needs, and the loader's registry must give:
//! * `base_cars`: the names of the game's own cars, in type-index order (the 46 records);
//! * `added_cars`: every added car in force, this mod's and other packs' (each with the pack that adds it);
//! * `clash`: why a name cannot be used (a base car's, another pack's car with the same name);
//! * `checks`: what is wrong with one added car (a missing source, no free slot in the part groups, a unit that
//!   does not load); the stub only knows the naming rules and the limit it carries;
//! * `preview_source`: the car whose model and values stand for an added car on the Bench until it has its own.
//!
//! Nothing here touches the native tables: with no `cars/added.toml` in a mod, no car is added and the game is
//! byte for byte what it was.

use crate::changes::{From, Row, Value};
use crate::session::Level;

use ob_assets::car::registry::Tables;

/// Where the mod keeps its added cars.
pub const FILE: &str = "cars/added.toml";
/// The row kind of an added car in the Changes view.
pub const KIND: &str = "car-added";
/// The longest car name: the car record's name field is 0x20 bytes, the last one the terminator.
pub const NAME_MAX: usize = 31;
/// The most cars the stub lets a mod add. A stand-in: the loader's registry owns the real limit (the part groups
/// are a `u8`, 181 of them free; each added car takes at least one).
pub const STUB_MAX_ADDED: usize = 16;

/// A car added by a pack.
#[derive(Clone, Debug, PartialEq)]
pub struct AddedCar {
    pub name: String,
    /// The car it was copied from (a base car's name, or another added car's).
    pub copy_of: String,
    /// The pack that adds it (None: the mod being edited).
    pub pack: Option<String>,
    /// The career event whose win offers it in the car lot (its name, e.g. `S2_CIRCUIT_3`); None: from the start.
    pub unlock: Option<String>,
    /// Its own engine sound and 0–60 factors (a value left out: the copied car's).
    pub tables: Tables,
}

/// One finding about an added car.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub level: Level,
    /// The car it is about.
    pub car: String,
    pub text: String,
}

/// Why a name is taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clash {
    /// A car the game has.
    Base,
    /// A car another pack adds (its name).
    Pack(String),
    /// A car this mod adds.
    Mine,
}

/// What Studio needs from the car registry (the loader's one registry, built in #594).
pub trait CarRegistry {
    /// The game's own cars, in type-index order.
    fn base_cars(&self) -> Vec<String>;
    /// The game's cars an added car can take its engine sound from, in type-index order.
    fn engine_cars(&self) -> Vec<String>;
    /// Every added car in force.
    fn added_cars(&self) -> Vec<AddedCar>;
    /// Why `name` cannot be used for a new car, if it cannot.
    fn clash(&self, name: &str) -> Option<Clash>;
    /// What is wrong with the added car `name`.
    fn checks(&self, name: &str) -> Vec<Check>;
    /// The car whose model and values stand for `name` on the Bench; None when `name` is not an added car.
    fn preview_source(&self, name: &str) -> Option<String>;
}

/// The mod's list of added cars.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Added {
    pub cars: Vec<AddedCar>,
}

/// The list a document holds; the reason when it does not read. No document is an empty list.
pub fn read(text: Option<&str>) -> Result<Added, String> {
    let Some(text) = text else { return Ok(Added::default()) };
    let t: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
    let mut cars = vec![];
    if let Some(list) = t.get("added") {
        for (i, e) in list.as_array().ok_or("`added` is not a list")?.iter().enumerate() {
            let s = |k: &str| e.get(k).and_then(toml::Value::as_str).map(str::to_string);
            let name = s("name").ok_or(format!("added car {}: no `name`", i + 1))?;
            let copy_of = s("copy_of").ok_or(format!("added car {name}: no `copy_of`"))?;
            let unlock = match e.get("unlock") {
                None => None,
                Some(v) => match v.as_str().map(str::trim) {
                    Some(u) if !u.is_empty() => Some(u.to_string()),
                    _ => return Err(format!("added car {name}: `unlock` is not a career event's name")),
                },
            };
            let tables = Tables::read(e).map_err(|why| format!("added car {name}: {why}"))?;
            cars.push(AddedCar { name, copy_of, pack: None, unlock, tables });
        }
    }
    Ok(Added { cars })
}

impl Added {
    /// The document: sorted as they were made (order is the order of adding), nothing when empty.
    pub fn write(&self) -> Option<String> {
        if self.cars.is_empty() {
            return None;
        }
        let mut out = String::from("# Cars this mod adds (Studio, Cars). Each is a copy of another car.\n");
        for c in &self.cars {
            out.push_str(&format!("\n[[added]]\nname = {:?}\ncopy_of = {:?}\n", c.name, c.copy_of));
            if let Some(u) = &c.unlock {
                out.push_str(&format!("unlock = {u:?}\n"));
            }
            out.push_str(&c.tables.write());
        }
        Some(out)
    }

    pub fn get(&self, name: &str) -> Option<&AddedCar> {
        self.cars.iter().find(|c| c.name == name)
    }
}

/// The name as the game keeps car names: upper case, letters, digits and `_`, starting with a letter.
pub fn name_problem(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("a car needs a name".into());
    }
    if name.len() > NAME_MAX {
        return Some(format!("the name is longer than {NAME_MAX} letters"));
    }
    if !name.starts_with(|c: char| c.is_ascii_uppercase()) {
        return Some("the name starts with a capital letter".into());
    }
    if let Some(c) = name.chars().find(|c| !(c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')) {
        return Some(format!("`{c}` is not allowed: use capital letters, digits and _"));
    }
    None
}

/// A typed name as the game would have it: surrounding space gone, upper case, spaces and `-` as `_`.
pub fn tidy(name: &str) -> String {
    name.trim().chars().map(|c| if c == ' ' || c == '-' { '_' } else { c.to_ascii_uppercase() }).collect()
}

/// `name` made as a copy of `copy_of`: the new list, or every reason it cannot be.
pub fn add_copy(reg: &dyn CarRegistry, now: &Added, name: &str, copy_of: &str) -> Result<Added, Vec<String>> {
    let mut why = vec![];
    if let Some(p) = name_problem(name) {
        why.push(p);
    } else if let Some(c) = reg.clash(name) {
        why.push(match c {
            Clash::Base => format!("{name} is a car the game has"),
            Clash::Pack(p) => format!("{name} is already added by {p}"),
            Clash::Mine => format!("{name} is already one of this mod's cars"),
        });
    }
    let known = reg.base_cars().iter().any(|b| b == copy_of) || reg.added_cars().iter().any(|a| a.name == copy_of);
    if !known {
        why.push(format!("there is no car {copy_of} to copy"));
    }
    if why.is_empty() {
        let mut out = now.clone();
        out.cars.push(AddedCar { name: name.into(), copy_of: copy_of.into(), pack: None, unlock: None, tables: Tables::default() });
        Ok(out)
    } else {
        Err(why)
    }
}

/// The car lot's unlock of the added car `name` set to the career event `event` (None: offered from the start): the
/// new list. `events` are the career's event names; when it is not empty, an event it lacks is refused. An empty
/// `events` (the game's data is not at hand) accepts any name, which the checks then cannot judge.
pub fn set_unlock(now: &Added, name: &str, event: Option<&str>, events: &[String]) -> Result<Added, String> {
    let mut out = now.clone();
    let Some(car) = out.cars.iter_mut().find(|c| c.name == name) else { return Err(format!("the mod adds no car {name}")) };
    car.unlock = match event.map(str::trim).filter(|e| !e.is_empty()) {
        None => None,
        Some(e) => Some(unlock_event(e, events)?),
    };
    Ok(out)
}

/// The engine sound and the 0–60 factors of the added car `name` (a value left out: the copied car's): the new list.
/// `engines` are the cars an engine can be taken from ([`CarRegistry::engine_cars`]); a name that is not one of them is
/// refused, and so is a factor out of range.
pub fn set_tables(now: &Added, name: &str, tables: &Tables, engines: &[String]) -> Result<Added, String> {
    let mut out = now.clone();
    let Some(car) = out.cars.iter_mut().find(|c| c.name == name) else { return Err(format!("the mod adds no car {name}")) };
    let factor = |what: &str, v: Option<f32>| {
        v.map(|v| ob_assets::car::registry::check_factor(v).map_err(|e| format!("the {what} factor {e}"))).transpose()
    };
    car.tables = Tables {
        engine: tables.engine.as_deref().map(|e| engine_car(e, engines)).transpose()?,
        zero_60_factor: factor("0-60", tables.zero_60_factor)?,
        zero_100_factor: factor("0-100", tables.zero_100_factor)?,
    };
    Ok(out)
}

/// `name` as the game spells the car, when an engine sound can be taken from it (any case).
pub fn engine_car(name: &str, engines: &[String]) -> Result<String, String> {
    engines
        .iter()
        .find(|e| e.eq_ignore_ascii_case(name.trim()))
        .cloned()
        .ok_or_else(|| format!("the game has no car {} with an engine sound; one of: {}", name.trim(), engines.join(", ")))
}

/// A typed 0–60 or 0–100 factor; nothing typed is the copied car's.
pub fn factor_of(text: &str) -> Result<Option<f32>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let v = t.replace(',', ".").parse().unwrap_or(f32::NAN);
    ob_assets::car::registry::check_factor(v).map(Some).map_err(|e| format!("`{t}`: a factor {e}"))
}

/// The car the added car `name`'s copy chain starts from: a car the mod does not add. None when `name` is not the mod's,
/// or its chain never ends.
pub fn base_of(added: &Added, name: &str) -> Option<String> {
    let mut at = added.get(name)?;
    // Bounded: a loop has no base.
    for _ in 0..=added.cars.len() {
        match added.get(&at.copy_of) {
            Some(next) => at = next,
            None => return Some(at.copy_of.clone()),
        }
    }
    None
}

/// The own values in force for the added car `name`: its own, then those of the mod's cars it is a copy of.
pub fn tables_of(added: &Added, name: &str) -> Tables {
    let mut out = Tables::default();
    let mut at = added.get(name);
    for _ in 0..=added.cars.len() {
        let Some(c) = at else { break };
        out.engine = out.engine.or_else(|| c.tables.engine.clone());
        out.zero_60_factor = out.zero_60_factor.or(c.tables.zero_60_factor);
        out.zero_100_factor = out.zero_100_factor.or(c.tables.zero_100_factor);
        at = added.get(&c.copy_of);
    }
    out
}

/// `event` as the career spells it: matched without regard to case against `events` (empty: taken as typed).
pub fn unlock_event(event: &str, events: &[String]) -> Result<String, String> {
    if events.is_empty() {
        return Ok(event.to_string());
    }
    match events.iter().find(|e| e.eq_ignore_ascii_case(event)) {
        Some(e) => Ok(e.clone()),
        None => Err(format!("the career has no event {event}; use a name from `career show`")),
    }
}

/// The career's event names (the ones a car can be unlocked by) of the game folder `game`.
pub fn career_events(game: &std::path::Path) -> Result<Vec<String>, String> {
    let d = ob_menus::frontend::career::CareerData::load(game).map_err(|e| format!("the career data: {e:#}"))?;
    Ok(d.events.iter().map(|e| e.name.clone()).filter(|n| !n.is_empty()).collect())
}

/// `name` taken out (with the cars copied from it, which would have no source): the new list, and what went.
pub fn remove(now: &Added, name: &str) -> Option<(Added, Vec<String>)> {
    now.get(name)?;
    let mut gone = vec![name.to_string()];
    loop {
        let more: Vec<String> =
            now.cars.iter().filter(|c| !gone.contains(&c.name) && gone.contains(&c.copy_of)).map(|c| c.name.clone()).collect();
        if more.is_empty() {
            break;
        }
        gone.extend(more);
    }
    let out = Added { cars: now.cars.iter().filter(|c| !gone.contains(&c.name)).cloned().collect() };
    Some((out, gone))
}

/// The Changes view's rows for the added cars: one per car, an addition with its source as the one value.
pub fn rows(added: &Added) -> Vec<Row> {
    added
        .cars
        .iter()
        .map(|c| {
            let value = |field: &str, v: &str| Value {
                field: field.into(),
                from: From::Yours,
                game: Some(toml::Value::String(v.to_string())),
                yours: Some(toml::Value::String(v.to_string())),
                original: None,
            };
            let mut values = vec![value("copy_of", &c.copy_of)];
            values.extend(c.unlock.as_deref().map(|u| value("unlock", u)));
            values.extend(c.tables.engine.as_deref().map(|e| value("engine", e)));
            values.extend(c.tables.zero_60_factor.map(|v| value("zero_60_factor", &v.to_string())));
            values.extend(c.tables.zero_100_factor.map(|v| value("zero_100_factor", &v.to_string())));
            Row { kind: KIND, key: format!("car:{}", c.name), added: true, values }
        })
        .collect()
}

/// The rows a step changed: the cars `after` has and `before` lacks, and (with no value of this mod) the ones it
/// lost.
pub fn compare(before: &Added, after: &Added) -> Vec<Row> {
    let mut out: Vec<Row> = rows(&Added { cars: after.cars.iter().filter(|c| before.get(&c.name).is_none()).cloned().collect() });
    for c in before.cars.iter().filter(|c| after.get(&c.name).is_none()) {
        let mut r = rows(&Added { cars: vec![c.clone()] }).remove(0);
        r.added = false;
        for v in &mut r.values {
            v.yours = None;
            v.game = None;
            v.from = From::Original;
        }
        out.push(r);
    }
    out
}

/// The car registry of the game's data (`ob_assets::car::registry_view`), as the mod being edited sees it: the game's
/// cars, this mod's list as its history holds it and the cars other packs add.
pub struct PackRegistry(pub ob_assets::car::registry_view::View);

impl PackRegistry {
    /// Built over the game folder's GLOBALB, the mod's list (`mine`: its text, and its folder for the car units) and
    /// the packs switched on, the edited mod itself left out of them.
    pub fn open(game: &std::path::Path, mine: Option<&str>, mod_dir: Option<&std::path::Path>) -> Result<PackRegistry, String> {
        let globalb = ob_assets::car::shared_file(&ob_core::game_fs::path(game, "GLOBAL/GLOBALB.BUN"))
            .map_err(|e| format!("GLOBALB.BUN: {e}"))?;
        let others: Vec<(String, std::path::PathBuf)> =
            ob_assets::mod_packs::roots().into_iter().filter(|(_, d)| Some(d.as_path()) != mod_dir).collect();
        let events = career_events(game).unwrap_or_default();
        ob_assets::car::registry_view::View::new(&globalb, (mine, mod_dir), &others)
            .map(|v| PackRegistry(v.with_events(events)))
    }
}

impl CarRegistry for PackRegistry {
    fn base_cars(&self) -> Vec<String> {
        self.0.base_cars()
    }

    fn engine_cars(&self) -> Vec<String> {
        self.0.engine_cars()
    }

    fn added_cars(&self) -> Vec<AddedCar> {
        self.0.added_cars().into_iter().map(|c| AddedCar { name: c.name, copy_of: c.copy_of, pack: c.pack, unlock: c.unlock, tables: c.tables }).collect()
    }

    fn clash(&self, name: &str) -> Option<Clash> {
        use ob_assets::car::registry_view::Taken;
        self.0.clash(name).map(|t| match t {
            Taken::Base => Clash::Base,
            Taken::Pack(p) => Clash::Pack(p),
            Taken::Mine => Clash::Mine,
        })
    }

    fn checks(&self, name: &str) -> Vec<Check> {
        use ob_assets::car::registry_view::Level as L;
        self.0
            .checks(name)
            .into_iter()
            .map(|(l, text)| Check {
                level: match l {
                    L::Info => Level::Info,
                    L::Warning => Level::Warning,
                    L::Error => Level::Error,
                },
                car: name.into(),
                text,
            })
            .collect()
    }

    fn preview_source(&self, name: &str) -> Option<String> {
        self.0.preview_source(name)
    }
}

/// The registry as the file alone can answer: the game's car names, this mod's list and (for the clash test) the
/// cars other packs add. Replaced by the loader's registry in #594.
pub struct StubRegistry {
    pub base: Vec<String>,
    pub mine: Added,
    pub others: Vec<AddedCar>,
}

impl StubRegistry {
    pub fn new(base: Vec<String>, mine: Added) -> StubRegistry {
        StubRegistry { base, mine, others: vec![] }
    }
}

impl CarRegistry for StubRegistry {
    fn base_cars(&self) -> Vec<String> {
        self.base.clone()
    }

    /// Every car: the file alone does not say which of them are traffic.
    fn engine_cars(&self) -> Vec<String> {
        self.base.clone()
    }

    fn added_cars(&self) -> Vec<AddedCar> {
        self.mine.cars.iter().cloned().chain(self.others.iter().cloned()).collect()
    }

    fn clash(&self, name: &str) -> Option<Clash> {
        if self.base.iter().any(|b| b == name) {
            Some(Clash::Base)
        } else if let Some(o) = self.others.iter().find(|o| o.name == name) {
            Some(Clash::Pack(o.pack.clone().unwrap_or_else(|| "another pack".into())))
        } else if self.mine.get(name).is_some() {
            Some(Clash::Mine)
        } else {
            None
        }
    }

    fn checks(&self, name: &str) -> Vec<Check> {
        let Some(car) = self.mine.get(name) else { return vec![] };
        let mut out = vec![];
        let mut add = |level, text: String| out.push(Check { level, car: name.into(), text });
        if let Some(p) = name_problem(name) {
            add(Level::Error, p);
        }
        let others = self.mine.cars.iter().filter(|c| c.name == name).count();
        if others > 1 {
            add(Level::Error, format!("{name} is added {others} times"));
        }
        if self.base.iter().any(|b| b == name) {
            add(Level::Error, format!("{name} is a car the game has"));
        }
        if let Some(o) = self.others.iter().find(|o| o.name == name) {
            add(Level::Error, format!("{} adds a car with the same name", o.pack.as_deref().unwrap_or("another pack")));
        }
        let source_ok = self.base.iter().any(|b| *b == car.copy_of) || self.mine.get(&car.copy_of).is_some();
        if !source_ok {
            add(Level::Error, format!("the car it was copied from, {}, is not in this game", car.copy_of));
        }
        if let Some(e) = car.tables.engine.as_deref().filter(|e| !self.base.iter().any(|b| b.eq_ignore_ascii_case(e))) {
            add(Level::Error, format!("the game has no car {e} to take the engine sound from"));
        }
        if self.mine.cars.len() > STUB_MAX_ADDED {
            add(Level::Warning, format!("{} cars added; Studio's stand-in registry allows {STUB_MAX_ADDED}", self.mine.cars.len()));
        }
        if source_ok {
            add(
                Level::Info,
                format!("Uses {}'s model, textures and values until the add-on loader gives it its own", car.copy_of),
            );
        }
        out
    }

    fn preview_source(&self, name: &str) -> Option<String> {
        base_of(&self.mine, name).filter(|b| self.base.contains(b))
    }
}

/// The cars the other packs next to the mod in `mod_dir` add: the mods its folder's `enabled.txt` lists (the ones the
/// game reads), each one's `cars/added.toml`, with the pack's folder name as its pack. A file that does not read adds
/// nothing here (that pack's own checks say so).
pub fn others_of(mod_dir: &std::path::Path) -> Vec<AddedCar> {
    let (Some(parent), Some(me)) = (mod_dir.parent(), mod_dir.file_name().and_then(|n| n.to_str())) else { return vec![] };
    let Ok(list) = std::fs::read_to_string(parent.join("enabled.txt")) else { return vec![] };
    let mut out = vec![];
    for folder in list.lines().map(str::trim).filter(|l| !l.is_empty() && *l != me) {
        let text = std::fs::read_to_string(parent.join(folder).join(FILE)).ok();
        if let Ok(a) = read(text.as_deref()) {
            out.extend(a.cars.into_iter().map(|c| AddedCar { pack: Some(folder.to_string()), ..c }));
        }
    }
    out
}

/// Every check of every car of `reg`'s list, worst first.
pub fn all_checks(reg: &dyn CarRegistry) -> Vec<Check> {
    // A name two packs add is one car's checks, said once.
    let mut names: Vec<String> = vec![];
    for c in reg.added_cars() {
        if !names.contains(&c.name) {
            names.push(c.name);
        }
    }
    let mut v: Vec<Check> = names.iter().flat_map(|n| reg.checks(n)).collect();
    v.sort_by(|a, b| b.level.cmp(&a.level));
    v
}

pub mod parts;

#[cfg(test)]
mod tests;
