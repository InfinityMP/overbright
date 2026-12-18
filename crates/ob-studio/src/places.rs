//! The places of the free-roam map as Studio's World overlay shows them (#183): the shops, the garage, the car
//! lots, the event starts, the hidden cash pickups and the engage tips, each with the name the game's records give it,
//! where the game puts its icon, and the Data row that holds it when it has one. Read only: nothing here writes.
//!
//! The records are those of docs/modding/asset-format/career.md §12 and docs/formats/career-2.md "Place markers": a
//! shop (0x34A12) names its route trigger (+0x3C, kind 14), an event (0x34A11) its start trigger (+0x28, kind 13), a
//! cash pickup (0x34A1E) its trigger (+0x08, kind 0x13) and a tip message (0x34A17, condition 15) its trigger
//! (+0x08, kind 0x12). The game puts a place's icon at the centre of the trigger's ground box (0x4EC8C0, 0x4B0670).
//!
//! Moving places (#183): the shops, the garage, the car lots and the event starts can be moved. A move is written as the
//! `place` overlay of the game side (`records/place.toml`, docs/modding/asset-format/career.md §12.5;
//! [`ob_assets::frontend::career::places`]): a [`Place`] knows the name the overlay goes by, the record the game
//! builds for it ([`Place::original`], what the entries' guards are written against), and what the overlay already
//! moved. The cash pickups and tips have no `place` overlay and stay where they are.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use glam::{Vec2, Vec3};
use ob_assets::frontend::career::triggers::{RouteTriggers, Trigger};
use ob_menus::frontend::career::CareerData;
use ob_menus::frontend::sms::condition;

use ob_asset_format::records::{self as rec, File};
use ob_assets::frontend::career::places as game;

use crate::records;

/// The overlay file of the moved places, a document of the mod's history.
pub const FILE: &str = "records/place.toml";

/// The region the places are in (the career's free roam, Bayview).
pub const REGION: &str = "L4RA";

/// What a place is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Shop,
    Garage,
    CarLot,
    EventStart,
    CashPickup,
    Tip,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Shop, Kind::Garage, Kind::CarLot, Kind::EventStart, Kind::CashPickup, Kind::Tip];

    /// The kind's name in the layer's list and key.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Shop => "Shops",
            Kind::Garage => "Garage",
            Kind::CarLot => "Car lots",
            Kind::EventStart => "Event starts",
            Kind::CashPickup => "Cash pickups",
            Kind::Tip => "Tips",
        }
    }

    /// One letter in the marker.
    pub fn letter(self) -> &'static str {
        match self {
            Kind::Shop => "S",
            Kind::Garage => "G",
            Kind::CarLot => "C",
            Kind::EventStart => "E",
            Kind::CashPickup => "$",
            Kind::Tip => "T",
        }
    }
}

/// The Data row a place opens: the record kind and the row's key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataRow {
    pub kind: &'static str,
    pub row: String,
}

/// One place.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub kind: Kind,
    /// The name the game's record has (`CC_CAR_LOT_1`, `S2_CIRCUIT_3`, `TIP_…`), with `+n` when events share the start.
    pub name: String,
    /// Where the game puts the icon (the centre of the trigger's ground box, at the trigger's height).
    pub at: Vec3,
    /// The Data row that holds the place's record; None for a place whose record has no Data kind (the shops and
    /// the tips: nothing in them can be changed yet).
    pub data: Option<DataRow>,
    /// The events that start here (names), for the board's selection.
    pub events: Vec<String>,
    /// The route trigger's name hash (+0x30).
    pub trigger: u32,
    /// The name the `place` overlay knows it by; None for the places no overlay can move (cash pickups, tips).
    pub record: Option<String>,
    /// The record the game builds for it unmoved ([`game::original_record`]); None until read from the install.
    pub original: Option<Vec<u8>>,
    /// Whether the place has a free-roam marker, so a heading applies (race starts have none).
    pub marker: bool,
    /// Why each event that starts here is open or locked, from the career check's rules.
    pub locks: Vec<Lock>,
}

/// One event's answer to "why is this locked" (docs/modding/career.md, "Reachability check").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    pub event: String,
    /// Whether the event can open in some play-through.
    pub reachable: bool,
    /// The lines: what opens it or what keeps it shut, each with the rule it follows or breaks by name.
    pub lines: Vec<String>,
}

/// A field of a moved place the window can edit, with whether it is experimental.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceField {
    pub key: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    /// What the game does with an unusual value was not traced: the field is labelled Experimental.
    pub experimental: bool,
    /// Only places with a free-roam marker.
    pub needs_marker: bool,
}

/// The editable fields of a place, in the order the window lists them. X and Y are what the drag changes (the game
/// side moves the trigger, its box, the marker, the emitters and the GPS point together: **traced** in career.md
/// §12); the height, the heading of the car's scene and the GPS point's offset are not covered by a trace of how
/// the game copes with an unusual value, so they are experimental.
pub const FIELDS: [PlaceField; 7] = [
    PlaceField { key: "x", label: "Position x", unit: "m", experimental: false, needs_marker: false },
    PlaceField { key: "y", label: "Position y", unit: "m", experimental: false, needs_marker: false },
    PlaceField { key: "z", label: "Height", unit: "m", experimental: true, needs_marker: false },
    PlaceField { key: "heading", label: "Heading of the car's scene", unit: "deg", experimental: true, needs_marker: true },
    PlaceField { key: "gps.x", label: "GPS point x from the place", unit: "m", experimental: true, needs_marker: false },
    PlaceField { key: "gps.y", label: "GPS point y from the place", unit: "m", experimental: true, needs_marker: false },
    PlaceField { key: "gps.z", label: "GPS point z from the place", unit: "m", experimental: true, needs_marker: false },
];

/// What the game does with an unusual value of a place's `field` was not traced: why, or None for a traced field.
pub fn untraced(field: &str) -> Option<&'static str> {
    FIELDS.iter().find(|f| f.key == field && f.experimental).map(|_| {
        "the place's trigger, marker and GPS point take it, but what the game does with an unusual value was not traced"
    })
}

impl Place {
    /// The Data row of the place's own record (where it stands); None for a place no overlay can move.
    pub fn place_row(&self) -> Option<DataRow> {
        self.record.clone().filter(|_| self.movable()).map(|row| DataRow { kind: records::PLACE, row })
    }

    /// Whether the overlay can move it (it has a name there and its record was read).
    pub fn movable(&self) -> bool {
        self.record.is_some() && self.original.is_some()
    }

    fn name(&self) -> &str {
        self.record.as_deref().unwrap_or("")
    }

    /// A field's value in the original record.
    pub fn original_value(&self, key: &str) -> Option<f64> {
        let f = rec::field(rec::PLACE, key)?;
        self.original.as_deref().map(|r| rec::read(f, r))
    }

    /// A field's value with `file`'s entry applied.
    pub fn value(&self, file: &File, key: &str) -> Option<f64> {
        file.get(self.name(), key).map(|e| e.value).or_else(|| self.original_value(key))
    }

    /// How far `file` moved the icon (x and y).
    pub fn shift(&self, file: &File) -> Vec2 {
        if !self.movable() {
            return Vec2::ZERO;
        }
        let d = |k| (self.value(file, k).unwrap_or(0.0) - self.original_value(k).unwrap_or(0.0)) as f32;
        Vec2::new(d("x"), d("y"))
    }

    /// Where the icon stands with `file`'s move.
    pub fn shown(&self, file: &File) -> Vec3 {
        self.at + self.shift(file).extend(0.0)
    }

    /// Whether `file` changes anything about the place.
    pub fn moved(&self, file: &File) -> bool {
        self.movable() && file.entries.iter().any(|e| e.record == self.name())
    }

    /// `file` with the icon at `to`: x and y change, the rest stays ([`game::move_icon`]).
    pub fn plan_move(&self, file: &File, to: Vec2) -> Result<File, String> {
        let (Some(name), Some(orig)) = (self.record.as_deref(), self.original.as_deref()) else {
            return Err(format!("{}: the game has no way to move this place", self.name));
        };
        game::move_icon(file, name, orig, self.at.truncate(), to)
    }

    /// `file` with one field set (a value equal to the original's removes the entry).
    pub fn plan_field(&self, file: &File, key: &str, value: f64) -> Result<File, String> {
        let Some(name) = self.record.as_deref() else { return Err(format!("{}: the game has no way to move this place", self.name)) };
        let guard = self.original_value(key).ok_or_else(|| format!("{key} is not a field of a place"))?;
        let mut out = file.clone();
        out.set(name, key, value, Some(guard)).map_err(|r| r.message)?;
        Ok(out)
    }

    /// `file` without the place's entries: it stands where the game puts it.
    pub fn plan_reset(&self, file: &File) -> File {
        let mut out = file.clone();
        out.entries.retain(|e| e.record != self.name());
        out
    }

    /// The label of the history step a move makes.
    pub fn step_label(&self, what: &str) -> String {
        format!("Move {} {what}", self.name)
    }
}

/// The overlay as the mod's file has it (an empty or absent file is an empty overlay; an unreadable one says why).
pub fn read_overlay(text: &str) -> Result<File, String> {
    records::read(rec::PLACE, text)
}

/// The overlay as the history writes it (empty when it says nothing).
pub fn write_overlay(file: &File) -> String {
    records::write(file)
}

fn centre(t: &Trigger) -> Vec3 {
    if t.min == Vec2::ZERO && t.max == Vec2::ZERO {
        return t.position;
    }
    let c = (t.min + t.max) * 0.5;
    Vec3::new(c.x, c.y, t.position.z)
}

/// The places as the career data and the route data have them, each movable one with the record the game builds.
fn read(root: &Path) -> Result<(CareerData, Vec<Place>)> {
    let data = CareerData::load(root).context("the career data")?;
    let mut places = from(
        &data,
        &RouteTriggers::load_kind(root, 14),
        &RouteTriggers::load_kind(root, 13),
        &RouteTriggers::load(root),
    );
    attach_records(root, &mut places);
    Ok((data, places))
}

/// The built records of every place the overlay can move, unmoved (the Data page's and the command line's rows).
pub fn originals(root: &Path) -> Result<Vec<Vec<u8>>> {
    Ok(read(root)?.1.into_iter().filter(Place::movable).filter_map(|p| p.original).collect())
}

/// The places of `root`'s career, in the order of their kinds and then of the records.
pub fn load(root: &Path) -> Result<Vec<Place>> {
    let (data, mut places) = read(root)?;
    attach_locks(&data, &mut places);
    Ok(places)
}

/// What the install adds to each place: the overlay's name for a race start (found from its trigger's hash) and the
/// record the game builds for each movable place.
fn attach_records(root: &Path, places: &mut [Place]) {
    for p in places.iter_mut().filter(|p| p.kind == Kind::EventStart) {
        p.record = game::start_name(p.trigger);
    }
    let names: Vec<String> = places.iter().filter_map(|p| p.record.clone()).collect();
    let originals = game::original_places(root, &names);
    for p in places.iter_mut() {
        let Some(o) = p.record.as_ref().and_then(|n| originals.iter().find(|o| &o.name == n)) else {
            p.record = None;
            continue;
        };
        p.original = Some(o.record.clone());
        p.marker = o.marker;
    }
}

/// Why each event that starts at a place is open or locked.
fn attach_locks(data: &CareerData, places: &mut [Place]) {
    let analysis = crate::career_check::Analysis::new(data);
    for p in places.iter_mut().filter(|p| p.kind == Kind::EventStart) {
        p.locks = p
            .events
            .iter()
            .filter_map(|n| data.events.iter().find(|e| &e.name == n))
            .map(|e| {
                let why = analysis.why(e.index);
                Lock { event: e.name.clone(), reachable: why.reachable, lines: why.reasons.iter().map(|r| r.line()).collect() }
            })
            .collect();
    }
}

/// The places from career data and the route triggers (`shops`: kind 14, `starts`: kind 13).
pub fn from(data: &CareerData, shops: &[Trigger], starts: &[Trigger], more: &RouteTriggers) -> Vec<Place> {
    let by = |l: &[Trigger]| -> HashMap<u32, Trigger> {
        let mut m = HashMap::new();
        for t in l {
            m.entry(t.name).or_insert(*t);
        }
        m
    };
    let (shops_by, starts_by) = (by(shops), by(starts));
    let mut out = vec![];
    for s in &data.shops {
        let Some(t) = shops_by.get(&s.trigger) else { continue };
        let kind = match s.kind {
            0 => Kind::Garage,
            4 => Kind::CarLot,
            _ => Kind::Shop,
        };
        out.push(Place {
            kind,
            name: s.name.clone(),
            at: centre(t),
            data: None,
            events: vec![],
            trigger: s.trigger,
            record: Some(s.name.clone()),
            original: None,
            marker: false,
            locks: vec![],
        });
    }
    // The events that start at one trigger are one place.
    let mut seen: Vec<u32> = vec![];
    for e in &data.events {
        if seen.contains(&e.marker) {
            continue;
        }
        let Some(t) = starts_by.get(&e.marker) else { continue };
        seen.push(e.marker);
        let names: Vec<String> = data.events.iter().filter(|o| o.marker == e.marker).map(|o| o.name.clone()).collect();
        let name = if names.len() > 1 { format!("{} +{}", names[0], names.len() - 1) } else { names[0].clone() };
        out.push(Place {
            kind: Kind::EventStart,
            name,
            at: centre(t),
            data: Some(DataRow { kind: records::EVENT, row: names[0].clone() }),
            events: names,
            trigger: e.marker,
            // The overlay names a race start by its trigger; the name is found when the install is read.
            record: None,
            original: None,
            marker: false,
            locks: vec![],
        });
    }
    for b in &data.banks {
        let Some(t) = more.banks().find(|t| t.name == b.trigger) else { continue };
        out.push(Place {
            kind: Kind::CashPickup,
            name: format!("Cash pickup {} (${})", b.flag, b.cash),
            at: centre(t),
            data: Some(DataRow { kind: records::PICKUP, row: b.flag.to_string() }),
            events: vec![],
            trigger: b.trigger,
            record: None,
            original: None,
            marker: false,
            locks: vec![],
        });
    }
    for t in more.tips() {
        let Some(m) = data.messages.iter().find(|m| m.condition == condition::TIP && m.value[0] == t.name) else {
            continue;
        };
        out.push(Place {
            kind: Kind::Tip,
            name: m.name.clone(),
            at: centre(t),
            data: None,
            events: vec![],
            trigger: t.name,
            record: None,
            original: None,
            marker: false,
            locks: vec![],
        });
    }
    out.sort_by_key(|p| p.kind);
    out
}

/// Why a place has no Data row, in words.
pub fn no_row(kind: Kind) -> &'static str {
    match kind {
        Kind::Tip => "Tips have no Data rows: nothing in a tip's record can be changed yet",
        _ => "This install has no record of this name, so it has no Data row",
    }
}

/// Why a place cannot be moved, in words.
pub fn no_move(kind: Kind) -> &'static str {
    match kind {
        Kind::CashPickup => "The game has no overlay that moves a cash pickup: its trigger stays where it is",
        Kind::Tip => "The game has no overlay that moves a tip: its trigger stays where it is",
        Kind::EventStart => "No name for this start's trigger is known (it is in neither series the overlay uses: EV_nn, EVENT_LOCATOR_nn), so the overlay cannot address it",
        _ => "This install has no place of this name to move",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn the_free_roam_places_are_all_there_with_names_and_rows() {
        let root = crate::testkit::game_root();
        let places = load(&root).expect("places");
        let n = |k: Kind| places.iter().filter(|p| p.kind == k).count();
        // 23 shops with a trigger: the garage, the three car lots and 19 others (docs/formats/career-2.md).
        assert_eq!((n(Kind::Garage), n(Kind::CarLot), n(Kind::Shop)), (1, 3, 19));
        assert_eq!(n(Kind::EventStart), 116, "the 116 start triggers that events use");
        assert_eq!(n(Kind::CashPickup), 59);
        assert!(n(Kind::Tip) > 0);
        assert!(places.iter().all(|p| !p.name.is_empty() && p.at.is_finite()));
        // Every event is at a start place and its row is the event's.
        let events: usize = places.iter().map(|p| p.events.len()).sum();
        assert_eq!(events, 222, "222 events have a start (the D-Day pair has none)");
        assert!(
            places
                .iter()
                .filter(|p| p.kind == Kind::EventStart)
                .all(|p| p.data.as_ref().is_some_and(|d| d.kind == records::EVENT))
        );
        assert!(
            places
                .iter()
                .filter(|p| p.kind == Kind::CashPickup)
                .all(|p| p.data.as_ref().is_some_and(|d| d.kind == records::PICKUP))
        );
        assert!(
            places
                .iter()
                .filter(|p| matches!(p.kind, Kind::Shop | Kind::Garage | Kind::CarLot | Kind::Tip))
                .all(|p| p.data.is_none())
        );
        let garage = places.iter().find(|p| p.kind == Kind::Garage).unwrap();
        assert_eq!(garage.name, "CRIB_1");
        // Moving: the places the overlay can move are movable, each with its built record; every event start has a
        // trigger name the overlay knows (EV_nn / EVENT_LOCATOR_nn), every event of it an answer.
        let movable = |k: Kind| places.iter().filter(|p| p.kind == k && p.movable()).count();
        assert_eq!((movable(Kind::Garage), movable(Kind::CarLot), movable(Kind::Shop)), (1, 3, 19));
        // 115 of the 116: the intro's STAGE_0_CIRCUIT_0 starts at a trigger (0x21E96A81) that is in neither name series
        // (EV_nn, EVENT_LOCATOR_nn), so the overlay has no name to give it; it stays where it is (open, career.md §12.4).
        assert_eq!(movable(Kind::EventStart), 115, "every event start but the intro's has a name the overlay knows");
        assert!(places.iter().any(|p| p.kind == Kind::EventStart && !p.movable() && p.events == ["STAGE_0_CIRCUIT_0"]));
        assert!(places.iter().filter(|p| matches!(p.kind, Kind::CashPickup | Kind::Tip)).all(|p| !p.movable()));
        assert!(garage.marker && !places.iter().find(|p| p.kind == Kind::EventStart).unwrap().marker);
        let locks: usize = places.iter().map(|p| p.locks.len()).sum();
        assert_eq!(locks, 222);
        // Every event of the career has its answer, from the same analysis as the board's cards.
        assert!(places.iter().flat_map(|p| &p.locks).any(|l| l.reachable && !l.lines.is_empty()));
        // A move of the garage round-trips through the overlay text and back to nothing.
        let f = garage.plan_move(&File::new(rec::PLACE), garage.at.truncate() + Vec2::new(5.0, -3.0)).unwrap();
        let f = read_overlay(&write_overlay(&f)).unwrap();
        assert_eq!(garage.shift(&f), Vec2::new(5.0, -3.0));
        assert!(garage.moved(&f));
        assert!(!garage.moved(&garage.plan_reset(&f)));
        assert_eq!(write_overlay(&garage.plan_reset(&f)), "");
    }

    #[test]
    fn a_place_without_a_box_takes_the_triggers_own_spot() {
        let t = Trigger {
            name: 1,
            position: Vec3::new(1.0, 2.0, 3.0),
            gps: Vec3::ZERO,
            min: Vec2::ZERO,
            max: Vec2::ZERO,
            polygon: [Vec2::ZERO; 16],
            points: 0,
        };
        assert_eq!(centre(&t), Vec3::new(1.0, 2.0, 3.0));
        let t = Trigger { min: Vec2::new(0.0, 10.0), max: Vec2::new(4.0, 20.0), ..t };
        assert_eq!(centre(&t), Vec3::new(2.0, 15.0, 3.0));
    }
}
