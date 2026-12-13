//! Edits of a profile save as a draft: each change names one field and a value, the draft is shown as a summary
//! (before and after), and applying it writes the changed bytes into a copy of the save (`super::copy`).
//!
//! A field is **verified** when its place in the payload and its meaning were traced in the original and an edited
//! copy loaded in the original under Wine with the value (docs/formats/saves-options.md, "Known fields"): the bank,
//! the stage, a stage's completed latch, a slot's locked flag, the car in a career slot, a car's part in a part slot (a part the game's reader
//! finds for that car, checked against the game's part tables, [`super::parts`]) and a career car's owned-part bits.
//! The others are **experimental**: they are written where the file format puts them and the game loads them as
//! written, but what the game does with them is only partly traced. The window labels those; the command line
//! says so too.

use anyhow::{Result, bail, ensure};
use ob_formats::formats::native_save as ns;
use ob_formats::formats::native_save::NativeSave;
use ob_menus::frontend::career::NewCar;

use super::parts::Catalogue;
use super::view::{Place, money, stage_label};

/// The most money an edit writes: the game's bank is a signed 32-bit number and shows nine digits.
pub const MAX_CASH: u32 = 999_999_999;
/// The most a count (races, outruns) takes.
pub const MAX_COUNT: u32 = 1_000_000;

/// The dwords of a car record's upgrade state (0x94 bytes at `REC_UPGRADE`).
pub const UPGRADE_DWORDS: usize = 0x94 / 4;

/// The length of a career slot's saved extra block that holds the owned-part sets and the brand list.
const OWNED_LEN: usize = 0x3C0;

/// Whether byte `at` of the extra block is in one of the owned-part bit sets (not the money spent or the brands).
fn owned_byte(at: usize) -> bool {
    ns::OWNED_REMAP.iter().any(|&(m, len, f)| !matches!(m, 0x3BC | 0x2AC) && (f..f + len).contains(&at))
}

/// One field of a save an edit can set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    /// The bank.
    Cash,
    /// The career's current stage, 0 to 6.
    Stage,
    /// Stage record `n` (0 to 7): its completed latch.
    Completed(u8),
    /// Career slot `n` (0 to 4): the locked flag.
    Locked(u8),
    /// A car's part in part slot `k`: the part's hash (part +0x00), which the game's reader looks up among the
    /// car's parts for the slot (0 leaves the slot empty).
    Part(Place, u8),
    /// Career slot `n`: one owned-part bit of the slot's saved extra block, as (byte offset, mask); the bit a part
    /// sets when bought ([`Catalogue::owned_bit`]). Every part sharing the bit is owned with it.
    Owned(u8, u16, u8),
    /// Career slot `n`: the car it holds, as a car type's bin hash. Changing it is what the car lot's trade-in does
    /// (0x534960): the slot's owned parts, performance bits, brands and money spent are cleared, and the car is
    /// rebuilt as the stock car of the new type (0x516B90), so every part slot holds its stock part.
    Car(u8),
    /// Career slot `n`: the money spent on the car.
    Spent(u8),
    /// A car's upgrade state (the ten category levels, the performance-unique flags, the fitted performance parts),
    /// dword `k` of its [`UPGRADE_DWORDS`]. Only a car build writes it (experimental: the game reads it as written,
    /// the shops that write it with prices and brands were not traced).
    Upgrade(Place, u8),
    /// Races entered.
    RacesEntered,
    /// Free-roam driving time in seconds (-1 in a new career).
    DriveTime,
    /// Stage record `n`: reputation.
    Reputation(u8),
    /// Stage record `n`: outruns won.
    Outruns(u8),
    /// 0 Easy, 1 Normal, 2 Hard.
    Difficulty,
    Autosave,
    SavePrompts,
    /// Volume `n` of the seven.
    Volume(u8),
}

/// A value of a field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    U(u32),
    F(f32),
    B(bool),
}

/// One change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub field: Field,
    pub value: Value,
}

fn place_dot(p: Place) -> String {
    p.key().replace(' ', ".")
}

impl Field {
    /// Its name on the command line and in the edit files: `cash`, `stage`, `record.3.completed`, `slot.1.locked`,
    /// `part.career.1.0x3F`, `slot.1.spent`, `races`, `drive-time`, `record.3.reputation`, `record.3.outruns`,
    /// `difficulty`, `autosave`, `save-prompts`, `volume.2` (records, slots, places and volumes count from 1).
    pub fn key(self) -> String {
        match self {
            Field::Cash => "cash".into(),
            Field::Stage => "stage".into(),
            Field::Completed(n) => format!("record.{}.completed", n + 1),
            Field::Locked(n) => format!("slot.{}.locked", n + 1),
            Field::Part(p, k) => format!("part.{}.{k:#04X}", place_dot(p)),
            Field::Owned(n, at, mask) => format!("slot.{}.owned.{at:#X}.{mask:#04X}", n + 1),
            Field::Car(n) => format!("slot.{}.car", n + 1),
            Field::Spent(n) => format!("slot.{}.spent", n + 1),
            Field::Upgrade(p, k) => format!("upgrade.{}.{k}", place_dot(p)),
            Field::RacesEntered => "races".into(),
            Field::DriveTime => "drive-time".into(),
            Field::Reputation(n) => format!("record.{}.reputation", n + 1),
            Field::Outruns(n) => format!("record.{}.outruns", n + 1),
            Field::Difficulty => "difficulty".into(),
            Field::Autosave => "autosave".into(),
            Field::SavePrompts => "save-prompts".into(),
            Field::Volume(n) => format!("volume.{}", n + 1),
        }
    }

    pub fn parse(s: &str) -> Result<Field> {
        let bad = || anyhow::anyhow!("no field `{s}` (see `saves fields`)");
        let n1 = |t: &str, max: usize| -> Result<u8> {
            let n: usize = t.parse().map_err(|_| bad())?;
            ensure!((1..=max).contains(&n), "`{s}`: {t} is not 1 to {max}");
            Ok((n - 1) as u8)
        };
        let parts: Vec<&str> = s.split('.').collect();
        Ok(match parts.as_slice() {
            ["cash"] => Field::Cash,
            ["stage"] => Field::Stage,
            ["races"] => Field::RacesEntered,
            ["drive-time"] => Field::DriveTime,
            ["difficulty"] => Field::Difficulty,
            ["autosave"] => Field::Autosave,
            ["save-prompts"] => Field::SavePrompts,
            ["volume", n] => Field::Volume(n1(n, 7)?),
            ["slot", n, "locked"] => Field::Locked(n1(n, 5)?),
            ["slot", n, "car"] => Field::Car(n1(n, 5)?),
            ["slot", n, "spent"] => Field::Spent(n1(n, 5)?),
            ["slot", n, "owned", at, mask] => {
                let hex = |t: &str| t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).and_then(|h| u32::from_str_radix(h, 16).ok());
                let (Some(at), Some(mask)) = (hex(at), hex(mask)) else { return Err(bad()) };
                ensure!((at as usize) < OWNED_LEN && mask.count_ones() == 1 && mask < 0x100, "`{s}`: not a bit of the owned-part sets");
                ensure!(owned_byte(at as usize), "`{s}`: byte {at:#X} is not in an owned-part set");
                Field::Owned(n1(n, 5)?, at as u16, mask as u8)
            }
            ["record", n, what] => {
                let n = n1(n, ns::STAGE_COUNT)?;
                match *what {
                    "completed" => Field::Completed(n),
                    "reputation" => Field::Reputation(n),
                    "outruns" => Field::Outruns(n),
                    _ => return Err(bad()),
                }
            }
            ["upgrade", kind, n, k] => {
                let place = Place::parse(&format!("{kind} {n}")).ok_or_else(bad)?;
                let k: usize = k.parse().map_err(|_| bad())?;
                ensure!(k < UPGRADE_DWORDS, "`{s}`: the upgrade state has {UPGRADE_DWORDS} dwords, 0 to {}", UPGRADE_DWORDS - 1);
                Field::Upgrade(place, k as u8)
            }
            ["part", kind, n, slot] => {
                let place = Place::parse(&format!("{kind} {n}")).ok_or_else(bad)?;
                let slot = slot.strip_prefix("0x").or_else(|| slot.strip_prefix("0X"));
                let k = match slot {
                    Some(h) => u8::from_str_radix(h, 16).map_err(|_| bad())?,
                    None => parts[3].parse().map_err(|_| bad())?,
                };
                ensure!(usize::from(k) < ns::PART_SLOTS, "`{s}`: part slots are 0 to {:#X}", ns::PART_SLOTS - 1);
                Field::Part(place, k)
            }
            _ => return Err(bad()),
        })
    }

    /// Whether the field was traced (see the module's note); the others are written as **experimental**.
    pub fn verified(self) -> bool {
        matches!(self, Field::Cash | Field::Stage | Field::Completed(_) | Field::Locked(_) | Field::Part(..) | Field::Owned(..) | Field::Car(_))
    }

    /// Whether writing the field needs the game's part tables (a part is checked against them).
    pub fn needs_parts(self) -> bool {
        matches!(self, Field::Part(..) | Field::Owned(..) | Field::Car(_))
    }

    /// The fields of the save to list on the command line (`saves fields`): key pattern, meaning, verified.
    pub fn catalogue() -> Vec<(&'static str, &'static str, bool)> {
        vec![
            ("cash", "the bank, 0 to 999,999,999", true),
            ("stage", "the career's stage, 0 (prologue) to 6 (career complete)", true),
            ("record.N.completed", "stage record N (1 to 8): completed, on or off", true),
            ("slot.N.locked", "career slot N (1 to 5): locked, on or off", true),
            ("part.PLACE.N.SLOT", "a car's part in a part slot (PLACE: career, mycar, ranked): a part the car takes there, by name or hash (`saves parts`)", true),
            ("slot.N.own.SLOT.PART", "career slot N: part PART of part slot SLOT owned (bought), on or off; parts sharing its bit go with it", true),
            ("slot.N.car", "career slot N (1 to 5): the car it holds, by type name or hash (`saves cars`); stock parts, owned parts cleared as the car lot's trade-in does", true),
            ("upgrade.PLACE.N.K", "a car's upgrade state, dword K (0 to 36): the levels, flags and fitted performance parts a car build carries", false),
            ("slot.N.spent", "career slot N: money spent on the car", false),
            ("races", "races entered", false),
            ("drive-time", "free-roam driving time in seconds, -1 for none", false),
            ("record.N.reputation", "stage record N: reputation", false),
            ("record.N.outruns", "stage record N: outruns won", false),
            ("difficulty", "0 Easy, 1 Normal, 2 Hard", false),
            ("autosave", "on or off", false),
            ("save-prompts", "on or off", false),
            ("volume.N", "volume N (1 to 7), 0 to 1", false),
        ]
    }

    /// The field's value in `s`.
    pub fn read(self, s: &NativeSave) -> Value {
        match self {
            Field::Cash => Value::U(s.u32(ns::CASH)),
            Field::Stage => Value::U(s.u32(ns::STAGE)),
            Field::Completed(n) => Value::B(s.u8(s.stage(usize::from(n)) + ns::ST_UNLOCKED) != 0),
            Field::Locked(n) => Value::B(s.u8(s.slot(usize::from(n)) + ns::SLOT_LOCKED) != 0),
            Field::Part(p, k) => Value::U(s.u32(p.record(s) + ns::REC_PARTS + 4 * usize::from(k))),
            Field::Owned(n, at, mask) => Value::B(s.u8(s.slot(usize::from(n)) + ns::SLOT_EXTRA + usize::from(at)) & mask != 0),
            Field::Car(n) => Value::U(s.u32(Place::Career(n).record(s) + ns::REC_CAR)),
            Field::Spent(n) => Value::U(s.u32(s.slot(usize::from(n)) + ns::SLOT_EXTRA + ns::EXTRA_SPENT)),
            Field::Upgrade(p, k) => Value::U(s.u32(p.record(s) + ns::REC_UPGRADE + 4 * usize::from(k))),
            Field::RacesEntered => Value::U(s.u32(ns::RACES_ENTERED)),
            Field::DriveTime => Value::F(s.f32(ns::DRIVE_TIME)),
            Field::Reputation(n) => Value::F(s.f32(s.stage(usize::from(n)) + ns::ST_REP)),
            Field::Outruns(n) => Value::U(s.u32(s.stage(usize::from(n)) + ns::ST_OUTRUNS)),
            Field::Difficulty => Value::U(s.u32(ns::DIFFICULTY)),
            Field::Autosave => Value::B(s.u8(ns::AUTOSAVE) != 0),
            Field::SavePrompts => Value::B(s.u8(ns::SAVE_PROMPTS) != 0),
            Field::Volume(n) => Value::F(s.f32(ns::VOLUMES + 4 * usize::from(n))),
        }
    }

    /// Text typed for the field as a value (`on`, `off`, a number, `0x…`).
    pub fn parse_value(self, text: &str) -> Result<Value> {
        let t = text.trim();
        let num = |t: &str| -> Result<u32> {
            let t = t.replace([',', '_'], "");
            let t = t.trim_start_matches('$').trim();
            match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                Some(h) => u32::from_str_radix(h, 16).map_err(|_| anyhow::anyhow!("`{text}` is not a number")),
                None => t.parse::<u32>().map_err(|_| anyhow::anyhow!("`{text}` is not a whole number, 0 or more")),
            }
        };
        let flag = |t: &str| -> Result<bool> {
            match t.to_ascii_lowercase().as_str() {
                "on" | "yes" | "true" | "1" => Ok(true),
                "off" | "no" | "false" | "0" => Ok(false),
                _ => bail!("`{text}`: say on or off"),
            }
        };
        let float = |t: &str| -> Result<f32> {
            let v: f32 = t.parse().map_err(|_| anyhow::anyhow!("`{text}` is not a number"))?;
            ensure!(v.is_finite(), "`{text}` is not a number");
            Ok(v)
        };
        Ok(match self {
            Field::Completed(_) | Field::Locked(_) | Field::Owned(..) | Field::Autosave | Field::SavePrompts => Value::B(flag(t)?),
            Field::DriveTime | Field::Reputation(_) | Field::Volume(_) => Value::F(float(t)?),
            _ => Value::U(num(t)?),
        })
    }

    /// The refusal of a value outside what the game's own saves hold, if any.
    pub fn check(self, v: Value) -> Result<()> {
        match (self, v) {
            (Field::Cash, Value::U(c)) => ensure!(c <= MAX_CASH, "the bank holds at most {}", money(MAX_CASH)),
            (Field::Stage, Value::U(g)) => ensure!(g <= 6, "the stage is 0 (prologue) to 6 (career complete)"),
            (Field::RacesEntered | Field::Outruns(_), Value::U(n)) => ensure!(n <= MAX_COUNT, "at most {MAX_COUNT}"),
            (Field::Spent(_), Value::U(c)) => ensure!(c <= MAX_CASH, "at most {}", money(MAX_CASH)),
            (Field::Difficulty, Value::U(d)) => ensure!(d <= 2, "difficulty is 0 Easy, 1 Normal or 2 Hard"),
            (Field::DriveTime, Value::F(t)) => ensure!(t == -1.0 || (0.0..=3.6e7).contains(&t), "seconds, or -1 for none"),
            (Field::Reputation(_), Value::F(r)) => ensure!((0.0..=1.0e9).contains(&r), "reputation is 0 or more"),
            (Field::Volume(_), Value::F(x)) => ensure!((0.0..=1.0).contains(&x), "a volume is 0 to 1"),
            (Field::Upgrade(_, k), Value::U(_)) => ensure!(usize::from(k) < UPGRADE_DWORDS, "the upgrade state has {UPGRADE_DWORDS} dwords"),
            (Field::Part(..) | Field::Car(_), Value::U(_)) | (_, Value::B(_)) => {}
            _ => bail!("not a value of this field"),
        }
        Ok(())
    }

    /// Write `v` into `s` (checked first).
    pub fn write(self, s: &mut NativeSave, v: Value) -> Result<()> {
        self.check(v)?;
        match (self, v) {
            (Field::Cash, Value::U(x)) => s.set_u32(ns::CASH, x),
            (Field::Stage, Value::U(x)) => s.set_u32(ns::STAGE, x),
            (Field::Completed(n), Value::B(b)) => s.set_u8(s.stage(usize::from(n)) + ns::ST_UNLOCKED, u8::from(b)),
            (Field::Locked(n), Value::B(b)) => s.set_u8(s.slot(usize::from(n)) + ns::SLOT_LOCKED, u8::from(b)),
            (Field::Part(p, k), Value::U(x)) => {
                let at = p.record(s) + ns::REC_PARTS + 4 * usize::from(k);
                s.set_u32(at, x);
            }
            (Field::Owned(n, at, mask), Value::B(b)) => {
                let o = s.slot(usize::from(n)) + ns::SLOT_EXTRA + usize::from(at);
                let v = s.u8(o);
                s.set_u8(o, if b { v | mask } else { v & !mask });
            }
            (Field::Spent(n), Value::U(x)) => s.set_u32(s.slot(usize::from(n)) + ns::SLOT_EXTRA + ns::EXTRA_SPENT, x),
            (Field::Upgrade(p, k), Value::U(x)) => {
                let at = p.record(s) + ns::REC_UPGRADE + 4 * usize::from(k);
                s.set_u32(at, x);
            }
            (Field::RacesEntered, Value::U(x)) => s.set_u32(ns::RACES_ENTERED, x),
            (Field::DriveTime, Value::F(x)) => s.set_f32(ns::DRIVE_TIME, x),
            (Field::Reputation(n), Value::F(x)) => s.set_f32(s.stage(usize::from(n)) + ns::ST_REP, x),
            (Field::Outruns(n), Value::U(x)) => s.set_u32(s.stage(usize::from(n)) + ns::ST_OUTRUNS, x),
            (Field::Difficulty, Value::U(x)) => s.set_u32(ns::DIFFICULTY, x),
            (Field::Autosave, Value::B(b)) => s.set_u8(ns::AUTOSAVE, u8::from(b)),
            (Field::SavePrompts, Value::B(b)) => s.set_u8(ns::SAVE_PROMPTS, u8::from(b)),
            (Field::Volume(n), Value::F(x)) => s.set_f32(ns::VOLUMES + 4 * usize::from(n), x),
            (Field::Car(_), _) => bail!("a car is changed with the game's car data (the game files are needed)"),
            _ => bail!("not a value of {}", self.key()),
        }
        Ok(())
    }

    /// A value as shown (`$ 12,000`, `Stage 3`, `on`, `0x1A2B`).
    pub fn shown(self, v: Value) -> String {
        match (self, v) {
            (Field::Cash | Field::Spent(_), Value::U(c)) => money(c),
            (Field::Stage, Value::U(g)) => stage_label(g),
            (Field::Difficulty, Value::U(d)) => match d {
                0 => "Easy".into(),
                1 => "Normal".into(),
                2 => "Hard".into(),
                o => o.to_string(),
            },
            (Field::Car(_), Value::U(0)) => "no car".into(),
            (Field::Car(_), Value::U(x)) => format!("{x:#010X}"),
            (Field::Part(..), Value::U(0)) => "none".into(),
            (Field::Part(..), Value::U(x)) => format!("{x:#010X}"),
            (_, Value::U(x)) => x.to_string(),
            (_, Value::F(x)) => format!("{}", (x * 100.0).round() / 100.0),
            (_, Value::B(b)) => (if b { "on" } else { "off" }).into(),
        }
    }
}

/// One line of a draft's summary.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub field: Field,
    pub before: String,
    pub after: String,
    pub experimental: bool,
}

impl Line {
    /// `cash: $ 1,000 -> $ 50,000`, with `(experimental)` after an unverified field.
    pub fn text(&self) -> String {
        format!("{}: {} -> {}{}", self.field.key(), self.before, self.after, if self.experimental { " (experimental)" } else { "" })
    }
}

/// The edits not yet written: each field at most once, the last value given.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub changes: Vec<Change>,
    /// The cars the draft puts in career slots: (slot, the record the game's builder makes), applied before the
    /// other changes. Each has its [`Field::Car`] change in `changes`.
    pub cars: Vec<(u8, NewCar)>,
    /// Type names of the cars the draft names, by hash, for the summary.
    pub names: Vec<(u32, String)>,
    /// The career slots the draft makes hold an added car (a car build of one, docs/modding/car-builds.md): the save
    /// copy's slot holds the stand-in, and the copy's save sidecar keeps the added car, written by the apply.
    pub added: Vec<AddedSlot>,
}

/// A career slot that holds an added car once the draft is applied: the profile file names its stand-in (an original
/// car), and the save sidecar (`mod_packs::sidecar`) names the added car with the parts the slot's record holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddedSlot {
    /// The career slot (0 to 4).
    pub slot: u8,
    /// The added car type.
    pub car: String,
    /// The original car the profile file's slot holds in its place (the end of the added car's copy chain).
    pub native: String,
    /// The parts of the stand-in's stock record (slot, hash): the sidecar keeps what differs from these.
    pub stock: Vec<(u8, u32)>,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.added.is_empty()
    }

    /// Put `change` in the draft: refused when the value is outside what the field takes, and a value the save
    /// already has takes the field out of the draft again.
    /// A part field (`Field::needs_parts`) is refused here: it needs the game's part tables, [`Draft::set_checked`].
    pub fn set(&mut self, base: &NativeSave, change: Change) -> Result<()> {
        self.set_checked(base, change, None)
    }

    /// [`Draft::set`] with the game's part tables: a part must be one the game's reader finds for the car in that
    /// slot (or 0 where the car has no stock part), an owned bit one that a part of the car sets.
    pub fn set_checked(&mut self, base: &NativeSave, change: Change, parts: Option<&Catalogue>) -> Result<()> {
        change.field.check(change.value)?;
        // A car swapped in this draft: its parts are those of the new car, so they are edited after the apply.
        let swapped = |n: u8| self.cars.iter().any(|c| c.0 == n);
        match (change.field, change.value) {
            (Field::Car(n), Value::U(h)) => {
                let Some(parts) = parts else { bail!("a car is checked against the game's car list: the game files are needed") };
                let new = parts.built(h).filter(|_| parts.swappable().iter().any(|c| c.0 == h));
                let Some(new) = new else { bail!("{h:#010X} is not a car the game's list offers a slot") };
                self.cars.retain(|c| c.0 != n);
                self.added.retain(|a| a.slot != n);
                self.changes.retain(|c| {
                    !matches!(c.field, Field::Car(m) | Field::Owned(m, ..) if m == n)
                        && !matches!(c.field, Field::Part(Place::Career(m), _) if m == n)
                });
                let old = Field::Car(n).read(base);
                if old != change.value {
                    for x in [h, match old { Value::U(o) => o, _ => 0 }] {
                        if let Some(name) = parts.car(x)
                            && !self.names.iter().any(|(k, _)| *k == x)
                        {
                            self.names.push((x, name.to_string()));
                        }
                    }
                    self.cars.push((n, new.clone()));
                    self.changes.push(change);
                }
                return Ok(());
            }
            (Field::Part(Place::Career(n), _), _) | (Field::Owned(n, ..), _) if swapped(n) => {
                bail!("career {} gets another car in this draft: apply that first, then edit its parts", n + 1)
            }
            (Field::Part(p, k), Value::U(x)) => {
                let car = base.u32(p.record(base) + ns::REC_CAR);
                ensure!(car != 0, "{} holds no car", p.key());
                let Some(parts) = parts else { bail!("a part is checked against the game's part tables: the game files are needed") };
                ensure!(parts.car(car).is_some(), "{}: the game has no car type {car:#010X}", p.key());
                ensure!(
                    parts.accepts(car, k, x),
                    "{x:#010X} is not a part {} takes in slot {k:#04X} (the game would leave the slot empty)",
                    p.key()
                );
            }
            (Field::Owned(n, at, mask), _) => {
                let car = base.u32(Place::Career(n).record(base) + ns::REC_CAR);
                ensure!(car != 0, "career {} holds no car", n + 1);
                let Some(parts) = parts else { bail!("an owned part is checked against the game's part tables: the game files are needed") };
                ensure!(!parts.sharing(car, (usize::from(at), mask)).is_empty(), "no part of the car sets that owned bit");
            }
            _ => {}
        }
        self.changes.retain(|c| c.field != change.field);
        if change.field.read(base) != change.value {
            self.changes.push(change);
        }
        Ok(())
    }

    /// The value the draft gives a field, if it changes it.
    pub fn value_of(&self, f: Field) -> Option<Value> {
        self.changes.iter().find(|c| c.field == f).map(|c| c.value)
    }

    pub fn discard(&mut self) {
        self.changes.clear();
        self.cars.clear();
        self.names.clear();
    }

    /// What applying the draft to `base` changes.
    pub fn summary(&self, base: &NativeSave) -> Vec<Line> {
        self.changes
            .iter()
            .map(|c| Line {
                field: c.field,
                before: self.shown(c.field, c.field.read(base)),
                after: self.shown(c.field, c.value),
                experimental: !c.field.verified(),
            })
            .collect()
    }

    /// A value as shown in the summary: a car by its type name when the game's list knew it.
    fn shown(&self, f: Field, v: Value) -> String {
        match (f, v) {
            (Field::Car(_), Value::U(h)) if let Some((_, n)) = self.names.iter().find(|(k, _)| *k == h) => n.clone(),
            _ => f.shown(v),
        }
    }

    /// Whether any change is of an unverified field.
    pub fn has_experimental(&self) -> bool {
        self.changes.iter().any(|c| !c.field.verified())
    }

    /// `base` with the changes written, read back from its own bytes to check that every value stuck and nothing
    /// else moved.
    pub fn applied(&self, base: &NativeSave) -> Result<NativeSave> {
        let mut out = base.clone();
        for (n, car) in &self.cars {
            put_car(&mut out, *n, car);
        }
        for c in self.changes.iter().filter(|c| !matches!(c.field, Field::Car(_))) {
            c.field.write(&mut out, c.value)?;
        }
        let back = NativeSave::parse(&out.to_bytes())?;
        ensure!(back == out, "the new save does not read back as written");
        for c in &self.changes {
            ensure!(c.field.read(&back) == c.value, "{} did not stick", c.field.key());
        }
        Ok(out)
    }
}

/// Put the stock car `car` in career slot `n` as the car lot's trade-in does (0x534960): the extra block (owned
/// parts, performance bits, brands, money spent) cleared (0x503E70), the record rebuilt (0x516B90), the head's
/// rating set, the slot marked as holding a car of its own.
fn put_car(s: &mut NativeSave, n: u8, car: &NewCar) {
    let head = s.slot(usize::from(n));
    s.set_f32(head + ns::HEAD_F32, car.rating);
    s.set_u32(head + ns::HEAD_FILTER, 4);
    let at = head + ns::SLOT_RECORD;
    s.payload[at..at + ns::RECORD_LEN].copy_from_slice(&car.record);
    s.payload[head + ns::SLOT_EXTRA..head + ns::SLOT_EXTRA + OWNED_LEN].fill(0);
    s.set_u8(head + ns::SLOT_HAS_CAR, 1);
}
