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
