//! The server's track data from the operator's own copy of the game (docs/developing/operator-data.md).
use crate::{TrackRules, TrackTable};
use ob_operator::{CopyError, OperatorCopy, OperatorData};
use std::path::Path;

/// The track data of the game's tables: the route length, whether a track runs both ways and the modes it runs, for the
/// minimum lap time, the route progress checks and the lobby's staged race.
pub fn track_table(data: &OperatorData) -> TrackTable {
    TrackTable(
        data.tracks()
            .map(|t| {
                let modes = data.track(t.number).map_or(0, |g| TrackRules::modes_of(g.hidden, |rt| g.runs_race_type(rt)));
                (u32::from(t.number), TrackRules { length_m: t.length_m, reversible: t.reversible, modes })
            })
            .collect(),
    )
}

/// The server's car table (#760): the cars a player may drive, each held to [`crate::CarTable::believable`] of its
/// fully upgraded top speed.
pub fn car_table(data: &OperatorData) -> crate::CarTable {
    crate::CarTable(
        data.car_top_speeds()
            .into_iter()
            .map(|(car, top)| (car, crate::CarRules { max_speed_mps: crate::CarTable::believable(top) }))
            .collect(),
    )
}

/// Checks the operator's folder and reads the game's tables from it (`ob-server prepare`, and at the start of a server
/// that has `--game-dir`). The error says in plain words what is missing or different.
pub fn read_copy(dir: &Path) -> Result<OperatorData, CopyError> {
    OperatorData::load(OperatorCopy::open(dir)?)
}

/// The lines `ob-server prepare` prints for a prepared copy.
pub fn prepared_report(data: &OperatorData) -> Vec<String> {
    let table = track_table(data);
    vec![
        format!("game data: {} (checked)", data.copy().edition()),
        format!("folder: {}", data.copy().root().display()),
        format!("data hash: {:016x} (a run's data= must equal it)", data.copy().data_hash()),
        format!(
            "tracks: {} ({} run both ways); minimum lap time and route progress checks are on",
            table.0.len(),
            table.0.values().filter(|t| t.reversible).count()
        ),
    ]
}
