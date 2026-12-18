//! The career tables of `GLOBAL/GLOBALB.BUN` as open files (docs/modding/asset-format/career.md §3, §5): the events,
//! stages, sponsors, brands, milestones, shops, messages, challenges, cash pickups, car unlocks, the style-points
//! tricks and the race-track records, and the string pool the first five of them name their text in.
//!
//! Unit `global` graduates through the cars kind ([`crate::cars`]), which asks this module about every chunk it
//! meets ([`Plan::claim`]). A claimed chunk becomes one text item `global/career/<table>.toml`:
//!
//! | Chunk | Item | Record |
//! |---|---|---|
//! | 0x34A1D (career container) string pool | `pool.toml` | `strings` |
//! | 0x34A11 events | `events.toml` | `[[event]]`, 0x88 bytes |
//! | 0x34A18 stages | `stages.toml` | `[[stage]]`, 0x50 |
//! | 0x34A19 sponsors | `sponsors.toml` | `[[sponsor]]`, 0x10 |
//! | 0x34A14 brands | `brands.toml` | `[[brand]]`, 0x44 |
//! | 0x34A16 milestones | `milestones.toml` | `[[milestone]]`, 0x40 |
//! | 0x34A12 shops | `shops.toml` | `[[shop]]`, 0xA0 |
//! | 0x34A17 messages | `messages.toml` | `[[message]]`, 0x14 |
//! | 0x34A1B world challenges | `challenges.toml` | `[[challenge]]`, 0x18 |
//! | 0x34A1E cash pickups | `cash-pickups.toml` | `[[cash_pickup]]`, 0x0C |
//! | 0x34A1F car unlocks | `car-unlocks.toml` | `[[car_unlock]]`, 0x0C |
//! | 0x34A07 tricks (top level, after 8 bytes of 0x11) | `tricks.toml` | `[[trick]]`, 0x30 |
//! | 0x34201 track records (top level) | `tracks.toml` | `[[track]]`, 0x128 |
//!
//! Every record is written byte for byte: each cell is a named field, a text, or a run of bytes no field covers
//! (`u_0x<offset>`, hex); zero cells are left out. Names the original keeps in the string pool are written as the
//! text (the pool is an item of its own that lists every string in order, so a name's offset is the position of its
//! text); hashes are written as the name when one is known and as `0x<hex>` otherwise; a hash that is the hash of the
//! record's own name is left out. So the encoder rebuilds every chunk exactly (`bytes` proof) and a base set holds no
//! shadow of the career.
//!
//! Only the first career container is read (the game loads only the first); the second one, `0x34202` and the
//! chunks of other kinds stay residual. The kind takes none of this unless `GlobalB.lzc` unpacks to as many bytes as
//! `GLOBALB.BUN` has (the game reads the first, the importer the second: they must say the same).

use crate::cars::{Kvs, int_in, unhex, unhex_into, well_formed_text};
use crate::float::{self, Allow};
use crate::records;
use ob_formats::formats::hash::bin_hash;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The folder of the kind's items.
pub const DIR: &str = "global/career/";
/// The item of the string pool.
pub const POOL_ITEM: &str = "global/career/pool.toml";
const SCHEMA: &str = "ob.career/1.";
/// The pool's chunk id.
const POOL_ID: u32 = 0x34A1D;
/// The bytes ahead of the trick records in chunk 0x34A07.
const TRICK_FILL: usize = 8;

// ---- the tables -------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Table {
    Event,
    Stage,
    Sponsor,
    Brand,
    Milestone,
    Shop,
    Message,
    Challenge,
    Pickup,
    Unlock,
    Trick,
    Track,
}

pub const TABLES: [Table; 12] = [
    Table::Event,
    Table::Stage,
    Table::Sponsor,
    Table::Brand,
    Table::Milestone,
    Table::Shop,
    Table::Message,
    Table::Challenge,
    Table::Pickup,
    Table::Unlock,
    Table::Trick,
    Table::Track,
];

impl Table {
    /// The chunk id of the table's records.
    pub fn chunk(self) -> u32 {
        match self {
            Table::Event => 0x34A11,
            Table::Shop => 0x34A12,
            Table::Brand => 0x34A14,
            Table::Milestone => 0x34A16,
            Table::Message => 0x34A17,
            Table::Stage => 0x34A18,
            Table::Sponsor => 0x34A19,
            Table::Challenge => 0x34A1B,
            Table::Pickup => 0x34A1E,
            Table::Unlock => 0x34A1F,
            Table::Trick => 0x34A07,
            Table::Track => 0x34201,
        }
    }

    /// The size of one record.
    pub fn size(self) -> usize {
        match self {
            Table::Event => records::EVENT_SIZE,
            Table::Stage => records::STAGE_SIZE,
            Table::Sponsor => records::SPONSOR_SIZE,
            Table::Brand => 0x44,
            Table::Milestone => records::MILESTONE_SIZE,
            Table::Shop => 0xA0,
            Table::Message => 0x14,
            Table::Challenge => records::CHALLENGE_SIZE,
            Table::Pickup => records::PICKUP_SIZE,
            Table::Unlock => 0x0C,
            Table::Trick => records::TRICK_SIZE,
            Table::Track => records::TRACK_SIZE,
        }
    }

    pub fn item(self) -> &'static str {
        match self {
            Table::Event => "global/career/events.toml",
            Table::Stage => "global/career/stages.toml",
            Table::Sponsor => "global/career/sponsors.toml",
            Table::Brand => "global/career/brands.toml",
            Table::Milestone => "global/career/milestones.toml",
            Table::Shop => "global/career/shops.toml",
            Table::Message => "global/career/messages.toml",
            Table::Challenge => "global/career/challenges.toml",
            Table::Pickup => "global/career/cash-pickups.toml",
            Table::Unlock => "global/career/car-unlocks.toml",
            Table::Trick => "global/career/tricks.toml",
            Table::Track => "global/career/tracks.toml",
        }
    }

    /// The name of the `[[table]]` array.
    pub fn array(self) -> &'static str {
        match self {
            Table::Event => "event",
            Table::Stage => "stage",
            Table::Sponsor => "sponsor",
            Table::Brand => "brand",
            Table::Milestone => "milestone",
            Table::Shop => "shop",
            Table::Message => "message",
            Table::Challenge => "challenge",
            Table::Pickup => "cash_pickup",
            Table::Unlock => "car_unlock",
            Table::Trick => "trick",
            Table::Track => "track",
        }
    }

    /// Whether the records name their text in the string pool.
    pub fn pooled(self) -> bool {
        matches!(self, Table::Event | Table::Sponsor | Table::Message | Table::Challenge)
    }

    /// Whether the chunk is a child of the career container (else a top-level chunk of GLOBALB).
    fn in_container(self) -> bool {
        !matches!(self, Table::Trick | Table::Track)
    }

    /// The record overlay kind of the table's values (`records.md`), when it has editable fields.
    pub fn kind(self) -> Option<&'static str> {
        match self {
            Table::Event => Some(records::EVENT),
            Table::Stage => Some(records::STAGE),
            Table::Sponsor => Some(records::SPONSOR),
            Table::Milestone => Some(records::MILESTONE),
            Table::Pickup => Some(records::PICKUP),
            Table::Challenge => Some(records::CHALLENGE),
            Table::Trick => Some(records::TRICK),
            Table::Track => Some(records::TRACK),
            _ => None,
        }
    }

    pub fn of_kind(kind: &str) -> Option<Table> {
        TABLES.iter().copied().find(|t| t.kind() == Some(kind))
    }

    pub fn of_item(path: &str) -> Option<Table> {
        TABLES.iter().copied().find(|t| t.item() == path)
    }
}

// ---- cells ------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ty {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    F32,
    /// A name hash: the name when known, else `0x<hex>`.
    Hash,
    /// A u16 offset into the string pool: the text.
    Pool,
    /// Text in `n` bytes: printable ASCII, a NUL, then zeros (or old bytes, `<key>_tail`).
    Text(usize),
    /// A run of bytes no named field covers.
    Hex(usize),
}

impl Ty {
    fn len(self) -> usize {
        match self {
            Ty::U8 | Ty::I8 => 1,
            Ty::U16 | Ty::I16 | Ty::Pool => 2,
            Ty::U32 | Ty::I32 | Ty::F32 | Ty::Hash => 4,
            Ty::Text(n) | Ty::Hex(n) => n,
        }
    }
}

/// How the Data grid and the overlays see a cell that a mod may change.
#[derive(Clone)]
struct Edit {
    label: String,
    group: &'static str,
    unit: &'static str,
    range: Option<(f64, f64)>,
    flag: bool,
}

struct Cell {
    key: String,
    off: usize,
    ty: Ty,
    /// A hash cell that is, unless written, the hash of the text of the cell with this key.
    derive: Option<&'static str>,
    edit: Option<Edit>,
}

struct Layout {
    size: usize,
    cells: Vec<Cell>,
    by_key: HashMap<String, usize>,
    /// `raw_<key>` and `<key>_tail` of the text cells.
    raw: HashMap<String, usize>,
    tail: HashMap<String, usize>,
}

struct B(Vec<Cell>);

impl B {
    fn c(&mut self, key: &str, off: usize, ty: Ty) {
        self.0.push(Cell { key: key.into(), off, ty, derive: None, edit: None });
    }

    fn derived(&mut self, key: &str, off: usize, of: &'static str) {
        self.0.push(Cell { key: key.into(), off, ty: Ty::Hash, derive: Some(of), edit: None });
    }

    #[allow(clippy::too_many_arguments)]
    fn e(
        &mut self,
        key: &str,
        label: &str,
        group: &'static str,
        unit: &'static str,
        off: usize,
        ty: Ty,
        range: Option<(f64, f64)>,
    ) {
        let edit = Edit { label: label.into(), group, unit, range, flag: false };
        self.0.push(Cell { key: key.into(), off, ty, derive: None, edit: Some(edit) });
    }

    fn flag(&mut self, key: &str, label: &str, group: &'static str, off: usize) {
        let edit = Edit { label: label.into(), group, unit: "", range: None, flag: true };
        self.0.push(Cell { key: key.into(), off, ty: Ty::U8, derive: None, edit: Some(edit) });
    }
}

impl Layout {
    fn build(size: usize, mut named: Vec<Cell>) -> Layout {
        named.sort_by_key(|c| c.off);
        let mut cells: Vec<Cell> = Vec::new();
        let mut at = 0;
        let gap = |cells: &mut Vec<Cell>, from: usize, to: usize| {
            if from < to {
                cells.push(Cell {
                    key: format!("u_0x{from:03x}"),
                    off: from,
                    ty: Ty::Hex(to - from),
                    derive: None,
                    edit: None,
                });
            }
        };
        for c in named {
            assert!(c.off >= at && c.off + c.ty.len() <= size, "career layout: {} overlaps or leaves the record", c.key);
            gap(&mut cells, at, c.off);
            at = c.off + c.ty.len();
            cells.push(c);
        }
        gap(&mut cells, at, size);
        let (mut by_key, mut raw, mut tail) = (HashMap::new(), HashMap::new(), HashMap::new());
        for (i, c) in cells.iter().enumerate() {
            by_key.insert(c.key.clone(), i);
            if matches!(c.ty, Ty::Text(_)) {
                raw.insert(format!("raw_{}", c.key), i);
                tail.insert(format!("{}_tail", c.key), i);
            }
        }
        Layout { size, cells, by_key, raw, tail }
    }
}

/// The part of an event record that holds either the goals or the opponents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum View {
    Plain,
    Opponents,
    Goals,
}

fn cells_of(t: Table, view: View) -> Vec<Cell> {
    let mut b = B(Vec::new());
    match t {
        Table::Event => {
            b.c("name", 0x00, Ty::Pool);
            b.c("movie", 0x02, Ty::Pool);
            b.c("won_movie", 0x04, Ty::Pool);
            b.derived("hash", 0x08, "name");
            b.c("tier", 0x0C, Ty::U8);
            b.c("suv", 0x0D, Ty::U8);
            b.c("kind", 0x0F, Ty::U8);
            b.c("requirement", 0x10, Ty::U32);
            for k in 0..4 {
                let at = 0x18 + 4 * k;
                b.c(&format!("race.{k}.track"), at, Ty::U16);
                b.c(&format!("race.{k}.variant"), at + 2, Ty::U8);
                b.e(
                    &format!("race.{k}.laps"),
                    &format!("Race {} laps", k + 1),
                    "races",
                    "",
                    at + 3,
                    Ty::U8,
                    Some((1.0, 99.0)),
                );
            }
            b.c("marker", 0x28, Ty::Hash);
            b.e("purse", "Purse", "event", "$", 0x30, Ty::U32, None);
            b.c("category", 0x34, Ty::U8);
            b.c("goal_count", 0x35, Ty::U8);
            b.e("traffic", "Traffic level", "event", "", 0x36, Ty::I8, None);
            b.c("stage", 0x37, Ty::U8);
            b.c("opponent_count", 0x7C, Ty::U8);
            b.e("throttle", "AI throttle level", "event", "", 0x7D, Ty::I8, None);
            b.c("race_count", 0x7E, Ty::U8);
            b.c("always", 0x7F, Ty::U8);
            b.c("sender", 0x84, Ty::Hash);
            match view {
                View::Plain => {}
                View::Opponents => {
                    for k in 0..5 {
                        let at = 0x40 + 12 * k;
                        b.c(&format!("opp.{k}.name"), at, Ty::Pool);
                        b.c(&format!("opp.{k}.mode"), at + 2, Ty::U8);
                        b.c(&format!("opp.{k}.skill"), at + 3, Ty::U8);
                        b.c(&format!("opp.{k}.car"), at + 4, Ty::Hash);
                        for d in 0..3 {
                            b.c(&format!("opp.{k}.difficulty.{d}"), at + 8 + d, Ty::U8);
                        }
                        b.c(&format!("opp.{k}.block"), at + 11, Ty::I8);
                    }
                }
                View::Goals => {
                    for k in 0..8 {
                        let at = 0x38 + 8 * k;
                        b.c(&format!("goal.{k}.kind"), at, Ty::U8);
                        b.c(&format!("goal.{k}.target"), at + 4, Ty::Hash);
                    }
                }
            }
        }
        Table::Stage => {
            b.c("stage", 0x00, Ty::U8);
            b.c("sponsor_count", 0x01, Ty::U8);
            b.e("outrun_bank", "Outrun bank", "stage", "$", 0x02, Ty::I16, None);
            b.e("cover_cash", "Photo shoot pay", "stage", "$", 0x04, Ty::I16, None);
            for k in 0..5 {
                b.c(&format!("sponsor.{k}"), 0x08 + 4 * k, Ty::Hash);
                b.c(&format!("sponsor_wins.{k}"), 0x1C + 2 * k, Ty::I16);
            }
            b.c("final_event", 0x28, Ty::Hash);
            for (k, at) in [("circuit", 0x30), ("drag", 0x31), ("streetx", 0x32), ("drift", 0x33), ("sprint", 0x34), ("suv", 0x37)] {
                b.c(&format!("cap.{k}"), at, Ty::I8);
            }
            b.c("required_wins", 0x40, Ty::I8);
            b.c("always_cap", 0x41, Ty::I8);
            b.e("skill_wins", "Wins the skill range spreads over", "stage", "", 0x42, Ty::I16, None);
            b.e("skill.0", "Opponent skill at no wins", "stage", "", 0x44, Ty::F32, None);
            b.e("skill.1", "Opponent skill at all wins", "stage", "", 0x48, Ty::F32, None);
        }
        Table::Sponsor => {
            b.c("name", 0x00, Ty::Pool);
            b.e("purse", "Purse", "sponsor", "$", 0x02, Ty::U16, None);
            for k in 0..4 {
                b.c(&format!("races.{k}"), 0x04 + k, Ty::U8);
            }
            b.derived("hash", 0x08, "name");
            b.e("bonus", "Signing bonus", "sponsor", "$", 0x0C, Ty::I16, None);
            b.c("reputation", 0x0E, Ty::I16);
        }
        Table::Brand => {
            b.c("name", 0x00, Ty::Text(32));
            b.c("display", 0x20, Ty::Text(32));
            b.derived("hash", 0x40, "name");
        }
        Table::Milestone => {
            b.c("name", 0x00, Ty::Text(32));
            b.derived("hash", 0x20, "name");
            b.c("kind", 0x24, Ty::U8);
            b.c("stage", 0x25, Ty::U8);
            b.e("cash", "Photo shoot pay", "milestone", "$", 0x26, Ty::I16, None);
            b.c("cover", 0x28, Ty::Hash);
            b.c("spot", 0x2C, Ty::Hash);
            b.c("offer", 0x34, Ty::U8);
            b.c("required", 0x35, Ty::U8);
            b.c("offer_at", 0x38, Ty::Hash);
            b.c("rating", 0x3C, Ty::F32);
        }
        Table::Shop => {
            b.c("name", 0x00, Ty::Text(32));
            b.c("movie", 0x20, Ty::Text(24));
            b.derived("hash", 0x38, "name");
            b.c("trigger", 0x3C, Ty::Hash);
            b.c("scene_file", 0x40, Ty::Text(16));
            b.c("kind", 0x50, Ty::U8);
            b.c("announced", 0x51, Ty::U8);
            b.c("requirement_value", 0x74, Ty::U32);
            b.c("requirement", 0x9C, Ty::U8);
            b.c("stage", 0x9D, Ty::U8);
        }
        Table::Message => {
            b.c("name", 0x00, Ty::Pool);
            b.c("condition", 0x02, Ty::U8);
            b.c("category", 0x03, Ty::U8);
            b.c("urgent", 0x04, Ty::U8);
            b.c("icon", 0x05, Ty::U8);
            b.c("values.0", 0x08, Ty::U32);
            b.c("values.1", 0x0C, Ty::U32);
            b.c("sender", 0x10, Ty::Hash);
        }
        Table::Challenge => {
            b.c("name", 0x00, Ty::Pool);
            b.c("marker", 0x02, Ty::Pool);
            b.c("stage", 0x04, Ty::I16);
            b.c("condition", 0x06, Ty::U8);
            b.c("count", 0x07, Ty::U8);
            b.c("message", 0x08, Ty::Hash);
            b.c("milestone", 0x0C, Ty::Hash);
            b.e("time_s", "Time", "challenge", "s", 0x10, Ty::I32, None);
            b.c("kind", 0x14, Ty::U8);
            for k in 0..3 {
                b.c(&format!("slots.{k}"), 0x15 + k, Ty::U8);
            }
        }
        Table::Pickup => {
            b.e("cash", "Cash", "pickup", "$", 0x00, Ty::U16, None);
            b.c("condition", 0x02, Ty::U8);
            b.c("flag", 0x03, Ty::U8);
            b.c("value", 0x04, Ty::U32);
            b.c("trigger", 0x08, Ty::Hash);
        }
        Table::Unlock => {
            b.c("car", 0x00, Ty::Hash);
            b.c("u_0x004", 0x04, Ty::Hash);
            b.c("event", 0x08, Ty::Hash);
        }
        Table::Trick => {
            b.c("name", 0x00, Ty::Hash);
            b.c("index", 0x04, Ty::U8);
            b.c("continuous", 0x06, Ty::U8);
            b.c("mask", 0x07, Ty::U8);
            b.e("min_time", "Seconds before it counts", "trick", "s", 0x08, Ty::F32, None);
            b.e("timeout_s", "Timeout", "trick", "s", 0x0C, Ty::F32, None);
            b.e("threshold", "Points to pass", "trick", "points", 0x10, Ty::F32, None);
            b.e("cap", "Most points in one run", "trick", "points", 0x14, Ty::F32, None);
            b.e("max_multiplier", "Largest multiplier", "trick", "", 0x18, Ty::F32, None);
            b.e("multiplier_step", "Multiplier step", "trick", "", 0x1C, Ty::F32, None);
            b.c("u_0x020", 0x20, Ty::F32);
            b.c("u_0x024", 0x24, Ty::F32);
            b.e("points", "Points per unit of rate", "trick", "points", 0x28, Ty::F32, None);
            b.e("max_count", "Most runs that score", "trick", "", 0x2C, Ty::I8, None);
        }
        Table::Track => {
            b.c("name", 0x00, Ty::Text(32));
            b.c("path", 0x20, Ty::Text(32));
            b.c("region", 0x40, Ty::Text(8));
            b.c("region_path", 0x48, Ty::Text(32));
            b.c("location", 0x6C, Ty::Text(16));
            b.c("icon", 0x7C, Ty::U32);
            b.c("drift_kind", 0x80, Ty::U32);
            b.c("reversible", 0x86, Ty::U8);
            b.flag("hidden", "Hidden from Quick Race", "track", 0x88);
            b.c("number", 0x8A, Ty::U16);
            b.c("flags", 0x94, Ty::U32);
            b.c("length_m", 0x98, Ty::U32);
            for k in 0..2 {
                b.e(
                    &format!("default_record_ms.{k}"),
                    &format!("Shown record {}", ["forward", "backward"][k]),
                    "track",
                    "ms",
                    0x9C + 4 * k,
                    Ty::F32,
                    None,
                );
            }
            b.e("map_left", "Map left edge", "map", "m", 0xAC, Ty::F32, None);
            b.e("map_top", "Map top edge", "map", "m", 0xB0, Ty::F32, None);
            b.e("map_size", "Map size", "map", "m", 0xB4, Ty::F32, None);
            b.e("map_zoom", "Map zoom", "map", "", 0xC0, Ty::F32, Some((f64::MIN_POSITIVE, f64::from(f32::MAX))));
            for k in 0..8 {
                b.e(
                    &format!("traffic.{k}"),
                    &format!("Traffic cars, level {}", k),
                    "traffic",
                    "",
                    0xEC + k,
                    Ty::I8,
                    None,
                );
            }
            for k in 0..2 {
                b.c(&format!("start_gap_off.{k}"), 0xF4 + k, Ty::U8);
            }
            b.c("start_kind", 0xF6, Ty::I8);
            for k in 0..2 {
                b.e(
                    &format!("start_gap_m.{k}"),
                    &format!("Start gap {}", ["forward", "backward"][k]),
                    "start",
                    "m",
                    0xF8 + 4 * k,
                    Ty::F32,
                    None,
                );
                b.e(
                    &format!("drag_fill_m.{k}"),
                    &format!("Drag fill step {}", ["forward", "backward"][k]),
                    "start",
                    "m",
                    0x100 + 4 * k,
                    Ty::F32,
                    None,
                );
            }
            for k in 0..4 {
                b.e(
                    &format!("traffic_with.{k}"),
                    &format!("Traffic with the player, level {k}"),
                    "traffic",
                    "",
                    0x108 + 4 * k,
                    Ty::F32,
                    Some((0.0, 1.0)),
                );
            }
            for k in 0..3 {
                b.e(
                    &format!("map_window.{k}"),
                    ["Map window left", "Map window top", "Map window size"][k],
                    "map",
                    "px",
                    0x118 + 4 * k,
                    Ty::F32,
                    Some((0.0, f64::from(f32::MAX))),
                );
            }
            b.flag("map_window_fixed", "Map window shown at once", "map", 0x124);
        }
    }
    b.0
}

fn layout(t: Table, view: View) -> &'static Layout {
    static ALL: OnceLock<Vec<((Table, View), Layout)>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let mut v = Vec::new();
        for t in TABLES {
            let views: &[View] = if t == Table::Event { &[View::Plain, View::Opponents, View::Goals] } else { &[View::Plain] };
            for &view in views {
                v.push(((t, view), Layout::build(t.size(), cells_of(t, view))));
            }
        }
        v
    });
    let view = if t == Table::Event { view } else { View::Plain };
    &all.iter().find(|(k, _)| *k == (t, view)).expect("every table has a layout").1
}

/// The fields of a record overlay kind: the table's cells a mod may change.
pub fn catalog(kind: &str) -> Vec<records::Field> {
    let Some(t) = Table::of_kind(kind) else { return Vec::new() };
    // Events: the opponents' view holds no editable cell, so the plain one has them all.
    layout(t, View::Plain)
        .cells
        .iter()
        .filter_map(|c| {
            let e = c.edit.as_ref()?;
            let ty = match (c.ty, e.flag) {
                (Ty::U8, true) => records::Ty::Bool8,
                (Ty::U8, _) => records::Ty::U8,
                (Ty::I8, _) => records::Ty::I8,
                (Ty::U16, _) => records::Ty::U16,
                (Ty::I16, _) => records::Ty::I16,
                (Ty::U32, _) => records::Ty::U32,
                (Ty::I32, _) => records::Ty::I32,
                (Ty::F32, _) => records::Ty::F32,
                _ => return None,
            };
            Some(records::Field {
                key: c.key.clone(),
                label: e.label.clone(),
                group: e.group,
                unit: e.unit,
                offset: c.off,
                ty,
                min: e.range.map(|r| r.0),
                max: e.range.map(|r| r.1),
            })
        })
        .collect()
}

/// The editable values whose reader is traced but whose reaction to an **unusual** value is not (docs/modding/career.md,
/// "Experimental values"): the game reads a table or array of a fixed size with them, or a range the trace covers is
/// narrower than the one the record's type allows. Studio labels these Experimental in the Data grid and on the command
/// line; every other editable career value is **traced** for any value its type holds. `key` is a field's key with its
/// numbers written as `#` (`race.#.laps`). Marked from the traced ranges in docs/formats/career-1.md and career-2.md,
/// not from a probe of the original's reaction.
pub const UNTRACED: &[(&str, &str, &str)] = &[
    (
        "event",
        "traffic",
        "the race's traffic level picks a row of the traffic tables; levels 0 to 3 are the traced ones",
    ),
    (
        "event",
        "throttle",
        "the AI throttle level picks one of four caps (0.93, 0.97, 1.0, 1.0, 0x783A28); no bound on it was traced",
    ),
    (
        "event",
        "race.#.laps",
        "the standings and the lap chart are traced for up to 21 laps (10 or 11 rows in the chart); the field holds up to 99",
    ),
    (
        "stage",
        "skill.#",
        "the opponents' skill is traced from 0 to 10 (the car pick compares it with scaled ratings); other values are not",
    ),
    (
        "track",
        "drag_fill_m.#",
        "the drag set-up fill's step is traced at 31 m; what 0x42E4A0 does with a very small or large step is not",
    ),
];

/// Why a value of `kind`'s field `key` is experimental, or `None` when its reader is traced for any value
/// ([`UNTRACED`]).
pub fn untraced(kind: &str, key: &str) -> Option<&'static str> {
    let shape: String =
        key.split('.').map(|w| if !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()) { "#" } else { w }).collect::<Vec<_>>().join(".");
    UNTRACED.iter().find(|(k, f, _)| *k == kind && *f == shape).map(|(_, _, why)| *why)
}

// ---- the string pool and the names ------------------------------------------------------------------------------

/// The career's string pool: NUL-terminated strings laid end to end. The kind takes it only when every string is
/// printable ASCII and none repeats, so a text names its offset (and the other way round); the first string is empty.
pub struct Pool {
    pub strings: Vec<String>,
    by_off: HashMap<u32, usize>,
    off_of: HashMap<String, u32>,
}

impl Pool {
    fn from_strings(strings: Vec<String>) -> Option<Pool> {
        let (mut by_off, mut off_of) = (HashMap::new(), HashMap::new());
        let mut at = 0u32;
        for (i, s) in strings.iter().enumerate() {
            if !s.bytes().all(|b| (0x20..0x7F).contains(&b)) || off_of.insert(s.clone(), at).is_some() {
                return None;
            }
            by_off.insert(at, i);
            at += s.len() as u32 + 1;
        }
        (strings.first().is_some_and(String::is_empty) && at <= 0x1_0000).then_some(Pool { strings, by_off, off_of })
    }

    /// The pool of a chunk body, when the kind can take it.
    pub fn from_body(body: &[u8]) -> Option<Pool> {
        let (&0, rest) = body.split_last().map(|(l, r)| (l, r))? else { return None };
        let strings: Option<Vec<String>> =
            rest.split(|&b| b == 0).map(|s| std::str::from_utf8(s).ok().map(str::to_string)).collect();
        // `rest` ends with the last string's text (its NUL was split off), so every piece is a string.
        Pool::from_strings(strings?)
    }

    pub fn body(&self) -> Vec<u8> {
        let mut v = Vec::new();
        for s in &self.strings {
            v.extend_from_slice(s.as_bytes());
            v.push(0);
        }
        v
    }

    fn text(&self, at: u32) -> Option<&str> {
        self.by_off.get(&at).map(|&i| self.strings[i].as_str())
    }

    fn offset(&self, s: &str) -> Option<u32> {
        self.off_of.get(s).copied()
    }
}

/// The text at `at` in a pool body as the game reads it (up to the NUL; empty past the end).
pub fn pool_string(pool: &[u8], at: usize) -> String {
    if at >= pool.len() {
        return String::new();
    }
    let end = pool[at..].iter().position(|&b| b == 0).map_or(pool.len(), |e| at + e);
    String::from_utf8_lossy(&pool[at..end]).into_owned()
}

fn pool_text(strings: &[String]) -> String {
    let mut s = format!("schema = \"{SCHEMA}0\"\nstrings = [\n");
    for t in strings {
        s.push_str("  ");
        s.push_str(&crate::text::toml_string(t));
        s.push_str(",\n");
    }
    s.push_str("]\n");
    s
}

fn parse_pool(text: &str) -> Result<Pool, String> {
    let fast = (|| {
        let mut lines = text.lines();
        let mut out = Vec::new();
        let mut schema = false;
        for l in lines.by_ref() {
            let t = l.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if let Some(v) = t.strip_prefix("schema") {
                schema = v.trim().strip_prefix('=')?.trim().starts_with(&format!("\"{SCHEMA}"));
                continue;
            }
            if t == "strings = [" {
                break;
            }
            return None;
        }
        for l in lines {
            let t = l.trim();
            if t == "]" {
                return schema.then_some(out);
            }
            let q = t.strip_suffix(',').unwrap_or(t);
            let q = q.strip_prefix('"')?.strip_suffix('"')?;
            if q.contains(['"', '\\']) {
                return None;
            }
            out.push(q.to_string());
        }
        None
    })();
    let strings = match fast {
        Some(s) => s,
        None => {
            let doc = crate::text::parse_toml(text).map_err(|r| r.to_string())?;
            if !doc.get("schema").and_then(|v| v.as_str()).is_some_and(|s| s.starts_with(SCHEMA)) {
                return Err(format!("schema: {SCHEMA}x is needed"));
            }
            let list = doc.get("strings").and_then(|v| v.as_array()).ok_or("strings: a list of texts is needed")?;
            list.iter()
                .map(|v| v.as_str().map(str::to_string).ok_or_else(|| "strings: texts are needed".to_string()))
                .collect::<Result<Vec<_>, _>>()?
        }
    };
    Pool::from_strings(strings).ok_or_else(|| "CRR.14 strings: printable ASCII, none twice, the first empty".to_string())
}

/// What a hash is called: the names the career's own tables and the car types give, and the event markers.
fn dictionary(pool: &Pool, names: &[String]) -> HashMap<u32, String> {
    let mut d: HashMap<u32, String> = HashMap::new();
    let mut add = |s: &str| {
        if !s.is_empty() && s.bytes().all(|b| (0x21..0x7F).contains(&b)) && !looks_hex(s) {
            d.entry(bin_hash(s)).or_insert_with(|| s.to_string());
        }
    };
    for s in &pool.strings {
        add(s);
    }
    for s in names {
        add(s);
    }
    add("RANDOM");
    for n in 0..=199 {
        add(&format!("EV_{n:02}"));
    }
    d
}

/// A name that would read back as a hash (`0x` and eight hex digits).
fn looks_hex(s: &str) -> bool {
    s.len() == 10 && s.starts_with("0x") && s[2..].bytes().all(|b| b.is_ascii_hexdigit())
}

// ---- writing a record -------------------------------------------------------------------------------------------

struct Names<'a> {
    pool: Option<&'a Pool>,
    dict: &'a HashMap<u32, String>,
}

fn u32_at(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn clean_text(b: &[u8]) -> Option<&str> {
    well_formed_text(b).or_else(|| {
        let p = b.iter().position(|&x| x == 0)?;
        b[..p].iter().all(|&x| (0x20..0x7F).contains(&x)).then(|| std::str::from_utf8(&b[..p]).ok()).flatten()
    })
}

/// The text of a cell as a name: a pool text or the text field.
fn cell_text(c: &Cell, b: &[u8], n: &Names) -> Option<String> {
    match c.ty {
        Ty::Pool => n.pool?.text(u32::from(u16::from_le_bytes([b[0], b[1]]))).map(str::to_string),
        Ty::Text(_) => clean_text(b).map(str::to_string),
        _ => None,
    }
}

/// Which part of an event holds the goals or the opponents: the view whose cells every byte of the record can be
/// written in (an opponent's name must be a pool string).
fn view_of(rec: &[u8], pool: Option<&Pool>) -> View {
    let (goals, opps) = (rec[0x35], rec[0x7C]);
    if opps != 0 && goals == 0 {
        let ok = pool.is_some_and(|p| {
            (0..5).all(|k| {
                let at = 0x40 + 12 * k;
                let off = u32::from(u16::from_le_bytes([rec[at], rec[at + 1]]));
                off == 0 || p.text(off).is_some()
            })
        });
        if ok {
            return View::Opponents;
        }
    } else if goals != 0 && opps == 0 {
        return View::Goals;
    }
    View::Plain
}

fn write_record(t: Table, rec: &[u8], n: &Names, out: &mut String) {
    use std::fmt::Write;
    let view = if t == Table::Event { view_of(rec, n.pool) } else { View::Plain };
    let l = layout(t, view);
    match view {
        View::Opponents => out.push_str("area = \"opponents\"\n"),
        View::Goals => out.push_str("area = \"goals\"\n"),
        View::Plain => {}
    }
    for c in &l.cells {
        let b = &rec[c.off..c.off + c.ty.len()];
        let zero = b.iter().all(|&x| x == 0);
        if let Some(of) = c.derive {
            let src = l.by_key.get(of).and_then(|&i| cell_text(&l.cells[i], &rec[l.cells[i].off..], n));
            let v = u32_at(b);
            if src.is_some_and(|s| bin_hash(&s) == v) {
                continue;
            }
            let _ = writeln!(out, "{} = \"0x{v:08X}\"", c.key);
            continue;
        }
        let w = |i: usize| b.get(i).copied().unwrap_or(0);
        match c.ty {
            Ty::Text(len) => {
                let text = clean_text(b);
                match text {
                    Some(s) => {
                        if !s.is_empty() {
                            let _ = writeln!(out, "{} = {}", c.key, crate::text::toml_string(s));
                        }
                        let tail = &b[s.len() + 1..];
                        if tail.iter().any(|&x| x != 0) {
                            let hex: String = tail.iter().map(|x| format!("{x:02x}")).collect();
                            let _ = writeln!(out, "{}_tail = \"hex:{hex}\"", c.key);
                        }
                    }
                    None if zero => {}
                    None => {
                        let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
                        let _ = writeln!(out, "raw_{} = \"hex:{hex}\"", c.key);
                    }
                }
                let _ = len;
                continue;
            }
            _ if zero => continue,
            _ => {}
        }
        let _ = match c.ty {
            Ty::U8 => writeln!(out, "{} = {}", c.key, b[0]),
            Ty::I8 => writeln!(out, "{} = {}", c.key, b[0] as i8),
            Ty::U16 => writeln!(out, "{} = {}", c.key, u16::from_le_bytes([w(0), w(1)])),
            Ty::I16 => writeln!(out, "{} = {}", c.key, i16::from_le_bytes([w(0), w(1)])),
            Ty::U32 => writeln!(out, "{} = {}", c.key, u32_at(b)),
            Ty::I32 => writeln!(out, "{} = {}", c.key, u32_at(b) as i32),
            Ty::F32 => writeln!(out, "{} = {}", c.key, float::write_f32(f32::from_bits(u32_at(b)))),
            Ty::Hash => {
                let v = u32_at(b);
                match n.dict.get(&v) {
                    Some(s) => writeln!(out, "{} = {}", c.key, crate::text::toml_string(s)),
                    None => writeln!(out, "{} = \"0x{v:08X}\"", c.key),
                }
            }
            Ty::Pool => {
                let off = u32::from(u16::from_le_bytes([w(0), w(1)]));
                match n.pool.and_then(|p| p.text(off)) {
                    Some(s) => writeln!(out, "{} = {}", c.key, crate::text::toml_string(s)),
                    // Not a string of the pool: the kind never takes such a chunk, so a plain number is kept.
                    None => writeln!(out, "{} = {off}", c.key),
                }
            }
            Ty::Hex(_) => {
                let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
                writeln!(out, "{} = \"hex:{hex}\"", c.key)
            }
            Ty::Text(_) => unreachable!("handled above"),
        };
    }
}

fn table_text(t: Table, body: &[u8], n: &Names) -> String {
    let mut s = format!("schema = \"{SCHEMA}0\"\n");
    for r in body.chunks_exact(t.size()) {
        s.push_str(&format!("\n[[{}]]\n", t.array()));
        write_record(t, r, n, &mut s);
    }
    s
}

// ---- reading a record -------------------------------------------------------------------------------------------

fn parse_hash(v: &toml::Value, key: &str) -> Result<u32, String> {
    match v {
        toml::Value::Integer(i) => u32::try_from(*i).map_err(|_| format!("{key}: a hash is 0 to 4294967295")),
        toml::Value::String(s) if looks_hex(s) => {
            u32::from_str_radix(&s[2..], 16).map_err(|_| format!("{key}: not a hash"))
        }
        toml::Value::String(s) => {
            if s.is_empty() || !s.bytes().all(|b| (0x20..0x7F).contains(&b)) {
                return Err(format!("CRR.2 {key}: a name of printable ASCII or 0x<hex> is needed"));
            }
            Ok(bin_hash(s))
        }
        _ => Err(format!("{key}: a name or a hash is needed")),
    }
}

fn read_record(t: Table, kvs: &Kvs, pool: Option<&Pool>) -> Result<Vec<u8>, String> {
    let view = match kvs.iter().find(|(k, _)| k == "area") {
        None => View::Plain,
        Some((_, v)) => match v.as_str() {
            Some("opponents") if t == Table::Event => View::Opponents,
            Some("goals") if t == Table::Event => View::Goals,
            _ => return Err("area: opponents or goals (events only)".into()),
        },
    };
    let l = layout(t, view);
    let mut rec = vec![0u8; l.size];
    let mut seen = vec![false; l.cells.len()];
    let mut texts: Vec<Option<String>> = vec![None; l.cells.len()];
    let mut tails: Vec<(usize, &toml::Value)> = Vec::new();
    for (k, v) in kvs {
        if k == "schema" || k == "area" {
            continue;
        }
        if let Some(&i) = l.tail.get(k.as_str()) {
            tails.push((i, v));
            continue;
        }
        let (i, raw) = match (l.by_key.get(k.as_str()), l.raw.get(k.as_str())) {
            (Some(&i), _) => (i, false),
            (None, Some(&i)) => (i, true),
            _ => return Err(format!("CRR.13 {k}: no such field")),
        };
        if std::mem::replace(&mut seen[i], true) {
            return Err(format!("CRR.13 {k}: twice"));
        }
        let c = &l.cells[i];
        let at = c.off;
        if raw {
            let n = c.ty.len();
            let b = v.as_str().and_then(unhex).filter(|b| b.len() == n);
            let b = b.ok_or_else(|| format!("{k}: {n} bytes as hex: text are needed"))?;
            rec[at..at + n].copy_from_slice(&b);
            continue;
        }
        match c.ty {
            Ty::U8 => rec[at] = int_in(v, 0, 255, k)? as u8,
            Ty::I8 => rec[at] = int_in(v, -128, 127, k)? as i8 as u8,
            Ty::U16 => rec[at..at + 2].copy_from_slice(&(int_in(v, 0, 65535, k)? as u16).to_le_bytes()),
            Ty::I16 => rec[at..at + 2].copy_from_slice(&(int_in(v, -32768, 32767, k)? as i16).to_le_bytes()),
            Ty::U32 => rec[at..at + 4].copy_from_slice(&(int_in(v, 0, i64::from(u32::MAX), k)? as u32).to_le_bytes()),
            Ty::I32 => {
                rec[at..at + 4].copy_from_slice(&(int_in(v, i64::from(i32::MIN), i64::from(i32::MAX), k)? as i32).to_le_bytes())
            }
            Ty::F32 => {
                let x = float::read_f32(v, Allow { nan: true, infinite: true }).map_err(|r| format!("{k}: {r}"))?;
                rec[at..at + 4].copy_from_slice(&x.to_le_bytes());
            }
            Ty::Hash => rec[at..at + 4].copy_from_slice(&parse_hash(v, k)?.to_le_bytes()),
            Ty::Pool => {
                let s = v.as_str().ok_or_else(|| format!("{k}: text of the string pool is needed"))?;
                let off = if s.is_empty() {
                    0
                } else {
                    pool.and_then(|p| p.offset(s))
                        .ok_or_else(|| format!("CRR.14 {k}: {s:?} is not a string of the pool"))?
                };
                rec[at..at + 2].copy_from_slice(&(off as u16).to_le_bytes());
                texts[i] = Some(s.to_string());
            }
            Ty::Text(n) => {
                let s = v.as_str().ok_or_else(|| format!("{k}: text is needed"))?;
                if s.len() >= n || !s.bytes().all(|b| (0x20..0x7F).contains(&b)) {
                    return Err(format!("CRR.2 {k}: at most {} printable ASCII characters", n - 1));
                }
                rec[at..at + s.len()].copy_from_slice(s.as_bytes());
                texts[i] = Some(s.to_string());
            }
            Ty::Hex(n) => {
                let b = v.as_str().and_then(unhex).filter(|b| b.len() == n);
                let b = b.ok_or_else(|| format!("{k}: {n} bytes as hex: text are needed"))?;
                rec[at..at + n].copy_from_slice(&b);
            }
        }
    }
    for (i, v) in tails {
        let c = &l.cells[i];
        let n = c.ty.len();
        let used = texts[i].as_ref().map_or(0, String::len);
        let want = n - used - 1;
        let mut buf = vec![0u8; want];
        let ok = v.as_str().is_some_and(|s| unhex_into(s.as_bytes(), &mut buf).is_some());
        if !ok {
            return Err(format!("{}_tail: {want} bytes as hex: text are needed", c.key));
        }
        rec[c.off + used + 1..c.off + n].copy_from_slice(&buf);
    }
    for (i, c) in l.cells.iter().enumerate() {
        let Some(of) = c.derive else { continue };
        if seen[i] {
            continue;
        }
        let src = l.by_key.get(of).copied().and_then(|j| texts[j].clone()).unwrap_or_default();
        rec[c.off..c.off + 4].copy_from_slice(&bin_hash(&src).to_le_bytes());
    }
    Ok(rec)
}

fn parse_table(t: Table, text: &str, pool: Option<&Pool>) -> Result<Vec<u8>, String> {
    if t.pooled() && pool.is_none() {
        return Err("CRR.14 no pool.toml for a table that names pool strings".into());
    }
    let (top, secs) = crate::cars::sections(text, t.array())?;
    if let Some((k, _)) = top.iter().find(|(k, _)| k != "schema") {
        return Err(format!("{k}: outside the [[{}]] tables", t.array()));
    }
    if let Some((_, v)) = top.first()
        && !v.as_str().is_some_and(|s| s.starts_with(SCHEMA))
    {
        return Err(format!("schema: {SCHEMA}x is needed"));
    }
    let mut body = Vec::with_capacity(secs.len() * t.size());
    for s in &secs {
        body.extend(read_record(t, s, pool)?);
    }
    Ok(body)
}

// ---- items <-> payloads -----------------------------------------------------------------------------------------

/// The payload an item stands for: the chunk's body (the tricks' without their fill).
pub fn payload(items: &dyn crate::graduate::ItemSet, path: &str) -> Result<Vec<u8>, String> {
    let bytes = items.get(path).ok_or_else(|| format!("no item {path}"))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| format!("{path}: not UTF-8 text"))?;
    let ctx = |e: String| format!("{path}: {e}");
    if path == POOL_ITEM {
        return Ok(parse_pool(text).map_err(ctx)?.body());
    }
    let t = Table::of_item(path).ok_or_else(|| format!("{path}: not an item of the career kind"))?;
    let pool = if t.pooled() {
        let p = items.get(POOL_ITEM).ok_or_else(|| format!("{path}: no pool.toml"))?;
        let p = std::str::from_utf8(&p).map_err(|_| "pool.toml: not UTF-8 text".to_string())?;
        Some(parse_pool(p).map_err(|e| format!("pool.toml: {e}"))?)
    } else {
        None
    };
    parse_table(t, text, pool.as_ref()).map_err(ctx)
}

/// The chunk body of an item's payload.
pub fn body(payload: Vec<u8>, path: &str) -> Vec<u8> {
    if Table::of_item(path) == Some(Table::Trick) {
        let mut b = vec![0x11u8; TRICK_FILL];
        b.extend(payload);
        b
    } else {
        payload
    }
}

// ---- what is claimed --------------------------------------------------------------------------------------------

/// What the walk of one GLOBALB file needs to know to claim the career chunks.
pub struct Plan {
    pool: Option<Pool>,
    dict: HashMap<u32, String>,
}

/// One claimed chunk: its items and the payload each stands for.
pub struct Claimed {
    pub items: Vec<String>,
    pub entries: Vec<(String, Vec<u8>)>,
}

impl Plan {
    /// The plan for `data` (`GLOBALB.BUN`), or None when the kind takes no career chunk of it: `lzc` (the game's
    /// own copy, `GlobalB.lzc`) must unpack to as many bytes as `data` has.
    pub fn new(data: &[u8], lzc: Option<&[u8]>) -> Option<Plan> {
        let l = lzc?;
        if l.len() < 16 || &l[..4] != b"JDLZ" || u32::from_le_bytes([l[8], l[9], l[10], l[11]]) as usize != data.len() {
            return None;
        }
        let mut pool = None;
        let mut names: Vec<String> = Vec::new();
        crate::cars::walk(data, 0, data.len(), "", &mut |path, id, container, body| {
            let in_first = first_container(path);
            if in_first && id == POOL_ID && pool.is_none() {
                pool = Pool::from_body(body);
            } else if !container && path == "0x00034600" {
                // The car type names (the 32 bytes at the start of each 0x890 record, after the 8-byte fill).
                if body.len() > 8 {
                    for r in body[8..].chunks_exact(records::CAR_SIZE) {
                        if let Some(s) = well_formed_text(&r[..32]) {
                            names.push(s.to_string());
                        }
                    }
                }
            } else if in_first && matches!(id, 0x34A14 | 0x34A16 | 0x34A12) {
                let size = if id == 0x34A14 { 0x44 } else if id == 0x34A16 { 0x40 } else { 0xA0 };
                for r in body.chunks_exact(size) {
                    if let Some(s) = well_formed_text(&r[..32]) {
                        names.push(s.to_string());
                    }
                }
            }
        });
        let empty = Pool::from_strings(vec![String::new()])?;
        let dict = dictionary(pool.as_ref().unwrap_or(&empty), &names);
        Some(Plan { pool, dict })
    }

    fn names(&self) -> Names<'_> {
        Names { pool: self.pool.as_ref(), dict: &self.dict }
    }

    /// Whether the chunk at `path` (the walk's path, `0x80034A10/0x00034A11`) is one the kind takes.
    pub fn claim(&self, path: &str, id: u32, body: &[u8]) -> Option<Claimed> {
        let child = |id: u32| path == format!("0x80034A10/0x{id:08X}");
        if child(POOL_ID) && id == POOL_ID {
            self.pool.as_ref()?;
            return Some(Claimed { items: vec![POOL_ITEM.into()], entries: vec![(POOL_ITEM.into(), body.to_vec())] });
        }
        let t = TABLES.iter().copied().find(|t| {
            t.chunk() == id
                && if t.in_container() { child(id) } else { path == format!("0x{id:08X}") }
        })?;
        let rec = if t == Table::Trick {
            if body.len() < TRICK_FILL || body[..TRICK_FILL].iter().any(|&b| b != 0x11) {
                return None;
            }
            &body[TRICK_FILL..]
        } else {
            body
        };
        if rec.is_empty() || rec.len() % t.size() != 0 {
            return None;
        }
        if t.pooled() {
            let pool = self.pool.as_ref()?;
            if !pool_refs_ok(t, rec, pool) {
                return None;
            }
        }
        Some(Claimed { items: vec![t.item().into()], entries: vec![(t.item().into(), rec.to_vec())] })
    }

    /// The text of an item.
    pub fn text(&self, item: &str, payload: &[u8]) -> Vec<u8> {
        if item == POOL_ITEM {
            let strings = Pool::from_body(payload).map(|p| p.strings).unwrap_or_default();
            return pool_text(&strings).into_bytes();
        }
        match Table::of_item(item) {
            Some(t) => table_text(t, payload, &self.names()).into_bytes(),
            None => payload.to_vec(),
        }
    }
}

/// Whether `path` is the first career container's child (the game reads only the first).
fn first_container(path: &str) -> bool {
    path.starts_with("0x80034A10/") && !path.contains('#')
}

/// Every pool reference of a record of `t` that the text form carries as a string is a string of the pool.
fn pool_refs_ok(t: Table, recs: &[u8], pool: &Pool) -> bool {
    let l = layout(t, View::Plain);
    let refs: Vec<usize> = l.cells.iter().filter(|c| c.ty == Ty::Pool).map(|c| c.off).collect();
    recs.chunks_exact(t.size()).all(|r| {
        refs.iter().all(|&at| {
            let off = u32::from(u16::from_le_bytes([r[at], r[at + 1]]));
            off == 0 || pool.text(off).is_some()
        })
    })
}

// ---- the game's own records, with their names ------------------------------------------------------------------

/// The records of overlay kind `kind` as the game reads them from `globalb` (GLOBALB's bytes, the same as the
/// unpacked `GlobalB.lzc`), each followed by its name where the record does not hold it: the pooled kinds' text
/// ([`records::record_name`]).
pub fn original_records(kind: &str, globalb: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let t = Table::of_kind(kind).ok_or_else(|| format!("`{kind}` is not a career record kind"))?;
    let mut pool: Vec<u8> = Vec::new();
    let mut found: Option<Vec<u8>> = None;
    crate::cars::walk(globalb, 0, globalb.len(), "", &mut |path, id, _container, body| {
        if t.in_container() {
            if first_container(path) {
                if id == POOL_ID {
                    pool = body.to_vec();
                } else if id == t.chunk() && found.is_none() {
                    found = Some(body.to_vec());
                }
            }
        } else if path == format!("0x{:08X}", t.chunk()) && found.is_none() {
            found = Some(body.to_vec());
        }
    });
    let mut body = found.ok_or_else(|| format!("no {} in the career data", t.array()))?;
    if t == Table::Trick {
        body.drain(..TRICK_FILL.min(body.len()));
    }
    // Track number 4400 has two identical records; an overlay names the number, so one row stands for both.
    let mut numbers = std::collections::HashSet::new();
    Ok(body
        .chunks_exact(t.size())
        .filter(|r| t != Table::Track || numbers.insert(u16::from_le_bytes([r[0x8A], r[0x8B]])))
        .map(|r| {
            let mut v = r.to_vec();
            if t.pooled() {
                v.extend_from_slice(pool_string(&pool, usize::from(u16::from_le_bytes([r[0], r[1]]))).as_bytes());
            }
            v
        })
        .collect())
}

/// A record's name as an overlay names it ([`records::record_name`]).
pub fn record_name(kind: &str, record: &[u8]) -> String {
    let Some(t) = Table::of_kind(kind) else { return String::new() };
    if record.len() < t.size() {
        return String::new();
    }
    match t {
        Table::Event | Table::Sponsor | Table::Challenge => String::from_utf8_lossy(&record[t.size()..]).into_owned(),
        Table::Stage => record[0].to_string(),
        Table::Milestone => records::name_of(record),
        Table::Pickup => record[3].to_string(),
        Table::Trick => record[4].to_string(),
        Table::Track => u16::from_le_bytes([record[0x8A], record[0x8B]]).to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests;
