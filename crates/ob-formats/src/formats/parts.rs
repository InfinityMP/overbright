//! The car part database (GLOBALB chunk 0x80034602), as the loader at
//! 0x636CDB lays it out. Its children follow each other in this order and
//! are read from right after their 8-byte headers (not 16-byte aligned):
//!
//! | child   | what |
//! |---------|------|
//! | 0x34603 | header: per table a pointer slot and a count (0x3C bytes) |
//! | 0x34606 | string pool, dword aligned; model names index it by dword |
//! | 0x3460C | attribute lists: `i16 count`, then `count` u16 attribute indices |
//! | 0x34605 | attributes, 8 bytes: `u32 key hash, u32 value` |
//! | 0x3460A | model records, 0x24 bytes (see [`Model`]) |
//! | 0x3460B | u32 group hashes: a car's name or a shared group; part +7 indexes it |
//! | 0x34604 | parts, 0x0E bytes (see [`Part`]) |

use anyhow::{Context, Result, bail};

use super::bundle::Chunk;
use super::reader::{FormatResult, Reader};
pub use super::part_data::*;

impl PartDb {
    /// Parse the 0x80034602 chunk.
    pub fn parse(db: Chunk) -> Result<PartDb> {
        let mut parts = Vec::new();
        let mut models = Vec::new();
        let mut attributes = Vec::new();
        let mut lists = Vec::new();
        let mut strings = Vec::new();
        let mut groups = Vec::new();
        for c in db.children() {
            let b = Reader::new(c.body);
            match c.id {
                0x34604 => {
                    parts = b.map_records(0x0E, |r| {
                        let kind = r.u8_at(5)?;
                        Ok(Part {
                            hash: r.u32_at(0)?,
                            slot: r.u8_at(4)?,
                            kind: kind & 0x1F,
                            level: kind >> 5,
                            group: r.u8_at(7)?,
                            flag: r.u8_at(6)?,
                            name: r.u16_at(8)?,
                            attributes: r.u16_at(0x0A)?,
                            model: r.u16_at(0x0C)?,
                        })
                    })?
                }
                0x3460A => {
                    models = b.map_records(0x24, |r| {
                        let mut names = [[0u32; 4]; 2];
                        for (g, row) in names.iter_mut().enumerate() {
                            for (i, v) in row.iter_mut().enumerate() {
                                *v = r.u32_at(4 + g * 16 + i * 4)?;
                            }
                        }
                        Ok(Model { named: r.u8_at(0)? != 0, middle: r.u16_at(2)?, names })
                    })?
                }
                0x34605 => attributes = b.map_records(8, |r| Ok((r.u32_at(0)?, r.u32_at(4)?)))?,
                0x3460C => lists = b.map_records(2, |r| r.u16_at(0))?,
                0x34606 => strings = c.body.to_vec(),
                0x3460B => groups = b.map_records(4, |r| r.u32_at(0))?,
                _ => {}
            }
        }
        if parts.is_empty() {
            bail!("part database without parts");
        }
        let mut out = PartDb::default();
        (out.parts, out.models, out.attributes) = (parts, models, attributes);
        (out.lists, out.strings, out.groups) = (lists, strings, groups);
        Ok(out)
    }

    /// Find the database and the slot groups (0x34607) in GLOBALB.BUN and
    /// parse them.
    pub fn load(globalb: &[u8]) -> Result<PartDb> {
        let db = super::bundle::chunks(globalb, 0).find(|c| c.id == 0x8003_4602).context("no part database")?;
        let mut db = PartDb::parse(db)?;
        let slots = super::bundle::chunks(globalb, 0).find(|c| c.id == 0x34607).context("no slot groups")?;
        let (defaults, overrides) = slots.body.split_at(0x550.min(slots.body.len()));
        db.slot_groups = Reader::new(defaults).map_records(8, |r| Ok([r.u32_at(0)?, r.u32_at(4)?]))?;
        db.group_overrides = Reader::new(overrides).map_records(16, |r| Ok((r.u32_at(0)?, r.u32_at(4)?, [r.u32_at(8)?, r.u32_at(12)?])))?;
        Ok(db)
    }
}

impl CostTable {
    pub fn parse(body: &[u8]) -> CostTable {
        let level = |r: &Reader<'_>, l: usize| -> FormatResult<CostLevel> {
            let at = 4 + l * 12;
            Ok(CostLevel { points: r.i16_at(at)?, price: r.i16_at(at + 2)?, unlock: r.u8_at(at + 4)?, level: r.u8_at(at + 5)? as i8, unlock_value: r.u32_at(at + 8)? })
        };
        // Whole 0x28-byte records: no read fails.
        let categories = Reader::new(body).map_records(0x28, |r| Ok([level(&r, 0)?, level(&r, 1)?, level(&r, 2)?])).unwrap_or_default();
        CostTable { categories }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// `parts_for` walks the parts as repeated `find_after` calls do.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn parts_for_matches_find_after() {
        let root = crate::testkit::game_root();
        let db = PartDb::load(&std::fs::read(root.join("GLOBAL/GLOBALB.BUN")).unwrap()).unwrap();
        for car in ["240SX", "350Z", "COROLLA", "ESCALADE", "HUMMER", "NAVIGATOR", "GTO", "MIATA", "IMPREZAWRX"] {
            for slot in 0..SLOT_TYPES.len() {
                let mut walk = Vec::new();
                let mut after = None;
                while let Some(p) = db.find_after(car, slot, after) {
                    after = Some(p);
                    walk.push(p as *const Part);
                }
                let one: Vec<*const Part> = db.parts_for(car, slot).into_iter().map(|p| p as *const Part).collect();
                assert_eq!(one, walk, "{car} slot {slot:#x}");
            }
        }
    }
}

