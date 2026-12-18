//! Which sections the game shows, depending on where the player is.
//!
//! Both tables live in the track's resident file (`TRACKS/L4RA.BUN`), inside
//! container 0x80034150:
//!
//! * 0x00034152 — one polygon per *drivable* section (its outline on the map).
//! * 0x00034153 — for each drivable section, the list of sections to load
//!   and draw while the player is inside it: its neighbours, the region's
//!   low-detail panorama section (`x99`), and shared prop/texture sections
//!   (`X`/`Y`, numbers 2400+).

use anyhow::{Context, Result};
use glam::Vec2;

use super::bundle;
use super::reader::Reader;
use super::visibility_data::{DrivableBoundary, Visibility, VisibleSections};

pub const DRIVABLE_BOUNDARIES: u32 = 0x0003_4152;
/// First u32: how many detail sections each letter has (0x800DFC; 20 in
/// L4RA). Sections n..2n of a letter are the same places at another level
/// of detail and share their collision (0x5D3C20).
pub const SECTION_INFO: u32 = 0x0003_4151;
pub const VISIBLE_SECTIONS: u32 = 0x0003_4153;

/// The detail limit of a track file (chunk `0x34151`, the last one of the file); 0 without one.
pub fn detail_limit(track_bun: &[u8]) -> u32 {
    let mut limit = 0;
    bundle::walk(bundle::chunks(track_bun, 0), &mut |c| {
        if c.id == SECTION_INFO && c.body.len() >= 4 {
            limit = Reader::new(c.body).u32_at(0).unwrap_or(0);
        }
    });
    limit
}

/// The outlines (the body of `0x34152`) and the visible lists (`0x34153`).
pub fn parse_tables(boundaries_chunk: &[u8], lists_chunk: &[u8]) -> Result<(Vec<DrivableBoundary>, Vec<VisibleSections>)> {
    // Boundary record: 8 bytes runtime link, u16 section, u16 point
    // count, bbox (min x, min y, max x, max y) at +0xC, a point inside
    // the polygon at +0x1C, then the outline's points from +0x24 (read
    // there by 0x5D7280 and 0x5DB860).
    let mut boundaries = Vec::new();
    let mut body = Reader::new(boundaries_chunk);
    while body.remaining() >= 28 {
        let p = body.position();
        let section = body.u16_at(p + 8)? as u32;
        let count = body.u16_at(p + 10)? as usize;
        let size = 28 + 8 * (count + 1);
        // A cut-off last record ends the table.
        let Ok(r) = body.sub(size) else { break };
        let point = |i: usize| -> Result<Vec2> { Ok(Vec2::new(r.f32_at(36 + i * 8)?, r.f32_at(40 + i * 8)?)) };
        boundaries.push(DrivableBoundary {
            section,
            bbox_min: Vec2::new(r.f32_at(12)?, r.f32_at(16)?),
            bbox_max: Vec2::new(r.f32_at(20)?, r.f32_at(24)?),
            points: (0..count).map(point).collect::<Result<_>>()?,
        });
    }

    // Visible-list record: 8 bytes runtime link, u32 section, u32 unused,
    // u32 count, then a fixed array of 72 u16 section numbers.
    const LIST_RECORD: usize = 0x14 + 72 * 2;
    let lists = Reader::new(lists_chunk)
        .whole_records(LIST_RECORD)
        .map(|r| {
            let count = (r.u32_at(0x10)? as usize).min(72);
            Ok(VisibleSections {
                section: r.u32_at(0x08)?,
                visible: (0..count).map(|i| Ok(r.u16_at(0x14 + i * 2)? as u32)).collect::<Result<_>>()?,
            })
        })
        .collect::<Result<_>>()?;
    Ok((boundaries, lists))
}

impl Visibility {
    pub fn parse(track_bun: &[u8]) -> Result<Visibility> {
        let (mut outlines, mut visible) = (None, None);
        bundle::walk(bundle::chunks(track_bun, 0), &mut |c| match c.id {
            DRIVABLE_BOUNDARIES => outlines = Some(c.body),
            VISIBLE_SECTIONS => visible = Some(c.body),
            _ => {}
        });
        let (boundaries, lists) = parse_tables(
            outlines.context("no drivable-section boundaries")?,
            visible.context("no visible-section lists")?,
        )?;
        Ok(Visibility { boundaries, lists, detail_limit: detail_limit(track_bun) })
    }
}
