//! The race route files as the game uses them (docs/modding/asset-format/roads-ai.md): the road network, the AI routes,
//! the checkpoint lists, the placed markers and the route triggers of `TRACKS/ROUTES<region>/*.bin`.
//!
//! The bytes come from [`ob_core::game_fs::read_route`], which gives the file the mounted base set and the mods' road
//! edits make, and the player's original file where no set is mounted. These functions are the one place that reads them
//! for the game.

use glam::{Vec2, Vec3};
use ob_formats::formats::bundle::{chunks, walk};
use ob_formats::formats::reader::{read_f32, read_u16, read_u32};
use ob_formats::formats::road_data::RoadNet;
use ob_formats::formats::route_data::RouteFile;

/// The road network of a paths file.
pub fn road_net(paths: &[u8]) -> RoadNet {
    ob_formats::formats::roads::RoadNet::parse(paths)
}

/// The AI routes of a routes file.
pub fn ai_routes(routes: &[u8]) -> RouteFile {
    ob_formats::formats::ai_routes::RouteFile::parse(routes)
}

/// The free-roam routes as the game runs on them: the routes file with the post-load done for `track` (4000 in free
/// roam) and the career `stage`, whose barriers the paths file names ([`RouteFile::finalize_free_roam`]).
pub fn free_roam_routes(routes: &[u8], paths: &[u8], track: u32, stage: u32) -> RouteFile {
    let mut file = ai_routes(routes);
    file.finalize_free_roam_paths(paths, track, stage);
    file
}

/// A race's checkpoint list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Checkpoints {
    /// World x / y, in driving order.
    pub points: Vec<Vec2>,
    /// The route closes on itself.
    pub loops: bool,
    /// The road also takes the ways off the route that come back to it (0x5E5BC0).
    pub branches: bool,
}

/// The checkpoints of race `track` in a paths file (the 0x3414C table, 0x110-byte records: u16 track, u8 count, u8 loop
/// flag, u8 branches, u8 width?, u16 —, then up to 33 × (f32 x, f32 y); read at 0x5D9AA0). No points when the file has
/// no list for the track.
pub fn checkpoints(paths: &[u8], track: u16) -> Checkpoints {
    let mut out = Checkpoints::default();
    walk(chunks(paths, 0), &mut |c| {
        if c.id != crate::route_paths::ID_CHECKPOINTS || !out.points.is_empty() {
            return;
        }
        for r in c.body.chunks_exact(0x110) {
            if read_u16(r, 0) == track {
                let count = (r[2] as usize).min(33);
                out = Checkpoints {
                    points: (0..count).map(|k| Vec2::new(read_f32(r, 8 + k * 8), read_f32(r, 12 + k * 8))).collect(),
                    loops: r[3] != 0,
                    branches: r[4] != 0,
                };
            }
        }
    });
    out
}

/// A placed marker of a TrackPosMarkers file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedMarker {
    /// The bin hash of its name.
    pub name: u32,
    pub position: Vec3,
    /// Radians around +z from +x (the game's 16-bit angle, 0x43C570).
    pub heading: f32,
    pub track: u16,
    /// A starting position's grid slot, 0..7 (0x5EB5E0).
    pub slot: u32,
}

/// The markers of a TrackPosMarkers file (chunk 0x34146 after 16 bytes: 0x30-byte records `u32 11, u32 11, u32 name
/// hash, u32 slot, f32 x, y, z, u32 0, u16 heading, u16 —, u16 track, …`).
pub fn markers(file: &[u8]) -> Vec<PlacedMarker> {
    file.get(16..)
        .unwrap_or(&[])
        .chunks_exact(0x30)
        .map(|r| PlacedMarker {
            name: read_u32(r, 8),
            position: Vec3::new(read_f32(r, 16), read_f32(r, 20), read_f32(r, 24)),
            heading: read_u16(r, 32) as f32 * std::f32::consts::TAU / 65536.0,
            track: read_u16(r, 36),
            slot: read_u32(r, 12),
        })
        .collect()
}

/// A route trigger (chunk 0x3414A, loaded by 0x5D9B40): a box on the ground and a polygon inside it.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteTrigger {
    pub kind: u32,
    pub position: Vec3,
    /// +0x0C / +0x10: a direction on the ground.
    pub direction: Vec2,
    pub min: Vec2,
    pub max: Vec2,
    /// +0x30 to +0x3C: the name hash and the GPS point (i32 each), or a traffic zone's three spacing rows and its
    /// column of the traffic caps (kind 0x10).
    pub values: [u32; 4],
    /// The polygon; None when the record is too short for the points it counts.
    pub polygon: Option<Vec<Vec2>>,
}

/// The triggers of a paths file whose kind is in `kinds`, in the file's order: the records of its first 0x3414A chunk,
/// up to one whose size does not fit.
pub fn triggers(paths: &[u8], kinds: std::ops::RangeInclusive<u32>) -> Vec<RouteTrigger> {
    let key = crate::route_paths::ID_TRIGGERS.to_le_bytes();
    let Some(at) = paths.windows(4).position(|w| w == key) else { return Vec::new() };
    if at + 8 > paths.len() {
        return Vec::new();
    }
    let end = (at + 8 + read_u32(paths, at + 4) as usize).min(paths.len());
    let mut out = Vec::new();
    let mut p = at + 8;
    while p + 0x44 <= end {
        let vec2 = |o: usize| Vec2::new(read_f32(paths, p + o), read_f32(paths, p + o + 4));
        let kind = read_u32(paths, p);
        let (n, size) = (read_u16(paths, p + 0x40) as usize, read_u16(paths, p + 0x42) as usize);
        if size < 0x44 || p + size > end {
            break;
        }
        if kinds.contains(&kind) {
            out.push(RouteTrigger {
                kind,
                position: Vec3::new(read_f32(paths, p + 4), read_f32(paths, p + 8), read_f32(paths, p + 0x14)),
                direction: vec2(0x0C),
                min: vec2(0x20),
                max: vec2(0x28),
                values: std::array::from_fn(|k| read_u32(paths, p + 0x30 + 4 * k)),
                polygon: (0x44 + n * 8 <= size).then(|| (0..n).map(|k| vec2(0x44 + k * 8)).collect()),
            });
        }
        p += size;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(id: u32, body: &[u8]) -> Vec<u8> {
        [&id.to_le_bytes()[..], &(body.len() as u32).to_le_bytes(), body].concat()
    }

    fn trigger(kind: u32, points: u16, size: u16) -> Vec<u8> {
        let mut r = vec![0u8; size as usize];
        r[0..4].copy_from_slice(&kind.to_le_bytes());
        for (at, v) in [(4, 1.0f32), (8, 2.0), (0x0C, 0.5), (0x10, -0.5), (0x14, 3.0), (0x20, -4.0), (0x2C, 5.0)] {
            r[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        r[0x30..0x34].copy_from_slice(&7u32.to_le_bytes());
        r[0x3C..0x40].copy_from_slice(&9u32.to_le_bytes());
        r[0x40..0x42].copy_from_slice(&points.to_le_bytes());
        r[0x42..0x44].copy_from_slice(&size.to_le_bytes());
        r
    }

    #[test]
    fn triggers_take_the_asked_kinds_and_stop_at_a_bad_size() {
        let mut body = [trigger(3, 0, 0x44), trigger(4, 2, 0x54), trigger(4, 5, 0x44), trigger(4, 0, 0x44)].concat();
        let last = body.len() - 0x44;
        body[last + 0x42..last + 0x44].copy_from_slice(&0xFFFFu16.to_le_bytes());
        let file = chunk(0x3414A, &body);
        let got = triggers(&file, 4..=4);
        assert_eq!(got.len(), 2, "the record past the end is not read");
        assert_eq!((got[0].position, got[0].direction), (Vec3::new(1.0, 2.0, 3.0), Vec2::new(0.5, -0.5)));
        assert_eq!((got[0].min.x, got[0].max.y, got[0].values), (-4.0, 5.0, [7, 0, 0, 9]));
        assert_eq!(got[0].polygon.as_ref().map(Vec::len), Some(2));
        assert_eq!(got[1].polygon, None, "five points do not fit in 0x44 bytes");
        assert_eq!(triggers(&file, 0..=9).len(), 3);
        assert!(triggers(&file[..6], 0..=9).is_empty() && triggers(&[], 0..=9).is_empty());
    }

    #[test]
    fn checkpoints_are_the_track_s_record() {
        let mut body = vec![0u8; 0x220];
        body[0x110..0x112].copy_from_slice(&4001u16.to_le_bytes());
        (body[0x112], body[0x113]) = (2, 1);
        body[0x110 + 8..0x110 + 12].copy_from_slice(&6.5f32.to_le_bytes());
        let c = checkpoints(&chunk(0x3414C, &body), 4001);
        assert_eq!(c, Checkpoints { points: vec![Vec2::new(6.5, 0.0), Vec2::ZERO], loops: true, branches: false });
        assert!(checkpoints(&chunk(0x3414C, &body), 4002).points.is_empty());
    }
}
