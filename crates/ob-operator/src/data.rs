//! The tables the simulation reads from the operator's copy, with no window, graphics or audio: read as the game reads
//! them at its start (`Game::new`), nothing of them kept beyond the process.
use crate::copy::{CopyError, OperatorCopy};
use ob_assets::car::global_tables::GlobalTables;
use ob_map::frontend::career::Track;
use ob_world::setup::TrialData;
use std::collections::BTreeMap;

/// What the server's checks need of one race track (the minimum lap time, the route progress, the directions offered).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackFacts {
    /// The game's track number.
    pub number: u16,
    /// One lap's route length in metres.
    pub length_m: u32,
    /// The track runs both ways.
    pub reversible: bool,
}

/// The game's tables, from the operator's copy.
pub struct OperatorData {
    copy: OperatorCopy,
    tracks: BTreeMap<u16, Track>,
    tables: GlobalTables,
    tricks: Vec<ob_sim::drift::TrickDef>,
}

impl OperatorData {
    /// Reads the tables from a checked copy.
    pub fn load(copy: OperatorCopy) -> Result<OperatorData, CopyError> {
        let mut tables = GlobalTables::load(copy.root()).map_err(|e| CopyError::Tables(format!("{e:#}")))?;
        let tracks = std::mem::take(&mut tables.tracks).into_iter().map(|t| (t.number, t)).collect();
        let tricks = ob_sim::drift::parse_tricks(&tables.globalb);
        Ok(OperatorData { copy, tracks, tables, tricks })
    }

    /// The checked copy.
    pub fn copy(&self) -> &OperatorCopy {
        &self.copy
    }

    /// The race tracks, by number.
    pub fn tracks(&self) -> impl Iterator<Item = TrackFacts> + '_ {
        self.tracks.values().map(|t| TrackFacts { number: t.number, length_m: t.length, reversible: t.reversible })
    }

    /// One track of the game's table.
    pub fn track(&self, number: u16) -> Option<&Track> {
        self.tracks.get(&number)
    }

    /// The names of the game's car types.
    pub fn car_names(&self) -> impl Iterator<Item = &str> {
        self.tables.car_types.iter().map(|t| t.name.as_str())
    }

    /// The cars a player can buy stock (the car lots' cars: no traffic car, no SUV), each with its performance class
    /// as the game rates the stock car (0 the fastest, 3 the slowest; `ob_assets::handling::setup_performance`), in
    /// the table's order. The server's time trials are per route and class.
    pub fn stock_cars(&self) -> Vec<(&str, usize)> {
        self.tables
            .car_types
            .iter()
            .filter(|t| t.stock_car && !t.suv)
            .map(|t| {
                let mut h = t.stock.clone();
                ob_assets::handling::setup_performance(&mut h, ob_core::race_mode::RaceMode::FreeRoam);
                (t.name.as_str(), h.performance_class)
            })
            .collect()
    }

    /// Each car a player can own (the car lots' cars, SUVs included; no traffic car) by its number in the table (the
    /// online profile's `car`), with the fastest its engine drives it on the flat in m/s: the drag-limited top speed
    /// (0x5B5940: where the drag passes the acceleration curve), stock and with every performance package fitted at
    /// level 3 (the performance ECUs take the record's limiter off), whichever is higher. The gearing's ceiling (top
    /// gear at its shift rpm, 0x5B5AC0) is not used: it sits at the table's 92-step cap for most cars and would tell
    /// them apart by nothing. The server's car table (#760) is made from it.
    pub fn car_top_speeds(&self) -> Vec<(u16, f32)> {
        let globalb = &self.tables.globalb;
        let packages = &self.tables.packages;
        let mut maxed = std::collections::BTreeSet::new();
        for category in 0..10u8 {
            ob_assets::performance::fit_category(&mut maxed, packages, category, 3);
        }
        let top = |mut h: ob_assets::handling::Handling| {
            ob_assets::handling::setup_performance(&mut h, ob_core::race_mode::RaceMode::FreeRoam);
            h.computed_top_speed
        };
        self.tables
            .car_types
            .iter()
            .enumerate()
            .filter(|(i, t)| t.stock_car && !t.traffic && *i <= usize::from(u16::MAX))
            .map(|(i, t)| {
                let stock = top(t.handling.clone());
                let upgraded = ob_assets::car::parse_car_type_upgraded(globalb, &t.name, packages, &|id| maxed.contains(&id))
                    .map_or(0.0, |u| top(u.handling));
                (i as u16, stock.max(upgraded))
            })
            .collect()
    }

    /// What a time trial's world is built from.
    pub fn trial_data(&self) -> TrialData<'_> {
        TrialData {
            root: self.copy.root(),
            parts: &self.tables.parts,
            car_types: &self.tables.car_types,
            tricks: &self.tricks,
            packages: &self.tables.packages,
            tuning: &self.tables.tuning,
        }
    }
}
