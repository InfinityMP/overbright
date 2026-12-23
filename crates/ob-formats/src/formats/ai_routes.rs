//! The AI route files `TRACKS/ROUTES<region>/Routes<track><F|B>.bin`
//! (path built at 0x57F554, chunks taken by 0x5DEB90; free roam reads
//! `RoutesFreeRoam.bin`): the splines AI racers and traffic follow.
//!
//! * 0x34121 — route records, one after another: a 0x8C-byte header and
//!   +0x34 control points of 0x38 bytes. 0x5DE1D0 registers each by its id
//!   (+0x0A) in the route manager (0x88A334[id]); 0x5D9440 lists those with
//!   header +0x70 bit 6 set and, of them, the ones whose +0x0C is 0 are the
//!   race records the racers start on (0x88D218 / 0x88D21C).
//! * 0x34122 — junctions, 32 bytes each after 4 bytes of padding (0x883DB0,
//!   count (size − 4) / 32).
//! * 0x34123 — traffic intersections, 0x114 bytes each (0x883DBC, count
//!   size / 0x114): see [`Intersection`]. Only the traffic AI reads them.
//! * 0x34124 — race traffic teleporters, 0x108 bytes each (0x883DC4, count
//!   size / 0x108; in no shipped file); read by 0x4111C0 / 0x417980 but
//!   never present, so race traffic has nothing to place.
//!
//! A route is piecewise linear: a point `d` metres along a control point's
//! direction and `l` to its right is P + L·l + F·d, F = (tangent, grade)
//! and L = (tangent turned right, bank) (0x5DD370). Travelled against the
//! control points' order, a control point's direction is the previous
//! one's reversed (0x401AA0, its own when it is the first) and the right
//! side flips with it (0x5DD4A0).

use glam::{Vec2, Vec3};

use crate::formats::bundle::{chunks, walk};
use crate::formats::reader::{FormatResult, Reader};
pub use crate::formats::route_data::*;

impl RouteFile {
    pub fn parse(data: &[u8]) -> RouteFile {
        let mut file = RouteFile::default();
        walk(chunks(data, 0), &mut |c| match c.id {
            0x34121 => {
                let mut b = Reader::new(c.body);
                let record = |b: &mut Reader<'_>| -> FormatResult<Option<(RouteRecord, [i16; 4])>> {
                    let at = b.position();
                    let count = b.i16_at(at + 0x34)?.max(0) as usize;
                    // A cut-off last record ends the table.
                    let Ok(r) = b.sub(0x8C + count * 0x38) else { return Ok(None) };
                    let points = (0..count).map(|k| point(&r.sub_at(0x8C + k * 0x38, 0x38)?)).collect::<FormatResult<_>>()?;
                    let flag = |at: usize| r.u8_at(at).map(|v| v != 0);
                    let record = RouteRecord {
                        id: r.u16_at(0x0A)?,
                        name: r.cstr_at(0x10, 0x20)?,
                        kind: r.u32_at(0x0C)?,
                        coord_range: (r.f32_at(0x38)?, r.f32_at(0x3C)?),
                        bounds: [r.f32_at(0x60)?, r.f32_at(0x64)?, r.f32_at(0x68)?, r.f32_at(0x6C)?],
                        flags: r.u32_at(0x70)?,
                        fade: [flag(0x74)? || flag(0x75)?, flag(0x7C)? || flag(0x7D)?],
                        lanes: r.array_at::<10>(0x82)?.map(|v| v != 0),
                        points,
                    };
                    Ok(Some((record, [r.i16_at(0x44)?, r.i16_at(0x46)?, r.i16_at(0x48)?, r.i16_at(0x4A)?])))
                };
                while b.remaining() >= 0x8C {
                    // Every read is inside a record whose size was checked.
                    let Ok(Some((record, tracks))) = record(&mut b) else { break };
                    file.by_id.insert(record.id, file.records.len());
                    file.records.push(record);
                    file.record_tracks.push(tracks);
                }
            }
            0x34122 => {
                let junction = |j: Reader<'_>| -> FormatResult<Junction> {
                    Ok(Junction {
                        key: j.f32_at(0)?,
                        target_point: [j.i16_at(4)?, j.i16_at(6)?],
                        target_record: [j.i16_at(8)?, j.i16_at(0x0A)?],
                        flags: j.u32_at(0x0C)?,
                        branches: [(j.i16_at(0x18)?, j.i16_at(0x1C)?), (j.i16_at(0x1A)?, j.i16_at(0x1E)?)],
                    })
                };
                let mut b = Reader::new(c.body);
                file.junctions = match b.skip(4) {
                    // Slot 0xFFFF means none, so at most 0xFFFE.
                    Ok(()) => b.whole_records(32).filter_map(|j| junction(j).ok()).take(0xFFFE).collect(),
                    Err(_) => Vec::new(),
                };
            }
            0x34123 => {
                let intersection = |e: Reader<'_>| -> FormatResult<Intersection> {
                    Ok(Intersection { kind: e.u32_at(0)?, roads: [e.i16_at(4)?, e.i16_at(6)?], points: [e.i16_at(0x0A)?, e.i16_at(0x0C)?] })
                };
                file.intersections = Reader::new(c.body).whole_records(0x114).filter_map(|e| intersection(e).ok()).collect();
            }
            _ => {}
        });
        file
    }
}

impl RouteFile {
    /// [`Self::finalize_free_roam`] with the barriers of the paths file
    /// (`PathsFreeRoam.bin`'s bytes) that 0x578070 closes with no race:
    /// `BARRIERS_<track>`, `PLAYER_BARRIERS_<track>` (free roam 4000) and
    /// `BARRIERS_CAREER<stage>` (0x862838; 5 in game modes 0x200 and 8 with
    /// 0x850088 = 8).
    pub fn finalize_free_roam_paths(&mut self, paths: &[u8], track: u32, stage: u32) {
        let mut net = crate::formats::roads::RoadNet::parse(paths);
        net.close_barriers(&[&format!("BARRIERS_{track}"), &format!("PLAYER_BARRIERS_{track}"), &format!("BARRIERS_CAREER{stage}")]);
        self.finalize_free_roam(&RouteBarrier::from_net(&net));
    }
}

fn point(e: &Reader<'_>) -> FormatResult<ControlPoint> {
    Ok(ControlPoint {
        position: Vec3::new(e.f32_at(0)?, e.f32_at(4)?, f32::from(e.i16_at(0x12)?) / 8.0),
        coord: e.f32_at(8)?,
        flags: e.u32_at(0x0C)?,
        length: f32::from(e.u16_at(0x10)?) / 256.0,
        half_width: [f32::from(e.u16_at(0x14)?) / 256.0, f32::from(e.u16_at(0x16)?) / 256.0],
        tangent: Vec2::new(f32::from(e.i16_at(0x18)?), f32::from(e.i16_at(0x1A)?)) / 32767.0,
        junctions: [e.u16_at(0x1C)?, e.u16_at(0x1E)?],
        bank: f32::from(e.u8_at(0x20)? as i8) / 128.0,
        grade: f32::from(e.u8_at(0x21)? as i8) / 128.0,
        lane_position: e.array_at::<10>(0x22)?.map(|v| v as i8),
        lane_speed: e.array_at::<10>(0x2C)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn reads_routes_4001_forward() {
        let path = crate::testkit::game_root().join("TRACKS/ROUTESL4RA/Routes4001F.bin");
        let data = std::fs::read(path).unwrap();
        let f = RouteFile::parse(&data);
        assert_eq!(f.records.len(), 136);
        assert_eq!(f.junctions.len(), 455);
        let r = &f.records[f.by_id[&401]];
        assert_eq!(r.name, "TrackRoutesA30");
        // The first segment's stored length matches the points' distance.
        let d = r.points[0].position.truncate().distance(r.points[1].position.truncate());
        assert!((r.points[0].length - d).abs() < 0.1, "{} vs {d}", r.points[0].length);
        assert!(f.records.iter().all(RouteRecord::is_race));
    }
}

#[cfg(test)]
mod post_load_tests {
    use super::*;
    use crate::formats::route_data::PostLoad;
    use crate::formats::bundle::read_u32 as u32_at;
    use crate::formats::bundle::{read_f32, read_i16, read_u16};

    /// The free-roam post-load against the original's memory after the
    /// intro (career stage 1, L4RA), read under Wine: the private set's
    /// the maintainer's private captures holds junctions_mem.bin (the
    /// table, 32 bytes each) and records_mem.bin (u16 id, u32 length, the
    /// record's bytes).
    #[test]
    #[cfg_attr(not(all(ob_game, ob_private)), ignore = "needs NFSU2_ROOT (the player's own game files) and OB_PRIVATE (private captures and saves)")]
    fn free_roam_matches_the_original() {
        let jm = crate::testkit::private("docs/evidence/free-roam-routes/junctions_mem.bin");
        let rm = crate::testkit::private("docs/evidence/free-roam-routes/records_mem.bin");
        let root = crate::testkit::game_root().join("TRACKS/ROUTESL4RA");
        let read = |p: std::path::PathBuf| std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let (routes, paths) = (read(root.join("RoutesFreeRoam.bin")), read(root.join("PathsFreeRoam.bin")));
        let mut f = RouteFile::parse(&routes);
        let mut net = crate::formats::roads::RoadNet::parse(&paths);
        net.close_barriers(&["BARRIERS_4000", "PLAYER_BARRIERS_4000", "BARRIERS_CAREER1"]);
        let barriers = RouteBarrier::from_net(&net);
        assert!(barriers.iter().any(|b| b.closed));
        let s = PostLoad::run(&mut f, &barriers);
        let live = s.live;
        let keys = s.keys.clone();
        assert_eq!(f.junctions.len() * 32, jm.len());
        let mut bad = 0;
        for (k, (j, m)) in f.junctions.iter().zip(jm.chunks_exact(32)).enumerate() {
            let mine = (keys[k], j.target_point, j.target_record, j.flags);
            let theirs = (read_f32(m, 0), [read_i16(m, 4), read_i16(m, 6)], [read_i16(m, 8), read_i16(m, 0xA)], u32_at(m, 0xC));
            if mine != theirs {
                if bad < 10 {
                    eprintln!("junction {k:#x}: {mine:x?} vs {theirs:x?}");
                }
                bad += 1;
            }
        }
        let mut at = 0;
        let (mut bad_rec, mut bad_pt) = (0, 0);
        while at + 6 <= rm.len() {
            let id = read_u16(&rm, at);
            let len = u32_at(&rm, at + 2) as usize;
            let m = &rm[at + 6..at + 6 + len];
            at += 6 + len;
            let r = &f.records[f.by_id[&id]];
            if r.flags != u32_at(m, 0x70) {
                if bad_rec < 10 {
                    eprintln!("record {id}: {:#x} vs {:#x}", r.flags, u32_at(m, 0x70));
                }
                bad_rec += 1;
            }
            for (k, p) in r.points.iter().enumerate() {
                let e = &m[0x8C + k * 0x38..];
                if p.junctions != [read_u16(e, 0x1C), read_u16(e, 0x1E)] || p.flags != u32_at(e, 0xC) || p.coord != read_f32(e, 8) {
                    if bad_pt < 10 {
                        eprintln!("record {id} point {k}: {:x?} {:#x} vs {:x?} {:#x}", p.junctions, p.flags, [read_u16(e, 0x1C), read_u16(e, 0x1E)], u32_at(e, 0xC));
                    }
                    bad_pt += 1;
                }
            }
        }
        assert_eq!((live, bad, bad_rec, bad_pt), (3245, 0, 0, 0));
    }
}

#[cfg(test)]
mod point_grid_tests {
    use super::*;

    /// The grid finds the point a scan over every point finds, near the
    /// roads, between them, off the map and on ties.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn grid_matches_scan() {
        let root = crate::testkit::game_root();
        let data = std::fs::read(root.join("TRACKS/ROUTESL4RA/RoutesFreeRoam.bin")).unwrap();
        let f = RouteFile::parse(&data);
        let grid = PointGrid::new(&f);
        assert!(!grid.scan && grid.size.0 > 0);
        let scan = |at: Vec3| {
            f.records
                .iter()
                .enumerate()
                .flat_map(|(ri, r)| r.points.iter().enumerate().map(move |(ci, c)| (ri, ci, c.position)))
                .min_by(|a, b| a.2.distance_squared(at).total_cmp(&b.2.distance_squared(at)))
                .map(|(r, c, _)| (r, c))
        };
        let mut x = 12345u32;
        let mut tries: Vec<Vec3> = f.records.iter().flat_map(|r| r.points.iter().map(|c| c.position)).step_by(7).collect();
        for _ in 0..3000 {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let u = (x >> 8) as f32 / (1u32 << 24) as f32;
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let v = (x >> 8) as f32 / (1u32 << 24) as f32;
            tries.push(Vec3::new(-6000.0 + u * 12000.0, -6000.0 + v * 12000.0, 40.0 * u));
        }
        assert!(tries.len() > 3000);
        for at in tries {
            assert_eq!(grid.nearest(&f, at), scan(at), "{at:?}");
        }
    }
}
