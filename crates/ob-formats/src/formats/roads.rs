//! The road network of a Paths<track>.bin (read at 0x5D9AA0) and the race
//! route the game builds through it from a checkpoint list (0x5E5BC0).
//!
//! * 0x34148 nodes, 0x18 bytes: f32 x, y, u16 segment, …, f32 at +0x14.
//! * 0x34149 segments, 0xDC bytes: i16 first node +0x1C, i16 end node +0x1E
//!   (exclusive), u8 connection counts +0x22 / +0x23 for the two ends,
//!   connections at +0x24 / +0x44 (4 × 8 bytes: u16 segment, u8 the
//!   direction it is entered in, …; 0x5D5640 turns the index into a
//!   pointer), f32 length +0x64, i16 barrier count +0xBC and barrier
//!   indices +0xBE.
//! * 0x3414D barriers, 0x24 bytes (0x88F298 +0x498 count, +0x49C): two
//!   ends (f32 x, y at +0x00 and +0x08), u8 closed at +0x10 (0 on disk),
//!   i8 count +0x11, u8 +0x12 (set with +0x10 by 0x5D5020 and not cleared
//!   by 0x5D4FF0; 0x5E1CB0 ignores barriers with it set for a junction's
//!   second type), that many barrier-group name hashes from +0x14.
//!
//! A segment is run in direction 0 from its first node to its last, and
//! leaves through its +0x44 connections; direction 1 the other way, out
//! through +0x24 (0x5D53E0's `k + (dir == 0) * 4`).

use glam::Vec2;

use crate::formats::bundle::{chunks, walk};
use crate::formats::reader::{FormatResult, Reader};
pub use crate::formats::road_data::*;

impl RoadNet {
    pub fn parse(data: &[u8]) -> RoadNet {
        let mut net = RoadNet::default();
        // Whole records of each table; every read is inside its record, so
        // the `filter_map`s below drop nothing.
        fn table<'a, T>(body: &'a [u8], stride: usize, f: impl Fn(&Reader<'a>) -> FormatResult<T>) -> Vec<T> {
            Reader::new(body).whole_records(stride).filter_map(|r| f(&r).ok()).collect()
        }
        let vec2 = |r: &Reader<'_>, at: usize| -> FormatResult<Vec2> { Ok(Vec2::new(r.f32_at(at)?, r.f32_at(at + 4)?)) };
        walk(chunks(data, 0), &mut |c| match c.id {
            0x34148 => {
                net.nodes = table(c.body, 0x18, |r| Ok((vec2(r, 0)?, r.u16_at(8)? as usize)));
                net.along = table(c.body, 0x18, |r| r.f32_at(0x14));
                net.links = table(c.body, 0x18, |r| Ok((r.u8_at(0xA)?, r.u8_at(0xB)?, [r.i16_at(0xC)?, r.i16_at(0xE)?, r.i16_at(0x10)?])));
            }
            0x34149 => {
                net.segments = table(c.body, 0xDC, |r| {
                    let group = |at: usize, count: u8| (0..count.min(4) as usize).map(|k| Ok((r.u16_at(at + k * 8)? as usize, r.u8_at(at + k * 8 + 2)?))).collect::<FormatResult<_>>();
                    let barriers = (0..r.i16_at(0xBC)?.clamp(0, 14) as usize).map(|k| Ok(r.u16_at(0xBE + k * 2)? as usize)).collect::<FormatResult<_>>()?;
                    Ok(Segment {
                        first: r.u16_at(0x1C)? as usize,
                        end: r.u16_at(0x1E)? as usize,
                        length: r.f32_at(0x64)?,
                        spline_length: r.f32_at(0x6C)?,
                        exits: [group(0x24, r.u8_at(0x22)?)?, group(0x44, r.u8_at(0x23)?)?],
                        barriers,
                        tracks: {
                            let (only, not) = (r.u8_at(0xAC)?, r.u8_at(0xAD)?);
                            let n = only.max(not).min(7) as usize;
                            TrackList { only, not, ids: (0..n).map(|k| r.u16_at(0xAE + 2 * k)).collect::<FormatResult<_>>()? }
                        },
                    })
                });
            }
            0x3414D => {
                net.closed = table(c.body, 0x24, |r| Ok(r.u8_at(0x10)? != 0));
                net.barrier_ends = table(c.body, 0x24, |r| Ok([vec2(r, 0)?, vec2(r, 8)?]));
                net.barrier_held = table(c.body, 0x24, |r| Ok(r.u8_at(0x12)? != 0));
                net.barrier_names = table(c.body, 0x24, |r| (0..(r.u8_at(0x11)? as i8).clamp(0, 4) as usize).map(|k| r.u32_at(0x14 + 4 * k)).collect());
            }
            _ => {}
        });
        net.repair();
        net
    }

    /// The u16 node ranges of a segment and the segment of a
    /// node come straight from the file. A range is cut to the node table
    /// and an empty or backwards one made empty; a node whose segment does
    /// not exist or does not hold it gets `usize::MAX` ("no segment", every
    /// consumer looks segments up with `get`). The tables stay as long as
    /// they were, since nodes and segments refer to each other by index.
    fn repair(&mut self) {
        let n = self.nodes.len();
        for s in &mut self.segments {
            let (first, end) = (s.first, s.end.min(n));
            let (first, end) = if first < end { (first, end) } else { (0, 0) };
            if (first, end) != (s.first, s.end) {
                self.repaired += 1;
            }
            (s.first, s.end) = (first, end);
        }
        for (i, node) in self.nodes.iter_mut().enumerate() {
            if !self.segments.get(node.1).is_some_and(|s| (s.first..s.end).contains(&i)) {
                node.1 = usize::MAX;
                self.repaired += 1;
            }
        }
    }
}
