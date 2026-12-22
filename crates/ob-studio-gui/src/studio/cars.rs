//! The Cars workspace (Ctrl+9, `ob://<mod>/@cars`; docs/modding/studio.md, "Cars"): a new car made from a copy of
//! one the game has, named, checked and previewed. It is the rows-and-chips page of [`super::lists`] with this
//! module's content, so keys, pad, scrolling and look are the same as Saves and Extensions.
//!
//! * **Make a car**: the Copy of row steps through the cars the game has (and the ones this mod added), the Name row
//!   takes a typed name, Make the copy writes it into the mod as one step of its history (`cars/added.toml`,
//!   [`ob_studio::cars`]).
//! * **This mod's cars**: each added car with Preview on the Bench (the Bench shows the car it is a copy of until the
//!   add-on loader gives it its own), Values in Data (the Cars table of the Data page) and Remove.
//! * **Checks**: what is wrong with each added car, worst first, from the car registry. The registry here is the
//!   registry of the game's data ([`ob_studio::cars::PackRegistry`], the one the add-on loader reads); without the game's
//!   data the stand-in [`ob_studio::cars::StubRegistry`] answers from the mod's file alone.
//!
//! The page never writes itself: what it asks for is an [`Ask`] the window carries out, so the history step is made
//! where every other Studio edit is made.

use ob_look::lamp::Mark;
use ob_studio::cars::{self, Added, AddedCar, CarRegistry, PackRegistry, StubRegistry};
use ob_studio::session::Level;

use super::lists::{Item, Line};
use super::words;

/// A row the keys can stand on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    /// The car to copy (chips: Previous, Next).
    Source,
    /// The new car's name (a text field).
    Name,
    /// The career event whose win offers the new car in the car lot (a text field; empty: from the start).
    Unlock,
    /// The original car whose engine sound the new car has (chips: Previous, Next; the first stop is the copied car's).
    Engine,
    /// The new car's 0–60 and 0–100 mph factors (text fields; empty: the copied car's).
    Zero60,
    Zero100,
    /// Make the copy.
    Make,
    /// One of this mod's added cars (chips: Preview on the Bench, Values in Data, Save as a build, Use the unlock, Use
    /// the engine and times, Remove).
    Car(usize),
    /// One of the mod's car builds (chip: Remove).
    Build(usize),
    /// The car a new part is for (chips: Previous, Next; the last stop is every car, `*`).
    PartCar,
    /// The slot the part fills (a text field: 9 the hood, 12 the spoiler).
    PartSlot,
    /// The part's name in the shop (a text field).
    PartName,
    /// The part it starts from (a text field: its hash or its name).
    PartCopy,
    /// The part's level (chips: Previous, Next; the first stop is the source's own).
    PartLevel,
    /// Add the part.
    PartAdd,
    /// One of this mod's added parts (chip: Remove).
    Part(usize),
}

/// What the page asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Write the mod's list of added cars (None: no cars left) as one step named `label`.
    Commit { label: String, text: Option<String> },
    /// Show this game car on the Bench.
    Bench(String),
    /// Open the Data page on the Cars table.
    Data,
    /// Write the mod's add-on parts file (None: no part left) as one step named `label`.
    CommitParts { label: String, text: Option<String> },
    /// Keep the stock build of this added car in the mod (`builds/`).
    StockBuild(String),
    /// Take the car build with this id out of the mod.
    RemoveBuild(String),
}

/// What a row did when it was taken.
pub enum Act {
    /// A text field opens with this text.
    Text(String),
    /// A line for the page's note (or none).
    Note(Option<(Mark, String)>),
}

pub struct State {
    /// The game's car names, in type-index order (empty: the game folder is not set).
    bases: Vec<String>,
    /// The mod's list of added cars, as its history holds it now.
    added: Added,
    /// The reason the mod's file does not read.
    broken: Option<String>,
    has_mod: bool,
    /// The mod's add-on parts (`cars/parts.toml`), and the reason the file does not read.
    parts: Vec<ob_assets::car::addon_parts::NewPart>,
    /// The mod's add-on vinyls (`vinyls/vinyls.toml`) and the reason the file does not read.
    vinyls: Vec<ob_assets::car::addon_vinyls::NewVinyl>,
    vinyls_broken: Option<String>,
    parts_broken: Option<String>,
    /// The parts file's text as it is now.
    parts_text: Option<String>,
    /// The part form: the car (index into [`State::part_targets`]), slot, name, source part and level.
    part_car: usize,
    part_slot: Option<u8>,
    part_name: String,
    part_copy: String,
    part_level: Option<u8>,
    /// The cars the other packs of the game add (for the clash checks).
    others: Vec<AddedCar>,
    /// The car to copy (index into [`State::sources`]) and the typed name.
    source: usize,
    name: String,
    /// The typed unlock event of the form (empty: from the start) and the career's event names (empty: not known).
    unlock: String,
    events: Vec<String>,
    /// The form's engine sound and 0–60 factors (none: the copied car's).
    tables: ob_assets::car::registry::Tables,
    /// The registry over the game's data, for the list this state holds (None: the stand-in answers).
    pack: Option<std::sync::Arc<PackRegistry>>,
    /// What the window should do (taken each frame).
    pub ask: Option<Ask>,
    /// The mod's car builds and the cars the installed packs add (for what a build needs).
    builds: Vec<ob_studio::builds::Listed>,
}

impl State {
    pub fn new() -> State {
        State { bases: vec![], added: Added::default(), broken: None, has_mod: false, parts: vec![], parts_broken: None, vinyls: vec![], vinyls_broken: None, parts_text: None, part_car: 0, part_slot: None, part_name: String::new(), part_copy: String::new(), part_level: None, others: vec![], source: 0, name: String::new(), unlock: String::new(), events: vec![], tables: ob_assets::car::registry::Tables::default(), pack: None, ask: None, builds: vec![] }
    }

    /// What the window knows: the game's car names, the mod's file as its history holds it, and whether a mod is open.
    pub fn feed(&mut self, bases: Vec<String>, text: Option<&str>, has_mod: bool) {
        self.bases = bases;
        self.has_mod = has_mod;
        match cars::read(text) {
            Ok(a) => (self.added, self.broken) = (a, None),
            Err(e) => (self.added, self.broken) = (Added::default(), Some(e)),
        }
        self.source = self.source.min(self.sources().len().saturating_sub(1));
    }

    /// The career's event names, for judging an unlock (empty: the game's data is not at hand).
    pub fn set_events(&mut self, events: Vec<String>) {
        self.events = events;
    }

    /// The mod's `cars/parts.toml` as it is now (None: the mod has none).
    pub fn feed_parts(&mut self, text: Option<&str>) {
        self.parts_text = text.map(str::to_string);
        match text.map(|t| ob_assets::car::addon_parts::read_declarations(t, "this mod")) {
            None => (self.parts, self.parts_broken) = (vec![], None),
            Some(Ok(p)) => (self.parts, self.parts_broken) = (p, None),
            Some(Err(e)) => (self.parts, self.parts_broken) = (vec![], Some(e)),
        }
    }

    /// The mod's `vinyls/vinyls.toml` as it is now (None: the mod has none); `root` is the mod's folder, where the
    /// pictures are.
    pub fn feed_vinyls(&mut self, text: Option<&str>, root: &std::path::Path) {
        match text.map(|t| ob_assets::car::addon_vinyls::read_declarations(t, "this mod", root)) {
            None => (self.vinyls, self.vinyls_broken) = (vec![], None),
            Some(Ok(v)) => (self.vinyls, self.vinyls_broken) = (v, None),
            Some(Err(e)) => (self.vinyls, self.vinyls_broken) = (vec![], Some(e)),
        }
    }

    /// The mod's add-on vinyls as declared.
    pub fn vinyls(&self) -> &[ob_assets::car::addon_vinyls::NewVinyl] {
        &self.vinyls
    }

    /// The mod's add-on parts as declared.
    pub fn parts(&self) -> &[ob_assets::car::addon_parts::NewPart] {
        &self.parts
    }

    /// The registry over the game's data this list was checked with; None when it is not read.
    pub fn set_registry(&mut self, r: Option<std::sync::Arc<PackRegistry>>) {
        self.pack = r;
    }

    /// The cars the game's other packs add, so a name two packs add shows in the checks when the game's registry is
    /// not read (the game's registry has them already).
    pub fn set_others(&mut self, others: Vec<AddedCar>) {
        self.others = others;
    }

    /// The registry the page answers from: the game's, or the stand-in with the other packs' cars.
    fn registry(&self) -> Box<dyn CarRegistry> {
        match &self.pack {
            Some(p) => Box::new(RcReg(p.clone(), self.others.clone())),
            None => {
                let mut r = StubRegistry::new(self.bases.clone(), self.added.clone());
                r.others = self.others.clone();
                Box::new(r)
            }
        }
    }

    /// The mod's car builds.
    pub fn feed_builds(&mut self, builds: Vec<ob_studio::builds::Listed>) {
        self.builds = builds;
    }

    /// The cars that can be copied: the game's, then this mod's.
    pub fn sources(&self) -> Vec<String> {
        self.bases.iter().cloned().chain(self.added.cars.iter().map(|c| c.name.clone())).collect()
    }

    /// The cars a part can be for: the game's, the mod's, then every car (`*`).
    pub fn part_targets(&self) -> Vec<String> {
        self.sources().into_iter().chain(["*".to_string()]).collect()
    }

    /// The car the part form is on (index into [`State::part_targets`]).
    pub fn part_car_index(&self) -> usize {
        self.part_car
    }

    pub fn source_name(&self) -> Option<String> {
        self.sources().get(self.source).cloned()
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn added(&self) -> &Added {
        &self.added
    }

    pub fn lines(&self) -> Vec<Id> {
        let mut v = vec![];
        if self.has_mod && !self.bases.is_empty() {
            v.extend([Id::Source, Id::Name, Id::Unlock, Id::Engine, Id::Zero60, Id::Zero100, Id::Make]);
        }
        v.extend((0..self.added.cars.len()).map(Id::Car));
        if self.has_mod {
            v.extend((0..self.builds.len()).map(Id::Build));
            v.extend([Id::PartCar, Id::PartSlot, Id::PartName, Id::PartCopy, Id::PartLevel, Id::PartAdd]);
            v.extend((0..self.parts.len()).map(Id::Part));
        }
        v
    }

    pub fn chips(&self, id: Id) -> Vec<&'static str> {
        let t = words::t;
        match id {
            Id::Source => vec![t(words::SAVES_PREVIOUS), t(words::SAVES_NEXT)],
            Id::Name | Id::Unlock | Id::Zero60 | Id::Zero100 | Id::Make | Id::PartSlot | Id::PartName | Id::PartCopy | Id::PartAdd => vec![],
            Id::Engine | Id::PartCar | Id::PartLevel => vec![t(words::SAVES_PREVIOUS), t(words::SAVES_NEXT)],
            Id::Part(_) => vec![t(words::REMOVE)],
            Id::Car(_) => vec![t(words::CARS_ON_BENCH), t(words::CARS_IN_DATA), t(words::BUILD_SAVE), t(words::CARS_SET_UNLOCK), t(words::CARS_SET_TABLES), t(words::REMOVE)],
            Id::Build(_) => vec![t(words::REMOVE)],
        }
    }

    pub fn chip_main(&self, _: Id, k: usize) -> bool {
        k == 0
    }

    /// Enter / A on a row with the chip `chip` chosen.
    pub fn activate(&mut self, id: Id, chip: usize) -> Act {
        match id {
            Id::Source => {
                let n = self.sources().len().max(1);
                self.source = if chip == 0 { (self.source + n - 1) % n } else { (self.source + 1) % n };
                Act::Note(None)
            }
            Id::Name => Act::Text(self.name.clone()),
            Id::Unlock => Act::Text(self.unlock.clone()),
            Id::Engine => {
                // None (the copied car's), then every car an engine sound can be taken from.
                let cars = self.registry().engine_cars();
                let n = cars.len() + 1;
                let at = self.tables.engine.as_ref().and_then(|e| cars.iter().position(|c| c == e)).map_or(0, |i| i + 1);
                let at = if chip == 0 { (at + n - 1) % n } else { (at + 1) % n };
                self.tables.engine = at.checked_sub(1).and_then(|i| cars.get(i).cloned());
                Act::Note(None)
            }
            Id::Zero60 => Act::Text(self.tables.zero_60_factor.map(|v| v.to_string()).unwrap_or_default()),
            Id::Zero100 => Act::Text(self.tables.zero_100_factor.map(|v| v.to_string()).unwrap_or_default()),
            Id::Make => self.make(),
            Id::PartCar => {
                let n = self.part_targets().len().max(1);
                self.part_car = if chip == 0 { (self.part_car + n - 1) % n } else { (self.part_car + 1) % n };
                Act::Note(None)
            }
            Id::PartLevel => {
                // None (the source's), 1, 2, 3.
                let at = self.part_level.map_or(0, usize::from);
                let at = if chip == 0 { (at + 3) % 4 } else { (at + 1) % 4 };
                self.part_level = (at > 0).then_some(at as u8);
                Act::Note(None)
            }
            Id::PartSlot => Act::Text(self.part_slot.map(|s| s.to_string()).unwrap_or_default()),
            Id::PartName => Act::Text(self.part_name.clone()),
            Id::PartCopy => Act::Text(self.part_copy.clone()),
            Id::PartAdd => self.add_part(),
            Id::Part(i) => match self.parts.get(i).map(|p| p.name.clone()) {
                Some(name) => self.remove_part(&name),
                None => Act::Note(None),
            },
            Id::Build(i) => {
                if let Some((id, _)) = self.builds.get(i) {
                    self.ask = Some(Ask::RemoveBuild(id.clone()));
                }
                Act::Note(None)
            }
            Id::Car(i) => {
                let Some(c) = self.added.cars.get(i).cloned() else { return Act::Note(None) };
                match chip {
                    0 => match self.registry().preview_source(&c.name) {
                        Some(_) => self.ask = Some(Ask::Bench(c.name.clone())),
                        None => return Act::Note(Some((Mark::Error, words::cars_no_preview(&c.name)))),
                    },
                    1 => self.ask = Some(Ask::Data),
                    2 => self.ask = Some(Ask::StockBuild(c.name.clone())),
                    3 => return self.set_unlock(&c.name),
                    4 => return self.set_tables(&c.name),
                    _ => return self.remove(&c.name),
                }
                Act::Note(None)
            }
        }
    }

    /// A typed text taken (Enter in the field).
    pub fn commit_text(&mut self, id: Id, text: &str) -> Option<(Mark, String)> {
        match id {
            Id::PartName => self.part_name = text.trim().to_string(),
            Id::PartCopy => self.part_copy = text.trim().to_string(),
            Id::PartSlot => {
                let t = text.trim();
                let n = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                    Some(h) => u8::from_str_radix(h, 16).ok(),
                    None => t.parse().ok(),
                };
                if t.is_empty() {
                    self.part_slot = None;
                } else if let Some(n) = n {
                    self.part_slot = Some(n);
                } else {
                    return Some((Mark::Warn, words::cars_part_bad_slot(t)));
                }
            }
            _ => {}
        }
        if matches!(id, Id::Zero60 | Id::Zero100) {
            return match cars::factor_of(text) {
                Ok(v) => {
                    *(if id == Id::Zero60 { &mut self.tables.zero_60_factor } else { &mut self.tables.zero_100_factor }) = v;
                    None
                }
                Err(why) => Some((Mark::Warn, why)),
            };
        }
        if id == Id::Unlock {
            let t = text.trim();
            if t.is_empty() {
                self.unlock.clear();
            } else {
                return match cars::unlock_event(t, &self.events) {
                    Ok(e) => {
                        self.unlock = e;
                        None
                    }
                    Err(why) => Some((Mark::Warn, why)),
                };
            }
        }
        if id == Id::Name {
            self.name = cars::tidy(text);
            if let Some(p) = cars::name_problem(&self.name).filter(|_| !self.name.is_empty()) {
                return Some((Mark::Warn, p));
            }
        }
        None
    }

    fn make(&mut self) -> Act {
        let Some(src) = self.source_name() else { return Act::Note(None) };
        if self.name.is_empty() {
            return Act::Note(Some((Mark::Warn, words::t(words::CARS_TYPE_A_NAME).into())));
        }
        let made = cars::add_copy(&*self.registry(), &self.added, &self.name, &src).and_then(|now| {
            let event = (!self.unlock.is_empty()).then_some(self.unlock.as_str());
            cars::set_unlock(&now, &self.name, event, &self.events)
                .and_then(|now| cars::set_tables(&now, &self.name, &self.tables, &self.registry().engine_cars()))
                .map_err(|e| vec![e])
        });
        match made {
            Ok(now) => {
                let made = words::cars_made(&self.name, &src);
                self.ask = Some(Ask::Commit { label: words::cars_step_add(&self.name), text: now.write() });
                self.added = now;
                self.name.clear();
                Act::Note(Some((Mark::Ok, made)))
            }
            Err(why) => Act::Note(Some((Mark::Error, why.join(" · ")))),
        }
    }

    /// The part form's declaration, checked as the loader checks it, written as one step.
    fn add_part(&mut self) -> Act {
        let Some(car) = self.part_targets().get(self.part_car).cloned() else { return Act::Note(None) };
        let Some(slot) = self.part_slot else {
            return Act::Note(Some((Mark::Warn, words::t(words::CARS_PART_NEEDS_SLOT).into())));
        };
        let spec = cars::parts::Spec { car, slot, name: self.part_name.clone(), copy_of: self.part_copy.clone(), level: self.part_level };
        match cars::parts::add(self.parts_text.as_deref(), &spec, &self.sources()) {
            Ok(text) => {
                self.ask = Some(Ask::CommitParts { label: words::cars_step_add_part(&spec.name), text: Some(text.clone()) });
                self.feed_parts(Some(&text));
                self.part_name.clear();
                Act::Note(Some((Mark::Ok, words::cars_part_added(&spec.name, &spec.car))))
            }
            Err(why) => Act::Note(Some((Mark::Error, why.join(" · ")))),
        }
    }

    /// The form's unlock (empty: from the start) given to the added car `name`, as one step.
    fn set_unlock(&mut self, name: &str) -> Act {
        let event = (!self.unlock.is_empty()).then(|| self.unlock.clone());
        match cars::set_unlock(&self.added, name, event.as_deref(), &self.events) {
            Ok(now) => {
                if now == self.added {
                    return Act::Note(Some((Mark::Info, words::cars_unlock_set(name, event.as_deref()))));
                }
                self.ask = Some(Ask::Commit { label: words::cars_step_unlock(name), text: now.write() });
                self.added = now;
                Act::Note(Some((Mark::Ok, words::cars_unlock_set(name, event.as_deref()))))
            }
            Err(why) => Act::Note(Some((Mark::Error, why))),
        }
    }

    /// The form's engine sound and 0–60 factors (none: the copied car's) given to the added car `name`, as one step.
    fn set_tables(&mut self, name: &str) -> Act {
        match cars::set_tables(&self.added, name, &self.tables, &self.registry().engine_cars()) {
            Ok(now) => {
                let said = words::cars_tables_set(name, &self.tables);
                if now == self.added {
                    return Act::Note(Some((Mark::Info, said)));
                }
                self.ask = Some(Ask::Commit { label: words::cars_step_tables(name), text: now.write() });
                self.added = now;
                Act::Note(Some((Mark::Ok, said)))
            }
            Err(why) => Act::Note(Some((Mark::Error, why))),
        }
    }

    fn remove_part(&mut self, name: &str) -> Act {
        let Some((text, _)) = self.parts_text.as_deref().and_then(|t| cars::parts::remove(t, name)) else { return Act::Note(None) };
        self.ask = Some(Ask::CommitParts { label: words::cars_step_remove_part(name), text: text.clone() });
        self.feed_parts(text.as_deref());
        Act::Note(Some((Mark::Ok, words::cars_part_removed(name))))
    }

    fn remove(&mut self, name: &str) -> Act {
        let Some((now, gone)) = cars::remove(&self.added, name) else { return Act::Note(None) };
        self.ask = Some(Ask::Commit { label: words::cars_step_remove(name), text: now.write() });
        self.added = now;
        self.source = self.source.min(self.sources().len().saturating_sub(1));
        Act::Note(Some((Mark::Ok, words::cars_removed(&gone))))
    }

    fn row(id: Id, mark: Mark, name: String, value: String) -> Item {
        Item::Row { line: Some(Line::Car(id)), mark, name, value, tag: None }
    }

    fn text(text: impl Into<String>, dim: bool, mark: Option<Mark>) -> Item {
        Item::Text { text: text.into(), dim, mark }
    }

    /// What the page draws.
    pub fn items(&self) -> Vec<Item> {
        let t = words::t;
        let mut v = vec![Self::text(t(words::CARS_NOTE), true, None)];
        if !self.has_mod {
            v.push(Self::text(t(words::CARS_NO_MOD), false, Some(Mark::Info)));
            return v;
        }
        if self.bases.is_empty() {
            v.push(Self::text(t(words::GAME_FOLDER_NOT_SET), false, Some(Mark::Warn)));
        } else {
            v.push(Self::text(words::cars_in_game(self.bases.len()), true, None));
        }
        if let Some(e) = &self.broken {
            v.push(Self::text(words::cars_unreadable(e), false, Some(Mark::Error)));
        }
        if !self.bases.is_empty() {
            v.push(Item::Head(t(words::CARS_MAKE).into()));
            let src = self.source_name().unwrap_or_default();
            v.push(Self::row(Id::Source, Mark::Info, t(words::CARS_COPY_OF).into(), src));
            v.push(Item::Chips(Line::Car(Id::Source)));
            let shown = if self.name.is_empty() { t(words::CARS_NAME_HINT).to_string() } else { self.name.clone() };
            v.push(Self::row(Id::Name, Mark::Info, t(words::NAME).into(), shown));
            let shown = if self.unlock.is_empty() { t(words::CARS_UNLOCK_HINT).to_string() } else { words::cars_unlock_value(&self.unlock) };
            v.push(Self::row(Id::Unlock, Mark::Info, t(words::CARS_UNLOCK).into(), shown));
            let copied = || t(words::CARS_TABLES_COPIED).to_string();
            let engine = self.tables.engine.clone().unwrap_or_else(copied);
            v.push(Self::row(Id::Engine, Mark::Info, t(words::CARS_ENGINE).into(), engine));
            v.push(Item::Chips(Line::Car(Id::Engine)));
            for (id, name, f) in [(Id::Zero60, words::CARS_ZERO_60, self.tables.zero_60_factor), (Id::Zero100, words::CARS_ZERO_100, self.tables.zero_100_factor)] {
                let shown = f.map_or_else(|| t(words::CARS_FACTOR_HINT).to_string(), |v| format!("×{v}"));
                v.push(Self::row(id, Mark::Info, t(name).into(), shown));
            }
            v.push(Self::row(Id::Make, Mark::Ok, t(words::CARS_MAKE_COPY).into(), String::new()));
        }
        v.push(Item::Head(t(words::CARS_THIS_MODS).into()));
        if self.added.cars.is_empty() {
            v.push(Self::text(t(words::CARS_NONE), true, None));
        }
        let reg = self.registry();
        for (i, c) in self.added.cars.iter().enumerate() {
            let worst = reg.checks(&c.name).iter().map(|k| k.level).max();
            let mark = match worst {
                Some(Level::Error) => Mark::Error,
                Some(Level::Warning) => Mark::Warn,
                _ => Mark::Ok,
            };
            v.push(Self::row(Id::Car(i), mark, c.name.clone(), words::cars_line(c)));
            v.push(Item::Chips(Line::Car(Id::Car(i))));
        }
        if self.has_mod {
            v.push(Item::Head(t(words::BUILDS_HEAD).into()));
            v.push(Self::text(t(words::BUILDS_NOTE), true, None));
            if self.builds.is_empty() {
                v.push(Self::text(t(words::BUILD_NONE), true, None));
            }
            for (i, (id, b)) in self.builds.iter().enumerate() {
                let (mark, value) = match b {
                    Err(e) => (Mark::Error, e.clone()),
                    Ok(b) => {
                        let st = ob_studio::builds::status(b, &*reg);
                        (if st.is_ready() { Mark::Ok } else { Mark::Warn }, format!("{} · {}", b.car, st.text()))
                    }
                };
                let name = b.as_ref().map_or(id.clone(), |b| b.name.clone());
                v.push(Self::row(Id::Build(i), mark, name, value));
                v.push(Item::Chips(Line::Car(Id::Build(i))));
            }
        }
        if !self.added.cars.is_empty() {
            v.push(Item::Head(t(words::CARS_CHECKS).into()));
            let all = cars::all_checks(&*reg);
            if !all.iter().any(|k| k.level >= Level::Warning) {
                v.push(Self::text(t(words::NO_PROBLEMS), false, Some(Mark::Ok)));
            }
            for k in all {
                let mark = match k.level {
                    Level::Error => Mark::Error,
                    Level::Warning => Mark::Warn,
                    Level::Info => Mark::Info,
                };
                v.push(Self::text(format!("{}: {}", k.car, k.text), false, Some(mark)));
            }
        }
        v.extend(self.part_items());
        v.extend(self.vinyl_items());
        v
    }

    /// The mod's add-on vinyls with their checks and the cars each is listed for (docs/modding/add-on-vinyls.md).
    /// Read only: the list is the file `vinyls/vinyls.toml` and the pictures beside it.
    fn vinyl_items(&self) -> Vec<Item> {
        let t = words::t;
        let mut v = vec![Item::Head(t(words::CARS_VINYLS_HEAD).into())];
        if self.has_mod {
            v.push(Self::text(t(words::CARS_VINYLS_NOTE), true, None));
        }
        if let Some(e) = &self.vinyls_broken {
            v.push(Self::text(words::cars_vinyls_unreadable(e), false, Some(Mark::Error)));
        }
        if self.vinyls.is_empty() {
            v.push(Self::text(t(words::CARS_VINYLS_NONE), true, None));
            return v;
        }
        let problems = ob_assets::car::addon_vinyls::check(&self.vinyls, &self.sources());
        for (n, bad) in self.vinyls.iter().zip(problems) {
            let mark = if bad.is_some() { Mark::Error } else { Mark::Ok };
            v.push(Item::Row { line: None, mark, name: n.label.clone(), value: words::cars_vinyl_line(n.kind, n.level, &n.art_cars()), tag: None });
            if let Some(b) = bad {
                v.push(Self::text(format!("{}: {b}", n.label), false, Some(Mark::Error)));
            }
        }
        v
    }

    /// The mod's add-on parts, each with its check (docs/modding/add-on-parts.md).
    fn part_items(&self) -> Vec<Item> {
        let t = words::t;
        let mut v = vec![Item::Head(t(words::CARS_PARTS_HEAD).into())];
        if self.has_mod {
            v.push(Self::text(t(words::CARS_PARTS_NOTE), true, None));
            let target = self.part_targets().get(self.part_car).cloned().unwrap_or_default();
            v.push(Self::row(Id::PartCar, Mark::Info, t(words::CARS_PART_FOR).into(), if target == "*" { t(words::CARS_EVERY).into() } else { target }));
            v.push(Item::Chips(Line::Car(Id::PartCar)));
            let hint = |s: &str, h: &'static str| if s.is_empty() { t(h).to_string() } else { s.to_string() };
            let slot = self.part_slot.map_or_else(|| t(words::CARS_PART_SLOT_HINT).to_string(), |s| words::cars_part_slot(s));
            v.push(Self::row(Id::PartSlot, Mark::Info, t(words::CARS_PART_SLOT).into(), slot));
            v.push(Self::row(Id::PartName, Mark::Info, t(words::NAME).into(), hint(&self.part_name, words::CARS_PART_NAME_HINT)));
            v.push(Self::row(Id::PartCopy, Mark::Info, t(words::CARS_PART_COPY).into(), hint(&self.part_copy, words::CARS_PART_COPY_HINT)));
            let level = self.part_level.map_or_else(|| t(words::CARS_PART_LEVEL_SOURCE).to_string(), |l| l.to_string());
            v.push(Self::row(Id::PartLevel, Mark::Info, t(words::CARS_PART_LEVEL).into(), level));
            v.push(Item::Chips(Line::Car(Id::PartLevel)));
            v.push(Self::row(Id::PartAdd, Mark::Ok, t(words::CARS_PART_ADD).into(), String::new()));
        }
        if let Some(e) = &self.parts_broken {
            v.push(Self::text(words::cars_parts_unreadable(e), false, Some(Mark::Error)));
        }
        if self.parts.is_empty() {
            v.push(Self::text(t(words::CARS_PARTS_NONE), true, None));
            return v;
        }
        let cars = self.sources();
        let problems = ob_assets::car::addon_parts::check(&self.parts, &cars);
        for (i, (p, bad)) in self.parts.iter().zip(problems).enumerate() {
            let mark = if bad.is_some() { Mark::Error } else { Mark::Ok };
            let line = self.has_mod.then_some(Line::Car(Id::Part(i)));
            v.push(Item::Row { line, mark, name: p.name.clone(), value: words::cars_part_line(&p.car, p.slot, p.level), tag: None });
            if self.has_mod {
                v.push(Item::Chips(Line::Car(Id::Part(i))));
            }
            if let Some(b) = bad {
                v.push(Self::text(format!("{}: {b}", p.name), false, Some(Mark::Error)));
            }
        }
        v
    }
}

impl Default for State {
    fn default() -> State {
        State::new()
    }
}

/// A shared registry as a [`CarRegistry`].
/// The game's registry plus the cars the mod folder's other enabled packs add (the game's registry reads the game's
/// own pack list; the mod folder's `enabled.txt` can name more).
pub(super) struct RcReg(pub(super) std::sync::Arc<PackRegistry>, pub(super) Vec<AddedCar>);

impl CarRegistry for RcReg {
    fn base_cars(&self) -> Vec<String> {
        self.0.base_cars()
    }
    fn engine_cars(&self) -> Vec<String> {
        self.0.engine_cars()
    }
    fn added_cars(&self) -> Vec<cars::AddedCar> {
        self.0.added_cars()
    }
    fn clash(&self, name: &str) -> Option<cars::Clash> {
        self.0.clash(name).or_else(|| {
            self.1.iter().find(|o| o.name == name).map(|o| cars::Clash::Pack(o.pack.clone().unwrap_or_else(|| "another pack".into())))
        })
    }
    fn checks(&self, name: &str) -> Vec<cars::Check> {
        let mut out = self.0.checks(name);
        if self.0.added_cars().iter().any(|c| c.name == name && c.pack.is_none()) {
            for o in self.1.iter().filter(|o| o.name == name) {
                let pack = o.pack.as_deref().unwrap_or("another pack");
                if !out.iter().any(|c| c.text.contains(pack)) {
                    out.push(cars::Check { level: ob_studio::session::Level::Error, car: name.into(), text: format!("{pack} adds a car with the same name") });
                }
            }
        }
        out
    }
    fn preview_source(&self, name: &str) -> Option<String> {
        self.0.preview_source(name)
    }
}
