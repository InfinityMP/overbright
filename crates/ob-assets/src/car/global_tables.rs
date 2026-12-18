//! The tables of GLOBALB a headless program needs to build a car's world (the server's time trials, #729): read with the
//! asset layer as `Game::new` reads them at its start, with no window, graphics or audio. The game keeps its own copies
//! in `GameData` (and the career's rest in `CareerData`); the track table is read by the same function
//! ([`ob_map::frontend::career::Track::parse_table`]).
use super::{CarType, parse_car_types, shared_file};
use std::sync::Arc;
use anyhow::{Context, Result};
use ob_formats::formats::bundle::chunks;
use ob_formats::formats::parts::PartDb;
use ob_map::frontend::career::Track;
use std::path::Path;

/// GLOBALB's career chunk and the track table's chunk id (as `CareerData::load` reads them).
const CAREER: u32 = 0x8003_4A10;
const TRACK_TABLE: u32 = 0x34201;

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
        let lzc = ob_core::game_fs::read(root, "GLOBAL/GlobalB.lzc")?;
        let data = ob_formats::formats::jdlz::decompress(&lzc)?;
        let career = chunks(&data, 0).find(|c| c.id == CAREER).context("GlobalB.lzc has no career chunk")?;
        let table = chunks(&data, 0).find(|c| c.id == TRACK_TABLE).context("GlobalB.lzc has no track table")?;
        let packages = career.child(0x34A15).map(|c| crate::performance::parse(c.body)).unwrap_or_default();
        let tuning = career.child(0x34A1A).map(|c| crate::tuning::parse(c.body)).unwrap_or_default();
        let globalb = shared_file(&ob_core::game_fs::path(root, "GLOBAL/GLOBALB.BUN"))?;
        Ok(GlobalTables {
            tracks: Track::parse_table(table.body),
            parts: PartDb::load(&globalb)?,
            car_types: parse_car_types(&globalb)?,
            globalb: globalb.clone(),
            packages,
            tuning,
        })
    }
}
