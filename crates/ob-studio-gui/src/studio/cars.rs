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
//!   stand-in [`ob_studio::cars::StubRegistry`]; the add-on loader's takes its place (#594).
//!
//! The page never writes itself: what it asks for is an [`Ask`] the window carries out, so the history step is made
//! where every other Studio edit is made.

use ob_look::lamp::Mark;
use ob_studio::cars::{self, Added, AddedCar, CarRegistry, StubRegistry};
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
    /// Make the copy.
    Make,
    /// One of this mod's added cars (chips: Preview on the Bench, Values in Data, Remove).
    Car(usize),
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
    /// The cars the other packs of the game add (for the clash checks).
    others: Vec<AddedCar>,
    /// The car to copy (index into [`State::sources`]) and the typed name.
    source: usize,
    name: String,
    /// What the window should do (taken each frame).
    pub ask: Option<Ask>,
}

impl State {
    pub fn new() -> State {
        State { bases: vec![], added: Added::default(), broken: None, has_mod: false, others: vec![], source: 0, name: String::new(), ask: None }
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

    /// The cars the game's other packs add, so a name two packs add shows in the checks.
    pub fn set_others(&mut self, others: Vec<AddedCar>) {
        self.others = others;
    }

    fn registry(&self) -> StubRegistry {
        let mut r = StubRegistry::new(self.bases.clone(), self.added.clone());
        r.others = self.others.clone();
        r
    }

    /// The cars that can be copied: the game's, then this mod's.
    pub fn sources(&self) -> Vec<String> {
        self.bases.iter().cloned().chain(self.added.cars.iter().map(|c| c.name.clone())).collect()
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
            v.extend([Id::Source, Id::Name, Id::Make]);
        }
        v.extend((0..self.added.cars.len()).map(Id::Car));
        v
    }

    pub fn chips(&self, id: Id) -> Vec<&'static str> {
        let t = words::t;
        match id {
            Id::Source => vec![t(words::SAVES_PREVIOUS), t(words::SAVES_NEXT)],
            Id::Name | Id::Make => vec![],
            Id::Car(_) => vec![t(words::CARS_ON_BENCH), t(words::CARS_IN_DATA), t(words::REMOVE)],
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
            Id::Make => self.make(),
            Id::Car(i) => {
                let Some(c) = self.added.cars.get(i).cloned() else { return Act::Note(None) };
                match chip {
                    0 => match self.registry().preview_source(&c.name) {
                        Some(src) => self.ask = Some(Ask::Bench(src)),
                        None => return Act::Note(Some((Mark::Error, words::cars_no_preview(&c.name)))),
                    },
                    1 => self.ask = Some(Ask::Data),
                    _ => return self.remove(&c.name),
                }
                Act::Note(None)
            }
        }
    }

    /// A typed text taken (Enter in the field).
    pub fn commit_text(&mut self, id: Id, text: &str) -> Option<(Mark, String)> {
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
        match cars::add_copy(&self.registry(), &self.added, &self.name, &src) {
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
            v.push(Self::row(Id::Car(i), mark, c.name.clone(), words::cars_copy_of(&c.copy_of)));
            v.push(Item::Chips(Line::Car(Id::Car(i))));
        }
        if !self.added.cars.is_empty() {
            v.push(Item::Head(t(words::CARS_CHECKS).into()));
            let all = cars::all_checks(&reg);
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
        v
    }
}

impl Default for State {
    fn default() -> State {
        State::new()
    }
}
