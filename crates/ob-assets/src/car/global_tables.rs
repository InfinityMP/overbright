//! The tables of GLOBALB a headless program needs to build a car's world (the server's time trials, #729): read with the
//! asset layer as `Game::new` reads them at its start, with no window, graphics or audio. The game keeps its own copies
//! in `GameData` (and the career's rest in `CareerData`); the track table is read by the same function
//! ([`ob_map::frontend::career::Track::parse_table`]).
use super::{CarType, parse_car_types, shared_file};
use std::sync::Arc;
use anyhow::Result;
use ob_asset_format::game_tables::{CareerFile, part_db};
use ob_formats::formats::part_data::PartDb;
use ob_map::frontend::career::Track;
use std::path::Path;

/// What a time trial's world is built from, read from a game folder.
pub struct GlobalTables {
    /// The race tracks in table order.
    pub tracks: Vec<Track>,
    pub parts: PartDb,
    pub car_types: Vec<CarType>,
    /// GLOBALB.BUN's bytes (the style tricks and the AI's tables are read from them by the layers above).
    pub globalb: Arc<Vec<u8>>,
    pub packages: Vec<crate::performance::Package>,
    pub tuning: Vec<crate::tuning::Unlock>,
}

impl GlobalTables {
    /// Reads the tables of the game folder `root` (GLOBAL/GlobalB.lzc and GLOBAL/GLOBALB.BUN).
    pub fn load(root: &Path) -> Result<GlobalTables> {
        // The region follows the CARS folder (the car lists and the world's shared textures).
        ob_core::region::init(root);
        let file = CareerFile::packed(root)?;
        let career = file.tables(&|_, body, _| body.into())?;
        let packages = career.package_records().map(crate::performance::parse).unwrap_or_default();
        let tuning = career.tuning_records().map(crate::tuning::parse).unwrap_or_default();
        let globalb = shared_file(&ob_core::game_fs::path(root, "GLOBAL/GLOBALB.BUN"))?;
        Ok(GlobalTables {
            tracks: Track::parse_table(&career.track_table()?),
            parts: part_db(&globalb)?,
            car_types: parse_car_types(&globalb)?,
            globalb: globalb.clone(),
            packages,
            tuning,
        })
    }
}
