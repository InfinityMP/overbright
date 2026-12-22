//! The Saves page (Ctrl+F, `ob://<mod>/@saves`; docs/modding/studio.md, "Saves"): a profile read into its career,
//! cars, unlocks, statistics and settings, and edited on a copy. It is the rows-and-chips page of
//! [`super::lists`] with this module's content, so keys, pad, scrolling and look are the same.
//!
//! * The game's profiles are only read. **Make a copy** puts one into Studio's own folder; every edit is written
//!   into that copy ([`ob_studio::saves::copy`]), never into a profile the game uses.
//! * An edit is a **draft** first (a row shows the new value and the Draft rows list before and after); **Apply**
//!   writes it into the copy after keeping the copy's earlier bytes as a backup, **Discard** drops it, and the
//!   Last apply row undoes the apply.
//! * Fields traced in the original (money, stage, completed stages, locked slots, a car's parts and its owned
//!   parts) carry no label; the others are **Experimental** and say so on their row and in the summary.
//! * A car's parts are picked from the game's part tables ([`ob_studio::saves::parts`]): the Part slot row steps
//!   through the slots the car can change, the Part row through that slot's parts, and its chips fit the part or
//!   mark it owned, so keys and pad do it without typing; the Set a part row takes `slot=part` typed.
//! * The check on open lists what the game would not like in the copy.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

use ob_formats::formats::native_save::NativeSave;
use ob_look::lamp::Mark;
use ob_studio::saves::compare::compare;
use ob_studio::saves::copy::{self, Origin, Problem, Working};
use ob_studio::saves::sets::{self, Set};
use ob_studio::saves::edit::{Change, Draft, Field, Value};
use ob_studio::saves::locked;
use ob_studio::saves::parts::{self as parts, Catalogue};
use ob_studio::saves::view::{Car, Place, Profile, money};

use super::lists::{Item, Line};
use super::words;

/// A row the keys can stand on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    /// A profile of the game (chip: Make a copy).
    Profile(usize),
    /// A working copy (chip: Open).
    Copy(usize),
    /// The open copy's head row (chip: Close the copy).
    Header,
    /// The part of the profile shown (chips: Career … Settings).
    Section,
    /// The draft (chips: Apply, Discard).
    Draft,
    /// The last apply (chip: Undo).
    Undo,
    /// A field to edit.
    Edit(Field),
    /// Set a part of a car by typing slot=part.
    Part(Place),
    /// The part slot the picker shows for a car (chips: Previous, Next).
    PickSlot(Place),
    /// The part the picker shows in that slot (chips: Previous, Next, Fit, and for career cars Owned on or off).
    PickPart(Place),
    /// The car a career slot holds, picked from the game's car list (chips: Previous, Next, Change the car).
    PickCar(u8),
    /// A read-only field (its key in `ob_studio::saves::locked`): the row says why it is locked; Enter shows it again.
    Locked(&'static str),
    /// How the cars' parts are listed (chips: Changed from stock, All parts, Raw values).
    PartsShown,
    /// What the Compare part compares the copy with (chips: the profile, the last backup, another profile or copy).
    Against,
    /// The other profile or copy the Compare part uses (chips: Previous, Next).
    CompareWith,
    /// The car builds of the mod for a car (chips: Previous, Next, Put in the draft, Save as a build).
    Build(Place),
    /// Keep the copies as a set (typed name).
    SetMake,
    /// A profile set (chips: Bring back, Export, Remove).
    Set(usize),
}

/// The parts of a profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Career,
    Cars,
    Unlocks,
    Stats,
    Settings,
    Compare,
}

impl Section {
    pub const ALL: [Section; 6] = [Section::Career, Section::Cars, Section::Unlocks, Section::Stats, Section::Settings, Section::Compare];

    pub fn name(self) -> &'static str {
        words::t(match self {
            Section::Career => words::SAVES_CAREER,
            Section::Cars => words::CARS,
            Section::Unlocks => words::SAVES_UNLOCKS,
            Section::Stats => words::SAVES_STATS,
            Section::Settings => words::SETTINGS,
            Section::Compare => words::COMPARE,
        })
    }
}

/// How the Cars part lists each car's parts: the ones that differ from the car's stock parts, every part, or the
/// record's raw slot values (hashes, for comparing with a hex dump).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartsShown {
    Changed,
    All,
    Raw,
}

/// What the Compare part compares the copy with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Against {
    Profile,
    Backup,
    /// Any other profile or working copy, picked with [`Id::CompareWith`].
    Other,
}

/// A typed text the page is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Duplicate(usize),
    Rename(usize),
    Export(usize),
    SetMake,
    SetExport(usize),
}

/// What a row did when it was taken.
pub enum Act {
    /// A text field opens with this text.
    Text(String),
    /// A line for the page's note (or none).
    Note(Option<(Mark, String)>),
}

/// The open copy.
pub struct Open {
    pub copy: Working,
    pub save: NativeSave,
    pub profile: Profile,
    pub problems: Vec<Problem>,
    pub draft: Draft,
    /// Set once Esc warned about a draft that was not applied.
    confirm_close: bool,
    /// The risks the first Apply showed; a second Apply with the same risks writes anyway.
    warned: Vec<String>,
    /// What the last apply wrote, as the summary lines read (shown under the Last apply row).
    last_lines: Vec<String>,
    /// The parts picker of each car: (the slot's place among the car's slots, the part's place among its parts).
    pick: HashMap<Place, (usize, usize)>,
    /// The car picker of each career slot: the place in the game's car list (none yet: the slot's own car).
    pick_car: HashMap<u8, usize>,
}

/// The page's state.
pub struct State {
    profiles: PathBuf,
    dir: PathBuf,
    game: Option<Option<PathBuf>>,
    names: Option<HashMap<u32, String>>,
    /// The game's part tables (loaded with the first copy opened; none without the game folder).
    parts: Option<Option<Catalogue>>,
    pub origins: Vec<Origin>,
    pub copies: Vec<Working>,
    pub sets: Vec<Set>,
    pub against: Against,
    /// The place among [`State::others`] that the Compare part uses with [`Against::Other`].
    pub other: usize,
    pub parts_shown: PartsShown,
    pending: Option<Pending>,
    confirm: Option<Id>,
    summaries: HashMap<PathBuf, (SystemTime, u64, String)>,
    pub open: Option<Open>,
    pub section: Section,
    /// A row the page should put the focus on after the last action.
    pub want: Option<Id>,
    /// The open mod's car builds (id, the build or why it does not read) and the cars the installed packs add.
    builds: Vec<ob_studio::builds::Listed>,
    packs_cars: Vec<ob_studio::cars::AddedCar>,
    /// The registry over the game's data, which the builds are checked against (None: the stand-in answers).
    build_reg: Option<std::sync::Arc<ob_studio::cars::PackRegistry>>,
    has_mod: bool,
    /// The build each car's row shows (place among [`State::builds`]).
    build_pick: HashMap<Place, usize>,
    /// A build to keep in the mod (taken by the window each frame).
    pub keep: Option<ob_studio::builds::CarBuild>,
}

fn tag() -> Option<String> {
    Some(words::t(words::SAVES_EXPERIMENTAL).into())
}

/// A field's label as the rows and the summary show it.
pub fn label(f: Field) -> String {
    let t = words::t;
    let record = |n: u8| if n == 0 { t(words::SAVES_PROLOGUE).to_string() } else { words::saves_stage(u32::from(n)) };
    match f {
        Field::Cash => t(words::SAVES_BANK).into(),
        Field::Stage => t(words::SAVES_STAGE).into(),
        Field::Completed(n) => format!("{} · {}", record(n), t(words::SAVES_COMPLETED)),
        Field::Locked(n) => format!("{} · {}", words::saves_slot(n), t(words::SAVES_LOCKED)),
        Field::Car(n) => format!("{} · {}", words::saves_slot(n), t(words::SAVES_CAR)),
        Field::Spent(n) => format!("{} · {}", words::saves_slot(n), t(words::SAVES_SPENT)),
        Field::Upgrade(p, k) => format!("{} · {} {k}", place_name(p), t(words::BUILD_UPGRADE)),
        Field::Part(p, k) => format!("{} · {}", place_name(p), parts::slot_name(k)),
        Field::Owned(n, at, mask) => format!("{} · {} · {at:#X}.{mask:#04X}", words::saves_slot(n), t(words::SAVES_OWNED)),
        Field::RacesEntered => t(words::SAVES_RACES_ENTERED).into(),
        Field::DriveTime => t(words::SAVES_DRIVE_TIME).into(),
        Field::Reputation(n) => format!("{} · {}", record(n), t(words::SAVES_REPUTATION)),
        Field::Outruns(n) => format!("{} · {}", record(n), t(words::SAVES_OUTRUNS)),
        Field::Difficulty => t(words::SAVES_DIFFICULTY).into(),
        Field::Autosave => t(words::SAVES_AUTOSAVE).into(),
        Field::SavePrompts => t(words::SAVES_SAVE_PROMPTS).into(),
        Field::Volume(n) => words::saves_volume(n),
    }
}

/// A value as the rows show it.
pub fn shown(f: Field, v: Value) -> String {
    let t = words::t;
    match (f, v) {
        (_, Value::B(b)) if matches!(f, Field::Completed(_)) => t(if b { words::SAVES_COMPLETED } else { words::SAVES_NOT_COMPLETED }).into(),
        (_, Value::B(b)) => t(if b { words::IN_GAME_ON_SHORT } else { words::OFF }).into(),
        (Field::Stage, Value::U(g)) => match g {
            0 => t(words::SAVES_PROLOGUE).into(),
            1..=5 => words::saves_stage(g),
            _ => t(words::SAVES_CAREER_COMPLETE).into(),
        },
        (Field::Difficulty, Value::U(d)) => match d {
            0 => t(words::SAVES_EASY).into(),
            1 => t(words::SAVES_NORMAL).into(),
            2 => t(words::SAVES_HARD).into(),
            o => o.to_string(),
        },
        (Field::Part(..), Value::U(0)) => t(words::SAVES_NONE).into(),
        _ => f.shown(v),
    }
}

pub fn place_name(p: Place) -> String {
    match p {
        Place::Career(n) => words::saves_slot(n),
        Place::MyCar(n) => words::saves_my_car(n),
        Place::Ranked(n) => words::saves_ranked(n),
    }
}

/// The word for a finding of the check on open.
fn problem_text(p: &Problem) -> String {
    use ob_studio::saves::copy::Kind;
    let t = words::t;
    match p.kind {
        Kind::Unreadable => format!("{}: {}", t(words::SAVES_CANNOT_LOAD), p.text),
        Kind::Checksum => t(words::SAVES_PROBLEM_CHECKSUM).into(),
        Kind::Stage => t(words::SAVES_PROBLEM_STAGE).into(),
        Kind::Bank => t(words::SAVES_PROBLEM_BANK).into(),
        Kind::Count => t(words::SAVES_PROBLEM_COUNT).into(),
        Kind::Difficulty => t(words::SAVES_PROBLEM_DIFFICULTY).into(),
        Kind::Visits => t(words::SAVES_PROBLEM_VISITS).into(),
        Kind::Reputation => t(words::SAVES_PROBLEM_REPUTATION).into(),
        Kind::Car => t(words::SAVES_PROBLEM_CAR).into(),
        Kind::Ahead => t(words::SAVES_PROBLEM_AHEAD).into(),
        Kind::Name => t(words::SAVES_PROBLEM_NAME).into(),
    }
}

/// The draft's changes as lines: `Money: $ 1,000 → $ 5,000 · Experimental`.
fn summary_lines(open: &Open, cat: Option<&Catalogue>, names: Option<&HashMap<u32, String>>) -> Vec<String> {
    open.draft
        .summary(&open.save)
        .iter()
        .map(|l| {
            let named = |v: Value| part_shown(l.field, v, &open.save, cat, names);
            let (b, a) = (named(l.field.read(&open.save)), named(open.draft.value_of(l.field).unwrap_or(Value::U(0))));
            let x = if l.experimental { format!(" · {}", words::t(words::SAVES_EXPERIMENTAL)) } else { String::new() };
            format!("{}: {b} → {a}{x}", part_label(l.field, &open.save, cat))
        })
        .collect()
}

/// What applying the draft could break in the career ([`ob_studio::saves::risk`]), as lines.
fn risk_lines(open: &Open) -> Vec<String> {
    ob_studio::saves::risk::warnings(&open.save, &open.draft).map(|w| w.into_iter().map(|w| w.text).collect()).unwrap_or_default()
}

/// [`shown`], with a part's name from the part tables (`COBRA (0xE6430012)`).
fn part_shown(f: Field, v: Value, save: &NativeSave, cat: Option<&Catalogue>, names: Option<&HashMap<u32, String>>) -> String {
    match (f, v, cat) {
        (Field::Car(_), Value::U(h), _) if h != 0 => names
            .and_then(|n| n.get(&h))
            .cloned()
            .or_else(|| cat.and_then(|c| c.car(h)).map(str::to_string))
            .unwrap_or_else(|| shown(f, v)),
        (Field::Part(p, k), Value::U(x), Some(c)) if x != 0 => {
            let car = save.u32(p.record(save) + ob_formats::formats::native_save::REC_CAR);
            c.find(car, k, x).map_or_else(|| shown(f, v), |e| e.name)
        }
        _ => shown(f, v),
    }
}

/// [`label`], with an owned bit named by the parts that share it (`Career slot 1 · owned · TSUNAMI`).
fn part_label(f: Field, save: &NativeSave, cat: Option<&Catalogue>) -> String {
    match (f, cat) {
        (Field::Owned(n, at, mask), Some(c)) => {
            let car = save.u32(Place::Career(n).record(save) + ob_formats::formats::native_save::REC_CAR);
            let names: Vec<String> = c
                .sharing(car, (usize::from(at), mask))
                .iter()
                .filter_map(|&(k, h)| c.find(car, k, h).map(|e| e.name))
                .collect();
            let more = if names.len() > 1 { format!(" ({})", words::saves_shared(names.len())) } else { String::new() };
            format!("{} · {} · {}{more}", words::saves_slot(n), words::t(words::SAVES_OWNED), names.first().cloned().unwrap_or_default())
        }
        _ => label(f),
    }
}

impl State {
    pub fn new() -> State {
        // The window's tests never look at the player's own folders: they give the page folders of their own.
        #[cfg(test)]
        let (profiles, dir) = (std::env::temp_dir().join("ob-saves-no-profiles"), std::env::temp_dir().join("ob-saves-no-copies"));
        #[cfg(not(test))]
        let (profiles, dir) = (ob_menus::frontend::profiles::root(), copy::default_dir());
        State {
            profiles,
            dir,
            game: None,
            names: None,
            parts: None,
            parts_shown: PartsShown::Changed,
            origins: vec![],
            copies: vec![],
            sets: vec![],
            against: Against::Profile,
            other: 0,
            pending: None,
            confirm: None,
            summaries: HashMap::new(),
            open: None,
            section: Section::Career,
            want: None,
            builds: vec![],
            packs_cars: vec![],
            build_reg: None,
            has_mod: false,
            build_pick: HashMap::new(),
            keep: None,
        }
    }

    /// Read profiles from `profiles` and keep copies in `dir` instead of the player's own folders (tests, shots).
    pub fn set_roots(&mut self, profiles: PathBuf, dir: PathBuf) {
        self.profiles = profiles;
        self.dir = dir;
        self.open = None;
        self.reload();
    }

    /// Use this game folder for car names (tests); none: names stay hashes.
    pub fn set_game(&mut self, game: Option<PathBuf>) {
        self.game = Some(game);
        self.names = None;
        self.parts = None;
    }

    /// Open the copy of the profile `name`, making it first when there is none (a `--shot`, the tests).
    pub fn open_named(&mut self, name: &str) -> anyhow::Result<()> {
        self.reload();
        // A copy that is already there is opened as it is; only a profile without one is copied.
        let c = match copy::find(&self.dir, name) {
            Some(c) => c,
            None => {
                let o = self.origins.iter().find(|o| o.name.eq_ignore_ascii_case(name)).cloned();
                copy::make(&self.dir, &self.profiles, &o.ok_or_else(|| anyhow::anyhow!("no profile `{name}`"))?)?
            }
        };
        self.reload();
        match self.open_copy(c) {
            None => Ok(()),
            Some((_, e)) => anyhow::bail!(e),
        }
    }

    /// Show a part by its command-line word (career, cars, unlocks, stats, settings, compare).
    pub fn set_section_named(&mut self, name: &str) -> anyhow::Result<()> {
        self.section = match name {
            "career" => Section::Career,
            "cars" => Section::Cars,
            "unlocks" => Section::Unlocks,
            "stats" => Section::Stats,
            "settings" => Section::Settings,
            "compare" => Section::Compare,
            o => anyhow::bail!("no part `{o}` (career, cars, unlocks, stats, settings, compare)"),
        };
        Ok(())
    }

    /// Compare with `profile`, `backup` or another profile or copy (`copy:NAME`, `profile:NAME` or a bare name): a
    /// `--shot`, the tests.
    pub fn set_against_named(&mut self, name: &str) -> anyhow::Result<()> {
        match name {
            "profile" => self.against = Against::Profile,
            "backup" => self.against = Against::Backup,
            o => {
                let all = self.others();
                let at = all
                    .iter()
                    .position(|x| x.eq_ignore_ascii_case(o) || x.split_once(':').is_some_and(|(_, n)| n.eq_ignore_ascii_case(o)))
                    .ok_or_else(|| anyhow::anyhow!("no other profile or copy `{o}` (profile, backup, or one of {})", all.join(", ")))?;
                self.other = at;
                self.against = Against::Other;
            }
        }
        Ok(())
    }

    /// Something is drafted and not applied to the copy.
    pub fn has_draft(&self) -> bool {
        self.open.as_ref().is_some_and(|o| !o.draft.is_empty())
    }

    /// Put `field=value` in the draft (a `--shot`, the tests); the fields are the command line's.
    pub fn edit_text(&mut self, text: &str) -> anyhow::Result<()> {
        let (k, v) = text.split_once('=').ok_or_else(|| anyhow::anyhow!("`{text}`: say field=value"))?;
        self.part_tables();
        let open = self.open.as_mut().ok_or_else(|| anyhow::anyhow!("no copy is open"))?;
        let cat = self.parts.as_ref().and_then(Option::as_ref);
        let (f, v) = match cat {
            Some(c) => parts::resolve(k.trim(), v, &open.save, c)?,
            None => {
                let f = Field::parse(k.trim())?;
                (f, f.parse_value(v)?)
            }
        };
        open.draft.set_checked(&open.save, Change { field: f, value: v }, cat)
    }

    pub fn profiles_dir(&self) -> &std::path::Path {
        &self.profiles
    }

    /// Read the disk again: the profiles (the game's, read only), the copies, and the open copy when nothing
    /// is waiting in the draft.
    pub fn reload(&mut self) {
        self.origins = copy::originals(&self.profiles);
        self.copies = copy::copies(&self.dir);
        self.sets = sets::list(&self.dir);
        let mut keep = HashMap::new();
        for o in &self.origins {
            let Ok(m) = std::fs::metadata(&o.file) else { continue };
            let (mt, len) = (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len());
            let text = match self.summaries.remove(&o.file) {
                Some((t, l, s)) if t == mt && l == len => s,
                _ => self.summary_of(&o.file),
            };
            keep.insert(o.file.clone(), (mt, len, text));
        }
        self.summaries = keep;
        if let Some(open) = &mut self.open
            && open.draft.is_empty()
            && let Ok(bytes) = std::fs::read(&open.copy.file)
            && let Ok(save) = NativeSave::parse(&bytes)
            && save != open.save
        {
            open.profile = Profile::read(&save);
            open.problems = copy::check(&bytes);
            open.save = save;
        }
    }

    fn summary_of(&self, file: &std::path::Path) -> String {
        match std::fs::read(file).map_err(|e| e.to_string()).and_then(|b| NativeSave::parse(&b).map_err(|e| e.to_string())) {
            Ok(s) => {
                let p = Profile::read(&s);
                let cars = p.used_cars().count();
                format!("{} · {} · {}", shown(Field::Stage, Value::U(p.stage)), money(p.cash), words::saves_parts(cars).replace("part", "car"))
            }
            Err(_) => words::t(words::SAVES_CANNOT_LOAD).into(),
        }
    }

    fn car_names(&mut self) -> Option<&HashMap<u32, String>> {
        if self.names.is_none() {
            let game = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone();
            self.names = Some(game.and_then(|g| copy::car_names(&g)).unwrap_or_default());
        }
        self.names.as_ref().filter(|n| !n.is_empty())
    }

    /// The game's part tables, read once (none without the game folder).
    fn part_tables(&mut self) -> Option<&Catalogue> {
        if self.parts.is_none() {
            let game = self.game.get_or_insert_with(ob_assets::qol::setup::game_root).clone();
            self.parts = Some(game.and_then(|g| Catalogue::load(&g).ok()));
        }
        self.parts.as_ref().and_then(Option::as_ref)
    }

    /// The car type of a place in the open copy.
    fn car_type(&self, p: Place) -> u32 {
        self.open.as_ref().map_or(0, |o| o.save.u32(p.record(&o.save) + ob_formats::formats::native_save::REC_CAR))
    }

    /// The picker of `p`: (the slot, its parts, the part shown), when the part tables are there.
    fn picked(&self, p: Place) -> Option<(u8, Vec<parts::Entry>, usize)> {
        let cat = self.parts.as_ref()?.as_ref()?;
        let open = self.open.as_ref()?;
        if let Place::Career(n) = p
            && open.draft.cars.iter().any(|c| c.0 == n)
        {
            // The slot gets another car in the draft: its parts are those of the new car, edited after the apply.
            return None;
        }
        let car = self.car_type(p);
        let slots = cat.slots(car);
        // Until the keys move it, the picker shows the slot of the car's first part in the draft, else its first slot.
        let drafted = open.draft.changes.iter().find_map(|c| match c.field {
            Field::Part(q, k) if q == p => slots.iter().position(|&x| x == k),
            _ => None,
        });
        let (si, pi) = open.pick.get(&p).copied().unwrap_or((drafted.unwrap_or(0), usize::MAX));
        let slot = *slots.get(si.min(slots.len().checked_sub(1)?))?;
        let list = cat.parts(car, slot);
        let pi = if pi == usize::MAX {
            // Start on the part the car has (the draft's, else the copy's).
            let now = match self.current(Field::Part(p, slot)) {
                Some((Value::U(x), _)) => x,
                _ => 0,
            };
            list.iter().position(|e| e.hash == now).unwrap_or(0)
        } else {
            pi.min(list.len().saturating_sub(1))
        };
        Some((slot, list, pi))
    }

    /// The owned field of a part of a career car, if the game keeps a bit for it.
    fn owned_field(&self, p: Place, slot: u8, hash: u32) -> Option<Field> {
        let Place::Career(n) = p else { return None };
        let (at, mask) = self.parts.as_ref()?.as_ref()?.owned_bit(self.car_type(p), slot, hash)?;
        Some(Field::Owned(n, at as u16, mask))
    }

    fn open_copy(&mut self, c: Working) -> Option<(Mark, String)> {
        match c.read() {
            Ok(save) => {
                let bytes = std::fs::read(&c.file).unwrap_or_default();
                self.car_names();
                self.part_tables();
                self.open = Some(Open {
                    profile: Profile::read(&save),
                    problems: copy::check(&bytes),
                    save,
                    copy: c,
                    draft: Draft::default(),
                    confirm_close: false,
                    last_lines: vec![],
                    warned: vec![],
                    pick: HashMap::new(),
                    pick_car: HashMap::new(),
                });
                self.section = Section::Career;
                self.want = Some(Id::Section);
                None
            }
            Err(e) => Some((Mark::Error, format!("{}: {e}", words::t(words::SAVES_CANNOT_LOAD)))),
        }
    }

    // --- Rows ------------------------------------------------------------------------------------------------

    /// The cars a slot can be changed to, when the game's tables are there.
    fn car_list(&self) -> Option<&[(u32, String)]> {
        let l = self.parts.as_ref()?.as_ref()?.swappable();
        (!l.is_empty()).then_some(l)
    }

    /// The car picker of career slot `n`: the place in the list it shows (its own car until the keys move it).
    fn picked_car(&self, n: u8) -> Option<usize> {
        let list = self.car_list()?;
        let open = self.open.as_ref()?;
        if let Some(&i) = open.pick_car.get(&n) {
            return Some(i.min(list.len() - 1));
        }
        let now = match self.current(Field::Car(n)) {
            Some((Value::U(x), _)) => x,
            _ => 0,
        };
        Some(list.iter().position(|c| c.0 == now).unwrap_or(0))
    }

    /// A car type as the game's menus name it, else its type name.
    fn car_name(&self, hash: u32, type_name: &str) -> String {
        self.names.as_ref().and_then(|n| n.get(&hash)).cloned().unwrap_or_else(|| type_name.to_string())
    }

    /// The other profiles and copies the Compare part can use: every working copy but the open one, then every
    /// profile of the game, as `copy:NAME` / `profile:NAME`.
    pub fn others(&self) -> Vec<String> {
        let open = self.open.as_ref().map(|o| o.copy.name.to_ascii_uppercase());
        let mut v: Vec<String> = self.copies.iter().filter(|c| Some(c.name.to_ascii_uppercase()) != open).map(|c| format!("copy:{}", c.name)).collect();
        v.extend(self.origins.iter().map(|o| format!("profile:{}", o.name)));
        v
    }

    /// An entry of [`State::others`] as the page shows it ("Copy RACER", "Profile RACER").
    fn other_label(spec: &str) -> String {
        match spec.split_once(':') {
            Some(("copy", n)) => format!("{} {n}", words::t(words::SAVES_COPY_WORD)),
            Some((_, n)) => format!("{} {n}", words::t(words::SAVES_PROFILE_WORD)),
            None => spec.to_string(),
        }
    }

    /// The rows the keys walk.
    pub fn lines(&self) -> Vec<Id> {
        let Some(open) = &self.open else {
            let mut v: Vec<Id> = (0..self.origins.len()).map(Id::Profile).collect();
            v.extend((0..self.copies.len()).map(Id::Copy));
            v.push(Id::SetMake);
            v.extend((0..self.sets.len()).map(Id::Set));
            return v;
        };
        let mut v = vec![Id::Header, Id::Section];
        if !open.draft.is_empty() {
            v.push(Id::Draft);
        } else if !open.copy.backups().is_empty() {
            v.push(Id::Undo);
        }
        match self.section {
            Section::Career => {
                v.extend([Field::Stage, Field::Cash, Field::RacesEntered].map(Id::Edit));
            }
            Section::Cars => {
                v.push(Id::PartsShown);
                for c in open.profile.used_cars() {
                    if let Place::Career(n) = c.place {
                        v.push(Id::Edit(Field::Locked(n)));
                        v.push(Id::Edit(Field::Spent(n)));
                        if self.picked_car(n).is_some() {
                            v.push(Id::PickCar(n));
                        }
                    }
                    if self.picked(c.place).is_some() {
                        v.push(Id::PickSlot(c.place));
                        v.push(Id::PickPart(c.place));
                    }
                    v.push(Id::Part(c.place));
                    if self.has_mod {
                        v.push(Id::Build(c.place));
                    }
                }
            }
            Section::Unlocks => v.extend((0..8).map(|n| Id::Edit(Field::Completed(n)))),
            Section::Stats => {
                v.push(Id::Edit(Field::DriveTime));
                for n in 0..8 {
                    v.push(Id::Edit(Field::Reputation(n)));
                    v.push(Id::Edit(Field::Outruns(n)));
                }
            }
            Section::Compare => {
                v.push(Id::Against);
                if self.against == Against::Other && !self.others().is_empty() {
                    v.push(Id::CompareWith);
                }
            }
            Section::Settings => {
                v.extend([Field::Difficulty, Field::Autosave, Field::SavePrompts].map(Id::Edit));
                v.extend((0..7).map(|n| Id::Edit(Field::Volume(n))));
            }
        }
        v.extend(Self::locked_keys(self.section).iter().filter(|k| locked::find(k).is_some()).map(|k| Id::Locked(k)));
        v
    }

    pub fn chips(&self, id: Id) -> Vec<&'static str> {
        let t = words::t;
        match id {
            Id::Profile(_) => vec![t(words::SAVES_MAKE_COPY)],
            Id::Copy(_) => vec![t(words::OPEN), t(words::SAVES_DUPLICATE), t(words::RENAME), t(words::EXPORT), t(words::REMOVE)],
            Id::Set(_) => vec![t(words::BRING_BACK), t(words::EXPORT), t(words::REMOVE)],
            Id::SetMake => vec![],
            Id::Against => vec![t(words::SAVES_THE_PROFILE), t(words::SAVES_LAST_BACKUP), t(words::SAVES_ANOTHER)],
            Id::CompareWith => vec![t(words::SAVES_PREVIOUS), t(words::SAVES_NEXT)],
            Id::PickCar(_) => vec![t(words::SAVES_PREVIOUS), t(words::SAVES_NEXT), t(words::SAVES_CAR_PICK)],
            Id::Header => vec![t(words::SAVES_CLOSE)],
            Id::Section => Section::ALL.iter().map(|s| s.name()).collect(),
            Id::Draft => vec![t(words::APPLY), t(words::SAVES_DISCARD)],
            Id::Undo => vec![t(words::SAVES_UNDO_APPLY)],
            Id::PickSlot(_) => vec![t(words::SAVES_PREVIOUS), t(words::SAVES_NEXT)],
            Id::PartsShown => vec![t(words::SAVES_CHANGED_PARTS), t(words::SAVES_ALL_PARTS), t(words::SAVES_RAW_VALUES)],
            Id::PickPart(p) => {
                let mut v = vec![t(words::SAVES_PREVIOUS), t(words::SAVES_NEXT), t(words::SAVES_FIT)];
                if let Some((slot, list, i)) = self.picked(p)
                    && list.get(i).and_then(|e| self.owned_field(p, slot, e.hash)).is_some()
                {
                    v.push(t(words::SAVES_OWN));
                }
                v
            }
            Id::Build(_) => vec![t(words::SAVES_PREVIOUS), t(words::SAVES_NEXT), t(words::BUILD_PUT), t(words::BUILD_SAVE)],
            Id::Edit(_) | Id::Part(_) | Id::Locked(_) => vec![],
        }
    }

    pub fn chip_main(&self, id: Id, k: usize) -> bool {
        match id {
            Id::Section => Section::ALL.get(k) == Some(&self.section),
            Id::Against => k == self.against as usize,
            Id::Draft | Id::Undo => k == 0,
            Id::PickSlot(_) | Id::PickPart(_) | Id::PickCar(_) | Id::CompareWith | Id::Build(_) => false,
            Id::PartsShown => k == self.parts_shown as usize,
            _ => k == 0,
        }
    }

    /// The chip a row starts on.
    pub fn default_chip(&self, id: Id) -> usize {
        match id {
            Id::Section => Section::ALL.iter().position(|s| *s == self.section).unwrap_or(0),
            Id::Against => self.against as usize,
            Id::PartsShown => self.parts_shown as usize,
            _ => 0,
        }
    }

    /// The value now: the draft's, else the open copy's.
    fn current(&self, f: Field) -> Option<(Value, bool)> {
        let open = self.open.as_ref()?;
        match open.draft.value_of(f) {
            Some(v) => Some((v, true)),
            None => Some((f.read(&open.save), false)),
        }
    }

    fn set(&mut self, f: Field, v: Value) -> Option<(Mark, String)> {
        let cat = self.parts.as_ref().and_then(Option::as_ref);
        let open = self.open.as_mut()?;
        match open.draft.set_checked(&open.save, Change { field: f, value: v }, cat) {
            Ok(()) => {
                open.confirm_close = false;
                open.warned.clear();
                open.last_lines.clear();
                None
            }
            Err(e) => Some((Mark::Error, format!("{}: {e}", label(f)))),
        }
    }

    /// Enter / A on a row, with the chip the keys are on.
    pub fn activate(&mut self, id: Id, chip: usize) -> Act {
        self.pending = None;
        let note = |n: Option<(Mark, String)>| Act::Note(n);
        match id {
            Id::Profile(i) => {
                let Some(o) = self.origins.get(i).cloned() else { return note(None) };
                match copy::make(&self.dir, &self.profiles, &o) {
                    Ok(c) => {
                        self.reload();
                        note(self.open_copy(c))
                    }
                    Err(e) => note(Some((Mark::Error, e.to_string()))),
                }
            }
            Id::Copy(i) => {
                let Some(c) = self.copies.get(i).cloned() else { return note(None) };
                if chip != 4 {
                    self.confirm = None;
                }
                match chip {
                    0 => note(self.open_copy(c)),
                    1 => self.ask(Pending::Duplicate(i), String::new()),
                    2 => self.ask(Pending::Rename(i), c.name.clone()),
                    3 => self.ask(Pending::Export(i), String::new()),
                    _ if self.confirm != Some(id) => {
                        self.confirm = Some(id);
                        note(Some((Mark::Warn, format!("{}: {}", words::t(words::ENTER_AGAIN_TO_REMOVE), c.name))))
                    }
                    _ => {
                        self.confirm = None;
                        let r = copy::remove(&c);
                        self.reload();
                        note(Some(match r {
                            Ok(()) => (Mark::Ok, format!("{}: {}", words::t(words::REMOVED), c.name)),
                            Err(e) => (Mark::Error, e.to_string()),
                        }))
                    }
                }
            }
            Id::SetMake => self.ask(Pending::SetMake, String::new()),
            Id::Set(i) => {
                let Some(set) = self.sets.get(i).cloned() else { return note(None) };
                if chip != 2 {
                    self.confirm = None;
                }
                match chip {
                    0 => {
                        let r = sets::restore(&self.dir, &set, &self.profiles);
                        self.reload();
                        note(Some(match r {
                            Ok(n) => (Mark::Ok, format!("{}: {}", set.name, words::saves_members(n))),
                            Err(e) => (Mark::Error, e.to_string()),
                        }))
                    }
                    1 => self.ask(Pending::SetExport(i), String::new()),
                    _ if self.confirm != Some(id) => {
                        self.confirm = Some(id);
                        note(Some((Mark::Warn, format!("{}: {}", words::t(words::ENTER_AGAIN_TO_REMOVE), set.name))))
                    }
                    _ => {
                        self.confirm = None;
                        let r = sets::remove(&set);
                        self.reload();
                        note(Some(match r {
                            Ok(()) => (Mark::Ok, format!("{}: {}", words::t(words::REMOVED), set.name)),
                            Err(e) => (Mark::Error, e.to_string()),
                        }))
                    }
                }
            }
            Id::Against => {
                self.against = match chip {
                    1 => Against::Backup,
                    2 => Against::Other,
                    _ => Against::Profile,
                };
                self.want = Some(Id::Against);
                note(None)
            }
            Id::CompareWith => {
                let n = self.others().len();
                if n > 0 {
                    let i = self.other.min(n - 1);
                    self.other = if chip == 0 { (i + n - 1) % n } else { (i + 1) % n };
                }
                note(None)
            }
            Id::PickCar(n) => {
                let Some(i) = self.picked_car(n) else { return note(Some((Mark::Warn, words::t(words::SAVES_NO_PART_TABLES).into()))) };
                let list: Vec<u32> = self.car_list().map(|l| l.iter().map(|c| c.0).collect()).unwrap_or_default();
                let len = list.len().max(1);
                match chip {
                    0 | 1 => {
                        let i = if chip == 0 { (i + len - 1) % len } else { (i + 1) % len };
                        if let Some(open) = &mut self.open {
                            open.pick_car.insert(n, i);
                        }
                        note(None)
                    }
                    _ => match list.get(i) {
                        Some(&h) => note(self.set(Field::Car(n), Value::U(h))),
                        None => note(None),
                    },
                }
            }
            Id::Header => {
                self.close(true);
                note(None)
            }
            Id::PartsShown => {
                self.parts_shown = match chip {
                    1 => PartsShown::All,
                    2 => PartsShown::Raw,
                    _ => PartsShown::Changed,
                };
                note(None)
            }
            Id::Section => {
                self.section = Section::ALL.get(chip).copied().unwrap_or(self.section);
                note(None)
            }
            Id::Draft => {
                let cat = self.parts.as_ref().and_then(Option::as_ref);
                let Some(open) = &mut self.open else { return note(None) };
                if chip == 1 {
                    open.draft.discard();
                    return note(Some((Mark::Info, words::t(words::SAVES_DISCARD).into())));
                }
                let lines = summary_lines(open, cat, self.names.as_ref());
                let risks = risk_lines(open);
                if !risks.is_empty() && open.warned != risks {
                    open.warned = risks;
                    return note(Some((Mark::Warn, words::t(words::SAVES_RISK_AGAIN).into())));
                }
                match copy::apply(&open.copy, &open.draft) {
                    Ok(_) => {
                        open.last_lines = lines;
                        open.draft.discard();
                        let bytes = std::fs::read(&open.copy.file).unwrap_or_default();
                        if let Ok(save) = NativeSave::parse(&bytes) {
                            open.profile = Profile::read(&save);
                            open.problems = copy::check(&bytes);
                            open.save = save;
                        }
                        self.want = Some(Id::Section);
                        note(Some((Mark::Ok, words::t(words::SAVES_APPLY_BACKUP).into())))
                    }
                    Err(e) => note(Some((Mark::Error, e.to_string()))),
                }
            }
            Id::Undo => {
                let Some(open) = &mut self.open else { return note(None) };
                match copy::undo(&open.copy) {
                    Ok(_) => {
                        if let Ok(bytes) = std::fs::read(&open.copy.file)
                            && let Ok(save) = NativeSave::parse(&bytes)
                        {
                            open.profile = Profile::read(&save);
                            open.problems = copy::check(&bytes);
                            open.save = save;
                        }
                        self.want = Some(Id::Section);
                        note(Some((Mark::Ok, words::t(words::SAVES_UNDONE).into())))
                    }
                    Err(_) => note(Some((Mark::Warn, words::t(words::SAVES_NOTHING_TO_UNDO).into()))),
                }
            }
            Id::Edit(f) => match self.current(f) {
                Some((Value::B(b), _)) => note(self.set(f, Value::B(!b))),
                Some((v, _)) => Act::Text(match v {
                    Value::U(x) if matches!(f, Field::Part(..)) => format!("{x:#X}"),
                    Value::U(x) => x.to_string(),
                    Value::F(x) => format!("{x}"),
                    Value::B(_) => String::new(),
                }),
                None => note(None),
            },
            Id::Part(_) => Act::Text(String::new()),
            Id::Build(p) => note(self.build_act(p, chip)),
            Id::Locked(k) => match locked::find(k) {
                Some(l) => note(Some((Mark::Info, format!("{}: {}: {}", words::t(l.what), words::t(l.why.label()), words::t(l.text))))),
                None => note(None),
            },
            Id::PickSlot(p) => {
                let n = self.parts.as_ref().and_then(Option::as_ref).map_or(0, |c| c.slots(self.car_type(p)).len());
                if let Some(open) = &mut self.open
                    && n > 0
                {
                    let (si, _) = open.pick.get(&p).copied().unwrap_or((0, usize::MAX));
                    let si = if chip == 0 { (si + n - 1) % n } else { (si + 1) % n };
                    open.pick.insert(p, (si, usize::MAX));
                }
                note(None)
            }
            Id::PickPart(p) => {
                let Some((slot, list, i)) = self.picked(p) else { return note(Some((Mark::Warn, words::t(words::SAVES_NO_PART_TABLES).into()))) };
                let n = list.len().max(1);
                match chip {
                    0 | 1 => {
                        let i = if chip == 0 { (i + n - 1) % n } else { (i + 1) % n };
                        if let Some(open) = &mut self.open {
                            let si = open.pick.get(&p).map_or(0, |x| x.0);
                            open.pick.insert(p, (si, i));
                        }
                        note(None)
                    }
                    2 => match list.get(i) {
                        Some(e) => note(self.set(Field::Part(p, slot), Value::U(e.hash))),
                        None => note(None),
                    },
                    _ => match list.get(i).and_then(|e| self.owned_field(p, slot, e.hash)) {
                        Some(f) => {
                            let on = matches!(self.current(f), Some((Value::B(true), _)));
                            note(self.set(f, Value::B(!on)))
                        }
                        None => note(None),
                    },
                }
            }
        }
    }

    /// A typed value was kept.
    pub fn commit_text(&mut self, id: Id, text: &str) -> Option<(Mark, String)> {
        if let Some(p) = self.pending.take() {
            return self.finish(p, text.trim());
        }
        match id {
            Id::Edit(f) => match f.parse_value(text) {
                Ok(v) => self.set(f, v),
                Err(e) => Some((Mark::Error, format!("{}: {e}", label(f)))),
            },
            Id::Part(p) => {
                let Some((slot, value)) = text.split_once('=') else {
                    return Some((Mark::Error, words::t(words::SAVES_SET_PART_HINT).into()));
                };
                let parse = |s: &str| {
                    let s = s.trim();
                    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                        Some(h) => u32::from_str_radix(h, 16).ok(),
                        None => s.parse::<u32>().ok(),
                    }
                };
                let named = |k: u8| {
                    let cat = self.parts.as_ref().and_then(Option::as_ref)?;
                    cat.lookup(self.car_type(p), k, value).map(|e| e.hash)
                };
                match parse(slot) {
                    Some(k) if (k as usize) < ob_formats::formats::native_save::PART_SLOTS => match parse(value).or_else(|| named(k as u8)) {
                        Some(v) => self.set(Field::Part(p, k as u8), Value::U(v)),
                        None => Some((Mark::Error, words::t(words::SAVES_SET_PART_HINT).into())),
                    },
                    _ => Some((Mark::Error, words::t(words::SAVES_SET_PART_HINT).into())),
                }
            }
            _ => None,
        }
    }

    /// Wait for a typed text: the page opens its field with `seed`.
    fn ask(&mut self, p: Pending, seed: String) -> Act {
        self.pending = Some(p);
        Act::Text(seed)
    }

    /// The text for a manager action was typed.
    fn finish(&mut self, p: Pending, text: &str) -> Option<(Mark, String)> {
        let done = |r: anyhow::Result<String>| match r {
            Ok(m) => Some((Mark::Ok, m)),
            Err(e) => Some((Mark::Error, e.to_string())),
        };
        let r = match p {
            Pending::Duplicate(i) => {
                let c = self.copies.get(i)?.clone();
                done(copy::duplicate(&self.dir, &c, text).map(|n| format!("{}: {}", words::t(words::SAVES_DONE), n.name)))
            }
            Pending::Rename(i) => {
                let c = self.copies.get(i)?.clone();
                done(copy::rename(&self.dir, &c, text).map(|n| format!("{}: {}", words::t(words::SAVES_DONE), n.name)))
            }
            Pending::Export(i) => {
                let c = self.copies.get(i)?.clone();
                done(copy::export(&c, std::path::Path::new(text), &self.profiles).map(|f| format!("{}: {}", words::t(words::SAVES_WRITTEN_TO), f.display())))
            }
            Pending::SetMake => {
                let all = self.copies.clone();
                done(sets::make(&self.dir, text, &all).map(|s| format!("{}: {}", s.name, words::saves_members(s.members.len()))))
            }
            Pending::SetExport(i) => {
                let s = self.sets.get(i)?.clone();
                done(sets::export(&s, std::path::Path::new(text), &self.profiles).map(|f| format!("{}: {}", words::t(words::SAVES_WRITTEN_TO), words::saves_members(f.len()))))
            }
        };
        self.reload();
        r
    }

    /// The window gives the page the open mod's car builds, and the cars the installed packs add.
    pub fn feed_builds(
        &mut self,
        has_mod: bool, builds: Vec<ob_studio::builds::Listed>,
        packs_cars: Vec<ob_studio::cars::AddedCar>,
        reg: Option<std::sync::Arc<ob_studio::cars::PackRegistry>>,
    ) {
        self.has_mod = has_mod;
        self.build_reg = reg;
        self.builds = builds;
        self.packs_cars = packs_cars;
        let n = self.builds.len().max(1);
        for v in self.build_pick.values_mut() {
            *v = (*v).min(n - 1);
        }
    }

    pub fn builds(&self) -> &[ob_studio::builds::Listed] {
        &self.builds
    }

    /// The registry the builds are checked against: the game's own (the one the add-on loader reads, with the mod's
    /// cars and the packs switched on), or the stand-in with the installed packs' cars when the game's does not read.
    fn build_registry(&self) -> Box<dyn ob_studio::cars::CarRegistry> {
        if let Some(real) = &self.build_reg {
            return Box::new(super::cars::RcReg(real.clone(), vec![]));
        }
        let names = self.parts.as_ref().and_then(Option::as_ref).map(Catalogue::type_names).unwrap_or_default();
        let mut r = ob_studio::cars::StubRegistry::new(names, ob_studio::cars::Added::default());
        r.others = self.packs_cars.clone();
        Box::new(r)
    }

    /// A build row's chip: step through the mod's builds, put the shown one in the draft, or keep the car as a build.
    fn build_act(&mut self, p: Place, chip: usize) -> Option<(Mark, String)> {
        use ob_studio::builds as b;
        let len = self.builds.len();
        let at = self.build_pick.get(&p).copied().unwrap_or(0).min(len.saturating_sub(1));
        match chip {
            0 | 1 => {
                if len > 0 {
                    self.build_pick.insert(p, if chip == 0 { (at + len - 1) % len } else { (at + 1) % len });
                }
                None
            }
            2 => {
                let Some((_, shown)) = self.builds.get(at).cloned() else { return Some((Mark::Warn, words::t(words::BUILD_NONE).into())) };
                let build = match shown {
                    Ok(x) => x,
                    Err(e) => return Some((Mark::Error, e)),
                };
                self.part_tables();
                let reg = self.build_registry();
                let st = b::status(&build, &*reg);
                if !st.is_ready() {
                    return Some((Mark::Error, format!("{}: {}", build.name, st.text())));
                }
                let cat = self.parts.as_ref().and_then(Option::as_ref)?;
                let open = self.open.as_mut()?;
                let plan = match b::plan(&open.save, p, &build, cat, &*reg) {
                    Ok(x) => x,
                    Err(e) => return Some((Mark::Error, e.to_string())),
                };
                let n = plan.draft.changes.len();
                // The build replaces what the draft already says about this car's parts and upgrade state.
                if !plan.second_step {
                    open.draft.changes.retain(|c| !matches!(c.field, Field::Part(q, _) | Field::Upgrade(q, _) if q == p));
                    open.draft.added.retain(|a| Place::Career(a.slot) != p);
                }
                for c in plan.draft.changes.iter() {
                    if let Err(e) = open.draft.set_checked(&open.save, *c, Some(cat)) {
                        return Some((Mark::Error, e.to_string()));
                    }
                }
                for a in &plan.draft.added {
                    open.draft.added.retain(|x| x.slot != a.slot);
                    open.draft.added.push(a.clone());
                }
                let mut msg = words::build_put(&build.name, n);
                if plan.second_step {
                    msg = format!("{msg} · {}", words::t(words::BUILD_SECOND_STEP));
                }
                if !plan.draft.added.is_empty() {
                    msg = format!("{msg} · {}", words::t(words::BUILD_ADDED));
                }
                if !plan.skipped.is_empty() {
                    msg = format!("{msg} · {}", plan.skipped.join("; "));
                }
                Some((if plan.skipped.is_empty() { Mark::Ok } else { Mark::Warn }, msg))
            }
            _ => {
                self.part_tables();
                let cat = self.parts.as_ref().and_then(Option::as_ref)?;
                let open = self.open.as_ref()?;
                let car = cat.car(self.car_type(p)).unwrap_or("car").to_string();
                let name = format!("{car} {}", place_name(p));
                match b::capture(&open.save, p, cat, &name) {
                    Ok(x) => {
                        self.keep = Some(x);
                        Some((Mark::Ok, words::build_kept(&name)))
                    }
                    Err(e) => Some((Mark::Error, e.to_string())),
                }
            }
        }
    }

    fn close(&mut self, force: bool) -> bool {
        match &mut self.open {
            Some(o) if !o.draft.is_empty() && !force && !o.confirm_close => {
                o.confirm_close = true;
                false
            }
            Some(_) => {
                self.open = None;
                true
            }
            None => true,
        }
    }

    /// Esc: Some(note) when the page took it (a copy was open); Esc with a draft asks once.
    pub fn back(&mut self) -> Option<Option<(Mark, String)>> {
        self.open.as_ref()?;
        if self.close(false) {
            Some(None)
        } else {
            Some(Some((Mark::Warn, words::t(words::SAVES_ESC_AGAIN).into())))
        }
    }

    // --- Items -----------------------------------------------------------------------------------------------

    fn row(&self, id: Id, mark: Mark, name: String, value: String, tag: Option<String>) -> Item {
        Item::Row { line: Some(Line::Save(id)), mark, name, value, tag }
    }

    fn text(text: impl Into<String>, dim: bool, mark: Option<Mark>) -> Item {
        Item::Text { text: text.into(), dim, mark }
    }

    fn edit_row(&self, f: Field) -> Item {
        let (v, changed) = self.current(f).unwrap_or((Value::U(0), false));
        let mut value = shown(f, v);
        if changed {
            let was = self.open.as_ref().map(|o| shown(f, f.read(&o.save))).unwrap_or_default();
            value = format!("{value}  ←  {was}");
        }
        self.row(Id::Edit(f), if changed { Mark::Warn } else { Mark::Info }, label(f), value, (!f.verified()).then(tag).flatten())
    }

    /// What the page draws.
    pub fn items(&self) -> Vec<Item> {
        let t = words::t;
        let mut v = vec![Self::text(t(words::SAVES_NOTE), true, None)];
        let Some(open) = &self.open else {
            v.push(Item::Head(t(words::SAVES_PROFILES).into()));
            if self.origins.is_empty() {
                v.push(Self::text(t(words::SAVES_NO_PROFILES), true, None));
            }
            for (i, o) in self.origins.iter().enumerate() {
                let sum = self.summaries.get(&o.file).map(|s| s.2.clone()).unwrap_or_default();
                v.push(self.row(Id::Profile(i), Mark::Info, o.name.clone(), sum, None));
                v.push(Item::Chips(Line::Save(Id::Profile(i))));
            }
            v.push(Item::Head(t(words::SAVES_COPIES).into()));
            if self.copies.is_empty() {
                v.push(Self::text(t(words::SAVES_NO_COPIES), true, None));
            }
            for (i, c) in self.copies.iter().enumerate() {
                let sum = std::fs::read(&c.file)
                    .ok()
                    .and_then(|b| NativeSave::parse(&b).ok())
                    .map(|s| {
                        let p = Profile::read(&s);
                        format!("{} · {}", shown(Field::Stage, Value::U(p.stage)), money(p.cash))
                    })
                    .unwrap_or_default();
                v.push(self.row(Id::Copy(i), Mark::Ok, c.name.clone(), sum, None));
                v.push(Item::Chips(Line::Save(Id::Copy(i))));
            }
            v.push(Self::text(t(words::SAVES_LAUNCHER_NOTE), true, None));
            v.push(Item::Head(t(words::SAVES_SETS).into()));
            v.push(Self::text(t(words::SAVES_SET_NOTE), true, None));
            v.push(self.row(Id::SetMake, Mark::Info, t(words::SAVES_KEEP_SET).into(), t(words::SAVES_SET_NAME_HINT).into(), None));
            if self.sets.is_empty() {
                v.push(Self::text(t(words::SAVES_NO_SETS), true, None));
            }
            for (i, set) in self.sets.iter().enumerate() {
                v.push(self.row(Id::Set(i), Mark::Ok, set.name.clone(), set.members.join(" · "), None));
                v.push(Item::Chips(Line::Save(Id::Set(i))));
            }
            return v;
        };
        v.push(self.row(Id::Header, Mark::Ok, t(words::SAVES_COPY_OF).into(), open.profile.name.clone(), None));
        v.push(Item::Chips(Line::Save(Id::Header)));
        v.push(Self::text(t(words::SAVES_COPY_NOTE), true, None));
        if open.problems.is_empty() {
            v.push(Self::text(t(words::SAVES_CHECK_OK), false, Some(Mark::Ok)));
        }
        for p in &open.problems {
            v.push(Self::text(problem_text(p), false, Some(if p.error { Mark::Error } else { Mark::Warn })));
        }
        v.push(self.row(Id::Section, Mark::Info, t(words::SHOW).into(), String::new(), None));
        v.push(Item::Chips(Line::Save(Id::Section)));
        if !open.draft.is_empty() {
            v.push(self.row(Id::Draft, Mark::Warn, t(words::SAVES_DRAFT).into(), words::saves_draft_count(open.draft.changes.len()), None));
            v.push(Item::Chips(Line::Save(Id::Draft)));
            for l in summary_lines(open, self.parts.as_ref().and_then(Option::as_ref), self.names.as_ref()) {
                v.push(Self::text(l, false, Some(Mark::Warn)));
            }
            let risks = risk_lines(open);
            if !risks.is_empty() {
                v.push(Self::text(t(words::SAVES_RISK_HEAD), false, Some(Mark::Error)));
                for r in risks {
                    v.push(Self::text(r, false, Some(Mark::Error)));
                }
            }
        } else if !open.copy.backups().is_empty() {
            v.push(self.row(Id::Undo, Mark::Info, t(words::SAVES_LAST_APPLY).into(), words::saves_backups(open.copy.backups().len()), None));
            v.push(Item::Chips(Line::Save(Id::Undo)));
            for l in &open.last_lines {
                v.push(Self::text(l.clone(), false, Some(Mark::Ok)));
            }
        }
        v.push(Self::text(t(words::SAVES_ENTER_TO_TYPE), true, None));
        match self.section {
            Section::Career => self.career(open, &mut v),
            Section::Cars => self.cars(open, &mut v),
            Section::Unlocks => self.unlocks(open, &mut v),
            Section::Stats => self.stats(open, &mut v),
            Section::Settings => self.settings(open, &mut v),
            Section::Compare => self.compare(open, &mut v),
        }
        v
    }

    /// The read-only fields of a part, by key.
    fn locked_keys(section: Section) -> &'static [&'static str] {
        match section {
            Section::Career => &["stage.wins", "stage.covers"],
            Section::Unlocks => &["visits.reached", "visits.state", "visits.padding", "stage.pointers", "legend", "cash.pickups", "inbox", "intro"],
            Section::Cars => &["slot.N.brands", "car.performance", "paint.ownership", "garage.ranked"],
            _ => &[],
        }
    }

    /// The read-only fields of `keys` (ob_studio::saves::locked) with why each one is locked: a head, then per field
    /// its name and reason.
    fn locked(&self, keys: &[&str], v: &mut Vec<Item>) {
        let t = words::t;
        v.push(Item::Head(t(words::MODE_READ_ONLY).into()));
        v.push(Self::text(t(words::SAVES_READ_ONLY_NOTE), true, None));
        for l in keys.iter().filter_map(|k| locked::find(k)) {
            v.push(self.row(Id::Locked(l.key), Mark::Info, t(l.what).into(), t(l.why.label()).into(), None));
            v.push(Self::text(t(l.text), true, None));
        }
    }

    fn compare(&self, open: &Open, v: &mut Vec<Item>) {
        let t = words::t;
        v.push(self.row(Id::Against, Mark::Info, t(words::BENCH_COMPARE_WITH).into(), String::new(), None));
        v.push(Item::Chips(Line::Save(Id::Against)));
        let mut label = String::new();
        let other = match self.against {
            Against::Profile => open.copy.origin().and_then(|p| std::fs::read(p).ok()).and_then(|b| NativeSave::parse(&b).ok()),
            Against::Backup => open.copy.backups().pop().and_then(|p| std::fs::read(p).ok()).and_then(|b| NativeSave::parse(&b).ok()),
            Against::Other => {
                let all = self.others();
                if let Some(spec) = all.get(self.other.min(all.len().saturating_sub(1))) {
                    v.push(self.row(Id::CompareWith, Mark::Info, t(words::SAVES_COMPARE_OTHER).into(), format!("{} · {}/{}", Self::other_label(spec), self.other.min(all.len() - 1) + 1, all.len()), None));
                    v.push(Item::Chips(Line::Save(Id::CompareWith)));
                    label = format!("{} → {}", t(words::SAVES_THIS_COPY), Self::other_label(spec));
                    copy::read_side(&self.dir, &self.profiles, spec).ok().map(|x| x.1)
                } else {
                    v.push(Self::text(t(words::SAVES_NO_OTHERS), false, Some(Mark::Warn)));
                    return;
                }
            }
        };
        let Some(other) = other else {
            let w = match self.against {
                Against::Profile => words::SAVES_NO_ORIGIN,
                Against::Backup => words::SAVES_NO_BACKUP,
                Against::Other => words::SAVES_OTHER_UNREADABLE,
            };
            v.push(Self::text(t(w), false, Some(Mark::Warn)));
            return;
        };
        // The copy is the "before" against the profile (what the profile became since), the earlier state the
        // "before" against the copy (what the last apply changed).
        let (a, b, head) = match self.against {
            Against::Profile => (&open.save, &other, words::SAVES_COPY_TO_PROFILE),
            Against::Backup => (&other, &open.save, words::SAVES_BACKUP_TO_COPY),
            Against::Other => (&open.save, &other, words::SAVES_COPY_TO_PROFILE),
        };
        v.push(Self::text(if label.is_empty() { t(head).to_string() } else { label }, true, None));
        let c = compare(a, b);
        if c.same() {
            v.push(Self::text(t(words::SAVES_NO_DIFF), false, Some(Mark::Ok)));
            return;
        }
        for d in &c.diffs {
            let cat = self.parts.as_ref().and_then(Option::as_ref);
            let named = |x: Value| part_shown(d.field, x, &open.save, cat, self.names.as_ref());
            v.push(Self::text(format!("{}: {} → {}", part_label(d.field, &open.save, cat), named(d.before), named(d.after)), false, Some(Mark::Info)));
        }
        for (p, x, y) in &c.car_changes {
            let name = |h: u32| self.names.as_ref().and_then(|n| n.get(&h)).cloned().unwrap_or_else(|| format!("{h:#010X}"));
            v.push(Self::text(format!("{} · {}: {} → {}", place_name(*p), t(words::SAVES_CAR_CHANGED), name(*x), name(*y)), false, Some(Mark::Info)));
        }
        if c.unnamed() {
            v.push(Self::text(t(words::SAVES_ONLY_UNNAMED), true, None));
        }
        v.push(Self::text(words::saves_bytes(c.bytes), true, None));
    }

    fn career(&self, open: &Open, v: &mut Vec<Item>) {
        let t = words::t;
        let p = &open.profile;
        v.push(self.edit_row(Field::Stage));
        v.push(self.edit_row(Field::Cash));
        v.push(self.edit_row(Field::RacesEntered));
        let yes = |b: bool| t(if b { words::YES } else { words::NO });
        v.push(Self::text(format!("{}: {}", t(words::SAVES_CAREER_UNDER_WAY), yes(p.career_under_way)), true, None));
        v.push(Self::text(format!("{}: {}", t(words::SAVES_ON_ITS_OWN_CAR), yes(p.has_own_car)), true, None));
        v.push(Item::Head(t(words::SAVES_UNLOCKS).into()));
        v.push(Self::text(
            format!("{}: {}", t(words::SAVES_COMPLETED), words::saves_stages_done(p.stages_done())),
            true,
            None,
        ));
        for g in p.stages.iter().filter(|g| g.normal_wins + g.sponsor_wins + g.url_wins > 0 || g.completed) {
            let name = if g.index == 0 { t(words::SAVES_PROLOGUE).to_string() } else { words::saves_stage(u32::from(g.index)) };
            let mark = if g.completed { Mark::Ok } else { Mark::Info };
            v.push(Self::text(format!("{name} · {}", words::saves_wins(g.normal_wins, g.sponsor_wins, g.url_wins)), true, Some(mark)));
        }
        self.locked(Self::locked_keys(Section::Career), v);
    }

    fn cars(&self, open: &Open, v: &mut Vec<Item>) {
        let t = words::t;
        let p = &open.profile;
        v.push(Self::text(t(words::SAVES_EXPERIMENTAL_NOTE), true, Some(Mark::Warn)));
        let tables = self.parts.as_ref().is_some_and(Option::is_some);
        v.push(Self::text(t(if tables { words::SAVES_PARTS_NOTE } else { words::SAVES_NO_PART_TABLES }), true, Some(Mark::Info)));
        v.push(self.row(Id::PartsShown, Mark::Info, t(words::SAVES_PARTS_SHOWN).into(), String::new(), None));
        v.push(Item::Chips(Line::Save(Id::PartsShown)));
        let cars: Vec<&Car> = p.used_cars().collect();
        if cars.is_empty() {
            v.push(Self::text(t(words::SAVES_NO_CARS), true, None));
        }
        let names = self.names.as_ref();
        if names.is_some_and(|n| n.is_empty()) && !cars.is_empty() {
            v.push(Self::text(t(words::SAVES_NO_GAME), true, None));
        }
        for c in cars {
            let name = names.and_then(|n| n.get(&c.type_hash)).cloned().unwrap_or_else(|| format!("{:#010X}", c.type_hash));
            let mut head = format!("{name} · {}", words::saves_parts(c.parts.len()));
            if c.fitted > 0 {
                head.push_str(&format!(" · {}", words::saves_performance(c.fitted)));
            }
            v.push(Item::Row { line: None, mark: Mark::Info, name: place_name(c.place), value: head, tag: None });
            self.car_lines(c, v);
            if let Place::Career(n) = c.place {
                v.push(self.edit_row(Field::Locked(n)));
                v.push(self.edit_row(Field::Spent(n)));
                if let (Some(i), Some(list)) = (self.picked_car(n), self.car_list()) {
                    let own = match self.current(Field::Car(n)) {
                        Some((Value::U(x), _)) => x,
                        _ => 0,
                    };
                    let changed = open.draft.value_of(Field::Car(n)).is_some();
                    let (h, ty) = &list[i];
                    let mut value = format!("{} · {}/{}", self.car_name(*h, ty), i + 1, list.len());
                    if *h == own {
                        value.push_str(&format!(" · {}", t(if changed { words::SAVES_IN_DRAFT } else { words::SAVES_HOLDS_NOW })));
                    }
                    v.push(self.row(Id::PickCar(n), if changed { Mark::Warn } else { Mark::Info }, t(words::SAVES_CAR_PICK).into(), value, (!Field::Car(n).verified()).then(tag).flatten()));
                    v.push(Item::Chips(Line::Save(Id::PickCar(n))));
                    if changed {
                        v.push(Self::text(t(words::SAVES_CAR_NOTE), true, Some(Mark::Info)));
                    }
                }
            }
            if let Some((slot, list, i)) = self.picked(c.place) {
                let fitted = match self.current(Field::Part(c.place, slot)) {
                    Some((Value::U(x), _)) => x,
                    _ => 0,
                };
                let now = list.iter().find(|e| e.hash == fitted).map_or_else(|| t(words::SAVES_NONE).to_string(), |e| e.name.clone());
                v.push(self.row(Id::PickSlot(c.place), Mark::Info, t(words::SAVES_PART_SLOT).into(), format!("{} · {now} · {}", parts::slot_name(slot), words::saves_parts(list.len())), None));
                v.push(Item::Chips(Line::Save(Id::PickSlot(c.place))));
                if let Some(e) = list.get(i) {
                    let mut value = format!("{} · {}/{} · L{}", e.name, i + 1, list.len(), e.level);
                    let changed = open.draft.value_of(Field::Part(c.place, slot)) == Some(Value::U(e.hash));
                    if e.hash == fitted {
                        value.push_str(&format!(" · {}", t(words::SAVES_FITTED)));
                    }
                    let mut owned_changed = false;
                    if let Some(f) = self.owned_field(c.place, slot, e.hash) {
                        let (on, ch) = match self.current(f) {
                            Some((Value::B(b), ch)) => (b, ch),
                            _ => (false, false),
                        };
                        owned_changed = ch;
                        value.push_str(&format!(" · {}", t(if on { words::SAVES_OWNED } else { words::SAVES_NOT_OWNED })));
                    }
                    let mark = if changed || owned_changed { Mark::Warn } else { Mark::Info };
                    v.push(self.row(Id::PickPart(c.place), mark, t(words::SAVES_PART).into(), value, None));
                    v.push(Item::Chips(Line::Save(Id::PickPart(c.place))));
                }
            }
            let pending = open.draft.changes.iter().filter(|x| matches!(x.field, Field::Part(q, _) if q == c.place)).count();
            v.push(self.row(
                Id::Part(c.place),
                if pending > 0 { Mark::Warn } else { Mark::Info },
                t(words::SAVES_SET_PART).into(),
                if pending > 0 { words::saves_draft_count(pending) } else { t(words::SAVES_SET_PART_HINT).into() },
                None,
            ));
            if self.has_mod {
                let at = self.build_pick.get(&c.place).copied().unwrap_or(0).min(self.builds.len().saturating_sub(1));
                // The row's value stays short; what is wrong with the build is a line of its own that wraps.
                let (value, why) = match self.builds.get(at) {
                    None => (t(words::BUILD_NONE).to_string(), None),
                    Some((_, Err(e))) => (self.builds[at].0.to_string(), Some(e.to_string())),
                    Some((_, Ok(b))) => {
                        let st = ob_studio::builds::status(b, &*self.build_registry());
                        (format!("{} · {} · {}/{}", b.name, b.car, at + 1, self.builds.len()), (!st.is_ready()).then(|| st.text()))
                    }
                };
                v.push(self.row(Id::Build(c.place), Mark::Info, t(words::BUILD_ROW).into(), value, tag()));
                if let Some(why) = why {
                    v.push(Self::text(why, true, Some(Mark::Warn)));
                }
                v.push(Item::Chips(Line::Save(Id::Build(c.place))));
            }
        }
        self.locked(Self::locked_keys(Section::Cars), v);
    }

    /// A car's paint, vinyls, owned count and parts as the Parts shown row asks: by the game's names (the slot's
    /// and the part's), or the record's raw values; without the game's part tables the raw values only.
    fn car_lines(&self, c: &Car, v: &mut Vec<Item>) {
        let t = words::t;
        let cat = self.parts.as_ref().and_then(Option::as_ref).filter(|cat| cat.car(c.type_hash).is_some());
        let raw = self.parts_shown == PartsShown::Raw || cat.is_none();
        let name = |k: u8, x: u32| -> String {
            match cat.filter(|_| !raw).and_then(|cat| cat.find(c.type_hash, k, x)) {
                Some(e) => e.name,
                None => format!("{x:#X}"),
            }
        };
        let paint = if c.paint == 0 { t(words::SAVES_NONE).to_string() } else { name(0x3F, c.paint) };
        let mut line = format!("{}: {paint}", t(words::SAVES_PAINT));
        let vinyls: Vec<String> = c.vinyls.iter().enumerate().filter(|(_, x)| **x != 0).map(|(i, &x)| name(0x40 + i as u8, x)).collect();
        if !vinyls.is_empty() {
            line.push_str(&format!(" · {}: {}", t(words::SAVES_VINYLS), vinyls.join(", ")));
        }
        if let Some(o) = c.owned {
            line.push_str(&format!(" · {}", words::saves_owned(o)));
        }
        v.push(Self::text(line, true, None));
        if raw {
            let listed: Vec<String> = c.parts.iter().map(|(k, x)| format!("{k:#04X}={x:#X}")).collect();
            if !listed.is_empty() {
                v.push(Self::text(listed.join(" · "), true, None));
            }
            return;
        }
        let Some(cat) = cat else { return };
        // Paint and the vinyls are on the line above; the colours belong to the vinyls.
        let body = |k: u8| !matches!(k, 0x3F..=0x43 | 0x4D..=0x5C);
        let mut stock = 0;
        let listed: Vec<String> = c
            .parts
            .iter()
            .filter(|(k, _)| body(*k))
            .filter(|&&(k, x)| {
                let is_stock = cat.stock(c.type_hash, k).is_some_and(|e| e.hash == x);
                if is_stock {
                    stock += 1;
                }
                self.parts_shown == PartsShown::All || !is_stock
            })
            .map(|&(k, x)| format!("{}: {}", parts::slot_name(k), name(k, x)))
            .collect();
        if listed.is_empty() {
            v.push(Self::text(t(words::SAVES_ALL_STOCK), true, None));
        } else {
            v.push(Self::text(listed.join(" · "), true, None));
        }
        if self.parts_shown == PartsShown::Changed && stock > 0 && !listed.is_empty() {
            v.push(Self::text(words::saves_stock_parts(stock), true, None));
        }
    }

    fn unlocks(&self, open: &Open, v: &mut Vec<Item>) {
        let t = words::t;
        let u = &open.profile.unlocks;
        for g in &open.profile.stages {
            v.push(self.edit_row(Field::Completed(g.index)));
            v.push(Self::text(words::saves_wins(g.normal_wins, g.sponsor_wins, g.url_wins), true, None));
        }
        let visits: Vec<String> = u.visits.iter().map(|(s, n)| format!("{s}: {n}")).collect();
        v.push(Self::text(format!("{}: {} ({})", t(words::SAVES_VISITS), u.visited, visits.join(" · ")), true, None));
        v.push(Self::text(format!("{}: {} of 256", t(words::SAVES_CASH_PICKUPS), u.cash_pickups), true, None));
        v.push(Self::text(format!("{}: {} of 16", t(words::SAVES_LEGEND), u.legend_shown), true, None));
        v.push(Self::text(format!("{}: {} · {}", t(words::SAVES_INBOX), u.inbox, u.unread), true, None));
        let yes = |b: bool| t(if b { words::IN_GAME_ON_SHORT } else { words::OFF });
        v.push(Self::text(format!("{}: {} · {}", t(words::SAVES_INTRO), yes(u.intro_closed), yes(u.intro_races)), true, None));
        self.locked(Self::locked_keys(Section::Unlocks), v);
    }

    fn stats(&self, open: &Open, v: &mut Vec<Item>) {
        let t = words::t;
        let s = &open.profile.stats;
        v.push(Self::text(t(words::SAVES_EXPERIMENTAL_NOTE), true, Some(Mark::Warn)));
        v.push(self.edit_row(Field::DriveTime));
        for g in &open.profile.stages {
            v.push(self.edit_row(Field::Reputation(g.index)));
            v.push(self.edit_row(Field::Outruns(g.index)));
        }
        v.push(Self::text(format!("{}: {}", t(words::SAVES_TOTAL_REPUTATION), (s.reputation * 100.0).round() / 100.0), true, None));
        v.push(Self::text(format!("{}: {}", t(words::SAVES_RECORDS), s.records), true, None));
        v.push(Self::text(format!("{}: {}", t(words::SAVES_RACES_COUNTED), s.races_counted), true, None));
        v.push(Self::text(format!("{}: {}", t(words::SAVES_FIRSTS), s.firsts), true, None));
    }

    fn settings(&self, open: &Open, v: &mut Vec<Item>) {
        let t = words::t;
        let s = &open.profile.settings;
        v.push(Self::text(t(words::SAVES_EXPERIMENTAL_NOTE), true, Some(Mark::Warn)));
        v.extend([Field::Difficulty, Field::Autosave, Field::SavePrompts].map(|f| self.edit_row(f)));
        v.extend((0..7).map(|n| self.edit_row(Field::Volume(n))));
        let on = |b: bool| t(if b { words::IN_GAME_ON_SHORT } else { words::OFF });
        v.push(Self::text(format!("{}: {}", t(words::SAVES_METRIC), on(s.metric)), true, None));
        v.push(Self::text(format!("{}: {}", t(words::SAVES_AUDIO_MODE), s.audio_mode), true, None));
        v.push(Self::text(format!("{}: {}", t(words::SAVES_TRAX_RANDOM), on(s.trax_random)), true, None));
    }
}

impl Default for State {
    fn default() -> State {
        State::new()
    }
}
