//! Record overlays (docs/modding/asset-format/records.md): a mod pack changes single fields of the game's own
//! records (the car, handling and engine record of each car type) without carrying the records. The records are
//! fixed-size byte records the game reads; each field has a name, a place in the record, a type and the range the
//! record's layout allows. An overlay file (`records/<kind>.toml`) lists `record` + `field` + `value`; the packs'
//! files are applied on load in load order (the strongest pack last), so a field none of them names keeps the
//! original's exact bytes. With no overlay nothing is touched.
//!
//! * [`catalog`]: the fields of a kind. [`read`] and [`write`] move one field's value to and from a record.
//! * [`parse`] / [`render`]: the file's text, checked (`REC.1`-`REC.4`).
//! * [`Stack`]: the packs' files in load order; [`Stack::apply`] patches one record (`REC.5`, `REC.6` leave an
//!   entry out and say why).
//! * [`observed`] and [`warnings`]: the range the original's own records span, for the Studio check.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::OnceLock;

use crate::{Refusal, Rule, float, text};

/// The schema id a writer of this version puts in an overlay file.
pub const SCHEMA: &str = "ob.record-overlay/1.0";
/// The kind of the car type records (GLOBALB chunk 0x34600, 0x890 bytes each; cars.md §3).
pub const CAR: &str = "car";
/// The kind of the performance packages (career chunk 0x34A15, 0x17C bytes each; docs/formats/cars-1.md
/// "Performance upgrades"): the shop's parts, their prices and gains.
pub const PART: &str = "part";
/// The kind of the preset rides (GLOBALB chunk 0x30220, 0x338 bytes each): named cars with their parts, the
/// cars races and the front end start from.
pub const PRESET: &str = "preset";
/// The kind of the moved places (docs/modding/asset-format/career.md §12): a shop, the garage, a car lot or a race
/// start's position. A place is not one record of the game but a route trigger with its marker and emitters, so the
/// record is built when the game starts (`PLACE_SIZE` bytes, name at +0x20) and the overlay's fields change it.
pub const PLACE: &str = "place";
/// The size of a place's built record.
pub const PLACE_SIZE: usize = 0x40;
/// Where a place's name stands in its built record.
pub const PLACE_NAME_AT: usize = 0x20;
/// The kind of free roam's districts ([`crate::districts`]): the name a district carries and its outline's corners.
pub use crate::districts::DISTRICT;
/// Every kind an overlay may name.
pub const KINDS: &[&str] = &[
    CAR,
    PART,
    PRESET,
    PLACE,
    DISTRICT,
    EVENT,
    STAGE,
    SPONSOR,
    MILESTONE,
    PICKUP,
    CHALLENGE,
    TRICK,
    TRACK,
    MAGAZINE_CAMERA,
    MAGAZINE_SETUP,
    MAGAZINE_ENVMAP,
    SHOWCASE_CAMERA,
    SHOWCASE_LIGHT,
    SHOWCASE_SETUP,
];
/// The magazine record kinds (`FRONTEND/MAGAZINES_*.BIN`, [`crate::magazines`]): the photo shoot's cameras, setups and
/// environment maps, and the showcase's cameras, lights and setups; each slot is a record named by its hash.
pub use crate::magazines::{
    MAGAZINE_CAMERA, MAGAZINE_ENVMAP, MAGAZINE_SETUP, SHOWCASE_CAMERA, SHOWCASE_LIGHT, SHOWCASE_SETUP,
};
/// The career's record kinds (career.md): a name for each is its own record's (`event:S2_CIRCUIT_3`,
/// `stage:2`, `sponsor:<NAME>`, `milestone:<NAME>`, `pickup:<flag>`, `challenge:<NAME>`, `trick:<index>`,
/// `track:<number>`). Only the values a mod may change are fields.
pub const EVENT: &str = "event";
pub const STAGE: &str = "stage";
pub const SPONSOR: &str = "sponsor";
pub const MILESTONE: &str = "milestone";
pub const PICKUP: &str = "cash-pickup";
pub const CHALLENGE: &str = "challenge";
pub const TRICK: &str = "trick";
pub const TRACK: &str = "track";
/// The career records' sizes.
pub const EVENT_SIZE: usize = 0x88;
pub const STAGE_SIZE: usize = 0x50;
pub const SPONSOR_SIZE: usize = 0x10;
pub const MILESTONE_SIZE: usize = 0x40;
pub const PICKUP_SIZE: usize = 0x0C;
pub const CHALLENGE_SIZE: usize = 0x18;
pub const TRICK_SIZE: usize = 0x30;
pub const TRACK_SIZE: usize = 0x128;
/// Whether `kind` is one of the career's.
pub fn is_career(kind: &str) -> bool {
    crate::career::Table::of_kind(kind).is_some()
}
/// The size of a car type record.
pub const CAR_SIZE: usize = 0x890;
/// The size of a performance package.
pub const PART_SIZE: usize = 0x17C;
/// The size of a preset ride.
pub const PRESET_SIZE: usize = 0x338;
/// The performance categories by their number (0x500000's packages; docs/formats/cars-1.md): the part records'
/// names are `<category>-<level>`.
pub const PART_CATEGORIES: [&str; 10] =
    ["weight", "transmission", "nitrous", "engine", "turbo", "suspension", "brakes", "ecu", "tires", "aero"];
/// The limit of an overlay file.
pub const MAX_FILE: usize = 1 << 20;
/// The folder of a pack that holds the overlay files.
pub const DIR: &str = "records";

/// How a field is stored in the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    F32,
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    /// One byte, 0 or 1.
    Bool8,
    /// Four bytes, 0 or 1.
    Bool32,
    /// One byte, the place of one of these words: files, tables and the command line name the word.
    Word(&'static [&'static str]),
}

impl Ty {
    /// The values the storage holds.
    fn span(self) -> (f64, f64) {
        match self {
            Ty::F32 => (f64::from(f32::MIN), f64::from(f32::MAX)),
            Ty::U8 => (0.0, 255.0),
            Ty::I8 => (-128.0, 127.0),
            Ty::U16 => (0.0, 65535.0),
            Ty::I16 => (-32768.0, 32767.0),
            Ty::U32 => (0.0, f64::from(u32::MAX)),
            Ty::I32 => (f64::from(i32::MIN), f64::from(i32::MAX)),
            Ty::Bool8 | Ty::Bool32 => (0.0, 1.0),
            Ty::Word(w) => (0.0, w.len() as f64 - 1.0),
        }
    }

    pub fn size(self) -> usize {
        match self {
            Ty::U8 | Ty::I8 | Ty::Bool8 | Ty::Word(_) => 1,
            Ty::U16 | Ty::I16 => 2,
            _ => 4,
        }
    }

    pub fn is_float(self) -> bool {
        self == Ty::F32
    }

    pub fn is_bool(self) -> bool {
        matches!(self, Ty::Bool8 | Ty::Bool32)
    }

    /// The words of a field that is one of a list.
    pub fn words(self) -> Option<&'static [&'static str]> {
        match self {
            Ty::Word(w) => Some(w),
            _ => None,
        }
    }

    /// The value the word `s` stands for (any case), or why it is none.
    fn value_of_word(self, s: &str) -> Result<f64, String> {
        let words = self.words().unwrap_or(&[]);
        match words.iter().position(|w| w.eq_ignore_ascii_case(s)) {
            Some(i) => Ok(i as f64),
            None => Err(format!("\"{s}\" is not one of {}", words.join(", "))),
        }
    }
}

/// One field of a record kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// The name an overlay file uses (`mass`, `tyre.front.grip`, `gear.ratio.3`).
    pub key: String,
    /// The words Studio shows.
    pub label: String,
    /// The group a column belongs to (the Data grid's sections).
    pub group: &'static str,
    /// The unit of the original's physics (tonnes, metres, kN, ...), or "".
    pub unit: &'static str,
    /// The place in the record.
    pub offset: usize,
    pub ty: Ty,
    /// The range the record's layout or the formula that reads the field allows (None: the type's own).
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Field {
    /// The range a value must lie in (`REC.3`): the type's, narrowed by the layout's.
    pub fn range(&self) -> (f64, f64) {
        let (lo, hi) = self.ty.span();
        (self.min.map_or(lo, |m| m.max(lo)), self.max.map_or(hi, |m| m.min(hi)))
    }
}

struct Builder(Vec<Field>);

impl Builder {
    fn add(&mut self, key: &str, label: &str, group: &'static str, unit: &'static str, offset: usize, ty: Ty) {
        self.0.push(Field { key: key.into(), label: label.into(), group, unit, offset, ty, min: None, max: None });
    }

    fn f(&mut self, key: &str, label: &str, group: &'static str, unit: &'static str, offset: usize) {
        self.add(key, label, group, unit, offset, Ty::F32);
    }

    fn ranged(&mut self, min: f64, max: f64) {
        let last = self.0.last_mut().expect("a field before its range");
        last.min = Some(min);
        last.max = Some(max);
    }
}

fn car_fields() -> Vec<Field> {
    let mut b = Builder(Vec::new());
    b.f("mass", "Mass", "body", "t", 0x220);
    for (i, k) in ["length", "width", "height"].iter().enumerate() {
        b.f(&format!("size.{k}"), &format!("Body {k}"), "body", "m", 0x224 + i * 4);
    }
    for (k, at) in [("roll", 0x230), ("pitch", 0x244), ("yaw", 0x258)] {
        b.f(&format!("inertia.{k}"), &format!("Inertia {k}"), "body", "t m2", at);
    }
    for (i, k) in ["x", "y", "z"].iter().enumerate() {
        b.f(&format!("com.{k}"), &format!("Centre of mass {k}"), "body", "m", 0x110 + i * 4);
    }
    b.f("unknown_270", "Ground yaw inertia factor", "body", "", 0x270);
    for (n, w) in ["fl", "fr", "rr", "rl"].iter().enumerate() {
        let at = 0x120 + n * 0x30;
        for (i, k) in ["x", "y", "z"].iter().enumerate() {
            b.f(&format!("wheel.{w}.{k}"), &format!("Wheel {w} {k}"), "wheels", "m", at + i * 4);
        }
        b.f(&format!("wheel.{w}.radius"), &format!("Wheel {w} radius"), "wheels", "m", at + 0x10);
        b.f(&format!("wheel.{w}.width"), &format!("Wheel {w} width"), "wheels", "m", at + 0x14);
        b.f(&format!("wheel.{w}.face"), &format!("Wheel {w} outer face"), "wheels", "m", at + 0x1C);
        b.f(&format!("wheel.{w}.face_wide"), &format!("Wheel {w} outer face, wide body"), "wheels", "m", at + 0x20);
    }
    b.add("rim.size", "Rim size", "wheels", "", 0xDC, Ty::U8);
    b.add("rim.min", "Smallest rim", "wheels", "", 0xDD, Ty::U8);
    b.add("rim.max", "Largest rim", "wheels", "", 0xDE, Ty::U8);
    for (side, at) in [("front", 0x1E0), ("rear", 0x200)] {
        for (i, k) in ["slip_angle_scale", "load_scale", "lateral_scale", "grip", "sliding"].iter().enumerate() {
            b.f(&format!("tyre.{side}.{k}"), &format!("Tyre {side} {}", k.replace('_', " ")), "tyres", "", at + i * 4);
        }
    }
    for (side, at) in [("front", 0x280), ("rear", 0x2A0)] {
        let unit = ["", "kN/m", "kN s/m", "kN s/m", "kN/m", "m", "m", ""];
        let keys = ["progression", "spring", "bump", "rebound", "anti_roll", "max_compression", "max_extension", "unknown_1c"];
        for (i, k) in keys.iter().enumerate() {
            b.f(&format!("suspension.{side}.{k}"), &format!("Suspension {side} {}", k.replace('_', " ")), "suspension", unit[i], at + i * 4);
        }
    }
    b.f("gearbox.neutral_shift", "Shift out of neutral", "gearbox", "", 0x2C0);
    b.f("gearbox.final_drive_front", "Final drive front", "gearbox", "", 0x2C8);
    b.f("gearbox.final_drive_rear", "Final drive rear", "gearbox", "", 0x2CC);
    b.f("gearbox.rear_split", "Torque to the rear", "gearbox", "", 0x2D0);
    b.ranged(0.0, 1.0);
    b.f("gearbox.clutch_stiffness", "Clutch stiffness", "gearbox", "kN m s/rad", 0x2D4);
    b.add("gearbox.gears", "Forward gears", "gearbox", "", 0x2D8, Ty::U32);
    // The ratios start at +0x2E0 and the engine block at +0x300: reverse, neutral and six forward gears fit.
    b.ranged(0.0, 6.0);
    b.f("gearbox.clutch_rate", "Clutch rate", "gearbox", "1/s", 0x2DC);
    for g in 0..8 {
        let (k, l) = match g {
            0 => ("reverse".to_string(), "Gear ratio reverse".to_string()),
            1 => ("neutral".to_string(), "Gear ratio neutral".to_string()),
            n => ((n - 1).to_string(), format!("Gear ratio {}", n - 1)),
        };
        b.f(&format!("gearbox.ratio.{k}"), &l, "gearbox", "", 0x2E0 + g * 4);
    }
    b.f("engine.idle_rpm", "Idle rpm", "engine", "rpm", 0x300);
    b.f("engine.redline_rpm", "Redline rpm", "engine", "rpm", 0x304);
    b.f("engine.max_rpm", "Maximum rpm", "engine", "rpm", 0x308);
    b.f("engine.inertia", "Crank inertia", "engine", "t m2", 0x30C);
    for i in 0..9 {
        b.f(&format!("engine.torque.{i}"), &format!("Torque point {i}"), "engine", "kN m", 0x310 + i * 4);
    }
    for i in 0..9 {
        b.f(&format!("engine.curve_334.{i}"), &format!("Turbo curve point {i}"), "engine", "", 0x334 + i * 4);
    }
    for i in 0..3 {
        b.f(&format!("engine.braking.{i}"), &format!("Engine braking point {i}"), "engine", "kN m", 0x358 + i * 4);
    }
    b.f("aero.drag", "Drag", "aero", "kN s2/m2", 0x370);
    b.f("aero.downforce_front", "Downforce front", "aero", "kN s2/m2", 0x374);
    b.f("aero.downforce_rear", "Downforce rear", "aero", "kN s2/m2", 0x378);
    b.f("aero.preload_downforce", "Downforce in the preload", "aero", "", 0x37C);
    b.f("steering.ratio", "Steering ratio", "driving", "", 0x380);
    b.f("brake.foot", "Brake torque", "driving", "kN m", 0x384);
    b.f("brake.hand", "Handbrake torque", "driving", "kN m", 0x388);
    // Front torque is 2 (1 - b) and rear 2 b (0x5A4D90): outside 0..1 one axle would push.
    b.f("brake.balance", "Brake balance", "driving", "", 0x38C);
    b.ranged(0.0, 1.0);
    b.f("drift.grip_a", "Drift grip A", "driving", "", 0x390);
    b.f("drift.grip_b", "Drift grip B", "driving", "", 0x394);
    b.f("yaw.limit_on", "Yaw limit, stability control on", "driving", "kN m", 0x398);
    b.f("yaw.limit_off", "Yaw limit, stability control off", "driving", "kN m", 0x39C);
    b.f("top_speed", "Top speed", "driving", "mph", 0x3A0);
    b.f("nitrous.capacity", "Nitrous tank", "nitrous", "s", 0x3B0);
    b.add("nitrous.shots", "Nitrous shots", "nitrous", "", 0x3B4, Ty::I32);
    b.f("nitrous.power", "Nitrous power", "nitrous", "", 0x3BC);
    b.add("class.fixed", "Class fixed (non-zero)", "class", "", 0x844, Ty::U32);
    for k in 0..5 {
        b.add(&format!("traffic.cap.{k}"), &format!("Traffic cars in zone {k}"), "class", "", 0x854 + k, Ty::I8);
    }
    b.add("suv", "SUV", "class", "", 0x88A, Ty::Bool8);
    b.add("skin.composited", "Composited skin", "class", "", 0x88C, Ty::Bool32);
    b.f("drag.needle_min", "Drag tachometer, at 0 rpm", "hud", "deg", 0x7FC);
    b.f("drag.needle_max", "Drag tachometer, at maximum rpm", "hud", "deg", 0x800);
    b.0
}

/// The fields of `kind` (empty for an unknown kind), in record order of the table.
pub fn catalog(kind: &str) -> &'static [Field] {
    static CAR_FIELDS: OnceLock<Vec<Field>> = OnceLock::new();
    static PART_FIELDS: OnceLock<Vec<Field>> = OnceLock::new();
    static PRESET_FIELDS: OnceLock<Vec<Field>> = OnceLock::new();
    static PLACE_FIELDS: OnceLock<Vec<Field>> = OnceLock::new();
    static DISTRICT_FIELDS: OnceLock<Vec<Field>> = OnceLock::new();
    match kind {
        CAR => CAR_FIELDS.get_or_init(car_fields),
        PART => PART_FIELDS.get_or_init(part_fields),
        PRESET => PRESET_FIELDS.get_or_init(preset_fields),
        PLACE => PLACE_FIELDS.get_or_init(place_fields),
        DISTRICT => DISTRICT_FIELDS.get_or_init(crate::districts::fields),
        k if is_career(k) => career_fields(k),
        k if crate::magazines::is_kind(k) => magazine_fields(k),
        _ => &[],
    }
}

fn magazine_fields(kind: &str) -> &'static [Field] {
    static ALL: OnceLock<Vec<(&'static str, Vec<Field>)>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        crate::magazines::RECORD_KINDS.iter().map(|k| (*k, crate::magazines::catalog(k))).collect()
    });
    all.iter().find(|(k, _)| *k == kind).map_or(&[][..], |(_, f)| &f[..])
}

fn career_fields(kind: &str) -> &'static [Field] {
    static ALL: OnceLock<Vec<(String, Vec<Field>)>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        KINDS.iter().filter(|k| is_career(k)).map(|k| (k.to_string(), crate::career::catalog(k))).collect()
    });
    all.iter().find(|(k, _)| k == kind).map_or(&[][..], |(_, f)| &f[..])
}

/// The field of `kind` called `key`.
pub fn field(kind: &str, key: &str) -> Option<&'static Field> {
    catalog(kind).iter().find(|f| f.key == key)
}

/// The size of one record of `kind`.
pub fn record_size(kind: &str) -> usize {
    match kind {
        CAR => CAR_SIZE,
        PART => PART_SIZE,
        PRESET => PRESET_SIZE,
        PLACE => PLACE_SIZE,
        DISTRICT => crate::districts::SIZE,
        k if crate::magazines::is_kind(k) => crate::magazines::record_size(k),
        k => crate::career::Table::of_kind(k).map_or(0, |t| t.size()),
    }
}

/// A record's name as an overlay names it: a car type's and a preset ride's own name (+0x00, +0x28), a package's
/// `<category>-<level>` (`engine-2`).
pub fn record_name(kind: &str, record: &[u8]) -> String {
    match kind {
        PART if record.len() >= 8 => {
            let n = |at: usize| u32::from_le_bytes(record[at..at + 4].try_into().expect("4 bytes"));
            let cat = PART_CATEGORIES.get(n(0) as usize).map_or_else(|| format!("category{}", n(0)), |c| c.to_string());
            format!("{cat}-{}", n(4))
        }
        PRESET if record.len() >= 0x48 => name_of(&record[0x28..]),
        PLACE if record.len() >= PLACE_SIZE => name_of(&record[PLACE_NAME_AT..]),
        DISTRICT if record.len() >= crate::districts::SIZE => name_of(&record[crate::districts::NAME_AT..]),
        k if is_career(k) => crate::career::record_name(k, record),
        k if crate::magazines::is_kind(k) => crate::magazines::record_name(k, record),
        _ => name_of(record),
    }
}

/// The fields of a performance package: each of its four part entries' price and four gains (+0x0C + k × 0x5C).
fn part_fields() -> Vec<Field> {
    let mut b = Builder(Vec::new());
    for k in 0..4 {
        let at = 0x0C + k * 0x5C;
        b.add(&format!("part.{k}.price"), &format!("Part {} price", k + 1), "parts", "$", at + 0x08, Ty::U32);
        for g in 0..4 {
            b.f(&format!("part.{k}.gain.{g}"), &format!("Part {} gain {}", k + 1, g + 1), "parts", "", at + 0x30 + g * 4);
        }
    }
    b.0
}

/// The fields of a preset ride: its performance level (+0x48), the part hash per slot (+0x4C + slot × 4) and the
/// performance part flags (+0x2F4 + id).
fn preset_fields() -> Vec<Field> {
    let mut b = Builder(Vec::new());
    b.add("perf_level", "Performance level", "preset", "", 0x48, Ty::I32);
    b.ranged(-1.0, 3.0);
    for slot in 0..0xAA {
        b.add(&format!("slot.{slot}"), &format!("Part in slot {slot}"), "slots", "", 0x4C + slot * 4, Ty::U32);
    }
    for id in 0..0x44 {
        b.add(&format!("perf.{id}"), &format!("Performance part {id}"), "performance", "", 0x2F4 + id, Ty::I8);
    }
    b.0
}

/// The fields of a place (docs/modding/asset-format/career.md §12.5): where its route trigger stands (x, y, z as
/// the game's +0x04, +0x08, +0x14), the heading of the marker the car is placed by, and where the GPS aims, as an
/// offset from the new position (so the road point follows the place unless a pack says otherwise).
fn place_fields() -> Vec<Field> {
    let mut b = Builder(Vec::new());
    for (i, k) in ["x", "y", "z"].iter().enumerate() {
        b.f(k, &format!("Position {k}"), "place", "m", i * 4);
        b.ranged(-100_000.0, 100_000.0);
    }
    b.f("heading", "Heading", "place", "deg", 0x0C);
    b.ranged(0.0, 360.0);
    for (i, k) in ["x", "y", "z"].iter().enumerate() {
        b.f(&format!("gps.{k}"), &format!("GPS point {k} from the place"), "place", "m", 0x10 + i * 4);
        b.ranged(-100_000.0, 100_000.0);
    }
    b.0
}

/// A record's name (the NUL-terminated text at its start).
pub fn name_of(record: &[u8]) -> String {
    let n = record.iter().take(0x20).position(|&b| b == 0).unwrap_or(record.len().min(0x20));
    String::from_utf8_lossy(&record[..n]).into_owned()
}

/// The field's value in `record` as a number (booleans as 0 or 1).
pub fn read(f: &Field, record: &[u8]) -> f64 {
    let b = &record[f.offset..f.offset + f.ty.size()];
    let u = || u32::from_le_bytes(b.try_into().expect("4 bytes"));
    match f.ty {
        Ty::F32 => f64::from(f32::from_bits(u())),
        Ty::U8 | Ty::Bool8 | Ty::Word(_) => f64::from(b[0]),
        Ty::I8 => f64::from(b[0] as i8),
        Ty::U16 => f64::from(u16::from_le_bytes([b[0], b[1]])),
        Ty::I16 => f64::from(i16::from_le_bytes([b[0], b[1]])),
        Ty::U32 => f64::from(u()),
        Ty::I32 => f64::from(u() as i32),
        Ty::Bool32 => f64::from(u32::from(u() != 0)),
    }
}

/// Writes `value` (already checked by [`check_value`]) into `record`.
pub fn write(f: &Field, record: &mut [u8], value: f64) {
    let at = f.offset;
    match f.ty {
        Ty::F32 => record[at..at + 4].copy_from_slice(&(value as f32).to_le_bytes()),
        Ty::U8 | Ty::Bool8 | Ty::Word(_) => record[at] = value as u8,
        Ty::I8 => record[at] = (value as i8) as u8,
        Ty::U16 => record[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes()),
        Ty::I16 => record[at..at + 2].copy_from_slice(&(value as i16).to_le_bytes()),
        Ty::U32 | Ty::Bool32 => record[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes()),
        Ty::I32 => record[at..at + 4].copy_from_slice(&(value as i32).to_le_bytes()),
    }
}

/// The value as the file and the grid show it: whole numbers without a point, floats at their own width.
pub fn text_of(f: &Field, v: f64) -> String {
    if f.ty.is_bool() {
        (if v != 0.0 { "yes" } else { "no" }).into()
    } else if let Some(w) = f.ty.words() {
        w.get(v as usize).map_or_else(|| format!("{}", v as i64), |w| w.to_string())
    } else if f.ty.is_float() {
        float::write_f32(v as f32)
    } else {
        format!("{}", v as i64)
    }
}

/// A value as a TOML value of the field's type.
pub fn toml_of(f: &Field, v: f64) -> toml::Value {
    if f.ty.is_bool() {
        toml::Value::Boolean(v != 0.0)
    } else if f.ty.words().is_some() {
        toml::Value::String(text_of(f, v))
    } else if f.ty.is_float() {
        // The shortest digits of the f32, so the file reads back the same bits.
        toml::Value::Float(format!("{}", v as f32).parse::<f64>().unwrap_or(v))
    } else {
        toml::Value::Integer(v as i64)
    }
}

/// Reads the text a person types into a cell: a number, or yes / no for a flag.
pub fn parse_text(f: &Field, s: &str) -> Result<f64, String> {
    let s = s.trim();
    let v = if f.ty.is_bool() {
        match s.to_lowercase().as_str() {
            "yes" | "true" | "1" | "on" => 1.0,
            "no" | "false" | "0" | "off" => 0.0,
            _ => return Err(format!("\"{s}\" is not yes or no")),
        }
    } else if f.ty.words().is_some() {
        f.ty.value_of_word(s)?
    } else {
        s.parse::<f64>().map_err(|_| format!("\"{s}\" is not a number"))?
    };
    check_value(f, v).map_err(|e| e.message)?;
    Ok(v)
}

/// A value fits the field (`REC.3`): finite, whole when the field is, inside the range.
pub fn check_value(f: &Field, v: f64) -> Result<(), Refusal> {
    let bad = |m: String| Err(Refusal::new(Rule::Rec3, m).in_field(&f.key));
    if !v.is_finite() {
        return bad("the value is not a finite number".into());
    }
    if !f.ty.is_float() && v.fract() != 0.0 {
        return bad(format!("{v} is not a whole number"));
    }
    let (lo, hi) = f.range();
    if v < lo || v > hi {
        return bad(format!("{} is outside {} to {}", text_of(f, v), text_of(f, lo), text_of(f, hi)));
    }
    Ok(())
}

/// One entry of an overlay file.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub record: String,
    pub field: String,
    pub value: f64,
    /// The original's value the author changed (`REC.5`).
    pub guard: Option<f64>,
}

/// A checked overlay file.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub kind: String,
    pub entries: Vec<Entry>,
    /// The mod's opt-in to values beyond the range the game's own records use (`beyond_limits = true`): Studio's
    /// dyno and the command line hold edits to that range unless it is set. The game applies every entry either way.
    pub beyond_limits: bool,
}

fn number(f: &Field, v: &toml::Value) -> Result<f64, Refusal> {
    if f.ty.words().is_some() {
        let word = v.as_str().ok_or_else(|| format!("a name was expected, found {}", v.type_str()));
        return word.and_then(|w| f.ty.value_of_word(w)).map_err(|e| Refusal::new(Rule::Rec3, e));
    }
    match v {
        toml::Value::Boolean(b) if f.ty.is_bool() => Ok(f64::from(u8::from(*b))),
        toml::Value::Boolean(_) => Err(Refusal::new(Rule::Rec3, "a number was expected, found boolean")),
        toml::Value::Integer(i) if !f.ty.is_float() => Ok(*i as f64),
        toml::Value::Float(x) if !f.ty.is_float() && x.fract() == 0.0 && x.is_finite() => Ok(*x),
        other if f.ty.is_float() => float::read_f32(other, float::Allow::default()).map(f64::from),
        other => Err(Refusal::new(Rule::Rec3, format!("a whole number was expected, found {}", other.type_str()))),
    }
}

/// Reads and checks the text of `records/<kind>.toml` (`kind` is the file's name without `.toml`).
pub fn parse(kind: &str, bytes: &[u8]) -> Result<File, Refusal> {
    let text = text::decode(bytes, MAX_FILE, Rule::Rec7)?;
    let doc = text::parse_toml(text)?;
    let schema = doc.get("schema").and_then(toml::Value::as_str).ok_or_else(|| Refusal::new(Rule::Conv3, "no `schema`"))?;
    if !schema.starts_with("ob.record-overlay/1.") {
        return Err(Refusal::new(Rule::Conv3, format!("`{schema}` is not an overlay schema this reader knows")));
    }
    let file_kind = doc.get("kind").and_then(toml::Value::as_str).unwrap_or_default();
    if !KINDS.contains(&kind) || file_kind != kind {
        return Err(Refusal::new(Rule::Rec1, format!("the file is `records/{kind}.toml` but its kind is `{file_kind}`")));
    }
    for k in doc.keys() {
        if !["schema", "kind", "set", "beyond_limits"].contains(&k.as_str()) {
            return Err(Refusal::new(Rule::Conv4, format!("unknown key `{k}`")));
        }
    }
    let beyond_limits = match doc.get("beyond_limits") {
        None => false,
        Some(toml::Value::Boolean(b)) => *b,
        Some(_) => return Err(Refusal::new(Rule::Conv6, "`beyond_limits` must be true or false").in_field("beyond_limits")),
    };
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    let sets = match doc.get("set") {
        None => &[][..],
        Some(toml::Value::Array(a)) => a.as_slice(),
        Some(_) => return Err(Refusal::new(Rule::Conv6, "`set` must be a list of tables")),
    };
    for (i, s) in sets.iter().enumerate() {
        let at = format!("set[{i}]");
        let t = s.as_table().ok_or_else(|| Refusal::new(Rule::Conv6, "a table was expected").in_field(&at))?;
        for k in t.keys() {
            if !["record", "field", "value", "guard"].contains(&k.as_str()) {
                return Err(Refusal::new(Rule::Conv4, format!("unknown key `{k}`")).in_field(&at));
            }
        }
        let get = |k: &str| t.get(k).ok_or_else(|| Refusal::new(Rule::Conv5, format!("`{k}` is missing")).in_field(&at));
        let record = get("record")?.as_str().ok_or_else(|| Refusal::new(Rule::Conv6, "text expected").in_field(&at))?;
        let key = get("field")?.as_str().ok_or_else(|| Refusal::new(Rule::Conv6, "text expected").in_field(&at))?;
        if record.is_empty() || record.len() > 31 || !record.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Refusal::new(Rule::Conv8, format!("`{record}` is not a record name")).in_field(&at));
        }
        let f = field(kind, key)
            .ok_or_else(|| Refusal::new(Rule::Rec2, format!("the {kind} record has no field `{key}`")).in_field(&at))?;
        let value = number(f, get("value")?).map_err(|e| e.in_field(&format!("{at}.value")))?;
        check_value(f, value).map_err(|e| e.in_field(&format!("{at}.value")))?;
        let guard = match t.get("guard") {
            None => None,
            Some(g) => Some(number(f, g).map_err(|e| e.in_field(&format!("{at}.guard")))?),
        };
        if !seen.insert((record.to_string(), key.to_string())) {
            return Err(Refusal::new(Rule::Rec4, format!("`{record}` `{key}` is set twice")).in_field(&at));
        }
        entries.push(Entry { record: record.into(), field: key.into(), value, guard });
    }
    Ok(File { kind: kind.into(), entries, beyond_limits })
}

/// The file's text, as Studio writes it: entries in order, floats with the shortest digits that read back the same.
pub fn render(file: &File) -> String {
    let mut out = format!("schema = \"{SCHEMA}\"\nkind = {}\n", text::toml_string(&file.kind));
    if file.beyond_limits {
        out += "beyond_limits = true\n";
    }
    for e in &file.entries {
        let Some(f) = field(&file.kind, &e.field) else { continue };
        out += &format!(
            "\n[[set]]\nrecord = {}\nfield = {}\nvalue = {}\n",
            text::toml_string(&e.record),
            text::toml_string(&e.field),
            text::toml_inline(&toml_of(f, e.value))
        );
        if let Some(g) = e.guard {
            out += &format!("guard = {}\n", text::toml_inline(&toml_of(f, g)));
        }
    }
    out
}

impl File {
    pub fn new(kind: &str) -> File {
        File { kind: kind.into(), entries: Vec::new(), beyond_limits: false }
    }

    /// The entry for a record's field.
    pub fn get(&self, record: &str, key: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.record == record && e.field == key)
    }

    /// Gives a record's field a value (checked); `guard` is the original's value it replaces. Setting the field to
    /// the guard again removes the entry: the overlay then says nothing about it.
    pub fn set(&mut self, record: &str, key: &str, value: f64, guard: Option<f64>) -> Result<(), Refusal> {
        let f = field(&self.kind, key)
            .ok_or_else(|| Refusal::new(Rule::Rec2, format!("the {} record has no field `{key}`", self.kind)))?;
        // A float is kept at its own width, as the file reads it back.
        let value = if f.ty.is_float() { f64::from(value as f32) } else { value };
        check_value(f, value)?;
        if let Some(i) = self.entries.iter().position(|e| e.record == record && e.field == key) {
            let guard = guard.or(self.entries[i].guard);
            if guard.is_some_and(|g| same(f, g, value)) {
                self.entries.remove(i);
            } else {
                self.entries[i] = Entry { record: record.into(), field: key.into(), value, guard };
            }
        } else if !guard.is_some_and(|g| same(f, g, value)) {
            self.entries.push(Entry { record: record.into(), field: key.into(), value, guard });
        }
        Ok(())
    }
}

pub(crate) fn same(f: &Field, a: f64, b: f64) -> bool {
    if f.ty.is_float() { (a as f32).to_bits() == (b as f32).to_bits() } else { a == b }
}

/// Why an entry was left out when the packs were applied (`REC.5`, `REC.6`, `REC.8`): the entry is skipped, nothing else.
#[derive(Clone, Debug, PartialEq)]
pub struct Skip {
    pub pack: String,
    pub entry: Entry,
    pub refusal: Refusal,
}

/// The packs' overlay files in load order, weakest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stack {
    layers: Vec<(String, File)>,
}

impl Stack {
    pub fn new() -> Stack {
        Stack::default()
    }

    /// Adds a pack's file above the ones already in (the later the stronger).
    pub fn push(&mut self, pack: &str, file: File) {
        if !file.entries.is_empty() {
            self.layers.push((pack.to_string(), file));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// The packs that have entries, weakest first.
    pub fn packs(&self) -> Vec<&str> {
        self.layers.iter().map(|(p, _)| p.as_str()).collect()
    }

    /// Reads `records/<kind>.toml` of each pack folder (weakest first); a file that is refused is left out and
    /// returned with its reason.
    pub fn load(kind: &str, roots: &[(String, PathBuf)]) -> (Stack, Vec<Refusal>) {
        let mut stack = Stack::new();
        let mut refused = Vec::new();
        for (id, root) in roots {
            let path = root.join(DIR).join(format!("{kind}.toml"));
            let Ok(bytes) = std::fs::read(&path) else { continue };
            match parse(kind, &bytes) {
                Ok(f) => stack.push(id, f),
                Err(r) => refused.push(r.in_pack(id).at_path(&format!("{DIR}/{kind}.toml"))),
            }
        }
        (stack, refused)
    }

    /// Patches one record (by its name) with every pack's entries in load order. An entry whose `guard` differs
    /// from the original's value in this record, or that names a field the stack above changed from another guard,
    /// is left out and returned. Nothing but the named fields' bytes changes.
    pub fn apply(&self, kind: &str, record: &mut [u8]) -> Vec<Skip> {
        let mut skipped = Vec::new();
        if self.layers.is_empty() || record.len() < record_size(kind) {
            return skipped;
        }
        let name = record_name(kind, record);
        let original = record.to_vec();
        let held = if kind == DISTRICT { crate::districts::left_out(&self.layers, &name, &original) } else { Vec::new() };
        for (i, (pack, file)) in self.layers.iter().enumerate() {
            if file.kind != kind {
                continue;
            }
            for e in file.entries.iter().filter(|e| e.record == name) {
                let Some(f) = field(kind, &e.field) else { continue };
                if let Some((_, _, why)) = held.iter().find(|(l, key, _)| *l == i && *key == e.field) {
                    skipped.push(Skip { pack: pack.clone(), entry: e.clone(), refusal: why.clone() });
                    continue;
                }
                if let Some(g) = e.guard {
                    let now = read(f, &original);
                    if !same(f, g, now) {
                        skipped.push(Skip {
                            pack: pack.clone(),
                            entry: e.clone(),
                            refusal: Refusal::new(
                                Rule::Rec5,
                                format!("made for {}, this install has {}", text_of(f, g), text_of(f, now)),
                            )
                            .in_field(&e.field),
                        });
                        continue;
                    }
                }
                write(f, record, e.value);
            }
        }
        skipped
    }

    /// The entries that name a record none of `names` is (`REC.6`): they change nothing.
    pub fn unknown_records(&self, names: &[String]) -> Vec<Skip> {
        let mut out = Vec::new();
        for (pack, file) in &self.layers {
            for e in file.entries.iter().filter(|e| !names.contains(&e.record)) {
                out.push(Skip {
                    pack: pack.clone(),
                    entry: e.clone(),
                    refusal: Refusal::new(Rule::Rec6, format!("this install has no {} record `{}`", file.kind, e.record))
                        .in_field(&e.field),
                });
            }
        }
        out
    }

    /// The names of the records any pack's entry names, sorted.
    pub fn record_names(&self) -> Vec<String> {
        let set: BTreeSet<&str> = self.layers.iter().flat_map(|(_, f)| f.entries.iter().map(|e| e.record.as_str())).collect();
        set.into_iter().map(String::from).collect()
    }

    /// The pack whose entry decides `record`'s `key` (the strongest that names it), with its value.
    pub fn winner(&self, record: &str, key: &str) -> Option<(&str, f64)> {
        let districts = self.layers.first().is_some_and(|(_, f)| f.kind == DISTRICT);
        if districts && crate::districts::is_outline(key) {
            // One pack gives the outline when one changes its number of corners.
            if let Some(p) = crate::districts::outline_pack(&self.layers, record) {
                let of = self.layers.iter().rev().filter(|(q, _)| q == p);
                return of.filter_map(|(p, f)| f.get(record, key).map(|e| (p.as_str(), e.value))).next();
            }
        }
        self.layers.iter().rev().find_map(|(p, f)| f.get(record, key).map(|e| (p.as_str(), e.value)))
    }
}

/// The smallest and largest value of every field across `records` (the original's own), in catalog order.
pub fn observed(kind: &str, records: &[Vec<u8>]) -> Vec<(f64, f64)> {
    catalog(kind)
        .iter()
        .map(|f| {
            records.iter().map(|r| read(f, r)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)))
        })
        .collect()
}

/// The range a value of `key` may take while it stays inside what the game's own records use: the smallest and
/// largest value any of `records` has, held to the range the record's layout allows. None: no such field, or no
/// record. The dyno and `dyno set` keep to it unless the mod opts in (`File::beyond_limits`).
pub fn limits(kind: &str, key: &str, records: &[Vec<u8>]) -> Option<(f64, f64)> {
    let f = field(kind, key)?;
    let (lo, hi) = records
        .iter()
        .filter(|r| r.len() >= record_size(kind))
        .map(|r| read(f, r))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
    if !lo.is_finite() {
        return None;
    }
    let (flo, fhi) = f.range();
    Some((lo.max(flo), hi.min(fhi)))
}

/// What Studio says about a file next to the original's records: a value beyond what any original record has is a
/// warning (going beyond the game's own limits is a separate opt-in), a record this install lacks is `REC.6`.
pub fn warnings(file: &File, records: &[Vec<u8>]) -> Vec<String> {
    let obs = observed(&file.kind, records);
    let names: Vec<String> = records.iter().map(|r| record_name(&file.kind, r)).collect();
    let mut out = Vec::new();
    for e in &file.entries {
        if !names.contains(&e.record) {
            out.push(format!("{} {}: no such record in this install", e.record, e.field));
            continue;
        }
        let Some(i) = catalog(&file.kind).iter().position(|f| f.key == e.field) else { continue };
        let f = &catalog(&file.kind)[i];
        let (lo, hi) = obs[i];
        // Where a place or a district's corner stands has no range of the game's own.
        if [PLACE, DISTRICT].contains(&file.kind.as_str()) {
            continue;
        }
        if !file.beyond_limits && lo.is_finite() && (e.value < lo || e.value > hi) {
            out.push(format!(
                "{} {}: {} is beyond the game's own values ({} to {})",
                e.record,
                e.field,
                text_of(f, e.value),
                text_of(f, lo),
                text_of(f, hi)
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str) -> Vec<u8> {
        let mut r = vec![0u8; CAR_SIZE];
        r[..name.len()].copy_from_slice(name.as_bytes());
        // Distinct bytes everywhere, so a stray write shows.
        for (i, b) in r.iter_mut().enumerate().skip(0x40) {
            *b = (i * 7 % 251) as u8;
        }
        let f = field(CAR, "mass").unwrap();
        write(f, &mut r, 1.25);
        r
    }

    fn file(text: &str) -> Result<File, Refusal> {
        parse(CAR, format!("schema = \"{SCHEMA}\"\nkind = \"car\"\n{text}").as_bytes())
    }

    #[test]
    fn the_catalog_is_in_the_record_and_names_are_unique() {
        let c = catalog(CAR);
        assert!(c.len() > 120);
        let keys: BTreeSet<&str> = c.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys.len(), c.len());
        let mut spans: Vec<(usize, usize, &str)> = c.iter().map(|f| (f.offset, f.offset + f.ty.size(), f.key.as_str())).collect();
        spans.sort();
        for w in spans.windows(2) {
            assert!(w[0].1 <= w[1].0, "{} overlaps {}", w[0].2, w[1].2);
        }
        assert!(spans.last().unwrap().1 <= CAR_SIZE);
        assert_eq!(field(CAR, "mass").unwrap().offset, 0x220);
    }

    #[test]
    fn an_overlay_changes_exactly_that_field() {
        let base = record("TESTCAR");
        let f = file("[[set]]\nrecord = \"TESTCAR\"\nfield = \"tyre.front.grip\"\nvalue = 2.5\n").unwrap();
        let mut s = Stack::new();
        s.push("a", f);
        let mut r = base.clone();
        assert!(s.apply(CAR, &mut r).is_empty());
        let at = field(CAR, "tyre.front.grip").unwrap().offset;
        let diff: Vec<usize> = (0..CAR_SIZE).filter(|&i| r[i] != base[i]).collect();
        assert!(!diff.is_empty() && diff.iter().all(|i| (at..at + 4).contains(i)), "{diff:?}");
        assert_eq!(read(field(CAR, "tyre.front.grip").unwrap(), &r), 2.5);
        // Another record is not touched.
        let mut other = record("OTHER");
        let keep = other.clone();
        s.apply(CAR, &mut other);
        assert_eq!(other, keep);
    }

    #[test]
    fn two_packs_follow_the_load_order() {
        let pack = |v: &str| file(&format!("[[set]]\nrecord = \"TESTCAR\"\nfield = \"mass\"\nvalue = {v}\n")).unwrap();
        let f = field(CAR, "mass").unwrap();
        let mut s = Stack::new();
        s.push("weak", pack("1.5"));
        s.push("strong", pack("1.75"));
        let mut r = record("TESTCAR");
        s.apply(CAR, &mut r);
        assert_eq!(read(f, &r), 1.75);
        assert_eq!(s.winner("TESTCAR", "mass"), Some(("strong", 1.75)));
        let mut s = Stack::new();
        s.push("strong", pack("1.75"));
        s.push("weak", pack("1.5"));
        let mut r = record("TESTCAR");
        s.apply(CAR, &mut r);
        assert_eq!(read(f, &r), 1.5, "the pack pushed last wins");
        // Different fields of two packs both apply.
        let mut s = Stack::new();
        s.push("a", pack("1.5"));
        s.push("b", file("[[set]]\nrecord = \"TESTCAR\"\nfield = \"suv\"\nvalue = true\n").unwrap());
        let mut r = record("TESTCAR");
        s.apply(CAR, &mut r);
        assert_eq!((read(f, &r), r[0x88A]), (1.5, 1));
    }

    #[test]
    fn no_overlay_leaves_the_bytes_and_the_text_round_trips() {
        let base = record("TESTCAR");
        let mut r = base.clone();
        assert!(Stack::new().apply(CAR, &mut r).is_empty());
        assert_eq!(r, base);
        let mut f = File::new(CAR);
        f.set("TESTCAR", "mass", 1.1, Some(1.25)).unwrap();
        f.set("TESTCAR", "rim.size", 18.0, None).unwrap();
        f.set("TESTCAR", "suv", 1.0, None).unwrap();
        f.set("TESTCAR", "engine.torque.3", 0.123_456_79, None).unwrap();
        let text = render(&f);
        let back = parse(CAR, text.as_bytes()).unwrap();
        assert_eq!(back, f);
        assert_eq!(render(&back), text);
        // Writing the original's value again removes the entry.
        f.set("TESTCAR", "mass", 1.25, None).unwrap();
        assert!(f.get("TESTCAR", "mass").is_none());
        // Bytes: read and write are inverse for every field.
        for fld in catalog(CAR) {
            let mut r = base.clone();
            let v = read(fld, &r);
            write(fld, &mut r, v);
            // A flag the original stores as another non-zero value reads as 1 (only a written flag changes).
            if fld.ty.is_bool() || (fld.ty.is_float() && v.is_nan()) {
                continue;
            }
            assert_eq!(r, base, "{}", fld.key);
        }
    }

    #[test]
    fn a_place_record_has_named_fields_that_round_trip() {
        let c = catalog(PLACE);
        let keys: BTreeSet<&str> = c.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys.len(), c.len());
        assert_eq!(c.len(), 7);
        let mut spans: Vec<(usize, usize)> = c.iter().map(|f| (f.offset, f.offset + f.ty.size())).collect();
        spans.sort();
        assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0), "no overlap");
        assert!(spans.last().unwrap().1 <= PLACE_NAME_AT, "the name stands behind the fields");
        assert_eq!(record_size(PLACE), PLACE_SIZE);
        let mut r = vec![0u8; PLACE_SIZE];
        r[PLACE_NAME_AT..PLACE_NAME_AT + 6].copy_from_slice(b"CRIB_1");
        assert_eq!(record_name(PLACE, &r), "CRIB_1");
        let text = format!(
            "schema = \"{SCHEMA}\"\nkind = \"place\"\n\n[[set]]\nrecord = \"CRIB_1\"\nfield = \"x\"\nvalue = 120.5\nguard = 100.25\n"
        );
        let f = parse(PLACE, text.as_bytes()).unwrap();
        assert_eq!(render(&f), text);
        let mut s = Stack::new();
        s.push("p", f);
        write(field(PLACE, "x").unwrap(), &mut r, 100.25);
        assert!(s.apply(PLACE, &mut r).is_empty());
        assert_eq!(read(field(PLACE, "x").unwrap(), &r), 120.5);
        assert_eq!(s.record_names(), ["CRIB_1"]);
        // A heading is a turn, a position stays inside the world's span.
        let bad = |k: &str, v: &str| {
            parse(PLACE, format!("schema = \"{SCHEMA}\"\nkind = \"place\"\n[[set]]\nrecord = \"X\"\nfield = \"{k}\"\nvalue = {v}\n").as_bytes())
                .unwrap_err()
                .rule
        };
        assert_eq!(bad("heading", "361.0"), Rule::Rec3);
        assert_eq!(bad("x", "200000.0"), Rule::Rec3);
        assert_eq!(bad("w", "1.0"), Rule::Rec2);
    }

    #[test]
    fn the_rules() {
        let rule = |t: &str| file(t).unwrap_err().rule;
        let set = |f: &str, v: &str| format!("[[set]]\nrecord = \"X\"\nfield = \"{f}\"\nvalue = {v}\n");
        assert_eq!(rule(&set("no.such", "1")), Rule::Rec2);
        assert_eq!(rule(&set("mass", "nan")), Rule::Conv7);
        assert_eq!(rule(&set("brake.balance", "1.5")), Rule::Rec3);
        assert_eq!(rule(&set("gearbox.gears", "7")), Rule::Rec3);
        assert_eq!(rule(&set("rim.size", "300")), Rule::Rec3);
        assert_eq!(rule(&set("rim.size", "17.5")), Rule::Rec3);
        assert_eq!(rule(&set("traffic.cap.0", "-129")), Rule::Rec3);
        assert_eq!(rule(&set("suv", "2")), Rule::Rec3);
        assert_eq!(rule(&format!("{}{}", set("mass", "1.0"), set("mass", "2.0"))), Rule::Rec4);
        assert_eq!(parse(CAR, b"schema = \"ob.record-overlay/1.0\"\nkind = \"engine\"\n").unwrap_err().rule, Rule::Rec1);
        assert_eq!(parse("tyre", b"schema = \"ob.record-overlay/1.0\"\nkind = \"tyre\"\n").unwrap_err().rule, Rule::Rec1);
        assert_eq!(rule("surprise = 1\n"), Rule::Conv4);
        assert_eq!(parse(CAR, &vec![b' '; MAX_FILE + 1]).unwrap_err().rule, Rule::Rec7);
        assert_eq!(file("[[set]]\nrecord = \"X\"\nfield = \"mass\"\n").unwrap_err().rule, Rule::Conv5);
    }

    #[test]
    fn a_stale_guard_and_an_unknown_record_leave_the_entry_out() {
        let mut f = File::new(CAR);
        f.set("TESTCAR", "mass", 1.5, Some(9.0)).unwrap();
        f.set("GONE", "mass", 1.5, None).unwrap();
        let mut s = Stack::new();
        s.push("p", f.clone());
        let base = record("TESTCAR");
        let mut r = base.clone();
        let skipped = s.apply(CAR, &mut r);
        assert_eq!(r, base);
        assert_eq!((skipped.len(), skipped[0].refusal.rule), (1, Rule::Rec5));
        let unknown = s.unknown_records(&["TESTCAR".to_string()]);
        assert_eq!((unknown.len(), unknown[0].refusal.rule), (1, Rule::Rec6));
        // Studio's warnings: beyond the original's span.
        let records = vec![record("TESTCAR")];
        let w = warnings(&f, &records);
        assert!(w.iter().any(|m| m.contains("beyond the game's own values")) && w.iter().any(|m| m.contains("no such record")), "{w:?}");
    }

    #[test]
    fn the_files_of_the_packs_load_in_order() {
        let dir = std::env::temp_dir().join(format!("ob-records-{}", std::process::id()));
        let mut roots = Vec::new();
        for (id, v) in [("one", "1.5"), ("two", "1.75")] {
            let d = dir.join(id).join(DIR);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("car.toml"), format!("schema = \"{SCHEMA}\"\nkind = \"car\"\n[[set]]\nrecord = \"TESTCAR\"\nfield = \"mass\"\nvalue = {v}\n")).unwrap();
            roots.push((id.to_string(), dir.join(id)));
        }
        roots.push(("bad".into(), {
            let d = dir.join("bad").join(DIR);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("car.toml"), "not toml [").unwrap();
            dir.join("bad")
        }));
        roots.push(("none".into(), dir.join("none")));
        let (s, refused) = Stack::load(CAR, &roots);
        assert_eq!(s.packs(), vec!["one", "two"]);
        assert_eq!((refused.len(), refused[0].pack.as_deref()), (1, Some("bad")));
        assert_eq!(s.winner("TESTCAR", "mass"), Some(("two", 1.75)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
