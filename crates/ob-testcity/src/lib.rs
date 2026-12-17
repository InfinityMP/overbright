//! The test city (issue #92): a small world made entirely from our own work.
//!
//! Everything here is generated from numbers in this source: boxes, planes, flat and patterned colours, hash names that
//! start with `TC_`. Nothing is read from the original game or derived from its files, and no input file is read at all.
//! The output is licensed like the rest of Overbright (GPL-3.0-or-later); a set built from it carries that licence.
//!
//! The engine's readers take the original's chunk layouts, so the generator writes those layouts: every reader runs
//! unchanged on our own bytes. Slice 1 writes the world's two track files ([`world`]): `TRACKS/L4RA.BUN` and
//! `TRACKS/STREAML4RA.BUN`; slice 2 the roads, AI route and start grid ([`routes`]: `TRACKS/ROUTESL4RA/`) and the AI's
//! shared numbers ([`ai`]). The name is the one the engine knows; inside the generated folder it is the test city.
//!
//! Slice 3 writes a car ([`car`]: `GLOBAL/GLOBALB.BUN`, `CARS/TESTCAR/`, the shared car texture packs) with 2.8 g of
//! lateral grip, the grip the engine's racing-speed code assumes.
//!
//! The release never needs the city: this crate is a dev-dependency of the crates whose tests read it, and with no
//! generated folder present nothing in the game changes.

pub mod ai;
pub mod art;
pub mod car;
pub mod chunks;
pub mod routes;
pub mod world;

use std::path::Path;

/// The car-type table's chunk and its record size (the car loader's own).
pub const CAR_TYPES: u32 = 0x0003_4600;
pub const CAR_TYPE_SIZE: usize = 0x890;

/// The region name the test city is written under.
pub const REGION: &str = "L4RA";

/// The generated world's two files, as the original's `TRACKS/<REGION>.BUN` and `TRACKS/STREAM<REGION>.BUN`.
pub struct WorldFiles {
    pub track: Vec<u8>,
    pub stream: Vec<u8>,
}

/// The test city's world files (the same bytes on every run and every system).
pub fn world_files() -> WorldFiles {
    world::build()
}

/// Writes the city's files below `root` (`root/TRACKS/…`); `root` is created, nothing else is touched.
pub fn write_folder(root: &Path) -> std::io::Result<()> {
    let w = world_files();
    let dir = root.join("TRACKS");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(format!("{REGION}.BUN")), &w.track)?;
    std::fs::write(dir.join(format!("STREAM{REGION}.BUN")), &w.stream)?;
    let r = routes::build();
    let rdir = dir.join(format!("ROUTES{REGION}"));
    std::fs::create_dir_all(&rdir)?;
    std::fs::write(rdir.join(format!("Paths{}.bin", routes::TRACK)), &r.paths)?;
    std::fs::write(rdir.join(format!("Routes{}F.bin", routes::TRACK)), &r.routes)?;
    std::fs::write(rdir.join("TrackPosMarkersAll.bin"), &r.markers)?;
    for (path, bytes) in car::files() {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().expect("a folder"))?;
        std::fs::write(file, bytes)?;
    }
    Ok(())
}
